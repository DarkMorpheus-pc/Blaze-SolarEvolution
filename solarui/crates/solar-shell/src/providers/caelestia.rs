use super::{ProcessExt, ShellProvider};
use crate::actions::ShellAction;
use anyhow::{bail, Context, Result};
use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::time::sleep;
use tracing::{info, warn};

pub fn resolve_caelestia_icon_theme(
    cfg: &solar_common::BlazeAppearanceConfig,
    is_installed: impl Fn(&str) -> bool,
) -> String {
    solar_common::resolve_system_icon_theme_name(cfg, is_installed)
}

/// Native Fedora Qt6 Quickshell provider for Caelestia Shell.
///
/// Launches Fedora's ABI-verified Quickshell binary (`solar_common::resolve_quickshell_binary`)
/// directly with `/usr/lib64` first in `LD_LIBRARY_PATH` and `/usr/lib64/qt6/qml` first in
/// `QML2_IMPORT_PATH` so Fedora's Qt6 ABI and our native `M3Shapes` QML module always win over
/// legacy bundled libs, while keeping Caelestia's helper libs
/// (`/usr/lib64/quickshell/qml/Caelestia/lib` and `/usr/lib64/quickshell`) at
/// the tail of the search path.
pub struct CaelestiaProvider {
    qs_bin: PathBuf,
    config_dir: PathBuf,
    is_full_mode: bool,
}

impl Default for CaelestiaProvider {
    fn default() -> Self {
        Self::for_full()
    }
}

impl CaelestiaProvider {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn for_full() -> Self {
        Self {
            qs_bin: Self::discover_qs_bin(),
            config_dir: Self::discover_config_dir(),
            is_full_mode: true,
        }
    }

    fn user_home() -> String {
        std::env::var("HOME").unwrap_or_else(|_| {
            std::env::var("USER")
                .map(|u| format!("/home/{}", u))
                .unwrap_or_else(|_| "/tmp".to_string())
        })
    }

    fn discover_qs_bin() -> PathBuf {
        solar_common::resolve_quickshell_binary()
    }

    fn resolved_qs_bin(&self) -> PathBuf {
        solar_common::resolve_quickshell_binary_checked().unwrap_or_else(|| self.qs_bin.clone())
    }

    fn discover_config_dir() -> PathBuf {
        let home = Self::user_home();
        let candidates = [
            std::env::var_os("SOLARUI_CAELESTIA_DIR").map(PathBuf::from),
            Some(PathBuf::from(&home).join(".config/quickshell/caelestia")),
            Some(PathBuf::from("/etc/xdg/quickshell/caelestia")),
            Some(PathBuf::from("/etc/skel/.config/quickshell/caelestia")),
        ];
        candidates
            .into_iter()
            .flatten()
            .find(|p| p.join("shell.qml").is_file())
            .unwrap_or_else(|| PathBuf::from(&home).join(".config/quickshell/caelestia"))
    }

    fn active_config_dir(&self) -> PathBuf {
        if self.config_dir.join("shell.qml").is_file() {
            return self.config_dir.clone();
        }
        Self::discover_config_dir()
    }

    const SYNC_STAMP: &str = ".blaze-sync-5152-r4";
    const SYNC_STAMP_CONTENT: &[u8] = b"5.15.2.1-v2.6.0-r4\n";
    const OBSOLETE_LEGACY_FILES: &[&str] = &[
        ".blaze-sync-5094-r2",
        ".blaze-sync-5101-r1",
        ".blaze-sync-5128-r1",
        ".blaze-sync-5142-r1",
        ".blaze-sync-5142-r2",
        "components/StyledClippingRect.qml",
        "components/images/CachingIconImage.qml",
        "components/images/CachingImage.qml",
        "modules/BatteryMonitor.qml",
        "modules/GSFLoader.qml",
        "modules/IdleMonitors.qml",
        "modules/ServiceLoader.qml",
        "modules/Shortcuts.qml",
        "services/GameMode.qml",
        "services/IdleInhibitor.qml",
    ];

    fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
        if let Ok(meta) = std::fs::symlink_metadata(dst) {
            if meta.file_type().is_symlink() {
                bail!("Refusing to copy into symlinked directory {}", dst.display());
            }
        }
        std::fs::create_dir_all(dst)?;
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            let src_path = entry.path();
            let dst_path = dst.join(entry.file_name());
            if let Ok(meta) = std::fs::symlink_metadata(&dst_path) {
                if meta.file_type().is_symlink() {
                    bail!("Refusing to overwrite symlinked Caelestia target {}", dst_path.display());
                }
            }
            if file_type.is_symlink() {
                warn!("Skipping symlink entry in Caelestia skel: {}", src_path.display());
            } else if file_type.is_dir() {
                Self::copy_dir_recursive(&src_path, &dst_path)?;
            } else if file_type.is_file() {
                let bytes = std::fs::read(&src_path)?;
                solar_common::persistence::atomic_write(&dst_path, &bytes)?;
            }
        }
        Ok(())
    }

    fn is_symlink_path(path: &Path) -> bool {
        std::fs::symlink_metadata(path)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
    }

    fn sync_updated_user_files(skel_dir: &Path, user_dir: &Path) {
        const SYNC_DIRS: &[&str] = &[
            "assets",
            "components",
            "daemons",
            "modules",
            "services",
            "utils",
        ];
        const SYNC_FILES: &[&str] = &["shell.qml", "LICENSE", "BLAZEOS-CHANGES.md"];
        if Self::is_symlink_path(user_dir)
            || user_dir.parent().map(Self::is_symlink_path).unwrap_or(false)
        {
            warn!("Refusing to sync into symlinked Caelestia user_dir {}", user_dir.display());
            return;
        }
        let stamp_path = user_dir.join(Self::SYNC_STAMP);
        if Self::is_symlink_path(&stamp_path) {
            warn!("Refusing to follow symlinked Caelestia sync stamp {}", stamp_path.display());
            return;
        }
        if std::fs::symlink_metadata(&stamp_path)
            .map(|m| m.file_type().is_file())
            .unwrap_or(false)
        {
            return;
        }
        let mut all_ok = true;
        let sync_file = |src: &Path, dst: &Path, rel: &str, all_ok: &mut bool| {
            if !src.is_file() {
                return;
            }
            if Self::is_symlink_path(dst) {
                warn!("Refusing to overwrite symlinked Caelestia file {rel}");
                *all_ok = false;
                return;
            }
            if let Some(parent) = dst.parent() {
                if Self::is_symlink_path(parent) {
                    warn!("Refusing to create/write under symlinked Caelestia dir {rel}");
                    *all_ok = false;
                    return;
                }
                if let Err(e) = std::fs::create_dir_all(parent) {
                    warn!("Caelestia dir creation failed for {rel}: {e}");
                    *all_ok = false;
                    return;
                }
            }
            match std::fs::read(src) {
                Ok(bytes) => {
                    if let Err(e) = solar_common::persistence::atomic_write(dst, &bytes) {
                        warn!("Caelestia user file atomic sync failed for {rel}: {e}");
                        *all_ok = false;
                    }
                }
                Err(e) => {
                    warn!("Caelestia skel read failed for {rel}: {e}");
                    *all_ok = false;
                }
            }
        };
        fn sync_dir_tree(
            root_skel: &Path,
            src_dir: &Path,
            dst_dir: &Path,
            all_ok: &mut bool,
            sync_file: &impl Fn(&Path, &Path, &str, &mut bool),
        ) {
            if CaelestiaProvider::is_symlink_path(dst_dir) {
                warn!("Refusing to traverse symlinked Caelestia dir {}", dst_dir.display());
                *all_ok = false;
                return;
            }
            let Ok(entries) = std::fs::read_dir(src_dir) else {
                *all_ok = false;
                return;
            };
            if let Err(e) = std::fs::create_dir_all(dst_dir) {
                warn!("Caelestia dir creation failed for {}: {e}", dst_dir.display());
                *all_ok = false;
                return;
            }
            for entry in entries {
                let Ok(entry) = entry else {
                    *all_ok = false;
                    continue;
                };
                let Ok(ft) = entry.file_type() else {
                    *all_ok = false;
                    continue;
                };
                let src_p = entry.path();
                let dst_p = dst_dir.join(entry.file_name());
                let rel = src_p
                    .strip_prefix(root_skel)
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|_| src_p.display().to_string());
                if ft.is_dir() {
                    sync_dir_tree(root_skel, &src_p, &dst_p, all_ok, sync_file);
                } else if ft.is_file() {
                    sync_file(&src_p, &dst_p, &rel, all_ok);
                }
            }
        }
        for dir in SYNC_DIRS {
            let src = skel_dir.join(dir);
            if src.is_dir() {
                sync_dir_tree(skel_dir, &src, &user_dir.join(dir), &mut all_ok, &sync_file);
            }
        }
        for rel in SYNC_FILES {
            sync_file(&skel_dir.join(rel), &user_dir.join(rel), rel, &mut all_ok);
        }
        // Remove obsolete pre-v2.6.0 QML files so directory imports cannot expose stale types.
        for rel in Self::OBSOLETE_LEGACY_FILES {
            let target = user_dir.join(rel);
            let mut ancestor_symlink = false;
            if let Some(parent) = Path::new(rel).parent() {
                let mut cur = user_dir.to_path_buf();
                for comp in parent.components() {
                    cur.push(comp);
                    if Self::is_symlink_path(&cur) {
                        warn!("Refusing to prune obsolete Caelestia file under symlinked dir {rel}");
                        ancestor_symlink = true;
                        all_ok = false;
                        break;
                    }
                }
            }
            if ancestor_symlink {
                continue;
            }
            match std::fs::symlink_metadata(&target) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    warn!("Refusing to prune symlinked obsolete Caelestia path {rel}");
                    all_ok = false;
                }
                Ok(meta) if meta.file_type().is_file() => {
                    if let Err(e) = std::fs::remove_file(&target) {
                        warn!("Failed to prune obsolete Caelestia file {rel}: {e}");
                        all_ok = false;
                    }
                }
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    warn!("Failed to inspect obsolete Caelestia file {rel}: {e}");
                    all_ok = false;
                }
            }
        }
        if all_ok {
            if let Err(e) = solar_common::persistence::atomic_write(&stamp_path, Self::SYNC_STAMP_CONTENT) {
                warn!("Caelestia sync stamp write failed: {e}");
            }
        }
    }

    fn ensure_user_config_seeded(&self) -> PathBuf {
        let user_dir = PathBuf::from(Self::user_home()).join(".config/quickshell/caelestia");
        let skel_dir = PathBuf::from("/etc/skel/.config/quickshell/caelestia");
        if user_dir.join("shell.qml").is_file() {
            // Non-destructively upgrade Caelestia QML files for existing dnf-upgrade users
            // so Niri parity fixes, opaque lockscreen, and Tr.trMarked Turkish i18n take effect.
            if skel_dir.join("shell.qml").is_file() {
                Self::sync_updated_user_files(&skel_dir, &user_dir);
            }
            return user_dir;
        }
        if skel_dir.join("shell.qml").is_file() {
            if let Err(err) = Self::copy_dir_recursive(&skel_dir, &user_dir) {
                warn!(
                    "Caelestia kullanici dizini kopyalanamadi ({err}); sistem dizini kullanilacak."
                );
                return skel_dir;
            }
            if user_dir.join("shell.qml").is_file() {
                let _ = solar_common::persistence::atomic_write(
                    &user_dir.join(Self::SYNC_STAMP),
                    Self::SYNC_STAMP_CONTENT,
                );
                return user_dir;
            }
        }
        self.active_config_dir()
    }

    fn base_cmd(&self) -> tokio::process::Command {
        let mut cmd = tokio::process::Command::new(self.resolved_qs_bin());
        cmd.env_remove("QT_PLUGIN_PATH")
            .env_remove("QT_QPA_PLATFORM_PLUGIN_PATH")
            .env("QT_QPA_PLATFORMTHEME", "")
            .env("QT_QPA_PLATFORM", "wayland")
            .env("QML2_IMPORT_PATH", "/usr/lib64/qt6/qml:/usr/lib64/quickshell/qml")
            .env("QML_IMPORT_PATH", "/usr/lib64/qt6/qml:/usr/lib64/quickshell/qml")
            .env("QS_NO_RELOAD_POPUP", "1")
            .env("QS_DROP_EXPENSIVE_FONTS", "1")
            .env("XDG_CURRENT_DESKTOP", "SolarUI:Niri")
            .env("XDG_SESSION_DESKTOP", "SolarUI:Niri");

        // Keep Fedora /usr/lib64 first so native Fedora Qt6 libraries win cleanly, while
        // keeping Caelestia's compiled helper libs and auxiliary runtime libs
        // (libsensors, libaubio, libcava) discoverable at the tail.
        let mut ld_parts = vec![
            "/usr/lib64",
            "/usr/lib64/qt6/qml/M3Shapes",
            "/usr/lib64/quickshell/qml/Caelestia/lib",
            "/usr/lib64/quickshell",
        ]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
        if let Ok(current_ld) = std::env::var("LD_LIBRARY_PATH") {
            for seg in current_ld.split(':').filter(|s| !s.is_empty()) {
                if !ld_parts.iter().any(|existing| existing == seg) {
                    ld_parts.push(seg.to_string());
                }
            }
        }
        cmd.env("LD_LIBRARY_PATH", ld_parts.join(":"));

        super::apply_common_shell_env(&mut cmd, None);
        cmd.env("QML_DISK_CACHE", "aot,qmlc-write,qmlc-read");

        if let Ok(d) = std::env::var("WAYLAND_DISPLAY") {
            cmd.env("WAYLAND_DISPLAY", d);
        } else if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
            if let Ok(entries) = std::fs::read_dir(&runtime_dir) {
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    let s = name.to_string_lossy();
                    if s.starts_with("wayland-") && !s.ends_with(".lock") {
                        cmd.env("WAYLAND_DISPLAY", s.to_string());
                        break;
                    }
                }
            }
        }

        if let Ok(s) = std::env::var("XDG_RUNTIME_DIR") {
            cmd.env("XDG_RUNTIME_DIR", s);
        }
        if let Ok(sock) = solar_niri::find_niri_socket() {
            cmd.env("NIRI_SOCKET", sock);
        }

        cmd
    }

    fn cmd_for_dir(&self, config_dir: &Path) -> tokio::process::Command {
        let mut cmd = self.base_cmd();
        cmd.args(["--path"]).arg(config_dir);
        cmd
    }

    fn ipc_cmd_for_dir(&self, config_dir: &Path) -> tokio::process::Command {
        let mut cmd = self.base_cmd();
        cmd.args(["ipc", "--any-display", "--path"]).arg(config_dir);
        cmd
    }

    pub fn cmd(&self) -> tokio::process::Command {
        let dir = self.active_config_dir();
        self.cmd_for_dir(&dir)
    }

    async fn ipc(&self, args: &[&str]) -> Result<std::process::Output> {
        let dir = self.active_config_dir();
        self.ipc_cmd_for_dir(&dir)
            .arg("call")
            .args(args)
            .output_timeout()
            .await
    }

    async fn ipc_checked(&self, args: &[&str]) -> Result<()> {
        let dir = self.active_config_dir();
        self.ipc_cmd_for_dir(&dir)
            .arg("call")
            .args(args)
            .checked_status()
            .await
    }

    pub async fn lock_session(&self) -> Result<()> {
        self.ipc_checked(&["lock", "lock"]).await
    }

    pub async fn is_locked(&self) -> bool {
        let Ok(out) = self.ipc(&["lock", "isLocked"]).await else {
            return false;
        };
        let body = String::from_utf8_lossy(&out.stdout);
        let trimmed = body.trim();
        out.status.success() && (trimmed.eq_ignore_ascii_case("true") || trimmed == "1")
    }

    pub async fn is_bar_open(&self) -> Result<bool> {
        let output = self.ipc(&["drawers", "isOpen", "bar"]).await?;
        anyhow::ensure!(
            output.status.success(),
            "Caelestia bar query failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        match String::from_utf8_lossy(&output.stdout).trim() {
            "1" => Ok(true),
            "0" => Ok(false),
            other => bail!("Invalid Caelestia bar response: {other}"),
        }
    }

    pub async fn ensure_bar_state(&self, should_be_open: bool) -> Result<()> {
        let mut last_err = None;
        for _ in 0..15 {
            match self.is_bar_open().await {
                Ok(current) => {
                    if current != should_be_open {
                        info!(
                            "Caelestia bar durumu ayarlanıyor: mevcut={}, hedeflenen={}",
                            current, should_be_open
                        );
                        let _ = self.ipc_checked(&["drawers", "toggle", "bar"]).await;
                    }
                    return Ok(());
                }
                Err(e) => {
                    last_err = Some(e);
                    sleep(Duration::from_millis(200)).await;
                }
            }
        }
        if let Some(e) = last_err {
            warn!("Caelestia bar durumu sorgulanamadı (devam ediliyor): {}", e);
        }
        Ok(())
    }

    async fn get_pids(&self) -> Vec<i32> {
        super::find_uid_process_pids(|comm, text| {
            super::is_quickshell_comm(comm)
                && text.contains("caelestia")
                && !text.contains(" ipc ")
                && !text.contains(" log")
                && !text.contains(" drawers ")
                && !text.contains(" shell -k")
        })
    }
}

