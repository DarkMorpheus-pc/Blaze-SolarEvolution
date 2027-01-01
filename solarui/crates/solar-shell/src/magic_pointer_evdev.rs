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
const REL_HWHEEL: u16 = 0x06;
const REL_WHEEL: u16 = 0x08;
const REL_WHEEL_HI_RES: u16 = 0x0b;
const REL_HWHEEL_HI_RES: u16 = 0x0c;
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

// Stylus / graphics tablet tools (excluded so Wacom/Huion/XP-Pen drawing never triggers shake)
const BTN_TOOL_PEN: usize = 0x140;
const BTN_TOOL_RUBBER: usize = 0x141;
const BTN_TOOL_BRUSH: usize = 0x142;
const BTN_TOOL_PENCIL: usize = 0x143;
const BTN_TOOL_AIRBRUSH: usize = 0x144;
const BTN_TOUCH: u16 = 0x14a;
const BTN_STYLUS: usize = 0x14b;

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
    recent_clicks: VecDeque<u64>,
    compositor_captured: bool,
}

impl ShakeDetector {
    pub fn new(sensitivity: u8) -> Self {
        Self {
            thresholds: ShakeThresholds::from_sensitivity(sensitivity),
            samples: VecDeque::with_capacity(256),
            last_trigger_ms: None,
            buttons_held_mask: 0,
            suppress_until_ms: 0,
            recent_clicks: VecDeque::with_capacity(16),
            compositor_captured: false,
        }
    }

    pub fn set_sensitivity(&mut self, sensitivity: u8) {
        self.thresholds = ShakeThresholds::from_sensitivity(sensitivity);
    }

    pub fn reset(&mut self) {
        self.samples.clear();
    }

    /// Updates live compositor pointer-capture state (pointer lock/confine, hidden cursor,
    /// grabs, DnD, shortcuts inhibit, lock screen, tablet).
    /// When releasing from a hard capture (e.g. Esc out of FPS or Right Ctrl out of VM),
    /// applies a brief 320ms grace window so residual flick motion never false-triggers;
    /// when releasing from a soft cursor-hide only (e.g. hide-while-typing or pausing video),
    /// re-enables immediately with 0ms delay.
    pub fn set_compositor_captured(
        &mut self,
        captured: bool,
        was_hard_capture: bool,
        t_ms: u64,
    ) {
        if captured {
            self.compositor_captured = true;
            self.samples.clear();
        } else if self.compositor_captured {
            self.compositor_captured = false;
            self.samples.clear();
            if was_hard_capture {
                self.suppress_until_ms = self.suppress_until_ms.max(t_ms.saturating_add(320));
            }
        }
    }

    /// Suppresses shake briefly during active mouse-wheel scrolling / weapon-wheel / CAD zoom.
    pub fn note_scroll(&mut self, t_ms: u64) {
        self.samples.clear();
        self.suppress_until_ms = self.suppress_until_ms.max(t_ms.saturating_add(280));
    }

    /// Tracks mouse button press/release (`BTN_LEFT`..`BTN_EXTRA`). Holding any mouse button
    /// (aiming, shooting, dragging, 3D viewport orbit, text selection) OR rapid click-spamming
    /// (high-CPS gaming, OSU!, MOBA/RTS kiting) suppresses shake detection.
    pub fn set_button_state(&mut self, button_bit: u8, pressed: bool, t_ms: u64) {
        if pressed {
            self.buttons_held_mask |= button_bit;
            self.samples.clear();
            let cutoff = t_ms.saturating_sub(900);
            while let Some(&front) = self.recent_clicks.front() {
                if front < cutoff {
                    self.recent_clicks.pop_front();
                } else {
                    break;
                }
            }
            self.recent_clicks.push_back(t_ms);
            if self.recent_clicks.len() >= 2 {
                self.suppress_until_ms = self.suppress_until_ms.max(t_ms.saturating_add(700));
            }
        } else {
            self.buttons_held_mask &= !button_bit;
            self.samples.clear();
            // 350ms grace window after release prevents post-drag snap-back false triggers
            self.suppress_until_ms = self.suppress_until_ms.max(t_ms.saturating_add(350));
        }
    }

