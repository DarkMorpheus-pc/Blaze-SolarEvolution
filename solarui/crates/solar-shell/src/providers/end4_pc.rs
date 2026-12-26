use super::{ProcessExt, ShellProvider};
use crate::actions::ShellAction;
use anyhow::{bail, Context, Result};
use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::time::sleep;
use tracing::{info, warn};

/// Supervised end4-pC Quickshell provider.
///
/// The provider deliberately selects the config by an absolute path. It does
/// not copy executable QML into the user's home and never uses `killall qs`,
/// because other SolarUI engines may also use Quickshell.
pub struct End4PcProvider {
    qs_bin: PathBuf,
    config_dir: PathBuf,
}

const DEFAULT_END4_PATCH_QML: &str = "/usr/share/solarui/patches/end4-pC-Background.qml";

/// Builds a non-mutating runtime symlink overlay in `runtime_base/end4-pC-overlay` when
/// an on-disk `stock_dir` has an older `Background.qml` lacking `solarLoopActive`,
/// eliminating destructive `%posttrans` `cp -f` mutations against package payloads.
pub fn resolve_runtime_config_dir(
    stock_dir: &Path,
    patch_qml: &Path,
    runtime_base: &Path,
) -> PathBuf {
    if !patch_qml.is_file() {
        return stock_dir.to_path_buf();
    }
    let stock_bg = stock_dir.join("modules/ii/background/Background.qml");
    if let (Ok(cur), Ok(patched)) = (std::fs::read(&stock_bg), std::fs::read(patch_qml)) {
        if cur == patched
            || std::str::from_utf8(&cur).is_ok_and(|text| text.contains("solarLoopActive"))
        {
            return stock_dir.to_path_buf();
        }
    } else if !stock_dir.join("shell.qml").is_file() {
        return stock_dir.to_path_buf();
    }

    let overlay = runtime_base.join("end4-pC-overlay");
    let overlay_bg = overlay.join("modules/ii/background/Background.qml");
    if overlay.join("shell.qml").exists()
        && std::fs::read_link(&overlay_bg).is_ok_and(|target| target == patch_qml)
    {
        return overlay;
    }
    if rebuild_end4_overlay(stock_dir, patch_qml, &overlay).is_ok() {
        overlay
    } else {
        stock_dir.to_path_buf()
    }
}

fn symlink_entry_dir(src_dir: &Path, dst_dir: &Path, skip_name: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(dst_dir)?;
    for entry in std::fs::read_dir(src_dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == std::ffi::OsStr::new(skip_name) {
            continue;
        }
        let target = dst_dir.join(&name);
        if target.symlink_metadata().is_ok() {
            continue;
        }
        std::os::unix::fs::symlink(entry.path(), &target)?;
    }
    Ok(())
}

fn rebuild_end4_overlay(stock_dir: &Path, patch_qml: &Path, overlay: &Path) -> std::io::Result<()> {
    if let Ok(meta) = std::fs::symlink_metadata(overlay) {
        if meta.file_type().is_symlink() {
            std::fs::remove_file(overlay)?;
        } else {
            std::fs::remove_dir_all(overlay)?;
        }
    }
    symlink_entry_dir(stock_dir, overlay, "modules")?;
    let src_modules = stock_dir.join("modules");
    let dst_modules = overlay.join("modules");
    symlink_entry_dir(&src_modules, &dst_modules, "ii")?;
    let src_ii = src_modules.join("ii");
    let dst_ii = dst_modules.join("ii");
    symlink_entry_dir(&src_ii, &dst_ii, "background")?;
    let src_bg = src_ii.join("background");
    let dst_bg = dst_ii.join("background");
    symlink_entry_dir(&src_bg, &dst_bg, "Background.qml")?;
    std::os::unix::fs::symlink(patch_qml, dst_bg.join("Background.qml"))?;
    Ok(())
}

impl Default for End4PcProvider {
    fn default() -> Self {
        let home_opt = std::env::var("HOME").ok().filter(|s| !s.trim().is_empty());
        let checkout = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("../../vendor/end4-pC")));
        let candidates = [
            std::env::var_os("SOLARUI_END4_PC_DIR").map(PathBuf::from),
            Some(PathBuf::from("/usr/share/quickshell/end4-pC")),
            Some(PathBuf::from("/etc/xdg/quickshell/end4-pC")),
            home_opt.map(|h| PathBuf::from(h).join(".config/quickshell/end4-pC")),
            checkout,
        ];
        let base_dir = candidates
            .into_iter()
            .flatten()
            .find(|path| path.join("shell.qml").is_file())
            .unwrap_or_else(|| PathBuf::from("/usr/share/quickshell/end4-pC"));
        let config_dir = resolve_runtime_config_dir(
            &base_dir,
            Path::new(DEFAULT_END4_PATCH_QML),
            &solar_common::get_solar_runtime_dir(),
        );

        let qs_bin = solar_common::resolve_quickshell_binary();

        Self { qs_bin, config_dir }
    }
}

