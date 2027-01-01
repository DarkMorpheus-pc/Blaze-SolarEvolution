//! Btrfs root subvolume snapshots, top-level `subvolid=5` swap, leftover subvolume ledger,
//! and pinned BLS/kernel restoration helpers.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use blaze_generations::manifest::{GenerationStatus, RegistryIndex};
use blaze_generations::registry::GenerationStore;
use blaze_kernel_pin::archive::{archive_root, sha256_file, verify_or_repair_pinned, ArtifactsRecord, PinOptions};
use blaze_kernel_pin::bls::find_bls_template;
use blaze_layout::mountinfo::{extract_named_root_subvol, find_covering_mount, read_system_mountinfo};
use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use tempfile::{Builder, NamedTempFile, TempDir};

use crate::error::BootStateError;

const LEFTOVER_LEDGER_FILE: &str = "leftover-subvolumes.json";
const DEFAULT_BTRFS_BIN: &str = "/usr/bin/btrfs";
const DEFAULT_MOUNT_BIN: &str = "/usr/bin/mount";
const DEFAULT_UMOUNT_BIN: &str = "/usr/bin/umount";

/// Resolved Btrfs root filesystem details.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BtrfsRootInfo {
    pub device: String,
    pub root_subvol: String,
}

/// Swap mode matching `blaze-snapshot restore` vs `blaze-snapshot promote` conventions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwapMode {
    Restore,
    Promote,
}

/// Recorded old subvolume deferred for cleanup until target generation reaches `GOOD`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftoverSubvolEntry {
    pub subvol_name: String,
    pub target_gen_id: String,
    pub mode: SwapMode,
    pub created_at: String,
}

fn tool_path(env_var: &str, default: &str) -> PathBuf {
    std::env::var_os(env_var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(default))
}

fn btrfs_bin() -> PathBuf {
    tool_path("BLAZE_BTRFS_BIN", DEFAULT_BTRFS_BIN)
}

fn mount_bin() -> PathBuf {
    tool_path("BLAZE_MOUNT_BIN", DEFAULT_MOUNT_BIN)
}

fn umount_bin() -> PathBuf {
    tool_path("BLAZE_UMOUNT_BIN", DEFAULT_UMOUNT_BIN)
}

