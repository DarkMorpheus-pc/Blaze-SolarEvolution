//! BSM — Blaze Subsystem for macOS ("Portadora macOS").
//!
//! Rootless sibling to `blaze-portadora`, porting the `mxhm11cr/WSM` architecture
//! natively to BlazeOS SolarEvolution (Fedora 45, Linux KVM, `reims-vgpu`/Vulkan,
//! PipeWire, Wayland/Niri).
//!
//! Security & portability invariants:
//! - Hard root-execution block (`ROOT_EXECUTION_BLOCKED` on `euid == 0`).
//! - Dynamic `$HOME` / `$XDG_*` path resolution (zero hardcoded user paths).
//! - Local control & compositor IPC via `0600` UNIX domain sockets verified with `SO_PEERCRED`.
//! - Zero Apple software or OpenCore binaries bundled in source or distributables.

pub mod apps;
pub mod daemon;
pub mod graphics;
pub mod guest_protocol;
pub mod guest_scripts;
pub mod host_probe;
pub mod provisioner;
pub mod qmp;
pub mod runtime_host;
pub mod streamer;
pub mod toolchain;
pub mod vnc;
pub mod webdav;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use solar_common::persistence::atomic_write;
use std::env;
use std::fs::{self, DirBuilder, OpenOptions};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};

/// Canonical error emitted whenever BSM is invoked as root (`euid == 0`).
pub const ROOT_EXECUTION_BLOCKED_MSG: &str =
    "BSM (Portadora macOS): ROOT_EXECUTION_BLOCKED — BSM is designed to run rootless. Do not use sudo. Run: bsm <command>";

/// Version identifier of the BlazeOS BSM subsystem.
pub const BSM_VERSION: &str = "0.1.0";

/// Default VM identifier inside `reims-ctl`.
pub const DEFAULT_VM_NAME: &str = "bsm-default";

/// Pure testable helper verifying an effective UID is non-root.
pub fn check_euid_not_root(euid: u32) -> Result<(), String> {
    if euid == 0 {
        return Err(ROOT_EXECUTION_BLOCKED_MSG.to_string());
    }
    Ok(())
}

/// Hard root-execution guard enforced across `bsm`, `bsmd`, `bsmlaunch`, and GTK4 UI.
pub fn require_non_root() -> Result<(), String> {
    // SAFETY: `libc::geteuid()` is a thread-safe, side-effect-free POSIX syscall wrapper.
    let euid = unsafe { libc::geteuid() };
    check_euid_not_root(euid)
}

/// Returns the current process effective UID.
pub fn current_euid() -> u32 {
    // SAFETY: `libc::geteuid()` is side-effect-free.
    unsafe { libc::geteuid() }
}

/// Dynamic XDG paths for BSM. Sensitive directories use mode `0700`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BsmPaths {
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub config_dir: PathBuf,
    pub runtime_dir: PathBuf,
    pub toolchain_dir: PathBuf,
    pub vms_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub icons_dir: PathBuf,
    pub keys_dir: PathBuf,
    pub state_dir: PathBuf,
    pub control_socket: PathBuf,
    pub compositor_socket: PathBuf,
    pub daemon_pid_file: PathBuf,
    pub ssh_key_path: PathBuf,
    pub password_path: PathBuf,
    pub config_file: PathBuf,
    pub apps_file: PathBuf,
    pub setup_state_file: PathBuf,
}

impl BsmPaths {
    /// Resolves all BSM directories strictly from XDG environment variables and `$HOME`.
    pub fn from_env() -> Result<Self> {
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty())
            .context("HOME environment variable is not set")?;

