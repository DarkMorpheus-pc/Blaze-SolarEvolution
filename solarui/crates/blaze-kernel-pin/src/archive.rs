//! `/boot/blaze-generations/<gen_id>/` hardlink pinning, donor tamper healing, and GC pruning.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use blaze_generations::error::RegistryError;
use blaze_generations::gc::GcPolicy;
use blaze_generations::manifest::{validate_gen_id, GenerationStatus, KernelArtifact};
use blaze_generations::registry::{resolve_root as resolve_default_gen_root, GenerationStore};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::bls::render_pinned_bls_entry;
use crate::budget::statvfs_bavail_bytes;
use crate::error::PinError;

/// Archive directory inside `/boot` holding generation-pinned kernel artifacts.
pub const ARCHIVE_SUBDIR: &str = "blaze-generations";
const ARTIFACTS_FILE: &str = "artifacts.json";
const BOOT_ENTRY_FILE: &str = "boot-entry.conf";
const LOCK_FILE: &str = ".lock";
const SHA256SUM_BIN: &str = "/usr/bin/sha256sum";

/// Method used to store an archived artifact inside `/boot/blaze-generations/<gen_id>/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PinMode {
    Hardlink,
    Copy,
}

/// On-disk metadata & integrity record for one archived kernel or initramfs file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchivedFileRecord {
    pub filename: String,
    pub sha256: String,
    pub dev: u64,
    pub ino: u64,
    pub size: u64,
    pub mode: PinMode,
}

/// Metadata stored in `/boot/blaze-generations/<gen_id>/artifacts.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactsRecord {
    pub schema_version: u32,
    pub generation_id: String,
    pub kernel_version: String,
    pub pinned_at: String,
    pub bls_entry_id: String,
    pub vmlinuz: ArchivedFileRecord,
    pub initramfs: ArchivedFileRecord,
    pub warnings: Vec<String>,
}

/// Options shared across kernel pinning, verification, driver-gate, and GC commands.
#[derive(Debug, Clone)]
pub struct PinOptions {
    pub target_root: PathBuf,
    pub boot_root: PathBuf,
    pub gen_root: Option<PathBuf>,
    pub state_dir: PathBuf,
}

impl Default for PinOptions {
    fn default() -> Self {
        Self {
            target_root: PathBuf::from("/"),
            boot_root: PathBuf::from("/boot"),
            gen_root: None,
            state_dir: PathBuf::from("/var/lib/blaze/dracut-state"),
        }
    }
}

/// Verification result for one archived generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerifyOutcome {
    Verified,
    RepairedViaCopy,
}

/// Verification report returned by `verify`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifyReport {
    pub generation_id: String,
    pub kernel_version: String,
    pub outcome: VerifyOutcome,
    pub warnings: Vec<String>,
}

/// Summary report emitted by `pre-transaction`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreTransactionReport {
    pub pinned_generations: Vec<String>,
    pub verified_generations: Vec<String>,
    pub repaired_generations: Vec<String>,
    pub skipped_generations: Vec<String>,
}

/// Summary report emitted by `gc`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootGcReport {
    pub dry_run: bool,
    pub deleted_generations: Vec<String>,
    pub orphan_archives_deleted: Vec<String>,
    pub kept_generations: Vec<String>,
    pub skipped_legacy: Vec<String>,
    pub estimated_reclaim_bytes: u64,
    pub boot_free_before_bytes: u64,
    pub boot_free_after_bytes: u64,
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

fn is_privileged_live_path(path: &Path, default_live: &Path) -> bool {
    if normalize_lexical(path) == default_live {
        return true;
    }
    matches!(fs::canonicalize(path), Ok(c) if c == default_live)
}

/// Enforces `euid == 0` when mutating live system `/boot` or `/`.
pub fn ensure_mutate_allowed_for_euid(opts: &PinOptions, euid: u32) -> Result<(), PinError> {
    if (is_privileged_live_path(&opts.boot_root, Path::new("/boot"))
        || is_privileged_live_path(&opts.target_root, Path::new("/")))
        && euid != 0
    {
        return Err(PinError::PermissionDenied(opts.boot_root.clone()));
    }
    Ok(())
}

fn ensure_mutate_allowed(opts: &PinOptions) -> Result<(), PinError> {
    let euid = unsafe { libc::geteuid() };
    ensure_mutate_allowed_for_euid(opts, euid)
}

