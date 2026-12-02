// ==============================================================================
// Blaze Magic Pointer (Circle to Search) — Pure-Rust Linux evdev Pointer-Shake
// Detector, Smart Game / Fullscreen / Mouse-Grab Guard & Event-Driven Game Notice
// Zero external crates, zero idle CPU (blocking poll(2) + Niri event-stream),
// strict pointer-only filtering (keyboards are explicitly excluded via EVIOCGBIT).
// ==============================================================================

use solar_common::config::SolarConfig;
use solar_common::i18n::ui_lang;
use std::collections::{HashSet, VecDeque};
use std::ffi::CString;
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::io::RawFd;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

// Linux input event constants (<linux/input.h>)
const EV_SYN: u16 = 0x00;
const EV_KEY: u16 = 0x01;
const EV_REL: u16 = 0x02;
const EV_ABS: u16 = 0x03;

const REL_X: u16 = 0x00;
const REL_Y: u16 = 0x01;
const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_MT_POSITION_X: u16 = 0x35;
const ABS_MT_POSITION_Y: u16 = 0x36;

// Mouse buttons (suppressing shake while holding any mouse button prevents aiming/dragging/orbit false triggers!)
const BTN_LEFT: u16 = 0x110;
const BTN_RIGHT: u16 = 0x111;
const BTN_MIDDLE: u16 = 0x112;
const BTN_SIDE: u16 = 0x113;
const BTN_EXTRA: u16 = 0x114;
const BTN_TOUCH: u16 = 0x14a;

const KEY_A: usize = 30;
const KEY_Z: usize = 44;

// EVIOCGBIT(ev, len) = _IOC(_IOC_READ, 'E', 0x20 + ev, len)
const fn eviocgbit(ev: u32, len: usize) -> libc::c_ulong {
    let dir: u32 = 2; // _IOC_READ
    let ty: u32 = b'E' as u32;
    let nr: u32 = 0x20 + ev;
    ((dir << 30) | ((len as u32) << 16) | (ty << 8) | nr) as libc::c_ulong
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct LinuxInputEvent {
    tv_sec: libc::c_long,
    tv_usec: libc::c_long,
    type_: u16,
    code: u16,
    value: i32,
}

#[derive(Debug, Clone, Copy)]
struct MotionSample {
    t_ms: u64,
    dx: f64,
    dy: f64,
}

#[derive(Debug, Clone)]
pub struct ShakeThresholds {
    pub window_ms: u64,
    pub min_reversals: usize,
    pub min_swing_px: f64,
    pub min_total_travel_px: f64,
    pub cooldown_ms: u64,
}

impl ShakeThresholds {
    /// Calibrates shake thresholds from user sensitivity `1` (relaxed) .. `5` (sensitive).
    pub fn from_sensitivity(sensitivity: u8) -> Self {
        match sensitivity.clamp(1, 5) {
            1 => Self {
                window_ms: 480,
                min_reversals: 5,
                min_swing_px: 52.0,
                min_total_travel_px: 310.0,
                cooldown_ms: 2800,
            },
            2 => Self {
                window_ms: 480,
                min_reversals: 4,
                min_swing_px: 42.0,
                min_total_travel_px: 235.0,
                cooldown_ms: 2600,
            },
            3 => Self {
                window_ms: 490,
                min_reversals: 4,
                min_swing_px: 34.0,
                min_total_travel_px: 185.0,
                cooldown_ms: 2500,
            },
            4 => Self {
                window_ms: 540,
                min_reversals: 3,
                min_swing_px: 26.0,
                min_total_travel_px: 135.0,
                cooldown_ms: 2200,
            },
            _ => Self {
                window_ms: 580,
                min_reversals: 3,
                min_swing_px: 20.0,
                min_total_travel_px: 100.0,
                cooldown_ms: 2000,
            },
        }
    }
}

/// Pure, deterministic pointer-shake gesture recognizer optimized to reject
/// FPS 3D camera panning, diagonal sweeping, and mouse-button aiming/dragging.
#[derive(Debug, Clone)]
pub struct ShakeDetector {
    thresholds: ShakeThresholds,
    samples: VecDeque<MotionSample>,
    last_trigger_ms: Option<u64>,
    buttons_held_mask: u8,
    suppress_until_ms: u64,
}

impl ShakeDetector {
    pub fn new(sensitivity: u8) -> Self {
        Self {
            thresholds: ShakeThresholds::from_sensitivity(sensitivity),
            samples: VecDeque::with_capacity(256),
            last_trigger_ms: None,
            buttons_held_mask: 0,
            suppress_until_ms: 0,
        }
    }

    pub fn set_sensitivity(&mut self, sensitivity: u8) {
        self.thresholds = ShakeThresholds::from_sensitivity(sensitivity);
    }

    pub fn reset(&mut self) {
        self.samples.clear();
    }

    /// Tracks mouse button press/release (`BTN_LEFT`..`BTN_EXTRA`). Holding any mouse button
    /// (aiming, shooting, dragging, 3D viewport orbit, text selection) suppresses shake detection.
    pub fn set_button_state(&mut self, button_bit: u8, pressed: bool, t_ms: u64) {
        if pressed {
            self.buttons_held_mask |= button_bit;
            self.samples.clear();
        } else {
            self.buttons_held_mask &= !button_bit;
            self.samples.clear();
            // 350ms grace window after release prevents post-drag snap-back false triggers
            self.suppress_until_ms = t_ms.saturating_add(350);
        }
    }

    /// Feeds one pointer delta `(dx, dy)` at monotonic millisecond timestamp `t_ms`.
    /// Returns `true` when a deliberate rapid back-and-forth pointer shake is detected.
    pub fn push_delta(&mut self, dx: f64, dy: f64, t_ms: u64) -> bool {
        if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
            return false;
        }

        if self.buttons_held_mask != 0 || t_ms < self.suppress_until_ms {
            self.samples.clear();
            return false;
        }

        if let Some(last) = self.last_trigger_ms {
            if t_ms.saturating_sub(last) < self.thresholds.cooldown_ms {
                return false;
            }
        }

        self.samples.push_back(MotionSample { t_ms, dx, dy });
        let cutoff = t_ms.saturating_sub(self.thresholds.window_ms);
        while let Some(front) = self.samples.front() {
            if front.t_ms < cutoff {
                self.samples.pop_front();
            } else {
                break;
            }
        }

        let (sum_abs_x, sum_abs_y) = self
            .samples
            .iter()
            .fold((0.0_f64, 0.0_f64), |(ax, ay), s| {
                (ax + s.dx.abs(), ay + s.dy.abs())
            });

        // Pick dominant axis (horizontal shake is most common; vertical shake also supported)
        let use_x = sum_abs_x >= sum_abs_y;
        let (major_travel, minor_travel) = if use_x {
            (sum_abs_x, sum_abs_y)
        } else {
            (sum_abs_y, sum_abs_x)
        };
        if major_travel < self.thresholds.min_total_travel_px {
            return false;
        }

        // Dominant-axis purity check: deliberate shakes oscillate cleanly on one axis,
        // whereas 3D game camera look / circular scrubbing moves strongly on BOTH axes.
        if minor_travel > major_travel * 0.62 {
            return false;
        }

        // Count clean direction reversals whose half-swing exceeds `min_swing_px`
        let mut reversals: usize = 0;
        let mut committed_dir: i8 = 0;
        let mut swing_accum: f64 = 0.0;

        for s in &self.samples {
            let v = if use_x { s.dx } else { s.dy };
            if v == 0.0 {
                continue;
            }
            let dir: i8 = if v > 0.0 { 1 } else { -1 };
            if committed_dir == 0 {
                swing_accum += v;
                if swing_accum.abs() >= self.thresholds.min_swing_px {
                    committed_dir = if swing_accum > 0.0 { 1 } else { -1 };
                    swing_accum = 0.0;
                }
            } else if dir == committed_dir {
                // Continuing in current direction resets pending opposite swing
                swing_accum = 0.0;
            } else {
                swing_accum += v;
                if swing_accum.abs() >= self.thresholds.min_swing_px {
                    reversals += 1;
                    committed_dir = -committed_dir;
                    swing_accum = 0.0;
                }
            }
        }

        if reversals >= self.thresholds.min_reversals {
            self.last_trigger_ms = Some(t_ms);
            self.samples.clear();
            return true;
        }

        false
    }
}

