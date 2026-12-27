use crate::engine::ShellEngine;
use crate::providers::{
    CaelestiaProvider, End4PcProvider, IiP3drovfxProvider, NoctaliaProvider, ShellProvider,
    SolarNativeProvider, We10xProvider,
};
use crate::supervisor::{ActualEngine, SolarShellSupervisor};
use anyhow::{bail, Context, Result};
use std::time::Duration;
use tracing::{info, warn};

pub struct SolarShellSwitcher {
    supervisor: SolarShellSupervisor,
    noctalia: Box<dyn ShellProvider>,
    full_caelestia: Box<dyn ShellProvider>,
    end4_pc: Box<dyn ShellProvider>,
    ii_p3drovfx: Box<dyn ShellProvider>,
    we10x: Box<dyn ShellProvider>,
    solar_native: Box<dyn ShellProvider>,
    profile_sync_enabled: bool,
}

impl Default for SolarShellSwitcher {
    fn default() -> Self {
        Self {
            supervisor: SolarShellSupervisor::new(),
            noctalia: Box::new(NoctaliaProvider::new()),
            full_caelestia: Box::new(CaelestiaProvider::for_full()),
            end4_pc: Box::new(End4PcProvider::new()),
            ii_p3drovfx: Box::new(IiP3drovfxProvider::new()),
            we10x: Box::new(We10xProvider::new()),
            solar_native: Box::new(SolarNativeProvider::new()),
            profile_sync_enabled: true,
        }
    }
}

impl SolarShellSwitcher {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn switch_engine(&self, target: ShellEngine) -> Result<()> {
        self.switch(Some(target)).await
    }

    pub async fn reconcile(&self) -> Result<()> {
        self.switch(None).await
    }