        let data_base = env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".local/share"));
        let cache_base = env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".cache"));
        let config_base = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".config"));
        let runtime_base = env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| PathBuf::from(format!("/tmp/bsm-runtime-{}", current_euid())));

        Ok(Self::from_roots(
            data_base.join("bsm"),
            cache_base.join("bsm"),
            config_base.join("bsm"),
            runtime_base.join("bsm"),
        ))
    }

    /// Builds `BsmPaths` from explicit root directories (ideal for tests and isolated runs).
    pub fn from_roots(
        data_dir: PathBuf,
        cache_dir: PathBuf,
        config_dir: PathBuf,
        runtime_dir: PathBuf,
    ) -> Self {
        let toolchain_dir = data_dir.join("toolchain");
        let vms_dir = data_dir.join("reims-ctl").join("vms");
        let logs_dir = data_dir.join("logs");
        let icons_dir = data_dir.join("icons");
        let keys_dir = data_dir.join("keys");
        let state_dir = data_dir.join("config");
        let control_socket = runtime_dir.join("bsmd.sock");
        let compositor_socket = runtime_dir.join("compositor.sock");
        let daemon_pid_file = runtime_dir.join("bsmd.pid");
        let ssh_key_path = keys_dir.join("bsm_ed25519");
        let password_path = state_dir.join("runtime-password");
        let config_file = config_dir.join("config.toml");
        let apps_file = state_dir.join("apps.json");
        let setup_state_file = state_dir.join("setup-state.json");

        Self {
            data_dir,
            cache_dir,
            config_dir,
            runtime_dir,
            toolchain_dir,
            vms_dir,
            logs_dir,
            icons_dir,
            keys_dir,
            state_dir,
            control_socket,
            compositor_socket,
            daemon_pid_file,
            ssh_key_path,
            password_path,
            config_file,
            apps_file,
            setup_state_file,
        }
    }

    /// Returns the directory for a specific VM name (validated against path traversal).
    pub fn vm_dir(&self, vm_name: &str) -> Result<PathBuf> {
        validate_vm_name(vm_name)?;
        let storage_base = self.effective_data_root();
        Ok(storage_base.join("reims-ctl").join("vms").join(vm_name))
    }

    /// Returns the effective storage root honoring an optional relocated storage path.
    pub fn effective_data_root(&self) -> PathBuf {
        let marker = self.state_dir.join("storage-path.txt");
        if let Ok(text) = fs::read_to_string(marker) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                let p = PathBuf::from(trimmed);
                if p.is_absolute() {
                    return p;
                }
            }
        }
        self.data_dir.clone()
    }

    /// Path to `reims-ctl`'s `XDG_DATA_HOME` directory (keeps BSM isolated from other installs).
    pub fn reims_data_home(&self) -> PathBuf {
        self.effective_data_root()
    }

    /// Path to `reims-ctl`'s `XDG_CACHE_HOME` directory.
    pub fn reims_cache_home(&self) -> PathBuf {
        self.cache_dir.join("reims")
    }

    /// Path to XDG user applications directory (`$XDG_DATA_HOME/applications` or `$HOME/.local/share/applications`).
    pub fn user_applications_dir(&self) -> PathBuf {
        if let Some(xdg) = env::var_os("XDG_DATA_HOME").filter(|p| !p.is_empty()) {
            let p = PathBuf::from(xdg);
            if p.is_absolute() {
                return p.join("applications");
            }
        }
        if let Some(parent) = self.data_dir.parent() {
            return parent.join("applications");
        }
        self.data_dir.join("applications")
    }

    /// Creates all BSM directories with safe permissions and applies Btrfs `nocow` on `vms_dir`.
    pub fn ensure_dirs(&self) -> Result<()> {
        let dirs_0700 = [
            &self.data_dir,
            &self.cache_dir,
            &self.config_dir,
            &self.runtime_dir,
            &self.keys_dir,
            &self.state_dir,
        ];
        for dir in dirs_0700 {
            create_dir_mode(dir, 0o700)?;
        }
        for dir in [
            &self.toolchain_dir,
            &self.vms_dir,
            &self.logs_dir,
            &self.icons_dir,
        ] {
            create_dir_mode(dir, 0o750)?;
        }
        let _ = apply_btrfs_nocow(&self.vms_dir);
        let eff = self.effective_data_root().join("reims-ctl").join("vms");
        if eff != self.vms_dir && eff.parent().is_some_and(Path::exists) {
            let _ = create_dir_mode(&eff, 0o750);
            let _ = apply_btrfs_nocow(&eff);
        }
        Ok(())
    }

    /// Path to `runtime-ready.json` marker created after successful macOS setup.
    pub fn runtime_ready_file(&self) -> PathBuf {
        self.state_dir.join("runtime-ready.json")
    }

    /// Path to `setup-running` lock marker active while provisioning runs.
    pub fn setup_running_file(&self) -> PathBuf {
        self.state_dir.join("setup-running")
    }
}

