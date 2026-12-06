use anyhow::Result;
use serde::{Deserialize, Serialize};
use solar_common::SolarConfig;
use std::path::PathBuf;
use tracing::{info, warn};

use crate::engine::ShellEngine;
use crate::providers::{
    CaelestiaProvider, End4PcProvider, NoctaliaProvider, ShellProvider, We10xProvider,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DesiredState {
    #[serde(default)]
    pub desired_engine: ShellEngine,
    #[serde(default = "default_profile")]
    pub desired_profile: String,
}

fn default_profile() -> String {
    "balanced".to_string()
}

impl Default for DesiredState {
    fn default() -> Self {
        Self {
            desired_engine: ShellEngine::Noctalia,
            desired_profile: default_profile(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActualEngine {
    Noctalia,
    Caelestia,
    End4Pc,
    We10x,
    Conflict,
    None,
    Failed(String),
}

impl ActualEngine {
    pub fn as_str(&self) -> &'static str {
        match self {
            ActualEngine::Noctalia => "noctalia",
            ActualEngine::Caelestia => "caelestia",
            ActualEngine::End4Pc => "end4-pc",
            ActualEngine::We10x => "we10x",
            ActualEngine::Conflict => "conflict",
            ActualEngine::None => "none",
            ActualEngine::Failed(_) => "failed",
        }
    }
}

pub struct SolarShellSupervisor {
    state_file: PathBuf,
    noctalia: NoctaliaProvider,
    caelestia: CaelestiaProvider,
    end4_pc: End4PcProvider,
    we10x: We10xProvider,
}

impl Default for SolarShellSupervisor {
    fn default() -> Self {
        let state_file = solar_common::get_solar_config_dir().join("shell_state.json");
        Self {
            state_file,
            noctalia: NoctaliaProvider::new(),
            caelestia: CaelestiaProvider::new(),
            end4_pc: End4PcProvider::new(),
            we10x: We10xProvider::new(),
        }
    }
}

impl SolarShellSupervisor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Single Source-of-Truth: SolarConfig üzerinden istenen durumu okur.
    pub fn load_desired_state(&self) -> Result<DesiredState> {
        let cfg = SolarConfig::try_load()?;
        Ok(DesiredState {
            desired_engine: cfg.shell.engine,
            desired_profile: cfg.performance.profile.as_str().to_string(),
        })
    }

    pub fn save_desired_state(&self, state: &DesiredState) -> Result<()> {
        let profile = state
            .desired_profile
            .parse()
            .map_err(|e: String| anyhow::anyhow!(e))?;
        let matching_provider = match state.desired_engine {
            ShellEngine::Noctalia => solar_common::SurfaceProvider::Noctalia,
            ShellEngine::Caelestia => solar_common::SurfaceProvider::Caelestia,
            ShellEngine::End4Pc => solar_common::SurfaceProvider::End4Pc,
            ShellEngine::We10x => solar_common::SurfaceProvider::We10x,
        };
        SolarConfig::update(|cfg| {
            cfg.shell.engine = state.desired_engine;
            cfg.shell.launcher_provider = matching_provider;
            cfg.shell.dashboard_provider = matching_provider;
            cfg.shell.bar_provider = matching_provider;
            cfg.shell.notifications_provider = matching_provider;
            cfg.shell.osd_provider = matching_provider;
            cfg.performance.profile = profile;
        })?;
        Self::sync_noctalia_state_file(state.desired_engine, matching_provider);
        // Config is authoritative; a diagnostic mirror failure must not undo a
        // successful transition or make the watchdog rewrite the configuration.
        if let Err(e) = solar_common::persistence::atomic_write(
            &self.state_file,
            &serde_json::to_vec_pretty(state)?,
        ) {
            warn!("Could not update diagnostic shell state: {e}");
        }
        Ok(())
    }

    fn sync_noctalia_state_file(engine: ShellEngine, provider: solar_common::SurfaceProvider) {
        let Ok(home) = std::env::var("HOME") else {
            return;
        };
        let path = PathBuf::from(home).join(".local/state/noctalia/settings.toml");
        if let Ok(content) = std::fs::read_to_string(&path) {
            if let Ok(mut doc) = content.parse::<toml::Value>() {
                if let Some(table) = doc.as_table_mut() {
                    if !table.contains_key("solarui") {
                        table.insert(
                            "solarui".to_string(),
                            toml::Value::Table(toml::map::Map::new()),
                        );
                    }
                    if let Some(s) = table.get_mut("solarui").and_then(|v| v.as_table_mut()) {
                        s.insert(
                            "shell_engine".to_string(),
                            toml::Value::String(engine.as_str().to_string()),
                        );
                        s.insert(
                            "launcher_provider".to_string(),
                            toml::Value::String(provider.as_str().to_string()),
                        );
                        s.insert(
                            "dashboard_provider".to_string(),
                            toml::Value::String(provider.as_str().to_string()),
                        );
                    }
                }
                if let Ok(serialized) = toml::to_string_pretty(&doc) {
                    let _ = std::fs::write(&path, serialized);
                }
            }
        }
    }

    pub fn reconcile_niri_config_symlink() {
        let Ok(home) = std::env::var("HOME") else {
            return;
        };
        let home_path = PathBuf::from(&home);
        let solar_cfg = home_path.join(".config/solarui/niri.kdl");
        let niri_dir = home_path.join(".config/niri");
        let std_cfg = niri_dir.join("config.kdl");

        if !solar_cfg.exists() {
            return;
        }

        // Ensure existing users receive the Mod+R stock shell launcher shortcut
        // (so Super+Space opens Solar Omnibar everywhere and Super+R opens end4-pC / shell search).
        Self::ensure_mod_r_launcher_keybind(&solar_cfg);
        Self::ensure_live_companion_keybinds(&solar_cfg);

        if let Ok(meta) = std::fs::symlink_metadata(&std_cfg) {
            if !meta.file_type().is_symlink() {
                let std_mtime = meta.modified().ok();
                let solar_mtime = std::fs::metadata(&solar_cfg).ok().and_then(|m| m.modified().ok());
                if let (Some(n_time), Some(s_time)) = (std_mtime, solar_mtime) {
                    if n_time > s_time {
                        info!("Detected user edit to ~/.config/niri/config.kdl; syncing to ~/.config/solarui/niri.kdl");
                        let _ = std::fs::copy(&std_cfg, &solar_cfg);
                        let _ = std::process::Command::new("niri")
                            .args(["msg", "action", "load-config-file"])
                            .status();
                    }
                }
                let _ = std::fs::remove_file(&std_cfg);
                let _ = std::os::unix::fs::symlink("../solarui/niri.kdl", &std_cfg);
            }
        } else {
            let _ = std::fs::create_dir_all(&niri_dir);
            let _ = std::os::unix::fs::symlink("../solarui/niri.kdl", &std_cfg);
        }
    }

    /// Idempotently injects `Mod+R { spawn "solar-shell" "route" "launcher"; }` right after
    /// `Mod+Space` in an existing user's `~/.config/solarui/niri.kdl` if `Mod+R` is not yet bound.
    pub fn ensure_mod_r_launcher_keybind(niri_kdl_path: &std::path::Path) -> bool {
        let Ok(content) = std::fs::read_to_string(niri_kdl_path) else {
            return false;
        };
        let has_mod_r = content.lines().any(|line| {
            let trimmed = line.trim_start();
            !trimmed.starts_with("//")
                && (trimmed.starts_with("Mod+R ")
                    || trimmed.starts_with("Mod+R\t")
                    || trimmed.starts_with("Mod+R{"))
        });
        if has_mod_r {
            return false;
        }
        let mut out = String::with_capacity(content.len() + 96);
        let mut inserted = false;
        for line in content.lines() {
            out.push_str(line);
            out.push('\n');
            if !inserted && line.trim_start().starts_with("Mod+Space") {
                out.push_str("    Mod+R               { spawn \"solar-shell\" \"route\" \"launcher\"; }\n");
                inserted = true;
            }
        }
        if inserted && std::fs::write(niri_kdl_path, out).is_ok() {
            let _ = std::process::Command::new("niri")
                .args(["msg", "action", "load-config-file"])
                .status();
            return true;
        }
        false
    }

    /// Conservatively migrates untouched stock `niri.kdl` files to enable native
    /// `Mod+Space` hold-for-Live and `Mod+Alt+Space` (`allow-inhibiting=false`) kill-switch.
    /// Never overwrites custom user `Mod+Alt+Space` or `mod-space-hold-spawn` directives.
    pub fn migrate_live_companion_binds(content: &str) -> Option<String> {
        let has_hold = content
            .lines()
            .any(|l| !l.trim_start().starts_with("//") && l.trim_start().starts_with("mod-space-hold-spawn"));
        let has_stock_omnibar = content.lines().any(|l| {
            let t = l.trim();
            t.starts_with("Mod+Space") && t.contains("\"solar-shell\"") && t.contains("\"omnibar\"")
        });

        let mut changed = false;
        let mut out = String::with_capacity(content.len() + 220);
        let mut hold_inserted = false;

        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("Mod+Alt+Space")
                && trimmed.contains("\"solar-shell\"")
                && trimmed.contains("\"route\"")
                && trimmed.contains("\"launcher\"")
            {
                out.push_str(
                    "    Mod+Alt+Space allow-inhibiting=false { spawn \"solar-shell\" \"live\" \"--stop\"; }\n",
                );
                changed = true;
                continue;
            }
            out.push_str(line);
            out.push('\n');
            if !has_hold
                && has_stock_omnibar
                && !hold_inserted
                && trimmed == "spawn-at-startup \"solar-shell\" \"autostart\""
            {
                out.push_str("\n// Super+Space tap (<350ms) opens Solar Omnibar; hold (>=350ms) toggles Blaze Live Companion\n");
                out.push_str("mod-space-tap-spawn \"solar-shell\" \"omnibar\"\n");
                out.push_str("mod-space-hold-spawn \"solar-shell\" \"live\" \"--toggle\"\n");
                out.push_str("mod-space-hold-ms 350\n");
                hold_inserted = true;
                changed = true;
            }
        }
        if changed { Some(out) } else { None }
    }

    pub fn ensure_live_companion_keybinds(niri_kdl_path: &std::path::Path) -> bool {
        let Ok(content) = std::fs::read_to_string(niri_kdl_path) else {
            return false;
        };
        let Some(updated) = Self::migrate_live_companion_binds(&content) else {
            return false;
        };
        if solar_common::persistence::atomic_write(niri_kdl_path, updated.as_bytes()).is_ok() {
            let _ = std::process::Command::new("niri")
                .args(["msg", "action", "load-config-file"])
                .status();
            return true;
        }
        false
    }

    pub fn is_reconciled(desired: ShellEngine, actual: &ActualEngine) -> bool {
        matches!(
            (desired, actual),
            (ShellEngine::Noctalia, ActualEngine::Noctalia)
                | (ShellEngine::Caelestia, ActualEngine::Caelestia)
                | (ShellEngine::End4Pc, ActualEngine::End4Pc)
                | (ShellEngine::We10x, ActualEngine::We10x)
        )
    }

    pub async fn detect_actual_engine_fast(&self) -> ActualEngine {
        let (n_alive, c_alive, e_alive, w_alive) = tokio::join!(
            self.noctalia.process_alive(),
            self.full_caelestia_or_caelestia_alive(),
            self.end4_pc.process_alive(),
            self.we10x.process_alive(),
        );
        match (n_alive, c_alive, e_alive, w_alive) {
            (true, false, false, false) => ActualEngine::Noctalia,
            (false, true, false, false) => ActualEngine::Caelestia,
            (false, false, true, false) => ActualEngine::End4Pc,
            (false, false, false, true) => ActualEngine::We10x,
            (false, false, false, false) => ActualEngine::None,
            _ => ActualEngine::Conflict,
        }
    }

    async fn full_caelestia_or_caelestia_alive(&self) -> bool {
        self.caelestia.process_alive().await
    }

    pub async fn detect_actual_engine(&self) -> ActualEngine {
        let (n_res, c_res, e_res, w_res) = tokio::join!(
            self.noctalia.health_check(),
            self.caelestia.health_check(),
            self.end4_pc.health_check(),
            self.we10x.health_check(),
        );
        let n_alive = n_res.unwrap_or(false);
        let c_alive = c_res.unwrap_or(false);
        let e_alive = e_res.unwrap_or(false);
        let w_alive = w_res.unwrap_or(false);

        match (n_alive, c_alive, e_alive, w_alive) {
            (true, false, false, false) => ActualEngine::Noctalia,
            (false, true, false, false) => ActualEngine::Caelestia,
            (false, false, true, false) => ActualEngine::End4Pc,
            (false, false, false, true) => ActualEngine::We10x,
            (false, false, false, false) => ActualEngine::None,
            _ => ActualEngine::Conflict,
        }
    }

    pub async fn reconcile_watchdog_tick(&self, full_ipc_check: bool) -> Result<()> {
        if !full_ipc_check {
            Self::reconcile_niri_config_symlink();
            if let Ok(desired) = self.load_desired_state() {
                let actual = self.detect_actual_engine_fast().await;
                if Self::is_reconciled(desired.desired_engine, &actual) {
                    return Ok(());
                }
            }
        }
        self.reconcile().await
    }

    pub async fn reconcile(&self) -> Result<()> {
        Self::reconcile_niri_config_symlink();
        let desired = self.load_desired_state()?;
        let actual = self.detect_actual_engine().await;
        if Self::is_reconciled(desired.desired_engine, &actual) {
            return Ok(());
        }
        crate::switcher::SolarShellSwitcher::new().reconcile().await
    }

    pub fn is_gamezone_active() -> bool {
        let runtime_lock = solar_common::get_solar_runtime_dir().join("gamezone-active.lock");
        if let Ok(raw_pid) = std::fs::read_to_string(&runtime_lock) {
            if let Ok(pid) = raw_pid.trim().parse::<u32>() {
                if pid > 1 && std::path::Path::new(&format!("/proc/{}/stat", pid)).exists() {
                    return true;
                }
            }
            let _ = std::fs::remove_file(&runtime_lock);
        }
        let _ = std::fs::remove_file("/tmp/solar-gamezone-active.lock");
        false
    }

    pub fn start_watchdog_loop(self: std::sync::Arc<Self>) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            info!("SolarShell watchdog started");
            let mut delay = 3;
            let mut tick_count: u64 = 0;
            loop {
                // Delay after completion: do not replay missed ticks in a restart storm.
                tokio::time::sleep(std::time::Duration::from_secs(delay)).await;
                tick_count = tick_count.wrapping_add(1);

                // Anaconda kurulum sureci calısıyorsa shell gecislerini durdur.
                // Kurulum sırasında health_check geçici basarısız donebilir ve
                // watchdog'un yanlis engine'e gecmesine yol acar.
                // /proc dosya sistemi uzerinden kontrol: fork/exec gerektirmez.
                let anaconda_running = std::path::Path::new("/run/anaconda.pid").exists()
                    || std::fs::read_dir("/proc")
                        .map(|entries| {
                            entries.flatten().any(|e| {
                                let name = e.file_name();
                                if name.to_str().map(|s| s.chars().all(|c| c.is_ascii_digit())).unwrap_or(false) {
                                    std::fs::read_to_string(e.path().join("comm"))
                                        .map(|c| c.trim() == "anaconda")
                                        .unwrap_or(false)
                                } else {
                                    false
                                }
                            })
                        })
                        .unwrap_or(false);

                // GameZone bağımsız oyun kabuğu modu aktifse desktop shell denetimini askıya al.
                // Bu sayede oyun sırasında arka planda Noctalia/Caelestia çalıştırılmaz,
                // RAM ve GPU kaynakları tamamen oyuna tahsis edilir.
                if Self::is_gamezone_active() {
                    tracing::debug!("GameZone standalone game shell is active; watchdog desktop shell reconciliation suspended.");
                    delay = 3;
                    continue;
                }

                if anaconda_running {
                    tracing::debug!("Anaconda kurulumu devam ediyor; watchdog shell gecisi askiya alindi.");
                    delay = 5;
                    continue;
                }

                match self.reconcile_watchdog_tick(tick_count % 10 == 0).await {
                    Ok(()) => delay = 3,
                    Err(e) => {
                        tracing::error!("Watchdog reconciliation failed: {e:#}");
                        delay = (delay * 2).min(60);
                    }
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_reconciled_matching() {
        assert!(SolarShellSupervisor::is_reconciled(
            ShellEngine::Noctalia,
            &ActualEngine::Noctalia
        ));
        assert!(SolarShellSupervisor::is_reconciled(
            ShellEngine::Caelestia,
            &ActualEngine::Caelestia
        ));
        assert!(SolarShellSupervisor::is_reconciled(
            ShellEngine::End4Pc,
            &ActualEngine::End4Pc
        ));
        assert!(SolarShellSupervisor::is_reconciled(
            ShellEngine::We10x,
            &ActualEngine::We10x
        ));
        // Uyuşmazlık durumları
        assert!(!SolarShellSupervisor::is_reconciled(
            ShellEngine::Noctalia,
            &ActualEngine::Caelestia
        ));
        assert!(!SolarShellSupervisor::is_reconciled(
            ShellEngine::We10x,
            &ActualEngine::Noctalia
        ));
        assert!(!SolarShellSupervisor::is_reconciled(
            ShellEngine::Caelestia,
            &ActualEngine::Noctalia
        ));
        assert!(!SolarShellSupervisor::is_reconciled(
            ShellEngine::Noctalia,
            &ActualEngine::None
        ));
    }

    #[test]
    fn test_migrate_live_companion_binds_is_idempotent_and_preserves_custom_binds() {
        let stock = r#"spawn-at-startup "solar-shell" "autostart"
binds {
    Mod+Space           { spawn "solar-shell" "omnibar"; }
    Mod+Alt+Space       { spawn "solar-shell" "route" "launcher"; }
}
"#;
        let migrated = SolarShellSupervisor::migrate_live_companion_binds(stock)
            .expect("stock niri.kdl should migrate");
        assert!(migrated.contains("mod-space-hold-spawn \"solar-shell\" \"live\" \"--toggle\""));
        assert!(migrated.contains("Mod+Alt+Space allow-inhibiting=false { spawn \"solar-shell\" \"live\" \"--stop\"; }"));
        // Idempotent second pass returns None
        assert!(SolarShellSupervisor::migrate_live_companion_binds(&migrated).is_none());

        // Custom user Mod+Alt+Space is preserved untouched
        let custom = r#"spawn-at-startup "solar-shell" "autostart"
mod-space-hold-spawn "my-custom-tool"
binds {
    Mod+Space           { spawn "solar-shell" "omnibar"; }
    Mod+Alt+Space       { spawn "my-launcher"; }
}
"#;
        assert!(SolarShellSupervisor::migrate_live_companion_binds(custom).is_none());
    }
}