/// Resolves the `blaze-generations` registry root directory.
pub fn resolve_gen_root(opts: &PinOptions) -> PathBuf {
    if let Some(ref p) = opts.gen_root {
        return p.clone();
    }
    if is_privileged_live_path(&opts.target_root, Path::new("/")) {
        return resolve_default_gen_root(None);
    }
    opts.target_root.join("var/lib/blaze/generations")
}

/// Returns `<boot_root>/blaze-generations`.
pub fn archive_root(boot_root: &Path) -> PathBuf {
    boot_root.join(ARCHIVE_SUBDIR)
}

/// Computes lowercase SHA-256 hex digest of `path` using `/usr/bin/sha256sum -- <path>`.
pub fn sha256_file(path: &Path) -> Result<String, PinError> {
    let output = Command::new(SHA256SUM_BIN)
        .arg("--")
        .arg(path)
        .output()
        .map_err(|e| PinError::CommandFailed {
            cmd: SHA256SUM_BIN.into(),
            reason: e.to_string(),
        })?;
    if !output.status.success() {
        return Err(PinError::CommandFailed {
            cmd: SHA256SUM_BIN.into(),
            reason: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let digest = stdout
        .split_whitespace()
        .next()
        .ok_or_else(|| PinError::CommandFailed {
            cmd: SHA256SUM_BIN.into(),
            reason: "empty stdout".into(),
        })?;
    if digest.len() != 64 || !digest.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')) {
        return Err(PinError::CommandFailed {
            cmd: SHA256SUM_BIN.into(),
            reason: format!("unexpected digest format: {digest}"),
        });
    }
    Ok(digest.to_owned())
}

pub(crate) struct ArchiveLock {
    _file: File,
}

impl ArchiveLock {
    pub(crate) fn acquire_exclusive(boot_root: &Path) -> Result<Self, PinError> {
        let dir = archive_root(boot_root);
        fs::create_dir_all(&dir)?;
        let lock_path = dir.join(LOCK_FILE);
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .mode(0o600)
            .open(&lock_path)?;
        let fd = file.as_raw_fd();
        loop {
            let rc = unsafe { libc::flock(fd, libc::LOCK_EX) };
            if rc == 0 {
                return Ok(Self { _file: file });
            }
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() != Some(libc::EINTR) {
                return Err(PinError::Io(err));
            }
        }
    }
}

fn sync_dir(dir: &Path) -> Result<(), PinError> {
    let handle = File::open(dir)?;
    handle.sync_all()?;
    Ok(())
}

fn atomic_write_bytes(path: &Path, bytes: &[u8], mode: u32) -> Result<(), PinError> {
    let parent = path
        .parent()
        .ok_or_else(|| PinError::Validation(format!("missing parent for {}", path.display())))?;
    fs::create_dir_all(parent)?;
    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    fs::set_permissions(tmp.path(), fs::Permissions::from_mode(mode))?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| PinError::Io(e.error))?;
    sync_dir(parent)?;
    Ok(())
}

fn atomic_write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), PinError> {
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|e| PinError::Validation(format!("serialize JSON {}: {e}", path.display())))?;
    let mut out = bytes;
    out.push(b'\n');
    atomic_write_bytes(path, &out, 0o644)
}