impl End4PcProvider {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    pub fn resolve_active_launch_dir() -> PathBuf {
        let provider = Self::new();
        if let Some(live) = crate::providers::find_running_quickshell_path(&["end4-pC"]) {
            return live;
        }
        provider.config_dir
    }

    fn resolved_qs_bin(&self) -> PathBuf {
        solar_common::resolve_quickshell_binary_checked().unwrap_or_else(|| self.qs_bin.clone())
    }

    fn cmd(&self) -> tokio::process::Command {
        let mut cmd = tokio::process::Command::new(self.resolved_qs_bin());
        // Clean any Caelestia custom Quickshell/Qt library or QML import paths so end4-pC uses Fedora Qt6 ABI cleanly
        cmd.env_remove("LD_LIBRARY_PATH")
            .env_remove("QT_PLUGIN_PATH")
            .env_remove("QT_QPA_PLATFORM_PLUGIN_PATH")
            .env_remove("QML2_IMPORT_PATH")
            .env_remove("QML_IMPORT_PATH")
            .args(["--path"])
            .arg(&self.config_dir)
            .env("XDG_CURRENT_DESKTOP", "SolarUI:Niri")
            .env("XDG_SESSION_DESKTOP", "SolarUI:Niri")
            .env("QT_QPA_PLATFORM", "wayland");
        if let Ok(value) = std::env::var("WAYLAND_DISPLAY") {
            cmd.env("WAYLAND_DISPLAY", value);
        }
        if let Ok(value) = std::env::var("XDG_RUNTIME_DIR") {
            cmd.env("XDG_RUNTIME_DIR", value);
        }
        if let Ok(sock) = solar_niri::find_niri_socket() {
            cmd.env("NIRI_SOCKET", sock);
        }
        cmd.env("QML_DISK_CACHE", "aot,qmlc-write,qmlc-read");
        super::apply_common_shell_env(&mut cmd, None);
        cmd
    }

    async fn get_pids(&self) -> Vec<i32> {
        let needle = self.config_dir.to_string_lossy();
        super::find_uid_process_pids(|comm, text| {
            super::is_quickshell_comm(comm)
                && text.contains(needle.as_ref())
                && !text.contains(" ipc ")
        })
    }

    async fn ipc(&self, target: &str, function: &str) -> Result<std::process::Output> {
        self.cmd()
            .args(["ipc", "call", target, function])
            .output_timeout()
            .await
    }

    async fn ipc_checked(&self, target: &str, function: &str) -> Result<()> {
        let output = self.ipc(target, function).await?;
        anyhow::ensure!(
            output.status.success(),
            "end4-pC IPC failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(())
    }

    fn ipc_target(action: ShellAction) -> (&'static str, &'static str) {
        match action {
            ShellAction::Launcher | ShellAction::Overview | ShellAction::WindowSwitcher => {
                ("search", "toggle")
            }
            ShellAction::ControlCenter | ShellAction::Dashboard => ("sidebarRight", "toggle"),
            ShellAction::Session => ("session", "toggle"),
            ShellAction::Settings => ("settings", "toggle"),
        }
    }

    pub async fn lock_session(&self) -> Result<()> {
        self.ipc_checked("lock", "activate").await
    }

    pub async fn is_locked(&self) -> bool {
        let Ok(out) = self.ipc("lock", "isLocked").await else {
            return false;
        };
        out.status.success()
            && String::from_utf8_lossy(&out.stdout)
                .trim()
                .eq_ignore_ascii_case("true")
    }
}

#[async_trait]
impl ShellProvider for End4PcProvider {
    fn name(&self) -> &'static str {
        "end4-pC"
    }

    async fn is_installed(&self) -> bool {
        self.config_dir.join("shell.qml").is_file()
            && solar_common::resolve_quickshell_binary_checked().is_some()
    }

