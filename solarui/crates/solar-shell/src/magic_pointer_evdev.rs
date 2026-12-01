// ==============================================================================
// Blaze Magic Pointer — Pure-Rust Linux evdev Pointer-Shake Detector & Daemon
// Zero external crates, zero idle CPU (blocking poll(2)), strict pointer-only
// filtering (keyboards are explicitly excluded via EVIOCGBIT).
// ==============================================================================

use solar_common::config::SolarConfig;
use std::collections::VecDeque;
use std::ffi::CString;
use std::fs;
use std::os::unix::io::RawFd;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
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
                window_ms: 520,
                min_reversals: 5,
                min_swing_px: 48.0,
                min_total_travel_px: 280.0,
                cooldown_ms: 2400,
            },
            2 => Self {
                window_ms: 520,
                min_reversals: 4,
                min_swing_px: 40.0,
                min_total_travel_px: 220.0,
                cooldown_ms: 2200,
            },
            3 => Self {
                window_ms: 520,
                min_reversals: 4,
                min_swing_px: 30.0,
                min_total_travel_px: 165.0,
                cooldown_ms: 2200,
            },
            4 => Self {
                window_ms: 560,
                min_reversals: 3,
                min_swing_px: 24.0,
                min_total_travel_px: 120.0,
                cooldown_ms: 2000,
            },
            _ => Self {
                window_ms: 600,
                min_reversals: 3,
                min_swing_px: 18.0,
                min_total_travel_px: 90.0,
                cooldown_ms: 1800,
            },
        }
    }
}

/// Pure, deterministic pointer-shake gesture recognizer.
#[derive(Debug, Clone)]
pub struct ShakeDetector {
    thresholds: ShakeThresholds,
    samples: VecDeque<MotionSample>,
    last_trigger_ms: Option<u64>,
}

impl ShakeDetector {
    pub fn new(sensitivity: u8) -> Self {
        Self {
            thresholds: ShakeThresholds::from_sensitivity(sensitivity),
            samples: VecDeque::with_capacity(256),
            last_trigger_ms: None,
        }
    }

    pub fn set_sensitivity(&mut self, sensitivity: u8) {
        self.thresholds = ShakeThresholds::from_sensitivity(sensitivity);
    }

    pub fn reset(&mut self) {
        self.samples.clear();
    }

    /// Feeds one pointer delta `(dx, dy)` at monotonic millisecond timestamp `t_ms`.
    /// Returns `true` when a deliberate rapid back-and-forth pointer shake is detected.
    pub fn push_delta(&mut self, dx: f64, dy: f64, t_ms: u64) -> bool {
        if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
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
            .fold((0.0_f64, 0.0_f64), |(ax, ay), s| (ax + s.dx.abs(), ay + s.dy.abs()));

        // Pick dominant axis (horizontal shake is most common; vertical shake also supported)
        let use_x = sum_abs_x >= sum_abs_y;
        let total_axis_travel = if use_x { sum_abs_x } else { sum_abs_y };
        if total_axis_travel < self.thresholds.min_total_travel_px {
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
        let alpha_count = (KEY_A..=KEY_Z).filter(|&k| bit_is_set(key_bits, k)).count();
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
        let fd = unsafe { libc::open(cpath.as_ptr(), libc::O_RDONLY | libc::O_NONBLOCK | libc::O_CLOEXEC) };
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

fn is_fullscreen_or_gamezone_active() -> bool {
    let runtime = solar_common::get_solar_runtime_dir();
    if runtime.join("gamezone-active.lock").exists() {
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

/// Runs the lightweight blocking-`poll(2)` pointer-shake daemon (0.0% idle CPU).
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

    let started = Instant::now();
    let mut cfg = SolarConfig::load();
    let mut detector = ShakeDetector::new(cfg.magic_pointer.shake_sensitivity);
    let mut last_cfg_reload = Instant::now();
    let mut last_device_scan = Instant::now();
    let mut devices = open_pointer_devices();

    loop {
        if devices.is_empty() {
            std::thread::sleep(Duration::from_secs(3));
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
        let ready = unsafe { libc::poll(pollfds.as_mut_ptr(), pollfds.len() as libc::nfds_t, 10_000) };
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
                                        // Scale normalized 0..32767 tablet/touchpad deltas cleanly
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
                            EV_KEY if ev.code == BTN_TOUCH && ev.value == 0 => {
                                dev.last_abs_x = None;
                                dev.last_abs_y = None;
                            }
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
            if cfg.magic_pointer.enabled
                && cfg.magic_pointer.shake_trigger_enabled
                && (!cfg.magic_pointer.ignore_fullscreen || !is_fullscreen_or_gamezone_active())
            {
                trigger_magic_pointer_overlay();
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
            (0, 45.0, 2.0),
            (60, -52.0, -3.0),
            (120, 50.0, 1.0),
            (180, -48.0, -1.0),
            (240, 55.0, 2.0),
            (300, -50.0, 0.0),
        ];
        let mut triggered = false;
        for (t, dx, dy) in sequence {
            if det.push_delta(dx, dy, t) {
                triggered = true;
                break;
            }
        }
        assert!(triggered, "Rapid horizontal back-and-forth shake must trigger");
    }

    #[test]
    fn vertical_shake_also_triggers_magic_pointer() {
        let mut det = ShakeDetector::new(3);
        let sequence = [
            (10, 1.0, 44.0),
            (70, -1.0, -46.0),
            (130, 2.0, 48.0),
            (190, -2.0, -50.0),
            (250, 1.0, 46.0),
        ];
        let triggered = sequence.iter().any(|&(t, dx, dy)| det.push_delta(dx, dy, t));
        assert!(triggered, "Rapid vertical back-and-forth shake must trigger");
    }

    #[test]
    fn smooth_pointer_travel_and_tiny_jitter_never_false_trigger() {
        let mut det = ShakeDetector::new(3);
        // Smooth sweep across desktop
        for i in 0..40 {
            assert!(!det.push_delta(20.0, 3.0, i * 12));
        }
        // Tiny sub-threshold jitter (e.g. optical sensor noise +-4px)
        for i in 0..30 {
            let dx = if i % 2 == 0 { 4.0 } else { -4.0 };
            assert!(!det.push_delta(dx, 0.0, 1000 + i * 20));
        }
    }

    #[test]
    fn cooldown_prevents_double_trigger_on_single_shake() {
        let mut det = ShakeDetector::new(4);
        let first = [
            (0, 40.0, 0.0),
            (50, -42.0, 0.0),
            (100, 44.0, 0.0),
            (150, -42.0, 0.0),
            (200, 45.0, 0.0),
        ]
        .iter()
        .any(|&(t, dx, dy)| det.push_delta(dx, dy, t));
        assert!(first);

        // Immediate follow-up within cooldown (500ms) must NOT re-trigger
        let second = [
            (400, 45.0, 0.0),
            (450, -45.0, 0.0),
            (500, 45.0, 0.0),
            (550, -45.0, 0.0),
            (600, 45.0, 0.0),
        ]
        .iter()
        .any(|&(t, dx, dy)| det.push_delta(dx, dy, t));
        assert!(!second, "Cooldown must suppress immediate re-trigger");

        // After cooldown (> 2500ms), shake triggers again
        let third = [
            (2700, 45.0, 0.0),
            (2750, -45.0, 0.0),
            (2800, 45.0, 0.0),
            (2850, -45.0, 0.0),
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
        assert!(is_pointer_capability_mask(&ev_mouse, &rel_mouse, &[0; 16], &[0; 96]));

        // Composite keyboard + pointer must be rejected to guarantee zero keystroke reading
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