    /// Feeds one pointer delta `(dx, dy)` at monotonic millisecond timestamp `t_ms`.
    /// Returns `true` when a deliberate rapid back-and-forth pointer shake is detected.
    pub fn push_delta(&mut self, dx: f64, dy: f64, t_ms: u64) -> bool {
        if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
            return false;
        }

        if self.compositor_captured || self.buttons_held_mask != 0 || t_ms < self.suppress_until_ms
        {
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

    // Explicitly refuse keyboards AND graphics tablets / styluses (Wacom, Huion, XP-Pen)
    // so typing and rapid pen/brush strokes never trigger Circle to Search.
    // Laptop touchpads expose BTN_TOOL_FINGER (not BTN_TOOL_PEN) and remain supported.
    if bit_is_set(ev_bits, EV_KEY as usize) {
        if bit_is_set(key_bits, BTN_TOOL_PEN)
            || bit_is_set(key_bits, BTN_TOOL_RUBBER)
            || bit_is_set(key_bits, BTN_TOOL_BRUSH)
            || bit_is_set(key_bits, BTN_TOOL_PENCIL)
            || bit_is_set(key_bits, BTN_TOOL_AIRBRUSH)
            || bit_is_set(key_bits, BTN_STYLUS)
        {
            return false;
        }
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

/// Runtime tmpfs state file written atomically by patched BlazeOS Niri whenever
/// compositor pointer capture, cursor visibility, grabs, shortcuts inhibit, or
/// session lock state transitions.
pub fn niri_pointer_state_path() -> PathBuf {
    solar_common::get_solar_runtime_dir().join("niri-pointer-state.json")
}

/// Real-time compositor pointer-capture telemetry published by BlazeOS Niri.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct CompositorPointerState {
    #[serde(default)]
    pub pid: u32,
    #[serde(default)]
    pub seq: u64,
    #[serde(default)]
    pub captured: bool,
    #[serde(default)]
    pub pointer_locked: bool,
    #[serde(default)]
    pub pointer_confined: bool,
    #[serde(default)]
    pub cursor_hidden: bool,
    #[serde(default)]
    pub pointer_grabbed: bool,
    #[serde(default)]
    pub dnd_active: bool,
    #[serde(default)]
    pub shortcuts_inhibited: bool,
    #[serde(default)]
    pub session_locked: bool,
    #[serde(default)]
    pub overview_open: bool,
    #[serde(default)]
    pub screenshot_ui_open: bool,
    #[serde(default)]
    pub tablet_active: bool,
    #[serde(default)]
    pub exclusive_layer_focus: bool,
}

impl CompositorPointerState {
    /// Hard pointer/input captures that warrant a brief post-release grace window
    /// (320ms) so residual motion after pressing Esc or Right Ctrl never misfires.
    pub fn is_hard_capture(&self) -> bool {
        self.pointer_locked
            || self.pointer_confined
            || self.pointer_grabbed
            || self.dnd_active
            || self.shortcuts_inhibited
            || self.session_locked
            || self.overview_open
            || self.screenshot_ui_open
            || self.tablet_active
            || self.exclusive_layer_focus
    }

    /// True whenever the compositor currently owns/hides/locks/confines/grabs the pointer
    /// or is showing a protected modal (lock screen, screenshot UI, overview, exclusive layer).
    pub fn is_any_capture(&self) -> bool {
        self.captured || self.is_hard_capture() || self.cursor_hidden
    }

    /// Human-readable active suppression reasons for diagnostics and UI status.
    pub fn active_reasons(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.session_locked {
            out.push("session_locked");
        }
        if self.pointer_locked {
            out.push("pointer_locked");
        }
        if self.pointer_confined {
            out.push("pointer_confined");
        }
        if self.cursor_hidden {
            out.push("cursor_hidden");
        }
        if self.shortcuts_inhibited {
            out.push("shortcuts_inhibited");
        }
        if self.pointer_grabbed {
            out.push("pointer_grabbed");
        }
        if self.dnd_active {
            out.push("dnd_active");
        }
        if self.tablet_active {
            out.push("tablet_active");
        }
        if self.screenshot_ui_open {
            out.push("screenshot_ui_open");
        }
        if self.overview_open {
            out.push("overview_open");
        }
        if self.exclusive_layer_focus {
            out.push("exclusive_layer_focus");
        }
        out
    }
}

/// Reads the live compositor pointer-capture state if Niri's publisher is active
/// and its PID is still alive. Returns `None` on legacy Niri builds.
pub fn read_compositor_pointer_state() -> Option<CompositorPointerState> {
    let raw = fs::read_to_string(niri_pointer_state_path()).ok()?;
    let st: CompositorPointerState = serde_json::from_str(&raw).ok()?;
    if st.pid <= 1 || !Path::new(&format!("/proc/{}", st.pid)).exists() {
        return None;
    }
    Some(st)
}

/// Pure Option A trigger-suppression policy:
/// - Always blocks inside Blaze GameZone.
/// - When live compositor telemetry is available:
///   - Always blocks while the cursor is locked, confined, hidden, grabbed, in DnD,
///     shortcuts-inhibited, tablet-active, or behind lockscreen/overview/screenshot UI.
///   - Instantly resumes once cursor is free (e.g. Esc pause menu or paused fullscreen video),
///     unless the user enabled the optional extra shield `pause_in_game_windows` AND a game
///     window is currently focused.
/// - When compositor telemetry is unavailable (legacy Niri prior to session restart):
///   - Falls back safely to `ignore_fullscreen || pause_in_game_windows` with window/proc detection.
pub fn should_suppress_shake_trigger(
    cfg: &solar_common::config::MagicPointerConfig,
    gamezone_active: bool,
    compositor_state: Option<CompositorPointerState>,
    active_game_or_fs: Option<&ActiveGameContext>,
) -> bool {
    if gamezone_active {
        return true;
    }
    if let Some(st) = compositor_state {
        if st.is_any_capture() {
            return true;
        }
        if cfg.pause_in_game_windows {
            if let Some(ctx) = active_game_or_fs {
                if ctx.is_game_or_grab {
                    return true;
                }
            }
        }
        return false;
    }
    // Legacy fallback when compositor pointer-capture state file is absent
    if cfg.ignore_fullscreen || cfg.pause_in_game_windows {
        return active_game_or_fs.is_some();
    }
    false
}

/// Returns a JSON diagnostics payload describing live Circle to Search capture guard state.
pub fn format_magic_pointer_status_json() -> String {
    let cfg = SolarConfig::load().magic_pointer;
    let compositor = read_compositor_pointer_state();
    let daemon_running = fs::read_to_string(magic_pointer_daemon_pid_path())
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .is_some_and(is_live_magic_pointer_daemon_pid);
    let gamezone_active = solar_common::get_solar_runtime_dir()
        .join("gamezone-active.lock")
        .exists();
    let active_ctx = detect_active_game_or_fullscreen();
    let suppressed_now =
        should_suppress_shake_trigger(&cfg, gamezone_active, compositor, active_ctx.as_ref());

    serde_json::json!({
        "enabled": cfg.enabled,
        "shake_trigger_enabled": cfg.shake_trigger_enabled,
        "pause_in_game_windows": cfg.pause_in_game_windows,
        "daemon_running": daemon_running,
        "compositor_live": compositor.is_some(),
        "mode": if compositor.is_some() {
            if cfg.pause_in_game_windows { "pointer-capture+game-window-shield" } else { "pointer-capture-smart" }
        } else {
            "legacy-window-fallback"
        },
        "suppressed_now": suppressed_now,
        "active_reasons": compositor.map(|s| s.active_reasons()).unwrap_or_default(),
        "compositor_state": compositor,
        "state_path": niri_pointer_state_path().to_string_lossy(),
    })
    .to_string()
}

struct InotifyWatcher {
    fd: RawFd,
}

impl Drop for InotifyWatcher {
    fn drop(&mut self) {
        if self.fd >= 0 {
            unsafe {
                libc::close(self.fd);
            }
        }
    }
}

fn open_runtime_dir_inotify(dir: &Path) -> Option<InotifyWatcher> {
    let _ = fs::create_dir_all(dir);
    let cdir = CString::new(dir.to_string_lossy().as_bytes()).ok()?;
    let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
    if fd < 0 {
        return None;
    }
    let mask = libc::IN_MOVED_TO | libc::IN_CLOSE_WRITE | libc::IN_DELETE | libc::IN_CREATE;
    let wd = unsafe { libc::inotify_add_watch(fd, cdir.as_ptr(), mask) };
    if wd < 0 {
        unsafe {
            libc::close(fd);
        }
        return None;
    }
    Some(InotifyWatcher { fd })
}

fn drain_inotify_fd(fd: RawFd) {
    let mut buf = [0u8; 4096];
    loop {
        let n = unsafe { libc::read(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
        if n <= 0 {
            break;
        }
    }
}

/// Returns `true` strictly when `pid` is a live (non-zombie) `magic-pointer-daemon` process.
fn is_live_magic_pointer_daemon_pid(pid: u32) -> bool {
    if pid <= 1 {
        return false;
    }
    let Ok(cmdline) = fs::read(format!("/proc/{pid}/cmdline")) else {
        return false;
    };
    let args = String::from_utf8_lossy(&cmdline);
    if !args.contains("magic-pointer-daemon") {
        return false;
    }
    if let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) {
        if let Some(after_comm) = stat.rsplit_once(')').map(|(_, rest)| rest.trim_start()) {
            if after_comm.starts_with('Z') || after_comm.starts_with('X') {
                return false;
            }
        }
    }
    true
}

/// Cleanly terminates any running `magic-pointer-daemon` instance (0% background CPU).
pub fn stop_magic_pointer_daemon() {
    let pid_file = magic_pointer_daemon_pid_path();
    if let Ok(raw) = fs::read_to_string(&pid_file) {
        if let Ok(pid) = raw.trim().parse::<u32>() {
            if pid != std::process::id() && is_live_magic_pointer_daemon_pid(pid) {
                unsafe {
                    libc::kill(pid as i32, libc::SIGTERM);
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

    // Spawn detached daemon if not already alive (cmdline + non-zombie verified)
    let pid_file = magic_pointer_daemon_pid_path();
    if let Ok(raw) = fs::read_to_string(&pid_file) {
        if let Ok(pid) = raw.trim().parse::<u32>() {
            if is_live_magic_pointer_daemon_pid(pid) {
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
    if let Ok(mut child) = cmd.spawn() {
        // Reap child asynchronously so repeated ON->OFF toggles in Settings never leave zombies
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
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
        "rustdesk",
        "anydesk",
        "remmina",
        "waydroid",
        "shadps4",
        "cemu",
        "duckstation",
        "citron",
        "azahar",
        "osu",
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
        "umu-run",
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
        "shadps4",
        "cemu",
        "duckstation",
        "lwjgl",
        "minecraft",
        "qemu-system-",
        "remote-viewer",
        "looking-glass-client",
        "waydroid",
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

fn pid_is_xwayland_satellite(pid: i32) -> bool {
    if pid <= 1 {
        return false;
    }
    if let Ok(comm) = fs::read_to_string(format!("/proc/{pid}/comm")) {
        if comm.trim().to_ascii_lowercase().contains("xwayland-sat") {
            return true;
        }
    }
    if let Ok(exe) = fs::read_link(format!("/proc/{pid}/exe")) {
        if exe
            .to_string_lossy()
            .to_ascii_lowercase()
            .contains("xwayland-satellite")
        {
            return true;
        }
    }
    false
}

/// Resolves the REAL X11 client PID and WM_CLASS behind `xwayland-satellite`
/// using `xprop` when `DISPLAY` is active so XWayland games (Steam/Proton/Wine/
/// Lutris/SDL1.2/VirtualBox) are not hidden behind `xwayland-satellite`'s PID.
fn resolve_xwayland_active_client() -> Option<(i32, String)> {
    let display = std::env::var("DISPLAY").ok().filter(|d| !d.is_empty())?;
    let root_out = Command::new("xprop")
        .env("DISPLAY", &display)
        .args(["-root", "_NET_ACTIVE_WINDOW"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !root_out.status.success() {
        return None;
    }
    let root_txt = String::from_utf8_lossy(&root_out.stdout);
    let wid = root_txt
        .split_whitespace()
        .rev()
        .find(|tok| tok.starts_with("0x"))
        .map(|s| s.trim_end_matches(','))?;
    if wid == "0x0" {
        return None;
    }
    let win_out = Command::new("xprop")
        .env("DISPLAY", &display)
        .args(["-id", wid, "_NET_WM_PID", "WM_CLASS"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !win_out.status.success() {
        return None;
    }
    let win_txt = String::from_utf8_lossy(&win_out.stdout);
    let mut real_pid: i32 = 0;
    let mut wm_class = String::new();
    for line in win_txt.lines() {
        if line.starts_with("_NET_WM_PID") {
            if let Some(v) = line.split('=').nth(1) {
                if let Ok(p) = v.trim().parse::<i32>() {
                    real_pid = p;
                }
            }
        } else if line.starts_with("WM_CLASS") {
            if let Some(v) = line.split('=').nth(1) {
                wm_class = v
                    .split(',')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .trim_matches('"')
                    .to_string();
            }
        }
    }
    if real_pid > 1 || !wm_class.is_empty() {
        Some((real_pid, wm_class))
    } else {
        None
    }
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

    // 2. Check Wine/Proton/Steam/Emulator/VM/3D mouse-grab signals via app_id + /proc tree.
    // If Niri reports `xwayland-satellite`'s proxy PID, unwrap the real X11 client PID/WM_CLASS!
    let mut effective_pid = pid;
    let mut effective_app_id = app_id.clone();
    if pid_is_xwayland_satellite(pid) {
        if let Some((real_pid, wm_class)) = resolve_xwayland_active_client() {
            if real_pid > 1 {
                effective_pid = real_pid;
            }
            if effective_app_id.is_empty() && !wm_class.is_empty() {
                effective_app_id = wm_class;
            }
        }
    }
    let (cmd_lower, env_str) = if effective_pid > 1 {
        read_proc_tree_signals(effective_pid)
    } else {
        (String::new(), String::new())
    };
    let is_game_or_grab =
        classify_game_or_grab_signals(&effective_app_id, &title, &cmd_lower, &env_str)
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

    let (summary, body) = if cfg.magic_pointer.pause_in_game_windows {
        if is_tr {
            (
                "Circle to Search oyun penceresinde duraklatıldı".to_string(),
                format!(
                    "Oyun algılandı ({game_name}). Ek oyun kalkanı etkin olduğu için sallama tetiği oyun boyunca kapalı kalır. Ayarlar veya kısayol ({sc_disp}) için SolarUI Ayarları'na gidin."
                ),
            )
        } else {
            (
                "Circle to Search paused in game window".to_string(),
                format!(
                    "Game detected ({game_name}). Extra game shield keeps shake paused throughout the game window. Open SolarUI Settings for options or shortcut ({sc_disp})."
                ),
            )
        }
    } else if is_tr {
        (
            "Circle to Search akıllı imleç koruması etkin".to_string(),
            format!(
                "Oyun algılandı ({game_name}). İmleç yakalandığında veya gizlendiğinde otomatik durur, Esc/Alt+Tab ile serbest kaldığında geri aktif olur (Kısayol: {sc_disp})."
            ),
        )
    } else {
        (
            "Circle to Search smart pointer guard active".to_string(),
            format!(
                "Game detected ({game_name}). Automatically pauses whenever the cursor is locked, confined, or hidden, and resumes as soon as it is released (Shortcut: {sc_disp})."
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
            let mut niri_cmd = Command::new("niri");
            niri_cmd
                .args(["msg", "--json", "event-stream"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null());
            unsafe {
                niri_cmd.pre_exec(|| {
                    libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                    Ok(())
                });
            }
            let mut child = match niri_cmd.spawn() {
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
    let mut cfg = SolarConfig::load();
    if !cfg.magic_pointer.enabled
        || (!cfg.magic_pointer.shake_trigger_enabled && !cfg.magic_pointer.notify_on_game_launch)
    {
        return Ok(());
    }

    let runtime_dir = solar_common::get_solar_runtime_dir();
    let _ = fs::create_dir_all(&runtime_dir);
    let pid_file = magic_pointer_daemon_pid_path();

    // Prevent duplicate daemon instances (cmdline + non-zombie verified)
    if let Ok(existing) = fs::read_to_string(&pid_file) {
        if let Ok(pid) = existing.trim().parse::<u32>() {
            if pid != std::process::id() && is_live_magic_pointer_daemon_pid(pid) {
                return Ok(());
            }
        }
    }
    let _ = fs::write(&pid_file, format!("{}\n", std::process::id()));

    let game_or_fs_flag = Arc::new(AtomicBool::new(is_fullscreen_or_game_active()));
    spawn_niri_game_watcher(game_or_fs_flag.clone());

    let started = Instant::now();
    let mut detector = ShakeDetector::new(cfg.magic_pointer.shake_sensitivity);
    let inotify = open_runtime_dir_inotify(&runtime_dir);
    let mut last_comp_state = read_compositor_pointer_state();
    if let Some(st) = last_comp_state {
        detector.set_compositor_captured(st.is_any_capture(), st.is_hard_capture(), 0);
    }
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
        let inotify_idx = if let Some(ref w) = inotify {
            pollfds.push(libc::pollfd {
                fd: w.fd,
                events: libc::POLLIN,
                revents: 0,
            });
            Some(pollfds.len() - 1)
        } else {
            None
        };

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

        // Refresh compositor pointer-capture state immediately on inotify transition (0% idle CPU)
        if let Some(i_idx) = inotify_idx {
            if (pollfds[i_idx].revents & libc::POLLIN) != 0 {
                if let Some(ref w) = inotify {
                    drain_inotify_fd(w.fd);
                }
                let prev_hard = last_comp_state.is_some_and(|s| s.is_hard_capture());
                let cur_state = read_compositor_pointer_state();
                let now_ms = started.elapsed().as_millis() as u64;
                if let Some(st) = cur_state {
                    detector.set_compositor_captured(st.is_any_capture(), prev_hard, now_ms);
                } else {
                    detector.set_compositor_captured(false, prev_hard, now_ms);
                }
                last_comp_state = cur_state;
            }
        }

        let mut need_rescan = last_device_scan.elapsed() >= Duration::from_secs(30);
        let mut fired = false;

        if ready > 0 {
            let ev_size = std::mem::size_of::<LinuxInputEvent>();
            let mut buf = [LinuxInputEvent::default(); 64];

            for (idx, pfd) in pollfds.iter().take(devices.len()).enumerate() {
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
                                REL_WHEEL | REL_HWHEEL | REL_WHEEL_HI_RES | REL_HWHEEL_HI_RES => {
                                    if ev.value != 0 {
                                        detector.note_scroll(started.elapsed().as_millis() as u64);
                                    }
                                }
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
                // Synchronous tmpfs re-read eliminates any sub-ms race between kernel evdev
                // and Niri's pointer-capture state update.
                let fresh_comp = read_compositor_pointer_state();
                let prev_hard = last_comp_state.is_some_and(|s| s.is_hard_capture());
                let now_ms = started.elapsed().as_millis() as u64;
                if let Some(st) = fresh_comp {
                    detector.set_compositor_captured(st.is_any_capture(), prev_hard, now_ms);
                }
                last_comp_state = fresh_comp;

                let gamezone_active = runtime_dir.join("gamezone-active.lock").exists();
                let need_window_probe = fresh_comp.is_none()
                    || cfg.magic_pointer.pause_in_game_windows
                    || game_or_fs_flag.load(Ordering::Relaxed);
                let active_ctx = if need_window_probe {
                    detect_active_game_or_fullscreen()
                } else {
                    None
                };

                if !should_suppress_shake_trigger(
                    &cfg.magic_pointer,
                    gamezone_active,
                    fresh_comp,
                    active_ctx.as_ref(),
                ) {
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

        // Graphics tablets / styluses (BTN_TOOL_PEN / BTN_STYLUS) must be excluded
        let mut pen_keys = [0u8; 96];
        pen_keys[BTN_TOOL_PEN / 8] |= 1 << (BTN_TOOL_PEN % 8);
        assert!(
            !is_pointer_capability_mask(&ev_kbd, &rel_mouse, &[0; 16], &pen_keys),
            "Drawing tablets/styluses must be excluded"
        );
    }

    #[test]
    fn compositor_capture_suppresses_and_resumes_cleanly_on_release() {
        let mut det = ShakeDetector::new(3);
        let shake_at = |d: &mut ShakeDetector, t0: u64| -> bool {
            let seq = [
                (0, 50.0),
                (55, -52.0),
                (110, 50.0),
                (165, -52.0),
                (220, 54.0),
                (275, -50.0),
            ];
            seq.iter().any(|&(dt, dx)| d.push_delta(dx, 1.0, t0 + dt))
        };

        // 1. While pointer is locked in a game/VM, shake MUST NOT trigger
        det.set_compositor_captured(true, false, 100);
        assert!(!shake_at(&mut det, 150), "Locked cursor must never trigger");

        // 2. Hard release (Esc out of FPS): suppressed during 320ms residual grace
        det.set_compositor_captured(false, true, 500);
        assert!(
            !det.push_delta(60.0, 0.0, 600),
            "Immediate post-Esc residual motion must be buffered"
        );

        // 3. After 320ms grace (t=900ms), Circle to Search is instantly back active!
        assert!(
            shake_at(&mut det, 900),
            "Circle to Search must resume promptly once cursor is released"
        );

        // 4. Soft cursor-hide release (e.g. hide-while-typing or pausing video): 0ms delay!
        let mut det_soft = ShakeDetector::new(3);
        det_soft.set_compositor_captured(true, false, 100);
        assert!(!shake_at(&mut det_soft, 120));
        det_soft.set_compositor_captured(false, false, 500);
        assert!(
            shake_at(&mut det_soft, 510),
            "Soft cursor unhide must resume immediately with 0ms delay"
        );
    }

    #[test]
    fn rapid_clicking_and_wheel_scroll_suppress_false_triggers() {
        let mut det = ShakeDetector::new(4);
        // Simulate rapid high-CPS clicking (OSU! / FPS / MOBA kiting)
        det.set_button_state(1 << 0, true, 100);
        det.set_button_state(1 << 0, false, 130);
        det.set_button_state(1 << 0, true, 220);
        det.set_button_state(1 << 0, false, 250);
        // Within 700ms of rapid click burst -> suppressed
        for i in 0..6 {
            let dx = if i % 2 == 0 { 55.0 } else { -55.0 };
            assert!(!det.push_delta(dx, 0.0, 300 + i * 50));
        }

        // Active wheel scrolling must also suppress shake
        let mut det_scroll = ShakeDetector::new(4);
        det_scroll.note_scroll(1000);
        assert!(!det_scroll.push_delta(60.0, 0.0, 1100));
        assert!(!det_scroll.push_delta(-60.0, 0.0, 1150));
    }

    #[test]
    fn option_a_policy_respects_pointer_capture_pause_menu_and_extra_shield() {
        let mut cfg = solar_common::config::MagicPointerConfig::default();
        assert!(!cfg.pause_in_game_windows);

        let locked = CompositorPointerState {
            pid: 1234,
            captured: true,
            pointer_locked: true,
            ..Default::default()
        };
        let free = CompositorPointerState {
            pid: 1234,
            captured: false,
            ..Default::default()
        };
        let lockscreen = CompositorPointerState {
            pid: 1234,
            captured: true,
            session_locked: true,
            ..Default::default()
        };
        let game_ctx = ActiveGameContext {
            display_name: "Neverness to Everness".to_string(),
            session_key: "pid:42:steam_app_1".to_string(),
            is_game_or_grab: true,
            is_fullscreen: true,
        };
        let video_ctx = ActiveGameContext {
            display_name: "YouTube".to_string(),
            session_key: "pid:99:firefox".to_string(),
            is_game_or_grab: false,
            is_fullscreen: true,
        };

        // Captured in game -> blocked
        assert!(should_suppress_shake_trigger(&cfg, false, Some(locked), Some(&game_ctx)));
        // Lockscreen -> ALWAYS blocked
        assert!(should_suppress_shake_trigger(&cfg, false, Some(lockscreen), None));
        // GameZone -> ALWAYS blocked
        assert!(should_suppress_shake_trigger(&cfg, true, Some(free), None));
        // Option A default: Esc pause menu or paused fullscreen video (cursor free) -> ALLOWED!
        assert!(!should_suppress_shake_trigger(&cfg, false, Some(free), Some(&game_ctx)));
        assert!(!should_suppress_shake_trigger(&cfg, false, Some(free), Some(&video_ctx)));

        // Option A optional extra shield enabled: unlocked strategy/MOBA game window -> BLOCKED,
        // while paused fullscreen browser video (is_game_or_grab = false) -> STILL ALLOWED!
        cfg.pause_in_game_windows = true;
        assert!(should_suppress_shake_trigger(&cfg, false, Some(free), Some(&game_ctx)));
        assert!(!should_suppress_shake_trigger(&cfg, false, Some(free), Some(&video_ctx)));

        // Legacy fallback (no compositor state file yet): respects ignore_fullscreen
        cfg.pause_in_game_windows = false;
        assert!(should_suppress_shake_trigger(&cfg, false, None, Some(&game_ctx)));
    }
}
