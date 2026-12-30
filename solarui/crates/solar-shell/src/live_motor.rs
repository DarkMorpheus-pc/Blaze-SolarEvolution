// ==============================================================================
// Blaze AI Motion Live Companion — Phase 2 Motor Engine (`live_motor.rs`)
// ==============================================================================
// - Pure-Rust Linux `/dev/uinput` virtual Microsoft Xbox 360 Gamepad (`0x045e:0x028e`)
//   with zero new external C libraries or crates.
// - Hard anti-cheat safety blocklist (NTE, EAC, BattlEye, Vanguard, VAC, etc. NEVER
//   receive synthetic HID input) + explicit single-player sandbox allowlist
//   (BeamNG.drive, ETS2, ATS, Assetto Corsa, DiRT Rally, Minecraft, Stardew Valley).
// - System-1 20 Hz slew-rate limited actuator with dead-man decay-to-center fail-safe
//   and automatic stuck-against-wall reverse/counter-steer recovery.
// - Instant neutral release on Drop, focus loss, sensitive window, screen lock,
//   voice "dur/stop", or universal `Mod+Alt+Space` kill-switch.
// ==============================================================================

use crate::live_companion::{dhash_distance, LiveMotorAction, LiveMotorExecutor};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use solar_common::t;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// ============================================================================
// Exact Linux LP64 (x86_64/aarch64) Kernel uinput / evdev ABI Constants & Structs
// ============================================================================

const EV_SYN: u16 = 0x00;
const EV_KEY: u16 = 0x01;
const EV_ABS: u16 = 0x03;
const SYN_REPORT: u16 = 0x00;
const BUS_USB: u16 = 0x03;

const ABS_X: u16 = 0x00; // Left Stick X (Steering)
const ABS_Y: u16 = 0x01; // Left Stick Y
const ABS_Z: u16 = 0x02; // Left Trigger (Brake / Reverse)
const ABS_RX: u16 = 0x03; // Right Stick X (Camera)
const ABS_RY: u16 = 0x04; // Right Stick Y (Camera)
const ABS_RZ: u16 = 0x05; // Right Trigger (Throttle / Gas)
const ABS_HAT0X: u16 = 0x10; // D-Pad X
const ABS_HAT0Y: u16 = 0x11; // D-Pad Y

const BTN_SOUTH: u16 = 0x130; // A
const BTN_EAST: u16 = 0x131; // B (Handbrake / Back)
const BTN_X: u16 = 0x133; // X (Linux input-event-codes.h: BTN_X == BTN_NORTH == 0x133; Shift Down)
const BTN_Y: u16 = 0x134; // Y (Linux input-event-codes.h: BTN_Y == BTN_WEST == 0x134; Camera / Shift Up)
const BTN_TL: u16 = 0x136; // LB
const BTN_TR: u16 = 0x137; // RB
const BTN_SELECT: u16 = 0x13a; // Back / View (BeamNG Recover / Reset)
const BTN_START: u16 = 0x13b; // Start / Menu
const BTN_MODE: u16 = 0x13c; // Guide
const BTN_THUMBL: u16 = 0x13d; // LS Click
const BTN_THUMBR: u16 = 0x13e; // RS Click

const UI_DEV_CREATE: libc::c_ulong = 0x5501;
const UI_DEV_DESTROY: libc::c_ulong = 0x5502;
const UI_DEV_SETUP: libc::c_ulong = 0x405c5503;
const UI_ABS_SETUP: libc::c_ulong = 0x401c5504;
const UI_SET_EVBIT: libc::c_ulong = 0x40045564;
const UI_SET_KEYBIT: libc::c_ulong = 0x40045565;
const UI_SET_ABSBIT: libc::c_ulong = 0x40045567;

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

// Compile-time Linux LP64 (x86_64/aarch64) kernel ABI layout verification
const _: () = assert!(std::mem::size_of::<UinputSetup>() == 92);
const _: () = assert!(std::mem::size_of::<UinputAbsSetup>() == 28);
const _: () = assert!(std::mem::size_of::<InputAbsInfo>() == 24);
const _: () = assert!(std::mem::size_of::<RawInputEvent>() == 24);

// ============================================================================
// Anti-Cheat Hard Blocklist & Single-Player Sandbox Allowlist
// ============================================================================

/// Returns `true` for competitive online or kernel/user anti-cheat games where
/// synthetic `/dev/uinput` HID input MUST NEVER be permitted (Read-Only Co-Pilot only).
pub fn is_anticheat_hard_blocked(app_id: &str, title: &str) -> bool {
    let app_l = app_id.trim().to_ascii_lowercase();
    let title_l = title.trim().to_ascii_lowercase();

    const HARD_BLOCK_APPS: &[&str] = &[
        "steam_app_730",     // Counter-Strike 2 (VAC)
        "steam_app_252490",  // Rust (EAC)
        "steam_app_1172470", // Apex Legends (EAC)
        "steam_app_578080",  // PUBG (BattlEye)
        "steam_app_1085660", // Destiny 2 (BattlEye)
        "steam_app_359550",  // Rainbow Six Siege (BattlEye)
        "steam_app_1938090", // Call of Duty (Ricochet)
        "steam_app_2357570", // Overwatch 2
        "steam_app_2767030", // Marvel Rivals
        "steam_app_2073850", // The Finals (EAC)
        "valorant",
        "vanguard",
        "easyanticheat",
        "battleye",
        "genshinimpact",
        "starrail",
        "wutheringwaves",
        "neverness",
        "nte.exe",
        "fortnite",
        "roblox",
        "fivem",
    ];
    if HARD_BLOCK_APPS.iter().any(|b| app_l.contains(b)) {
        return true;
    }

    const HARD_BLOCK_TITLES: &[&str] = &[
        "neverness to everness",
        "valorant",
        "counter-strike",
        "apex legends",
        "fortnite",
        "easy anti-cheat",
        "battleye",
        "vanguard",
        "escape from tarkov",
        "genshin impact",
        "honkai: star rail",
        "wuthering waves",
        "league of legends",
        "call of duty",
        "pubg",
        "rainbow six",
        "destiny 2",
        "overwatch",
        "fivem",
        "gta online",
        "roblox",
    ];
    if title_l == "nte" {
        return true;
    }
    HARD_BLOCK_TITLES.iter().any(|b| title_l.contains(b))
}