fn store_artifact_file(
    src: &Path,
    dst_dir: &Path,
    filename: &str,
    force_copy: bool,
) -> Result<ArchivedFileRecord, PinError> {
    if !src.is_file() {
        return Err(PinError::ArtifactMissing {
            path: src.to_path_buf(),
            reason: "source kernel artifact does not exist".into(),
        });
    }

    let src_meta = fs::metadata(src)?;
    let src_sha = sha256_file(src)?;
    let dst = dst_dir.join(filename);
    fs::create_dir_all(dst_dir)?;

    let mut actual_mode = if force_copy {
        PinMode::Copy
    } else {
        PinMode::Hardlink
    };

    if dst.exists() {
        let cur_meta = fs::metadata(&dst)?;
        if !force_copy
            && cur_meta.dev() == src_meta.dev()
            && cur_meta.ino() == src_meta.ino()
            && sha256_file(&dst).ok().as_deref() == Some(src_sha.as_str())
        {
            return Ok(ArchivedFileRecord {
                filename: filename.to_owned(),
                sha256: src_sha,
                dev: cur_meta.dev(),
                ino: cur_meta.ino(),
                size: cur_meta.len(),
                mode: PinMode::Hardlink,
            });
        }
    }

    // Stage into temp path in same directory before atomic rename over `dst`.
    let tmp = NamedTempFile::new_in(dst_dir)?;
    let tmp_path = tmp.path().to_path_buf();
    drop(tmp);

    let stage_res = (|| -> Result<(), PinError> {
        if !force_copy && fs::hard_link(src, &tmp_path).is_err() {
            actual_mode = PinMode::Copy;
        }
        if actual_mode == PinMode::Copy {
            fs::copy(src, &tmp_path)?;
            let f = File::open(&tmp_path)?;
            f.sync_all()?;
        }
        fs::rename(&tmp_path, &dst)?;
        Ok(())
    })();
    if let Err(err) = stage_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    sync_dir(dst_dir)?;

    let dst_meta = fs::metadata(&dst)?;
    let dst_sha = sha256_file(&dst)?;
    if dst_sha != src_sha {
        let _ = fs::remove_file(&dst);
        return Err(PinError::IntegrityMismatch {
            gen_id: dst_dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("unknown")
                .to_owned(),
            artifact: filename.to_owned(),
            reason: "archived SHA-256 diverged during staging".into(),
        });
    }

    Ok(ArchivedFileRecord {
        filename: filename.to_owned(),
        sha256: dst_sha,
        dev: dst_meta.dev(),
        ino: dst_meta.ino(),
        size: dst_meta.len(),
        mode: actual_mode,
    })
}

fn find_verified_sibling_artifact(
    boot_root: &Path,
    gen_id_skip: &str,
    kver: &str,
    is_vmlinuz: bool,
) -> Option<PathBuf> {
    let arch = archive_root(boot_root);
    let mut dirs: Vec<PathBuf> = fs::read_dir(&arch)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|ft| ft.is_dir()))
        .map(|e| e.path())
        .collect();
    dirs.sort();

    for d in dirs {
        if d.file_name().and_then(|n| n.to_str()) == Some(gen_id_skip) {
            continue;
        }
        let rec_path = d.join(ARTIFACTS_FILE);
        let Ok(raw) = fs::read(&rec_path) else {
            continue;
        };
        let Ok(rec) = serde_json::from_slice::<ArtifactsRecord>(&raw) else {
            continue;
        };
        if rec.kernel_version != kver {
            continue;
        }
        let file_rec = if is_vmlinuz {
            &rec.vmlinuz
        } else {
            &rec.initramfs
        };
        let candidate = d.join(&file_rec.filename);
        if candidate.is_file() && sha256_file(&candidate).ok().as_deref() == Some(file_rec.sha256.as_str()) {
            return Some(candidate);
        }
    }
    None
}

fn resolve_artifact_sources(
    opts: &PinOptions,
    gen_id: &str,
    kver: &str,
) -> Result<(PathBuf, PathBuf), PinError> {
    let vmlinuz_name = format!("vmlinuz-{kver}");
    let initramfs_name = format!("initramfs-{kver}.img");

    let boot_vmlinuz = opts.boot_root.join(&vmlinuz_name);
    let vmlinuz_src = if boot_vmlinuz.is_file() {
        boot_vmlinuz
    } else if let Some(sib) = find_verified_sibling_artifact(&opts.boot_root, gen_id, kver, true) {
        sib
    } else {
        let mod_vmlinuz = opts.target_root.join(format!("lib/modules/{kver}/vmlinuz"));
        let usr_mod_vmlinuz = opts.target_root.join(format!("usr/lib/modules/{kver}/vmlinuz"));
        if mod_vmlinuz.is_file() {
            mod_vmlinuz
        } else if usr_mod_vmlinuz.is_file() {
            usr_mod_vmlinuz
        } else {
            return Err(PinError::ArtifactMissing {
                path: boot_vmlinuz,
                reason: format!("no vmlinuz found for kernel {kver}"),
            });
        }
    };

    let boot_initramfs = opts.boot_root.join(&initramfs_name);
    let initramfs_src = if boot_initramfs.is_file() {
        boot_initramfs
    } else if let Some(sib) = find_verified_sibling_artifact(&opts.boot_root, gen_id, kver, false) {
        sib
    } else {
        return Err(PinError::ArtifactMissing {
            path: boot_initramfs,
            reason: format!("no initramfs found for kernel {kver}"),
        });
    };

    Ok((vmlinuz_src, initramfs_src))
}