fn create_dir_mode(path: &Path, mode: u32) -> Result<()> {
    if !path.exists() {
        DirBuilder::new()
            .recursive(true)
            .mode(mode)
            .create(path)
            .with_context(|| format!("failed to create directory {}", path.display()))?;
    }
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
    Ok(())
}

/// Validates a VM name (`^[a-zA-Z0-9._-]{1,64}$`, no leading `-`/`.`, no `..`).
pub fn validate_vm_name(name: &str) -> Result<()> {
    if name.is_empty() || name.len() > 64 {
        bail!("Invalid VM name length: {}", name.len());
    }
    if name.starts_with('-') || name.starts_with('.') || name.contains("..") {
        bail!("Unsafe VM name: '{name}'");
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        bail!("Disallowed characters in VM name: '{name}'");
    }
    Ok(())
}

/// Sets `FS_NOCOW_FL` (`0x0080_0000`) on a directory if the underlying filesystem supports it
/// (prevents severe Btrfs CoW fragmentation on 20–100 GiB `qcow2` macOS disk images).
/// Safely returns `Ok(false)` on filesystems where the ioctl is unsupported.
pub fn apply_btrfs_nocow(dir: &Path) -> Result<bool> {
    const FS_NOCOW_FL: libc::c_long = 0x0080_0000;
    // Linux ioctl request numbers for ext4/btrfs file flags:
    // FS_IOC_GETFLAGS = _IOR('f', 1, long) = 0x8008_6601 on 64-bit Linux
    // FS_IOC_SETFLAGS = _IOW('f', 2, long) = 0x4008_6602 on 64-bit Linux
    #[cfg(target_pointer_width = "64")]
    const FS_IOC_GETFLAGS: libc::c_ulong = 0x8008_6601;
    #[cfg(target_pointer_width = "64")]
    const FS_IOC_SETFLAGS: libc::c_ulong = 0x4008_6602;
    #[cfg(target_pointer_width = "32")]
    const FS_IOC_GETFLAGS: libc::c_ulong = 0x8004_6601;
    #[cfg(target_pointer_width = "32")]
    const FS_IOC_SETFLAGS: libc::c_ulong = 0x4004_6602;

    let file = OpenOptions::new().read(true).open(dir)?;
    let fd = file.as_raw_fd();
    let mut flags: libc::c_long = 0;
    // SAFETY: `fd` is a valid open directory fd and `flags` is a valid stack pointer.
    let rc = unsafe { libc::ioctl(fd, FS_IOC_GETFLAGS, &mut flags) };
    if rc != 0 {
        return Ok(false);
    }
    if (flags & FS_NOCOW_FL) != 0 {
        return Ok(true);
    }
    flags |= FS_NOCOW_FL;
    // SAFETY: `fd` is valid and `flags` holds the updated bitmask.
    let rc_set = unsafe { libc::ioctl(fd, FS_IOC_SETFLAGS, &flags) };
    Ok(rc_set == 0)
}

