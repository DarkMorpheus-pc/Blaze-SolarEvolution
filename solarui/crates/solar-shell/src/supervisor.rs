use anyhow::Result;
use serde::{Deserialize, Serialize};
use solar_common::SolarConfig;
use std::path::PathBuf;
use tracing::{info, warn};

use crate::engine::ShellEngine;
use crate::providers::{
    CaelestiaProvider, End4PcProvider, IiP3drovfxProvider, NoctaliaProvider, ShellProvider,
    SolarNativeProvider, We10xProvider,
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
    IiP3drovfx,
    We10x,
    SolarNative,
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
            ActualEngine::IiP3drovfx => "ii-p3drovfx",
            ActualEngine::We10x => "we10x",
            ActualEngine::SolarNative => "solar-native",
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
    ii_p3drovfx: IiP3drovfxProvider,
    we10x: We10xProvider,
    solar_native: SolarNativeProvider,
}

impl Default for SolarShellSupervisor {
    fn default() -> Self {
        let state_file = solar_common::get_solar_config_dir().join("shell_state.json");
        Self {
            state_file,
            noctalia: NoctaliaProvider::new(),
            caelestia: CaelestiaProvider::new(),
            end4_pc: End4PcProvider::new(),
            ii_p3drovfx: IiP3drovfxProvider::new(),
            we10x: We10xProvider::new(),
            solar_native: SolarNativeProvider::new(),
        }
    }
}

pub(crate) const WATCHDOG_MAX_FAILURES_PER_ENGINE: usize = 2;
pub(crate) const WATCHDOG_CRASH_WINDOW: std::time::Duration = std::time::Duration::from_secs(120);
pub(crate) const WATCHDOG_STABILITY_SOAK: std::time::Duration = std::time::Duration::from_secs(30);

/// Sliding-window circuit breaker preventing the watchdog from repeatedly killing
/// a healthy fallback shell (e.g. Noctalia) when the configured desired engine
/// fails at startup OR starts briefly and crashes shortly after (crash-loop).
#[derive(Debug, Default)]
pub(crate) struct WatchdogCircuitBreaker {
    failed_engine: Option<ShellEngine>,
    failure_timestamps: Vec<std::time::Instant>,
    stable_since: Option<(ShellEngine, std::time::Instant)>,
    tripped_engine: Option<ShellEngine>,
    notified_engine: Option<ShellEngine>,
}

impl WatchdogCircuitBreaker {
    pub fn reset(&mut self) {
        self.failed_engine = None;
        self.failure_timestamps.clear();
        self.stable_since = None;
        self.tripped_engine = None;
        self.notified_engine = None;
    }

    pub fn is_tripped_for(&self, desired: ShellEngine) -> bool {
        self.tripped_engine == Some(desired)
    }

    /// Returns `true` when watchdog reconciliation should be skipped because
    /// `desired` has repeatedly failed/crashed within `WATCHDOG_CRASH_WINDOW`
    /// and a single healthy non-conflicting fallback shell is running.
    /// Automatically resets if the user switches `desired` to another engine
    /// OR if `actual` has manually reconciled with `desired` after a trip.
    pub fn should_skip_reconcile(&mut self, desired: ShellEngine, actual: &ActualEngine) -> bool {
        let Some(tripped) = self.tripped_engine else {
            return false;
        };
        if tripped != desired || SolarShellSupervisor::is_reconciled(desired, actual) {
            self.reset();
            return false;
        }
        matches!(
            actual,
            ActualEngine::Noctalia
                | ActualEngine::Caelestia
                | ActualEngine::End4Pc
                | ActualEngine::IiP3drovfx
                | ActualEngine::We10x
                | ActualEngine::SolarNative
        )
    }

    /// Marks `desired` as currently healthy/reconciled. Does NOT immediately
    /// wipe recent crash history on a transient 1-second startup success; only
    /// resets the breaker once `desired` stays continuously reconciled for at
    /// least `WATCHDOG_STABILITY_SOAK`.
    pub fn record_reconciled(&mut self, desired: ShellEngine) {
        self.record_reconciled_at(desired, std::time::Instant::now());
    }