fn recorded_artifact_display_path(boot_root: &Path, gen_id: &str, filename: &str) -> String {
    if is_privileged_live_path(boot_root, Path::new("/boot")) {
        format!("/boot/{ARCHIVE_SUBDIR}/{gen_id}/{filename}")
    } else {
        archive_root(boot_root)
            .join(gen_id)
            .join(filename)
            .display()
            .to_string()
    }
}

fn pin_generation_locked(
    opts: &PinOptions,
    gen_id: &str,
    kver: &str,
    force_copy: bool,
) -> Result<ArtifactsRecord, PinError> {
    validate_gen_id(gen_id)?;
    if kver.trim().is_empty() || kver.contains('/') || kver.contains("..") {
        return Err(PinError::Validation(format!("invalid kernel version '{kver}'")));
    }

    let (vmlinuz_src, initramfs_src) = resolve_artifact_sources(opts, gen_id, kver)?;
    let gen_dir = archive_root(&opts.boot_root).join(gen_id);
    fs::create_dir_all(&gen_dir)?;

    let vmlinuz_name = format!("vmlinuz-{kver}");
    let initramfs_name = format!("initramfs-{kver}.img");

    let vmlinuz_rec = store_artifact_file(&vmlinuz_src, &gen_dir, &vmlinuz_name, force_copy)?;
    let initramfs_rec = store_artifact_file(&initramfs_src, &gen_dir, &initramfs_name, force_copy)?;

    let (bls_entry_id, bls_conf) =
        render_pinned_bls_entry(&opts.boot_root, &opts.target_root, gen_id, kver)?;
    atomic_write_bytes(&gen_dir.join(BOOT_ENTRY_FILE), bls_conf.as_bytes(), 0o644)?;

    let mut warnings = Vec::new();
    if force_copy {
        warnings.push("pinned via isolated copy (force_copy)".into());
    } else if vmlinuz_rec.mode == PinMode::Copy || initramfs_rec.mode == PinMode::Copy {
        warnings.push("pinned via copy fallback (hardlink unavailable across filesystems/donors)".into());
    }

    let record = ArtifactsRecord {
        schema_version: 1,
        generation_id: gen_id.to_owned(),
        kernel_version: kver.to_owned(),
        pinned_at: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        bls_entry_id: bls_entry_id.clone(),
        vmlinuz: vmlinuz_rec.clone(),
        initramfs: initramfs_rec.clone(),
        warnings,
    };
    atomic_write_json(&gen_dir.join(ARTIFACTS_FILE), &record)?;

    // Synchronize Manifest metadata in GenerationStore when generation exists there.
    let gen_root = resolve_gen_root(opts);
    if gen_root.join("registry.json").is_file() {
        let store = GenerationStore::new(gen_root);
        match store.load_manifest(gen_id) {
            Ok(_) => {
                let art = KernelArtifact {
                    version: kver.to_owned(),
                    vmlinuz_path: recorded_artifact_display_path(
                        &opts.boot_root,
                        gen_id,
                        &vmlinuz_name,
                    ),
                    vmlinuz_sha256: vmlinuz_rec.sha256.clone(),
                    initramfs_path: recorded_artifact_display_path(
                        &opts.boot_root,
                        gen_id,
                        &initramfs_name,
                    ),
                    initramfs_sha256: initramfs_rec.sha256.clone(),
                    bls_entry_id,
                };
                store.update_kernel_artifacts(gen_id, Some(kver.to_owned()), vec![art], None)?;
            }
            Err(RegistryError::NotFound(_)) => {}
            Err(e) => return Err(e.into()),
        }
    }

    Ok(record)
}

/// Pins `kver` into `<boot_root>/blaze-generations/<gen_id>/` using hardlinks (or copy fallback).
pub fn pin_generation(
    opts: &PinOptions,
    gen_id: &str,
    kver: &str,
    force_copy: bool,
) -> Result<ArtifactsRecord, PinError> {
    ensure_mutate_allowed(opts)?;
    let _lock = ArchiveLock::acquire_exclusive(&opts.boot_root)?;
    pin_generation_locked(opts, gen_id, kver, force_copy)
}