fn bit_is_set(bytes: &[u8], bit: usize) -> bool {
    let idx = bit / 8;
    idx < bytes.len() && (bytes[idx] & (1u8 << (bit % 8))) != 0
}

/// Pure helper evaluating `evdev` capability bitmasks so keyboard devices are strictly rejected.
pub fn is_pointer_capability_mask(
    ev_bits: &[u8],
    rel_bits: &[u8],
    abs_bits: &[u8],
    key_bits: &[u8],
) -> bool {
    let has_rel_xy = bit_is_set(ev_bits, EV_REL as usize)
        && bit_is_set(rel_bits, REL_X as usize)
        && bit_is_set(rel_bits, REL_Y as usize);
    let has_abs_xy = bit_is_set(ev_bits, EV_ABS as usize)
        && ((bit_is_set(abs_bits, ABS_X as usize) && bit_is_set(abs_bits, ABS_Y as usize))
            || (bit_is_set(abs_bits, ABS_MT_POSITION_X as usize)
                && bit_is_set(abs_bits, ABS_MT_POSITION_Y as usize)));

    if !has_rel_xy && !has_abs_xy {
        return false;
    }

    // Explicitly refuse any device exposing alphabetic keyboard keys (KEY_A..KEY_Z)
    if bit_is_set(ev_bits, EV_KEY as usize) {
        let alpha_count = (KEY_A..=KEY_Z)
            .filter(|&k| bit_is_set(key_bits, k))
            .count();
        if alpha_count >= 10 {
            return false;
        }
    }

    true
}