/// Returns `Some(game_display_name)` strictly for allowlisted single-player / sandbox
/// games safe for virtual Xbox 360 controller driving (e.g., BeamNG.drive).
/// Hard-blocked anti-cheat games, unlisted `steam_app_*` titles, and non-game desktop
/// apps (browsers, IDEs, terminals, video players, Flatpaks) ALWAYS return `None`.
pub fn allowlisted_driver_game(app_id: &str, title: &str) -> Option<&'static str> {
    if is_anticheat_hard_blocked(app_id, title) {
        return None;
    }

    let app_l = app_id.trim().to_ascii_lowercase();
    let title_l = title.trim().to_ascii_lowercase();

    // 1. Exact Steam App IDs first; any OTHER `steam_app_*` MUST be rejected immediately
    //    so unlisted competitive/anti-cheat Steam games can NEVER spoof the allowlist via title.
    if app_l.starts_with("steam_app_") {
        return match app_l.as_str() {
            "steam_app_284160" => Some("BeamNG.drive"),
            "steam_app_227300" => Some("Euro Truck Simulator 2"),
            "steam_app_270880" => Some("American Truck Simulator"),
            "steam_app_244210" => Some("Assetto Corsa"),
            "steam_app_310560" | "steam_app_690790" => Some("DiRT Rally"),
            "steam_app_413150" => Some("Stardew Valley"),
            _ => None,
        };
    }

    // 2. Never falsely allowlist desktop browsers, IDEs, terminals, editors, media players,
    //    or Flatpak desktop apps displaying a game's name in a YouTube tab or file title.
    const NON_GAME_TOKENS: &[&str] = &[
        "firefox",
        "chromium",
        "google-chrome",
        "microsoft-edge",
        "brave",
        "vivaldi",
        "opera",
        "zen",
        "librewolf",
        "epiphany",
        "code",
        "vscodium",
        "cursor",
        "zed",
        "neovim",
        "nvim",
        "emacs",
        "jetbrains",
        "kitty",
        "alacritty",
        "foot",
        "wezterm",
        "ghostty",
        "konsole",
        "gnome-terminal",
        "ptyxis",
        "org.gnome.console",
        "org.gnome.texteditor",
        "org.gnome.showtime",
        "org.gnome.totem",
        "libreoffice",
        "mpv",
        "vlc",
        "obsproject",
        "nautilus",
        "dolphin",
        "solar-shell",
        "solar-settings",
        "firehub",
        "blaze-firehub",
        "discord",
        "vesktop",
        "telegram",
        "spotify",
        "steamwebhelper",
    ];
    if app_l == "steam"
        || app_l == "obs"
        || NON_GAME_TOKENS.iter().any(|ex| {
            app_l == *ex
                || app_l.contains(ex)
        })
    {
        return None;
    }

    // 3. Direct allowlisted game binary/app_id matches
    if app_l.contains("beamng") {
        return Some("BeamNG.drive");
    }
    if app_l.contains("minecraft") {
        return Some("Minecraft");
    }

    // 4. Title-based fallback is strictly restricted to genuine game-runner app_ids
    //    (`gamescope`, `.exe`, `wine`, `proton`, `lutris`, `heroic`, `java`/`lwjgl`)
    let is_game_runner = app_l == "gamescope"
        || app_l.contains("gamescope")
        || app_l.ends_with(".exe")
        || app_l.contains("wine")
        || app_l.contains("proton")
        || app_l.contains("lutris")
        || app_l.contains("heroic")
        || app_l.starts_with("org.lwjgl");
    if !is_game_runner {
        return None;
    }

    if title_l.contains("beamng.drive") || title_l == "beamng" {
        return Some("BeamNG.drive");
    }
    if title_l.contains("euro truck simulator 2") {
        return Some("Euro Truck Simulator 2");
    }
    if title_l.contains("american truck simulator") {
        return Some("American Truck Simulator");
    }
    if title_l.contains("assetto corsa") {
        return Some("Assetto Corsa");
    }
    if title_l.contains("dirt rally") {
        return Some("DiRT Rally");
    }
    if title_l.starts_with("minecraft") {
        return Some("Minecraft");
    }
    if title_l.contains("stardew valley") {
        return Some("Stardew Valley");
    }

    None
}

// ============================================================================
// Drive Command, Telemetry & Voice Reflex Parser
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DriveCommand {
    /// Steering: -1.0 (full left) .. 0.0 (straight) .. +1.0 (full right)
    pub steer: f32,
    /// Throttle / RT: 0.0 .. 1.0
    pub throttle: f32,
    /// Brake / Reverse / LT: 0.0 .. 1.0
    pub brake: f32,
    /// Handbrake (B button)
    pub handbrake: bool,
    /// Optional menu/navigation vertical stick (-1.0 .. 1.0)
    pub stick_y: f32,
    /// Optional D-pad nudge (dx, dy) in -1..=1
    pub dpad: Option<(i32, i32)>,
    /// Optional single-tap button ("a", "b", "x", "y", "reset", "camera", "shift_up", "shift_down", "start")
    pub button: Option<String>,
    /// Hold duration before soft inter-frame momentum bridge (clamped 400..=4000 ms)
    pub duration_ms: u64,
}