fn find_clean_donor(
    opts: &PinOptions,
    gen_id: &str,
    kver: &str,
    filename: &str,
    expected_sha: &str,
    is_vmlinuz: bool,
) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    let boot_cand = opts.boot_root.join(filename);
    if boot_cand.is_file() {
        candidates.push(boot_cand);
    }
    if is_vmlinuz {
        candidates.push(opts.target_root.join(format!("lib/modules/{kver}/vmlinuz")));
        candidates.push(opts.target_root.join(format!("usr/lib/modules/{kver}/vmlinuz")));
        for snap_base in [".blaze-snapshots", ".snapshots"] {
            let base = opts.target_root.join(snap_base);
            if let Ok(rd) = fs::read_dir(&base) {
                for entry in rd.flatten() {
                    candidates.push(entry.path().join(format!("usr/lib/modules/{kver}/vmlinuz")));
                    candidates.push(entry.path().join(format!("lib/modules/{kver}/vmlinuz")));
                }
            }
        }
    }

    let arch = archive_root(&opts.boot_root);
    if let Ok(rd) = fs::read_dir(&arch) {
        for entry in rd.flatten() {
            if entry.file_name().to_str() == Some(gen_id) {
                continue;
            }
            candidates.push(entry.path().join(filename));
        }
    }

    for cand in candidates {
        if cand.is_file() && sha256_file(&cand).ok().as_deref() == Some(expected_sha) {
            return Some(cand);
        }
    }
    None
}

#[derive(Default, Clone, Copy)]
struct SingleVerifyStatus {
    repaired_via_copy: bool,
    metadata_updated: bool,
}

fn verify_or_repair_single(
    opts: &PinOptions,
    gen_dir: &Path,
    gen_id: &str,
    kver: &str,
    rec: &mut ArchivedFileRecord,
    is_vmlinuz: bool,
    warnings: &mut Vec<String>,
) -> Result<SingleVerifyStatus, PinError> {
    let file_path = gen_dir.join(&rec.filename);
    let meta = fs::symlink_metadata(&file_path).ok();
    let is_regular = meta.as_ref().is_some_and(|m| m.file_type().is_file());
    let actual_sha = if is_regular {
        Some(sha256_file(&file_path)?)
    } else {
        None
    };

    if actual_sha.as_deref() == Some(rec.sha256.as_str()) {
        if let Some(m) = meta {
            if m.dev() == rec.dev && m.ino() == rec.ino && m.len() == rec.size {
                return Ok(SingleVerifyStatus::default());
            }
            warnings.push(format!(
                "metadata identity drifted on {} ({}:{} -> {}:{}) while SHA-256 verified intact",
                rec.filename,
                rec.dev,
                rec.ino,
                m.dev(),
                m.ino()
            ));
            rec.dev = m.dev();
            rec.ino = m.ino();
            rec.size = m.len();
            return Ok(SingleVerifyStatus {
                repaired_via_copy: false,
                metadata_updated: true,
            });
        }
        return Ok(SingleVerifyStatus::default());
    }

    // Attempt clean donor copy recovery if external tool mutated hardlink inode in place.
    let Some(donor) = find_clean_donor(opts, gen_id, kver, &rec.filename, &rec.sha256, is_vmlinuz)
    else {
        return Err(PinError::IntegrityMismatch {
            gen_id: gen_id.to_owned(),
            artifact: rec.filename.clone(),
            reason: match actual_sha {
                Some(got) => format!(
                    "on-disk SHA-256 {got} does not match expected {} and no clean donor matched",
                    rec.sha256
                ),
                None => "archived file missing and no clean donor found".into(),
            },
        });
    };

    let repaired = store_artifact_file(&donor, gen_dir, &rec.filename, true)?;
    *rec = repaired;
    warnings.push(format!(
        "in-place tamper/missing detected on {}; repaired via isolated copy from {}",
        rec.filename,
        donor.display()
    ));
    Ok(SingleVerifyStatus {
        repaired_via_copy: true,
        metadata_updated: true,
    })
}