    async fn actual(&self) -> ActualEngine {
        let (n, c_full, e, ii, w, sn) = tokio::join!(
            self.noctalia.health_check(),
            self.full_caelestia.health_check(),
            self.end4_pc.health_check(),
            self.ii_p3drovfx.health_check(),
            self.we10x.health_check(),
            self.solar_native.health_check(),
        );
        match (
            n.unwrap_or(false),
            c_full.unwrap_or(false),
            e.unwrap_or(false),
            ii.unwrap_or(false),
            w.unwrap_or(false),
            sn.unwrap_or(false),
        ) {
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

    async fn switch(&self, requested: Option<ShellEngine>) -> Result<()> {
        if requested.is_some() {
            // Detach from parent process group so stopping the active shell (e.g. Caelestia/Quickshell)
            // never kills this transition process via SIGHUP before the target shell starts.
            unsafe {
                libc::setsid();
                libc::signal(libc::SIGHUP, libc::SIG_IGN);
            }
        }
        let lock_path = solar_common::get_solar_runtime_dir().join("shell-transition.lock");
        let _lock = if requested.is_some() {
            let mut acquired = None;
            for _ in 0..50 {
                match solar_common::persistence::try_lock(&lock_path) {
                    Ok(l) => {
                        acquired = Some(l);
                        break;
                    }
                    Err(_) => {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                }
            }
            acquired
                .context("Another shell transition is in progress and did not finish in time")?
        } else {
            solar_common::persistence::try_lock(&lock_path)
                .context("Another shell transition is in progress")?
        };
        // Read desired state AFTER obtaining the cross-process lock. The watchdog
        // must never apply an old choice after a concurrent user switch completes.
        let mut desired = match self.supervisor.load_desired_state() {
            Ok(d) => d,
            Err(e) if requested.is_some() => {
                tracing::warn!(
                    "Config file had errors ({e}); healing config.toml so explicit shell switch can proceed."
                );
                let cfg_path = solar_common::SolarConfig::config_path();
                let _ = std::fs::copy(&cfg_path, cfg_path.with_extension("toml.bak"));
                let mut fresh = solar_common::SolarConfig::default();
                fresh.shell.engine = requested.unwrap();
                let content = toml::to_string_pretty(&fresh).unwrap_or_default();
                let _ = solar_common::persistence::atomic_write(&cfg_path, content.as_bytes());
                crate::supervisor::DesiredState {
                    desired_engine: requested.unwrap(),
                    desired_profile: fresh.performance.profile.as_str().to_string(),
                }
            }
            Err(e) => return Err(e),
        };
        let original_desired = desired.clone();
        let target = requested.unwrap_or(desired.desired_engine);
        let previous = self.actual().await;

        if let Err(preflight_err) = self.preflight_check(target).await {
            if requested.is_none()
                && matches!(previous, ActualEngine::None | ActualEngine::Failed(_))
                && target != ShellEngine::Noctalia
            {
                tracing::warn!(
                    "Autostart/watchdog preflight for {:?} failed ({preflight_err:#}); starting safe fallback Noctalia so desktop is never left blank.",
                    target
                );
                let _ = self.rollback_or_safe_default(&previous).await;
            }
            return Err(preflight_err);
        }

        desired.desired_engine = target;
        self.supervisor
            .save_desired_state(&desired)
            .context("Cannot persist shell choice")?;

        if !SolarShellSupervisor::is_reconciled(target, &previous) {
            // Launch GTA-style multi-monitor dimension transition ONLY on explicit user switch
            // when live desktop sync is active (never on autostart/watchdog reconcile or unit tests).
            let transition_guard = if requested.is_some() && self.profile_sync_enabled {
                let sound_on = solar_common::SolarConfig::load().shell.transition_sound;
                crate::shell_transition::TransitionGuard::begin(target, sound_on)
            } else {
                None
            };

            if let Err(err) = self.transition_with_rollback(target, &previous).await {
                drop(transition_guard);
                if original_desired.desired_engine != target {
                    let _ = self.supervisor.save_desired_state(&original_desired);
                }
                return Err(err);
            }

            if let Some(guard) = transition_guard {
                guard.finish_success().await;
            }
        } else if target == ShellEngine::We10x && self.profile_sync_enabled {
            // Ensure We10X Niri/GSettings profile stays reconciled even if Quickshell was already alive.
            if let Err(e) = crate::we10x_profile::enter_we10x_profile().await {
                warn!("Could not refresh We10X profile: {e}");
            }
        }
        if self.profile_sync_enabled {
            crate::solar_wallpaper::refresh_loop_for_active_shell();
        }
        Ok(())
    }

    async fn preflight_check(&self, target: ShellEngine) -> Result<()> {
        let provider = match target {
            ShellEngine::Noctalia => &self.noctalia,
            ShellEngine::Caelestia => &self.full_caelestia,
            ShellEngine::End4Pc => &self.end4_pc,
            ShellEngine::IiP3drovfx => &self.ii_p3drovfx,
            ShellEngine::We10x => &self.we10x,
            ShellEngine::SolarNative => &self.solar_native,
        };
        anyhow::ensure!(
            provider.is_installed().await,
            "Target shell is not installed: {}",
            provider.name()
        );
        Ok(())
    }

    async fn transition_with_rollback(
        &self,
        target: ShellEngine,
        previous: &ActualEngine,
    ) -> Result<()> {
        if let Err(error) = self.transition(target).await {
            match self.rollback_or_safe_default(previous).await {
                Ok(()) => bail!("Shell transition failed: {error:#}; previous shell restored"),
                Err(rollback) => {
                    bail!("Shell transition failed: {error:#}; rollback also failed: {rollback:#}")
                }
            }
        }
        info!("Shell transition verified: {target:?}");
        Ok(())
    }

    async fn rollback_or_safe_default(&self, previous: &ActualEngine) -> Result<()> {
        match previous {
            ActualEngine::None | ActualEngine::Failed(_) => {
                // OOBE may request an optional shell before any healthy shell
                // exists. A failure must still leave a usable desktop.
                self.transition(ShellEngine::Noctalia).await
            }
            _ => self.rollback(previous).await,
        }
    }

    async fn transition(&self, target: ShellEngine) -> Result<()> {
        match target {
            ShellEngine::Noctalia => {
                let (r1, r2, r3, r4, r5) = tokio::join!(
                    self.full_caelestia.stop(),
                    self.end4_pc.stop(),
                    self.ii_p3drovfx.stop(),
                    self.we10x.stop(),
                    self.solar_native.stop(),
                );
                r1?;
                r2?;
                r3?;
                r4?;
                r5?;
                if self.profile_sync_enabled {
                    let _ = crate::we10x_profile::leave_we10x_profile().await;
                    crate::wallpaper::sync_wallpaper_config_for_engine(ShellEngine::Noctalia);
                }
                self.noctalia.start().await?;
            }
            ShellEngine::Caelestia => {
                let (r1, r2, r3, r4, r5) = tokio::join!(
                    self.noctalia.stop(),
                    self.end4_pc.stop(),
                    self.ii_p3drovfx.stop(),
                    self.we10x.stop(),
                    self.solar_native.stop(),
                );
                r1?;
                r2?;
                r3?;
                r4?;
                r5?;
                if self.profile_sync_enabled {
                    let auto_scale = crate::settings_gui::detect_screen_resolution_and_auto_scale();
                    crate::settings_gui::apply_display_scale_if_needed(auto_scale);
                    let _ = crate::we10x_profile::leave_we10x_profile().await;
                    crate::wallpaper::sync_wallpaper_config_for_engine(ShellEngine::Caelestia);
                }
                self.full_caelestia.start().await?;
            }
            ShellEngine::End4Pc => {
                let (r1, r2, r3, r4, r5) = tokio::join!(
                    self.noctalia.stop(),
                    self.full_caelestia.stop(),
                    self.ii_p3drovfx.stop(),
                    self.we10x.stop(),
                    self.solar_native.stop(),
                );
                r1?;
                r2?;
                r3?;
                r4?;
                r5?;
                if self.profile_sync_enabled {
                    let _ = crate::we10x_profile::leave_we10x_profile().await;
                    crate::wallpaper::sync_wallpaper_config_for_engine(ShellEngine::End4Pc);
                }
                self.end4_pc.start().await?;
            }
            ShellEngine::IiP3drovfx => {
                let (r1, r2, r3, r4, r5) = tokio::join!(
                    self.noctalia.stop(),
                    self.full_caelestia.stop(),
                    self.end4_pc.stop(),
                    self.we10x.stop(),
                    self.solar_native.stop(),
                );
                r1?;
                r2?;
                r3?;
                r4?;
                r5?;
                if self.profile_sync_enabled {
                    let _ = crate::we10x_profile::leave_we10x_profile().await;
                    crate::wallpaper::sync_wallpaper_config_for_engine(ShellEngine::IiP3drovfx);
                }
                self.ii_p3drovfx.start().await?;
            }
            ShellEngine::We10x => {
                let (r1, r2, r3, r4, r5) = tokio::join!(
                    self.noctalia.stop(),
                    self.full_caelestia.stop(),
                    self.end4_pc.stop(),
                    self.ii_p3drovfx.stop(),
                    self.solar_native.stop(),
                );
                r1?;
                r2?;
                r3?;
                r4?;
                r5?;
                if self.profile_sync_enabled {
                    crate::we10x_profile::enter_we10x_profile().await?;
                }
                self.we10x.start().await?;
            }
            ShellEngine::SolarNative => {
                let (r1, r2, r3, r4, r5) = tokio::join!(
                    self.noctalia.stop(),
                    self.full_caelestia.stop(),
                    self.end4_pc.stop(),
                    self.ii_p3drovfx.stop(),
                    self.we10x.stop(),
                );
                r1?;
                r2?;
                r3?;
                r4?;
                r5?;
                if self.profile_sync_enabled {
                    let _ = crate::we10x_profile::leave_we10x_profile().await;
                    crate::wallpaper::sync_wallpaper_config_for_engine(ShellEngine::SolarNative);
                }
                self.solar_native.start().await?;
            }
        }
        for _ in 0..100 {
            if SolarShellSupervisor::is_reconciled(target, &self.actual().await) {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        bail!("Target shell did not become healthy: {target:?}")
    }

    async fn rollback(&self, previous: &ActualEngine) -> Result<()> {
        let target = match previous {
            ActualEngine::Noctalia => ShellEngine::Noctalia,
            ActualEngine::Caelestia => ShellEngine::Caelestia,
            ActualEngine::End4Pc => ShellEngine::End4Pc,
            ActualEngine::IiP3drovfx => ShellEngine::IiP3drovfx,
            ActualEngine::We10x => ShellEngine::We10x,
            ActualEngine::SolarNative => ShellEngine::SolarNative,
            ActualEngine::Conflict => {
                bail!("Multiple full shells are active; no safe rollback target")
            }
            _ => bail!("No previously healthy shell is available"),
        };
        self.transition(target).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    struct Fake {
        alive: Arc<AtomicBool>,
        installed: bool,
        fail_start: bool,
        fail_stop: bool,
        lie_about_start: bool,
    }
    #[async_trait]
    impl ShellProvider for Fake {
        fn name(&self) -> &'static str {
            "test shell"
        }
        async fn is_installed(&self) -> bool {
            self.installed
        }
        async fn start(&self) -> Result<()> {
            anyhow::ensure!(!self.fail_start, "start failed");
            if !self.lie_about_start {
                self.alive.store(true, Ordering::SeqCst);
            }
            Ok(())
        }
        async fn stop(&self) -> Result<()> {
            anyhow::ensure!(!self.fail_stop, "stop failed");
            self.alive.store(false, Ordering::SeqCst);
            Ok(())
        }
        async fn health_check(&self) -> Result<bool> {
            Ok(self.alive.load(Ordering::SeqCst))
        }
        async fn dispatch(&self, _: crate::actions::ShellAction) -> Result<()> {
            Ok(())
        }
    }
    fn fixture(n: bool, c: bool, fail_n: bool, fail_c: bool) -> SolarShellSwitcher {
        let ns = Arc::new(AtomicBool::new(n));
        let cs = Arc::new(AtomicBool::new(c));
        let es = Arc::new(AtomicBool::new(false));
        let iis = Arc::new(AtomicBool::new(false));
        let ws = Arc::new(AtomicBool::new(false));
        let sns = Arc::new(AtomicBool::new(false));
        SolarShellSwitcher {
            supervisor: SolarShellSupervisor::new(),
            noctalia: Box::new(Fake {
                alive: ns,
                installed: true,
                fail_start: fail_n,
                fail_stop: false,
                lie_about_start: false,
            }),
            full_caelestia: Box::new(Fake {
                alive: cs,
                installed: true,
                fail_start: fail_c,
                fail_stop: false,
                lie_about_start: false,
            }),
            end4_pc: Box::new(Fake {
                alive: es,
                installed: true,
                fail_start: false,
                fail_stop: false,
                lie_about_start: false,
            }),
            ii_p3drovfx: Box::new(Fake {
                alive: iis,
                installed: true,
                fail_start: false,
                fail_stop: false,
                lie_about_start: false,
            }),
            we10x: Box::new(Fake {
                alive: ws,
                installed: true,
                fail_start: false,
                fail_stop: false,
                lie_about_start: false,
            }),
            solar_native: Box::new(Fake {
                alive: sns,
                installed: true,
                fail_start: false,
                fail_stop: false,
                lie_about_start: false,
            }),
            profile_sync_enabled: false,
        }
    }
    #[tokio::test]
    async fn successful_spawn_without_health_is_not_a_successful_switch() {
        let mut switcher = fixture(false, true, false, false);
        switcher.noctalia = Box::new(Fake {
            alive: Arc::new(AtomicBool::new(false)),
            installed: true,
            fail_start: false,
            fail_stop: false,
            lie_about_start: true,
        });
        assert!(switcher
            .transition_with_rollback(ShellEngine::Noctalia, &ActualEngine::Caelestia)
            .await
            .is_err());
        assert_eq!(switcher.actual().await, ActualEngine::Caelestia);
    }

    #[tokio::test]
    async fn failed_noctalia_switch_restores_caelestia() {
        let switcher = fixture(false, true, true, false);
        assert!(switcher
            .transition_with_rollback(ShellEngine::Noctalia, &ActualEngine::Caelestia)
            .await
            .is_err());
        assert_eq!(switcher.actual().await, ActualEngine::Caelestia);
    }
    #[tokio::test]
    async fn failed_caelestia_switch_restores_noctalia() {
        let switcher = fixture(true, false, false, true);
        assert!(switcher
            .transition_with_rollback(ShellEngine::Caelestia, &ActualEngine::Noctalia)
            .await
            .is_err());
        assert_eq!(switcher.actual().await, ActualEngine::Noctalia);
    }
    #[tokio::test]
    async fn failed_rollback_is_reported() {
        let switcher = fixture(true, false, true, true);
        let err = switcher
            .transition_with_rollback(ShellEngine::Caelestia, &ActualEngine::Noctalia)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("rollback also failed"));
    }

    #[tokio::test]
    async fn end4_pc_transition_has_single_shell_ownership() {
        let mut switcher = fixture(true, false, false, false);
        switcher.end4_pc = Box::new(Fake {
            alive: Arc::new(AtomicBool::new(false)),
            installed: true,
            fail_start: false,
            fail_stop: false,
            lie_about_start: false,
        });
        switcher.transition(ShellEngine::End4Pc).await.unwrap();
        assert_eq!(switcher.actual().await, ActualEngine::End4Pc);
    }

    #[tokio::test]
    async fn ii_p3drovfx_transition_has_single_shell_ownership() {
        let mut switcher = fixture(true, false, false, false);
        switcher.ii_p3drovfx = Box::new(Fake {
            alive: Arc::new(AtomicBool::new(false)),
            installed: true,
            fail_start: false,
            fail_stop: false,
            lie_about_start: false,
        });
        switcher.transition(ShellEngine::IiP3drovfx).await.unwrap();
        assert_eq!(switcher.actual().await, ActualEngine::IiP3drovfx);

        // Failed ii-p3drovfx start restores Noctalia cleanly
        switcher.transition(ShellEngine::Noctalia).await.unwrap();
        switcher.ii_p3drovfx = Box::new(Fake {
            alive: Arc::new(AtomicBool::new(false)),
            installed: true,
            fail_start: true,
            fail_stop: false,
            lie_about_start: false,
        });
        assert!(switcher
            .transition_with_rollback(ShellEngine::IiP3drovfx, &ActualEngine::Noctalia)
            .await
            .is_err());
        assert_eq!(switcher.actual().await, ActualEngine::Noctalia);
    }

    #[tokio::test]
    async fn we10x_transition_and_rollback_preserve_single_shell_ownership() {
        let mut switcher = fixture(true, false, false, false);
        switcher.transition(ShellEngine::We10x).await.unwrap();
        assert_eq!(switcher.actual().await, ActualEngine::We10x);

        // Switching back to Noctalia stops We10x and starts Noctalia
        switcher.transition(ShellEngine::Noctalia).await.unwrap();
        assert_eq!(switcher.actual().await, ActualEngine::Noctalia);

        // Failed We10x start rolls back to Noctalia cleanly
        switcher.we10x = Box::new(Fake {
            alive: Arc::new(AtomicBool::new(false)),
            installed: true,
            fail_start: true,
            fail_stop: false,
            lie_about_start: false,
        });
        assert!(switcher
            .transition_with_rollback(ShellEngine::We10x, &ActualEngine::Noctalia)
            .await
            .is_err());
        assert_eq!(switcher.actual().await, ActualEngine::Noctalia);
    }

    #[tokio::test]
    async fn solar_native_transition_and_rollback_preserve_single_shell_ownership() {
        let mut switcher = fixture(true, false, false, false);
        switcher.transition(ShellEngine::SolarNative).await.unwrap();
        assert_eq!(switcher.actual().await, ActualEngine::SolarNative);

        // Switching back to Noctalia stops SolarNative cleanly
        switcher.transition(ShellEngine::Noctalia).await.unwrap();
        assert_eq!(switcher.actual().await, ActualEngine::Noctalia);

        // Failed SolarNative start rolls back to Noctalia cleanly
        switcher.solar_native = Box::new(Fake {
            alive: Arc::new(AtomicBool::new(false)),
            installed: true,
            fail_start: true,
            fail_stop: false,
            lie_about_start: false,
        });
        assert!(switcher
            .transition_with_rollback(ShellEngine::SolarNative, &ActualEngine::Noctalia)
            .await
            .is_err());
        assert_eq!(switcher.actual().await, ActualEngine::Noctalia);
    }

    #[tokio::test]
    async fn preflight_failure_starts_noctalia_on_autostart_reconcile_but_not_on_explicit_switch() {
        let tmp = tempfile::tempdir().unwrap();
        let prev_cfg = std::env::var_os("XDG_CONFIG_HOME");
        let prev_rt = std::env::var_os("XDG_RUNTIME_DIR");
        std::env::set_var("XDG_CONFIG_HOME", tmp.path().join("cfg"));
        std::env::set_var("XDG_RUNTIME_DIR", tmp.path().join("rt"));
        std::fs::create_dir_all(tmp.path().join("cfg/solarui")).unwrap();
        std::fs::create_dir_all(tmp.path().join("rt/solar")).unwrap();
        std::fs::write(
            tmp.path().join("cfg/solarui/config.toml"),
            "[shell]\nengine = \"end4-pc\"\n",
        )
        .unwrap();

        // 1. Explicit switch to uninstalled shell returns Err without silently starting Noctalia
        let mut explicit_sw = fixture(false, false, false, false);
        explicit_sw.end4_pc = Box::new(Fake {
            alive: Arc::new(AtomicBool::new(false)),
            installed: false,
            fail_start: false,
            fail_stop: false,
            lie_about_start: false,
        });
        assert!(explicit_sw.switch(Some(ShellEngine::End4Pc)).await.is_err());
        assert_eq!(explicit_sw.actual().await, ActualEngine::None);

        // 2. Autostart/watchdog reconcile with no running shell starts safe Noctalia fallback
        let mut reconcile_sw = fixture(false, false, false, false);
        reconcile_sw.end4_pc = Box::new(Fake {
            alive: Arc::new(AtomicBool::new(false)),
            installed: false,
            fail_start: false,
            fail_stop: false,
            lie_about_start: false,
        });
        assert!(reconcile_sw.reconcile().await.is_err());
        assert_eq!(reconcile_sw.actual().await, ActualEngine::Noctalia);

        match prev_cfg {
            Some(v) => std::env::set_var("XDG_CONFIG_HOME", v),
            None => std::env::remove_var("XDG_CONFIG_HOME"),
        }
        match prev_rt {
            Some(v) => std::env::set_var("XDG_RUNTIME_DIR", v),
            None => std::env::remove_var("XDG_RUNTIME_DIR"),
        }
    }
}
