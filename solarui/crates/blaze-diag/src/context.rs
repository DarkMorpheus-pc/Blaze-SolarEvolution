//! Execution context, path resolution, and injectable command runner for deterministic diagnostics.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use blaze_boot_state::machine::BootStateOptions;
use blaze_config_migrate::{MigrateOptions, MigrationScope};
use blaze_kernel_pin::archive::PinOptions;
use blaze_layout::engine::{LayoutOptions, MigrationContext};
use solar_common::layered::LayeredConfigPaths;
use solar_common::paths::{get_blaze_user_state_dir, get_solar_config_dir};
use solar_common::session_health::SessionHealthPaths;

use crate::model::Lang;

/// Captured stdout/stderr and exit code from a non-shell external binary invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub status_code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Abstraction over external system probes (`systemctl`, `rpm`, `mokutil`) for unit testing.
pub trait CommandRunner: Send + Sync {
    fn run(&self, program: &str, args: &[&str]) -> io::Result<CommandOutput>;
}

/// Production command runner executing standard OS binaries directly without shell interpolation.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemCommandRunner;

fn resolve_system_binary(program: &str) -> Option<PathBuf> {
    let p = Path::new(program);
    if p.is_absolute() {
        return p.is_file().then(|| p.to_path_buf());
    }
    for dir in ["/usr/bin", "/usr/sbin", "/bin", "/sbin"] {
        let cand = Path::new(dir).join(program);
        if cand.is_file() {
            return Some(cand);
        }
    }
    if let Ok(path_env) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let cand = dir.join(program);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

impl CommandRunner for SystemCommandRunner {
    fn run(&self, program: &str, args: &[&str]) -> io::Result<CommandOutput> {
        let exe = resolve_system_binary(program).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("binary '{program}' not found in standard system paths"),
            )
        })?;
        let output = Command::new(&exe).args(args).output()?;
        Ok(CommandOutput {
            status_code: output.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}

/// Lexical path normalization without resolving symlinks.
pub fn normalize_lexical(path: &Path) -> PathBuf {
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

/// Checks whether `target_root` refers to the live `/` system root.
pub fn is_live_root(target_root: &Path) -> bool {
    if normalize_lexical(target_root) == Path::new("/") {
        return true;
    }
    matches!(fs::canonicalize(target_root), Ok(c) if c == Path::new("/"))
}

/// Path and probe configuration for `blaze_diag` and `blaze-doctor`.
#[derive(Clone)]
pub struct DiagContext {
    pub target_root: PathBuf,
    pub boot_root: Option<PathBuf>,
    pub esp_root: Option<PathBuf>,
    pub gen_root: Option<PathBuf>,
    pub blaze_state_dir: Option<PathBuf>,
    pub doctor_state_dir: Option<PathBuf>,
    pub user_config_root: Option<PathBuf>,
    pub user_state_dir: Option<PathBuf>,
    pub proc_root: PathBuf,
    pub sys_root: Option<PathBuf>,
    pub allow_offline_hardware_probes: bool,
    pub mountinfo_path: Option<PathBuf>,
    pub pci_devices_dir: PathBuf,
    pub efivars_dir: PathBuf,
    pub running_kernel_override: Option<String>,
    pub execute_offline_health_scripts: bool,
    pub lang: Lang,
    pub runner: Arc<dyn CommandRunner>,
}

impl Default for DiagContext {
    fn default() -> Self {
        Self::new(PathBuf::from("/"), Lang::En)
    }
}

impl DiagContext {
    pub fn new(target_root: PathBuf, lang: Lang) -> Self {
        Self {
            target_root,
            boot_root: None,
            esp_root: None,
            gen_root: None,
            blaze_state_dir: None,
            doctor_state_dir: None,
            user_config_root: None,
            user_state_dir: None,
            proc_root: PathBuf::from("/proc"),
            sys_root: None,
            allow_offline_hardware_probes: false,
            mountinfo_path: None,
            pci_devices_dir: PathBuf::from("/sys/bus/pci/devices"),
            efivars_dir: PathBuf::from("/sys/firmware/efi/efivars"),
            running_kernel_override: None,
            execute_offline_health_scripts: false,
            lang,
            runner: Arc::new(SystemCommandRunner),
        }
    }

    pub fn resolve_boot_root(&self) -> PathBuf {
        if let Some(ref p) = self.boot_root {
            return p.clone();
        }
        if is_live_root(&self.target_root) {
            PathBuf::from("/boot")
        } else {
            self.target_root.join("boot")
        }
    }

    pub fn resolve_esp_root(&self) -> PathBuf {
        if let Some(ref p) = self.esp_root {
            return p.clone();
        }
        let boot_efi = self.resolve_boot_root().join("efi");
        if boot_efi.is_dir() || is_live_root(&self.target_root) {
            boot_efi
        } else {
            self.target_root.join("boot/efi")
        }
    }

    pub fn resolve_gen_root(&self) -> PathBuf {
        if let Some(ref p) = self.gen_root {
            return p.clone();
        }
        if is_live_root(&self.target_root) {
            blaze_generations::registry::resolve_root(None)
        } else {
            self.target_root.join("var/lib/blaze/generations")
        }
    }

    pub fn resolve_blaze_state_dir(&self) -> PathBuf {
        if let Some(ref p) = self.blaze_state_dir {
            return p.clone();
        }
        if is_live_root(&self.target_root) {
            PathBuf::from("/var/lib/blaze")
        } else {
            self.target_root.join("var/lib/blaze")
        }
    }

    pub fn resolve_system_doctor_dir(&self) -> PathBuf {
        if let Some(ref p) = self.doctor_state_dir {
            return p.clone();
        }
        self.resolve_blaze_state_dir().join("doctor")
    }

    pub fn resolve_mountinfo_path(&self) -> PathBuf {
        if let Some(ref p) = self.mountinfo_path {
            return p.clone();
        }
        let proc_mountinfo = self.proc_root.join("self/mountinfo");
        if proc_mountinfo.exists() {
            proc_mountinfo
        } else {
            self.proc_root.join("mountinfo")
        }
    }

    pub fn resolve_sys_root(&self) -> PathBuf {
        if let Some(ref p) = self.sys_root {
            return p.clone();
        }
        if is_live_root(&self.target_root) {
            PathBuf::from("/sys")
        } else {
            self.target_root.join("sys")
        }
    }

    pub fn resolve_running_kernel(&self) -> Option<String> {
        if let Some(ref k) = self.running_kernel_override {
            let trimmed = k.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
        let osrelease = self.proc_root.join("sys/kernel/osrelease");
        fs::read_to_string(osrelease)
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
    }

    /// Resolves caller's XDG config root ONLY when explicitly set or when unprivileged on live `/`.
    pub fn resolve_user_config_root(&self) -> Option<PathBuf> {
        if let Some(ref p) = self.user_config_root {
            return Some(p.clone());
        }
        if !is_live_root(&self.target_root) {
            return None;
        }
        let euid = unsafe { libc::geteuid() };
        if euid == 0 {
            return None;
        }
        get_solar_config_dir().parent().map(Path::to_path_buf)
    }

    /// Resolves per-user BlazeOS state directory without scanning `/home/*` as root (Decision 6).
    pub fn resolve_user_state_dir(&self) -> Option<PathBuf> {
        if let Some(ref p) = self.user_state_dir {
            return Some(p.clone());
        }
        if !is_live_root(&self.target_root) {
            return None;
        }
        let euid = unsafe { libc::geteuid() };
        if euid == 0 {
            let candidate = std::env::var_os("XDG_STATE_HOME")
                .filter(|v| !v.is_empty())
                .map(|v| PathBuf::from(v).join("blazeos"))
                .or_else(|| {
                    std::env::var_os("HOME")
                        .filter(|h| !h.is_empty())
                        .map(|h| PathBuf::from(h).join(".local/state/blazeos"))
                });
            if let Some(root_state) = candidate {
                let canonical = fs::canonicalize(&root_state).unwrap_or_else(|_| root_state.clone());
                if !canonical.starts_with("/home") && !root_state.starts_with("/home") {
                    return root_state.exists().then_some(root_state);
                }
            }
            return None;
        }
        Some(get_blaze_user_state_dir())
    }

    /// Resolves the appropriate doctor audit ledger directory for user-scoped operations.
    pub fn resolve_user_doctor_dir(&self) -> PathBuf {
        if let Some(ref p) = self.doctor_state_dir {
            return p.clone();
        }
        if let Some(user_state) = self.resolve_user_state_dir() {
            return user_state.join("doctor");
        }
        self.resolve_system_doctor_dir()
    }

    pub fn layout_options(&self) -> LayoutOptions {
        LayoutOptions {
            target_root: self.target_root.clone(),
            gen_root: Some(self.resolve_gen_root()),
            allow_unsupported_fs: true,
            context: MigrationContext::Manual,
            ..LayoutOptions::default()
        }
    }

    pub fn pin_options(&self) -> PinOptions {
        PinOptions {
            target_root: self.target_root.clone(),
            boot_root: self.resolve_boot_root(),
            gen_root: Some(self.resolve_gen_root()),
            state_dir: self.resolve_blaze_state_dir().join("dracut-state"),
        }
    }

    pub fn boot_state_options(&self) -> BootStateOptions {
        BootStateOptions {
            target_root: self.target_root.clone(),
            boot_root: self.resolve_boot_root(),
            esp_root: Some(self.resolve_esp_root()),
            gen_root: Some(self.resolve_gen_root()),
            blaze_state_dir: Some(self.resolve_blaze_state_dir()),
            dracut_state_dir: self.resolve_blaze_state_dir().join("dracut-state"),
            ..BootStateOptions::default()
        }
    }

    pub fn system_migrate_options(&self) -> MigrateOptions {
        MigrateOptions {
            scope: MigrationScope::System,
            target_root: self.target_root.clone(),
            user_config_root: self.user_config_root.clone(),
            state_dir: None,
        }
    }

    pub fn layered_config_paths(&self) -> LayeredConfigPaths {
        let user_cfg_root = self
            .resolve_user_config_root()
            .unwrap_or_else(|| self.target_root.join(".no-user-config"));
        LayeredConfigPaths::with_roots(&self.target_root, &user_cfg_root)
    }

    pub fn session_health_paths(&self) -> Option<SessionHealthPaths> {
        let user_state = self.resolve_user_state_dir()?;
        let user_cfg_root = self
            .resolve_user_config_root()
            .unwrap_or_else(|| user_state.join("unused-config"));
        let mut p = SessionHealthPaths::from_env();
        p.user_solar_dir = user_cfg_root.join("solarui");
        p.user_niri_dir = user_cfg_root.join("niri");
        p.state_dir = user_state.clone();
        p.last_good_dir = user_state.join("last_good_config");
        p.broken_dir = user_state.join("broken_config");
        p.recovery_state_path = user_state.join("session-recovery.json");
        Some(p)
    }
}