fn verify_or_repair_locked(opts: &PinOptions, gen_id: &str) -> Result<VerifyReport, PinError> {
    validate_gen_id(gen_id)?;
    let gen_dir = archive_root(&opts.boot_root).join(gen_id);
    let rec_path = gen_dir.join(ARTIFACTS_FILE);
    if !rec_path.is_file() {
        return Err(PinError::ArtifactMissing {
            path: rec_path,
            reason: format!("generation '{gen_id}' is not pinned in archive"),
        });
    }
    if !gen_dir.join(BOOT_ENTRY_FILE).is_file() {
        return Err(PinError::ArtifactMissing {
            path: gen_dir.join(BOOT_ENTRY_FILE),
            reason: "boot-entry.conf missing from archive".into(),
        });
    }

    let raw = fs::read(&rec_path)?;
    let mut record: ArtifactsRecord = serde_json::from_slice(&raw)
        .map_err(|e| PinError::Validation(format!("parse {}: {e}", rec_path.display())))?;

    let mut warnings = record.warnings.clone();
    let kver = record.kernel_version.clone();
    let st_v = verify_or_repair_single(
        opts,
        &gen_dir,
        gen_id,
        &kver,
        &mut record.vmlinuz,
        true,
        &mut warnings,
    )?;
    let st_i = verify_or_repair_single(
        opts,
        &gen_dir,
        gen_id,
        &kver,
        &mut record.initramfs,
        false,
        &mut warnings,
    )?;

    if st_v.metadata_updated || st_i.metadata_updated {
        record.warnings = warnings.clone();
        atomic_write_json(&rec_path, &record)?;
    }
    let outcome = if st_v.repaired_via_copy || st_i.repaired_via_copy {
        VerifyOutcome::RepairedViaCopy
    } else {
        VerifyOutcome::Verified
    };

    Ok(VerifyReport {
        generation_id: gen_id.to_owned(),
        kernel_version: record.kernel_version,
        outcome,
        warnings,
    })
}

/// Verifies integrity of pinned generation artifacts, healing via isolated copy if a clean donor exists.
pub fn verify_or_repair_pinned(opts: &PinOptions, gen_id: &str) -> Result<VerifyReport, PinError> {
    ensure_mutate_allowed(opts)?;
    let _lock = ArchiveLock::acquire_exclusive(&opts.boot_root)?;
    verify_or_repair_locked(opts, gen_id)
}

/// Runs BEFORE `dnf5` deletes old kernels (`installonly_limit=3`), verifying already-pinned retained
/// generations and pinning any retained `good`/`trial`/`pinned` generation not yet archived.
pub fn pin_retained_pre_transaction(
    opts: &PinOptions,
    fallback_kver: Option<&str>,
) -> Result<PreTransactionReport, PinError> {
    ensure_mutate_allowed(opts)?;
    let _lock = ArchiveLock::acquire_exclusive(&opts.boot_root)?;

    let gen_root = resolve_gen_root(opts);
    if !gen_root.join("registry.json").is_file() {
        return Ok(PreTransactionReport {
            pinned_generations: Vec::new(),
            verified_generations: Vec::new(),
            repaired_generations: Vec::new(),
            skipped_generations: Vec::new(),
        });
    }

    let store = GenerationStore::new(gen_root);
    let index = store.load_index()?;

    let mut pinned_generations = Vec::new();
    let mut verified_generations = Vec::new();
    let mut repaired_generations = Vec::new();
    let mut skipped_generations = Vec::new();

    for summary in &index.generations {
        let retained = matches!(summary.status, GenerationStatus::Good | GenerationStatus::Trial)
            || summary.pinned
            || index.active_good_id.as_deref() == Some(summary.id.as_str())
            || index.current_boot_id.as_deref() == Some(summary.id.as_str());
        if !retained {
            skipped_generations.push(summary.id.clone());
            continue;
        }

        let gen_dir = archive_root(&opts.boot_root).join(&summary.id);
        if gen_dir.join(ARTIFACTS_FILE).is_file() {
            let vrep = verify_or_repair_locked(opts, &summary.id)?;
            match vrep.outcome {
                VerifyOutcome::Verified => verified_generations.push(summary.id.clone()),
                VerifyOutcome::RepairedViaCopy => repaired_generations.push(summary.id.clone()),
            }
            continue;
        }

        let manifest = store.load_manifest(&summary.id)?;
        let target_kver = manifest
            .active_kernel
            .or_else(|| manifest.artifacts.first().map(|a| a.version.clone()))
            .or_else(|| fallback_kver.map(str::to_owned));

        let Some(kver) = target_kver else {
            skipped_generations.push(summary.id.clone());
            continue;
        };

        pin_generation_locked(opts, &summary.id, &kver, false)?;
        pinned_generations.push(summary.id.clone());
    }

    Ok(PreTransactionReport {
        pinned_generations,
        verified_generations,
        repaired_generations,
        skipped_generations,
    })
}

