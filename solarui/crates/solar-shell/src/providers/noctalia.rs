use super::{ProcessExt, ShellProvider};
use crate::actions::ShellAction;
use anyhow::{bail, Result};
use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::time::sleep;
use tracing::{info, warn};

pub struct NoctaliaProvider {
    binary_path: PathBuf,
    assets_dir: PathBuf,
}

impl Default for NoctaliaProvider {
    fn default() -> Self {
        let home = std::env::var("HOME").unwrap_or_else(|_| {
            std::env::var("USER").map(|u| format!("/home/{}", u)).unwrap_or_else(|_| "/tmp".to_string())
        });
        let usr_bin = PathBuf::from("/usr/bin/noctalia");
        let local_bin = PathBuf::from(&home).join(".local/bin/noctalia");
        let bin = if usr_bin.exists() {
            usr_bin
        } else if local_bin.exists() {
            local_bin
        } else {
            PathBuf::from("/usr/bin/noctalia")
        };

        // Prefer our product assets, including when running directly from a checkout.
        // The session's branding must not be overwritten with upstream translations.
        let mut candidates = vec![
            PathBuf::from(&home).join(".local/share/solarui/noctalia-assets"),
            PathBuf::from("/usr/share/solarui/noctalia-assets"),
        ];
        if let Ok(exe) = std::env::current_exe() {
            if let Some(parent) = exe.parent() {
                candidates.push(parent.join("../../data/noctalia-assets"));
            }
        }
        if let Some(assets) = std::env::var_os("NOCTALIA_ASSETS_DIR") {
            candidates.push(PathBuf::from(assets));
        }
        candidates.push(PathBuf::from(&home).join(".local/share/noctalia/assets"));
        let assets = candidates.into_iter()
            .find(|path| path.join("translations/en.json").is_file())
            .unwrap_or_else(|| PathBuf::from("/usr/share/noctalia/assets"));

        Self {
            binary_path: bin,
            assets_dir: assets,
        }
    }
}

impl NoctaliaProvider {
    pub fn new() -> Self {
        Self::default()
    }

    async fn get_pids(&self) -> Vec<i32> {
        super::find_uid_process_pids(|comm, text| comm == "noctalia" && !text.contains(" msg "))
    }

    fn cmd(&self) -> tokio::process::Command {
        let mut cmd = tokio::process::Command::new(&self.binary_path);
        cmd.env("NOCTALIA_ASSETS_DIR", &self.assets_dir);
        // Clean any Quickshell/Caelestia library or Qt plugin paths if switching from Caelestia
        cmd.env_remove("LD_LIBRARY_PATH");
        cmd.env_remove("QT_PLUGIN_PATH");
        cmd.env_remove("QT_QPA_PLATFORM_PLUGIN_PATH");
        cmd.env_remove("QML2_IMPORT_PATH");
        cmd.env_remove("QML_IMPORT_PATH");

        let wayland_disp = if let Ok(d) = std::env::var("WAYLAND_DISPLAY") {
            Some(d)
        } else if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
            let mut found = None;
            if let Ok(entries) = std::fs::read_dir(&runtime_dir) {
                let mut sockets: Vec<String> = entries
                    .flatten()
                    .filter_map(|e| {
                        let name = e.file_name().to_string_lossy().to_string();
                        if name.starts_with("wayland-") && !name.ends_with(".lock") {
                            Some(name)
                        } else {
                            None
                        }
                    })
                    .collect();
                sockets.sort();
                if let Some(last) = sockets.last() {
                    found = Some(last.clone());
                }
            }
            found
        } else {
            None
        };