/// Checks whether the filesystem hosting `path` is Btrfs (`BTRFS_SUPER_MAGIC`).
pub fn is_btrfs_filesystem(path: &Path) -> bool {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    const BTRFS_SUPER_MAGIC: i64 = 0x9123_683e;
    let Ok(cpath) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: `cpath` is NUL-terminated and `st` is properly aligned/zeroed.
    let rc = unsafe { libc::statfs(cpath.as_ptr(), &mut st) };
    if rc != 0 {
        return false;
    }
    (st.f_type as i64) == BTRFS_SUPER_MAGIC
}

/// Graphics backend mode for the macOS guest VM.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum GraphicsMode {
    #[default]
    ReimsVgpu,
    VmwareSvga,
}

impl GraphicsMode {
    pub fn as_reims_str(self) -> &'static str {
        match self {
            Self::ReimsVgpu => "reims-vgpu",
            Self::VmwareSvga => "vmware-svga",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "reims-vgpu" | "reims" | "gpu" | "vulkan" => Some(Self::ReimsVgpu),
            "vmware-svga" | "svga" | "compat" | "compatible" => Some(Self::VmwareSvga),
            _ => None,
        }
    }
}

/// Persistent user configuration for BSM (`~/.config/bsm/config.toml`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BsmConfig {
    pub vm_name: String,
    pub storage_root: Option<PathBuf>,
    pub cpus: u32,
    pub memory_mib: u64,
    pub display_resolution: String,
    pub graphics_mode: GraphicsMode,
    pub vnc_display: u16,
    pub ssh_port: u16,
    pub webdav_enabled: bool,
    pub webdav_port: u16,
    pub shared_folders: Vec<SharedFolderEntry>,
    pub ctrl_as_command: bool,
    pub idle_pause_minutes: u32,
    pub audio_backend: String,
    pub ui_scale: f32,
    pub window_corner_radius: f64,
    pub dedicated_fullscreen: bool,
    pub disk_controller: String,
    pub verbose_logs: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SharedFolderEntry {
    pub alias: String,
    pub host_path: PathBuf,
    #[serde(default, alias = "read_only")]
    pub readonly: bool,
    #[serde(default)]
    pub disabled: bool,
}

impl Default for BsmConfig {
    fn default() -> Self {
        let host_cpus = std::thread::available_parallelism()
            .map(|n| n.get() as u32)
            .unwrap_or(4);
        let default_cpus = (host_cpus / 2).clamp(2, 8);
        let default_shared = default_shared_folders();
        Self {
            vm_name: DEFAULT_VM_NAME.to_string(),
            storage_root: None,
            cpus: default_cpus,
            memory_mib: 6144,
            display_resolution: "1920x1080".to_string(),
            graphics_mode: GraphicsMode::ReimsVgpu,
            vnc_display: 15,
            ssh_port: 2222,
            webdav_enabled: true,
            webdav_port: 17429,
            shared_folders: default_shared,
            ctrl_as_command: true,
            idle_pause_minutes: 15,
            audio_backend: "pipewire".to_string(),
            ui_scale: 1.0,
            window_corner_radius: 10.0,
            dedicated_fullscreen: false,
            disk_controller: "nvme".to_string(),
            verbose_logs: false,
        }
    }
}

fn default_shared_folders() -> Vec<SharedFolderEntry> {
    let Some(home) = env::var_os("HOME").map(PathBuf::from) else {
        return Vec::new();
    };
    let candidates = [
        ("Documents", home.join("Documents")),
        ("Downloads", home.join("Downloads")),
        ("Desktop", home.join("Desktop")),
        ("Belgeler", home.join("Belgeler")),
    ];
    candidates
        .into_iter()
        .filter(|(_, p)| p.is_dir())
        .map(|(alias, host_path)| SharedFolderEntry {
            alias: alias.to_string(),
            host_path,
            readonly: false,
            disabled: false,
        })
        .collect()
}

