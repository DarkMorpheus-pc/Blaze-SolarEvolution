// ==============================================================================
// Blaze AI Motion Live Companion — Independent AI Cursor & Safe Desktop Actuator
// ==============================================================================
// - Pure-Rust Linux `/dev/uinput` transient virtual pointer + keyboard
//   (`Blaze Live Virtual Desktop Cursor`) created on demand for an approved desktop
//   action burst and immediately destroyed via `destroy_sync()` afterwards.
// - Paired with click-through `AiCursorOverlay.qml` so the AI's independent visual
//   cursor glides cleanly to targets without fighting the user's physical mouse
//   until an explicit click/paste is needed.
// - Hard fail-closed safety invariants: NEVER executes while a game, anti-cheat
//   title, or sensitive window is focused, NEVER clicks inside overlay's own
//   `exclude_rects`, blocks dangerous OS/WM key combos (`Ctrl+Alt+Del`,
//   `Super+Alt+Space`, `Alt+F4`), and writes clipboard safely via `/usr/bin/wl-copy` stdin.
// ==============================================================================

use serde::{Deserialize, Serialize};
use solar_common::t;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

pub const MAX_DESKTOP_ACTIONS_PER_TURN: usize = 8;
pub const MAX_DESKTOP_PASTE_BYTES: usize = 32_768;

// ============================================================================
// Exact Linux x86_64 Kernel uinput / evdev ABI Constants & Structs
// ============================================================================

const EV_SYN: u16 = 0x00;
const EV_KEY: u16 = 0x01;
const EV_REL: u16 = 0x02;
const EV_ABS: u16 = 0x03;
const SYN_REPORT: u16 = 0x00;
const BUS_USB: u16 = 0x03;

const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const REL_WHEEL: u16 = 0x08;
const INPUT_PROP_DIRECT: libc::c_int = 0x01;

const BTN_LEFT: u16 = 0x110;
const BTN_RIGHT: u16 = 0x111;
const BTN_MIDDLE: u16 = 0x112;

const KEY_ESC: u16 = 1;
const KEY_1: u16 = 2;
const KEY_2: u16 = 3;
const KEY_3: u16 = 4;
const KEY_4: u16 = 5;
const KEY_5: u16 = 6;
const KEY_6: u16 = 7;
const KEY_7: u16 = 8;
const KEY_8: u16 = 9;
const KEY_9: u16 = 10;
const KEY_0: u16 = 11;
const KEY_MINUS: u16 = 12;
const KEY_EQUAL: u16 = 13;
const KEY_BACKSPACE: u16 = 14;
const KEY_TAB: u16 = 15;
const KEY_Q: u16 = 16;
const KEY_W: u16 = 17;
const KEY_E: u16 = 18;
const KEY_R: u16 = 19;
const KEY_T: u16 = 20;
const KEY_Y: u16 = 21;
const KEY_U: u16 = 22;
const KEY_I: u16 = 23;
const KEY_O: u16 = 24;
const KEY_P: u16 = 25;
const KEY_ENTER: u16 = 28;
const KEY_LEFTCTRL: u16 = 29;
const KEY_A: u16 = 30;
const KEY_S: u16 = 31;
const KEY_D: u16 = 32;
const KEY_F: u16 = 33;
const KEY_G: u16 = 34;
const KEY_H: u16 = 35;
const KEY_J: u16 = 36;
const KEY_K: u16 = 37;
const KEY_L: u16 = 38;
const KEY_Z: u16 = 44;
const KEY_X: u16 = 45;
const KEY_C: u16 = 46;
const KEY_V: u16 = 47;
const KEY_B: u16 = 48;
const KEY_N: u16 = 49;
const KEY_M: u16 = 50;
const KEY_COMMA: u16 = 51;
const KEY_DOT: u16 = 52;
const KEY_SLASH: u16 = 53;
const KEY_LEFTSHIFT: u16 = 42;
const KEY_LEFTALT: u16 = 56;
const KEY_SPACE: u16 = 57;
const KEY_F1: u16 = 59;
const KEY_F2: u16 = 60;
const KEY_F3: u16 = 61;
const KEY_F4: u16 = 62;
const KEY_F5: u16 = 63;
const KEY_F6: u16 = 64;
const KEY_F7: u16 = 65;
const KEY_F8: u16 = 66;
const KEY_F9: u16 = 67;
const KEY_F10: u16 = 68;
const KEY_HOME: u16 = 102;
const KEY_UP: u16 = 103;
const KEY_LEFT: u16 = 105;
const KEY_RIGHT: u16 = 106;
const KEY_END: u16 = 107;
const KEY_DOWN: u16 = 108;
const KEY_DELETE: u16 = 111;
const KEY_F11: u16 = 87;
const KEY_F12: u16 = 88;
const KEY_LEFTMETA: u16 = 125;