    pub fn record_reconciled_at(&mut self, desired: ShellEngine, now: std::time::Instant) {
        if self.failed_engine.is_some_and(|e| e != desired) {
            self.reset();
        }
        match self.stable_since {
            Some((engine, since)) if engine == desired => {
                if now.saturating_duration_since(since) >= WATCHDOG_STABILITY_SOAK {
                    self.reset();
                    self.stable_since = Some((desired, since));
                }
            }
            _ => {
                self.stable_since = Some((desired, now));
            }
        }
    }

    /// Records a startup failure or post-start crash for `desired` within
    /// `WATCHDOG_CRASH_WINDOW`. Returns `true` exactly once when the breaker
    /// newly trips so the caller can emit a single desktop notification.
    /// Never trips the fallback-to-Noctalia breaker when `desired` is Noctalia itself.
    pub fn record_failure(&mut self, desired: ShellEngine) -> bool {
        self.record_failure_at(desired, std::time::Instant::now())
    }

    pub fn record_failure_at(&mut self, desired: ShellEngine, now: std::time::Instant) -> bool {
        if desired == ShellEngine::Noctalia {
            return false;
        }
        self.stable_since = None;
        if self.failed_engine != Some(desired) {
            self.failed_engine = Some(desired);
            self.failure_timestamps.clear();
            self.tripped_engine = None;
            self.notified_engine = None;
        }
        self.failure_timestamps
            .retain(|ts| now.saturating_duration_since(*ts) <= WATCHDOG_CRASH_WINDOW);
        self.failure_timestamps.push(now);
        if self.failure_timestamps.len() >= WATCHDOG_MAX_FAILURES_PER_ENGINE {
            self.tripped_engine = Some(desired);
            if self.notified_engine != Some(desired) {
                self.notified_engine = Some(desired);
                return true;
            }
        }
        false
    }
}

fn is_transition_lock_contention(err: &anyhow::Error) -> bool {
    err.chain()
        .any(|cause| cause.to_string().contains("Another shell transition is in progress"))
}

