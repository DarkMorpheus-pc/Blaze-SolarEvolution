use super::{ProcessExt, ShellProvider};
use crate::actions::ShellAction;
use anyhow::{bail, Context, Result};
use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::time::sleep;
use tracing::{info, warn};

/// Native Rust/wgpu SolarUI desktop shell provider (`solarui-layer`).
///
/// Experimental beta shell unlocked via `SolarShellConfig::experimental_features`.
/// Features Dynamic Island 2.0, M3 Expressive spring physics, native Wayland
/// `ext-background-effect-v1` frosted blur, and Win10X expanding background-app taskbar.
pub struct SolarNativeProvider {
    binary_override: Option<PathBuf>,
}

impl Default for SolarNativeProvider {
    fn default() -> Self {
        Self {
            binary_override: None,
        }
    }
}

impl SolarNativeProvider {
    pub fn new() -> Self {
        Self::default()
    }

    /// Candidate paths checked dynamically at runtime (zero hardcoded user home paths).
    pub fn candidate_binary_paths() -> Vec<PathBuf> {
        let mut out = Vec::new();
        if let Some(env_bin) = std::env::var_os("SOLARUI_NATIVE_BIN").filter(|v| !v.is_empty()) {
            out.push(PathBuf::from(env_bin));
        }
        out.push(PathBuf::from("/usr/bin/solarui-layer"));
        out.push(PathBuf::from("/usr/local/bin/solarui-layer"));
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            let hp = PathBuf::from(home);
            out.push(hp.join(".local/bin/solarui-layer"));
        }
        out
    }

    pub fn resolve_binary_in(candidates: &[PathBuf]) -> Option<PathBuf> {
        candidates.iter().find(|p| p.is_file()).cloned()
    }

    pub fn resolve_binary(&self) -> Option<PathBuf> {
        if let Some(ref ov) = self.binary_override {
            return ov.is_file().then(|| ov.clone());
        }
        Self::resolve_binary_in(&Self::candidate_binary_paths())
    }

    /// Synchronous availability helper for GTK Settings UI readiness indicator.
    pub fn is_binary_available() -> bool {
        Self::resolve_binary_in(&Self::candidate_binary_paths()).is_some()
    }

    pub fn matches_daemon_proc(comm: &str, cmdline: &str) -> bool {
        (comm == "solarui-layer" || comm.starts_with("solarui-layer"))
            && !cmdline.contains(" msg ")
            && !cmdline.contains(" ctl ")
            && !cmdline.contains(" --help")
            && !cmdline.contains(" -h")
    }

    /// Safety net: if `solarui-layer` crashed or was terminated via signal before restoring
    /// Win10X parked windows, rescue any windows left on Niri's `"background"` workspace
    /// using typed `solar-niri` IPC (automatic socket discovery, case-insensitive match, unique IDs).
    async fn rescue_niri_background_windows() {
        if let Ok(client) = solar_niri::NiriClient::new() {
            if let Ok(restored) =
                crate::we10x_profile::unminimize_all_windows_with_client(&client).await
            {
                if restored > 0 {
                    info!(
                        "Rescued {restored} backgrounded window(s) while stopping SolarUI Native"
                    );
                }
            }
        }
    }

    async fn get_pids(&self) -> Vec<i32> {
        super::find_uid_process_pids(Self::matches_daemon_proc)
    }

    pub fn ipc_args(action: ShellAction) -> &'static [&'static str] {
        match action {
            ShellAction::Launcher => &["msg", "launcher"],
            ShellAction::ControlCenter => &["msg", "quick"],
            ShellAction::Dashboard => &["msg", "dashboard"],
            ShellAction::Session => &["msg", "power"],
            ShellAction::Settings => &["msg", "settings"],
            ShellAction::Overview => &["msg", "workspaces"],
            ShellAction::WindowSwitcher => &["msg", "background"],
        }
    }

    fn cmd_for(&self, bin: &Path) -> tokio::process::Command {
        let mut cmd = tokio::process::Command::new(bin);
        cmd.env_remove("LD_LIBRARY_PATH")
            .env_remove("QT_PLUGIN_PATH")
            .env_remove("QT_QPA_PLATFORM_PLUGIN_PATH")
            .env_remove("QML2_IMPORT_PATH")
            .env_remove("QML_IMPORT_PATH");

        let wayland_disp = std::env::var("WAYLAND_DISPLAY").ok().or_else(|| {
            let rt = std::env::var("XDG_RUNTIME_DIR").ok()?;
            let mut sockets: Vec<String> = std::fs::read_dir(&rt)
                .ok()?
                .flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    (n.starts_with("wayland-") && !n.ends_with(".lock")).then_some(n)
                })
                .collect();
            sockets.sort();
            sockets.pop()
        });
        if let Some(d) = wayland_disp {
            cmd.env("WAYLAND_DISPLAY", d);
        }
        if let Ok(rt) = std::env::var("XDG_RUNTIME_DIR") {
            cmd.env("XDG_RUNTIME_DIR", rt);
        }
        if let Ok(sock) = solar_niri::find_niri_socket() {
            cmd.env("NIRI_SOCKET", sock);
        }
        cmd.env("XDG_CURRENT_DESKTOP", "SolarUI:Niri")
            .env("XDG_SESSION_DESKTOP", "SolarUI:Niri");
        super::apply_common_shell_env(&mut cmd, None);
        cmd
    }
}

