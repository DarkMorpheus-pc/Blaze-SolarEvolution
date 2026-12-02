// ==============================================================================
// SolarWallpaper — Xiaomi SuperWallpaper-Inspired Pure-Rust Video Wallpaper &
// SDDM <-> Desktop Cinematic Forward/Reverse Transition Engine
//
// Modes:
//   - Static:     Stock/custom static wallpapers (0% overhead)
//   - Transition: SDDM pauses on Frame 0 -> login plays forward once and freezes
//                 onto Final Frame desktop wallpaper (0% idle CPU/GPU) ->
//                 logout/lock rewinds smoothly via pre-reversed clip back to Frame 0!
//   - Loop:       Continuous 24-bit live video behind all windows via Wayland
//                 WlrLayer.Background (auto-pauses on fullscreen games/GameZone)
// ==============================================================================

use anyhow::{bail, Context, Result};
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Application, ApplicationWindow, ContentFit, Picture};
use serde::{Deserialize, Serialize};
use solar_common::config::{SolarConfig, SolarWallpaperConfig, SolarWallpaperMode};
use std::fs;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const BUILTIN_SOLARWALLPAPERS_DIR: &str = "/usr/share/backgrounds/blazeos/solarwallpapers";
pub const SOLARWALLPAPER_BG_QML: &str = "/usr/share/solarui/solarwallpaper-bg";

const PLAYER_W: i32 = 1920;
const PLAYER_H: i32 = 1080;
const PLAYER_FPS: u32 = 24;
const LOOP_FPS: u32 = 24;