fn fd_is_pointer_only(fd: RawFd) -> bool {
    let mut ev_bits = [0u8; 4];
    let mut rel_bits = [0u8; 4];
    let mut abs_bits = [0u8; 16];
    let mut key_bits = [0u8; 96];

    unsafe {
        if libc::ioctl(fd, eviocgbit(0, ev_bits.len()), ev_bits.as_mut_ptr()) < 0 {
            return false;
        }
        let _ = libc::ioctl(
            fd,
            eviocgbit(EV_REL as u32, rel_bits.len()),
            rel_bits.as_mut_ptr(),
        );
        let _ = libc::ioctl(
            fd,
            eviocgbit(EV_ABS as u32, abs_bits.len()),
            abs_bits.as_mut_ptr(),
        );
        let _ = libc::ioctl(
            fd,
            eviocgbit(EV_KEY as u32, key_bits.len()),
            key_bits.as_mut_ptr(),
        );
    }

    is_pointer_capability_mask(&ev_bits, &rel_bits, &abs_bits, &key_bits)
}

struct OpenPointerDevice {
    fd: RawFd,
    _path: PathBuf,
    last_abs_x: Option<i32>,
    last_abs_y: Option<i32>,
    pending_dx: f64,
    pending_dy: f64,
}

impl Drop for OpenPointerDevice {
    fn drop(&mut self) {
        unsafe {
            libc::close(self.fd);
        }
    }
}

fn open_pointer_devices() -> Vec<OpenPointerDevice> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir("/dev/input") else {
        return out;
    };

    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if !name_str.starts_with("event") {
            continue;
        }
        let path = entry.path();
        let Ok(cpath) = CString::new(path.to_string_lossy().as_bytes()) else {
            continue;
        };
        let fd = unsafe {
            libc::open(
                cpath.as_ptr(),
                libc::O_RDONLY | libc::O_NONBLOCK | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            continue;
        }
        if fd_is_pointer_only(fd) {
            out.push(OpenPointerDevice {
                fd,
                _path: path,
                last_abs_x: None,
                last_abs_y: None,
                pending_dx: 0.0,
                pending_dy: 0.0,
            });
        } else {
            unsafe {
                libc::close(fd);
            }
        }
    }
    out
}

pub fn magic_pointer_overlay_lock_path() -> PathBuf {
    solar_common::get_solar_runtime_dir().join("magic-pointer.lock")
}

pub fn magic_pointer_daemon_pid_path() -> PathBuf {
    solar_common::get_solar_runtime_dir().join("magic-pointer-daemon.pid")
}

/// Cleanly terminates any running `magic-pointer-daemon` instance (0% background CPU).
pub fn stop_magic_pointer_daemon() {
    let pid_file = magic_pointer_daemon_pid_path();
    if let Ok(raw) = fs::read_to_string(&pid_file) {
        if let Ok(pid) = raw.trim().parse::<i32>() {
            if pid > 1 && pid != std::process::id() as i32 {
                unsafe {
                    libc::kill(pid, libc::SIGTERM);
                }
            }
        }
    }
    let _ = fs::remove_file(&pid_file);
}

/// Reconciles `magic-pointer-daemon` with the current `SolarConfig::magic_pointer` toggles.
pub fn sync_magic_pointer_daemon_state() {
    let cfg = SolarConfig::load().magic_pointer;
    if !cfg.enabled || (!cfg.shake_trigger_enabled && !cfg.notify_on_game_launch) {
        stop_magic_pointer_daemon();
        return;
    }

    // Spawn detached daemon if not already alive
    let pid_file = magic_pointer_daemon_pid_path();
    if let Ok(raw) = fs::read_to_string(&pid_file) {
        if let Ok(pid) = raw.trim().parse::<u32>() {
            if Path::new(&format!("/proc/{pid}")).exists() {
                return;
            }
        }
    }
    let bin = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("/usr/bin/solar-shell"));
    let mut cmd = Command::new(bin);
    cmd.arg("magic-pointer-daemon")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            libc::signal(libc::SIGHUP, libc::SIG_IGN);
            Ok(())
        });
    }
    let _ = cmd.spawn();
}

// ==============================================================================
// Real Niri Fullscreen, Game & Mouse-Grab Classifier
// (Note: niri_ipc::Window has no `is_fullscreen` JSON field — true fullscreen &
// borderless fullscreen are detected by comparing window/tile geometry against
// the focused output's logical dimensions, combined with app_id + /proc signals.)
// ==============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveGameContext {
    pub display_name: String,
    pub session_key: String,
    pub is_game_or_grab: bool,
    pub is_fullscreen: bool,
}