fn run_cmd(bin: &Path, args: &[&str]) -> Result<String, BootStateError> {
    let out = Command::new(bin)
        .args(args)
        .output()
        .map_err(|e| BootStateError::CommandFailed {
            cmd: bin.display().to_string(),
            reason: e.to_string(),
        })?;
    if !out.status.success() {
        return Err(BootStateError::CommandFailed {
            cmd: format!("{} {}", bin.display(), args.join(" ")),
            reason: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

struct TopMountGuard {
    _dir: TempDir,
    mount_point: PathBuf,
    mounted: bool,
}

impl TopMountGuard {
    fn mount_top_level(device: &str) -> Result<Self, BootStateError> {
        let dir = Builder::new().prefix("blaze-btrfs-top-").tempdir()?;
        let mp = dir.path().to_path_buf();
        let mp_str = mp.to_string_lossy().into_owned();
        run_cmd(&mount_bin(), &["-o", "subvolid=5", device, &mp_str])?;
        Ok(Self {
            _dir: dir,
            mount_point: mp,
            mounted: true,
        })
    }

    fn path(&self) -> &Path {
        &self.mount_point
    }

    fn unmount_now(mut self) -> Result<(), BootStateError> {
        if self.mounted {
            let mp_str = self.mount_point.to_string_lossy().into_owned();
            run_cmd(&umount_bin(), &[&mp_str])?;
            self.mounted = false;
        }
        Ok(())
    }
}

impl Drop for TopMountGuard {
    fn drop(&mut self) {
        if self.mounted {
            let _ = Command::new(umount_bin()).arg(&self.mount_point).output();
            self.mounted = false;
        }
    }
}

/// Detects whether `target_root` resides on a Btrfs subvolume and returns device + subvolume name.
pub fn detect_btrfs_root(
    target_root: &Path,
    device_override: Option<&str>,
) -> Result<Option<BtrfsRootInfo>, BootStateError> {
    let entries = read_system_mountinfo()?;
    let covering = find_covering_mount(&entries, target_root).ok_or_else(|| {
        BootStateError::Validation(format!(
            "cannot find mount entry covering {}",
            target_root.display()
        ))
    })?;
    if covering.fstype != "btrfs" {
        return Ok(None);
    }
    let subvol = extract_named_root_subvol(covering)?;
    let raw_dev = device_override
        .map(str::to_owned)
        .unwrap_or_else(|| covering.mount_source.split('[').next().unwrap_or(&covering.mount_source).to_owned());
    Ok(Some(BtrfsRootInfo {
        device: raw_dev,
        root_subvol: subvol,
    }))
}

/// Normalizes a snapshot name or relative path (`.blaze-snapshots/<name>` -> `<name>`).
pub fn short_snapshot_name(snap: &str) -> &str {
    snap.trim_start_matches('/')
        .strip_prefix(".blaze-snapshots/")
        .or_else(|| snap.trim_start_matches('/').strip_prefix(".snapshots/"))
        .unwrap_or_else(|| snap.trim_start_matches('/'))
}

/// Ensures `<target_root>/.blaze-snapshots` exists as a Btrfs subvolume (`0750`).
pub fn ensure_snapshots_subvol(target_root: &Path) -> Result<PathBuf, BootStateError> {
    let snapdir = target_root.join(".blaze-snapshots");
    if !snapdir.exists() {
        let s = snapdir.to_string_lossy().into_owned();
        run_cmd(&btrfs_bin(), &["subvolume", "create", &s])?;
        fs::set_permissions(&snapdir, fs::Permissions::from_mode(0o750))?;
    }
    Ok(snapdir)
}

/// Creates a read-only snapshot of `target_root` at `.blaze-snapshots/<short_name>`.
pub fn create_readonly_snapshot(
    target_root: &Path,
    short_name: &str,
) -> Result<String, BootStateError> {
    let short = short_snapshot_name(short_name);
    if short.is_empty() || short.contains('/') || short == "." || short == ".." {
        return Err(BootStateError::Validation(format!(
            "invalid snapshot name '{short_name}'"
        )));
    }
    let snapdir = ensure_snapshots_subvol(target_root)?;
    let dst = snapdir.join(short);
    if dst.exists() {
        return Err(BootStateError::Validation(format!(
            "snapshot {} already exists",
            dst.display()
        )));
    }
    let src_s = target_root.to_string_lossy().into_owned();
    let dst_s = dst.to_string_lossy().into_owned();
    run_cmd(&btrfs_bin(), &["subvolume", "snapshot", "-r", &src_s, &dst_s])?;
    Ok(format!(".blaze-snapshots/{short}"))
}

/// Deletes `<target_root>/.blaze-snapshots/<short_name>` if present on disk.
pub fn delete_snapshot_if_exists(
    target_root: &Path,
    snap_ref: &str,
    active_root_subvol: Option<&str>,
) -> Result<bool, BootStateError> {
    let short = short_snapshot_name(snap_ref);
    if short.is_empty() || short.contains('/') {
        return Ok(false);
    }
    if let Some(cur) = active_root_subvol {
        if cur.ends_with(&format!(".blaze-snapshots/{short}")) {
            return Err(BootStateError::Validation(format!(
                "refusing to delete currently booted snapshot '{short}'"
            )));
        }
    }
    let snap_path = target_root.join(".blaze-snapshots").join(short);
    if !snap_path.exists() {
        return Ok(false);
    }
    let s = snap_path.to_string_lossy().into_owned();
    run_cmd(&btrfs_bin(), &["subvolume", "delete", &s])?;
    Ok(true)
}

fn preserve_nested_snapshots(old_root: &Path, new_root: &Path) -> Result<(), BootStateError> {
    for nested in [".blaze-snapshots", ".snapshots"] {
        let src = old_root.join(nested);
        let dst = new_root.join(nested);
        if src.is_dir() {
            if dst.exists() {
                let _ = fs::remove_dir(&dst);
            }
            if !dst.exists() {
                fs::rename(&src, &dst)?;
            }
        }
    }
    Ok(())
}

/// Resolves the snapshot source relative path and whether it resides inside `cur_subvol`
/// (which is renamed to `*_old_*` before `btrfs subvolume snapshot` executes).
pub fn resolve_snapshot_source_rel(
    mnt: &Path,
    cur_subvol: &str,
    root_subvol: &str,
    short: &str,
) -> Option<(bool, String)> {
    let root_clean = root_subvol.trim_end_matches('/');
    let cur_clean = cur_subvol.trim_end_matches('/');
    if mnt.join(cur_clean).join(".blaze-snapshots").join(short).is_dir() {
        Some((true, format!(".blaze-snapshots/{short}")))
    } else if mnt.join(".blaze-snapshots").join(short).is_dir() {
        Some((false, format!(".blaze-snapshots/{short}")))
    } else if mnt.join(cur_clean).join(".snapshots").join(short).is_dir() {
        Some((true, format!(".snapshots/{short}")))
    } else if mnt.join(root_clean).is_dir()
        && (root_clean.contains(".blaze-snapshots/") || root_clean.contains(".snapshots/"))
        && root_clean.rsplit('/').next() == Some(short)
    {
        let cur_prefix = format!("{cur_clean}/");
        if let Some(stripped) = root_clean.strip_prefix(&cur_prefix) {
            Some((true, stripped.to_owned()))
        } else {
            Some((false, root_clean.to_owned()))
        }
    } else {
        None
    }
}

/// Atomically swaps the Btrfs root subvolume to a writable clone of `snap_ref`, returning the
/// recorded leftover old subvolume entry for deferred post-`GOOD` cleanup.
pub fn swap_root_subvolume(
    info: &BtrfsRootInfo,
    snap_ref: &str,
    target_gen_id: &str,
    mode: SwapMode,
) -> Result<LeftoverSubvolEntry, BootStateError> {
    let short = short_snapshot_name(snap_ref);
    if short.is_empty() || short.contains('/') {
        return Err(BootStateError::Validation(format!(
            "invalid snapshot target '{snap_ref}'"
        )));
    }

    let guard = TopMountGuard::mount_top_level(&info.device)?;
    let mnt = guard.path();

    let (cur_subvol, dest_subvol) = match mode {
        SwapMode::Restore => {
            let mut cur = info.root_subvol.clone();
            if cur.is_empty() || cur.contains('/') {
                cur = if mnt.join("root").is_dir() {
                    "root".into()
                } else if mnt.join("@").is_dir() {
                    "@".into()
                } else {
                    return Err(BootStateError::Validation(
                        "active root subvolume not found on Btrfs top-level volume".into(),
                    ));
                };
            }
            if !mnt.join(&cur).is_dir() {
                return Err(BootStateError::Validation(format!(
                    "root subvolume '{cur}' missing under subvolid=5"
                )));
            }
            (cur.clone(), cur)
        }
        SwapMode::Promote => {
            if !mnt.join("root").is_dir() {
                return Err(BootStateError::Validation(
                    "top-level subvolume 'root' not found for promote".into(),
                ));
            }
            ("root".into(), "root".into())
        }
    };

    // Locate snapshot source prior to moving `cur_subvol`.
    let candidate_rel =
        resolve_snapshot_source_rel(mnt, &cur_subvol, &info.root_subvol, short);

    let (inside_cur, rel_snap) = candidate_rel.ok_or_else(|| {
        BootStateError::Validation(format!(
            "target Btrfs snapshot '.blaze-snapshots/{short}' not found for generation '{target_gen_id}'"
        ))
    })?;

    let stamp = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let base_old = match mode {
        SwapMode::Restore => format!("{cur_subvol}_old_{stamp}"),
        SwapMode::Promote => format!("root.before-rollback-{stamp}"),
    };
    let mut old_subvol = base_old.clone();
    let mut suffix = 1u32;
    while mnt.join(&old_subvol).exists() {
        old_subvol = format!("{base_old}-{suffix}");
        suffix += 1;
    }

    let cur_path = mnt.join(&cur_subvol);
    let old_path = mnt.join(&old_subvol);
    fs::rename(&cur_path, &old_path)?;

    let snap_src = if inside_cur {
        old_path.join(&rel_snap)
    } else {
        mnt.join(&rel_snap)
    };
    let dest_path = mnt.join(&dest_subvol);

    if let Err(err) = (|| -> Result<(), BootStateError> {
        let src_s = snap_src.to_string_lossy().into_owned();
        let dst_s = dest_path.to_string_lossy().into_owned();
        run_cmd(&btrfs_bin(), &["subvolume", "snapshot", &src_s, &dst_s])?;
        run_cmd(&btrfs_bin(), &["property", "set", "-ts", &dst_s, "ro", "false"])?;
        preserve_nested_snapshots(&old_path, &dest_path)?;
        let _ = scrub_offline_update_triggers(&dest_path);
        Ok(())
    })() {
        let _ = preserve_nested_snapshots(&dest_path, &old_path);
        if dest_path.exists() {
            let dst_s = dest_path.to_string_lossy().into_owned();
            let _ = run_cmd(&btrfs_bin(), &["subvolume", "delete", &dst_s]);
        }
        let _ = fs::rename(&old_path, &cur_path);
        return Err(err);
    }

    guard.unmount_now()?;

    Ok(LeftoverSubvolEntry {
        subvol_name: old_subvol,
        target_gen_id: target_gen_id.to_owned(),
        mode,
        created_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
    })
}

/// Removes stale systemd/DNF5 offline-update trigger files on `root_path` so restoring a
/// pre-update Btrfs snapshot (created while `/system-update` existed) can never re-enter
/// `system-update.target` in a reboot loop.
///
/// Uses `symlink_metadata` so dangling symlinks are detected and unlinked. Never deletes
/// directories recursively and silently ignores missing files or read-only mounts.
pub fn scrub_offline_update_triggers(root_path: &Path) -> Vec<String> {
    const CANDIDATES: &[&str] = &[
        "system-update",
        "usr/lib/sysimage/libdnf5/offline/offline-transaction-state.toml",
        "var/lib/libdnf5/offline/offline-transaction-state.toml",
        "var/lib/blazeos/pending-system-upgrade-releasever",
        "var/lib/dnf/system-upgrade",
    ];
    let mut removed = Vec::new();
    for rel in CANDIDATES {
        let p = root_path.join(rel);
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        let ft = meta.file_type();
        if ft.is_symlink() || ft.is_file() {
            if fs::remove_file(&p).is_ok() {
                removed.push((*rel).to_owned());
            }
        }
    }
    removed
}

fn ledger_path(blaze_state_dir: &Path) -> PathBuf {
    blaze_state_dir.join(LEFTOVER_LEDGER_FILE)
}

/// Loads recorded leftover `_old_` / `before-rollback` subvolumes awaiting cleanup.
pub fn load_leftover_ledger(blaze_state_dir: &Path) -> Result<Vec<LeftoverSubvolEntry>, BootStateError> {
    let p = ledger_path(blaze_state_dir);
    if !p.is_file() {
        return Ok(Vec::new());
    }
    let raw = fs::read(&p)?;
    serde_json::from_slice(&raw)
        .map_err(|e| BootStateError::Validation(format!("parse {}: {e}", p.display())))
}

/// Persists the leftover subvolumes ledger atomically.
pub fn save_leftover_ledger(
    blaze_state_dir: &Path,
    entries: &[LeftoverSubvolEntry],
) -> Result<(), BootStateError> {
    let p = ledger_path(blaze_state_dir);
    fs::create_dir_all(blaze_state_dir)?;
    let json = serde_json::to_vec_pretty(entries)
        .map_err(|e| BootStateError::Validation(format!("serialize leftover ledger: {e}")))?;
    let mut tmp = NamedTempFile::new_in(blaze_state_dir)?;
    tmp.write_all(&json)?;
    tmp.write_all(b"\n")?;
    fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o644))?;
    tmp.as_file().sync_all()?;
    tmp.persist(&p).map_err(|e| BootStateError::Io(e.error))?;
    if let Ok(d) = File::open(blaze_state_dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

/// Appends one newly created leftover old subvolume entry to `<blaze_state_dir>/leftover-subvolumes.json`.
pub fn record_leftover_subvol(
    blaze_state_dir: &Path,
    entry: LeftoverSubvolEntry,
) -> Result<(), BootStateError> {
    let mut entries = load_leftover_ledger(blaze_state_dir)?;
    if !entries.iter().any(|e| e.subvol_name == entry.subvol_name) {
        entries.push(entry);
        save_leftover_ledger(blaze_state_dir, &entries)?;
    }
    Ok(())
}

/// Deletes recorded `_old_` / `before-rollback` subvolumes ONLY after the target generation
/// (or current active `GOOD` generation) is sealed `GOOD` in `GenerationStore`.
pub fn cleanup_approved_leftovers(
    blaze_state_dir: &Path,
    info: &BtrfsRootInfo,
    store: &GenerationStore,
) -> Result<Vec<String>, BootStateError> {
    let entries = load_leftover_ledger(blaze_state_dir)?;
    if entries.is_empty() {
        return Ok(Vec::new());
    }

    let index: RegistryIndex = store.load_index()?;
    let active_is_good = index.active_good_id.as_deref().is_some_and(|aid| {
        index
            .generations
            .iter()
            .any(|g| g.id == aid && g.status == GenerationStatus::Good)
    });

    let guard = TopMountGuard::mount_top_level(&info.device)?;
    let mnt = guard.path();

    let mut remaining = Vec::new();
    let mut removed = Vec::new();

    for entry in entries {
        let target_is_good = index
            .generations
            .iter()
            .any(|g| g.id == entry.target_gen_id && g.status == GenerationStatus::Good);
        let safe_to_delete = target_is_good || active_is_good;
        if !safe_to_delete {
            remaining.push(entry);
            continue;
        }
        let sub_path = mnt.join(&entry.subvol_name);
        if sub_path.is_dir() && entry.subvol_name != info.root_subvol {
            let s = sub_path.to_string_lossy().into_owned();
            match run_cmd(&btrfs_bin(), &["subvolume", "delete", &s]) {
                Ok(_) => removed.push(entry.subvol_name),
                Err(_) => remaining.push(entry),
            }
        } else {
            removed.push(entry.subvol_name);
        }
    }

    guard.unmount_now()?;
    save_leftover_ledger(blaze_state_dir, &remaining)?;
    Ok(removed)
}

fn ensure_boot_artifact_from_archive(
    archived_path: &Path,
    top_boot_path: &Path,
    expected_sha: &str,
) -> Result<(), BootStateError> {
    let valid_existing = top_boot_path.is_file()
        && sha256_file(top_boot_path).ok().as_deref() == Some(expected_sha);
    if valid_existing {
        return Ok(());
    }
    if top_boot_path.exists() {
        fs::remove_file(top_boot_path)?;
    }
    if fs::hard_link(archived_path, top_boot_path).is_err() {
        let parent = top_boot_path.parent().ok_or_else(|| {
            BootStateError::Validation(format!(
                "boot path has no parent: {}",
                top_boot_path.display()
            ))
        })?;
        let mut tmp = NamedTempFile::new_in(parent)?;
        let mut src = File::open(archived_path)?;
        std::io::copy(&mut src, &mut tmp)?;
        tmp.as_file().sync_all()?;
        tmp.persist(top_boot_path).map_err(|e| BootStateError::Io(e.error))?;
    }
    if let Some(parent) = top_boot_path.parent() {
        if let Ok(d) = File::open(parent) {
            let _ = d.sync_all();
        }
    }
    Ok(())
}

/// Reads `<target_root>/etc/machine-id` if valid (non-empty hex identifier, max 64 chars).
pub fn read_machine_id(target_root: &Path) -> Option<String> {
    let raw = fs::read_to_string(target_root.join("etc/machine-id")).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed.chars().all(|c| c.is_ascii_hexdigit())
    {
        return None;
    }
    Some(trimmed.to_owned())
}

/// Computes the canonical BLS entry ID and filename stem (`<mid>-0-blaze-snap-<gen_id>`) so
/// snapshot entries always sort strictly below all live kernels in both `sort -Vr` and RPM `vercmp`.
pub fn snapshot_bls_entry_id(target_root: &Path, gen_id: &str) -> String {
    match read_machine_id(target_root) {
        Some(mid) => format!("{mid}-0-blaze-snap-{gen_id}"),
        None => format!("0-blaze-snap-{gen_id}"),
    }
}

/// Resolves the active GRUB/BLS entry ID (`filename` stem) for `kver`.
pub fn resolve_active_bls_entry_id(
    target_root: &Path,
    boot_root: &Path,
    kver: &str,
) -> Option<String> {
    if let Some(path) = find_bls_template(boot_root, kver) {
        if let Some(stem) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|s| s.strip_suffix(".conf"))
        {
            if !stem.is_empty() {
                return Some(stem.to_owned());
            }
        }
    }
    if boot_root.join("loader/entries").is_dir() && boot_root.join(format!("vmlinuz-{kver}")).is_file()
    {
        if let Some(mid) = read_machine_id(target_root) {
            return Some(format!("{mid}-{kver}"));
        }
    }
    None
}

/// Verifies `gen_id`'s pinned `/boot/blaze-generations/<gen_id>/` archive (healing if needed)
/// and ensures its `vmlinuz-<kver>`, `initramfs-<kver>.img`, and a valid BLS entry exist
/// at top-level `/boot` so rollback boots cleanly even if `installonly_limit=3` removed them.
pub fn restore_pinned_kernel_to_boot(
    pin_opts: &PinOptions,
    gen_id: &str,
    subvol_name: &str,
) -> Result<String, BootStateError> {
    verify_or_repair_pinned(pin_opts, gen_id)?;
    let gen_dir = archive_root(&pin_opts.boot_root).join(gen_id);
    let rec_raw = fs::read(gen_dir.join("artifacts.json"))?;
    let rec: ArtifactsRecord = serde_json::from_slice(&rec_raw)
        .map_err(|e| BootStateError::Validation(format!("parse artifacts.json: {e}")))?;

    ensure_boot_artifact_from_archive(
        &gen_dir.join(&rec.vmlinuz.filename),
        &pin_opts.boot_root.join(&rec.vmlinuz.filename),
        &rec.vmlinuz.sha256,
    )?;
    ensure_boot_artifact_from_archive(
        &gen_dir.join(&rec.initramfs.filename),
        &pin_opts.boot_root.join(&rec.initramfs.filename),
        &rec.initramfs.sha256,
    )?;

    let entries_dir = pin_opts.boot_root.join("loader/entries");
    if entries_dir.is_dir() {
        let machine_id = read_machine_id(&pin_opts.target_root).unwrap_or_default();
        let has_native_bls = if !machine_id.is_empty() {
            entries_dir
                .join(format!("{machine_id}-{}.conf", rec.kernel_version))
                .is_file()
        } else {
            false
        };

        if !has_native_bls {
            let pinned_conf = fs::read_to_string(gen_dir.join("boot-entry.conf"))?;
            let out_stem = if !machine_id.is_empty() {
                format!("{machine_id}-{}", rec.kernel_version)
            } else {
                format!("blaze-rollback-{gen_id}")
            };
            let bls_out = render_top_level_bls_from_pinned(
                &pinned_conf,
                gen_id,
                &rec.kernel_version,
                subvol_name,
                &out_stem,
            );
            let out_path = entries_dir.join(format!("{out_stem}.conf"));
            let mut tmp = NamedTempFile::new_in(&entries_dir)?;
            tmp.write_all(bls_out.as_bytes())?;
            fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o644))?;
            tmp.as_file().sync_all()?;
            tmp.persist(&out_path).map_err(|e| BootStateError::Io(e.error))?;
        }
    }

    Ok(rec.kernel_version)
}

fn rewrite_rootflags_subvol(options_line: &str, subvol: &str) -> String {
    let body = options_line
        .strip_prefix("options ")
        .unwrap_or(options_line)
        .trim();
    let mut parts: Vec<String> = body
        .split_whitespace()
        .filter(|tok| !tok.starts_with("rootflags=subvol="))
        .map(str::to_owned)
        .collect();
    parts.push(format!("rootflags=subvol={subvol}"));
    format!("options {}", parts.join(" "))
}

fn rewrite_snapshot_readonly_options(options_line: &str, subvol: &str) -> String {
    let body = options_line
        .strip_prefix("options ")
        .unwrap_or(options_line)
        .trim();
    let mut parts: Vec<String> = Vec::new();
    let mut saw_ro = false;
    for tok in body.split_whitespace() {
        if tok.starts_with("rootflags=subvol=") {
            continue;
        }
        if tok == "rw" || tok == "ro" {
            if !saw_ro {
                parts.push("ro".to_owned());
                saw_ro = true;
            }
            continue;
        }
        parts.push(tok.to_owned());
    }
    if !saw_ro {
        parts.push("ro".to_owned());
    }
    parts.push(format!("rootflags=subvol={subvol}"));
    for mask in [
        "systemd.mask=dnf5-offline-transaction.service",
        "systemd.mask=dnf-system-upgrade.service",
        "systemd.mask=packagekit-offline-update.service",
    ] {
        if !parts.iter().any(|p| p == mask) {
            parts.push(mask.to_owned());
        }
    }
    format!("options {}", parts.join(" "))
}

fn render_top_level_bls_from_pinned(
    pinned_conf: &str,
    gen_id: &str,
    kver: &str,
    subvol: &str,
    entry_id: &str,
) -> String {
    let gen_prefix = format!("/blaze-generations/{gen_id}/");
    let boot_gen_prefix = format!("/boot/blaze-generations/{gen_id}/");
    let mut out = Vec::new();
    let mut saw_options = false;
    let mut saw_id = false;
    for line in pinned_conf.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("title ") {
            out.push(format!("title BlazeOS ({kver}) [{gen_id}]"));
        } else if trimmed.starts_with("linux ") {
            out.push(format!("linux /vmlinuz-{kver}"));
        } else if trimmed.starts_with("initrd ") {
            let replaced = trimmed
                .replace(&boot_gen_prefix, "/")
                .replace(&gen_prefix, "/");
            out.push(replaced);
        } else if trimmed.starts_with("options ") {
            saw_options = true;
            out.push(rewrite_rootflags_subvol(trimmed, subvol));
        } else if trimmed.starts_with("id ") {
            saw_id = true;
            out.push(format!("id {entry_id}"));
        } else {
            out.push(line.to_owned());
        }
    }
    if !saw_id {
        out.push(format!("id {entry_id}"));
    }
    if !saw_options {
        out.push(format!("options ro rootflags=subvol={subvol}"));
    }
    let mut text = out.join("\n");
    text.push('\n');
    text
}

