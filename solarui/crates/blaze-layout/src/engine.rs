//! Core idempotent 6-step persistent state layout migration (`v1 -> v2`) and `revert` engine.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use blaze_generations::registry::GenerationStore;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use tempfile::{Builder, NamedTempFile, TempDir};

use crate::compat::{check_persistent_compat, CompatReport};
use crate::error::LayoutError;
use crate::fstab::{
    apply_v2_fstab_block, build_subvol_opts, extract_root_spec_and_opts, remove_v2_fstab_block,
    verify_fstab_v2_clean, write_fstab_atomic,
};
use crate::immutable::{has_immutable_flag, read_layout_version, write_layout_version};
use crate::mountinfo::{
    classify_target_mount, extract_named_root_subvol, find_covering_mount, find_descendant_mounts,
    find_mount, read_system_mountinfo, MountInfoEntry, TargetMountStatus,
};
use crate::space::{
    evaluate_space_budget, measure_unmigrated_source_bytes, read_btrfs_space_snapshot,
    resolve_btrfs_fsuuid, SpaceReport, DEFAULT_MIN_DATA_HEADROOM_BYTES,
    DEFAULT_MIN_METADATA_FREE_BYTES,
};
use crate::targets::{TargetSpec, LEGACY_LAYOUT_VERSION, PERSISTENT_TARGETS, TARGET_LAYOUT_VERSION};
use crate::verify::verify_tree_parity;

const MIGRATION_JOURNAL_FILE: &str = ".blaze-layout-migration.json";
const OPTIONAL_UNITS: [&str; 5] = [
    "podman.service",
    "podman.socket",
    "libvirtd.service",
    "virtqemud.service",
    "flatpak-system-helper.service",
];

/// Execution context distinguishing offline upgrades, first-boot setup, and manual CLI invocations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MigrationContext {
    OfflineUpdate,
    Postinstall,
    Manual,
}

impl std::str::FromStr for MigrationContext {
    type Err = LayoutError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "offline-update" => Ok(Self::OfflineUpdate),
            "postinstall" => Ok(Self::Postinstall),
            "manual" => Ok(Self::Manual),
            other => Err(LayoutError::Validation(format!(
                "unknown migration context '{other}'"
            ))),
        }
    }
}

/// Options controlling preflight and migration behavior.
#[derive(Debug, Clone)]
pub struct LayoutOptions {
    pub target_root: PathBuf,
    pub gen_root: Option<PathBuf>,
    pub allow_unsupported_fs: bool,
    pub min_data_headroom_bytes: u64,
    pub min_metadata_free_bytes: u64,
    pub context: MigrationContext,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        Self {
            target_root: PathBuf::from("/"),
            gen_root: None,
            allow_unsupported_fs: true,
            min_data_headroom_bytes: DEFAULT_MIN_DATA_HEADROOM_BYTES,
            min_metadata_free_bytes: DEFAULT_MIN_METADATA_FREE_BYTES,
            context: MigrationContext::Manual,
        }
    }
}

/// Overall outcome of `migrate`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MigrateOutcome {
    Migrated,
    AlreadyV2,
    SkippedUnsupportedFs,
}

/// Read-only inspection report produced by `status`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayoutStatusReport {
    pub target_root: String,
    pub layout_version: Option<u32>,
    pub root_fstype: String,
    pub root_subvol: Option<String>,
    pub fsuuid: Option<String>,
    pub btrfs_supported: bool,
    pub auto_rollback_supported: bool,
    pub all_v2_mounted: bool,
    pub fstab_v2_valid: bool,
    pub targets: Vec<TargetMountStatus>,
    pub space: Option<SpaceReport>,
    pub compat: CompatReport,
}

/// Preflight readiness summary produced before migration starts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreflightReport {
    pub target_root: String,
    pub supported: bool,
    pub auto_rollback_supported: bool,
    pub already_v2: bool,
    pub root_fstype: String,
    pub root_subvol: Option<String>,
    pub space: Option<SpaceReport>,
    pub compat: CompatReport,
    pub issues: Vec<String>,
}

/// Migration completion report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrateReport {
    pub outcome: MigrateOutcome,
    pub layout_version: Option<u32>,
    pub auto_rollback_supported: bool,
    pub immutable_applied: bool,
    pub migrated_subvolumes: Vec<String>,
    pub skipped_subvolumes: Vec<String>,
    pub space: Option<SpaceReport>,
    pub compat: CompatReport,
}