/// Pure classifier for app_id, window title, process cmdline/exe, and process environment.
/// Identifies native Linux games, Steam/Proton/Wine/DXVK/VKD3D titles (even windowed!),
/// emulators, Gamescope, VMs, and 3D mouse-capturing applications.
pub fn classify_game_or_grab_signals(
    app_id: &str,
    title: &str,
    cmdline_lower: &str,
    environ_str: &str,
) -> bool {
    let app = app_id.trim().to_ascii_lowercase();
    let ttl = title.trim().to_ascii_lowercase();

    // Never classify SolarUI's own desktop tools or browsers/terminals as games
    if matches!(
        app.as_str(),
        "solar-settings"
            | "tr.com.blazeos.magicpointer"
            | "kitty"
            | "org.gnome.ptyxis"
            | "alacritty"
            | "org.gnome.nautilus"
            | "firefox"
            | "google-chrome"
            | "chromium"
    ) {
        return false;
    }

    const APP_ID_PREFIXES: &[&str] = &[
        "steam_app_",
        "gamescope",
        "lutris",
        "heroic",
        "bottles",
        "retroarch",
        "pcsx2",
        "rpcs3",
        "dolphin-emu",
        "yuzu",
        "ryujinx",
        "citra",
        "ppsspp",
        "minecraft",
        "org.prismlauncher",
        "net.lutris",
        "com.heroicgameslauncher",
        "sober",
        "vinegar",
        "virtualbox",
        "virt-manager",
        "remote-viewer",
        "qemu",
        "looking-glass",
        "moonlight",
        "parsec",
        "blender",
        "godot",
        "unity",
        "unreal",
        "wine",
    ];
    const APP_ID_EXACT: &[&str] = &[
        "cs2",
        "dota2",
        "hl2_linux",
        "factorio",
        "terraria",
        "stardewvalley",
        "xwaylandvideobridge",
        "gtaiv.exe",
        "playgtaiv.exe",
    ];

    if app.ends_with(".exe")
        || APP_ID_EXACT.iter().any(|&e| app == e)
        || APP_ID_PREFIXES.iter().any(|&p| app.starts_with(p))
    {
        return true;
    }

    const CMDLINE_MARKERS: &[&str] = &[
        ".exe",
        "wine64-preloader",
        "wine-preloader",
        "wineserver",
        "/proton",
        "steamapps/common",
        "steam-launch-wrapper",
        "pressure-vessel",
        "gamescope",
        "gamemoderun",
        "mangohud",
        "dxvk",
        "vkd3d",
        "retroarch",
        "rpcs3",
        "pcsx2",
        "dolphin-emu",
        "lwjgl",
        "minecraft",
        "qemu-system-",
        "remote-viewer",
        "looking-glass-client",
    ];
    if CMDLINE_MARKERS.iter().any(|&m| cmdline_lower.contains(m)) {
        return true;
    }

    const ENV_MARKERS: &[&str] = &[
        "SteamAppId=",
        "SteamGameId=",
        "WINEPREFIX=",
        "PROTON_",
        "DXVK_",
        "VKD3D_",
        "LUTRIS_GAME_UUID=",
        "GAMEMODERUN=",
        "SDL_VIDEO_RELATIVE_MOUSE_MODE=1",
    ];
    if ENV_MARKERS.iter().any(|&m| environ_str.contains(m)) {
        return true;
    }

    // Fallback title check for Wine/Proton/XWayland windows whose app_id is empty/generic
    if (app.is_empty() || app == "xwayland" || app.contains("wine"))
        && (ttl.contains("grand theft auto")
            || ttl.contains("gta ")
            || ttl.contains("counter-strike")
            || ttl.contains("cyberpunk")
            || ttl.contains("elden ring")
            || ttl.contains("minecraft"))
    {
        return true;
    }

    false
}

/// Checks if a Niri window covers the entire focused output (true fullscreen or borderless fullscreen).
pub fn window_geometry_is_fullscreen(
    tile_w: f64,
    tile_h: f64,
    win_w: f64,
    win_h: f64,
    out_w: f64,
    out_h: f64,
) -> bool {
    if out_w < 320.0 || out_h < 240.0 {
        return false;
    }
    let tile_full = tile_w >= out_w - 4.0 && tile_h >= out_h - 4.0;
    let win_full = win_w >= out_w - 4.0 && win_h >= out_h - 4.0;
    tile_full || win_full
}

fn read_proc_tree_signals(pid: i32) -> (String, String) {
    let mut cmd_all = String::new();
    let mut env_all = String::new();
    let mut cur = pid;
    for _ in 0..4 {
        if cur <= 1 {
            break;
        }
        let base = format!("/proc/{cur}");
        if let Ok(bytes) = fs::read(format!("{base}/cmdline")) {
            let s = String::from_utf8_lossy(&bytes).replace('\0', " ");
            cmd_all.push_str(&s.to_ascii_lowercase());
            cmd_all.push(' ');
        }
        if let Ok(exe) = fs::read_link(format!("{base}/exe")) {
            cmd_all.push_str(&exe.to_string_lossy().to_ascii_lowercase());
            cmd_all.push(' ');
        }
        if let Ok(bytes) = fs::read(format!("{base}/environ")) {
            let s = String::from_utf8_lossy(&bytes).replace('\0', "\n");
            env_all.push_str(&s);
            env_all.push('\n');
        }
        // Walk up to parent PID via /proc/<pid>/stat
        let next_ppid = fs::read_to_string(format!("{base}/stat"))
            .ok()
            .and_then(|st| {
                let rparen = st.rfind(')')?;
                let fields: Vec<&str> = st[rparen + 1..].split_whitespace().collect();
                // field[0] = state, field[1] = ppid
                fields.get(1)?.parse::<i32>().ok()
            })
            .unwrap_or(0);
        if next_ppid <= 1 || next_ppid == cur {
            break;
        }
        cur = next_ppid;
    }
    (cmd_all, env_all)
}

fn query_niri_json(subcmd: &str) -> Option<serde_json::Value> {
    let out = Command::new("niri")
        .args(["msg", "--json", subcmd])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    serde_json::from_slice(&out.stdout).ok()
}