impl Default for DriveCommand {
    fn default() -> Self {
        Self {
            steer: 0.0,
            throttle: 0.0,
            brake: 0.0,
            handbrake: false,
            stick_y: 0.0,
            dpad: None,
            button: None,
            duration_ms: 900,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct DriveTelemetry {
    pub active: bool,
    pub game_name: String,
    pub goal: String,
    pub steer: f32,
    pub throttle: f32,
    pub brake: f32,
    pub handbrake: bool,
    pub stall_recovery: bool,
    pub frames_processed: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum InstantDriveOverride {
    StopDriving,
    EmergencyBrake,
    ResetVehicle,
    ChangeCamera,
    Nudge(DriveCommand),
}

/// Locale-safe Turkish + ASCII lowercase folding so uppercase Turkish voice/text
/// (`AŞAĞI`, `SÜRÜŞÜ DURDUR`, `KAMERAYI DEĞİŞTİR`, `ARACI SIFIRLA`, `DİREKSİYONU BIRAK`)
/// always normalizes identically to ASCII-folded patterns.
fn fold_tr_lower(s: &str) -> String {
    s.trim()
        .to_lowercase()
        .replace("i\u{307}", "i")
        .replace('ı', "i")
        .replace('ş', "s")
        .replace('ğ', "g")
        .replace('ü', "u")
        .replace('ö', "o")
        .replace('ç', "c")
}

/// Parses optional `"drive": {...}` object from `[BLAZE_LIVE_ACTIONS]` JSON safely,
/// clamping every axis and duration against malformed or out-of-range model output.
pub fn parse_drive_action_json(val: &serde_json::Value) -> Option<DriveCommand> {
    let obj = val.get("drive").and_then(|v| v.as_object())?;

    let read_f32 = |key: &str, lo: f32, hi: f32| -> f32 {
        obj.get(key)
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
            .map(|v| (v as f32).clamp(lo, hi))
            .unwrap_or(0.0)
    };

    let steer = read_f32("steer", -1.0, 1.0);
    let throttle = read_f32("throttle", 0.0, 1.0);
    let brake = read_f32("brake", 0.0, 1.0);
    let stick_y = read_f32("stick_y", -1.0, 1.0);
    let handbrake = obj
        .get("handbrake")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let duration_ms = obj
        .get("duration_ms")
        .and_then(|v| v.as_u64())
        .unwrap_or(1600)
        .clamp(400, 4000);

    let button = obj
        .get("button")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| {
            matches!(
                s.as_str(),
                "a" | "b"
                    | "x"
                    | "y"
                    | "lb"
                    | "rb"
                    | "start"
                    | "select"
                    | "reset"
                    | "camera"
                    | "shift_up"
                    | "shift_down"
            )
        });

    let dpad = obj.get("dpad").and_then(|v| v.as_str()).and_then(|dir| {
        match fold_tr_lower(dir).as_str() {
            "up" | "yukari" => Some((0, -1)),
            "down" | "asagi" => Some((0, 1)),
            "left" | "sol" => Some((-1, 0)),
            "right" | "sag" => Some((1, 0)),
            _ => None,
        }
    });

    Some(DriveCommand {
        steer,
        throttle,
        brake,
        handbrake,
        stick_y,
        dpad,
        button,
        duration_ms,
    })
}

/// Fast local Turkish/English voice & chat reflex parser while driving:
/// handles emergency stop, brake, reset vehicle, camera toggle, and instant nudges
/// in < 1 ms without waiting for a cloud/local VLM round-trip.
pub fn parse_instant_drive_override(text: &str) -> Option<InstantDriveOverride> {
    let lower = fold_tr_lower(
        text.trim()
            .trim_end_matches(|c: char| matches!(c, '.' | '!' | '?' | ',' | ';')),
    );
    if lower.is_empty() {
        return None;
    }

    if lower == "dur"
        || lower == "stop"
        || lower.contains("surusu durdur")
        || lower.contains("direksiyonu birak")
        || lower.contains("stop driving")
        || lower.contains("release wheel")
    {
        return Some(InstantDriveOverride::StopDriving);
    }

    if lower == "fren"
        || lower == "brake"
        || lower.contains("acil fren")
        || lower.contains("fren yap")
        || lower.contains("emergency brake")
    {
        return Some(InstantDriveOverride::EmergencyBrake);
    }

    if lower.contains("arabayi sifirla")
        || lower.contains("araci sifirla")
        || lower.contains("reset car")
        || lower.contains("reset vehicle")
    {
        return Some(InstantDriveOverride::ResetVehicle);
    }

    if lower.contains("kamerayi degistir") || lower.contains("change camera") {
        return Some(InstantDriveOverride::ChangeCamera);
    }

    if lower == "sola" || lower == "sola don" || lower == "turn left" {
        return Some(InstantDriveOverride::Nudge(DriveCommand {
            steer: -0.65,
            throttle: 0.35,
            duration_ms: 900,
            ..Default::default()
        }));
    }

    if lower == "saga" || lower == "saga don" || lower == "turn right" {
        return Some(InstantDriveOverride::Nudge(DriveCommand {
            steer: 0.65,
            throttle: 0.35,
            duration_ms: 900,
            ..Default::default()
        }));
    }

    None
}

// ============================================================================
// System-1 20 Hz Smooth Actuator + Dead-Man Fail-Safe + Stall Recovery
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AppliedAxes {
    pub steer: f32,
    pub throttle: f32,
    pub brake: f32,
    pub handbrake: bool,
    pub stick_y: f32,
    pub stall_recovery: bool,
}

pub struct SmoothDriveController {
    target: DriveCommand,
    target_expires_at: Instant,
    has_received_command: bool,
    current_steer: f32,
    current_throttle: f32,
    current_brake: f32,
    current_stick_y: f32,
    // Stuck-against-wall stall recovery tracker
    last_frame_dhash: Option<u64>,
    stagnant_since: Option<Instant>,
    recovery_until: Option<Instant>,
    recovery_steer: f32,
}

impl SmoothDriveController {
    pub fn new(now: Instant) -> Self {
        Self {
            target: DriveCommand::default(),
            target_expires_at: now,
            has_received_command: false,
            current_steer: 0.0,
            current_throttle: 0.0,
            current_brake: 0.0,
            current_stick_y: 0.0,
            last_frame_dhash: None,
            stagnant_since: None,
            recovery_until: None,
            recovery_steer: 0.55,
        }
    }

    pub fn set_target(&mut self, cmd: DriveCommand, now: Instant) {
        let dur = Duration::from_millis(cmd.duration_ms.clamp(400, 4000));
        self.target = cmd;
        self.target_expires_at = now + dur;
        self.has_received_command = true;
    }

    pub fn neutralize(&mut self, now: Instant) {
        self.target = DriveCommand::default();
        self.target_expires_at = now;
        self.has_received_command = false;
        self.current_steer = 0.0;
        self.current_throttle = 0.0;
        self.current_brake = 0.0;
        self.current_stick_y = 0.0;
        self.stagnant_since = None;
        self.recovery_until = None;
    }

    /// Feeds the latest screen frame dHash so we detect if the car is pinned against
    /// a wall/obstacle (throttle > 0.30 yet visual frame barely moves for >= 2.8s).
    pub fn record_frame_dhash(&mut self, dhash: u64, now: Instant) {
        if let Some(prev) = self.last_frame_dhash {
            let dist = dhash_distance(prev, dhash);
            if self.current_throttle > 0.30 && dist <= 2 {
                let start = *self.stagnant_since.get_or_insert(now);
                if now.saturating_duration_since(start) >= Duration::from_millis(2800) {
                    // Escape maneuver: reverse gently with opposite steer for 1.1s
                    self.recovery_steer = if self.current_steer >= 0.0 { -0.65 } else { 0.65 };
                    self.recovery_until = Some(now + Duration::from_millis(1100));
                    self.stagnant_since = None;
                }
            } else {
                self.stagnant_since = None;
            }
        }
        self.last_frame_dhash = Some(dhash);
    }

    /// Advances the 20 Hz slew-rate limited actuator by `dt_sec`.
    pub fn step(&mut self, dt_sec: f32, now: Instant) -> AppliedAxes {
        let dt = dt_sec.clamp(0.005, 0.25);

        // 1. Active stuck-wall escape recovery takes temporary priority
        if let Some(until) = self.recovery_until {
            if now < until {
                let steer_step = 4.0 * dt;
                let pedal_step = 5.0 * dt;
                self.current_steer = approach(self.current_steer, self.recovery_steer, steer_step);
                self.current_throttle = approach(self.current_throttle, 0.0, pedal_step);
                self.current_brake = approach(self.current_brake, 0.65, pedal_step); // LT reverses in BeamNG
                self.current_stick_y = 0.0;
                return AppliedAxes {
                    steer: self.current_steer,
                    throttle: self.current_throttle,
                    brake: self.current_brake,
                    handbrake: false,
                    stick_y: 0.0,
                    stall_recovery: true,
                };
            } else {
                self.recovery_until = None;
            }
        }

        // 2. 4-Stage Continuous Momentum Bridge & Dead-Man Fail-Safe Envelope:
        //    - Stage 1 (now <= expires): Hold exact commanded steering/pedals
        //    - Stage 2 (overdue < 2500ms): Soft VLM inter-frame bridge — relax steer to 35% and
        //      hold 72% forward momentum (no sudden stop-start stutter between frames!)
        //    - Stage 3 (2500ms <= overdue < 5500ms): Gentle coast & re-center to neutral
        //    - Stage 4 (5500ms <= overdue < 8500ms): Bounded dead-man handbrake stop if VLM stalled,
        //      then release back to neutral at >= 8500ms without engaging Arcade reverse gear!
        let (goal_steer, goal_throttle, goal_brake, goal_hb, goal_sy) =
            if !self.has_received_command {
                // Waiting for first VLM command after drive_start: hold pure neutral
                (0.0, 0.0, 0.0, false, 0.0)
            } else if now <= self.target_expires_at {
                (
                    self.target.steer,
                    self.target.throttle,
                    self.target.brake,
                    self.target.handbrake,
                    self.target.stick_y,
                )
            } else {
                let overdue = now.saturating_duration_since(self.target_expires_at);
                if overdue < Duration::from_millis(2500) {
                    let bridge_throttle =
                        if self.target.throttle > 0.05 && self.target.brake < 0.05 && !self.target.handbrake {
                            self.target.throttle * 0.72
                        } else {
                            0.0
                        };
                    (self.target.steer * 0.35, bridge_throttle, 0.0, false, 0.0)
                } else if overdue < Duration::from_millis(5500) {
                    (0.0, 0.0, 0.0, false, 0.0)
                } else if overdue < Duration::from_millis(8500) {
                    (0.0, 0.0, 0.0, true, 0.0)
                } else {
                    (0.0, 0.0, 0.0, false, 0.0)
                }
            };

        let max_steer_delta = 3.2 * dt;
        let max_pedal_delta = 4.2 * dt;
        self.current_steer = approach(self.current_steer, goal_steer, max_steer_delta);
        self.current_throttle = approach(self.current_throttle, goal_throttle, max_pedal_delta);
        self.current_brake = approach(self.current_brake, goal_brake, max_pedal_delta);
        self.current_stick_y = approach(self.current_stick_y, goal_sy, max_steer_delta);

        AppliedAxes {
            steer: self.current_steer,
            throttle: self.current_throttle,
            brake: self.current_brake,
            handbrake: goal_hb,
            stick_y: self.current_stick_y,
            stall_recovery: false,
        }
    }
}

fn approach(curr: f32, target: f32, max_delta: f32) -> f32 {
    let diff = target - curr;
    if diff.abs() <= max_delta {
        target
    } else {
        curr + diff.signum() * max_delta
    }
}

// ============================================================================
// Pure-Rust Linux `/dev/uinput` Virtual Microsoft Xbox 360 Controller
// ============================================================================

pub struct UinputGamepad {
    file: File,
    created: bool,
    last_handbrake: bool,
}

impl UinputGamepad {
    /// Creates a real Linux kernel virtual Microsoft X-Box 360 pad (`0x045e:0x028e`)
    /// recognized natively by BeamNG.drive (Native Vulkan & Steam Proton / SDL2).
    pub fn create() -> Result<Self, String> {
        let file = OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open("/dev/uinput")
            .map_err(|e| {
                format!(
                    "{}: {}",
                    t(
                        "/dev/uinput açılamadı (oturum yetkisi veya uinput modülü eksik olabilir)",
                        "Could not open /dev/uinput (check uinput module or seat uaccess rule)"
                    ),
                    e
                )
            })?;

        let fd = file.as_raw_fd();
        unsafe {
            ioctl_checked(fd, UI_SET_EVBIT, EV_KEY as libc::c_int)?;
            ioctl_checked(fd, UI_SET_EVBIT, EV_ABS as libc::c_int)?;
            ioctl_checked(fd, UI_SET_EVBIT, EV_SYN as libc::c_int)?;

            for btn in [
                BTN_SOUTH,
                BTN_EAST,
                BTN_X,
                BTN_Y,
                BTN_TL,
                BTN_TR,
                BTN_SELECT,
                BTN_START,
                BTN_MODE,
                BTN_THUMBL,
                BTN_THUMBR,
            ] {
                ioctl_checked(fd, UI_SET_KEYBIT, btn as libc::c_int)?;
            }

            let abs_specs: &[(u16, i32, i32, i32, i32)] = &[
                (ABS_X, -32768, 32767, 16, 128),
                (ABS_Y, -32768, 32767, 16, 128),
                (ABS_RX, -32768, 32767, 16, 128),
                (ABS_RY, -32768, 32767, 16, 128),
                (ABS_Z, 0, 255, 0, 0),
                (ABS_RZ, 0, 255, 0, 0),
                (ABS_HAT0X, -1, 1, 0, 0),
                (ABS_HAT0Y, -1, 1, 0, 0),
            ];
            for &(code, min_v, max_v, fuzz, flat) in abs_specs {
                ioctl_checked(fd, UI_SET_ABSBIT, code as libc::c_int)?;
                let abs_setup = UinputAbsSetup {
                    code,
                    _pad: 0,
                    absinfo: InputAbsInfo {
                        value: 0,
                        minimum: min_v,
                        maximum: max_v,
                        fuzz,
                        flat,
                        resolution: 0,
                    },
                };
                if libc::ioctl(fd, UI_ABS_SETUP, &abs_setup as *const UinputAbsSetup) < 0 {
                    return Err(format!(
                        "UI_ABS_SETUP failed for axis 0x{:x}: {}",
                        code,
                        std::io::Error::last_os_error()
                    ));
                }
            }

            let mut name = [0u8; 80];
            let label = b"Blaze Live Virtual Controller";
            name[..label.len()].copy_from_slice(label);
            let setup = UinputSetup {
                id: InputId {
                    bustype: BUS_USB,
                    vendor: 0x045e,  // Microsoft
                    product: 0x028e, // Xbox 360 Controller (universal SDL2/Proton mapping)
                    version: 0x0110,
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

        let mut gp = Self {
            file,
            created: true,
            last_handbrake: false,
        };
        gp.neutralize();
        Ok(gp)
    }

    fn emit_batch(&mut self, events: &[(u16, u16, i32)]) -> Result<(), String> {
        let mut buf: Vec<u8> = Vec::with_capacity((events.len() + 1) * std::mem::size_of::<RawInputEvent>());
        for &(type_, code, value) in events {
            let ev = RawInputEvent {
                tv_sec: 0,
                tv_usec: 0,
                type_,
                code,
                value,
            };
            let bytes = unsafe {
                std::slice::from_raw_parts(
                    (&ev as *const RawInputEvent) as *const u8,
                    std::mem::size_of::<RawInputEvent>(),
                )
            };
            buf.extend_from_slice(bytes);
        }
        let syn = RawInputEvent {
            tv_sec: 0,
            tv_usec: 0,
            type_: EV_SYN,
            code: SYN_REPORT,
            value: 0,
        };
        let syn_bytes = unsafe {
            std::slice::from_raw_parts(
                (&syn as *const RawInputEvent) as *const u8,
                std::mem::size_of::<RawInputEvent>(),
            )
        };
        buf.extend_from_slice(syn_bytes);
        self.file
            .write_all(&buf)
            .map_err(|e| format!("uinput write failed: {e}"))
    }

    pub fn apply_axes(&mut self, axes: AppliedAxes) -> Result<(), String> {
        let steer_i = (axes.steer.clamp(-1.0, 1.0) * 32767.0).round() as i32;
        let stick_y_i = (axes.stick_y.clamp(-1.0, 1.0) * 32767.0).round() as i32;
        let throttle_i = (axes.throttle.clamp(0.0, 1.0) * 255.0).round() as i32;
        let brake_i = (axes.brake.clamp(0.0, 1.0) * 255.0).round() as i32;
        let mut batch = vec![
            (EV_ABS, ABS_X, steer_i),
            (EV_ABS, ABS_Y, stick_y_i),
            (EV_ABS, ABS_RZ, throttle_i),
            (EV_ABS, ABS_Z, brake_i),
        ];
        // Only emit BTN_EAST (B) when handbrake state changes or is actively held,
        // so 20 Hz axis ticks never clip an 85ms `"b"` menu-back tap!
        if axes.handbrake != self.last_handbrake || axes.handbrake {
            batch.push((EV_KEY, BTN_EAST, i32::from(axes.handbrake)));
            self.last_handbrake = axes.handbrake;
        }
        self.emit_batch(&batch)
    }

    pub fn set_single_axis(&mut self, axis: &str, value: f32) -> Result<(), String> {
        let (code, raw) = match axis {
            "steer" => (ABS_X, (value.clamp(-1.0, 1.0) * 32767.0).round() as i32),
            "stick_y" => (ABS_Y, (value.clamp(-1.0, 1.0) * 32767.0).round() as i32),
            "throttle" => (ABS_RZ, (value.clamp(0.0, 1.0) * 255.0).round() as i32),
            "brake" => (ABS_Z, (value.clamp(0.0, 1.0) * 255.0).round() as i32),
            _ => return Err(format!("Unsupported axis '{axis}'")),
        };
        self.emit_batch(&[(EV_ABS, code, raw)])
    }

    pub fn set_dpad(&mut self, dx: i32, dy: i32) -> Result<(), String> {
        self.emit_batch(&[
            (EV_ABS, ABS_HAT0X, dx.clamp(-1, 1)),
            (EV_ABS, ABS_HAT0Y, dy.clamp(-1, 1)),
        ])
    }

    pub fn set_button(&mut self, name: &str, pressed: bool) -> Result<(), String> {
        let Some(code) = map_gamepad_button_code(name) else {
            return Err(format!("Unknown gamepad button '{name}'"));
        };
        self.emit_batch(&[(EV_KEY, code, i32::from(pressed))])
    }

    /// Immediately centers all sticks/triggers and releases every button.
    pub fn neutralize(&mut self) {
        self.last_handbrake = false;
        let _ = self.emit_batch(&[
            (EV_ABS, ABS_X, 0),
            (EV_ABS, ABS_Y, 0),
            (EV_ABS, ABS_RX, 0),
            (EV_ABS, ABS_RY, 0),
            (EV_ABS, ABS_Z, 0),
            (EV_ABS, ABS_RZ, 0),
            (EV_ABS, ABS_HAT0X, 0),
            (EV_ABS, ABS_HAT0Y, 0),
            (EV_KEY, BTN_SOUTH, 0),
            (EV_KEY, BTN_EAST, 0),
            (EV_KEY, BTN_X, 0),
            (EV_KEY, BTN_Y, 0),
            (EV_KEY, BTN_TL, 0),
            (EV_KEY, BTN_TR, 0),
            (EV_KEY, BTN_SELECT, 0),
            (EV_KEY, BTN_START, 0),
            (EV_KEY, BTN_MODE, 0),
            (EV_KEY, BTN_THUMBL, 0),
            (EV_KEY, BTN_THUMBR, 0),
        ]);
    }
}

impl Drop for UinputGamepad {
    fn drop(&mut self) {
        if self.created {
            self.neutralize();
            unsafe {
                libc::ioctl(self.file.as_raw_fd(), UI_DEV_DESTROY);
            }
            self.created = false;
        }
    }
}

unsafe fn ioctl_checked(
    fd: libc::c_int,
    req: libc::c_ulong,
    arg: libc::c_int,
) -> Result<(), String> {
    if libc::ioctl(fd, req, arg as libc::c_ulong) < 0 {
        return Err(format!(
            "uinput ioctl 0x{:x} failed: {}",
            req,
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}

pub fn map_gamepad_button_code(name: &str) -> Option<u16> {
    match name.trim().to_ascii_lowercase().as_str() {
        "a" | "south" | "confirm" => Some(BTN_SOUTH),
        "b" | "east" | "handbrake" | "back" => Some(BTN_EAST),
        // Linux evdev Xbox 360 ABI (`input-event-codes.h`): BTN_X == 0x133, BTN_Y == 0x134
        "x" | "west" | "shift_down" => Some(BTN_X),
        "y" | "north" | "camera" | "shift_up" => Some(BTN_Y),
        "lb" | "tl" => Some(BTN_TL),
        "rb" | "tr" => Some(BTN_TR),
        "select" | "reset" | "recover" => Some(BTN_SELECT),
        "start" | "menu" => Some(BTN_START),
        "mode" => Some(BTN_MODE),
        "ls" | "thumbl" => Some(BTN_THUMBL),
        "rs" | "thumbr" => Some(BTN_THUMBR),
        _ => None,
    }
}

// ============================================================================
// Phase 2 `LiveMotorExecutor` Implementation (`UinputMotorExecutor`)
// ============================================================================

pub struct UinputMotorExecutor {
    /// Wrapped in `Option` so `destroy_sync()` deterministically neutralizes & invokes
    /// `UI_DEV_DESTROY` immediately even if background async tasks hold stale `Arc` clones!
    gamepad: Arc<Mutex<Option<UinputGamepad>>>,
    /// Atomic focus/sensitive pause gate: when `true`, no non-zero axes, button presses,
    /// or D-pad presses can be emitted even from already-spawned async tasks.
    paused: AtomicBool,
}

impl UinputMotorExecutor {
    pub fn new() -> Result<Self, String> {
        let gp = UinputGamepad::create()?;
        Ok(Self {
            gamepad: Arc::new(Mutex::new(Some(gp))),
            paused: AtomicBool::new(false),
        })
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::SeqCst);
        if paused {
            self.neutralize_sync();
        }
    }

    pub fn apply_axes_sync(&self, axes: AppliedAxes) -> Result<(), String> {
        if self.paused.load(Ordering::SeqCst) {
            return Err("virtual controller paused".to_string());
        }
        let mut guard = self
            .gamepad
            .lock()
            .map_err(|_| "gamepad mutex poisoned".to_string())?;
        // Re-verify pause flag under mutex so concurrent `set_paused(true)` + `neutralize_sync()`
        // can never be overwritten by a racing `spawn_blocking` thread!
        if self.paused.load(Ordering::SeqCst) {
            return Err("virtual controller paused".to_string());
        }
        let Some(gp) = guard.as_mut() else {
            return Err("virtual controller destroyed".to_string());
        };
        gp.apply_axes(axes)
    }

    pub async fn tap_button_async(&self, name: &str) -> Result<(), String> {
        {
            if self.paused.load(Ordering::SeqCst) {
                return Err("virtual controller paused".to_string());
            }
            let mut guard = self
                .gamepad
                .lock()
                .map_err(|_| "gamepad mutex poisoned".to_string())?;
            if self.paused.load(Ordering::SeqCst) {
                return Err("virtual controller paused".to_string());
            }
            let Some(gp) = guard.as_mut() else {
                return Err("virtual controller destroyed".to_string());
            };
            gp.set_button(name, true)?;
        }
        tokio::time::sleep(Duration::from_millis(85)).await;
        {
            let mut guard = self
                .gamepad
                .lock()
                .map_err(|_| "gamepad mutex poisoned".to_string())?;
            let Some(gp) = guard.as_mut() else {
                return Ok(());
            };
            gp.set_button(name, false)
        }
    }

    pub async fn tap_dpad_async(&self, dx: i32, dy: i32) -> Result<(), String> {
        {
            if self.paused.load(Ordering::SeqCst) {
                return Err("virtual controller paused".to_string());
            }
            let mut guard = self
                .gamepad
                .lock()
                .map_err(|_| "gamepad mutex poisoned".to_string())?;
            if self.paused.load(Ordering::SeqCst) {
                return Err("virtual controller paused".to_string());
            }
            let Some(gp) = guard.as_mut() else {
                return Err("virtual controller destroyed".to_string());
            };
            gp.set_dpad(dx, dy)?;
        }
        tokio::time::sleep(Duration::from_millis(85)).await;
        {
            let mut guard = self
                .gamepad
                .lock()
                .map_err(|_| "gamepad mutex poisoned".to_string())?;
            let Some(gp) = guard.as_mut() else {
                return Ok(());
            };
            gp.set_dpad(0, 0)
        }
    }

    pub fn neutralize_sync(&self) {
        if let Ok(mut guard) = self.gamepad.lock() {
            if let Some(gp) = guard.as_mut() {
                gp.neutralize();
            }
        }
    }

    /// Immediately neutralizes, destroys `/dev/uinput` (`UI_DEV_DESTROY`), and closes the fd
    /// so no stale `Arc<UinputMotorExecutor>` clone can emit another HID event.
    pub fn destroy_sync(&self) {
        self.paused.store(true, Ordering::SeqCst);
        if let Ok(mut guard) = self.gamepad.lock() {
            if let Some(mut gp) = guard.take() {
                gp.neutralize();
                drop(gp);
            }
        }
    }
}

/// Self-test probe verifying real kernel `/dev/uinput` virtual Xbox 360 gamepad
/// registration, axis emission, neutralization, clean teardown on Drop, and
/// anti-cheat / allowlist safety invariants. Safe to run in QEMU or host terminal.
pub fn run_uinput_probe() -> Result<serde_json::Value, String> {
    let anticheat_blocked_nte =
        is_anticheat_hard_blocked("nte.exe", "Neverness to Everness")
            && allowlisted_driver_game("nte.exe", "Neverness to Everness").is_none();
    let beamng_allowlisted =
        allowlisted_driver_game("steam_app_284160", "BeamNG.drive") == Some("BeamNG.drive");

    let (device_registered, vendor_product_matched) = {
        let mut gp = UinputGamepad::create()?;
        std::thread::sleep(Duration::from_millis(120));
        let devices_txt = std::fs::read_to_string("/proc/bus/input/devices").unwrap_or_default();
        let reg = devices_txt.contains("Blaze Live Virtual Controller");
        let vp = devices_txt.contains("Vendor=045e Product=028e") && reg;
        gp.apply_axes(AppliedAxes {
            steer: 0.25,
            throttle: 0.30,
            brake: 0.0,
            handbrake: false,
            stick_y: 0.0,
            stall_recovery: false,
        })?;
        std::thread::sleep(Duration::from_millis(60));
        gp.neutralize();
        (reg, vp)
    };
    std::thread::sleep(Duration::from_millis(120));
    let devices_after = std::fs::read_to_string("/proc/bus/input/devices").unwrap_or_default();
    let device_destroyed_cleanly = !devices_after.contains("Blaze Live Virtual Controller");

    Ok(serde_json::json!({
        "ok": device_registered && vendor_product_matched && device_destroyed_cleanly && anticheat_blocked_nte && beamng_allowlisted,
        "device_registered": device_registered,
        "vendor_product_matched": vendor_product_matched,
        "device_destroyed_cleanly": device_destroyed_cleanly,
        "anticheat_blocked_nte": anticheat_blocked_nte,
        "beamng_allowlisted": beamng_allowlisted
    }))
}

#[async_trait]
impl LiveMotorExecutor for UinputMotorExecutor {
    fn name(&self) -> &'static str {
        "uinput_xbox360_v2"
    }

    fn is_read_only(&self) -> bool {
        false
    }

    async fn execute_action(&self, action: &LiveMotorAction) -> Result<(), String> {
        if self.paused.load(Ordering::SeqCst) {
            return Err("virtual controller paused".to_string());
        }
        let mut guard = self
            .gamepad
            .lock()
            .map_err(|_| "gamepad mutex poisoned".to_string())?;
        if self.paused.load(Ordering::SeqCst) {
            return Err("virtual controller paused".to_string());
        }
        let Some(gp) = guard.as_mut() else {
            return Err("virtual controller destroyed".to_string());
        };
        match action {
            LiveMotorAction::GamepadAxis { axis, value } => gp.set_single_axis(axis, *value),
            LiveMotorAction::GamepadButton { button, pressed } => gp.set_button(button, *pressed),
            LiveMotorAction::KeyPress { .. } => {
                Err("Raw keyboard injection disabled; use Xbox 360 gamepad axes/buttons".to_string())
            }
        }
    }
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anticheat_games_are_hard_blocked_and_beamng_is_allowlisted() {
        // Hard-blocked anti-cheat games MUST ALWAYS return None (including gamescope "NTE")
        assert!(is_anticheat_hard_blocked("steam_app_730", "Counter-Strike 2"));
        assert!(is_anticheat_hard_blocked("nte.exe", "Neverness to Everness"));
        assert!(is_anticheat_hard_blocked("gamescope", "NTE"));
        assert!(is_anticheat_hard_blocked("valorant.exe", "VALORANT"));
        assert!(is_anticheat_hard_blocked("steam_app_252490", "Rust"));
        assert_eq!(allowlisted_driver_game("nte.exe", "Neverness to Everness"), None);
        assert_eq!(allowlisted_driver_game("gamescope", "NTE"), None);
        assert_eq!(allowlisted_driver_game("steam_app_730", "Counter-Strike 2"), None);
        assert_eq!(allowlisted_driver_game("valorant", "BeamNG.drive spoof"), None);

        // Unlisted Steam/anti-cheat apps MUST NEVER bypass allowlist via title spoofing!
        assert_eq!(allowlisted_driver_game("steam_app_1245620", "BeamNG.drive"), None);
        assert_eq!(allowlisted_driver_game("steam_app_553850", "BeamNG.drive"), None);

        // Non-games (including Fedora 45 / Flatpak apps) MUST NOT be allowlisted even with BeamNG in title!
        assert_eq!(allowlisted_driver_game("code", "main.rs - VS Code"), None);
        assert_eq!(allowlisted_driver_game("firefox", "YouTube"), None);
        assert_eq!(
            allowlisted_driver_game("org.mozilla.firefox", "BeamNG.drive Crashes - YouTube"),
            None
        );
        assert_eq!(allowlisted_driver_game("com.brave.Browser", "BeamNG.drive - YouTube"), None);
        assert_eq!(allowlisted_driver_game("org.gnome.Ptyxis", "BeamNG.drive"), None);
        assert_eq!(allowlisted_driver_game("com.obsproject.Studio", "BeamNG.drive Recording"), None);
        assert_eq!(allowlisted_driver_game("org.gnome.TextEditor", "BeamNG.drive.txt"), None);
        assert_eq!(allowlisted_driver_game("libreoffice-writer", "BeamNG.drive notes"), None);
        assert_eq!(allowlisted_driver_game("steam", "BeamNG.drive - Steam"), None);
        assert_eq!(allowlisted_driver_game("foot", "BeamNG.drive"), None);

        // BeamNG.drive (Steam Proton, Native Linux, Gamescope) MUST be allowlisted
        assert_eq!(
            allowlisted_driver_game("steam_app_284160", "BeamNG.drive"),
            Some("BeamNG.drive")
        );
        assert_eq!(
            allowlisted_driver_game("BeamNG.drive.x64.exe", "BeamNG.drive - 0.35"),
            Some("BeamNG.drive")
        );
        assert_eq!(
            allowlisted_driver_game("gamescope", "BeamNG.drive"),
            Some("BeamNG.drive")
        );
        assert_eq!(
            allowlisted_driver_game("steam_app_227300", "Euro Truck Simulator 2"),
            Some("Euro Truck Simulator 2")
        );

        // Verify exact Linux evdev Xbox 360 ABI mapping (`BTN_X=0x133`, `BTN_Y=0x134`)
        assert_eq!(map_gamepad_button_code("x"), Some(0x133));
        assert_eq!(map_gamepad_button_code("shift_down"), Some(0x133));
        assert_eq!(map_gamepad_button_code("y"), Some(0x134));
        assert_eq!(map_gamepad_button_code("camera"), Some(0x134));
        assert_eq!(map_gamepad_button_code("shift_up"), Some(0x134));
    }

    #[test]
    fn parse_drive_action_json_clamps_axes_and_rejects_bad_buttons() {
        let val = serde_json::json!({
            "drive": {
                "steer": -2.5,
                "throttle": 1.8,
                "brake": -0.3,
                "handbrake": true,
                "duration_ms": 99999,
                "button": "reset",
                "dpad": "left"
            }
        });
        let cmd = parse_drive_action_json(&val).unwrap();
        assert_eq!(cmd.steer, -1.0);
        assert_eq!(cmd.throttle, 1.0);
        assert_eq!(cmd.brake, 0.0);
        assert!(cmd.handbrake);
        assert_eq!(cmd.duration_ms, 4000);
        assert_eq!(cmd.button.as_deref(), Some("reset"));
        assert_eq!(cmd.dpad, Some((-1, 0)));

        let bad_btn = serde_json::json!({
            "drive": { "steer": 0.2, "button": "alt_f4" }
        });
        let cmd2 = parse_drive_action_json(&bad_btn).unwrap();
        assert!(cmd2.button.is_none());
    }

    #[test]
    fn smooth_drive_controller_slews_decays_to_center_and_recovers_from_stall() {
        let t0 = Instant::now();
        let mut ctrl = SmoothDriveController::new(t0);

        // Before first command arrives (waiting on first VLM frame), hold pure neutral (no reverse!)
        let pre = ctrl.step(0.05, t0 + Duration::from_secs(3));
        assert_eq!(pre.steer, 0.0);
        assert_eq!(pre.throttle, 0.0);
        assert_eq!(pre.brake, 0.0);
        assert!(!pre.handbrake);

        ctrl.set_target(
            DriveCommand {
                steer: 1.0,
                throttle: 0.8,
                brake: 0.0,
                duration_ms: 500,
                ..Default::default()
            },
            t0,
        );

        // First 50ms tick MUST slew gradually, not jump instantaneously to 1.0
        let a1 = ctrl.step(0.05, t0 + Duration::from_millis(50));
        assert!(a1.steer > 0.0 && a1.steer < 0.30);
        assert!(a1.throttle > 0.0 && a1.throttle < 0.35);

        // Ramp up over 400ms
        let mut t = t0 + Duration::from_millis(50);
        for _ in 0..8 {
            t += Duration::from_millis(50);
            ctrl.step(0.05, t);
        }
        let peak = ctrl.step(0.05, t0 + Duration::from_millis(480));
        assert!(peak.steer > 0.8 && peak.throttle > 0.7);

        // Stage 2 (overdue = 800ms < 2500ms): soft VLM inter-frame bridge keeps ~72% momentum & relaxes steer (~0.35) without handbrake
        let mut t_bridge = t0 + Duration::from_millis(600);
        let mut bridged = peak;
        for _ in 0..14 {
            bridged = ctrl.step(0.05, t_bridge);
            t_bridge += Duration::from_millis(50);
        }
        assert!(bridged.steer > 0.20 && bridged.steer < 0.50, "expected relaxed steer ~0.35, got {}", bridged.steer);
        assert!(bridged.throttle > 0.45 && bridged.throttle < 0.68, "expected bridged throttle ~0.576, got {}", bridged.throttle);
        assert!(!bridged.handbrake);
        assert_eq!(bridged.brake, 0.0);

        // Stage 3 (overdue 2500..5500ms -> at 3.5s from t0, overdue=3000ms): gentle coast & re-center to 0
        let mut t_coast = t0 + Duration::from_millis(3100);
        let mut coasted = bridged;
        for _ in 0..12 {
            coasted = ctrl.step(0.05, t_coast);
            t_coast += Duration::from_millis(50);
        }
        assert!(coasted.steer.abs() < 0.05);
        assert!(coasted.throttle < 0.05);
        assert!(!coasted.handbrake);

        // Stage 4 (overdue 5500..8500ms -> at 6.5s from t0, overdue=6000ms): bounded handbrake stop (NOT LT reverse gear in BeamNG!)
        let deadman = ctrl.step(0.05, t0 + Duration::from_millis(6500));
        assert!(deadman.handbrake);
        assert_eq!(deadman.brake, 0.0);

        // After 8.5s overdue (9.5s from t0, overdue=9000ms) -> handbrake releases back to full neutral
        let released = ctrl.step(0.05, t0 + Duration::from_millis(9500));
        assert!(!released.handbrake);
        assert_eq!(released.brake, 0.0);

        // Stall recovery: throttle > 0.3 with unchanged dHash for >= 2.8s triggers reverse escape
        let ts = t0 + Duration::from_secs(5);
        ctrl.neutralize(ts);
        ctrl.set_target(
            DriveCommand {
                steer: 0.4,
                throttle: 0.7,
                duration_ms: 2500,
                ..Default::default()
            },
            ts,
        );
        // Ramp throttle above 0.3
        for i in 1..=5 {
            ctrl.step(0.05, ts + Duration::from_millis(i * 50));
        }
        ctrl.record_frame_dhash(0xAAAA_AAAA_AAAA_AAAA, ts + Duration::from_millis(300));
        ctrl.record_frame_dhash(0xAAAA_AAAA_AAAA_AAAA, ts + Duration::from_millis(400));
        ctrl.record_frame_dhash(0xAAAA_AAAA_AAAA_AAAA, ts + Duration::from_millis(3300));
        let rec = ctrl.step(0.05, ts + Duration::from_millis(3350));
        assert!(rec.stall_recovery);
        assert!(rec.brake > 0.0);
    }

    #[test]
    fn instant_voice_drive_overrides_parse_turkish_and_english() {
        assert_eq!(
            parse_instant_drive_override("dur"),
            Some(InstantDriveOverride::StopDriving)
        );
        assert_eq!(
            parse_instant_drive_override("Sürüşü durdur"),
            Some(InstantDriveOverride::StopDriving)
        );
        // Turkish uppercase folding (`İ/Ş/Ğ/Ü/Ö/Ç`)
        assert_eq!(
            parse_instant_drive_override("SÜRÜŞÜ DURDUR!"),
            Some(InstantDriveOverride::StopDriving)
        );
        assert_eq!(
            parse_instant_drive_override("DİREKSİYONU BIRAK."),
            Some(InstantDriveOverride::StopDriving)
        );
        assert!(matches!(
            parse_instant_drive_override("SAĞA DÖN"),
            Some(InstantDriveOverride::Nudge(cmd)) if cmd.steer > 0.0
        ));
        let tr_dpad = serde_json::json!({ "drive": { "dpad": "AŞAĞI" } });
        assert_eq!(parse_drive_action_json(&tr_dpad).unwrap().dpad, Some((0, 1)));
        assert_eq!(
            parse_instant_drive_override("KAMERAYI DEĞİŞTİR!"),
            Some(InstantDriveOverride::ChangeCamera)
        );
        assert_eq!(
            parse_instant_drive_override("ARACI SIFIRLA"),
            Some(InstantDriveOverride::ResetVehicle)
        );
        assert_eq!(
            parse_instant_drive_override("fren yap!"),
            Some(InstantDriveOverride::EmergencyBrake)
        );
        assert_eq!(
            parse_instant_drive_override("arabayı sıfırla"),
            Some(InstantDriveOverride::ResetVehicle)
        );
        assert_eq!(
            parse_instant_drive_override("kamerayı değiştir"),
            Some(InstantDriveOverride::ChangeCamera)
        );
        assert!(matches!(
            parse_instant_drive_override("sola dön"),
            Some(InstantDriveOverride::Nudge(cmd)) if cmd.steer < 0.0
        ));
    }

    #[tokio::test]
    async fn uinput_motor_executor_fails_closed_when_paused_or_destroyed() {
        let exec = UinputMotorExecutor {
            gamepad: Arc::new(Mutex::new(None)),
            paused: AtomicBool::new(true),
        };
        assert!(exec.apply_axes_sync(AppliedAxes::default()).is_err());
        assert!(exec.tap_button_async("a").await.is_err());
        assert!(exec.tap_dpad_async(1, 0).await.is_err());
        assert!(exec
            .execute_action(&LiveMotorAction::GamepadAxis {
                axis: "steer".to_string(),
                value: 0.5,
            })
            .await
            .is_err());

        // Even after unpausing, destroyed (`None`) handle MUST still fail closed
        exec.set_paused(false);
        assert!(exec.apply_axes_sync(AppliedAxes::default()).is_err());
        assert!(exec.tap_button_async("y").await.is_err());
        assert!(exec.tap_dpad_async(0, -1).await.is_err());
        assert!(exec
            .execute_action(&LiveMotorAction::GamepadButton {
                button: "reset".to_string(),
                pressed: true,
            })
            .await
            .is_err());

        // `destroy_sync()` re-arms paused flag cleanly and stays idempotent
        exec.destroy_sync();
        assert!(exec.paused.load(Ordering::SeqCst));
        assert!(exec.apply_axes_sync(AppliedAxes::default()).is_err());
    }
}