/// Synchronizes `<boot_root>/loader/entries/<machine-id>-0-blaze-snap-<id>.conf` entries for
/// retained `Good`/`Trial` generations so GRUB/BLS snapshots always sort below live kernels,
/// mount read-only (`ro`), mask offline-update units, and point at pinned kernel archives.
pub fn sync_snapshot_bls_entries(
    target_root: &Path,
    boot_root: &Path,
    cur_subvol: Option<&str>,
    store: &GenerationStore,
) -> Result<(), BootStateError> {
    let skip_snap_dir_probe = cur_subvol.is_some_and(|c| {
        let trimmed = c.trim_start_matches('/');
        trimmed.contains(".blaze-snapshots/")
            || trimmed.contains(".snapshots/")
            || trimmed.starts_with("root_old_")
            || trimmed.starts_with("root.before-rollback-")
    });
    sync_snapshot_bls_entries_with_options(
        target_root,
        boot_root,
        cur_subvol,
        store,
        skip_snap_dir_probe,
    )
}

/// Synchronizes snapshot BLS entries with explicit `booted_from_snapshot` awareness.
/// When `booted_from_snapshot` is true, `<target_root>/.blaze-snapshots` is an empty Btrfs
/// nested-subvolume stub on disk, so disk-directory filtering is skipped to avoid deleting
/// valid `*-0-blaze-snap-*.conf` BLS entries during snapshot-boot rollback.
pub fn sync_snapshot_bls_entries_with_options(
    target_root: &Path,
    boot_root: &Path,
    cur_subvol: Option<&str>,
    store: &GenerationStore,
    booted_from_snapshot: bool,
) -> Result<(), BootStateError> {
    let entries_dir = boot_root.join("loader/entries");
    if !entries_dir.is_dir() {
        return Ok(());
    }
    let index = store.load_index()?;
    let mut valid_ids: HashSet<String> = HashSet::new();

    for summary in &index.generations {
        let retained = matches!(summary.status, GenerationStatus::Good | GenerationStatus::Trial)
            && summary.layout_version == index.layout_version;
        if !retained {
            continue;
        }
        let Ok(manifest) = store.load_manifest(&summary.id) else {
            continue;
        };
        let short = short_snapshot_name(&manifest.root_snapshot);
        if !booted_from_snapshot && !target_root.join(".blaze-snapshots").join(short).is_dir() {
            continue;
        }
        let gen_dir = archive_root(boot_root).join(&summary.id);
        let pinned_entry = gen_dir.join("boot-entry.conf");
        if !pinned_entry.is_file() {
            continue;
        }

        let subvol_opt = match cur_subvol {
            None | Some("") => format!(".blaze-snapshots/{short}"),
            Some(c) if c.starts_with(".blaze-snapshots/") || c.starts_with(".snapshots/") => {
                format!(".blaze-snapshots/{short}")
            }
            Some(c) if c.contains("/.blaze-snapshots/") || c.contains("/.snapshots/") => {
                let base = c
                    .split("/.blaze-snapshots/")
                    .next()
                    .and_then(|s| s.split("/.snapshots/").next())
                    .unwrap_or("")
                    .trim_matches('/');
                let norm_base = if base.starts_with("root_old_") || base.starts_with("root.before-rollback-") {
                    "root"
                } else {
                    base
                };
                if norm_base.is_empty() {
                    format!(".blaze-snapshots/{short}")
                } else {
                    format!("{norm_base}/.blaze-snapshots/{short}")
                }
            }
            Some(c) => {
                let trimmed = c.trim_start_matches('/');
                let norm = if trimmed.starts_with("root_old_") || trimmed.starts_with("root.before-rollback-") {
                    "root"
                } else {
                    trimmed
                };
                format!("{norm}/.blaze-snapshots/{short}")
            }
        };

        let entry_id = snapshot_bls_entry_id(target_root, &summary.id);
        let raw = fs::read_to_string(&pinned_entry)?;
        let kver = manifest.active_kernel.as_deref().unwrap_or("unknown");
        let mut lines = Vec::new();
        let mut saw_version = false;
        let mut saw_id = false;
        let mut saw_opts = false;
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("title ") {
                lines.push(format!("title Blaze snapshot {} (kernel {kver})", summary.id));
            } else if trimmed.starts_with("version ") {
                saw_version = true;
                lines.push(format!("version 0-blaze-snap-{}", summary.id));
            } else if trimmed.starts_with("id ") {
                saw_id = true;
                lines.push(format!("id {entry_id}"));
            } else if trimmed.starts_with("options ") {
                saw_opts = true;
                lines.push(rewrite_snapshot_readonly_options(trimmed, &subvol_opt));
            } else {
                lines.push(line.to_owned());
            }
        }
        if !saw_version {
            lines.push(format!("version 0-blaze-snap-{}", summary.id));
        }
        if !saw_opts {
            lines.push(format!(
                "options ro rootflags=subvol={subvol_opt} systemd.mask=dnf5-offline-transaction.service systemd.mask=dnf-system-upgrade.service systemd.mask=packagekit-offline-update.service"
            ));
        }
        if !saw_id {
            lines.push(format!("id {entry_id}"));
        }

        let file_name = format!("{entry_id}.conf");
        let dst = entries_dir.join(&file_name);
        let mut tmp = NamedTempFile::new_in(&entries_dir)?;
        tmp.write_all(lines.join("\n").as_bytes())?;
        tmp.write_all(b"\n")?;
        fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o644))?;
        tmp.as_file().sync_all()?;
        tmp.persist(&dst).map_err(|e| BootStateError::Io(e.error))?;
        valid_ids.insert(file_name);
    }

    if let Ok(rd) = fs::read_dir(&entries_dir) {
        for entry in rd.flatten() {
            let Some(fname) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let is_blaze_snap = fname.starts_with("blaze-snap-")
                || fname.starts_with("0-blaze-snap-")
                || fname.contains("-0-blaze-snap-");
            if is_blaze_snap && fname.ends_with(".conf") && !valid_ids.contains(&fname) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::resolve_snapshot_source_rel;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn resolve_snapshot_source_prefers_cur_subvol_and_strips_prefix_on_fallback() {
        let tmp = TempDir::new().unwrap();
        let mnt = tmp.path();

        // 1. Snapshot directly inside cur_subvol/.blaze-snapshots/<short>
        let direct = mnt.join("root/.blaze-snapshots/gen-a");
        fs::create_dir_all(&direct).unwrap();
        assert_eq!(
            resolve_snapshot_source_rel(mnt, "root", "root", "gen-a"),
            Some((true, ".blaze-snapshots/gen-a".to_owned()))
        );

        // 2. Top-level .blaze-snapshots/<short>
        let top = mnt.join(".blaze-snapshots/gen-top");
        fs::create_dir_all(&top).unwrap();
        assert_eq!(
            resolve_snapshot_source_rel(mnt, "root", "root", "gen-top"),
            Some((false, ".blaze-snapshots/gen-top".to_owned()))
        );

        // 3. Nested .snapshots/<short>
        let legacy = mnt.join("root/.snapshots/gen-leg");
        fs::create_dir_all(&legacy).unwrap();
        assert_eq!(
            resolve_snapshot_source_rel(mnt, "root", "root", "gen-leg"),
            Some((true, ".snapshots/gen-leg".to_owned()))
        );

        // 4. Fallback when root_subvol itself is a deeper nested snapshot under cur_subvol/
        //    (so branch 1 misses!) AND matches `short`: MUST set inside_cur=true and strip
        //    "alt_root/" so renaming `mnt/alt_root` -> `mnt/alt_root_old_*` stays valid.
        let nested_booted = mnt.join("alt_root/sub/.blaze-snapshots/gen-nested");
        fs::create_dir_all(&nested_booted).unwrap();
        assert_eq!(
            resolve_snapshot_source_rel(
                mnt,
                "alt_root",
                "alt_root/sub/.blaze-snapshots/gen-nested/",
                "gen-nested",
            ),
            Some((true, "sub/.blaze-snapshots/gen-nested".to_owned()))
        );
        // Legacy .snapshots/ nested fallback also strips cur_subvol prefix.
        let legacy_nested = mnt.join("alt_root/sub/.snapshots/gen-leg2");
        fs::create_dir_all(&legacy_nested).unwrap();
        assert_eq!(
            resolve_snapshot_source_rel(
                mnt,
                "alt_root",
                "alt_root/sub/.snapshots/gen-leg2",
                "gen-leg2",
            ),
            Some((true, "sub/.snapshots/gen-leg2".to_owned()))
        );
        // If cur_subvol differs from prefix in root_subvol, keep inside_cur=false.
        assert_eq!(
            resolve_snapshot_source_rel(
                mnt,
                "root",
                "alt_root/sub/.blaze-snapshots/gen-nested",
                "gen-nested",
            ),
            Some((false, "alt_root/sub/.blaze-snapshots/gen-nested".to_owned()))
        );

        // 5. Booted snapshot must NOT satisfy a lookup for a different missing target.
        assert_eq!(
            resolve_snapshot_source_rel(
                mnt,
                "root",
                "root/.blaze-snapshots/gen-a",
                "gen-missing-stranded",
            ),
            None
        );
    }
}