/// Revert completion report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RevertReport {
    pub reverted_subvolumes: Vec<String>,
    pub deleted_subvolumes: Vec<String>,
    pub layout_version: Option<u32>,
    pub generation_layout_version: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TargetJournalEntry {
    subvol: String,
    rel_mount: String,
    existed_before: bool,
    completed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct MigrationJournal {
    started_at: String,
    context: MigrationContext,
    root_subvol: String,
    targets: Vec<TargetJournalEntry>,
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// Checks whether `target_root` refers to live `/` (requires root privileges to mutate).
pub fn is_live_system_root(target_root: &Path) -> bool {
    if normalize_lexical(target_root) == Path::new("/") {
        return true;
    }
    matches!(fs::canonicalize(target_root), Ok(c) if c == Path::new("/"))
}

/// Enforces `euid == 0` when mutating live `/`.
pub fn ensure_mutate_allowed_for_euid(target_root: &Path, euid: u32) -> Result<(), LayoutError> {
    if is_live_system_root(target_root) && euid != 0 {
        return Err(LayoutError::PermissionDenied(target_root.to_path_buf()));
    }
    Ok(())
}

fn ensure_mutate_allowed(target_root: &Path) -> Result<(), LayoutError> {
    let euid = unsafe { libc::geteuid() };
    ensure_mutate_allowed_for_euid(target_root, euid)
}

fn resolve_gen_root(opts: &LayoutOptions) -> PathBuf {
    if let Some(ref custom) = opts.gen_root {
        return custom.clone();
    }
    if is_live_system_root(&opts.target_root) {
        return blaze_generations::registry::resolve_root(None);
    }
    opts.target_root.join("var/lib/blaze/generations")
}

struct ExclusiveLock {
    _file: File,
}

impl ExclusiveLock {
    fn acquire(target_root: &Path) -> Result<Self, LayoutError> {
        let candidate = if is_live_system_root(target_root) {
            PathBuf::from("/run/blaze-layout.lock")
        } else {
            let run_dir = target_root.join("run");
            if run_dir.is_dir() {
                run_dir.join("blaze-layout.lock")
            } else {
                target_root.join(".blaze-layout.lock")
            }
        };
        if let Some(parent) = candidate.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .mode(0o600)
            .open(&candidate)?;
        let fd = file.as_raw_fd();
        loop {
            let rc = unsafe { libc::flock(fd, libc::LOCK_EX) };
            if rc == 0 {
                return Ok(Self { _file: file });
            }
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() != Some(libc::EINTR) {
                return Err(LayoutError::Io(err));
            }
        }
    }
}

fn resolve_bin(name: &str) -> PathBuf {
    for dir in ["/usr/bin", "/usr/sbin", "/bin", "/sbin"] {
        let candidate = Path::new(dir).join(name);
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from(name)
}

fn run_argv(bin: &str, args: &[&str]) -> Result<String, LayoutError> {
    let exe = resolve_bin(bin);
    let output = Command::new(&exe)
        .args(args)
        .output()
        .map_err(|e| LayoutError::CommandFailed {
            cmd: format!("{bin} {}", args.join(" ")),
            reason: e.to_string(),
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(LayoutError::CommandFailed {
            cmd: format!("{bin} {}", args.join(" ")),
            reason: format!(
                "exit {}: {} {}",
                output.status,
                stderr.trim(),
                stdout.trim()
            ),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn clean_dev_source(mount_source: &str) -> String {
    mount_source
        .split('[')
        .next()
        .unwrap_or(mount_source)
        .trim()
        .to_owned()
}

struct TopBtrfsMount {
    temp_dir: TempDir,
}

impl TopBtrfsMount {
    fn mount(dev_source: &str) -> Result<Self, LayoutError> {
        let base = if Path::new("/run").is_dir() {
            let p = PathBuf::from("/run/blaze-layout");
            fs::create_dir_all(&p)?;
            fs::set_permissions(&p, fs::Permissions::from_mode(0o700))?;
            p
        } else {
            std::env::temp_dir()
        };
        let temp_dir = Builder::new().prefix("top.").tempdir_in(&base)?;
        fs::set_permissions(temp_dir.path(), fs::Permissions::from_mode(0o700))?;

        let clean_dev = clean_dev_source(dev_source);
        let mnt_str = temp_dir.path().to_string_lossy().into_owned();
        run_argv("mount", &["-t", "btrfs", "-o", "subvolid=5", &clean_dev, &mnt_str])?;
        Ok(Self { temp_dir })
    }

    fn path(&self) -> &Path {
        self.temp_dir.path()
    }
}

impl Drop for TopBtrfsMount {
    fn drop(&mut self) {
        if let Some(s) = self.temp_dir.path().to_str() {
            let _ = run_argv("umount", &[s]);
        }
    }
}

fn systemd_running(target_root: &Path) -> bool {
    is_live_system_root(target_root) && Path::new("/run/systemd/system").is_dir()
}

fn journal_relinquish_var(target_root: &Path) {
    if systemd_running(target_root) {
        let _ = Command::new(resolve_bin("journalctl"))
            .arg("--relinquish-var")
            .output();
    }
}

fn journal_flush(target_root: &Path) {
    if systemd_running(target_root) {
        let _ = Command::new(resolve_bin("journalctl"))
            .arg("--flush")
            .output();
    }
}

fn daemon_reload(target_root: &Path) {
    if systemd_running(target_root) {
        let _ = Command::new(resolve_bin("systemctl"))
            .arg("daemon-reload")
            .output();
    }
}

fn stop_active_optional_units(target_root: &Path) {
    if !systemd_running(target_root) {
        return;
    }
    let systemctl = resolve_bin("systemctl");
    for unit in OPTIONAL_UNITS {
        let active = Command::new(&systemctl)
            .args(["is-active", "--quiet", unit])
            .status()
            .is_ok_and(|s| s.success());
        if active {
            let _ = Command::new(&systemctl).args(["stop", unit]).output();
        }
    }
}

fn restorecon_mount(target_root: &Path, path: &Path, recursive: bool) {
    if !is_live_system_root(target_root) {
        return;
    }
    let restorecon = resolve_bin("restorecon");
    if !restorecon.is_file() {
        return;
    }
    let flag = if recursive { "-FR" } else { "-F" };
    if let Some(s) = path.to_str() {
        let _ = Command::new(restorecon).args([flag, s]).output();
    }
}

fn extract_fstab_uuid_hint(fstab_text: &str) -> Option<String> {
    let (fs_spec, _) = extract_root_spec_and_opts(fstab_text);
    fs_spec.and_then(|s| s.strip_prefix("UUID=").map(str::to_owned))
}

fn atomic_write_bytes(path: &Path, bytes: &[u8], mode: u32) -> Result<(), LayoutError> {
    let parent = path
        .parent()
        .ok_or_else(|| LayoutError::Validation(format!("missing parent for {}", path.display())))?;
    fs::create_dir_all(parent)?;
    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    fs::set_permissions(tmp.path(), fs::Permissions::from_mode(mode))?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| LayoutError::Io(e.error))?;
    sync_dir(parent)?;
    Ok(())
}

fn sync_dir(dir: &Path) -> Result<(), LayoutError> {
    let handle = File::open(dir)?;
    handle.sync_all()?;
    Ok(())
}

fn atomic_write_json<T: Serialize>(path: &Path, value: &T, mode: u32) -> Result<(), LayoutError> {
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|e| LayoutError::Validation(format!("serialize JSON {}: {e}", path.display())))?;
    atomic_write_bytes(path, &bytes, mode)
}

fn copy_dir_contents(src: &Path, dst: &Path) -> Result<(), LayoutError> {
    if !src.is_dir() {
        return Ok(());
    }
    let has_entries = fs::read_dir(src)?.next().is_some();
    if !has_entries {
        return Ok(());
    }
    let src_dot = format!("{}/.", src.to_string_lossy().trim_end_matches('/'));
    let dst_dir = dst.to_string_lossy().into_owned();
    run_argv("cp", &["-a", "--reflink=auto", &src_dot, &dst_dir])?;
    Ok(())
}

fn chown_path(path: &Path, uid: u32, gid: u32) -> Result<(), LayoutError> {
    let c_path = std::ffi::CString::new(path.to_string_lossy().as_bytes())
        .map_err(|_| LayoutError::Validation("invalid path NUL".into()))?;
    let rc = unsafe { libc::chown(c_path.as_ptr(), uid, gid) };
    if rc != 0 {
        return Err(LayoutError::Io(std::io::Error::last_os_error()));
    }
    Ok(())
}

fn set_subvol_root_attrs(src: Option<&Path>, dst: &Path, spec: &TargetSpec) -> Result<(), LayoutError> {
    if let Some(forced_mode) = spec.enforce_root_mode {
        fs::set_permissions(dst, fs::Permissions::from_mode(forced_mode))?;
        chown_path(dst, 0, 0)?;
        return Ok(());
    }

    if let Some(src_path) = src.filter(|p| p.is_dir()) {
        let meta = fs::symlink_metadata(src_path)?;
        fs::set_permissions(dst, fs::Permissions::from_mode(meta.mode() & 0o7777))?;
        chown_path(dst, meta.uid(), meta.gid())?;
    } else {
        fs::set_permissions(dst, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

fn btrfs_delete_subvol(path: &Path) -> Result<(), LayoutError> {
    let s = path.to_string_lossy().into_owned();
    run_argv("btrfs", &["subvolume", "delete", &s])?;
    Ok(())
}

fn btrfs_create_subvol(path: &Path) -> Result<(), LayoutError> {
    let s = path.to_string_lossy().into_owned();
    run_argv("btrfs", &["subvolume", "create", &s])?;
    Ok(())
}

fn pre_migration_path(subvol_root: &Path, spec: &TargetSpec) -> PathBuf {
    subvol_root.join(format!("{}.pre-migration", spec.rel_mount))
}

fn inspect_mount_context<'a>(
    entries: &'a [MountInfoEntry],
    target_root: &Path,
) -> Result<(&'a MountInfoEntry, Option<String>), LayoutError> {
    let root_entry = find_covering_mount(entries, target_root).ok_or_else(|| {
        LayoutError::Validation(format!(
            "cannot find mount entry covering target_root {}",
            target_root.display()
        ))
    })?;
    let subvol = if root_entry.fstype == "btrfs" {
        Some(extract_named_root_subvol(root_entry)?)
    } else {
        None
    };
    Ok((root_entry, subvol))
}

/// Inspects current storage layout, mountpoints, space budget, and compatibility status.
pub fn inspect_status(opts: &LayoutOptions) -> Result<LayoutStatusReport, LayoutError> {
    let entries = read_system_mountinfo()?;
    let (root_entry, root_subvol) = inspect_mount_context(&entries, &opts.target_root)?;
    let btrfs_supported = root_entry.fstype == "btrfs" && root_subvol.is_some();

    let fstab_path = opts.target_root.join("etc/fstab");
    let fstab_text = fs::read_to_string(&fstab_path).unwrap_or_default();
    let fstab_v2_valid = verify_fstab_v2_clean(&fstab_text).is_ok();

    let expected_src = btrfs_supported.then(|| root_entry.mount_source.as_str());
    let targets: Vec<TargetMountStatus> = PERSISTENT_TARGETS
        .iter()
        .map(|spec| classify_target_mount(&entries, &opts.target_root, spec, expected_src))
        .collect();
    let all_v2_mounted = targets
        .iter()
        .all(|t| matches!(t, TargetMountStatus::MountedExpectedSubvol { .. }));

    let layout_version = read_layout_version(&opts.target_root)?;

    let (fsuuid, space) = if btrfs_supported {
        let hint = extract_fstab_uuid_hint(&fstab_text);
        match resolve_btrfs_fsuuid(&root_entry.mount_source, hint.as_deref()) {
            Ok(uuid) => {
                let src_bytes = measure_unmigrated_source_bytes(&opts.target_root, &targets)?;
                let snap = read_btrfs_space_snapshot(&opts.target_root, &uuid)?;
                let rep = evaluate_space_budget(
                    &snap,
                    src_bytes,
                    opts.min_data_headroom_bytes,
                    opts.min_metadata_free_bytes,
                )
                .ok();
                (Some(uuid), rep)
            }
            Err(_) => (None, None),
        }
    } else {
        (None, None)
    };

    let compat = check_persistent_compat(&opts.target_root)?;
    let auto_rollback_supported =
        btrfs_supported && layout_version == Some(TARGET_LAYOUT_VERSION) && all_v2_mounted && fstab_v2_valid;

    Ok(LayoutStatusReport {
        target_root: opts.target_root.display().to_string(),
        layout_version,
        root_fstype: root_entry.fstype.clone(),
        root_subvol,
        fsuuid,
        btrfs_supported,
        auto_rollback_supported,
        all_v2_mounted,
        fstab_v2_valid,
        targets,
        space,
        compat,
    })
}

/// Evaluates all preflight invariants without modifying disk state.
pub fn run_preflight(opts: &LayoutOptions) -> Result<PreflightReport, LayoutError> {
    let entries = read_system_mountinfo()?;
    let (root_entry, root_subvol) = inspect_mount_context(&entries, &opts.target_root)?;
    let compat = check_persistent_compat(&opts.target_root)?;

    if root_entry.fstype != "btrfs" {
        if opts.allow_unsupported_fs {
            return Ok(PreflightReport {
                target_root: opts.target_root.display().to_string(),
                supported: false,
                auto_rollback_supported: false,
                already_v2: false,
                root_fstype: root_entry.fstype.clone(),
                root_subvol: None,
                space: None,
                compat,
                issues: vec![format!(
                    "root filesystem is '{}', not btrfs; automatic rollback remains disabled",
                    root_entry.fstype
                )],
            });
        }
        return Err(LayoutError::UnsupportedFilesystem(root_entry.fstype.clone()));
    }

    let fstab_path = opts.target_root.join("etc/fstab");
    let fstab_text = fs::read_to_string(&fstab_path).unwrap_or_default();
    let targets: Vec<TargetMountStatus> = PERSISTENT_TARGETS
        .iter()
        .map(|spec| classify_target_mount(&entries, &opts.target_root, spec, Some(&root_entry.mount_source)))
        .collect();
    let all_v2_mounted = targets
        .iter()
        .all(|t| matches!(t, TargetMountStatus::MountedExpectedSubvol { .. }));
    let layout_version = read_layout_version(&opts.target_root)?;
    let already_v2 = layout_version == Some(TARGET_LAYOUT_VERSION)
        && all_v2_mounted
        && verify_fstab_v2_clean(&fstab_text).is_ok();

    let mut issues = Vec::new();
    for (spec, st) in PERSISTENT_TARGETS.iter().zip(targets.iter()) {
        if let TargetMountStatus::UnexpectedMount {
            mount_point,
            fstype,
            root,
            ..
        } = st
        {
            return Err(LayoutError::UnexpectedMountState {
                mount_point: mount_point.clone(),
                reason: format!("unexpected mount fstype='{fstype}' root='{root}'"),
            });
        }
        if matches!(st, TargetMountStatus::UnmountedOnRoot { .. }) {
            let desc = find_descendant_mounts(&entries, &spec.mount_path(&opts.target_root));
            if !desc.is_empty() {
                issues.push(format!(
                    "active nested mount(s) under {}: {}",
                    spec.abs_mount_str(),
                    desc.join(", ")
                ));
            }
        }
    }

    let hint = extract_fstab_uuid_hint(&fstab_text);
    let fsuuid = resolve_btrfs_fsuuid(&root_entry.mount_source, hint.as_deref())?;
    let (fs_spec, base_opts) = resolve_fstab_spec_and_opts(&fstab_text, &fsuuid, root_entry);
    apply_v2_fstab_block(&fstab_text, &fs_spec, &base_opts)?;

    let src_bytes = measure_unmigrated_source_bytes(&opts.target_root, &targets)?;
    let snap = read_btrfs_space_snapshot(&opts.target_root, &fsuuid)?;
    let space = evaluate_space_budget(
        &snap,
        src_bytes,
        opts.min_data_headroom_bytes,
        opts.min_metadata_free_bytes,
    )?;

    Ok(PreflightReport {
        target_root: opts.target_root.display().to_string(),
        supported: true,
        auto_rollback_supported: already_v2,
        already_v2,
        root_fstype: root_entry.fstype.clone(),
        root_subvol,
        space: Some(space),
        compat,
        issues,
    })
}

fn resolve_fstab_spec_and_opts(
    fstab_text: &str,
    fsuuid: &str,
    root_entry: &MountInfoEntry,
) -> (String, String) {
    let (parsed_spec, parsed_opts) = extract_root_spec_and_opts(fstab_text);
    let fs_spec = parsed_spec.unwrap_or_else(|| format!("UUID={fsuuid}"));
    let base_opts = parsed_opts.unwrap_or_else(|| root_entry.super_opts.clone());
    (fs_spec, base_opts)
}

fn sync_generation_registry_layout(gen_root: &Path, target_version: u32) -> Result<u32, LayoutError> {
    let store = GenerationStore::new(gen_root.to_path_buf());
    let reg_path = gen_root.join("registry.json");
    if reg_path.exists() {
        let index = store.load_index()?;
        if index.layout_version != target_version {
            store.set_layout_version(target_version)?;
        }
    } else {
        store.init(target_version)?;
    }
    Ok(target_version)
}

/// Runs the idempotent, power-cut-safe 6-step `v1 -> v2` persistent subvolume migration.
pub fn migrate_to_v2(opts: &LayoutOptions) -> Result<MigrateReport, LayoutError> {
    ensure_mutate_allowed(&opts.target_root)?;
    let _lock = ExclusiveLock::acquire(&opts.target_root)?;

    let entries = read_system_mountinfo()?;
    let (root_entry, root_subvol_opt) = inspect_mount_context(&entries, &opts.target_root)?;
    let compat = check_persistent_compat(&opts.target_root)?;

    if root_entry.fstype != "btrfs" {
        if opts.allow_unsupported_fs {
            return Ok(MigrateReport {
                outcome: MigrateOutcome::SkippedUnsupportedFs,
                layout_version: read_layout_version(&opts.target_root)?,
                auto_rollback_supported: false,
                immutable_applied: false,
                migrated_subvolumes: Vec::new(),
                skipped_subvolumes: PERSISTENT_TARGETS
                    .iter()
                    .map(|t| t.subvol.to_owned())
                    .collect(),
                space: None,
                compat,
            });
        }
        return Err(LayoutError::UnsupportedFilesystem(root_entry.fstype.clone()));
    }

    let root_subvol = root_subvol_opt.ok_or_else(|| {
        LayoutError::Validation("named root subvolume missing on Btrfs target".into())
    })?;
    let fstab_path = opts.target_root.join("etc/fstab");
    let fstab_text = fs::read_to_string(&fstab_path).unwrap_or_default();

    let targets: Vec<TargetMountStatus> = PERSISTENT_TARGETS
        .iter()
        .map(|spec| {
            classify_target_mount(&entries, &opts.target_root, spec, Some(&root_entry.mount_source))
        })
        .collect();
    let all_v2_mounted = targets
        .iter()
        .all(|t| matches!(t, TargetMountStatus::MountedExpectedSubvol { .. }));

    // Idempotent fast path when already layout_version=2 and all mounts + fstab pass.
    if read_layout_version(&opts.target_root)? == Some(TARGET_LAYOUT_VERSION)
        && all_v2_mounted
        && verify_fstab_v2_clean(&fstab_text).is_ok()
    {
        let gen_root = resolve_gen_root(opts);
        sync_generation_registry_layout(&gen_root, TARGET_LAYOUT_VERSION)?;
        let immutable_applied = has_immutable_flag(&opts.target_root).unwrap_or(false);
        return Ok(MigrateReport {
            outcome: MigrateOutcome::AlreadyV2,
            layout_version: Some(TARGET_LAYOUT_VERSION),
            auto_rollback_supported: true,
            immutable_applied,
            migrated_subvolumes: Vec::new(),
            skipped_subvolumes: PERSISTENT_TARGETS
                .iter()
                .map(|t| t.subvol.to_owned())
                .collect(),
            space: None,
            compat,
        });
    }

    // Preflight checks (mounts, fstab conflicts, Btrfs data + metadata free space).
    for st in &targets {
        if let TargetMountStatus::UnexpectedMount {
            mount_point,
            fstype,
            root,
            ..
        } = st
        {
            return Err(LayoutError::UnexpectedMountState {
                mount_point: mount_point.clone(),
                reason: format!("unexpected mount fstype='{fstype}' root='{root}'"),
            });
        }
    }

    let hint = extract_fstab_uuid_hint(&fstab_text);
    let fsuuid = resolve_btrfs_fsuuid(&root_entry.mount_source, hint.as_deref())?;
    let (fs_spec, base_opts) = resolve_fstab_spec_and_opts(&fstab_text, &fsuuid, root_entry);
    let new_fstab_text = apply_v2_fstab_block(&fstab_text, &fs_spec, &base_opts)?;

    let src_bytes = measure_unmigrated_source_bytes(&opts.target_root, &targets)?;
    let snap = read_btrfs_space_snapshot(&opts.target_root, &fsuuid)?;
    let space = evaluate_space_budget(
        &snap,
        src_bytes,
        opts.min_data_headroom_bytes,
        opts.min_metadata_free_bytes,
    )?;

    // Step 1: Lock/relinquish journal + stop optional services cleanly.
    journal_relinquish_var(&opts.target_root);
    stop_active_optional_units(&opts.target_root);

    let post_stop_entries = read_system_mountinfo()?;
    for (spec, st) in PERSISTENT_TARGETS.iter().zip(targets.iter()) {
        if matches!(st, TargetMountStatus::UnmountedOnRoot { .. }) {
            let desc =
                find_descendant_mounts(&post_stop_entries, &spec.mount_path(&opts.target_root));
            if !desc.is_empty() {
                journal_flush(&opts.target_root);
                return Err(LayoutError::UnexpectedMountState {
                    mount_point: spec.abs_mount_str(),
                    reason: format!(
                        "descendant mounts remain active after stopping services: {}",
                        desc.join(", ")
                    ),
                });
            }
        }
    }

    // Mount top-level Btrfs pool (subvolid=5) and record crash-recovery journal.
    let top_mount = TopBtrfsMount::mount(&root_entry.mount_source)?;
    let subvol_root = top_mount.path().join(&root_subvol);
    if !subvol_root.is_dir() {
        journal_flush(&opts.target_root);
        return Err(LayoutError::Validation(format!(
            "active root subvolume '{}' not found inside subvolid=5",
            root_subvol
        )));
    }

    let journal_path = top_mount.path().join(MIGRATION_JOURNAL_FILE);
    let mut journal = if journal_path.is_file() {
        let raw = fs::read(&journal_path)?;
        serde_json::from_slice::<MigrationJournal>(&raw).unwrap_or(MigrationJournal {
            started_at: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            context: opts.context,
            root_subvol: root_subvol.clone(),
            targets: PERSISTENT_TARGETS
                .iter()
                .map(|t| TargetJournalEntry {
                    subvol: t.subvol.to_owned(),
                    rel_mount: t.rel_mount.to_owned(),
                    existed_before: subvol_root.join(t.rel_mount).exists(),
                    completed: false,
                })
                .collect(),
        })
    } else {
        MigrationJournal {
            started_at: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            context: opts.context,
            root_subvol: root_subvol.clone(),
            targets: PERSISTENT_TARGETS
                .iter()
                .map(|t| TargetJournalEntry {
                    subvol: t.subvol.to_owned(),
                    rel_mount: t.rel_mount.to_owned(),
                    existed_before: subvol_root.join(t.rel_mount).exists(),
                    completed: false,
                })
                .collect(),
        }
    };
    atomic_write_json(&journal_path, &journal, 0o600)?;

    let mut migrated_subvolumes = Vec::new();
    let mut skipped_subvolumes = Vec::new();
    let live_mount_capable = find_mount(&post_stop_entries, &opts.target_root).is_some();

    // Steps 2, 3, and 4 per persistent target.
    for (idx, (spec, st)) in PERSISTENT_TARGETS.iter().zip(targets.iter()).enumerate() {
        if matches!(st, TargetMountStatus::MountedExpectedSubvol { .. }) {
            skipped_subvolumes.push(spec.subvol.to_owned());
            journal.targets[idx].completed = true;
            continue;
        }

        let src_dir = subvol_root.join(spec.rel_mount);
        let pre_dir = pre_migration_path(&subvol_root, spec);
        let staging_subvol = top_mount.path().join(format!("{}.migrating", spec.subvol));
        let final_subvol = top_mount.path().join(spec.subvol);

        let src_empty_mountpoint =
            !src_dir.exists() || (src_dir.is_dir() && fs::read_dir(&src_dir)?.next().is_none());
        let journal_completed = journal
            .targets
            .get(idx)
            .is_some_and(|t| t.subvol == spec.subvol && t.completed);

        let needs_copy = if final_subvol.is_dir()
            && (pre_dir.is_dir() || (journal_completed && src_empty_mountpoint))
        {
            false
        } else if final_subvol.is_dir() {
            // Re-verify unmounted existing subvolume; delete and re-stage if mismatched.
            if verify_tree_parity(&src_dir, &final_subvol, spec.enforce_root_mode.is_some()).is_ok() {
                false
            } else {
                btrfs_delete_subvol(&final_subvol)?;
                true
            }
        } else {
            true
        };

        if needs_copy {
            if staging_subvol.is_dir() {
                btrfs_delete_subvol(&staging_subvol)?;
            }
            if let Some(parent) = staging_subvol.parent() {
                fs::create_dir_all(parent)?;
            }
            // Step 2: create `<subvol>.migrating`
            btrfs_create_subvol(&staging_subvol)?;
            set_subvol_root_attrs(src_dir.exists().then_some(src_dir.as_path()), &staging_subvol, spec)?;

            // Step 3: copy + parity verification BEFORE touching src_dir
            copy_dir_contents(&src_dir, &staging_subvol)?;
            verify_tree_parity(&src_dir, &staging_subvol, spec.enforce_root_mode.is_some())?;
            sync_dir(&staging_subvol)?;

            // Step 4a: promote `<subvol>.migrating` -> `<subvol>`
            fs::rename(&staging_subvol, &final_subvol)?;
            sync_dir(top_mount.path())?;
        }

        // Step 4b: move original directory aside to `<dir>.pre-migration` and ensure mountpoint
        if src_dir.exists() && !pre_dir.exists() {
            if let Some(parent) = pre_dir.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::rename(&src_dir, &pre_dir)?;
            if let Some(parent) = src_dir.parent() {
                sync_dir(parent)?;
            }
        }
        fs::create_dir_all(&src_dir)?;
        fs::set_permissions(&src_dir, fs::Permissions::from_mode(0o755))?;

        // Step 4c: live-mount subvolume onto target mountpoint
        if live_mount_capable {
            let live_mnt = spec.mount_path(&opts.target_root);
            let live_opts = build_subvol_opts(&base_opts, spec.subvol);
            let dev = clean_dev_source(&root_entry.mount_source);
            run_argv(
                "mount",
                &[
                    "-t",
                    "btrfs",
                    "-o",
                    &live_opts,
                    &dev,
                    &live_mnt.to_string_lossy(),
                ],
            )?;
            let recursive_selinux = matches!(spec.subvol, "var-log" | "var-lib-blaze");
            restorecon_mount(&opts.target_root, &live_mnt, recursive_selinux);
            if let Some(forced_mode) = spec.enforce_root_mode {
                fs::set_permissions(&live_mnt, fs::Permissions::from_mode(forced_mode))?;
            }
        }

        journal.targets[idx].completed = true;
        atomic_write_json(&journal_path, &journal, 0o600)?;
        migrated_subvolumes.push(spec.subvol.to_owned());
    }

    // Step 5: atomic `/etc/fstab` WITHOUT `nofail`, daemon-reload, verify mounts, flush journal
    verify_fstab_v2_clean(&new_fstab_text)?;
    write_fstab_atomic(&opts.target_root, &new_fstab_text)?;
    daemon_reload(&opts.target_root);

    if live_mount_capable {
        let verified_entries = read_system_mountinfo()?;
        for spec in &PERSISTENT_TARGETS {
            let st = classify_target_mount(
                &verified_entries,
                &opts.target_root,
                spec,
                Some(&root_entry.mount_source),
            );
            if !matches!(st, TargetMountStatus::MountedExpectedSubvol { .. }) {
                journal_flush(&opts.target_root);
                return Err(LayoutError::UnexpectedMountState {
                    mount_point: spec.abs_mount_str(),
                    reason: "target subvolume not active in mountinfo after Step 4/5".into(),
                });
            }
        }
    }
    journal_flush(&opts.target_root);

    // Step 6: write `/etc/blazeos/layout_version = 2` (with +i) & update blaze-generations registry
    let immutable_applied = write_layout_version(&opts.target_root, TARGET_LAYOUT_VERSION, true)?;
    let gen_root = resolve_gen_root(opts);
    sync_generation_registry_layout(&gen_root, TARGET_LAYOUT_VERSION)?;

    let _ = fs::remove_file(&journal_path);

    let state_summary = serde_json::json!({
        "layout_version": TARGET_LAYOUT_VERSION,
        "updated_at": Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        "context": opts.context,
        "migrated_subvolumes": migrated_subvolumes,
        "immutable_applied": immutable_applied,
    });
    let _ = atomic_write_json(
        &opts.target_root.join("var/lib/blaze/layout-state.json"),
        &state_summary,
        0o644,
    );

    Ok(MigrateReport {
        outcome: MigrateOutcome::Migrated,
        layout_version: Some(TARGET_LAYOUT_VERSION),
        auto_rollback_supported: true,
        immutable_applied,
        migrated_subvolumes,
        skipped_subvolumes,
        space: Some(space),
        compat,
    })
}

/// Safely reverts `v2` persistent subvolumes back into `@root` (`v1`), restoring `.pre-migration`
/// directories or copying live subvolume changes back cleanly before unmounting and deleting subvolumes.
pub fn revert_to_v1(opts: &LayoutOptions, keep_subvolumes: bool) -> Result<RevertReport, LayoutError> {
    ensure_mutate_allowed(&opts.target_root)?;
    let _lock = ExclusiveLock::acquire(&opts.target_root)?;

    let entries = read_system_mountinfo()?;
    let (root_entry, root_subvol_opt) = inspect_mount_context(&entries, &opts.target_root)?;
    let root_subvol = root_subvol_opt.ok_or_else(|| {
        LayoutError::UnsupportedFilesystem(root_entry.fstype.clone())
    })?;

    journal_relinquish_var(&opts.target_root);
    stop_active_optional_units(&opts.target_root);

    // Unmount active v2 target subvolumes under target_root (descendants first).
    let live_entries = read_system_mountinfo()?;
    for spec in PERSISTENT_TARGETS.iter().rev() {
        let mnt = spec.mount_path(&opts.target_root);
        let mut descendants = find_descendant_mounts(&live_entries, &mnt);
        descendants.sort_by_key(|d| std::cmp::Reverse(d.len()));
        for d in descendants {
            let _ = run_argv("umount", &[&d]);
        }
        if find_mount(&live_entries, &mnt).is_some() {
            run_argv("umount", &[&mnt.to_string_lossy()])?;
        }
    }

    let top_mount = TopBtrfsMount::mount(&root_entry.mount_source)?;
    let subvol_root = top_mount.path().join(&root_subvol);
    let journal_path = top_mount.path().join(MIGRATION_JOURNAL_FILE);
    let journal: Option<MigrationJournal> = fs::read(&journal_path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());

    let mut reverted_subvolumes = Vec::new();
    let mut deleted_subvolumes = Vec::new();

    for spec in PERSISTENT_TARGETS.iter().rev() {
        let src_dir = subvol_root.join(spec.rel_mount);
        let pre_dir = pre_migration_path(&subvol_root, spec);
        let reverting_dir = subvol_root.join(format!("{}.reverting", spec.rel_mount));
        let final_subvol = top_mount.path().join(spec.subvol);
        let staging_subvol = top_mount.path().join(format!("{}.migrating", spec.subvol));

        if reverting_dir.exists() {
            fs::remove_dir_all(&reverting_dir)?;
        }

        if final_subvol.is_dir() && fs::read_dir(&final_subvol)?.next().is_some() {
            // Preserve latest runtime data written inside persistent subvolume since migration.
            // Copy into sibling `.reverting` and verify parity BEFORE removing pre_dir or src_dir.
            if let Some(parent) = reverting_dir.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::create_dir_all(&reverting_dir)?;
            set_subvol_root_attrs(Some(&final_subvol), &reverting_dir, spec)?;
            copy_dir_contents(&final_subvol, &reverting_dir)?;
            verify_tree_parity(&final_subvol, &reverting_dir, spec.enforce_root_mode.is_some())?;
            sync_dir(&reverting_dir)?;

            if src_dir.exists() {
                fs::remove_dir_all(&src_dir)?;
            }
            fs::rename(&reverting_dir, &src_dir)?;
            if let Some(parent) = src_dir.parent() {
                sync_dir(parent)?;
            }
            if pre_dir.is_dir() {
                fs::remove_dir_all(&pre_dir)?;
            }
            reverted_subvolumes.push(spec.subvol.to_owned());
        } else {
            if src_dir.is_dir() && fs::read_dir(&src_dir)?.next().is_none() {
                let _ = fs::remove_dir(&src_dir);
            }
            if pre_dir.is_dir() {
                if let Some(parent) = src_dir.parent() {
                    fs::create_dir_all(parent)?;
                }
                if !src_dir.exists() {
                    fs::rename(&pre_dir, &src_dir)?;
                }
                reverted_subvolumes.push(spec.subvol.to_owned());
            } else {
                let existed_before = journal
                    .as_ref()
                    .and_then(|j| j.targets.iter().find(|t| t.subvol == spec.subvol))
                    .is_some_and(|t| t.existed_before);
                if existed_before || final_subvol.is_dir() {
                    fs::create_dir_all(&src_dir)?;
                    reverted_subvolumes.push(spec.subvol.to_owned());
                }
            }
        }

        if staging_subvol.is_dir() {
            btrfs_delete_subvol(&staging_subvol)?;
        }
        if !keep_subvolumes && final_subvol.is_dir() {
            btrfs_delete_subvol(&final_subvol)?;
            deleted_subvolumes.push(spec.subvol.to_owned());
        }
    }

    let _ = fs::remove_file(&journal_path);

    let fstab_path = opts.target_root.join("etc/fstab");
    if fstab_path.is_file() {
        let cur_fstab = fs::read_to_string(&fstab_path)?;
        let stripped = remove_v2_fstab_block(&cur_fstab);
        write_fstab_atomic(&opts.target_root, &stripped)?;
    }

    daemon_reload(&opts.target_root);
    journal_flush(&opts.target_root);

    write_layout_version(&opts.target_root, LEGACY_LAYOUT_VERSION, false)?;

    let gen_root = resolve_gen_root(opts);
    let generation_layout_version = if gen_root.join("registry.json").exists() {
        Some(sync_generation_registry_layout(&gen_root, LEGACY_LAYOUT_VERSION)?)
    } else {
        None
    };

    Ok(RevertReport {
        reverted_subvolumes,
        deleted_subvolumes,
        layout_version: Some(LEGACY_LAYOUT_VERSION),
        generation_layout_version,
    })
}