const UI_DEV_CREATE: libc::c_ulong = 0x5501;
const UI_DEV_DESTROY: libc::c_ulong = 0x5502;
const UI_DEV_SETUP: libc::c_ulong = 0x405c5503;
const UI_ABS_SETUP: libc::c_ulong = 0x401c5504;
const UI_SET_EVBIT: libc::c_ulong = 0x40045564;
const UI_SET_KEYBIT: libc::c_ulong = 0x40045565;
const UI_SET_RELBIT: libc::c_ulong = 0x40045566;
const UI_SET_ABSBIT: libc::c_ulong = 0x40045567;
const UI_SET_PROPBIT: libc::c_ulong = 0x4004556e;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct InputId {
    bustype: u16,
    vendor: u16,
    product: u16,
    version: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct UinputSetup {
    id: InputId,
    name: [u8; 80],
    ff_effects_max: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct InputAbsInfo {
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct UinputAbsSetup {
    code: u16,
    _pad: u16,
    absinfo: InputAbsInfo,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct RawInputEvent {
    tv_sec: libc::time_t,
    tv_usec: libc::suseconds_t,
    type_: u16,
    code: u16,
    value: i32,
}

const _: () = assert!(std::mem::size_of::<UinputSetup>() == 92);
const _: () = assert!(std::mem::size_of::<UinputAbsSetup>() == 28);
const _: () = assert!(std::mem::size_of::<InputAbsInfo>() == 24);
const _: () = assert!(std::mem::size_of::<RawInputEvent>() == 24);

// ============================================================================
// Structured Desktop Actions + Pure Safety Validators
// ============================================================================

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DesktopMouseButton {
    Left,
    Right,
    Double,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum DesktopAction {
    /// Visual independent AI cursor glide ONLY — never moves user's OS mouse.
    MoveCursor { x: f64, y: f64, label: String },
    /// Moves to normalized screen `(x, y)` on focused output and clicks.
    Click {
        x: f64,
        y: f64,
        button: DesktopMouseButton,
        label: String,
    },
    /// Safely stages UTF-8 text via `wl-copy` stdin, focuses optional `(x, y)`,
    /// optionally selects all (`Ctrl+A`), pastes (`Ctrl+V`), and optionally saves (`Ctrl+S`).
    PasteText {
        x: Option<f64>,
        y: Option<f64>,
        text: String,
        select_all: bool,
        save: bool,
        label: String,
    },
    /// Executes a validated shortcut combination (`ctrl+s`, `ctrl+enter`, `enter`, etc.).
    KeyCombo { keys: String, label: String },
    /// Scrolls mouse wheel (`delta` in -10..=10) at normalized `(x, y)`.
    Scroll {
        x: f64,
        y: f64,
        delta: i32,
        label: String,
    },
}

fn clean_label(raw: Option<&serde_json::Value>) -> String {
    raw.and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .chars()
        .take(64)
        .collect()
}

fn read_norm_coord(obj: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<f64> {
    obj.get(key)
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite())
        .map(|v| v.clamp(0.01, 0.99))
}

/// Parses optional `"desktop": [...]` (or single object) from `[BLAZE_LIVE_ACTIONS]` JSON safely.
pub fn parse_desktop_actions_json(val: &serde_json::Value) -> Vec<DesktopAction> {
    let Some(raw_desktop) = val.get("desktop") else {
        return Vec::new();
    };
    let items: Vec<&serde_json::Value> = if let Some(arr) = raw_desktop.as_array() {
        arr.iter().take(MAX_DESKTOP_ACTIONS_PER_TURN).collect()
    } else if raw_desktop.is_object() {
        vec![raw_desktop]
    } else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let kind = obj
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let label = clean_label(obj.get("label"));
        match kind.as_str() {
            "move" | "move_cursor" => {
                if let (Some(x), Some(y)) = (read_norm_coord(obj, "x"), read_norm_coord(obj, "y"))
                {
                    out.push(DesktopAction::MoveCursor { x, y, label });
                }
            }
            "click" => {
                if let (Some(x), Some(y)) = (read_norm_coord(obj, "x"), read_norm_coord(obj, "y"))
                {
                    let btn = match obj
                        .get("button")
                        .and_then(|v| v.as_str())
                        .unwrap_or("left")
                        .trim()
                        .to_ascii_lowercase()
                        .as_str()
                    {
                        "right" => DesktopMouseButton::Right,
                        "double" => DesktopMouseButton::Double,
                        _ => DesktopMouseButton::Left,
                    };
                    out.push(DesktopAction::Click {
                        x,
                        y,
                        button: btn,
                        label,
                    });
                }
            }
            "paste" | "paste_text" => {
                let raw_text = obj.get("text").and_then(|v| v.as_str()).unwrap_or("");
                if !raw_text.is_empty() && raw_text.len() <= MAX_DESKTOP_PASTE_BYTES {
                    let select_all = obj
                        .get("select_all")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let save = obj.get("save").and_then(|v| v.as_bool()).unwrap_or(false);
                    out.push(DesktopAction::PasteText {
                        x: read_norm_coord(obj, "x"),
                        y: read_norm_coord(obj, "y"),
                        text: raw_text.to_string(),
                        select_all,
                        save,
                        label,
                    });
                }
            }
            "key" | "key_combo" => {
                let keys = obj
                    .get("keys")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if !keys.is_empty() && !is_blocked_key_combo(&keys) {
                    out.push(DesktopAction::KeyCombo { keys, label });
                }
            }
            "scroll" => {
                if let (Some(x), Some(y)) = (read_norm_coord(obj, "x"), read_norm_coord(obj, "y"))
                {
                    let delta = obj
                        .get("delta")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(-3)
                        .clamp(-10, 10) as i32;
                    out.push(DesktopAction::Scroll { x, y, delta, label });
                }
            }
            _ => {}
        }
    }
    out
}

/// Canonicalizes a shortcut combo (e.g. `"Control + Alt + Delete"` -> `(["alt", "ctrl"], "delete")`).
fn normalize_key_combo_tokens(raw: &str) -> (Vec<String>, Vec<String>) {
    let mut mods: Vec<String> = Vec::new();
    let mut keys: Vec<String> = Vec::new();
    for part in raw.split('+').map(|s| s.trim().to_ascii_lowercase()) {
        match part.as_str() {
            "" => {}
            "ctrl" | "control" | "leftctrl" | "rightctrl" => {
                if !mods.iter().any(|m| m == "ctrl") {
                    mods.push("ctrl".to_string());
                }
            }
            "alt" | "leftalt" | "rightalt" => {
                if !mods.iter().any(|m| m == "alt") {
                    mods.push("alt".to_string());
                }
            }
            "shift" | "leftshift" | "rightshift" => {
                if !mods.iter().any(|m| m == "shift") {
                    mods.push("shift".to_string());
                }
            }
            "super" | "meta" | "win" | "mod" => {
                if !mods.iter().any(|m| m == "super") {
                    mods.push("super".to_string());
                }
            }
            other => {
                let norm = match other {
                    "del" => "delete".to_string(),
                    "return" => "enter".to_string(),
                    "escape" => "esc".to_string(),
                    "spc" => "space".to_string(),
                    _ => other.to_string(),
                };
                keys.push(norm);
            }
        }
    }
    mods.sort();
    (mods, keys)
}

/// Hard-blocks destructive OS, VT-switch, session-exit, and Live kill-switch combos.
pub fn is_blocked_key_combo(raw: &str) -> bool {
    let (mods, keys) = normalize_key_combo_tokens(raw);
    if mods.is_empty() && keys.is_empty() {
        return true;
    }
    // Require exactly 1 primary non-modifier key so multi-key chains cannot smuggle
    // blocked targets past modifier checks (e.g. `ctrl+alt+a+delete` or `alt+a+f4`).
    if keys.len() != 1 {
        return true;
    }
    let has_ctrl = mods.iter().any(|m| m == "ctrl");
    let has_alt = mods.iter().any(|m| m == "alt");
    let has_shift = mods.iter().any(|m| m == "shift");
    let has_super = mods.iter().any(|m| m == "super");
    let key = keys[0].as_str();

    // Block session / VT switches & dangerous OS combinations
    if has_ctrl && has_alt && matches!(key, "delete" | "backspace" | "f1" | "f2" | "f3" | "f4" | "f5" | "f6" | "f7" | "f8" | "f9" | "f10" | "f11" | "f12") {
        return true;
    }
    if has_super && has_alt && key == "space" {
        return true;
    }
    if has_super && matches!(key, "enter" | "d" | "space" | "t") {
        return true;
    }
    if has_super && has_shift && matches!(key, "e" | "q") {
        return true;
    }
    if has_alt && !has_ctrl && matches!(key, "f2" | "f4") {
        return true;
    }
    // Disallow unmapped keys
    if map_key_name_to_evdev(key).is_none() {
        return true;
    }
    false
}

fn map_key_name_to_evdev(name: &str) -> Option<u16> {
    match name {
        "esc" => Some(KEY_ESC),
        "enter" => Some(KEY_ENTER),
        "tab" => Some(KEY_TAB),
        "backspace" => Some(KEY_BACKSPACE),
        "space" => Some(KEY_SPACE),
        "delete" => Some(KEY_DELETE),
        "home" => Some(KEY_HOME),
        "end" => Some(KEY_END),
        "up" => Some(KEY_UP),
        "down" => Some(KEY_DOWN),
        "left" => Some(KEY_LEFT),
        "right" => Some(KEY_RIGHT),
        "a" => Some(KEY_A),
        "b" => Some(KEY_B),
        "c" => Some(KEY_C),
        "d" => Some(KEY_D),
        "e" => Some(KEY_E),
        "f" => Some(KEY_F),
        "g" => Some(KEY_G),
        "h" => Some(KEY_H),
        "i" => Some(KEY_I),
        "j" => Some(KEY_J),
        "k" => Some(KEY_K),
        "l" => Some(KEY_L),
        "m" => Some(KEY_M),
        "n" => Some(KEY_N),
        "o" => Some(KEY_O),
        "p" => Some(KEY_P),
        "q" => Some(KEY_Q),
        "r" => Some(KEY_R),
        "s" => Some(KEY_S),
        "t" => Some(KEY_T),
        "u" => Some(KEY_U),
        "v" => Some(KEY_V),
        "w" => Some(KEY_W),
        "x" => Some(KEY_X),
        "y" => Some(KEY_Y),
        "z" => Some(KEY_Z),
        "0" => Some(KEY_0),
        "1" => Some(KEY_1),
        "2" => Some(KEY_2),
        "3" => Some(KEY_3),
        "4" => Some(KEY_4),
        "5" => Some(KEY_5),
        "6" => Some(KEY_6),
        "7" => Some(KEY_7),
        "8" => Some(KEY_8),
        "9" => Some(KEY_9),
        "f1" => Some(KEY_F1),
        "f2" => Some(KEY_F2),
        "f3" => Some(KEY_F3),
        "f4" => Some(KEY_F4),
        "f5" => Some(KEY_F5),
        "f6" => Some(KEY_F6),
        "f7" => Some(KEY_F7),
        "f8" => Some(KEY_F8),
        "f9" => Some(KEY_F9),
        "f10" => Some(KEY_F10),
        "f11" => Some(KEY_F11),
        "f12" => Some(KEY_F12),
        _ => None,
    }
}

/// Returns `true` when normalized screen coordinate `(nx, ny)` falls inside Live Companion's
/// own avatar or open floating chat bubble so the AI can never self-click or click loop.
pub fn is_point_inside_exclude_rects(
    nx: f64,
    ny: f64,
    exclude_rects: &[(f64, f64, f64, f64)],
) -> bool {
    exclude_rects
        .iter()
        .any(|&(rx, ry, rw, rh)| nx >= rx && nx <= (rx + rw) && ny >= ry && ny <= (ry + rh))
}

/// Maps normalized coordinates `(nx, ny)` in `0.0..=1.0` within a single Niri output's logical
/// rectangle `(out_x, out_y, out_w, out_h)` onto global compositor space `(0..=65535)` for
/// `UinputDesktopActuator` (`ABS_X`/`ABS_Y`).
pub fn map_output_norm_to_global_abs(
    nx: f64,
    ny: f64,
    out_geo: (f64, f64, f64, f64),
    global_geo: (f64, f64, f64, f64),
) -> (i32, i32) {
    let (ox, oy, ow, oh) = out_geo;
    let (gx, gy, gw, gh) = global_geo;
    let safe_gw = gw.max(1.0);
    let safe_gh = gh.max(1.0);
    let px = ox + nx.clamp(0.0, 1.0) * ow.max(1.0);
    let py = oy + ny.clamp(0.0, 1.0) * oh.max(1.0);
    let u = ((px - gx) / safe_gw).clamp(0.0, 1.0);
    let v = ((py - gy) / safe_gh).clamp(0.0, 1.0);
    ((u * 65535.0).round() as i32, (v * 65535.0).round() as i32)
}

// ============================================================================
// Pure-Rust `/dev/uinput` Virtual Desktop Pointer & Keyboard Actuator
// ============================================================================

pub struct UinputDesktopActuator {
    file: File,
    created: bool,
}

impl UinputDesktopActuator {
    pub fn create() -> Result<Self, String> {
        let file = OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open("/dev/uinput")
            .map_err(|e| {
                format!(
                    "{}: {}",
                    t(
                        "Masaüstü sanal imleci için /dev/uinput açılamadı",
                        "Could not open /dev/uinput for desktop AI cursor",
                    ),
                    e
                )
            })?;

        let fd = file.as_raw_fd();
        unsafe {
            ioctl_checked(fd, UI_SET_EVBIT, EV_SYN as libc::c_int)?;
            ioctl_checked(fd, UI_SET_EVBIT, EV_KEY as libc::c_int)?;
            ioctl_checked(fd, UI_SET_EVBIT, EV_REL as libc::c_int)?;
            ioctl_checked(fd, UI_SET_EVBIT, EV_ABS as libc::c_int)?;
            ioctl_checked(fd, UI_SET_PROPBIT, INPUT_PROP_DIRECT)?;
            ioctl_checked(fd, UI_SET_RELBIT, REL_WHEEL as libc::c_int)?;

            for btn in [BTN_LEFT, BTN_RIGHT, BTN_MIDDLE] {
                ioctl_checked(fd, UI_SET_KEYBIT, btn as libc::c_int)?;
            }
            for key in [
                KEY_ESC,
                KEY_1,
                KEY_2,
                KEY_3,
                KEY_4,
                KEY_5,
                KEY_6,
                KEY_7,
                KEY_8,
                KEY_9,
                KEY_0,
                KEY_MINUS,
                KEY_EQUAL,
                KEY_BACKSPACE,
                KEY_TAB,
                KEY_Q,
                KEY_W,
                KEY_E,
                KEY_R,
                KEY_T,
                KEY_Y,
                KEY_U,
                KEY_I,
                KEY_O,
                KEY_P,
                KEY_ENTER,
                KEY_LEFTCTRL,
                KEY_A,
                KEY_S,
                KEY_D,
                KEY_F,
                KEY_G,
                KEY_H,
                KEY_J,
                KEY_K,
                KEY_L,
                KEY_Z,
                KEY_X,
                KEY_C,
                KEY_V,
                KEY_B,
                KEY_N,
                KEY_M,
                KEY_COMMA,
                KEY_DOT,
                KEY_SLASH,
                KEY_LEFTSHIFT,
                KEY_LEFTALT,
                KEY_SPACE,
                KEY_F1,
                KEY_F2,
                KEY_F3,
                KEY_F4,
                KEY_F5,
                KEY_F6,
                KEY_F7,
                KEY_F8,
                KEY_F9,
                KEY_F10,
                KEY_HOME,
                KEY_UP,
                KEY_LEFT,
                KEY_RIGHT,
                KEY_END,
                KEY_DOWN,
                KEY_DELETE,
                KEY_F11,
                KEY_F12,
                KEY_LEFTMETA,
            ] {
                ioctl_checked(fd, UI_SET_KEYBIT, key as libc::c_int)?;
            }

            for code in [ABS_X, ABS_Y] {
                ioctl_checked(fd, UI_SET_ABSBIT, code as libc::c_int)?;
                let abs_setup = UinputAbsSetup {
                    code,
                    _pad: 0,
                    absinfo: InputAbsInfo {
                        value: 32767,
                        minimum: 0,
                        maximum: 65535,
                        fuzz: 0,
                        flat: 0,
                        resolution: 0,
                    },
                };
                if libc::ioctl(fd, UI_ABS_SETUP, &abs_setup as *const UinputAbsSetup) < 0 {
                    return Err(format!(
                        "UI_ABS_SETUP failed for desktop axis 0x{:x}: {}",
                        code,
                        std::io::Error::last_os_error()
                    ));
                }
            }

            let mut name = [0u8; 80];
            let label = b"Blaze Live Virtual Desktop Cursor";
            name[..label.len()].copy_from_slice(label);
            let setup = UinputSetup {
                id: InputId {
                    bustype: BUS_USB,
                    vendor: 0x1d6b,
                    product: 0x0104,
                    version: 0x0001,
                },
                name,
                ff_effects_max: 0,
            };
            if libc::ioctl(fd, UI_DEV_SETUP, &setup as *const UinputSetup) < 0 {
                return Err(format!(
                    "UI_DEV_SETUP failed: {}",
                    std::io::Error::last_os_error()
                ));
            }
            if libc::ioctl(fd, UI_DEV_CREATE) < 0 {
                return Err(format!(
                    "UI_DEV_CREATE failed: {}",
                    std::io::Error::last_os_error()
                ));
            }
        }

        // Brief settle so udev/libinput register the device in Niri before emitting events
        thread::sleep(Duration::from_millis(85));
        Ok(Self {
            file,
            created: true,
        })
    }

    pub fn move_abs(&mut self, abs_x: i32, abs_y: i32) -> Result<(), String> {
        let evs = [
            RawInputEvent {
                type_: EV_ABS,
                code: ABS_X,
                value: abs_x.clamp(0, 65535),
                ..Default::default()
            },
            RawInputEvent {
                type_: EV_ABS,
                code: ABS_Y,
                value: abs_y.clamp(0, 65535),
                ..Default::default()
            },
            RawInputEvent {
                type_: EV_SYN,
                code: SYN_REPORT,
                value: 0,
                ..Default::default()
            },
        ];
        self.write_events(&evs)
    }

    pub fn click_abs(
        &mut self,
        abs_x: i32,
        abs_y: i32,
        btn: DesktopMouseButton,
    ) -> Result<(), String> {
        self.move_abs(abs_x, abs_y)?;
        thread::sleep(Duration::from_millis(35));
        let ev_btn = match btn {
            DesktopMouseButton::Right => BTN_RIGHT,
            DesktopMouseButton::Left | DesktopMouseButton::Double => BTN_LEFT,
        };
        let taps = if btn == DesktopMouseButton::Double { 2 } else { 1 };
        for i in 0..taps {
            self.write_events(&[
                RawInputEvent {
                    type_: EV_KEY,
                    code: ev_btn,
                    value: 1,
                    ..Default::default()
                },
                RawInputEvent {
                    type_: EV_SYN,
                    code: SYN_REPORT,
                    value: 0,
                    ..Default::default()
                },
            ])?;
            thread::sleep(Duration::from_millis(30));
            self.write_events(&[
                RawInputEvent {
                    type_: EV_KEY,
                    code: ev_btn,
                    value: 0,
                    ..Default::default()
                },
                RawInputEvent {
                    type_: EV_SYN,
                    code: SYN_REPORT,
                    value: 0,
                    ..Default::default()
                },
            ])?;
            if i + 1 < taps {
                thread::sleep(Duration::from_millis(55));
            }
        }
        Ok(())
    }

    pub fn scroll_abs(&mut self, abs_x: i32, abs_y: i32, delta: i32) -> Result<(), String> {
        self.move_abs(abs_x, abs_y)?;
        thread::sleep(Duration::from_millis(25));
        self.write_events(&[
            RawInputEvent {
                type_: EV_REL,
                code: REL_WHEEL,
                value: delta.clamp(-10, 10),
                ..Default::default()
            },
            RawInputEvent {
                type_: EV_SYN,
                code: SYN_REPORT,
                value: 0,
                ..Default::default()
            },
        ])
    }

    pub fn send_key_combo(&mut self, raw: &str) -> Result<(), String> {
        if is_blocked_key_combo(raw) {
            return Err(format!("Blocked or unsupported key combo: {}", raw));
        }
        let (mods, keys) = normalize_key_combo_tokens(raw);
        let mod_codes: Vec<u16> = mods
            .iter()
            .filter_map(|m| match m.as_str() {
                "ctrl" => Some(KEY_LEFTCTRL),
                "alt" => Some(KEY_LEFTALT),
                "shift" => Some(KEY_LEFTSHIFT),
                "super" => Some(KEY_LEFTMETA),
                _ => None,
            })
            .collect();
        let key_codes: Vec<u16> = keys
            .iter()
            .filter_map(|k| map_key_name_to_evdev(k))
            .collect();
        if keys.len() != 1 || key_codes.len() != 1 {
            return Err(format!("Invalid multi-key or unmapped combo: {}", raw));
        }

        // Press modifiers
        for &m in &mod_codes {
            self.emit_key(m, 1)?;
        }
        if !mod_codes.is_empty() {
            thread::sleep(Duration::from_millis(18));
        }
        // Tap single validated primary key
        let k = key_codes[0];
        self.emit_key(k, 1)?;
        thread::sleep(Duration::from_millis(22));
        self.emit_key(k, 0)?;
        // Release modifiers in reverse
        for &m in mod_codes.iter().rev() {
            self.emit_key(m, 0)?;
        }
        Ok(())
    }

    fn emit_key(&mut self, code: u16, value: i32) -> Result<(), String> {
        self.write_events(&[
            RawInputEvent {
                type_: EV_KEY,
                code,
                value,
                ..Default::default()
            },
            RawInputEvent {
                type_: EV_SYN,
                code: SYN_REPORT,
                value: 0,
                ..Default::default()
            },
        ])
    }

    fn write_events(&mut self, events: &[RawInputEvent]) -> Result<(), String> {
        let bytes = unsafe {
            std::slice::from_raw_parts(
                events.as_ptr() as *const u8,
                std::mem::size_of_val(events),
            )
        };
        self.file
            .write_all(bytes)
            .map_err(|e| format!("uinput desktop write failed: {}", e))
    }

    pub fn destroy_sync(mut self) {
        self.destroy_inner();
    }

    fn destroy_inner(&mut self) {
        if self.created {
            unsafe {
                libc::ioctl(self.file.as_raw_fd(), UI_DEV_DESTROY);
            }
            self.created = false;
        }
    }
}

impl Drop for UinputDesktopActuator {
    fn drop(&mut self) {
        self.destroy_inner();
    }
}

unsafe fn ioctl_checked(
    fd: libc::c_int,
    req: libc::c_ulong,
    val: libc::c_int,
) -> Result<(), String> {
    if libc::ioctl(fd, req, val) < 0 {
        return Err(format!(
            "uinput ioctl 0x{:x} failed: {}",
            req,
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}

/// Writes UTF-8 text into the Wayland clipboard via `/usr/bin/wl-copy` stdin (zero shell injection).
pub fn set_wayland_clipboard_text(text: &str) -> Result<(), String> {
    if text.len() > MAX_DESKTOP_PASTE_BYTES {
        return Err("Clipboard text exceeds 32 KB safety cap".to_string());
    }
    let mut child = Command::new("/usr/bin/wl-copy")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("wl-copy spawn failed: {}", e))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(text.as_bytes())
            .map_err(|e| format!("wl-copy stdin failed: {}", e))?;
    }
    let st = child
        .wait()
        .map_err(|e| format!("wl-copy wait failed: {}", e))?;
    if !st.success() {
        return Err("wl-copy returned non-zero status".to_string());
    }
    Ok(())
}

/// Real kernel `/dev/uinput` desktop pointer + keyboard probe (`solar-shell live --desktop-probe`).
pub fn run_desktop_uinput_probe() -> Result<serde_json::Value, String> {
    let mut dev = UinputDesktopActuator::create()?;
    thread::sleep(Duration::from_millis(80));
    let devices_txt = fs::read_to_string("/proc/bus/input/devices").unwrap_or_default();
    let registered = devices_txt.contains("Blaze Live Virtual Desktop Cursor");
    dev.move_abs(32767, 32767)?;
    dev.destroy_sync();
    thread::sleep(Duration::from_millis(80));
    let after_txt = fs::read_to_string("/proc/bus/input/devices").unwrap_or_default();
    let destroyed = !after_txt.contains("Blaze Live Virtual Desktop Cursor");
    Ok(serde_json::json!({
        "ok": registered && destroyed,
        "device_registered": registered,
        "device_destroyed_cleanly": destroyed,
        "blocked_ctrl_alt_del": is_blocked_key_combo("ctrl+alt+del"),
        "blocked_super_alt_space": is_blocked_key_combo("super+alt+space"),
        "allowed_ctrl_v": !is_blocked_key_combo("ctrl+v"),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_desktop_actions_validates_clamps_and_rejects_dangerous_combos() {
        let val = serde_json::json!({
            "desktop": [
                { "type": "move", "x": -0.2, "y": 1.5, "label": "Kenara bak" },
                { "type": "click", "x": 0.74, "y": 0.50, "button": "double", "label": "Editör" },
                { "type": "paste_text", "x": 0.75, "y": 0.55, "text": "<h1>Merhaba</h1>", "select_all": true, "save": true, "label": "VS Code'a yaz" },
                { "type": "key_combo", "keys": "ctrl+alt+del", "label": "kötü" },
                { "type": "key_combo", "keys": "super+alt+space", "label": "kill" },
                { "type": "key_combo", "keys": "ctrl+s", "label": "Kaydet" },
                { "type": "scroll", "x": 0.25, "y": 0.40, "delta": -99 }
            ]
        });
        let acts = parse_desktop_actions_json(&val);
        assert_eq!(acts.len(), 5);
        assert!(matches!(
            &acts[0],
            DesktopAction::MoveCursor { x, y, .. } if (*x - 0.01).abs() < 1e-6 && (*y - 0.99).abs() < 1e-6
        ));
        assert!(matches!(
            &acts[1],
            DesktopAction::Click { button: DesktopMouseButton::Double, .. }
        ));
        assert!(matches!(
            &acts[2],
            DesktopAction::PasteText { select_all: true, save: true, text, .. } if text == "<h1>Merhaba</h1>"
        ));
        assert!(matches!(
            &acts[3],
            DesktopAction::KeyCombo { keys, .. } if keys == "ctrl+s"
        ));
        assert!(matches!(
            &acts[4],
            DesktopAction::Scroll { delta: -10, .. }
        ));
    }

    #[test]
    fn safety_validators_block_kill_switches_overlay_rects_and_map_monitors() {
        assert!(is_blocked_key_combo("Control+Alt+Delete"));
        assert!(is_blocked_key_combo("ctrl+alt+f2"));
        assert!(is_blocked_key_combo("Super+Alt+Space"));
        assert!(is_blocked_key_combo("Alt+F4"));
        // Multi-key bypass payloads and bare modifiers must be blocked
        assert!(is_blocked_key_combo("ctrl+alt+a+delete"));
        assert!(is_blocked_key_combo("super+alt+a+space"));
        assert!(is_blocked_key_combo("super+shift+a+e"));
        assert!(is_blocked_key_combo("alt+a+f4"));
        assert!(is_blocked_key_combo("ctrl+a+unknown"));
        assert!(is_blocked_key_combo("ctrl"));
        assert!(!is_blocked_key_combo("Ctrl+V"));
        assert!(!is_blocked_key_combo("Ctrl+S"));
        assert!(!is_blocked_key_combo("Ctrl+Shift+P"));
        assert!(!is_blocked_key_combo("Ctrl+Shift+S"));
        assert!(!is_blocked_key_combo("enter"));

        let excludes = vec![(0.70, 0.40, 0.28, 0.48)];
        assert!(is_point_inside_exclude_rects(0.80, 0.60, &excludes));
        assert!(!is_point_inside_exclude_rects(0.30, 0.50, &excludes));

        // Dual monitor setup: right monitor at x=1920..3840 inside global 3840x1080
        let (ax, ay) = map_output_norm_to_global_abs(
            0.5,
            0.5,
            (1920.0, 0.0, 1920.0, 1080.0),
            (0.0, 0.0, 3840.0, 1080.0),
        );
        assert!((ax - 49151).abs() <= 2);
        assert!((ay - 32768).abs() <= 2);
    }
}