fn estimate_reclaimed_bytes(archive_dirs: &[PathBuf]) -> u64 {
    let mut inode_counts: HashMap<(u64, u64), (u64, u64, u64)> = HashMap::new();
    for dir in archive_dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            let key = (meta.dev(), meta.ino());
            let entry = inode_counts
                .entry(key)
                .or_insert((0, meta.nlink(), meta.len()));
            entry.0 += 1;
        }
    }

    inode_counts
        .into_values()
        .filter(|(unlink_cnt, total_nlink, _)| *unlink_cnt >= *total_nlink)
        .map(|(_, _, size)| size)
        .sum()
}

/// Computes `gc_plan` on `GenerationStore`, unlinks pruned `<boot_root>/blaze-generations/<id>`
/// archives plus orphan directories, deletes pruned records from `GenerationStore`, and reports
/// reclaimed `/boot` free space.
pub fn gc_prune(
    opts: &PinOptions,
    policy: GcPolicy,
    dry_run: bool,
) -> Result<BootGcReport, PinError> {
    if !dry_run {
        ensure_mutate_allowed(opts)?;
    }
    let _lock = if dry_run {
        None
    } else {
        Some(ArchiveLock::acquire_exclusive(&opts.boot_root)?)
    };

    let gen_root = resolve_gen_root(opts);
    let store = GenerationStore::new(gen_root);
    let index = store.load_index()?;
    let plan = store.gc_plan(policy)?;

    let known_ids: HashSet<String> = index.generations.iter().map(|g| g.id.clone()).collect();
    let arch_root = archive_root(&opts.boot_root);

    let mut delete_ids: Vec<String> = plan.delete.iter().map(|d| d.id.clone()).collect();
    delete_ids.sort();

    let mut orphan_names = Vec::new();
    if arch_root.is_dir() {
        for entry in fs::read_dir(&arch_root)? {
            let entry = entry?;
            if !entry.file_type().is_ok_and(|ft| ft.is_dir()) {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !known_ids.contains(&name) {
                orphan_names.push(name);
            }
        }
        orphan_names.sort();
    }

    let mut dirs_to_remove: Vec<PathBuf> = delete_ids.iter().map(|id| arch_root.join(id)).collect();
    for orph in &orphan_names {
        dirs_to_remove.push(arch_root.join(orph));
    }

    let estimated_reclaim_bytes = estimate_reclaimed_bytes(&dirs_to_remove);
    let boot_free_before_bytes = statvfs_bavail_bytes(&opts.boot_root).unwrap_or(0);

    if !dry_run {
        for id in &delete_ids {
            // Delete metadata record BEFORE unlinking /boot/blaze-generations/<id>/ so a
            // refused/failed registry mutation never leaves an archived generation unpinned.
            store.delete_generation(id)?;
            let dir = arch_root.join(id);
            if dir.exists() {
                fs::remove_dir_all(&dir)?;
            }
        }
        for orph in &orphan_names {
            let dir = arch_root.join(orph);
            if dir.exists() {
                fs::remove_dir_all(&dir)?;
            }
        }
        if arch_root.is_dir() {
            sync_dir(&arch_root)?;
        }
    }

    let boot_free_after_bytes = if dry_run {
        boot_free_before_bytes.saturating_add(estimated_reclaim_bytes)
    } else {
        statvfs_bavail_bytes(&opts.boot_root).unwrap_or(boot_free_before_bytes)
    };

    Ok(BootGcReport {
        dry_run,
        deleted_generations: delete_ids,
        orphan_archives_deleted: orphan_names,
        kept_generations: plan.keep.into_iter().map(|d| d.id).collect(),
        skipped_legacy: plan.skipped_legacy.into_iter().map(|d| d.id).collect(),
        estimated_reclaim_bytes,
        boot_free_before_bytes,
        boot_free_after_bytes,
    })
}
