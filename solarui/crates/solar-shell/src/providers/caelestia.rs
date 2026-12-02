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

fn is_icon_theme_installed_system(name: &str) -> bool {
    let mut dirs = vec![
        PathBuf::from("/usr/share/icons"),
        PathBuf::from("/usr/local/share/icons"),
    ];
    if let Ok(home) = std::env::var("HOME") {
        let hp = PathBuf::from(home);
        dirs.push(hp.join(".local/share/icons"));
        dirs.push(hp.join(".icons"));
    }
    dirs.into_iter()
        .any(|base| base.join(name).join("index.theme").is_file())
}

/// Native Fedora Qt 6.11.2 Quickshell provider for Caelestia Shell.
///
/// Launches `/usr/bin/quickshell-fedora` directly with `/usr/lib64` first in
/// `LD_LIBRARY_PATH` and `/usr/lib64/qt6/qml` first in `QML2_IMPORT_PATH` so
/// Fedora's Qt 6.11.2 ABI and our native `M3Shapes` QML module always win over
/// legacy bundled Arch/Qt 6.12 binaries, while keeping Caelestia's helper libs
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
        [
            PathBuf::from("/usr/bin/quickshell-fedora"),
            PathBuf::from("/usr/bin/qs"),
            PathBuf::from("/usr/bin/quickshell"),
        ]
        .into_iter()
        .find(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("/usr/bin/quickshell-fedora"))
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

    fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
        std::fs::create_dir_all(dst)?;
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            let src_path = entry.path();
            let dst_path = dst.join(entry.file_name());
            if file_type.is_symlink() {
                if let Ok(target) = std::fs::read_link(&src_path) {
                    let _ = std::fs::remove_file(&dst_path);
                    let _ = std::os::unix::fs::symlink(target, &dst_path);
                }
            } else if file_type.is_dir() {
                Self::copy_dir_recursive(&src_path, &dst_path)?;
            } else if file_type.is_file() {
                std::fs::copy(&src_path, &dst_path)?;
            }
        }
        Ok(())
    }

    fn ensure_user_config_seeded(&self) -> PathBuf {
        let user_dir = PathBuf::from(Self::user_home()).join(".config/quickshell/caelestia");
        let skel_dir = PathBuf::from("/etc/skel/.config/quickshell/caelestia");
        if user_dir.join("shell.qml").is_file() {
            // Non-destructively upgrade Background.qml for existing dnf-upgrade users so
            // SolarWallpaper Continuous Loop shines cleanly behind Caelestia's desktop clock.
            let user_bg = user_dir.join("modules/background/Background.qml");
            let skel_bg = skel_dir.join("modules/background/Background.qml");
            if skel_bg.is_file() {
                let needs_sync = std::fs::read_to_string(&user_bg)
                    .map(|s| !s.contains("solarLoopActive"))
                    .unwrap_or(true);
                if needs_sync {
                    let _ = std::fs::copy(&skel_bg, &user_bg);
                }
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
                return user_dir;
            }
        }
        self.active_config_dir()
    }

    fn base_cmd(&self) -> tokio::process::Command {
        let mut cmd = tokio::process::Command::new(&self.qs_bin);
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

        // Keep Fedora /usr/lib64 first so Qt 6.11.2 libraries win cleanly, while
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

        let icon_theme = std::env::var("QS_ICON_THEME")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| {
                let app = solar_common::SolarConfig::load().effective_appearance();
                resolve_caelestia_icon_theme(&app, is_icon_theme_installed_system)
            });
        cmd.env("QS_ICON_THEME", icon_theme);

        super::apply_cursor_env(&mut cmd);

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
        super::find_uid_process_pids(|_, text| {
            (text.contains("qs") || text.contains("quickshell"))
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
        (self.qs_bin.is_file() || self.qs_bin == Path::new("quickshell-fedora"))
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
        anyhow::ensure!(
            self.qs_bin.is_file() && config_dir.join("shell.qml").is_file(),
            "Caelestia kurulu değil veya shell.qml bulunamadı: {:?} / {:?}",
            self.qs_bin,
            config_dir
        );

        info!(
            "Caelestia Shell (Fedora Qt6) başlatılıyor: {:?} --path {:?} (FullMode: {})",
            self.qs_bin, config_dir, self.is_full_mode
        );

        let mut cmd = self.cmd_for_dir(&config_dir);
        cmd.args(["--no-duplicate", "--daemonize"]);

        let mut child = cmd.spawn().context("Cannot start Caelestia shell")?;
        tokio::spawn(async move {
            let _ = child.wait().await;
        });

        // Verify real IPC readiness (fail fast if process exits prematurely)
        for tick in 0..200 {
            sleep(Duration::from_millis(100)).await;
            if self.is_bar_open().await.is_ok() {
                info!("Caelestia Shell başarıyla aktifleşti ({}ms).", (tick + 1) * 100);
                self.ensure_bar_state(self.is_full_mode).await?;
                return Ok(());
            }
            if tick >= 20 && self.get_pids().await.is_empty() {
                break;
            }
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
        bail!("Caelestia Shell başlatılamadı veya IPC hazır olmadı!\n{tail}");
    }

    async fn stop(&self) -> Result<()> {
        let pids = self.get_pids().await;
        if pids.is_empty() {
            return Ok(());
        }

        info!("Caelestia Shell sonlandırılıyor (PID'ler: {:?})...", pids);

        for pid in &pids {
            let _ = tokio::process::Command::new("kill")
                .args(["-TERM", &pid.to_string()])
                .status()
                .await;
        }

        for _ in 0..20 {
            if self.get_pids().await.is_empty() {
                info!("Caelestia Shell başarıyla sonlandırıldı.");
                return Ok(());
            }
            sleep(Duration::from_millis(100)).await;
        }

        warn!("Caelestia Shell SIGTERM'e yanıt vermedi, SIGKILL uygulanıyor...");
        for pid in self.get_pids().await {
            let _ = tokio::process::Command::new("kill")
                .args(["-KILL", &pid.to_string()])
                .status()
                .await;
        }

        sleep(Duration::from_millis(150)).await;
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
        if self.get_pids().await.is_empty() {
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
                "Expected {removed} to be explicitly removed so Fedora Qt 6.11.2 plugins load"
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
}