/// Resolves Fedora 45's native Quickshell binary (avoiding legacy F44 /usr/bin/quickshell.bin).
pub fn find_quickshell_binary() -> PathBuf {
    [
        PathBuf::from("/usr/bin/quickshell-fedora"),
        PathBuf::from("/usr/bin/qs"),
        PathBuf::from("/usr/bin/quickshell"),
    ]
    .into_iter()
    .find(|p| p.is_file())
    .unwrap_or_else(|| PathBuf::from("/usr/bin/quickshell-fedora"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionDirection {
    Forward,
    Reverse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostTransitionAction {
    None,
    LogoutToSddm,
    Lock,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SolarWallpaperPack {
    pub source_video: String,
    pub forward_video: String,
    pub reverse_video: String,
    pub first_frame: String,
    pub last_frame: String,
}

#[derive(Debug, Clone)]
pub struct BuiltinSolarWallpaper {
    pub id: &'static str,
    pub title_tr: &'static str,
    pub title_en: &'static str,
    pub video_path: String,
    pub thumb_path: String,
}

pub fn list_builtin_solarwallpapers() -> Vec<BuiltinSolarWallpaper> {
    let defs = [
        ("solar_eclipse", "Solar Tutulma", "Solar Eclipse"),
        ("alpine_aurora", "Kuzey Işıkları", "Alpine Aurora"),
    ];
    let mut out = Vec::new();
    for (id, tr, en) in defs {
        let vp = Path::new(BUILTIN_SOLARWALLPAPERS_DIR).join(format!("{}.webm", id));
        let tp = Path::new(BUILTIN_SOLARWALLPAPERS_DIR).join(format!("{}.thumb.jpg", id));
        if vp.is_file() {
            out.push(BuiltinSolarWallpaper {
                id,
                title_tr: tr,
                title_en: en,
                video_path: vp.to_string_lossy().into_owned(),
                thumb_path: tp.to_string_lossy().into_owned(),
            });
        }
    }
    out
}

pub fn is_supported_video_path(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "mp4" | "webm" | "mkv" | "mov" | "m4v"
    )
}

/// Deterministic 64-bit FNV-1a cache key derived from format version, canonical path, size, and mtime.
pub fn pack_cache_key(path: &Path) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut feed = |bytes: &[u8]| {
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    };
    // Bump format tag so legacy 720p packs automatically upgrade to crisp 1080p VP9
    feed(b"swp-v2-1080p:");
    let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    feed(canon.to_string_lossy().as_bytes());
    if let Ok(meta) = fs::metadata(&canon) {
        feed(&meta.len().to_le_bytes());
        if let Ok(mt) = meta.modified() {
            if let Ok(d) = mt.duration_since(std::time::UNIX_EPOCH) {
                feed(&d.as_secs().to_le_bytes());
            }
        }
    }
    format!("{:016x}", h)
}

fn cache_root_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("solarui/solarwallpaper");
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    PathBuf::from(home).join(".local/share/solarui/solarwallpaper")
}

pub fn loop_daemon_pid_path() -> PathBuf {
    solar_common::get_solar_runtime_dir().join("solarwallpaper-loop.pid")
}

pub fn loop_bg_pid_path() -> PathBuf {
    solar_common::get_solar_runtime_dir().join("solarwallpaper-qs.pid")
}

pub fn loop_current_pointer_path() -> PathBuf {
    solar_common::get_solar_runtime_dir().join("swp_current.txt")
}

fn run_ffmpeg(args: &[&str]) -> Result<()> {
    let out = Command::new("/usr/bin/ffmpeg")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .context("Failed to execute /usr/bin/ffmpeg")?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        bail!("ffmpeg failed: {}", err.lines().last().unwrap_or("unknown error"));
    }
    Ok(())
}

/// Prepares (or reuses cached) SolarWallpaper pack:
///   - `frame_first.jpg` (paused SDDM Frame 0)
///   - `frame_last.jpg`  (resting desktop wallpaper)
///   - `forward.webm`    (normalized <= 6s, <= 1280x720, 30 FPS VP8)
///   - `reverse.webm`    (pre-reversed smooth Desktop -> SDDM clip)
pub fn prepare_video_pack_in(video_path: &Path, cache_base: &Path) -> Result<SolarWallpaperPack> {
    if !is_supported_video_path(video_path) {
        bail!("Unsupported or missing video file: {}", video_path.display());
    }
    let key = pack_cache_key(video_path);
    let pack_dir = cache_base.join(&key);
    let manifest_path = pack_dir.join("manifest.json");

    if let Ok(raw) = fs::read_to_string(&manifest_path) {
        if let Ok(pack) = serde_json::from_str::<SolarWallpaperPack>(&raw) {
            if Path::new(&pack.first_frame).is_file()
                && Path::new(&pack.last_frame).is_file()
                && Path::new(&pack.forward_video).is_file()
                && Path::new(&pack.reverse_video).is_file()
            {
                return Ok(pack);
            }
        }
    }

    fs::create_dir_all(&pack_dir)?;
    let src = video_path.to_string_lossy().into_owned();
    let forward_p = pack_dir.join("forward.webm");
    let reverse_p = pack_dir.join("reverse.webm");
    let first_p = pack_dir.join("frame_first.jpg");
    let last_p = pack_dir.join("frame_last.jpg");

    let forward_s = forward_p.to_string_lossy().into_owned();
    let reverse_s = reverse_p.to_string_lossy().into_owned();
    let first_s = first_p.to_string_lossy().into_owned();
    let last_s = last_p.to_string_lossy().into_owned();

    // 1. Preserve built-in 1080p WebM clips with zero generational loss; otherwise normalize
    //    to crisp 1920x1080 <= 6.0s 30 FPS VP9.
    let is_builtin_webm = video_path.starts_with(BUILTIN_SOLARWALLPAPERS_DIR)
        && video_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("webm"))
            .unwrap_or(false);

    if is_builtin_webm {
        fs::copy(video_path, &forward_p)?;
    } else {
        let vf_scale = format!(
            "scale={}:{}:force_original_aspect_ratio=increase,crop={}:{},fps={}",
            PLAYER_W, PLAYER_H, PLAYER_W, PLAYER_H, PLAYER_FPS
        );
        run_ffmpeg(&[
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-i",
            &src,
            "-t",
            "6",
            "-an",
            "-vf",
            &vf_scale,
            "-c:v",
            "libvpx-vp9",
            "-crf",
            "20",
            "-b:v",
            "0",
            "-row-mt",
            "1",
            "-deadline",
            "good",
            "-cpu-used",
            "4",
            "-pix_fmt",
            "yuv420p",
            &forward_s,
        ])?;
    }

    // 2. Extract exact Frame 0 -> SDDM paused backdrop (crisp JPEG q:v 2)
    run_ffmpeg(&[
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-i",
        &forward_s,
        "-frames:v",
        "1",
        "-q:v",
        "2",
        &first_s,
    ])?;

    // 3. Generate pre-reversed clip for silky Desktop -> SDDM rewind
    run_ffmpeg(&[
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-i",
        &forward_s,
        "-an",
        "-vf",
        "reverse",
        "-c:v",
        "libvpx-vp9",
        "-crf",
        "20",
        "-b:v",
        "0",
        "-row-mt",
        "1",
        "-deadline",
        "good",
        "-cpu-used",
        "4",
        "-pix_fmt",
        "yuv420p",
        &reverse_s,
    ])?;

    // 4. Extract Frame 0 of reverse.webm == exact final frame of forward.webm!
    run_ffmpeg(&[
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-i",
        &reverse_s,
        "-frames:v",
        "1",
        "-q:v",
        "2",
        &last_s,
    ])?;

    let pack = SolarWallpaperPack {
        source_video: src,
        forward_video: forward_s,
        reverse_video: reverse_s,
        first_frame: first_s,
        last_frame: last_s,
    };
    fs::write(&manifest_path, serde_json::to_string_pretty(&pack)?)?;
    Ok(pack)
}

