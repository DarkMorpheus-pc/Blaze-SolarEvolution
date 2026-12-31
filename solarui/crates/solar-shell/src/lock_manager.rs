use crate::engine::ShellEngine;
use crate::providers::{
    CaelestiaProvider, End4PcProvider, IiP3drovfxProvider, NoctaliaProvider,
};
use anyhow::{Context, Result};
use solar_common::SolarConfig;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tracing::{info, warn};

const BLAZE_LOCK_QML_DIR: &str = "/usr/share/quickshell/blaze-lock";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockStrategy {
    NoctaliaNative,
    CaelestiaNative,
    End4PcNative,
    IiP3drovfxNative,
    BlazeLock,
    ExternalFallback,
}

pub fn is_live_iso_env() -> bool {
    if let Ok(cmdline) = std::fs::read_to_string("/proc/cmdline") {
        if cmdline.contains("rd.live.image") || cmdline.contains("root=live:") {
            return true;
        }
    }
    Path::new("/run/initramfs/live").is_dir() || Path::new("/run/live/medium").is_dir()
}

pub fn resolve_lock_plan(
    engine: ShellEngine,
    style: &str,
    clock_style: &str,
    is_live_iso: bool,
) -> Vec<LockStrategy> {
    resolve_lock_plan_with_super_wp(engine, style, clock_style, is_live_iso, false)
}

pub fn resolve_lock_plan_with_super_wp(
    engine: ShellEngine,
    style: &str,
    clock_style: &str,
    is_live_iso: bool,
    _super_wallpaper_active: bool,
) -> Vec<LockStrategy> {
    if is_live_iso {
        return Vec::new();
    }
    // Every native shell (Noctalia, Caelestia, end4-pC, ii-p3drovfx) now integrates
    // with `$XDG_RUNTIME_DIR/solar/superwallpaper-lock.json` (and Noctalia's native
    // `[lockscreen]` Frame 0 override), so SuperWallpaper works seamlessly with each
    // shell's own lockscreen instead of forcing `blaze-lock`.
    let normalized = style.trim().to_ascii_lowercase();
    let norm_clock = solar_common::lock_clock::normalize_clock_style(clock_style);
    let native = match engine {
        ShellEngine::Noctalia => Some(LockStrategy::NoctaliaNative),
        ShellEngine::Caelestia => Some(LockStrategy::CaelestiaNative),
        ShellEngine::End4Pc => Some(LockStrategy::End4PcNative),
        ShellEngine::IiP3drovfx => Some(LockStrategy::IiP3drovfxNative),
        ShellEngine::We10x | ShellEngine::SolarNative => None,
    };

    match normalized.as_str() {
        "blaze-lock" | "unified" => {
            vec![LockStrategy::BlazeLock, LockStrategy::ExternalFallback]
        }
        "native" => match native {
            Some(n) => vec![n, LockStrategy::BlazeLock, LockStrategy::ExternalFallback],
            None => vec![LockStrategy::BlazeLock, LockStrategy::ExternalFallback],
        },
        _ => {
            // Noctalia Option A: when user picks a Pixel clock style under "auto", delegate
            // solar-lock to unified blaze-lock for pixel-identical QML clock rendering.
            if engine == ShellEngine::Noctalia && norm_clock != "classic" {
                return vec![LockStrategy::BlazeLock, LockStrategy::ExternalFallback];
            }
            match native {
                Some(n) => vec![n, LockStrategy::BlazeLock, LockStrategy::ExternalFallback],
                None => vec![LockStrategy::BlazeLock, LockStrategy::ExternalFallback],
            }
        }
    }
}

pub const SUPERWALLPAPER_LOCK_STATE_FILE: &str = "superwallpaper-lock.json";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct SuperWallpaperLockState {
    pub active: bool,
    pub frame_path: String,
    pub disable_blur: bool,
}

pub fn super_wallpaper_lock_state_path() -> PathBuf {
    solar_common::get_solar_runtime_dir().join(SUPERWALLPAPER_LOCK_STATE_FILE)
}