    async fn start(&self) -> Result<()> {
        if self.health_check().await.unwrap_or(false) {
            return Ok(());
        }
        if !self.get_pids().await.is_empty() {
            self.stop().await?;
        }
        anyhow::ensure!(
            self.is_installed().await,
            "end4-pC or a Qt6-ABI-compatible Quickshell binary is not installed"
        );

        super::sync_external_shell_languages(solar_common::SolarConfig::load().ui_language);
        info!(
            "Starting end4-pC from {:?} using {:?}",
            self.config_dir,
            self.resolved_qs_bin()
        );
        let child = self
            .cmd()
            .arg("--daemonize")
            .spawn()
            .context("Cannot start end4-pC")?;

        // First launch creates configuration and shader caches, while broken ABI
        // or early crashes fail fast instead of stalling for 30s on a blank screen.
        let outcome = super::wait_for_quickshell_daemon_ready(
            child,
            Duration::from_secs(30),
            Duration::from_millis(160),
            10,
            || async { self.health_check().await.unwrap_or(false) },
            || async { !self.get_pids().await.is_empty() },
        )
        .await;
        if outcome == super::DaemonReadyOutcome::Ready {
            return Ok(());
        }
        let diagnostics = self
            .cmd()
            .arg("log")
            .output_timeout()
            .await
            .map(|out| {
                format!(
                    "{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                )
            })
            .unwrap_or_else(|error| format!("log unavailable: {error:#}"));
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
        bail!("end4-pC failed to start ({outcome:?})\n{tail}")
    }

    async fn stop(&self) -> Result<()> {
        let pids = self.get_pids().await;
        if pids.is_empty() {
            return Ok(());
        }
        let tracked = super::signal_pid_tree(&pids, "-TERM").await;
        for _ in 0..80 {
            if self.get_pids().await.is_empty() {
                let leftovers: Vec<i32> = tracked
                    .iter()
                    .copied()
                    .filter(|pid| !pids.contains(pid))
                    .collect();
                super::kill_pids_direct(&leftovers, libc::SIGTERM);
                return Ok(());
            }
            sleep(Duration::from_millis(25)).await;
        }
        warn!("end4-pC ignored SIGTERM; terminating owned PIDs");
        let remaining = self.get_pids().await;
        let _ = super::signal_pid_tree(&remaining, "-KILL").await;
        super::kill_pids_direct(&tracked, libc::SIGKILL);
        sleep(Duration::from_millis(120)).await;
        anyhow::ensure!(
            self.get_pids().await.is_empty(),
            "end4-pC processes could not be stopped"
        );
        Ok(())
    }

    async fn process_alive(&self) -> bool {
        !self.get_pids().await.is_empty()
    }

    async fn health_check(&self) -> Result<bool> {
        let pids = self.get_pids().await;
        if pids.is_empty() || !super::has_quickshell_ipc_socket(&pids) {
            return Ok(false);
        }
        let output = match self.ipc("solarui", "ping").await {
            Ok(output) => output,
            Err(_) => return Ok(false),
        };
        Ok(output.status.success()
            && String::from_utf8_lossy(&output.stdout)
                .to_lowercase()
                .contains("ready"))
    }

    async fn dispatch(&self, action: ShellAction) -> Result<()> {
        let (target, function) = Self::ipc_target(action);
        self.ipc_checked(target, function).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solar_actions_have_stable_end4_pc_ipc_targets() {
        assert_eq!(
            End4PcProvider::ipc_target(ShellAction::Launcher),
            ("search", "toggle")
        );
        assert_eq!(
            End4PcProvider::ipc_target(ShellAction::ControlCenter),
            ("sidebarRight", "toggle")
        );
        assert_eq!(
            End4PcProvider::ipc_target(ShellAction::Session),
            ("session", "toggle")
        );
        assert_eq!(
            End4PcProvider::ipc_target(ShellAction::Settings),
            ("settings", "toggle")
        );
    }

    #[test]
    fn cmd_sanitizes_caelestia_qt_and_ld_env_vars() {
        let provider = End4PcProvider::new();
        let std_cmd = provider.cmd().into_std();
        let envs: Vec<(&std::ffi::OsStr, Option<&std::ffi::OsStr>)> = std_cmd.get_envs().collect();
        for key in [
            "LD_LIBRARY_PATH",
            "QT_PLUGIN_PATH",
            "QT_QPA_PLATFORM_PLUGIN_PATH",
            "QML2_IMPORT_PATH",
            "QML_IMPORT_PATH",
        ] {
            assert!(
                envs.iter().any(|(k, v)| *k == std::ffi::OsStr::new(key) && v.is_none()),
                "Expected {key} to be explicitly removed in End4PcProvider::cmd()"
            );
        }
    }

    #[test]
    fn runtime_overlay_replaces_stale_background_without_mutating_usr_share() {
        let tmp = tempfile::tempdir().unwrap();
        let stock = tmp.path().join("usr_share_end4");
        let bg_dir = stock.join("modules/ii/background");
        std::fs::create_dir_all(&bg_dir).unwrap();
        std::fs::write(stock.join("shell.qml"), "ShellRoot {}\n").unwrap();
        std::fs::write(bg_dir.join("Background.qml"), "// legacy without loop watch\n").unwrap();
        std::fs::write(bg_dir.join("OtherWidget.qml"), "// sibling\n").unwrap();

        let patch = tmp.path().join("end4-pC-Background.qml");
        std::fs::write(&patch, "// patched solarLoopActive\n").unwrap();
        let runtime = tmp.path().join("runtime");

        let resolved = resolve_runtime_config_dir(&stock, &patch, &runtime);
        assert_ne!(resolved, stock);
        assert_eq!(
            std::fs::read_to_string(resolved.join("modules/ii/background/Background.qml")).unwrap(),
            "// patched solarLoopActive\n"
        );
        assert_eq!(
            std::fs::read_to_string(resolved.join("modules/ii/background/OtherWidget.qml")).unwrap(),
            "// sibling\n"
        );
        // Stock directory remains completely untouched!
        assert_eq!(
            std::fs::read_to_string(bg_dir.join("Background.qml")).unwrap(),
            "// legacy without loop watch\n"
        );

        // When stock already matches patch, returns stock directly with zero overlay needed.
        std::fs::write(bg_dir.join("Background.qml"), "// patched solarLoopActive\n").unwrap();
        assert_eq!(resolve_runtime_config_dir(&stock, &patch, &runtime), stock);
    }
}