pub fn prepare_video_pack(video_path: &Path) -> Result<SolarWallpaperPack> {
    prepare_video_pack_in(video_path, &cache_root_dir())
}

pub fn load_active_pack() -> Option<SolarWallpaperPack> {
    let cfg = SolarConfig::load().solar_wallpaper;
    if !cfg.cache_dir.trim().is_empty() {
        let m = Path::new(&cfg.cache_dir).join("manifest.json");
        if let Ok(raw) = fs::read_to_string(m) {
            if let Ok(pack) = serde_json::from_str::<SolarWallpaperPack>(&raw) {
                if Path::new(&pack.forward_video).is_file()
                    && Path::new(&pack.reverse_video).is_file()
                    && Path::new(&pack.first_frame).is_file()
                    && Path::new(&pack.last_frame).is_file()
                {
                    return Some(pack);
                }
            }
        }
    }
    let vp = Path::new(&cfg.video_path);
    if is_supported_video_path(vp) {
        return prepare_video_pack(vp).ok();
    }
    None
}

fn kill_pid_file(pid_path: &Path) {
    if let Ok(raw) = fs::read_to_string(pid_path) {
        if let Ok(pid) = raw.trim().parse::<i32>() {
            if pid > 1 && pid != std::process::id() as i32 {
                unsafe {
                    libc::kill(pid, libc::SIGTERM);
                }
            }
        }
    }
    let _ = fs::remove_file(pid_path);
}

pub fn stop_loop_daemon() {
    kill_pid_file(&loop_daemon_pid_path());
    kill_pid_file(&loop_bg_pid_path());
    let rt = solar_common::get_solar_runtime_dir();
    let _ = fs::remove_file(rt.join("swp_0.jpg"));
    let _ = fs::remove_file(rt.join("swp_1.jpg"));
    let _ = fs::remove_file(rt.join("swp_2.jpg"));
    let _ = fs::remove_file(loop_current_pointer_path());
}

/// Syncs Frame 0 of the active SolarWallpaper pack to Pixie SDDM via Polkit helper.
pub fn sync_first_frame_to_sddm(first_frame: &Path) -> Result<()> {
    if !first_frame.is_file() {
        bail!("First frame missing: {}", first_frame.display());
    }
    let sync_helper = Path::new("/usr/libexec/blazeos-sddm-sync-wallpaper");
    let st = if sync_helper.is_file() {
        Command::new("/usr/bin/pkexec")
            .args([
                "/usr/libexec/blazeos-sddm-sync-wallpaper",
                &first_frame.to_string_lossy(),
            ])
            .status()
            .context("Failed to run pkexec blazeos-sddm-sync-wallpaper")?
    } else {
        Command::new("/usr/bin/pkexec")
            .args([
                "/usr/libexec/blazeos-sddm-customize",
                "--set-background",
                &first_frame.to_string_lossy(),
            ])
            .status()
            .context("Failed to run pkexec blazeos-sddm-customize")?
    };
    if !st.success() {
        bail!("SDDM synchronization canceled or failed (code {:?})", st.code());
    }
    Ok(())
}