fn send_watchdog_fallback_notification(failed_engine: ShellEngine) {
    let summary = "SolarUI Kabuk Koruması";
    let body = format!(
        "{} kabuğu art arda çöktü veya başlatılamadı; masaüstünü korumak için Noctalia açık tutuldu. Ayrıntılar için ~/.local/share/solarui/shell-supervisor.log dosyasına bakın.",
        failed_engine.as_str()
    );
    if let Ok(mut child) = tokio::process::Command::new("notify-send")
        .args(["-a", "SolarUI", "-u", "normal", "--", summary, &body])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        tokio::spawn(async move {
            let _ = child.wait().await;
        });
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
            ShellEngine::IiP3drovfx => solar_common::SurfaceProvider::IiP3drovfx,
            ShellEngine::We10x => solar_common::SurfaceProvider::We10x,
            ShellEngine::SolarNative => solar_common::SurfaceProvider::SolarUI,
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
                | (ShellEngine::IiP3drovfx, ActualEngine::IiP3drovfx)
                | (ShellEngine::We10x, ActualEngine::We10x)
                | (ShellEngine::SolarNative, ActualEngine::SolarNative)
        )
    }

    pub async fn detect_actual_engine_fast(&self) -> ActualEngine {
        let (n_alive, c_alive, e_alive, ii_alive, w_alive, sn_alive) = tokio::join!(
            self.noctalia.process_alive(),
            self.full_caelestia_or_caelestia_alive(),
            self.end4_pc.process_alive(),
            self.ii_p3drovfx.process_alive(),
            self.we10x.process_alive(),
            self.solar_native.process_alive(),
        );
        match (n_alive, c_alive, e_alive, ii_alive, w_alive, sn_alive) {
            (true, false, false, false, false, false) => ActualEngine::Noctalia,
            (false, true, false, false, false, false) => ActualEngine::Caelestia,
            (false, false, true, false, false, false) => ActualEngine::End4Pc,
            (false, false, false, true, false, false) => ActualEngine::IiP3drovfx,
            (false, false, false, false, true, false) => ActualEngine::We10x,
            (false, false, false, false, false, true) => ActualEngine::SolarNative,
            (false, false, false, false, false, false) => ActualEngine::None,
            _ => ActualEngine::Conflict,
        }
    }

    async fn full_caelestia_or_caelestia_alive(&self) -> bool {
        self.caelestia.process_alive().await
    }

    pub async fn detect_actual_engine(&self) -> ActualEngine {
        let (n_res, c_res, e_res, ii_res, w_res, sn_res) = tokio::join!(
            self.noctalia.health_check(),
            self.caelestia.health_check(),
            self.end4_pc.health_check(),
            self.ii_p3drovfx.health_check(),
            self.we10x.health_check(),
            self.solar_native.health_check(),
        );
        let n_alive = n_res.unwrap_or(false);
        let c_alive = c_res.unwrap_or(false);
        let e_alive = e_res.unwrap_or(false);
        let ii_alive = ii_res.unwrap_or(false);
        let w_alive = w_res.unwrap_or(false);
        let sn_alive = sn_res.unwrap_or(false);

        match (n_alive, c_alive, e_alive, ii_alive, w_alive, sn_alive) {
            (true, false, false, false, false, false) => ActualEngine::Noctalia,
            (false, true, false, false, false, false) => ActualEngine::Caelestia,
            (false, false, true, false, false, false) => ActualEngine::End4Pc,
            (false, false, false, true, false, false) => ActualEngine::IiP3drovfx,
            (false, false, false, false, true, false) => ActualEngine::We10x,
            (false, false, false, false, false, true) => ActualEngine::SolarNative,
            (false, false, false, false, false, false) => ActualEngine::None,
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

    pub fn is_bsm_fullscreen_active() -> bool {
        let runtime_lock = solar_common::get_solar_runtime_dir().join("bsm-fullscreen-active.lock");
        if let Ok(raw_pid) = std::fs::read_to_string(&runtime_lock) {
            if let Ok(pid) = raw_pid.trim().parse::<u32>() {
                if pid > 1 && std::path::Path::new(&format!("/proc/{}/stat", pid)).exists() {
                    return true;
                }
            }
            let _ = std::fs::remove_file(&runtime_lock);
        }
        false
    }

    pub fn start_watchdog_loop(self: std::sync::Arc<Self>) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            info!("SolarShell watchdog started");
            let mut delay = 3;
            let mut tick_count: u64 = 0;
            let mut breaker = WatchdogCircuitBreaker::default();
            let mut last_reconciled_engine: Option<ShellEngine> = None;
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

                // GameZone veya BSM Tam macOS Modu aktifse desktop shell denetimini askıya al.
                // Bu sayede oyun veya tam ekran macOS sırasında arka planda Noctalia/Caelestia/End4
                // çalıştırılmaz; RAM ve GPU kaynakları tamamen ön plandaki oturuma tahsis edilir.
                if Self::is_gamezone_active() || Self::is_bsm_fullscreen_active() {
                    tracing::debug!("Standalone GameZone or BSM fullscreen session is active; watchdog desktop shell reconciliation suspended.");
                    delay = 3;
                    continue;
                }

                if anaconda_running {
                    tracing::debug!("Anaconda kurulumu devam ediyor; watchdog shell gecisi askiya alindi.");
                    delay = 5;
                    continue;
                }

                let lock_path = solar_common::get_solar_runtime_dir().join("shell-transition.lock");

                if let Ok(desired) = self.load_desired_state() {
                    let actual_fast = self.detect_actual_engine_fast().await;
                    if breaker.should_skip_reconcile(desired.desired_engine, &actual_fast) {
                        last_reconciled_engine = None;
                        delay = 5;
                        continue;
                    }

                    // Detect post-start crash: desired shell was alive and suddenly vanished.
                    // Counting this in the sliding crash window stops flapping even when a
                    // broken shell briefly answers health_check before segfaulting seconds later.
                    if last_reconciled_engine == Some(desired.desired_engine)
                        && matches!(actual_fast, ActualEngine::None | ActualEngine::Failed(_))
                    {
                        last_reconciled_engine = None;
                        warn!(
                            "Watchdog detected unexpected exit of {:?}; recording crash incident.",
                            desired.desired_engine
                        );
                        if breaker.record_failure(desired.desired_engine) {
                            warn!(
                                "Watchdog circuit breaker tripped for {:?} after {} crashes within {}s; restoring safe Noctalia fallback.",
                                desired.desired_engine,
                                WATCHDOG_MAX_FAILURES_PER_ENGINE,
                                WATCHDOG_CRASH_WINDOW.as_secs()
                            );
                            send_watchdog_fallback_notification(desired.desired_engine);
                        }
                    }

                    if breaker.is_tripped_for(desired.desired_engine)
                        && matches!(actual_fast, ActualEngine::None | ActualEngine::Failed(_))
                    {
                        match solar_common::persistence::try_lock(&lock_path) {
                            Ok(_transition_lock) => {
                                // Re-check after acquiring lock so we never race an explicit switch.
                                let actual_locked = self.detect_actual_engine_fast().await;
                                if matches!(actual_locked, ActualEngine::None | ActualEngine::Failed(_)) {
                                    warn!(
                                        "Watchdog breaker tripped for {:?} and no shell is running; restoring safe Noctalia fallback.",
                                        desired.desired_engine
                                    );
                                    // Always leave We10X profile first so minimized windows on
                                    // the "background" workspace and Niri/GTK overrides are
                                    // cleanly restored before fallback Noctalia starts.
                                    let _ = crate::we10x_profile::leave_we10x_profile().await;
                                    crate::wallpaper::sync_wallpaper_config_for_engine(
                                        ShellEngine::Noctalia,
                                    );
                                    match NoctaliaProvider::new().start().await {
                                        Ok(()) => delay = 5,
                                        Err(e) => {
                                            tracing::error!("Watchdog Noctalia fallback start failed: {e:#}");
                                            delay = (delay * 2).min(60);
                                        }
                                    }
                                } else {
                                    delay = 5;
                                }
                            }
                            Err(_) => {
                                tracing::debug!("Shell transition lock busy; skipping tripped-breaker fallback tick.");
                                delay = 3;
                            }
                        }
                        continue;
                    }
                }

                match self.reconcile_watchdog_tick(tick_count % 10 == 0).await {
                    Ok(()) => {
                        if let Ok(desired) = self.load_desired_state() {
                            breaker.record_reconciled(desired.desired_engine);
                            last_reconciled_engine = Some(desired.desired_engine);
                        }
                        delay = 3;
                    }
                    Err(e) if is_transition_lock_contention(&e) => {
                        tracing::debug!("Skipping watchdog tick while explicit shell transition holds lock.");
                        delay = 3;
                    }
                    Err(e) => {
                        last_reconciled_engine = None;
                        tracing::error!("Watchdog reconciliation failed: {e:#}");
                        if let Ok(desired) = self.load_desired_state() {
                            if breaker.record_failure(desired.desired_engine) {
                                warn!(
                                    "Watchdog circuit breaker tripped for {:?} after {} failures within {}s; keeping fallback shell active.",
                                    desired.desired_engine,
                                    WATCHDOG_MAX_FAILURES_PER_ENGINE,
                                    WATCHDOG_CRASH_WINDOW.as_secs()
                                );
                                send_watchdog_fallback_notification(desired.desired_engine);
                            }
                        }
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
            ShellEngine::IiP3drovfx,
            &ActualEngine::IiP3drovfx
        ));
        assert!(SolarShellSupervisor::is_reconciled(
            ShellEngine::We10x,
            &ActualEngine::We10x
        ));
        assert!(SolarShellSupervisor::is_reconciled(
            ShellEngine::SolarNative,
            &ActualEngine::SolarNative
        ));
        assert!(!SolarShellSupervisor::is_reconciled(
            ShellEngine::SolarNative,
            &ActualEngine::Noctalia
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

    #[test]
    fn watchdog_circuit_breaker_stops_flapping_and_resets_on_user_change() {
        let mut breaker = WatchdogCircuitBreaker::default();
        // First failure does not trip yet
        assert!(!breaker.record_failure(ShellEngine::End4Pc));
        assert!(!breaker.should_skip_reconcile(ShellEngine::End4Pc, &ActualEngine::Noctalia));

        // Second failure trips breaker and notifies exactly once
        assert!(breaker.record_failure(ShellEngine::End4Pc));
        assert!(breaker.is_tripped_for(ShellEngine::End4Pc));
        assert!(breaker.should_skip_reconcile(ShellEngine::End4Pc, &ActualEngine::Noctalia));
        assert!(breaker.should_skip_reconcile(ShellEngine::End4Pc, &ActualEngine::SolarNative));
        // Repeated failures while tripped do not re-spam notifications
        assert!(!breaker.record_failure(ShellEngine::End4Pc));

        // If no shell is running at all, never skip recovery
        assert!(!breaker.should_skip_reconcile(ShellEngine::End4Pc, &ActualEngine::None));

        // Duplicate conflicting shells must NOT be skipped; reconcile must clean up conflicts
        assert!(!breaker.should_skip_reconcile(ShellEngine::End4Pc, &ActualEngine::Conflict));

        // If user fixes End4Pc and switches back so actual matches desired, breaker resets
        assert!(!breaker.should_skip_reconcile(ShellEngine::End4Pc, &ActualEngine::End4Pc));
        assert!(!breaker.is_tripped_for(ShellEngine::End4Pc));

        // Trip again, then switching desired engine resets the breaker immediately
        assert!(!breaker.record_failure(ShellEngine::End4Pc));
        assert!(breaker.record_failure(ShellEngine::End4Pc));
        assert!(breaker.is_tripped_for(ShellEngine::End4Pc));
        assert!(!breaker.should_skip_reconcile(ShellEngine::We10x, &ActualEngine::Noctalia));
        assert!(!breaker.is_tripped_for(ShellEngine::End4Pc));

        // Noctalia itself never trips the fallback-to-Noctalia breaker
        assert!(!breaker.record_failure(ShellEngine::Noctalia));
        assert!(!breaker.record_failure(ShellEngine::Noctalia));
        assert!(!breaker.is_tripped_for(ShellEngine::Noctalia));
    }

    #[test]
    fn watchdog_circuit_breaker_trips_on_delayed_crash_loop_and_requires_soak_to_reset() {
        let mut breaker = WatchdogCircuitBreaker::default();
        let t0 = std::time::Instant::now();

        // Crash #1 at t=0
        assert!(!breaker.record_failure_at(ShellEngine::IiP3drovfx, t0));
        assert!(!breaker.is_tripped_for(ShellEngine::IiP3drovfx));

        // Transiently looks healthy for 5s — MUST NOT wipe failure history!
        let t5 = t0 + std::time::Duration::from_secs(5);
        breaker.record_reconciled_at(ShellEngine::IiP3drovfx, t5);
        let t15 = t0 + std::time::Duration::from_secs(15);
        breaker.record_reconciled_at(ShellEngine::IiP3drovfx, t15);

        // Crash #2 at t=20s (still within 120s window) -> MUST trip immediately!
        let t20 = t0 + std::time::Duration::from_secs(20);
        assert!(breaker.record_failure_at(ShellEngine::IiP3drovfx, t20));
        assert!(breaker.is_tripped_for(ShellEngine::IiP3drovfx));
        assert!(breaker.should_skip_reconcile(ShellEngine::IiP3drovfx, &ActualEngine::Noctalia));

        // Fresh breaker: 1 crash followed by >=30s continuous soak clears history so
        // a later isolated crash inside 120s does NOT trip the breaker.
        let mut soak_breaker = WatchdogCircuitBreaker::default();
        assert!(!soak_breaker.record_failure_at(ShellEngine::IiP3drovfx, t0));
        soak_breaker.record_reconciled_at(ShellEngine::IiP3drovfx, t5);
        let t40 = t5 + std::time::Duration::from_secs(35);
        soak_breaker.record_reconciled_at(ShellEngine::IiP3drovfx, t40);
        assert!(!soak_breaker.record_failure_at(
            ShellEngine::IiP3drovfx,
            t40 + std::time::Duration::from_secs(1)
        ));
        assert!(!soak_breaker.is_tripped_for(ShellEngine::IiP3drovfx));

        // Crash window expiry (> 120s): an old crash outside WATCHDOG_CRASH_WINDOW
        // must be pruned so a single later crash does NOT trip the breaker.
        let mut expiry_breaker = WatchdogCircuitBreaker::default();
        assert!(!expiry_breaker.record_failure_at(ShellEngine::IiP3drovfx, t0));
        let t125 = t0 + WATCHDOG_CRASH_WINDOW + std::time::Duration::from_secs(5);
        assert!(!expiry_breaker.record_failure_at(ShellEngine::IiP3drovfx, t125));
        assert!(!expiry_breaker.is_tripped_for(ShellEngine::IiP3drovfx));
        // A second crash right after t125 (within the fresh 120s window) DOES trip.
        assert!(expiry_breaker.record_failure_at(
            ShellEngine::IiP3drovfx,
            t125 + std::time::Duration::from_secs(10)
        ));
        assert!(expiry_breaker.is_tripped_for(ShellEngine::IiP3drovfx));
    }
}