#[async_trait]
impl ShellProvider for CaelestiaProvider {
    fn name(&self) -> &'static str {
        "Caelestia Shell (Official)"
    }

    async fn is_installed(&self) -> bool {
        let dir = self.active_config_dir();
        solar_common::resolve_quickshell_binary_checked().is_some()
            && dir.join("shell.qml").is_file()
    }

    async fn start(&self) -> Result<()> {
        if self.health_check().await.unwrap_or(false) {
            info!("Caelestia shell zaten çalışıyor.");
            self.ensure_bar_state(self.is_full_mode).await?;
            return Ok(());
        }

        if !self.get_pids().await.is_empty() {
            self.stop().await?;
        }

        let config_dir = self.ensure_user_config_seeded();
        super::sync_external_shell_languages(solar_common::SolarConfig::load().ui_language);
        let resolved_bin = solar_common::resolve_quickshell_binary_checked();
        anyhow::ensure!(
            resolved_bin.is_some() && config_dir.join("shell.qml").is_file(),
            "Caelestia kurulu değil, Qt6 ABI uyumlu quickshell bulunamadı veya shell.qml eksik: {:?} / {:?}",
            resolved_bin,
            config_dir
        );

        info!(
            "Caelestia Shell (Fedora Qt6) başlatılıyor: {:?} --path {:?} (FullMode: {})",
            resolved_bin, config_dir, self.is_full_mode
        );

        let mut cmd = self.cmd_for_dir(&config_dir);
        cmd.args(["--no-duplicate", "--daemonize"]);

        let child = cmd.spawn().context("Cannot start Caelestia shell")?;
        let observed_bar_open = std::sync::Arc::new(std::sync::Mutex::new(None::<bool>));
        let observed_for_ready = observed_bar_open.clone();
        let outcome = super::wait_for_quickshell_daemon_ready(
            child,
            Duration::from_secs(20),
            Duration::from_millis(120),
            12,
            move || {
                let observed = observed_for_ready.clone();
                async move {
                    let pids = self.get_pids().await;
                    if pids.is_empty() || !super::has_quickshell_ipc_socket(&pids) {
                        return false;
                    }
                    match self.is_bar_open().await {
                        Ok(is_open) => {
                            if let Ok(mut guard) = observed.lock() {
                                *guard = Some(is_open);
                            }
                            true
                        }
                        Err(_) => false,
                    }
                }
            },
            || async { !self.get_pids().await.is_empty() },
        )
        .await;
        if outcome == super::DaemonReadyOutcome::Ready {
            info!("Caelestia Shell başarıyla aktifleşti.");
            let already_matches = observed_bar_open
                .lock()
                .ok()
                .and_then(|g| *g)
                .map(|cur| cur == self.is_full_mode)
                .unwrap_or(false);
            if !already_matches {
                self.ensure_bar_state(self.is_full_mode).await?;
            }
            return Ok(());
        }

        let diagnostics = self
            .base_cmd()
            .args(["log", "--any-display", "--path"])
            .arg(&config_dir)
            .output_timeout()
            .await
            .map(|out| {
                format!(
                    "{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                )
            })
            .unwrap_or_else(|e| format!("log unavailable: {e:#}"));
        let _ = self.stop().await;
        let tail = diagnostics
            .lines()
            .rev()
            .take(20)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
        bail!("Caelestia Shell başlatılamadı veya IPC hazır olmadı ({outcome:?})!\n{tail}");
    }

    async fn stop(&self) -> Result<()> {
        let pids = self.get_pids().await;
        if pids.is_empty() {
            return Ok(());
        }

        info!("Caelestia Shell sonlandırılıyor (PID'ler: {:?})...", pids);

        let tracked = super::signal_pid_tree(&pids, "-TERM").await;

        for _ in 0..80 {
            if self.get_pids().await.is_empty() {
                let leftovers: Vec<i32> = tracked
                    .iter()
                    .copied()
                    .filter(|pid| !pids.contains(pid))
                    .collect();
                super::kill_pids_direct(&leftovers, libc::SIGTERM);
                info!("Caelestia Shell başarıyla sonlandırıldı.");
                return Ok(());
            }
            sleep(Duration::from_millis(25)).await;
        }

        warn!("Caelestia Shell SIGTERM'e yanıt vermedi, SIGKILL uygulanıyor...");
        let remaining = self.get_pids().await;
        let _ = super::signal_pid_tree(&remaining, "-KILL").await;
        super::kill_pids_direct(&tracked, libc::SIGKILL);

        sleep(Duration::from_millis(120)).await;
        if self.get_pids().await.is_empty() {
            info!("Caelestia Shell zorlanarak temizlendi.");
            Ok(())
        } else {
            bail!("Caelestia Shell süreçleri kapatılamadı!");
        }
    }

    async fn process_alive(&self) -> bool {
        !self.get_pids().await.is_empty()
    }

    async fn health_check(&self) -> Result<bool> {
        let pids = self.get_pids().await;
        if pids.is_empty() || !super::has_quickshell_ipc_socket(&pids) {
            return Ok(false);
        }
        Ok(self.is_bar_open().await.is_ok())
    }

    async fn dispatch(&self, action: ShellAction) -> Result<()> {
        info!("Caelestia IPC yönlendiriliyor: {:?}", action);

        match action {
            ShellAction::Launcher => self.ipc_checked(&["drawers", "toggle", "launcher"]).await,
            ShellAction::Dashboard => self.ipc_checked(&["drawers", "toggle", "dashboard"]).await,
            ShellAction::ControlCenter => self.ipc_checked(&["drawers", "toggle", "sidebar"]).await,
            ShellAction::Session => self.ipc_checked(&["drawers", "toggle", "session"]).await,
            ShellAction::Settings => tokio::process::Command::new("solar-shell")
                .arg("settings")
                .spawn()
                .map(|_| ())
                .map_err(|e| anyhow::anyhow!(e)),
            ShellAction::Overview | ShellAction::WindowSwitcher => {
                let _ = tokio::process::Command::new("niri")
                    .args(["msg", "action", "toggle-overview"])
                    .checked_status()
                    .await?;
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caelestia_cmd_uses_fedora_qt6_abi_precedence_and_moga_cursor() {
        let provider = CaelestiaProvider::new();
        let std_cmd = provider.cmd().into_std();
        let envs: Vec<(&std::ffi::OsStr, Option<&std::ffi::OsStr>)> = std_cmd.get_envs().collect();

        for removed in ["QT_PLUGIN_PATH", "QT_QPA_PLATFORM_PLUGIN_PATH"] {
            assert!(
                envs.iter()
                    .any(|(k, v)| *k == std::ffi::OsStr::new(removed) && v.is_none()),
                "Expected {removed} to be explicitly removed so Fedora Qt 6.12 plugins load"
            );
        }

        let ld = envs
            .iter()
            .find(|(k, _)| *k == std::ffi::OsStr::new("LD_LIBRARY_PATH"))
            .and_then(|(_, v)| *v)
            .and_then(|v| v.to_str())
            .expect("LD_LIBRARY_PATH must be set");
        assert!(
            ld.starts_with("/usr/lib64:"),
            "LD_LIBRARY_PATH must put /usr/lib64 first, got: {ld}"
        );
        assert!(
            ld.contains("/usr/lib64/quickshell/qml/Caelestia/lib"),
            "LD_LIBRARY_PATH must retain Caelestia libs at tail, got: {ld}"
        );

        let qml = envs
            .iter()
            .find(|(k, _)| *k == std::ffi::OsStr::new("QML2_IMPORT_PATH"))
            .and_then(|(_, v)| *v)
            .and_then(|v| v.to_str())
            .expect("QML2_IMPORT_PATH must be set");
        assert!(
            qml.starts_with("/usr/lib64/qt6/qml:"),
            "QML2_IMPORT_PATH must put /usr/lib64/qt6/qml first, got: {qml}"
        );

        assert!(
            envs.iter()
                .any(|(k, v)| *k == std::ffi::OsStr::new("QS_ICON_THEME") && v.is_some()),
            "QS_ICON_THEME must be explicitly set"
        );
        assert!(
            envs.iter()
                .any(|(k, v)| *k == std::ffi::OsStr::new("XCURSOR_THEME") && v.is_some()),
            "XCURSOR_THEME must be explicitly set"
        );
    }

    #[test]
    fn resolve_caelestia_icon_theme_uses_solar_config_before_adwaita() {
        let mut cfg = solar_common::BlazeAppearanceConfig::default();
        assert_eq!(
            resolve_caelestia_icon_theme(&cfg, |n| n == "Colloid-Grey-Dark" || n == "Adwaita"),
            "Colloid-Grey-Dark"
        );
        cfg.preset = solar_common::BlazeThemePreset::PorcelainLight;
        assert_eq!(
            resolve_caelestia_icon_theme(&cfg, |n| n == "Colloid-Grey" || n == "Adwaita"),
            "Colloid-Grey"
        );
        cfg.icon_theme_override = "Papirus-Dark".to_string();
        assert_eq!(
            resolve_caelestia_icon_theme(&cfg, |n| n == "Papirus-Dark" || n == "Adwaita"),
            "Papirus-Dark"
        );
    }

    #[test]
    fn sync_updated_user_files_upgrades_existing_user_dir_once_and_stamps() {
        let tmp = tempfile::tempdir().unwrap();
        let skel = tmp.path().join("skel");
        let user = tmp.path().join("user");
        std::fs::create_dir_all(skel.join("modules/utilities/toasts")).unwrap();
        std::fs::create_dir_all(skel.join("modules/lock/center")).unwrap();
        std::fs::create_dir_all(skel.join("services")).unwrap();
        std::fs::create_dir_all(user.join("modules/utilities/toasts")).unwrap();
        std::fs::create_dir_all(user.join("modules/lock/center")).unwrap();
        std::fs::create_dir_all(user.join("services")).unwrap();
        std::fs::write(skel.join("shell.qml"), "// new shell 5101\n").unwrap();
        std::fs::write(
            skel.join("modules/utilities/toasts/ToastItem.qml"),
            "// Tr.trMarked\n",
        )
        .unwrap();
        std::fs::write(
            skel.join("modules/lock/center/Clock.qml"),
            "// BlazeClockFace 5101\n",
        )
        .unwrap();
        std::fs::write(skel.join("services/NiriService.qml"), "// activeWindow\n").unwrap();
        std::fs::write(user.join("shell.qml"), "// old shell\n").unwrap();
        std::fs::write(
            user.join("modules/utilities/toasts/ToastItem.qml"),
            "// old toast\n",
        )
        .unwrap();
        std::fs::write(user.join("modules/lock/center/Clock.qml"), "// old clock\n").unwrap();
        std::fs::write(user.join("modules/ServiceLoader.qml"), "// stale pre-2.6\n").unwrap();
        std::fs::write(user.join("services/GameMode.qml"), "// stale pre-2.6\n").unwrap();
        std::fs::write(user.join(".blaze-sync-5101-r1"), "old\n").unwrap();
        std::fs::write(user.join(".blaze-sync-5142-r2"), "old\n").unwrap();
        std::fs::write(user.join("custom-user-note.txt"), "keep me\n").unwrap();

        CaelestiaProvider::sync_updated_user_files(&skel, &user);
        assert!(user.join(CaelestiaProvider::SYNC_STAMP).is_file());
        assert!(!user.join("modules/ServiceLoader.qml").exists());
        assert!(!user.join("services/GameMode.qml").exists());
        assert!(!user.join(".blaze-sync-5101-r1").exists());
        assert!(!user.join(".blaze-sync-5142-r2").exists());
        assert_eq!(
            std::fs::read_to_string(user.join("custom-user-note.txt")).unwrap(),
            "keep me\n"
        );
        assert_eq!(
            std::fs::read_to_string(user.join("modules/utilities/toasts/ToastItem.qml")).unwrap(),
            "// Tr.trMarked\n"
        );
        assert_eq!(
            std::fs::read_to_string(user.join("modules/lock/center/Clock.qml")).unwrap(),
            "// BlazeClockFace 5101\n"
        );
        assert_eq!(
            std::fs::read_to_string(user.join("services/NiriService.qml")).unwrap(),
            "// activeWindow\n"
        );

        // User customizations after stamp are preserved (second sync is a no-op)
        std::fs::write(
            user.join("modules/utilities/toasts/ToastItem.qml"),
            "// custom\n",
        )
        .unwrap();
        CaelestiaProvider::sync_updated_user_files(&skel, &user);
        assert_eq!(
            std::fs::read_to_string(user.join("modules/utilities/toasts/ToastItem.qml")).unwrap(),
            "// custom\n"
        );
    }

    #[test]
    fn sync_updated_user_files_refuses_symlinks_and_withholds_stamp() {
        let tmp = tempfile::tempdir().unwrap();
        let skel = tmp.path().join("skel");
        let user = tmp.path().join("user");
        let outside = tmp.path().join("outside");
        let outside_dir = tmp.path().join("outside_dir");
        std::fs::create_dir_all(skel.join("modules/lock/center")).unwrap();
        std::fs::create_dir_all(skel.join("services")).unwrap();
        std::fs::create_dir_all(user.join("modules/lock/center")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::create_dir_all(&outside_dir).unwrap();
        std::fs::write(skel.join("shell.qml"), "// new shell\n").unwrap();
        std::fs::write(skel.join("modules/lock/center/Clock.qml"), "// new clock\n").unwrap();
        std::fs::write(skel.join("services/NiriService.qml"), "// new niri\n").unwrap();
        let victim = outside.join("victim.qml");
        std::fs::write(&victim, "// untouched\n").unwrap();
        let dir_victim = outside_dir.join("NiriService.qml");
        std::fs::write(&dir_victim, "// dir untouched\n").unwrap();
        let obs_dir_victim = outside_dir.join("GameMode.qml");
        std::fs::write(&obs_dir_victim, "// obsolete under symlink untouched\n").unwrap();
        std::os::unix::fs::symlink(&victim, user.join("modules/lock/center/Clock.qml")).unwrap();
        std::os::unix::fs::symlink(&outside_dir, user.join("services")).unwrap();
        std::os::unix::fs::symlink(&victim, user.join("modules/ServiceLoader.qml")).unwrap();

        CaelestiaProvider::sync_updated_user_files(&skel, &user);

        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "// untouched\n");
        assert_eq!(std::fs::read_to_string(&dir_victim).unwrap(), "// dir untouched\n");
        assert_eq!(
            std::fs::read_to_string(&obs_dir_victim).unwrap(),
            "// obsolete under symlink untouched\n"
        );
        assert!(user.join("modules/ServiceLoader.qml").symlink_metadata().unwrap().file_type().is_symlink());
        assert!(
            !user.join(CaelestiaProvider::SYNC_STAMP).exists(),
            "stamp must not be written when any symlink refusal occurs"
        );
    }
}