/// Spawns `solar-shell solar-wallpaper loop-daemon` in its own detached session
/// (`setsid`) so short-lived CLI callers (`solar-shell switch ...`) can exit
/// immediately without terminating the delayed daemon respawn.
fn spawn_detached_loop_daemon(delay_ms: u64) {
    let bin = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("/usr/bin/solar-shell"));
    let mut cmd = Command::new(bin);
    cmd.args(["solar-wallpaper", "loop-daemon"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if delay_ms > 0 {
        cmd.env("SOLAR_WP_START_DELAY_MS", delay_ms.to_string());
    } else {
        cmd.env_remove("SOLAR_WP_START_DELAY_MS");
    }
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            libc::signal(libc::SIGHUP, libc::SIG_IGN);
            Ok(())
        });
    }
    let _ = cmd.spawn();
}

/// Applies SolarWallpaper mode cleanly across config, desktop shells, and loop daemon.
pub fn apply_solar_wallpaper_mode(
    mode: SolarWallpaperMode,
    video_path: Option<&str>,
) -> Result<SolarWallpaperConfig> {
    stop_loop_daemon();

    let mut cfg = SolarConfig::load();
    cfg.solar_wallpaper.mode = mode;
    if let Some(vp) = video_path {
        if !vp.trim().is_empty() {
            cfg.solar_wallpaper.video_path = vp.trim().to_string();
        }
    }

    match mode {
        SolarWallpaperMode::Static => {
            cfg.save()?;
            Ok(cfg.solar_wallpaper)
        }
        SolarWallpaperMode::Transition => {
            let vp = PathBuf::from(&cfg.solar_wallpaper.video_path);
            let pack = prepare_video_pack(&vp)?;
            if let Some(parent) = Path::new(&pack.forward_video).parent() {
                cfg.solar_wallpaper.cache_dir = parent.to_string_lossy().into_owned();
            }
            cfg.save()?;
            // Desktop rests cleanly on exact Final Frame at 0% idle CPU/GPU
            let _ = crate::wallpaper::apply_wallpaper_everywhere(&pack.last_frame, true);
            Ok(cfg.solar_wallpaper)
        }
        SolarWallpaperMode::Loop => {
            let vp = PathBuf::from(&cfg.solar_wallpaper.video_path);
            let pack = prepare_video_pack(&vp)?;
            if let Some(parent) = Path::new(&pack.forward_video).parent() {
                cfg.solar_wallpaper.cache_dir = parent.to_string_lossy().into_owned();
            }
            cfg.save()?;
            // Ensure Niri backdrop layer-rules cover all desktop shells (Noctalia/Caelestia/end4-pC/We10X)
            crate::appearance_sync::sync_system_appearance_headless(&cfg);
            // Keep first frame as static fallback underneath the live background layer
            let _ = crate::wallpaper::apply_wallpaper_everywhere(&pack.first_frame, true);
            spawn_detached_loop_daemon(0);
            Ok(cfg.solar_wallpaper)
        }
    }
}

/// Restarts the active SolarWallpaper continuous loop daemon after a desktop shell switch
/// so `solar-wallpaper-bg` (and fallback `solar-wallpaper-bottom` for unpatched end4-pC)
/// always maps cleanly above the newly launched shell's static background surface.
pub fn refresh_loop_for_active_shell() {
    let cfg = SolarConfig::load();
    if cfg.solar_wallpaper.mode != SolarWallpaperMode::Loop {
        return;
    }
    crate::appearance_sync::sync_system_appearance_headless(&cfg);
    stop_loop_daemon();
    // Spawn detached so CLI `solar-shell switch <shell>` can exit immediately while
    // the daemon waits briefly for the new shell's background surface to map first.
    spawn_detached_loop_daemon(1100);
}

/// Called once at graphical session startup (`blazeos-wayland-session-ready`).
pub fn handle_session_start() -> Result<()> {
    let cfg = SolarConfig::load().solar_wallpaper;
    match cfg.mode {
        SolarWallpaperMode::Static => Ok(()),
        SolarWallpaperMode::Transition => {
            let stamp = solar_common::get_solar_runtime_dir().join("solarwallpaper-login.played");
            if stamp.exists() {
                return Ok(());
            }
            if let Some(parent) = stamp.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(&stamp, "1\n");
            run_transition_player(TransitionDirection::Forward, PostTransitionAction::None);
            Ok(())
        }
        SolarWallpaperMode::Loop => {
            let full_cfg = SolarConfig::load();
            crate::appearance_sync::sync_system_appearance_headless(&full_cfg);
            // Allow active desktop shell's static background layer to map first so
            // solar-wallpaper-bg maps cleanly above it in Niri's backdrop layer.
            spawn_detached_loop_daemon(1500);
            Ok(())
        }
    }
}