        if let Some(d) = wayland_disp {
            cmd.env("WAYLAND_DISPLAY", d);
        }
        if let Ok(s) = std::env::var("XDG_RUNTIME_DIR") {
            cmd.env("XDG_RUNTIME_DIR", s);
        }
        if let Ok(sock) = solar_niri::find_niri_socket() {
            cmd.env("NIRI_SOCKET", sock);
        }
        cmd.env("XDG_CURRENT_DESKTOP", "SolarUI");
        cmd.env("XDG_SESSION_DESKTOP", "SolarUI");
        super::apply_common_shell_env(&mut cmd, None);
        cmd
    }

    pub async fn lock_session(&self) -> Result<()> {
        self.cmd()
            .args(["msg", "session", "lock"])
            .checked_status()
            .await
    }
}

#[async_trait]
impl ShellProvider for NoctaliaProvider {
    fn name(&self) -> &'static str {
        "Noctalia v5"
    }

    async fn is_installed(&self) -> bool {
        self.binary_path.exists() || Path::new("/usr/bin/noctalia").exists()
    }

    async fn start(&self) -> Result<()> {
        let _ = crate::noctalia_config::restore_super_wallpaper_lock_override();
        let sanitized = crate::noctalia_config::sanitize_noctalia_settings_toml();
        if self.health_check().await.unwrap_or(false) {
            if sanitized {
                let _ = self.cmd().args(["msg", "reload"]).status().await;
            }
            info!("Noctalia v5 zaten calisiyor.");
            return Ok(());
        }

        if !self.get_pids().await.is_empty() {
            self.stop().await?;
        }

        info!(
            "Noctalia v5 native kabugu baslatiliyor: {:?}",
            self.binary_path
        );

        let mut cmd = self.cmd();
        cmd.arg("--daemon");

        let started = std::time::Instant::now();
        let mut child = cmd.spawn()?;
        // Noctalia --daemon blocks the parent until the background daemon signals readiness
        // over its internal pipe; awaiting it cleanly avoids spawning dozens of redundant
        // `noctalia msg status` subprocesses during startup.
        match tokio::time::timeout(Duration::from_millis(2500), child.wait()).await {
            Ok(Ok(status)) if status.success() => {
                if self.health_check().await.unwrap_or(false) {
                    info!(
                        "Noctalia v5 basariyla baslatildi ve dogrulandi ({}ms).",
                        started.elapsed().as_millis()
                    );
                    return Ok(());
                }
            }
            Ok(_) => {}
            Err(_) => {
                tokio::spawn(async move {
                    let _ = child.wait().await;
                });
            }
        }

        let mut tried_software_gl = false;
        let deadline = started + Duration::from_secs(10);
        let mut ticks: u32 = 0;
        while std::time::Instant::now() < deadline {
            ticks += 1;
            if self.health_check().await.unwrap_or(false) {
                info!(
                    "Noctalia v5 basariyla baslatildi ve dogrulandi ({}ms).",
                    started.elapsed().as_millis()
                );
                return Ok(());
            }
            if !tried_software_gl && ticks >= 4 && self.get_pids().await.is_empty() {
                tried_software_gl = true;
                warn!(
                    "Noctalia v5 donanim EGL baslatmasinda erken sonlandi; eski GPU uyumlulugu icin LIBGL_ALWAYS_SOFTWARE=1 ile yeniden deneniyor..."
                );
                let mut sw_cmd = self.cmd();
                sw_cmd.env("LIBGL_ALWAYS_SOFTWARE", "1");
                sw_cmd.env("GALLIUM_DRIVER", "llvmpipe");
                sw_cmd.arg("--daemon");
                if let Ok(mut sw_child) = sw_cmd.spawn() {
                    let _ = tokio::time::timeout(Duration::from_millis(2000), sw_child.wait()).await;
                    tokio::spawn(async move {
                        let _ = sw_child.wait().await;
                    });
                }
                continue;
            }
            sleep(Duration::from_millis(60)).await;
        }

        bail!("Noctalia v5 baslatilamadi veya zaman asimina ugradi!");
    }

    async fn stop(&self) -> Result<()> {
        let pids = self.get_pids().await;
        if pids.is_empty() {
            return Ok(());
        }

        info!("Noctalia v5 sonlandiriliyor (PID'ler: {:?})...", pids);

        // 1. Asama: Dogrudan SIGTERM gonder (pkill alt sureci olmadan)
        let tracked = super::signal_pid_tree(&pids, "-TERM").await;

        // 2. Asama: Kapanmasini dogrula (en fazla 1.5 saniye, 25ms yoklama)
        for _ in 0..60 {
            if self.get_pids().await.is_empty() {
                let leftovers: Vec<i32> = tracked
                    .iter()
                    .copied()
                    .filter(|pid| !pids.contains(pid))
                    .collect();
                super::kill_pids_direct(&leftovers, libc::SIGTERM);
                info!("Noctalia v5 basariyla ve temiz bir sekilde kapandi.");
                return Ok(());
            }
            sleep(Duration::from_millis(25)).await;
        }

        // 3. Asama: Hala kapanmadiysa SIGKILL ile zorla kapat
        warn!("Noctalia v5 SIGTERM'e yanit vermedi, SIGKILL uygulaniyor...");
        let remaining = self.get_pids().await;
        let _ = super::signal_pid_tree(&remaining, "-KILL").await;
        super::kill_pids_direct(&tracked, libc::SIGKILL);

        sleep(Duration::from_millis(120)).await;
        if self.get_pids().await.is_empty() {
            info!("Noctalia v5 zorlanarak temizlendi.");
            Ok(())
        } else {
            bail!("Noctalia v5 surecleri sonlandirilamadi!");
        }
    }

    async fn process_alive(&self) -> bool {
        !self.get_pids().await.is_empty()
    }

    async fn health_check(&self) -> Result<bool> {
        if self.get_pids().await.is_empty() {
            return Ok(false);
        }
        let mut cmd = self.cmd();
        cmd.args(["msg", "status"]);
        let output = match cmd.output_timeout().await {
            Ok(o) => o,
            Err(_) => return Ok(false),
        };
        if !output.status.success() {
            return Ok(false);
        }
        let status: serde_json::Value = match serde_json::from_slice(&output.stdout) {
            Ok(v) => v,
            Err(_) => return Ok(false),
        };
        Ok(status.is_object())
    }

    async fn dispatch(&self, action: ShellAction) -> Result<()> {
        info!("Noctalia IPC yonlendiriliyor: {:?}", action);

        let res = match action {
            ShellAction::Launcher => self.cmd()
                .args(["msg", "panel-toggle", "launcher"])
                .checked_status()
                .await
                .map(|_| ())
                .map_err(|e| anyhow::anyhow!(e)),
            ShellAction::ControlCenter | ShellAction::Dashboard => {
                self.cmd()
                    .args(["msg", "panel-toggle", "control-center"])
                    .checked_status()
                    .await
                    .map(|_| ())
                    .map_err(|e| anyhow::anyhow!(e))
            }
            ShellAction::Session => self.cmd()
                .args(["msg", "panel-toggle", "session"])
                .checked_status()
                .await
                .map(|_| ())
                .map_err(|e| anyhow::anyhow!(e)),
            ShellAction::Settings => {
                let status = self.cmd()
                    .args(["msg", "settings-toggle"])
                    .checked_status()
                    .await;
                if status.is_ok() {
                    Ok(())
                } else {
                    // Fallback to internal solar-shell settings window
                    tokio::process::Command::new("solar-shell")
                        .arg("settings")
                        .spawn()
                        .map(|_| ())
                        .map_err(|e| anyhow::anyhow!(e))
                }
            }
            ShellAction::Overview | ShellAction::WindowSwitcher => {
                tokio::process::Command::new(&self.binary_path)
                    .args(["msg", "window-switcher"])
                    .checked_status()
                    .await
                    .map(|_| ())
                    .map_err(|e| anyhow::anyhow!(e))
            }
        };

        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmd_sanitizes_caelestia_qt_and_ld_env_vars() {
        let provider = NoctaliaProvider::new();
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
                "Expected {key} to be explicitly removed in NoctaliaProvider::cmd()"
            );
        }
    }
}