pub fn write_super_wallpaper_lock_state_at(
    path: &Path,
    active: bool,
    frame_path: Option<&str>,
) -> Result<()> {
    let trimmed = frame_path.map(str::trim).unwrap_or("");
    let effective_active = active && !trimmed.is_empty();
    let payload = SuperWallpaperLockState {
        active: effective_active,
        frame_path: if effective_active {
            trimmed.to_string()
        } else {
            String::new()
        },
        disable_blur: effective_active,
    };
    let bytes = serde_json::to_vec(&payload)?;
    solar_common::persistence::atomic_write(path, &bytes)?;
    Ok(())
}

pub fn write_super_wallpaper_lock_state(active: bool, frame_path: Option<&str>) {
    let path = super_wallpaper_lock_state_path();
    if let Err(err) = write_super_wallpaper_lock_state_at(&path, active, frame_path) {
        warn!(
            "Failed to write SuperWallpaper lock bridge state {}: {err}",
            path.display()
        );
    }
}

async fn poll_locked<F, Fut>(mut check: F) -> bool
where
    F: FnMut() -> Fut,
    Fut: Future<Output = bool>,
{
    for _ in 0..15 {
        if check().await {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

fn discover_blaze_lock_dir() -> PathBuf {
    let checkout = std::env::current_exe().ok().and_then(|p| {
        p.parent()
            .map(|d| d.join("../../../blazeos_custom_apps/usr/share/quickshell/blaze-lock"))
    });
    let candidates = [
        std::env::var_os("SOLARUI_BLAZE_LOCK_DIR").map(PathBuf::from),
        Some(PathBuf::from(BLAZE_LOCK_QML_DIR)),
        checkout,
    ];
    candidates
        .into_iter()
        .flatten()
        .find(|p| p.join("shell.qml").is_file())
        .unwrap_or_else(|| PathBuf::from(BLAZE_LOCK_QML_DIR))
}

pub fn build_blaze_lock_cmd(cfg: &SolarConfig) -> std::process::Command {
    build_blaze_lock_cmd_with_override(cfg, None, false)
}

pub fn build_blaze_lock_cmd_with_override(
    cfg: &SolarConfig,
    wallpaper_override: Option<&str>,
    disable_blur: bool,
) -> std::process::Command {
    let qs_bin = solar_common::resolve_quickshell_binary();
    let qml_dir = discover_blaze_lock_dir();
    let app = cfg.effective_appearance();
    let wp = wallpaper_override
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(crate::wallpaper::current_effective_wallpaper);

    let clock_style = solar_common::lock_clock::normalize_clock_style(&cfg.lock.clock_style);
    let clock_24h = solar_common::lock_clock::read_system_clock_use_24h();
    let custom_font = cfg.lock.clock_custom_font.trim();

    let mut cmd = std::process::Command::new(qs_bin);
    cmd.env_remove("LD_LIBRARY_PATH")
        .env_remove("QT_PLUGIN_PATH")
        .env_remove("QT_QPA_PLATFORM_PLUGIN_PATH")
        .env_remove("QML2_IMPORT_PATH")
        .env_remove("QML_IMPORT_PATH")
        .env("QT_QPA_PLATFORM", "wayland")
        .env("QS_NO_RELOAD_POPUP", "1")
        .env("SOLAR_LOCK_WALLPAPER", wp)
        .env(
            "SOLAR_LOCK_BLUR",
            if !disable_blur && cfg.lock.blur_wallpaper {
                "1"
            } else {
                "0"
            },
        )
        .env("SOLAR_LOCK_AOD", if cfg.lock.aod_enabled { "1" } else { "0" })
        .env("SOLAR_LOCK_ACCENT", app.accent_hex)
        .env("SOLAR_LOCK_CLOCK_STYLE", clock_style)
        .env("SOLAR_LOCK_CLOCK_24H", if clock_24h { "1" } else { "0" })
        .env("SOLAR_LOCK_CUSTOM_FONT", custom_font)
        .env(
            "SOLAR_LOCK_FPRINT",
            if cfg.lock.enable_fingerprint {
                "1"
            } else {
                "0"
            },
        )
        .args(["--no-duplicate", "--path"])
        .arg(qml_dir);

    if let Ok(wd) = std::env::var("WAYLAND_DISPLAY") {
        cmd.env("WAYLAND_DISPLAY", wd);
    }
    if let Ok(rt) = std::env::var("XDG_RUNTIME_DIR") {
        cmd.env("XDG_RUNTIME_DIR", rt);
    }
    cmd
}

async fn try_spawn_blaze_lock(
    cfg: &SolarConfig,
    wallpaper_override: Option<&str>,
    disable_blur: bool,
) -> Result<()> {
    let qml_dir = discover_blaze_lock_dir();
    anyhow::ensure!(
        qml_dir.join("shell.qml").is_file(),
        "blaze-lock QML missing at {:?}",
        qml_dir
    );
    let mut cmd = build_blaze_lock_cmd_with_override(cfg, wallpaper_override, disable_blur);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = cmd.spawn().context("Failed to launch blaze-lock")?;
    tokio::time::sleep(Duration::from_millis(200)).await;
    if let Some(status) = child.try_wait()? {
        anyhow::ensure!(
            status.success(),
            "blaze-lock exited prematurely with status {status}"
        );
    }
    Ok(())
}

/// Polls Niri's compositor pointer-state file until `session_locked == true` (up to `max_wait`)
/// so the SuperWallpaper Frame 0 transition surface never fades out before `WlSessionLock` maps.
async fn wait_for_compositor_lock_confirmed(max_wait: Duration) {
    // If compositor pointer-state file isn't present (non-Niri session), skip wait cleanly.
    if crate::magic_pointer_evdev::read_compositor_pointer_state().is_none() {
        return;
    }
    let deadline = tokio::time::Instant::now() + max_wait;
    while tokio::time::Instant::now() < deadline {
        if crate::magic_pointer_evdev::read_compositor_pointer_state()
            .map(|st| st.session_locked)
            .unwrap_or(false)
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

pub async fn execute_lock(fallback_only: bool) -> Result<()> {
    if is_live_iso_env() {
        info!("solar-shell lock: Live ISO detected, skipping screen lock.");
        return Ok(());
    }

    let cfg = SolarConfig::load();
    let _ = solar_common::lock_clock::write_lock_clock_state(&cfg, None);
    let super_wp_active = crate::solar_wallpaper::is_super_wallpaper_lock_active(&cfg);
    let lock_wp_override = if super_wp_active {
        crate::solar_wallpaper::resolve_super_wallpaper_lock_frame(&cfg)
    } else {
        None
    };

    // Publish shared Frame 0 bridge state for all native QML shells (Caelestia, end4-pC,
    // ii-p3drovfx) BEFORE the pre-lock rewind so FileView already holds Frame 0 when the
    // native WlSessionLockSurface maps.
    write_super_wallpaper_lock_state(super_wp_active, lock_wp_override.as_deref());

    let style = if fallback_only {
        "blaze-lock"
    } else {
        cfg.lock.style.as_str()
    };
    let plan = resolve_lock_plan_with_super_wp(
        cfg.shell.engine,
        style,
        &cfg.lock.clock_style,
        false,
        super_wp_active,
    );

    // If Noctalia native lock is in the plan and SuperWallpaper is active, stage Frame 0
    // into Noctalia's `[lockscreen]` config BEFORE playing the ~800ms rewind so Noctalia
    // finishes reloading with zero extra delay.
    let mut noctalia_override_applied = false;
    if super_wp_active && plan.contains(&LockStrategy::NoctaliaNative) {
        if let Some(frame_path) = lock_wp_override.as_deref() {
            if let Err(err) = crate::noctalia_config::apply_super_wallpaper_lock_override(frame_path) {
                warn!("Failed to stage Noctalia SuperWallpaper lock override: {err}");
            } else {
                noctalia_override_applied = true;
            }
        }
    }

    // Play bounded pre-lock SuperWallpaper reverse animation & hold Frame 0 cleanly until locked
    let pre_lock_guard = if super_wp_active {
        let cfg_clone = cfg.clone();
        tokio::task::block_in_place(move || {
            crate::solar_wallpaper::prepare_pre_lock_transition(&cfg_clone)
        })
    } else {
        None
    };

    for step in plan {
        match step {
            LockStrategy::NoctaliaNative => {
                let p = NoctaliaProvider::new();
                if p.lock_session().await.is_ok() {
                    info!("Screen locked via Noctalia native session lock");
                    if let Some(g) = pre_lock_guard {
                        wait_for_compositor_lock_confirmed(Duration::from_millis(1200)).await;
                        g.release_after_lock();
                    }
                    return Ok(());
                }
                warn!("Noctalia native lock failed; falling back to blaze-lock");
                if noctalia_override_applied {
                    let _ = crate::noctalia_config::restore_super_wallpaper_lock_override();
                    noctalia_override_applied = false;
                }
            }
            LockStrategy::CaelestiaNative => {
                let p = CaelestiaProvider::new();
                if p.lock_session().await.is_ok() && poll_locked(|| p.is_locked()).await {
                    info!("Screen locked via Caelestia native WlSessionLock");
                    if let Some(g) = pre_lock_guard {
                        wait_for_compositor_lock_confirmed(Duration::from_millis(1200)).await;
                        g.release_after_lock();
                    }
                    return Ok(());
                }
                warn!("Caelestia native lock did not confirm active lock; falling back to blaze-lock");
            }
            LockStrategy::End4PcNative => {
                let p = End4PcProvider::new();
                if p.lock_session().await.is_ok() && poll_locked(|| p.is_locked()).await {
                    info!("Screen locked via end4-pC native WlSessionLock");
                    if let Some(g) = pre_lock_guard {
                        wait_for_compositor_lock_confirmed(Duration::from_millis(1200)).await;
                        g.release_after_lock();
                    }
                    return Ok(());
                }
                warn!("end4-pC native lock did not confirm active lock; falling back to blaze-lock");
            }
            LockStrategy::IiP3drovfxNative => {
                let p = IiP3drovfxProvider::new();
                if p.lock_session().await.is_ok() && poll_locked(|| p.is_locked()).await {
                    info!("Screen locked via ii-p3drovfx native WlSessionLock");
                    if let Some(g) = pre_lock_guard {
                        wait_for_compositor_lock_confirmed(Duration::from_millis(1200)).await;
                        g.release_after_lock();
                    }
                    return Ok(());
                }
                warn!("ii-p3drovfx native lock did not confirm active lock; falling back to blaze-lock");
            }
            LockStrategy::BlazeLock => {
                if try_spawn_blaze_lock(&cfg, lock_wp_override.as_deref(), super_wp_active)
                    .await
                    .is_ok()
                {
                    info!("Screen locked via unified BlazeOS blaze-lock");
                    if let Some(g) = pre_lock_guard {
                        wait_for_compositor_lock_confirmed(Duration::from_millis(1500)).await;
                        g.release_after_lock();
                    }
                    return Ok(());
                }
                warn!("blaze-lock unavailable; trying external fallback");
            }
            LockStrategy::ExternalFallback => {
                for bin in ["swaylock", "gtklock"] {
                    if let Ok(mut child) = std::process::Command::new(bin)
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()
                    {
                        tokio::time::sleep(Duration::from_millis(150)).await;
                        if child.try_wait().ok().flatten().is_none() {
                            if let Some(g) = pre_lock_guard {
                                g.release_after_lock();
                            }
                            return Ok(());
                        }
                    }
                }
                let _ = std::process::Command::new("loginctl")
                    .arg("lock-session")
                    .status();
                if let Some(g) = pre_lock_guard {
                    g.release_after_lock();
                }
                return Ok(());
            }
        }
    }
    if noctalia_override_applied {
        let _ = crate::noctalia_config::restore_super_wallpaper_lock_override();
    }
    write_super_wallpaper_lock_state(false, None);
    if let Some(g) = pre_lock_guard {
        g.release_after_lock();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_lock_plan_handles_live_iso_all_engines_and_styles() {
        assert!(resolve_lock_plan(ShellEngine::Noctalia, "auto", "classic", true).is_empty());
        assert_eq!(
            resolve_lock_plan(ShellEngine::Noctalia, "auto", "classic", false),
            vec![
                LockStrategy::NoctaliaNative,
                LockStrategy::BlazeLock,
                LockStrategy::ExternalFallback,
            ]
        );
        // Option A: Noctalia + auto + Pixel clock style delegates to unified blaze-lock
        assert_eq!(
            resolve_lock_plan(ShellEngine::Noctalia, "auto", "inflate", false),
            vec![LockStrategy::BlazeLock, LockStrategy::ExternalFallback]
        );
        assert_eq!(
            resolve_lock_plan(ShellEngine::Noctalia, "auto", "puff", false),
            vec![LockStrategy::BlazeLock, LockStrategy::ExternalFallback]
        );
        // Explicit "native" lock provider keeps NoctaliaNative even when Pixel clock style is set
        assert_eq!(
            resolve_lock_plan(ShellEngine::Noctalia, "native", "inflate", false),
            vec![
                LockStrategy::NoctaliaNative,
                LockStrategy::BlazeLock,
                LockStrategy::ExternalFallback,
            ]
        );
        // QML shells keep their native lock surfaces across all Pixel clock styles
        assert_eq!(
            resolve_lock_plan(ShellEngine::Caelestia, "auto", "overlap", false),
            vec![
                LockStrategy::CaelestiaNative,
                LockStrategy::BlazeLock,
                LockStrategy::ExternalFallback,
            ]
        );
        assert_eq!(
            resolve_lock_plan(ShellEngine::End4Pc, "auto", "dynamic", false),
            vec![
                LockStrategy::End4PcNative,
                LockStrategy::BlazeLock,
                LockStrategy::ExternalFallback,
            ]
        );
        assert_eq!(
            resolve_lock_plan(ShellEngine::IiP3drovfx, "auto", "small", false),
            vec![
                LockStrategy::IiP3drovfxNative,
                LockStrategy::BlazeLock,
                LockStrategy::ExternalFallback,
            ]
        );
        assert_eq!(
            resolve_lock_plan(ShellEngine::We10x, "auto", "classic", false),
            vec![LockStrategy::BlazeLock, LockStrategy::ExternalFallback]
        );
        assert_eq!(
            resolve_lock_plan(ShellEngine::Caelestia, "blaze-lock", "classic", false),
            vec![LockStrategy::BlazeLock, LockStrategy::ExternalFallback]
        );
    }

    #[test]
    fn build_blaze_lock_cmd_cleans_qt_abi_env_and_passes_lock_vars() {
        let mut cfg = SolarConfig::default();
        cfg.lock.clock_style = "inflate".to_string();
        cfg.lock.clock_custom_font = "/tmp/custom-clock-font.ttf".to_string();
        let cmd = build_blaze_lock_cmd(&cfg);
        let envs: Vec<(&std::ffi::OsStr, Option<&std::ffi::OsStr>)> = cmd.get_envs().collect();
        for key in [
            "LD_LIBRARY_PATH",
            "QT_PLUGIN_PATH",
            "QT_QPA_PLATFORM_PLUGIN_PATH",
            "QML2_IMPORT_PATH",
            "QML_IMPORT_PATH",
        ] {
            assert!(
                envs.iter()
                    .any(|(k, v)| *k == std::ffi::OsStr::new(key) && v.is_none()),
                "Expected {key} removed in blaze-lock cmd"
            );
        }
        assert!(envs
            .iter()
            .any(|(k, v)| *k == std::ffi::OsStr::new("SOLAR_LOCK_BLUR") && v.is_some()));
        assert!(envs
            .iter()
            .any(|(k, v)| *k == std::ffi::OsStr::new("SOLAR_LOCK_FPRINT") && v.is_some()));
        assert!(envs.iter().any(|(k, v)| *k == std::ffi::OsStr::new("SOLAR_LOCK_CLOCK_STYLE")
            && *v == Some(std::ffi::OsStr::new("inflate"))));
        assert!(envs
            .iter()
            .any(|(k, v)| *k == std::ffi::OsStr::new("SOLAR_LOCK_CLOCK_24H") && v.is_some()));
        assert!(envs.iter().any(|(k, v)| *k == std::ffi::OsStr::new("SOLAR_LOCK_CUSTOM_FONT")
            && *v == Some(std::ffi::OsStr::new("/tmp/custom-clock-font.ttf"))));
    }

    #[test]
    fn resolve_lock_plan_preserves_native_shells_when_super_wallpaper_active() {
        assert_eq!(
            resolve_lock_plan_with_super_wp(ShellEngine::Noctalia, "auto", "classic", false, true),
            vec![
                LockStrategy::NoctaliaNative,
                LockStrategy::BlazeLock,
                LockStrategy::ExternalFallback,
            ]
        );
        assert_eq!(
            resolve_lock_plan_with_super_wp(ShellEngine::Caelestia, "auto", "classic", false, true),
            vec![
                LockStrategy::CaelestiaNative,
                LockStrategy::BlazeLock,
                LockStrategy::ExternalFallback,
            ]
        );
        assert_eq!(
            resolve_lock_plan_with_super_wp(ShellEngine::End4Pc, "auto", "classic", false, true),
            vec![
                LockStrategy::End4PcNative,
                LockStrategy::BlazeLock,
                LockStrategy::ExternalFallback,
            ]
        );
        assert_eq!(
            resolve_lock_plan_with_super_wp(ShellEngine::IiP3drovfx, "auto", "classic", false, true),
            vec![
                LockStrategy::IiP3drovfxNative,
                LockStrategy::BlazeLock,
                LockStrategy::ExternalFallback,
            ]
        );
        assert_eq!(
            resolve_lock_plan_with_super_wp(ShellEngine::We10x, "auto", "classic", false, true),
            vec![LockStrategy::BlazeLock, LockStrategy::ExternalFallback]
        );
        assert!(resolve_lock_plan_with_super_wp(
            ShellEngine::Noctalia,
            "auto",
            "classic",
            true,
            true
        )
        .is_empty());
    }

    #[test]
    fn write_super_wallpaper_lock_state_round_trips_active_and_cleared() {
        let dir = std::env::temp_dir().join(format!(
            "blaze-swp-lock-test-{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(SUPERWALLPAPER_LOCK_STATE_FILE);

        write_super_wallpaper_lock_state_at(&path, true, Some("/tmp/frame0.jpg")).unwrap();
        let active: SuperWallpaperLockState =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            active,
            SuperWallpaperLockState {
                active: true,
                frame_path: "/tmp/frame0.jpg".to_string(),
                disable_blur: true,
            }
        );

        // Missing frame path forces active=false even if active=true requested
        write_super_wallpaper_lock_state_at(&path, true, Some("   ")).unwrap();
        let cleared: SuperWallpaperLockState =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            cleared,
            SuperWallpaperLockState {
                active: false,
                frame_path: String::new(),
                disable_blur: false,
            }
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_blaze_lock_cmd_disables_blur_and_uses_frame_zero_for_super_wallpaper() {
        let mut cfg = SolarConfig::default();
        cfg.lock.blur_wallpaper = true;
        let cmd = build_blaze_lock_cmd_with_override(&cfg, Some("/tmp/saturn_frame0.jpg"), true);
        let envs: Vec<(&std::ffi::OsStr, Option<&std::ffi::OsStr>)> = cmd.get_envs().collect();
        assert!(envs.iter().any(|(k, v)| *k == std::ffi::OsStr::new("SOLAR_LOCK_WALLPAPER")
            && *v == Some(std::ffi::OsStr::new("/tmp/saturn_frame0.jpg"))));
        assert!(envs.iter().any(|(k, v)| *k == std::ffi::OsStr::new("SOLAR_LOCK_BLUR")
            && *v == Some(std::ffi::OsStr::new("0"))));
    }
}