fn is_fullscreen_or_gamezone() -> bool {
    let rt = solar_common::get_solar_runtime_dir();
    if rt.join("gamezone-active.lock").exists() {
        return true;
    }
    if let Ok(out) = Command::new("niri")
        .args(["msg", "--json", "focused-window"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    {
        if out.status.success() {
            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                if val.get("is_fullscreen").and_then(|v| v.as_bool()) == Some(true) {
                    return true;
                }
            }
        }
    }
    false
}

/// Pure-Rust fullscreen cinematic video transition player (Forward: SDDM->Desktop,
/// Reverse: Desktop->SDDM/Lock). Streams decoded RGB24 frames via `ffmpeg` stdout
/// -> `gdk::MemoryTexture`, freezes cleanly on final frame, never loops!
pub fn run_transition_player(direction: TransitionDirection, action: PostTransitionAction) {
    let Some(pack) = load_active_pack() else {
        execute_post_action(action);
        return;
    };

    let (start_img, end_img, clip_path) = match direction {
        TransitionDirection::Forward => (pack.first_frame, pack.last_frame, pack.forward_video),
        TransitionDirection::Reverse => (pack.last_frame, pack.first_frame, pack.reverse_video),
    };

    let app = Application::builder()
        .application_id("tr.com.blazeos.SolarWallpaperTransition")
        .flags(gtk4::gio::ApplicationFlags::NON_UNIQUE)
        .build();

    app.connect_activate(move |app| {
        let win = ApplicationWindow::builder()
            .application(app)
            .title("SolarWallpaper Transition")
            .decorated(false)
            .build();
        win.set_default_size(PLAYER_W, PLAYER_H);
        win.fullscreen();

        let picture = Picture::new();
        picture.set_content_fit(ContentFit::Cover);
        picture.set_hexpand(true);
        picture.set_vexpand(true);
        if let Ok(pb) = gdk_pixbuf::Pixbuf::from_file(&start_img) {
            picture.set_paintable(Some(&gdk::Texture::for_pixbuf(&pb)));
        }
        win.set_child(Some(&picture));
        win.present();

        // Stream decoded RGB24 frames from ffmpeg on a background thread
        let (tx, rx) = async_channel::bounded::<Option<Vec<u8>>>(2);
        let clip_bg = clip_path.clone();
        std::thread::spawn(move || {
            let frame_bytes = (PLAYER_W as usize) * (PLAYER_H as usize) * 3;
            let child = Command::new("/usr/bin/ffmpeg")
                .args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-i",
                    &clip_bg,
                    "-vf",
                    &format!(
                        "scale={}:{}:force_original_aspect_ratio=increase,crop={}:{},fps={}",
                        PLAYER_W, PLAYER_H, PLAYER_W, PLAYER_H, PLAYER_FPS
                    ),
                    "-f",
                    "rawvideo",
                    "-pix_fmt",
                    "rgb24",
                    "-",
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn();

            if let Ok(mut proc) = child {
                if let Some(mut stdout) = proc.stdout.take() {
                    let frame_dur = Duration::from_micros(1_000_000 / (PLAYER_FPS as u64));
                    let mut next_tick = Instant::now();
                    loop {
                        let mut buf = vec![0u8; frame_bytes];
                        if stdout.read_exact(&mut buf).is_err() {
                            break;
                        }
                        let now = Instant::now();
                        if next_tick > now {
                            std::thread::sleep(next_tick - now);
                        }
                        next_tick += frame_dur;
                        if tx.send_blocking(Some(buf)).is_err() {
                            break;
                        }
                    }
                }
                let _ = proc.kill();
                let _ = proc.wait();
            }
            let _ = tx.send_blocking(None);
        });

        let pic_ui = picture.clone();
        let win_ui = win.clone();
        let end_img_ui = end_img.clone();
        glib::MainContext::default().spawn_local(async move {
            let stride = (PLAYER_W as usize) * 3;
            while let Ok(item) = rx.recv().await {
                match item {
                    Some(rgb) => {
                        let bytes = glib::Bytes::from_owned(rgb);
                        let tex = gdk::MemoryTexture::new(
                            PLAYER_W,
                            PLAYER_H,
                            gdk::MemoryFormat::R8g8b8,
                            &bytes,
                            stride,
                        );
                        pic_ui.set_paintable(Some(&tex));
                    }
                    None => break,
                }
            }

            // Lock cleanly onto the crisp final still frame (never loops!)
            if let Ok(pb) = gdk_pixbuf::Pixbuf::from_file(&end_img_ui) {
                pic_ui.set_paintable(Some(&gdk::Texture::for_pixbuf(&pb)));
            }

            if action != PostTransitionAction::None {
                glib::timeout_add_local_once(Duration::from_millis(220), move || {
                    execute_post_action(action);
                    win_ui.close();
                });
            } else {
                // Smooth 240ms fade-out into identical static desktop wallpaper underneath
                let start_fade = Instant::now();
                glib::timeout_add_local(Duration::from_millis(16), move || {
                    let p = (start_fade.elapsed().as_secs_f64() / 0.24).clamp(0.0, 1.0);
                    win_ui.set_opacity(1.0 - p);
                    if p >= 1.0 {
                        win_ui.close();
                        glib::ControlFlow::Break
                    } else {
                        glib::ControlFlow::Continue
                    }
                });
            }
        });
    });

    app.run_with_args::<&str>(&[]);
}

fn execute_post_action(action: PostTransitionAction) {
    match action {
        PostTransitionAction::None => {}
        PostTransitionAction::LogoutToSddm => {
            let _ = Command::new("niri")
                .args(["msg", "action", "quit", "--skip-confirmation"])
                .status();
        }
        PostTransitionAction::Lock => {
            let _ = Command::new("loginctl").arg("lock-session").status();
        }
    }
}

fn spawn_quickshell_bg_surface() -> Option<std::process::Child> {
    if !Path::new(SOLARWALLPAPER_BG_QML).is_dir() {
        return None;
    }
    let qs_bin = find_quickshell_binary();
    let uid = solar_common::current_uid();
    let rt_dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| format!("/run/user/{}", uid));

    let mut cmd = Command::new(&qs_bin);
    let active_engine = SolarConfig::load().shell.engine;
    // On fresh ISO systems, end4-pC's Background.qml natively hides its static wallpaper
    // when swp_current.txt is active (keeping its desktop clock visible on top of Backdrop!).
    // On older dnf-upgrade systems without the QML hook, spawn the WlrLayer.Bottom companion.
    let end4_has_hook = fs::read_to_string("/usr/share/quickshell/end4-pC/modules/ii/background/Background.qml")
        .map(|s| s.contains("solarLoopActive"))
        .unwrap_or(false);
    let need_bottom_layer =
        if active_engine == solar_common::config::ShellEngine::End4Pc && !end4_has_hook {
            "1"
        } else {
            "0"
        };
    // Clean legacy Qt/Caelestia override paths so Fedora 45's native quickshell-fedora loads cleanly
    cmd.env_remove("LD_LIBRARY_PATH")
        .env_remove("QT_PLUGIN_PATH")
        .env_remove("QT_QPA_PLATFORM_PLUGIN_PATH")
        .env_remove("QML2_IMPORT_PATH")
        .env_remove("QML_IMPORT_PATH")
        .env("QT_QPA_PLATFORM", "wayland")
        .env("XDG_RUNTIME_DIR", &rt_dir)
        .env("SOLAR_WP_NEED_BOTTOM_LAYER", need_bottom_layer)
        .args(["--path", SOLARWALLPAPER_BG_QML])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    if let Ok(wd) = std::env::var("WAYLAND_DISPLAY") {
        cmd.env("WAYLAND_DISPLAY", wd);
    } else if let Ok(rd) = fs::read_dir(&rt_dir) {
        if let Some(sock) = rd.flatten().find_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            (n.starts_with("wayland-") && !n.ends_with(".lock")).then_some(n)
        }) {
            cmd.env("WAYLAND_DISPLAY", sock);
        }
    }
    cmd.spawn().ok()
}