fn is_feral_gamemode_active() -> bool {
    if let Ok(out) = Command::new("gamemoded")
        .arg("-s")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).to_ascii_lowercase();
            if s.contains("is active") {
                return true;
            }
        }
    }
    false
}

/// Inspects the currently focused Niri window, output geometry, GameZone lock, and process tree.
/// Returns `Some(ActiveGameContext)` when a fullscreen window, game, or mouse-capturing app is active.
pub fn detect_active_game_or_fullscreen() -> Option<ActiveGameContext> {
    let runtime = solar_common::get_solar_runtime_dir();
    if runtime.join("gamezone-active.lock").exists() {
        return Some(ActiveGameContext {
            display_name: "Blaze GameZone".to_string(),
            session_key: "gamezone".to_string(),
            is_game_or_grab: true,
            is_fullscreen: true,
        });
    }

    let win = query_niri_json("focused-window")?;
    if win.is_null() {
        return None;
    }

    let app_id = win
        .get("app_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let title = win
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let pid = win.get("pid").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    let win_id = win.get("id").and_then(|v| v.as_u64()).unwrap_or(0);

    // 1. Check real fullscreen / borderless-fullscreen against focused-output logical dimensions
    let mut is_fullscreen = win
        .get("is_fullscreen")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !is_fullscreen {
        if let Some(out_json) = query_niri_json("focused-output") {
            let out_w = out_json
                .pointer("/logical/width")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let out_h = out_json
                .pointer("/logical/height")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let tile_w = win
                .pointer("/layout/tile_size/0")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let tile_h = win
                .pointer("/layout/tile_size/1")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let win_w = win
                .pointer("/layout/window_size/0")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let win_h = win
                .pointer("/layout/window_size/1")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            is_fullscreen = window_geometry_is_fullscreen(tile_w, tile_h, win_w, win_h, out_w, out_h);
        }
    }

    // 2. Check Wine/Proton/Steam/Emulator/VM/3D mouse-grab signals via app_id + /proc tree
    let (cmd_lower, env_str) = if pid > 1 {
        read_proc_tree_signals(pid)
    } else {
        (String::new(), String::new())
    };
    let is_game_or_grab = classify_game_or_grab_signals(&app_id, &title, &cmd_lower, &env_str)
        || is_feral_gamemode_active();

    if !is_fullscreen && !is_game_or_grab {
        return None;
    }

    let display_name = if !title.trim().is_empty() {
        title.trim().chars().take(48).collect()
    } else if !app_id.trim().is_empty() {
        app_id.trim().to_string()
    } else {
        "Fullscreen / Game".to_string()
    };
    let session_key = if pid > 1 {
        format!("pid:{pid}:{app_id}")
    } else {
        format!("win:{win_id}:{app_id}")
    };

    Some(ActiveGameContext {
        display_name,
        session_key,
        is_game_or_grab,
        is_fullscreen,
    })
}

/// Shared helper used by both Magic Pointer and SolarWallpaper to pause during games/fullscreen.
pub fn is_fullscreen_or_game_active() -> bool {
    detect_active_game_or_fullscreen().is_some()
}

/// Sends a non-focus-stealing desktop notification when entering a game, informing the user
/// of Circle to Search status and offering 1-click access to SolarUI Settings or instant Disable.
pub fn send_game_entry_notification(game_name: &str, cfg: &SolarConfig) {
    let is_tr = ui_lang().is_tr();
    let sc_disp = crate::magic_pointer_shortcut::display_shortcut_label(
        &cfg.magic_pointer.shortcut,
        is_tr,
    );

    let (summary, body) = if cfg.magic_pointer.ignore_fullscreen {
        if is_tr {
            (
                "Circle to Search oyun modunda duraklatıldı".to_string(),
                format!(
                    "Oyun algılandı ({game_name}). Fare sallama tetiği oyun boyunca otomatik duraklatıldı. Ayarları veya kısayolu ({sc_disp}) değiştirmek için SolarUI Ayarları'na gidin."
                ),
            )
        } else {
            (
                "Circle to Search paused for gaming".to_string(),
                format!(
                    "Game detected ({game_name}). Pointer shake is paused automatically while playing. Open SolarUI Settings to adjust options or shortcut ({sc_disp})."
                ),
            )
        }
    } else if is_tr {
        (
            "Circle to Search aktif".to_string(),
            format!(
                "Oyun esnasında kapatmak isterseniz SolarUI Ayarları -> Circle to Search bölümüne gidin ({game_name} · Kısayol: {sc_disp})."
            ),
        )
    } else {
        (
            "Circle to Search is active".to_string(),
            format!(
                "To disable Circle to Search during gameplay, open SolarUI Settings -> Circle to Search ({game_name} · Shortcut: {sc_disp})."
            ),
        )
    };

    let act_settings = if is_tr {
        "settings=SolarUI Ayarlarına Git"
    } else {
        "settings=Open SolarUI Settings"
    };
    let act_disable = if is_tr {
        "disable=Şimdi Kapat"
    } else {
        "disable=Disable Now"
    };

    std::thread::spawn(move || {
        let out = Command::new("notify-send")
            .args([
                "--app-name=Circle to Search",
                "--icon=solar-settings",
                "--expire-time=9000",
                "--wait",
                "--action",
                act_settings,
                "--action",
                act_disable,
                &summary,
                &body,
            ])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output();

        if let Ok(o) = out {
            let choice = String::from_utf8_lossy(&o.stdout).trim().to_string();
            let bin = std::env::current_exe()
                .unwrap_or_else(|_| PathBuf::from("/usr/bin/solar-shell"));
            match choice.as_str() {
                "settings" => {
                    let _ = Command::new(bin)
                        .args(["settings", "--tab", "magic-pointer"])
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn();
                }
                "disable" => {
                    let mut c = SolarConfig::load();
                    c.magic_pointer.enabled = false;
                    let _ = c.save();
                    stop_magic_pointer_daemon();
                }
                _ => {}
            }
        }
    });
}

fn spawn_niri_game_watcher(game_or_fs_flag: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let mut notified_sessions: HashSet<String> = HashSet::new();
        loop {
            let mut child = match Command::new("niri")
                .args(["msg", "--json", "event-stream"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
            {
                Ok(c) => c,
                Err(_) => {
                    std::thread::sleep(Duration::from_secs(5));
                    continue;
                }
            };

            if let Some(stdout) = child.stdout.take() {
                let reader = BufReader::new(stdout);
                for line in reader.lines().map_while(Result::ok) {
                    if !(line.contains("WindowFocusChanged")
                        || line.contains("WindowOpenedOrChanged")
                        || line.contains("WindowsChanged")
                        || line.contains("WorkspaceActivated"))
                    {
                        continue;
                    }
                    if let Some(ctx) = detect_active_game_or_fullscreen() {
                        game_or_fs_flag.store(true, Ordering::Relaxed);
                        if ctx.is_game_or_grab && notified_sessions.insert(ctx.session_key.clone()) {
                            let cfg = SolarConfig::load();
                            if cfg.magic_pointer.enabled && cfg.magic_pointer.notify_on_game_launch {
                                send_game_entry_notification(&ctx.display_name, &cfg);
                            }
                        }
                    } else {
                        game_or_fs_flag.store(false, Ordering::Relaxed);
                    }
                }
            }
            let _ = child.wait();
            std::thread::sleep(Duration::from_secs(3));
        }
    });
}

fn trigger_magic_pointer_overlay() {
    let lock = magic_pointer_overlay_lock_path();
    if lock.exists() {
        // Check if PID inside lock is still alive
        if let Ok(raw) = fs::read_to_string(&lock) {
            if let Ok(pid) = raw.trim().parse::<u32>() {
                if Path::new(&format!("/proc/{}", pid)).exists() {
                    return;
                }
            }
        }
    }

    let bin = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("/usr/bin/solar-shell"));
    if let Ok(mut child) = Command::new(bin)
        .arg("magic-pointer")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

/// Runs the lightweight blocking-`poll(2)` pointer-shake daemon (0.0% idle CPU)
/// paired with the zero-idle-CPU Niri `event-stream` game & fullscreen watcher.
pub fn run_magic_pointer_daemon() -> anyhow::Result<()> {
    let runtime_dir = solar_common::get_solar_runtime_dir();
    let _ = fs::create_dir_all(&runtime_dir);
    let pid_file = magic_pointer_daemon_pid_path();

    // Prevent duplicate daemon instances
    if let Ok(existing) = fs::read_to_string(&pid_file) {
        if let Ok(pid) = existing.trim().parse::<u32>() {
            if pid != std::process::id() && Path::new(&format!("/proc/{}", pid)).exists() {
                return Ok(());
            }
        }
    }
    let _ = fs::write(&pid_file, format!("{}\n", std::process::id()));

    let game_or_fs_flag = Arc::new(AtomicBool::new(is_fullscreen_or_game_active()));
    spawn_niri_game_watcher(game_or_fs_flag.clone());

    let started = Instant::now();
    let mut cfg = SolarConfig::load();
    let mut detector = ShakeDetector::new(cfg.magic_pointer.shake_sensitivity);
    let mut last_cfg_reload = Instant::now();
    let mut last_device_scan = Instant::now();
    let mut devices = open_pointer_devices();

    loop {
        if !cfg.magic_pointer.enabled
            || (!cfg.magic_pointer.shake_trigger_enabled && !cfg.magic_pointer.notify_on_game_launch)
        {
            let _ = fs::remove_file(&pid_file);
            return Ok(());
        }

        if devices.is_empty() {
            std::thread::sleep(Duration::from_secs(3));
            cfg = SolarConfig::load();
            devices = open_pointer_devices();
            last_device_scan = Instant::now();
            continue;
        }

        let mut pollfds: Vec<libc::pollfd> = devices
            .iter()
            .map(|d| libc::pollfd {
                fd: d.fd,
                events: libc::POLLIN,
                revents: 0,
            })
            .collect();

        // Block cleanly in kernel with 10s wakeup for hotplug / config refresh
        let ready =
            unsafe { libc::poll(pollfds.as_mut_ptr(), pollfds.len() as libc::nfds_t, 10_000) };
        if ready < 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }

        if last_cfg_reload.elapsed() >= Duration::from_secs(3) {
            cfg = SolarConfig::load();
            detector.set_sensitivity(cfg.magic_pointer.shake_sensitivity);
            last_cfg_reload = Instant::now();
        }

        let mut need_rescan = last_device_scan.elapsed() >= Duration::from_secs(30);
        let mut fired = false;

        if ready > 0 {
            let ev_size = std::mem::size_of::<LinuxInputEvent>();
            let mut buf = [LinuxInputEvent::default(); 64];

            for (idx, pfd) in pollfds.iter().enumerate() {
                if (pfd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL)) != 0 {
                    need_rescan = true;
                    continue;
                }
                if (pfd.revents & libc::POLLIN) == 0 {
                    continue;
                }
                let dev = &mut devices[idx];
                loop {
                    let n = unsafe {
                        libc::read(
                            dev.fd,
                            buf.as_mut_ptr() as *mut libc::c_void,
                            buf.len() * ev_size,
                        )
                    };
                    if n <= 0 {
                        break;
                    }
                    let count = (n as usize) / ev_size;
                    for ev in &buf[..count] {
                        match ev.type_ {
                            EV_REL => match ev.code {
                                REL_X => dev.pending_dx += ev.value as f64,
                                REL_Y => dev.pending_dy += ev.value as f64,
                                _ => {}
                            },
                            EV_ABS => match ev.code {
                                ABS_X | ABS_MT_POSITION_X => {
                                    if let Some(prev) = dev.last_abs_x {
                                        let delta = (ev.value - prev) as f64;
                                        if delta.abs() < 4000.0 {
                                            dev.pending_dx += delta * 0.08;
                                        }
                                    }
                                    dev.last_abs_x = Some(ev.value);
                                }
                                ABS_Y | ABS_MT_POSITION_Y => {
                                    if let Some(prev) = dev.last_abs_y {
                                        let delta = (ev.value - prev) as f64;
                                        if delta.abs() < 4000.0 {
                                            dev.pending_dy += delta * 0.08;
                                        }
                                    }
                                    dev.last_abs_y = Some(ev.value);
                                }
                                _ => {}
                            },
                            EV_KEY => match ev.code {
                                BTN_TOUCH if ev.value == 0 => {
                                    dev.last_abs_x = None;
                                    dev.last_abs_y = None;
                                }
                                BTN_LEFT => detector.set_button_state(
                                    1 << 0,
                                    ev.value != 0,
                                    started.elapsed().as_millis() as u64,
                                ),
                                BTN_RIGHT => detector.set_button_state(
                                    1 << 1,
                                    ev.value != 0,
                                    started.elapsed().as_millis() as u64,
                                ),
                                BTN_MIDDLE => detector.set_button_state(
                                    1 << 2,
                                    ev.value != 0,
                                    started.elapsed().as_millis() as u64,
                                ),
                                BTN_SIDE => detector.set_button_state(
                                    1 << 3,
                                    ev.value != 0,
                                    started.elapsed().as_millis() as u64,
                                ),
                                BTN_EXTRA => detector.set_button_state(
                                    1 << 4,
                                    ev.value != 0,
                                    started.elapsed().as_millis() as u64,
                                ),
                                _ => {}
                            },
                            EV_SYN => {
                                if dev.pending_dx != 0.0 || dev.pending_dy != 0.0 {
                                    let t_ms = started.elapsed().as_millis() as u64;
                                    if detector.push_delta(dev.pending_dx, dev.pending_dy, t_ms) {
                                        fired = true;
                                    }
                                    dev.pending_dx = 0.0;
                                    dev.pending_dy = 0.0;
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }

        if fired {
            cfg = SolarConfig::load();
            if cfg.magic_pointer.enabled && cfg.magic_pointer.shake_trigger_enabled {
                let blocked_by_game_or_fs = cfg.magic_pointer.ignore_fullscreen
                    && (game_or_fs_flag.load(Ordering::Relaxed) || is_fullscreen_or_game_active());
                if !blocked_by_game_or_fs {
                    trigger_magic_pointer_overlay();
                }
            }
        }

        if need_rescan {
            devices = open_pointer_devices();
            last_device_scan = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizontal_shake_triggers_magic_pointer() {
        let mut det = ShakeDetector::new(3);
        let sequence = [
            (0, 48.0, 2.0),
            (60, -52.0, -3.0),
            (120, 50.0, 1.0),
            (180, -48.0, -1.0),
            (240, 55.0, 2.0),
            (300, -50.0, 0.0),
        ];
        let triggered = sequence.iter().any(|&(t, dx, dy)| det.push_delta(dx, dy, t));
        assert!(triggered, "Rapid horizontal back-and-forth shake must trigger");
    }

    #[test]
    fn vertical_shake_also_triggers_magic_pointer() {
        let mut det = ShakeDetector::new(3);
        let sequence = [
            (10, 1.0, 48.0),
            (70, -1.0, -50.0),
            (130, 2.0, 52.0),
            (190, -2.0, -50.0),
            (250, 1.0, 48.0),
        ];
        let triggered = sequence.iter().any(|&(t, dx, dy)| det.push_delta(dx, dy, t));
        assert!(triggered, "Rapid vertical back-and-forth shake must trigger");
    }

    #[test]
    fn mouse_button_hold_and_diagonal_3d_panning_suppress_trigger() {
        let mut det = ShakeDetector::new(4);
        // Holding right-click (aiming / 3D orbit) must NEVER trigger even during rapid reversals
        det.set_button_state(1 << 1, true, 0);
        for i in 0..8 {
            let dx = if i % 2 == 0 { 60.0 } else { -60.0 };
            assert!(!det.push_delta(dx, 0.0, 20 + i * 40));
        }
        det.set_button_state(1 << 1, false, 400);
        // Within 350ms release grace -> still suppressed
        assert!(!det.push_delta(60.0, 0.0, 500));

        // Equal diagonal X+Y movement (3D FPS look / circular camera spin) must be rejected
        let mut det2 = ShakeDetector::new(3);
        let diag = [
            (0, 55.0, 50.0),
            (60, -55.0, -50.0),
            (120, 55.0, 50.0),
            (180, -55.0, -50.0),
            (240, 55.0, 50.0),
        ];
        assert!(
            !diag.iter().any(|&(t, dx, dy)| det2.push_delta(dx, dy, t)),
            "Diagonal 3D panning must not false-trigger Circle to Search"
        );
    }

    #[test]
    fn game_and_fullscreen_classifiers_detect_proton_wine_and_borderless() {
        assert!(classify_game_or_grab_signals(
            "steam_app_12210",
            "GTAIV",
            "",
            ""
        ));
        assert!(classify_game_or_grab_signals(
            "gtaiv.exe",
            "Grand Theft Auto IV",
            "/usr/bin/wine64-preloader c:\\gtaiv\\gtaiv.exe",
            "WINEPREFIX=/home/u/.wine"
        ));
        assert!(classify_game_or_grab_signals(
            "",
            "Minecraft 1.21",
            "java -jar lwjgl minecraft.jar",
            ""
        ));
        assert!(!classify_game_or_grab_signals(
            "org.gnome.Ptyxis",
            "Downloads/Grand Theft Auto IV Leftover",
            "/usr/bin/ptyxis",
            ""
        ));
        assert!(window_geometry_is_fullscreen(1920.0, 1080.0, 1920.0, 1080.0, 1920.0, 1080.0));
        assert!(!window_geometry_is_fullscreen(1920.0, 978.0, 1920.0, 978.0, 1920.0, 1080.0));
    }

    #[test]
    fn smooth_pointer_travel_and_tiny_jitter_never_false_trigger() {
        let mut det = ShakeDetector::new(3);
        for i in 0..40 {
            assert!(!det.push_delta(20.0, 3.0, i * 12));
        }
        for i in 0..30 {
            let dx = if i % 2 == 0 { 4.0 } else { -4.0 };
            assert!(!det.push_delta(dx, 0.0, 1000 + i * 20));
        }
    }

    #[test]
    fn cooldown_prevents_double_trigger_on_single_shake() {
        let mut det = ShakeDetector::new(4);
        let first = [
            (0, 44.0, 0.0),
            (50, -46.0, 0.0),
            (100, 46.0, 0.0),
            (150, -46.0, 0.0),
            (200, 48.0, 0.0),
        ]
        .iter()
        .any(|&(t, dx, dy)| det.push_delta(dx, dy, t));
        assert!(first);

        let second = [
            (400, 48.0, 0.0),
            (450, -48.0, 0.0),
            (500, 48.0, 0.0),
            (550, -48.0, 0.0),
            (600, 48.0, 0.0),
        ]
        .iter()
        .any(|&(t, dx, dy)| det.push_delta(dx, dy, t));
        assert!(!second, "Cooldown must suppress immediate re-trigger");

        let third = [
            (2700, 48.0, 0.0),
            (2750, -48.0, 0.0),
            (2800, 48.0, 0.0),
            (2850, -48.0, 0.0),
        ]
        .iter()
        .any(|&(t, dx, dy)| det.push_delta(dx, dy, t));
        assert!(third, "Shake after cooldown must trigger again");
    }

    #[test]
    fn pointer_capability_filter_accepts_mice_and_rejects_keyboards() {
        let mut ev_mouse = [0u8; 4];
        let mut rel_mouse = [0u8; 4];
        ev_mouse[EV_REL as usize / 8] |= 1 << (EV_REL % 8);
        rel_mouse[REL_X as usize / 8] |= 1 << (REL_X % 8);
        rel_mouse[REL_Y as usize / 8] |= 1 << (REL_Y % 8);
        assert!(is_pointer_capability_mask(
            &ev_mouse,
            &rel_mouse,
            &[0; 16],
            &[0; 96]
        ));

        let mut ev_kbd = ev_mouse;
        ev_kbd[EV_KEY as usize / 8] |= 1 << (EV_KEY % 8);
        let mut keys = [0u8; 96];
        for k in KEY_A..=KEY_Z {
            keys[k / 8] |= 1 << (k % 8);
        }
        assert!(
            !is_pointer_capability_mask(&ev_kbd, &rel_mouse, &[0; 16], &keys),
            "Keyboard-capable devices must be strictly excluded"
        );
    }
}