impl BsmConfig {
    pub fn load(paths: &BsmPaths) -> Self {
        let Ok(raw) = fs::read_to_string(&paths.config_file) else {
            return Self::default();
        };
        toml::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self, paths: &BsmPaths) -> Result<()> {
        validate_vm_name(&self.vm_name)?;
        validate_resolution(&self.display_resolution)?;
        let encoded = toml::to_string_pretty(self).context("failed to serialize BSM config")?;
        atomic_write(&paths.config_file, encoded.as_bytes())
            .with_context(|| format!("failed to write {}", paths.config_file.display()))?;
        Ok(())
    }

    pub fn vnc_port(&self) -> u16 {
        5900u16.saturating_add(self.vnc_display)
    }
}

/// Validates `<width>x<height>` within `reims-vgpu` bounds (`640..=7680`).
pub fn validate_resolution(res: &str) -> Result<(u32, u32)> {
    let (w_s, h_s) = res
        .trim()
        .split_once(['x', 'X'])
        .with_context(|| format!("Invalid resolution '{res}' (expected WxH)"))?;
    let w: u32 = w_s.trim().parse().context("Invalid width")?;
    let h: u32 = h_s.trim().parse().context("Invalid height")?;
    if !(640..=7680).contains(&w) || !(480..=7680).contains(&h) {
        bail!("Resolution {w}x{h} out of supported range (640x480..=7680x7680)");
    }
    Ok((w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_guard_blocks_euid_zero() {
        let err = check_euid_not_root(0).unwrap_err();
        assert!(err.contains("ROOT_EXECUTION_BLOCKED"));
        assert!(check_euid_not_root(1000).is_ok());
    }

    #[test]
    fn vm_name_validator_rejects_traversal() {
        assert!(validate_vm_name("bsm-default").is_ok());
        assert!(validate_vm_name("macos_26.4").is_ok());
        assert!(validate_vm_name("").is_err());
        assert!(validate_vm_name("../etc").is_err());
        assert!(validate_vm_name("-bad").is_err());
        assert!(validate_vm_name("a/b").is_err());
    }

    #[test]
    fn resolution_validator_bounds() {
        assert_eq!(validate_resolution("1920x1080").unwrap(), (1920, 1080));
        assert_eq!(validate_resolution("2560X1440").unwrap(), (2560, 1440));
        assert!(validate_resolution("320x240").is_err());
        assert!(validate_resolution("bad").is_err());
    }

    #[test]
    fn config_roundtrip_atomic_write() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = BsmPaths::from_roots(
            tmp.path().join("data"),
            tmp.path().join("cache"),
            tmp.path().join("config"),
            tmp.path().join("run"),
        );
        paths.ensure_dirs().unwrap();
        let cfg = BsmConfig {
            cpus: 6,
            memory_mib: 8192,
            display_resolution: "2560x1440".to_string(),
            graphics_mode: GraphicsMode::VmwareSvga,
            ..Default::default()
        };
        cfg.save(&paths).unwrap();
        let loaded = BsmConfig::load(&paths);
        assert_eq!(loaded.cpus, 6);
        assert_eq!(loaded.memory_mib, 8192);
        assert_eq!(loaded.display_resolution, "2560x1440");
        assert_eq!(loaded.graphics_mode, GraphicsMode::VmwareSvga);
        assert_eq!(loaded.vnc_port(), 5915);
    }

    #[test]
    fn shared_folder_accepts_legacy_read_only_and_disabled() {
        let raw = r#"
vm_name = "bsm-default"
webdav_enabled = true

[[shared_folders]]
alias = "Docs"
host_path = "/tmp/docs"
read_only = true
disabled = true

[[shared_folders]]
alias = "Work"
host_path = "/tmp/work"
readonly = false
"#;
        let parsed: BsmConfig = toml::from_str(raw).unwrap();
        assert_eq!(parsed.shared_folders.len(), 2);
        assert!(parsed.shared_folders[0].readonly);
        assert!(parsed.shared_folders[0].disabled);
        assert!(!parsed.shared_folders[1].readonly);
        assert!(!parsed.shared_folders[1].disabled);
    }
}