/// Runs the continuous live video wallpaper daemon behind all desktop windows
/// via Quickshell `WlrLayer.Background` (`mask: Region {}`) with auto-pause on fullscreen.
pub fn run_loop_daemon() -> Result<()> {
    stop_loop_daemon();

    let rt = solar_common::get_solar_runtime_dir();
    fs::create_dir_all(&rt)?;
    fs::write(loop_daemon_pid_path(), format!("{}\n", std::process::id()))?;

    if let Ok(raw_delay) = std::env::var("SOLAR_WP_START_DELAY_MS") {
        if let Ok(delay_ms) = raw_delay.trim().parse::<u64>() {
            let mut rem = delay_ms.min(5000);
            while rem > 0 {
                let step = rem.min(100);
                std::thread::sleep(Duration::from_millis(step));
                rem -= step;
                if SolarConfig::load().solar_wallpaper.mode != SolarWallpaperMode::Loop {
                    let _ = fs::remove_file(loop_daemon_pid_path());
                    return Ok(());
                }
            }
        }
    }

    if SolarConfig::load().solar_wallpaper.mode != SolarWallpaperMode::Loop {
        let _ = fs::remove_file(loop_daemon_pid_path());
        return Ok(());
    }

    let Some(pack) = load_active_pack() else {
        bail!("No prepared SolarWallpaper video pack found");
    };

    // 3-slot tmpfs ring buffer prevents any overlap between ffmpeg writes and Qt6 async Image reads
    let slots = [
        rt.join("swp_0.jpg"),
        rt.join("swp_1.jpg"),
        rt.join("swp_2.jpg"),
    ];
    let ptr_path = loop_current_pointer_path();
    let ptr_tmp = rt.join("swp_current.txt.tmp");
    let _ = fs::copy(&pack.first_frame, &slots[0]);
    let _ = fs::write(&ptr_tmp, format!("1|{}\n", slots[0].display()));
    let _ = fs::rename(&ptr_tmp, &ptr_path);

    // Spawn native Fedora 45 Quickshell WlrLayer.Background surface
    let mut qs_child = spawn_quickshell_bg_surface();
    if let Some(ref c) = qs_child {
        let _ = fs::write(loop_bg_pid_path(), format!("{}\n", c.id()));
    }

    let paused = Arc::new(AtomicBool::new(false));
    let should_stop = Arc::new(AtomicBool::new(false));
    let paused_bg = paused.clone();
    let stop_bg = should_stop.clone();
    std::thread::spawn(move || loop {
        let cfg = SolarConfig::load().solar_wallpaper;
        if cfg.mode != SolarWallpaperMode::Loop {
            stop_bg.store(true, Ordering::Relaxed);
            break;
        }
        let should_pause = cfg.pause_on_fullscreen && is_fullscreen_or_gamezone();
        paused_bg.store(should_pause, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(1200));
    });

    // Stream crisp Full HD 1920x1080 frames into rotating tmpfs ring buffer at 24 FPS (-q:v 2)
    let frame_dur = Duration::from_micros(1_000_000 / (LOOP_FPS as u64));
    let mut slot_idx: usize = 1;
    let mut frame_seq: u64 = 1;
    let vf_loop = format!(
        "fps={},scale={}:{}:force_original_aspect_ratio=increase,crop={}:{}",
        LOOP_FPS, PLAYER_W, PLAYER_H, PLAYER_W, PLAYER_H
    );

    loop {
        if should_stop.load(Ordering::Relaxed) {
            break;
        }
        // Reap and auto-recover Quickshell surface if it ever exited (zero <defunct> zombies)
        let need_respawn = match qs_child.as_mut() {
            Some(c) => matches!(c.try_wait(), Ok(Some(_))),
            None => true,
        };
        if need_respawn {
            qs_child = spawn_quickshell_bg_surface();
            if let Some(ref c) = qs_child {
                let _ = fs::write(loop_bg_pid_path(), format!("{}\n", c.id()));
            }
        }
        if paused.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(400));
            continue;
        }
        let mut ff = Command::new("/usr/bin/ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-stream_loop",
                "-1",
                "-i",
                &pack.forward_video,
                "-vf",
                &vf_loop,
                "-f",
                "image2pipe",
                "-vcodec",
                "mjpeg",
                "-q:v",
                "2",
                "-",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;

        if let Some(mut stdout) = ff.stdout.take() {
            let mut chunk = [0u8; 65536];
            let mut acc: Vec<u8> = Vec::with_capacity(327680);
            let mut last_emit = Instant::now();

            while let Ok(n) = stdout.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                if paused.load(Ordering::Relaxed) || should_stop.load(Ordering::Relaxed) {
                    let _ = ff.kill();
                    break;
                }
                acc.extend_from_slice(&chunk[..n]);

                // Extract complete JPEG frames bounded by SOI (0xFF 0xD8) .. EOI (0xFF 0xD9)
                while let Some(eoi_pos) = acc.windows(2).position(|w| w == [0xFF, 0xD9]) {
                    let frame_end = eoi_pos + 2;
                    let frame_data = acc[..frame_end].to_vec();
                    acc.drain(..frame_end);

                    if let Some(soi_pos) = frame_data.windows(2).position(|w| w == [0xFF, 0xD8]) {
                        let jpeg = &frame_data[soi_pos..];
                        let target = &slots[slot_idx];
                        slot_idx = (slot_idx + 1) % slots.len();
                        if fs::write(target, jpeg).is_ok() {
                            frame_seq = frame_seq.wrapping_add(1);
                            if fs::write(&ptr_tmp, format!("{}|{}\n", frame_seq, target.display()))
                                .is_ok()
                            {
                                let _ = fs::rename(&ptr_tmp, &ptr_path);
                            }
                        }
                        let elapsed = last_emit.elapsed();
                        if elapsed < frame_dur {
                            std::thread::sleep(frame_dur - elapsed);
                        }
                        last_emit = Instant::now();
                    }
                }
                if acc.len() > 8 * 1024 * 1024 {
                    acc.clear();
                }
            }
        }
        let _ = ff.kill();
        let _ = ff.wait();
        if should_stop.load(Ordering::Relaxed)
            || SolarConfig::load().solar_wallpaper.mode != SolarWallpaperMode::Loop
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }

    if let Some(ref mut c) = qs_child {
        let _ = c.kill();
        let _ = c.wait();
    }
    stop_loop_daemon();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solar_wallpaper_config_defaults_to_static_and_roundtrips() {
        let cfg = SolarConfig::default();
        assert_eq!(cfg.solar_wallpaper.mode, SolarWallpaperMode::Static);
        assert!(cfg.solar_wallpaper.pause_on_fullscreen);
        assert!(cfg.solar_wallpaper.sync_sddm_first_frame);

        let toml_str = r#"
[solar_wallpaper]
mode = "transition"
video_path = "/usr/share/backgrounds/blazeos/solarwallpapers/solar_eclipse.webm"
pause_on_fullscreen = true
"#;
        let parsed: SolarConfig = toml::from_str(toml_str).unwrap();
        assert_eq!(parsed.solar_wallpaper.mode, SolarWallpaperMode::Transition);
        assert!(parsed.solar_wallpaper.video_path.ends_with("solar_eclipse.webm"));
    }

    #[test]
    fn video_path_filter_accepts_video_formats_and_rejects_images() {
        let td = tempfile::tempdir().unwrap();
        let mp4 = td.path().join("clip.mp4");
        let webm = td.path().join("clip.webm");
        let jpg = td.path().join("still.jpg");
        fs::write(&mp4, b"dummy").unwrap();
        fs::write(&webm, b"dummy").unwrap();
        fs::write(&jpg, b"dummy").unwrap();

        assert!(is_supported_video_path(&mp4));
        assert!(is_supported_video_path(&webm));
        assert!(!is_supported_video_path(&jpg));
        assert!(!is_supported_video_path(&td.path().join("missing.mp4")));
    }

    #[test]
    fn cache_key_is_stable_and_unique() {
        let td = tempfile::tempdir().unwrap();
        let a = td.path().join("a.webm");
        let b = td.path().join("b.webm");
        fs::write(&a, b"video-a").unwrap();
        fs::write(&b, b"video-b").unwrap();

        assert_eq!(pack_cache_key(&a), pack_cache_key(&a));
        assert_ne!(pack_cache_key(&a), pack_cache_key(&b));
    }
}