#[async_trait]
impl ShellProvider for SolarNativeProvider {
    fn name(&self) -> &'static str {
        "solar-native"
    }

    async fn is_installed(&self) -> bool {
        self.resolve_binary().is_some()
    }

    async fn start(&self) -> Result<()> {
        if self.health_check().await.unwrap_or(false) {
            return Ok(());
        }
        if !self.get_pids().await.is_empty() {
            self.stop().await?;
        }
        let Some(bin) = self.resolve_binary() else {
            bail!(
                "SolarUI Native (Beta) ikilisi (solarui-layer) bulunamadı. \
                 /usr/bin/solarui-layer veya ~/.local/bin/solarui-layer konumuna kurun."
            );
        };

        info!("Starting SolarUI Native (Beta) shell from {:?}", bin);
        let mut cmd = self.cmd_for(&bin);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(unix)]
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
        let mut child = cmd
            .spawn()
            .with_context(|| format!("Cannot start SolarUI Native shell ({})", bin.display()))?;

        // Poll IPC readiness up to 10s, failing fast if the process exits early.
        for _ in 0..100 {
            sleep(Duration::from_millis(100)).await;
            match child.try_wait() {
                Ok(Some(status)) => {
                    bail!("solarui-layer exited prematurely with status: {status}");
                }
                Ok(None) => {}
                Err(_) => {}
            }
            if self.health_check().await.unwrap_or(false) {
                tokio::spawn(async move {
                    let _ = child.wait().await;
                });
                return Ok(());
            }
        }
        let _ = child.kill().await;
        let _ = self.stop().await;
        bail!("SolarUI Native shell did not respond to IPC ping within 10s")
    }

    async fn stop(&self) -> Result<()> {
        let pids = self.get_pids().await;
        if pids.is_empty() {
            Self::rescue_niri_background_windows().await;
            return Ok(());
        }
        // Send graceful IPC quit first so solarui-layer restores all Win10X backgrounded windows
        if let Some(bin) = self.resolve_binary() {
            let _ = self.cmd_for(&bin).args(["msg", "quit"]).output_timeout().await;
            for _ in 0..20 {
                if self.get_pids().await.is_empty() {
                    Self::rescue_niri_background_windows().await;
                    return Ok(());
                }
                sleep(Duration::from_millis(40)).await;
            }
        }
        let remaining = self.get_pids().await;
        if remaining.is_empty() {
            Self::rescue_niri_background_windows().await;
            return Ok(());
        }
        let tracked = super::signal_pid_tree(&remaining, "-TERM").await;
        for _ in 0..40 {
            if self.get_pids().await.is_empty() {
                Self::rescue_niri_background_windows().await;
                return Ok(());
            }
            sleep(Duration::from_millis(40)).await;
        }
        warn!("SolarUI Native shell ignored SIGTERM; terminating owned PIDs");
        let stubborn = self.get_pids().await;
        let _ = super::signal_pid_tree(&stubborn, "-KILL").await;
        super::kill_pids_direct(&tracked, libc::SIGKILL);
        sleep(Duration::from_millis(100)).await;
        Self::rescue_niri_background_windows().await;
        anyhow::ensure!(
            self.get_pids().await.is_empty(),
            "SolarUI Native processes could not be stopped"
        );
        Ok(())
    }

    async fn process_alive(&self) -> bool {
        !self.get_pids().await.is_empty()
    }

    async fn health_check(&self) -> Result<bool> {
        if self.get_pids().await.is_empty() {
            return Ok(false);
        }
        let Some(bin) = self.resolve_binary() else {
            return Ok(false);
        };
        let output = match self.cmd_for(&bin).args(["msg", "ping"]).output_timeout().await {
            Ok(out) => out,
            Err(_) => return Ok(false),
        };
        Ok(output.status.success()
            && String::from_utf8_lossy(&output.stdout)
                .trim()
                .eq_ignore_ascii_case("pong"))
    }

    async fn dispatch(&self, action: ShellAction) -> Result<()> {
        if action == ShellAction::Overview {
            if let Ok(st) = tokio::process::Command::new("niri")
                .args(["msg", "action", "toggle-overview"])
                .status()
                .await
            {
                if st.success() {
                    return Ok(());
                }
            }
        }
        let Some(bin) = self.resolve_binary() else {
            bail!("SolarUI Native binary (solarui-layer) is not installed");
        };
        self.cmd_for(&bin)
            .args(Self::ipc_args(action))
            .checked_status()
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solar_actions_have_stable_native_ipc_commands() {
        assert_eq!(SolarNativeProvider::ipc_args(ShellAction::Launcher), &["msg", "launcher"]);
        assert_eq!(SolarNativeProvider::ipc_args(ShellAction::ControlCenter), &["msg", "quick"]);
        assert_eq!(SolarNativeProvider::ipc_args(ShellAction::Dashboard), &["msg", "dashboard"]);
        assert_eq!(SolarNativeProvider::ipc_args(ShellAction::Session), &["msg", "power"]);
        assert_eq!(SolarNativeProvider::ipc_args(ShellAction::Settings), &["msg", "settings"]);
        assert_eq!(SolarNativeProvider::ipc_args(ShellAction::WindowSwitcher), &["msg", "background"]);
    }

    #[test]
    fn daemon_proc_matcher_ignores_ipc_client_invocations() {
        assert!(SolarNativeProvider::matches_daemon_proc("solarui-layer", "/usr/bin/solarui-layer"));
        assert!(!SolarNativeProvider::matches_daemon_proc(
            "solarui-layer",
            "/usr/bin/solarui-layer msg ping"
        ));
        assert!(!SolarNativeProvider::matches_daemon_proc(
            "solarui-layer",
            "/usr/bin/solarui-layer ctl status"
        ));
        assert!(!SolarNativeProvider::matches_daemon_proc(
            "solarui-layer",
            "/usr/bin/solarui-layer --help"
        ));
        assert!(!SolarNativeProvider::matches_daemon_proc("noctalia", "noctalia"));
    }

    #[test]
    fn resolve_binary_picks_first_existing_candidate() {
        let tmp = tempfile::tempdir().unwrap();
        let missing = tmp.path().join("nope");
        let existing = tmp.path().join("solarui-layer");
        std::fs::write(&existing, b"bin").unwrap();
        let found = SolarNativeProvider::resolve_binary_in(&[missing, existing.clone()]);
        assert_eq!(found, Some(existing));
    }
}
