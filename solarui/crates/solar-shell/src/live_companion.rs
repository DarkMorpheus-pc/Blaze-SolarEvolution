// ==============================================================================
// Blaze AI Motion — Live Companion Brain Daemon (`solar-shell live`)
// ==============================================================================
// - Single-instance user-private Unix socket (`$XDG_RUNTIME_DIR/solar/blaze-live.sock`, 0600)
//   with stale-socket recovery and idempotent `--stop` (bound to Mod+Alt+Space, NEVER Esc).
// - Enforces KVKK / Privacy consent pre-flight AND live `config.toml` hot-watch revocation.
// - Provider-agnostic Cloud + 100% Offline Local Ollama vision & voice pipeline.
// - Zero-disk RAM screen capture via `/usr/bin/grim -t jpeg -q 80 -` piped to stdout,
//   paired with avatar-masked 8x8 dHash across 3 vision modes:
//   EventDriven (default) | ContinuousSilent (3-frame RAM ring) | ContinuousProactive (cooldown + [NOOP] + preemption).
// - Strict sensitive-window auto-pause + strict Game-Only Read-Only Co-Pilot classifier
//   (never disables live coding on fullscreen IDEs, browsers, or creative tools).
// - Studio-parity `workspace_agent` / `agent_tools` approval cards right inside the floating bubble.
// - Phase 2 extension contract: `LiveMotorExecutor` trait + `ReadOnlyCoPilotExecutor`.
// ==============================================================================

use crate::agent_stream::LiveTurnEvent;
use crate::agent_tools::{
    apply_approved_file_proposal, launch_approved_command_in_terminal, PendingCommandProposal,
    PendingFileProposal,
};
use crate::ai_privacy::{check_ai_request_consent, AiConsentVerdict};
use crate::blazeai::{
    send_chat_completion_with_session_streaming, BlazeAiSecrets, ChatCompletionOutcome,
    ChatMessage, ChatRole, LocalMemoryStore,
};
use crate::live_desktop_control::{
    is_blocked_key_combo, is_point_inside_exclude_rects, map_output_norm_to_global_abs,
    parse_desktop_actions_json, run_desktop_uinput_probe, set_wayland_clipboard_text,
    DesktopAction, DesktopMouseButton, UinputDesktopActuator,
};
use crate::live_motor::{
    allowlisted_driver_game, is_anticheat_hard_blocked, parse_drive_action_json,
    parse_instant_drive_override, run_uinput_probe, AppliedAxes, DriveCommand,
    InstantDriveOverride, SmoothDriveController, UinputMotorExecutor,
};
use crate::studio_views::provider_display_name;
use crate::voice_pipeline::{
    base64_encode, ActiveRecording, VisionAttachment, VoiceSpeaker,
};
use anyhow::Result;
use async_trait::async_trait;
use chrono::Local;
use gdk_pixbuf::prelude::PixbufLoaderExt;
use niri_ipc::{Request, Response};
use serde::{Deserialize, Serialize};
use solar_common::{
    resolve_edge_aurora_palette, resolve_theme_tokens, t, ui_lang, CompanionExpression,
    EdgeAuroraPalette, LiveVisionMode, OmnibarConfig, SolarConfig,
};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use tokio::sync::{broadcast, mpsc};
use tracing::{info, warn};

const BLAZE_LIVE_OVERLAY_QML: &str = "/usr/share/quickshell/blaze-live/shell.qml";
const BLAZE_LIVE_EDGE_PULSE_QML: &str = "/usr/share/quickshell/blaze-live/edge_pulse.qml";
const MAX_SILENT_RING_FRAMES: usize = 3;
const DHASH_CHANGE_THRESHOLD: u32 = 5;

// ============================================================================
// Phase 2 Extension Contract: LiveMotorExecutor (Read-Only in Phase 1)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LiveMotorAction {
    GamepadAxis { axis: String, value: f32 },
    GamepadButton { button: String, pressed: bool },
    KeyPress { key: String, duration_ms: u32 },
}

#[async_trait]
pub trait LiveMotorExecutor: Send + Sync {
    fn name(&self) -> &'static str;
    fn is_read_only(&self) -> bool;
    async fn execute_action(&self, action: &LiveMotorAction) -> Result<(), String>;
}

/// Phase 1 safe executor: strictly read-only, never injects HID/uinput events.
#[derive(Debug, Default, Clone, Copy)]
pub struct ReadOnlyCoPilotExecutor;

#[async_trait]
impl LiveMotorExecutor for ReadOnlyCoPilotExecutor {
    fn name(&self) -> &'static str {
        "read_only_copilot_v1"
    }

    fn is_read_only(&self) -> bool {
        true
    }

    async fn execute_action(&self, _action: &LiveMotorAction) -> Result<(), String> {
        Err(t(
            "Faz 1 Salt-Okunur Co-Pilot etkin: oyunlara girdi enjeksiyonu kapalı.",
            "Phase 1 Read-Only Co-Pilot is active: HID input injection is disabled.",
        )
        .to_string())
    }
}

// ============================================================================
// Runtime Paths, Stale-Socket Hygiene & Process Safety
// ============================================================================

pub fn live_socket_path() -> PathBuf {
    solar_common::get_solar_runtime_dir().join("blaze-live.sock")
}

pub fn live_pid_path() -> PathBuf {
    solar_common::get_solar_runtime_dir().join("blaze-live.pid")
}

fn ensure_private_runtime_dir(path: &Path) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
    }
}

/// Sends a single JSON-line command to a running `solar-shell live` Unix socket and reads one line reply.
pub fn send_socket_command(
    sock_path: &Path,
    cmd_json: &serde_json::Value,
    timeout: Duration,
) -> std::io::Result<serde_json::Value> {
    let mut stream = UnixStream::connect(sock_path)?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let mut line = serde_json::to_string(cmd_json).map_err(std::io::Error::other)?;
    line.push('\n');
    stream.write_all(line.as_bytes())?;
    stream.flush()?;

    let mut reader = BufReader::new(stream);
    let mut reply_line = String::new();
    let n = reader.read_line(&mut reply_line)?;
    if n == 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "Empty reply from live socket",
        ));
    }
    serde_json::from_str(reply_line.trim())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

/// Checks whether a live daemon is actively serving `sock_path`.
/// If a stale/dead socket file exists on disk, unlinks it cleanly and returns `false`.
pub fn check_or_clean_stale_socket(sock_path: &Path) -> bool {
    if !sock_path.exists() {
        return false;
    }
    match send_socket_command(
        sock_path,
        &serde_json::json!({ "cmd": "ping" }),
        Duration::from_millis(350),
    ) {
        Ok(val) if val.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) => true,
        _ => {
            let _ = fs::remove_file(sock_path);
            false
        }
    }
}

/// Best-effort synchronous stop helper (idempotent, safe to call from GameZone entry or `Mod+Alt+Space`).
pub fn stop_live_companion_sync() {
    let sock = live_socket_path();
    let pid_file = live_pid_path();
    stop_live_companion_at(&sock, &pid_file);
}

pub fn stop_live_companion_at(sock_path: &Path, pid_path: &Path) {
    if sock_path.exists() {
        let _ = send_socket_command(
            sock_path,
            &serde_json::json!({ "cmd": "shutdown" }),
            Duration::from_millis(400),
        );
        for _ in 0..12 {
            if !sock_path.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    if let Ok(raw_pid) = fs::read_to_string(pid_path) {
        if let Ok(pid) = raw_pid.trim().parse::<i32>() {
            if pid > 1 && pid != std::process::id() as i32 {
                // Verify PID really belongs to `solar-shell live --daemon` before sending SIGTERM
                let cmdline = fs::read_to_string(format!("/proc/{}/cmdline", pid))
                    .unwrap_or_default()
                    .replace('\0', " ");
                if cmdline.contains("solar-shell")
                    && cmdline.contains("live")
                    && cmdline.contains("--daemon")
                {
                    unsafe {
                        libc::kill(pid, libc::SIGTERM);
                    }
                    std::thread::sleep(Duration::from_millis(120));
                }
            }
        }
    }

    // Clean up any stale socket/pid files if the process is gone
    if !check_or_clean_stale_socket(sock_path) {
        let _ = fs::remove_file(sock_path);
        let _ = fs::remove_file(pid_path);
    }
}

// ============================================================================
// Pure Testable Classifiers, Masked dHash, Action Parser & Proactive Gate
// ============================================================================

/// Returns `true` when the focused window is a password manager, authentication prompt,
/// or private/incognito browser window where `grim` screen capture MUST pause automatically.
pub fn is_sensitive_window(app_id: &str, title: &str, extra_blocklist: &[String]) -> bool {
    let app_l = app_id.trim().to_ascii_lowercase();
    let title_l = title.trim().to_ascii_lowercase();

    const SENSITIVE_APPS: &[&str] = &[
        "keepassxc",
        "bitwarden",
        "1password",
        "enpass",
        "gnome-keyring",
        "seahorse",
        "polkit",
        "policykit",
        "gcr-prompter",
        "pinentry",
        "ssh-askpass",
        "kwallet",
        "proton-pass",
        "protonpass",
    ];
    if SENSITIVE_APPS.iter().any(|s| app_l.contains(s)) {
        return true;
    }

    const SENSITIVE_TITLES: &[&str] = &[
        "private browsing",
        "incognito",
        "inprivate",
        "gizli pencere",
        "gizli sekme",
        "gizli tarama",
        "password manager",
        "şifre yöneticisi",
        "sifre yoneticisi",
        "parola yöneticisi",
        "parola yoneticisi",
        "authentication required",
        "kimlik doğrulama",
        "kimlik dogrulama",
    ];
    if SENSITIVE_TITLES.iter().any(|s| title_l.contains(s)) {
        return true;
    }

    for extra in extra_blocklist {
        let token = extra.trim().to_ascii_lowercase();
        if token.len() >= 2 && (app_l.contains(&token) || title_l.contains(&token)) {
            return true;
        }
    }

    false
}

/// Strict game-only classifier for Read-Only Co-Pilot mode.
/// NEVER triggers on fullscreen IDEs, terminals, browsers, or creative tools (`code`, `zed`,
/// `neovim`, `kitty`, `firefox`, `chromium`, `godot`, `unity`, `unreal`, `blender`, etc.)
/// so Live Mode keeps full live coding & debugging capabilities there.
pub fn is_game_copilot_window(app_id: &str, title: &str, fullscreen: bool) -> bool {
    let app_l = app_id.trim().to_ascii_lowercase();
    let title_l = title.trim().to_ascii_lowercase();

    if app_l.is_empty() && title_l.is_empty() {
        return false;
    }

    const NON_GAME_EXCLUDED: &[&str] = &[
        "code",
        "vscodium",
        "zed",
        "neovim",
        "nvim",
        "emacs",
        "jetbrains",
        "intellij",
        "clion",
        "rustrover",
        "pycharm",
        "goland",
        "webstorm",
        "kitty",
        "alacritty",
        "foot",
        "wezterm",
        "ghostty",
        "konsole",
        "gnome-terminal",
        "firefox",
        "chromium",
        "google-chrome",
        "brave",
        "vivaldi",
        "zen",
        "librewolf",
        "godot",
        "unity",
        "unreal",
        "blender",
        "gimp",
        "krita",
        "inkscape",
        "kdenlive",
        "obs",
        "libreoffice",
        "nautilus",
        "dolphin",
        "solar-shell",
        "solar-settings",
        "firehub",
        "blaze-firehub",
        "mpv",
        "vlc",
    ];
    if NON_GAME_EXCLUDED.iter().any(|ex| {
        app_l == *ex
            || app_l.ends_with(&format!(".{ex}"))
            || app_l.starts_with(&format!("{ex}-"))
            || app_l.starts_with(&format!("{ex}."))
            || app_l.contains("jetbrains-")
            || app_l.contains("org.mozilla.firefox")
            || app_l.contains("com.google.chrome")
            || app_l.contains("org.blender.blender")
            || app_l.contains("dev.zed.zed")
    }) {
        return false;
    }

    if app_l.starts_with("steam_app_")
        || app_l == "gamescope"
        || app_l.contains("gamescope")
        || app_l.ends_with(".exe")
        || app_l.contains("wine")
        || app_l.contains("proton")
        || app_l.contains("beamng")
        || app_l.contains("lutris")
        || app_l.contains("heroic")
        || app_l.contains("retroarch")
        || app_l.contains("rpcs3")
        || app_l.contains("pcsx2")
        || app_l.contains("yuzu")
        || app_l.contains("ryujinx")
        || app_l.contains("cemu")
        || app_l.contains("minecraft")
    {
        return true;
    }

    if fullscreen
        && (title_l.contains("beamng")
            || title_l.contains("counter-strike")
            || title_l.contains("cyberpunk")
            || title_l.contains("elden ring")
            || title_l.contains("neverness to everness")
            || app_l.contains("game"))
    {
        return true;
    }

    false
}

/// Computes a 64-bit horizontal-gradient dHash over an RGB buffer (`rgb.len() >= w * h * 3`),
/// masking out any normalized `(x, y, rw, rh)` rectangles (avatar + chat bubble) with neutral
/// luminance `128` so companion movement NEVER causes false frame-change triggers.
pub fn compute_masked_dhash(
    rgb: &[u8],
    w: u32,
    h: u32,
    exclude_rects: &[(f64, f64, f64, f64)],
) -> u64 {
    if w == 0 || h == 0 || rgb.len() < (w as usize).saturating_mul(h as usize).saturating_mul(3) {
        return 0;
    }

    let mut grid = [128u16; 9 * 8];
    for gy in 0..8usize {
        let ny = (gy as f64 + 0.5) / 8.0;
        let py = ((ny * (h as f64)).floor() as u32).min(h - 1);
        for gx in 0..9usize {
            let nx = (gx as f64 + 0.5) / 9.0;
            let masked = exclude_rects.iter().any(|&(rx, ry, rw, rh)| {
                rw > 0.0 && rh > 0.0 && nx >= rx && nx <= rx + rw && ny >= ry && ny <= ry + rh
            });
            if masked {
                grid[gy * 9 + gx] = 128;
                continue;
            }
            let px = ((nx * (w as f64)).floor() as u32).min(w - 1);
            let idx = ((py as usize) * (w as usize) + (px as usize)) * 3;
            let r = rgb[idx] as u16;
            let g = rgb[idx + 1] as u16;
            let b = rgb[idx + 2] as u16;
            // Fast ITU-R BT.601 luma
            grid[gy * 9 + gx] = (r * 77 + g * 150 + b * 29) >> 8;
        }
    }

    let mut hash: u64 = 0;
    for gy in 0..8usize {
        for gx in 0..8usize {
            let left = grid[gy * 9 + gx];
            let right = grid[gy * 9 + gx + 1];
            if left > right {
                hash |= 1u64 << (gy * 8 + gx);
            }
        }
    }
    hash
}

pub fn dhash_distance(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedMoveTarget {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedPointTarget {
    pub x: f64,
    pub y: f64,
    pub label: String,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParsedLiveReply {
    pub clean_text: String,
    pub move_target: Option<ParsedMoveTarget>,
    pub point_target: Option<ParsedPointTarget>,
    pub expression: Option<String>,
    pub drive_cmd: Option<DriveCommand>,
    pub drive_alert: Option<String>,
    pub desktop_actions: Vec<DesktopAction>,
    pub is_noop: bool,
}

fn is_known_expression(expr: &str) -> Option<&'static str> {
    let lower = expr.trim().to_ascii_lowercase();
    for variant in CompanionExpression::ALL {
        if variant.as_str() == lower {
            return Some(variant.as_str());
        }
    }
    None
}

/// Parses optional `[BLAZE_LIVE_ACTIONS]{...}[/BLAZE_LIVE_ACTIONS]` tags and `[NOOP]`
/// markers emitted by Cloud or local Ollama models, clamping all coordinates safely,
/// validating expressions, and stripping all internal tags from display/TTS text.
pub fn parse_live_actions(raw: &str) -> ParsedLiveReply {
    const OPEN_TAG: &str = "[BLAZE_LIVE_ACTIONS]";
    const CLOSE_TAG: &str = "[/BLAZE_LIVE_ACTIONS]";

    let mut result = ParsedLiveReply::default();
    let mut cleaned = String::with_capacity(raw.len());
    let mut cursor = 0usize;

    while cursor < raw.len() {
        if let Some(rel_start) = raw[cursor..].find(OPEN_TAG) {
            let abs_start = cursor + rel_start;
            cleaned.push_str(&raw[cursor..abs_start]);
            let body_start = abs_start + OPEN_TAG.len();
            if let Some(rel_end) = raw[body_start..].find(CLOSE_TAG) {
                let body = raw[body_start..body_start + rel_end].trim();
                apply_live_action_json(body, &mut result);
                cursor = body_start + rel_end + CLOSE_TAG.len();
            } else {
                // Unclosed tag (e.g. truncated local model output): try parsing trailing JSON safely, always strip tag.
                let body = raw[body_start..].trim();
                apply_live_action_json(body, &mut result);
                cursor = raw.len();
            }
        } else {
            cleaned.push_str(&raw[cursor..]);
            break;
        }
    }

    // Strip bare `[NOOP]` tokens (case-insensitive)
    let trimmed_clean = cleaned.trim();
    if trimmed_clean.eq_ignore_ascii_case("[noop]") {
        result.is_noop = true;
        result.clean_text.clear();
        return result;
    }
    if trimmed_clean.contains("[NOOP]") || trimmed_clean.contains("[noop]") {
        let stripped = trimmed_clean
            .replace("[NOOP]", "")
            .replace("[noop]", "")
            .trim()
            .to_string();
        if stripped.is_empty() {
            result.is_noop = true;
        }
        result.clean_text = stripped;
        return result;
    }

    result.clean_text = trimmed_clean.to_string();
    result
}

fn apply_live_action_json(json_str: &str, out: &mut ParsedLiveReply) {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str) else {
        return;
    };
    if val.get("noop").and_then(|v| v.as_bool()).unwrap_or(false) {
        out.is_noop = true;
    }
    if let Some(mv) = val.get("move").and_then(|v| v.as_object()) {
        if let (Some(x), Some(y)) = (
            mv.get("x").and_then(|v| v.as_f64()),
            mv.get("y").and_then(|v| v.as_f64()),
        ) {
            if x.is_finite() && y.is_finite() {
                out.move_target = Some(ParsedMoveTarget {
                    x: x.clamp(0.05, 0.95),
                    y: y.clamp(0.05, 0.95),
                });
            }
        }
    }
    if let Some(pt) = val.get("point").and_then(|v| v.as_object()) {
        if let (Some(x), Some(y)) = (
            pt.get("x").and_then(|v| v.as_f64()),
            pt.get("y").and_then(|v| v.as_f64()),
        ) {
            if x.is_finite() && y.is_finite() {
                let label = pt
                    .get("label")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .chars()
                    .take(64)
                    .collect::<String>();
                let duration_ms = pt
                    .get("duration_ms")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(5500)
                    .clamp(1500, 12_000);
                out.point_target = Some(ParsedPointTarget {
                    x: x.clamp(0.02, 0.98),
                    y: y.clamp(0.02, 0.98),
                    label,
                    duration_ms,
                });
            }
        }
    }
    if let Some(expr) = val.get("expression").and_then(|v| v.as_str()) {
        if let Some(valid) = is_known_expression(expr) {
            out.expression = Some(valid.to_string());
        }
    }
    if let Some(dcmd) = parse_drive_action_json(&val) {
        out.drive_cmd = Some(dcmd);
    }
    if let Some(alert) = val
        .get("alert")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        out.drive_alert = Some(alert.chars().take(140).collect());
    }
    let desktop = parse_desktop_actions_json(&val);
    if !desktop.is_empty() {
        out.desktop_actions = desktop;
    }
}

/// Cooldown + user-turn preemption gate for ContinuousProactive mode.
pub struct ProactiveGate {
    last_proactive_at: Mutex<Option<Instant>>,
    cooldown_secs: AtomicU64,
    turn_generation: AtomicU64,
}

impl ProactiveGate {
    pub fn new(cooldown_secs: u64) -> Self {
        Self {
            last_proactive_at: Mutex::new(None),
            cooldown_secs: AtomicU64::new(cooldown_secs.clamp(5, 120)),
            turn_generation: AtomicU64::new(1),
        }
    }

    pub fn set_cooldown_secs(&self, secs: u64) {
        self.cooldown_secs.store(secs.clamp(5, 120), Ordering::SeqCst);
    }

    pub fn current_generation(&self) -> u64 {
        self.turn_generation.load(Ordering::SeqCst)
    }

    /// Immediately preempts any in-flight proactive inference when the user speaks or types.
    pub fn bump_user_generation(&self) -> u64 {
        self.turn_generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn can_trigger(&self, now: Instant) -> bool {
        let cd = Duration::from_secs(self.cooldown_secs.load(Ordering::SeqCst));
        let guard = self.last_proactive_at.lock().unwrap();
        match *guard {
            None => true,
            Some(prev) => now.saturating_duration_since(prev) >= cd,
        }
    }

    /// Accepts a proactive reply ONLY if it is non-NOOP, non-empty, and no user turn
    /// bumped `turn_generation` while proactive inference was running.
    pub fn accept_proactive_result(
        &self,
        started_generation: u64,
        parsed: &ParsedLiveReply,
        now: Instant,
    ) -> bool {
        if self.current_generation() != started_generation {
            return false;
        }
        if parsed.is_noop || parsed.clean_text.trim().is_empty() {
            return false;
        }
        if let Ok(mut guard) = self.last_proactive_at.lock() {
            *guard = Some(now);
        }
        true
    }
}

// ============================================================================
// Wallpaper-Aware Material You Edge Aurora Palette & One-Shot Pulse
// ============================================================================

/// Extracts a vibrant dominant RGB seed from a wallpaper image on disk via `gdk-pixbuf`
/// (48x48 downscale) when no live shell palette JSON exists (e.g. fresh We10X or custom wallpaper).
fn extract_wallpaper_seed_argb(wallpaper_path: &str) -> Option<u32> {
    let trimmed = wallpaper_path.trim();
    if trimmed.is_empty() || !Path::new(trimmed).is_file() {
        return None;
    }
    let pixbuf = gdk_pixbuf::Pixbuf::from_file_at_scale(trimmed, 48, 48, false).ok()?;
    let w = pixbuf.width() as usize;
    let h = pixbuf.height() as usize;
    let n_ch = pixbuf.n_channels() as usize;
    let rowstride = pixbuf.rowstride() as usize;
    if n_ch < 3 || w == 0 || h == 0 {
        return None;
    }
    let pixels = unsafe { pixbuf.pixels() };

    // Pick highest-scoring chromatic bucket (12 hue buckets weighted by saturation & mid-luminance)
    let mut bucket_score = [0.0f64; 12];
    let mut bucket_rgb = [(0.0f64, 0.0f64, 0.0f64); 12];
    let mut bucket_w = [0.0f64; 12];

    for y in 0..h {
        for x in 0..w {
            let off = y * rowstride + x * n_ch;
            if off + 2 >= pixels.len() {
                continue;
            }
            let r = pixels[off] as f64;
            let g = pixels[off + 1] as f64;
            let b = pixels[off + 2] as f64;
            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let delta = max_c - min_c;
            if delta < 18.0 || max_c < 35.0 || min_c > 235.0 {
                continue;
            }
            let sat = delta / max_c.max(1.0);
            let hue = if (max_c - r).abs() < f64::EPSILON {
                60.0 * (((g - b) / delta).rem_euclid(6.0))
            } else if (max_c - g).abs() < f64::EPSILON {
                60.0 * (((b - r) / delta) + 2.0)
            } else {
                60.0 * (((r - g) / delta) + 4.0)
            };
            let bucket = ((hue / 30.0).floor() as usize).min(11);
            let weight = sat * sat;
            bucket_score[bucket] += weight;
            bucket_rgb[bucket].0 += r * weight;
            bucket_rgb[bucket].1 += g * weight;
            bucket_rgb[bucket].2 += b * weight;
            bucket_w[bucket] += weight;
        }
    }

    let best = (0..12)
        .max_by(|&a, &b| {
            bucket_score[a]
                .partial_cmp(&bucket_score[b])
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .filter(|&idx| bucket_w[idx] > 0.5)?;

    let r = (bucket_rgb[best].0 / bucket_w[best]).round().clamp(0.0, 255.0) as u32;
    let g = (bucket_rgb[best].1 / bucket_w[best]).round().clamp(0.0, 255.0) as u32;
    let b = (bucket_rgb[best].2 / bucket_w[best]).round().clamp(0.0, 255.0) as u32;
    Some(0xFF00_0000 | (r << 16) | (g << 8) | b)
}

pub fn resolve_live_edge_aurora_palette(cfg: &SolarConfig) -> EdgeAuroraPalette {
    // Active shell's own Material You JSON comes first for Noctalia / Caelestia / end4-pC;
    // for We10X and SolarNative (which write no Material You JSON), sample the active wallpaper
    // directly before falling back to other shells' cached JSONs.
    if !matches!(
        cfg.shell.engine,
        solar_common::ShellEngine::We10x | solar_common::ShellEngine::SolarNative
    ) {
        if let Ok(home) = std::env::var("HOME") {
            let hp = PathBuf::from(home);
            let active_shell_json = match cfg.shell.engine {
                solar_common::ShellEngine::Noctalia => hp.join(".config/noctalia/colors.json"),
                solar_common::ShellEngine::Caelestia => hp.join(".local/state/caelestia/scheme.json"),
                solar_common::ShellEngine::End4Pc | solar_common::ShellEngine::IiP3drovfx => {
                    hp.join(".local/state/quickshell/user/generated/colors.json")
                }
                solar_common::ShellEngine::We10x | solar_common::ShellEngine::SolarNative => {
                    unreachable!()
                }
            };
            if let Ok(raw) = fs::read_to_string(&active_shell_json) {
                if let Some(palette) = EdgeAuroraPalette::parse_shell_palette_json(&raw) {
                    return palette;
                }
            }
        }
    }

    // Sample the active wallpaper image directly for authentic Material You harmony
    let wp_candidate = if cfg.shell.engine == solar_common::ShellEngine::We10x
        && !cfg.shell.we10x_wallpaper.trim().is_empty()
    {
        cfg.shell.we10x_wallpaper.as_str()
    } else {
        cfg.display.wallpaper.as_str()
    };
    if let Some(seed_argb) = extract_wallpaper_seed_argb(wp_candidate) {
        return EdgeAuroraPalette::from_seed_argb(seed_argb);
    }

    resolve_edge_aurora_palette(cfg)
}

fn env_non_empty(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn pick_wayland_display_from_entries<I>(entries: I) -> Option<String>
where
    I: IntoIterator<Item = String>,
{
    let mut socks: Vec<String> = entries
        .into_iter()
        .filter(|n| n.starts_with("wayland-") && !n.ends_with(".lock"))
        .collect();
    socks.sort_by(|a, b| {
        let num_a = a
            .strip_prefix("wayland-")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(u32::MAX);
        let num_b = b
            .strip_prefix("wayland-")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(u32::MAX);
        num_a.cmp(&num_b).then_with(|| a.cmp(b))
    });
    socks.into_iter().next()
}

/// Builds a `Command` targeting Fedora's ABI-verified Quickshell binary
/// (via `solar_wallpaper::find_quickshell_binary()`) with legacy F44 Qt6/Caelestia
/// `LD_LIBRARY_PATH` / `QT_PLUGIN_PATH` / `QML*_IMPORT_PATH` overrides stripped so
/// both fresh ISOs and upgraded BlazeOS systems never crash on `Qt_6_PRIVATE_API`.
fn build_live_quickshell_command(qml_path: &str) -> Command {
    let qs_bin = crate::solar_wallpaper::find_quickshell_binary();
    let uid = solar_common::current_uid();
    let rt_dir = env_non_empty("XDG_RUNTIME_DIR").unwrap_or_else(|| format!("/run/user/{}", uid));

    let mut cmd = Command::new(&qs_bin);
    cmd.env_remove("LD_LIBRARY_PATH")
        .env_remove("QT_PLUGIN_PATH")
        .env_remove("QT_QPA_PLATFORM_PLUGIN_PATH")
        .env_remove("QML2_IMPORT_PATH")
        .env_remove("QML_IMPORT_PATH")
        .env("QT_QPA_PLATFORM", "wayland")
        .env("QS_NO_RELOAD_POPUP", "1")
        .env("QS_DROP_EXPENSIVE_FONTS", "1")
        .env(
            "XCURSOR_THEME",
            env_non_empty("XCURSOR_THEME").unwrap_or_else(|| "Moga-Cursor".to_string()),
        )
        .env(
            "XCURSOR_SIZE",
            env_non_empty("XCURSOR_SIZE").unwrap_or_else(|| "32".to_string()),
        )
        .env("XDG_RUNTIME_DIR", &rt_dir)
        .args(["-p", qml_path]);

    if let Some(wd) = env_non_empty("WAYLAND_DISPLAY") {
        cmd.env("WAYLAND_DISPLAY", wd);
    } else if let Ok(rd) = fs::read_dir(&rt_dir) {
        let names = rd
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned());
        if let Some(sock) = pick_wayland_display_from_entries(names) {
            cmd.env("WAYLAND_DISPLAY", sock);
        }
    }
    cmd
}

/// Normalizes an `OmnibarConfig` for low-latency real-time Live Mode inference:
/// - Forces fast direct single-model execution (`AiBrainMode::Auto` + `auto_subagents_enabled = false`)
///   so Studio's multi-stage `Hybrid` / `MiMo+DeepSeek` model-swapping NEVER hijacks Live Mode
///   or causes VRAM-spilled CPU thrashing.
/// - Disables workspace tools in Game Co-Pilot / Active Driving / Proactive background ticks.
pub fn prepare_live_effective_config(
    base: &OmnibarConfig,
    allow_agent_tools: bool,
    allow_web_research: bool,
) -> OmnibarConfig {
    let mut eff = base.clone();
    eff.subagent_router.active_brain = solar_common::AiBrainMode::Auto;
    eff.subagent_router.auto_subagents_enabled = false;
    if !allow_agent_tools {
        eff.ai_agent_tools_enabled = false;
    }
    if !allow_web_research {
        eff.ai_web_research_enabled = false;
    }
    eff
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveProviderTogglePlan {
    SwitchToLocal {
        model: String,
        clear_custom_base_url: bool,
    },
    SwitchToCloud {
        model: String,
        clear_custom_base_url: bool,
    },
    BlockedMissingKey,
    BlockedConsent,
}

/// Pure planner for 1-click Cloud <-> Local provider toggling from the Live bubble:
/// - Switching to Local Ollama ALWAYS clears any non-loopback `ai_custom_base_url`
///   and resets non-Ollama / cloud model IDs to `"qwen3.5:4b"` so `is_current_provider_cloud()`
///   reliably flips to `false` and traffic never leaks to a stale remote URL.
/// - Switching to Cloud Gemini enforces KVKK `CloudAndLocal` consent and non-empty API key,
///   clearing any custom base URL so requests target Gemini's official endpoint cleanly.
pub fn plan_live_provider_toggle(
    cfg: &OmnibarConfig,
    secrets: &BlazeAiSecrets,
) -> LiveProviderTogglePlan {
    if cfg.is_current_provider_cloud() {
        let clear_custom_base_url = !cfg.ai_custom_base_url.trim().is_empty()
            && (cfg.ai_provider != solar_common::BlazeAiProvider::Ollama
                || !solar_common::is_loopback_http_url(&cfg.ai_custom_base_url));
        let trimmed_model = cfg.ai_model.trim();
        let lower_model = trimmed_model.to_ascii_lowercase();
        let looks_cloud_model = trimmed_model.is_empty()
            || lower_model.starts_with("gemini-")
            || lower_model.starts_with("models/")
            || lower_model.starts_with("gpt-")
            || lower_model.starts_with("claude-")
            || lower_model.starts_with("o1-")
            || lower_model.starts_with("o3-")
            || lower_model.starts_with("o4-");
        let model = if cfg.ai_provider == solar_common::BlazeAiProvider::Ollama
            && !looks_cloud_model
        {
            trimmed_model.to_string()
        } else {
            "qwen3.5:4b".to_string()
        };
        LiveProviderTogglePlan::SwitchToLocal {
            model,
            clear_custom_base_url,
        }
    } else if !cfg.allows_cloud_ai() {
        LiveProviderTogglePlan::BlockedConsent
    } else if secrets
        .key_for(solar_common::BlazeAiProvider::Gemini)
        .trim()
        .is_empty()
    {
        LiveProviderTogglePlan::BlockedMissingKey
    } else {
        LiveProviderTogglePlan::SwitchToCloud {
            model: solar_common::BlazeAiProvider::Gemini
                .default_model()
                .to_string(),
            clear_custom_base_url: !cfg.ai_custom_base_url.trim().is_empty(),
        }
    }
}

pub fn apply_live_provider_toggle_plan(
    cfg: &mut OmnibarConfig,
    plan: &LiveProviderTogglePlan,
) -> bool {
    match plan {
        LiveProviderTogglePlan::SwitchToLocal {
            model,
            clear_custom_base_url,
        } => {
            cfg.ai_provider = solar_common::BlazeAiProvider::Ollama;
            cfg.ai_model = model.clone();
            if *clear_custom_base_url {
                cfg.ai_custom_base_url.clear();
            }
            true
        }
        LiveProviderTogglePlan::SwitchToCloud {
            model,
            clear_custom_base_url,
        } => {
            cfg.ai_provider = solar_common::BlazeAiProvider::Gemini;
            cfg.ai_model = model.clone();
            if *clear_custom_base_url {
                cfg.ai_custom_base_url.clear();
            }
            true
        }
        LiveProviderTogglePlan::BlockedMissingKey | LiveProviderTogglePlan::BlockedConsent => false,
    }
}

/// Stateful preview filter for live token streaming in the floating QML bubble:
/// - Holds back trailing partial prefixes of `[BLAZE_LIVE_ACTIONS` and `[NOOP]` so raw control
///   tags never flicker token-by-token on screen.
/// - Resets cleanly on `LiveTurnEvent::AnswerReset` (after tool steps or resilient fallback).
#[derive(Debug, Default)]
pub struct LiveStreamPreviewFilter {
    acc: String,
    suppressed: bool,
    last_emitted: String,
}

impl LiveStreamPreviewFilter {
    pub fn reset(&mut self) -> String {
        self.acc.clear();
        self.suppressed = false;
        self.last_emitted.clear();
        String::new()
    }

    pub fn is_suppressed(&self) -> bool {
        self.suppressed
    }

    pub fn push_delta(&mut self, delta: &str) -> Option<String> {
        if self.suppressed || delta.is_empty() {
            return None;
        }
        self.acc.push_str(delta);

        // ASCII case-folding preserves exact UTF-8 byte offsets for ASCII tags.
        let upper = self.acc.to_ascii_uppercase();
        let tag_idx = [upper.find("[BLAZE_LIVE_ACTIONS"), upper.find("[NOOP]")]
            .into_iter()
            .flatten()
            .min();
        if let Some(idx) = tag_idx {
            self.acc.truncate(idx);
            self.suppressed = true;
            let preview = self.acc.trim().to_string();
            if preview != self.last_emitted || preview.is_empty() {
                self.last_emitted = preview.clone();
                return Some(preview);
            }
            return None;
        }

        // Hold back trailing partial prefixes of `[BLAZE_LIVE_ACTIONS` or `[NOOP]`
        let visible = if let Some(br) = self.acc.rfind('[') {
            let tail_upper = self.acc[br..].to_ascii_uppercase();
            if "[BLAZE_LIVE_ACTIONS".starts_with(&tail_upper) || "[NOOP]".starts_with(&tail_upper)
            {
                &self.acc[..br]
            } else {
                &self.acc[..]
            }
        } else {
            &self.acc[..]
        };

        let preview = visible.trim().to_string();
        if preview == self.last_emitted {
            return None;
        }
        self.last_emitted = preview.clone();
        Some(preview)
    }
}

/// Prepares the cloned session history passed into `send_chat_completion_with_session_streaming`:
/// - For user turns (`replace_trailing_user = true`), swaps the trailing cloned `ChatRole::User`
///   content with `augmented_prompt` so `memory_store` preserves raw user text while the LLM ALWAYS
///   receives Live context even when `ai_prompt_enhancer_enabled == false`, AND `latest_prompt`
///   can remain raw `user_text` so archetype classification never misreads Live prompt wording.
/// - For proactive ticks (`replace_trailing_user = false`), drops any dangling trailing `User`
///   turn (e.g. from a failed prior turn) and appends the proactive prompt cleanly.
pub fn prepare_live_history_for_turn(
    mut history: Vec<ChatMessage>,
    augmented_prompt: String,
    replace_trailing_user: bool,
) -> Vec<ChatMessage> {
    if replace_trailing_user {
        if let Some(last) = history.last_mut().filter(|m| m.role == ChatRole::User) {
            last.content = augmented_prompt;
            return history;
        }
    } else {
        while history.last().is_some_and(|m| m.role == ChatRole::User) {
            history.pop();
        }
    }

    history.push(ChatMessage {
        role: ChatRole::User,
        content: augmented_prompt,
        timestamp: String::new(),
        speaker_name: "User".to_string(),
        character_id: None,
        model_tag: String::new(),
        suggested_actions: Vec::new(),
        thinking_text: String::new(),
        file_proposals: Vec::new(),
        web_links: Vec::new(),
        command_proposals: Vec::new(),
        tool_steps: Vec::new(),
        plan_cards: Vec::new(),
        subagent_steps: Vec::new(),
        generated_images: Vec::new(),
        attached_image_count: 0,
        changed_files: Vec::new(),
        grill_cards: Vec::new(),
        character_learnings: Vec::new(),
        duration_secs: 0,
        cyber_findings: Vec::new(),
        cyber_audit_summary: String::new(),
        cyber_evidence_count: 0,
    });
    history
}

/// Triggers the wallpaper-themed Material You Edge Aurora perimeter bloom once.
/// Used by BOTH Blaze AI Motion (`omnibar.rs`) launch and `solar-shell live --edge-pulse`.
/// Respects `cfg.omnibar.ai_edge_glow_animation` (default `true`; toggleable OFF in Settings).
pub fn trigger_edge_aurora_pulse() {
    let cfg = SolarConfig::load();
    if !cfg.omnibar.ai_edge_glow_animation {
        return;
    }

    let palette = resolve_live_edge_aurora_palette(&cfg);
    let sock = live_socket_path();
    // If Live Companion overlay is already running, reuse its existing overlay window (zero extra process!)
    if sock.exists() {
        let req = serde_json::json!({
            "cmd": "edge_aurora",
            "primary": palette.primary,
            "secondary": palette.secondary,
            "tertiary": palette.tertiary,
            "container": palette.container,
        });
        if send_socket_command(&sock, &req, Duration::from_millis(250)).is_ok() {
            return;
        }
    }

    if !Path::new(BLAZE_LIVE_EDGE_PULSE_QML).is_file() {
        return;
    }

    let active_output = query_niri_focused_output_sync().unwrap_or_default();
    if let Ok(mut child) = build_live_quickshell_command(BLAZE_LIVE_EDGE_PULSE_QML)
        .env("BLAZE_AURORA_PRIMARY", &palette.primary)
        .env("BLAZE_AURORA_SECONDARY", &palette.secondary)
        .env("BLAZE_AURORA_TERTIARY", &palette.tertiary)
        .env("BLAZE_AURORA_CONTAINER", &palette.container)
        .env("BLAZE_AURORA_OUTPUT", &active_output)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        // Reap the short-lived child in a background thread so long-lived hosts never accumulate zombies
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

// ============================================================================
// Zero-Disk RAM Screen Capture (`grim` stdout pipe + `gdk-pixbuf` decode)
// ============================================================================

#[derive(Debug, Clone)]
pub struct CapturedFrame {
    pub vision: VisionAttachment,
    pub dhash: u64,
    pub captured_at: Instant,
}

/// Captures the active Wayland monitor directly into RAM via `/usr/bin/grim -t jpeg -q 80 -`
/// (NEVER writes a screenshot file to disk), downscales to <= 1280px wide if needed,
/// computes an avatar-masked 8x8 dHash, and returns a `VisionAttachment`.
pub fn capture_output_to_ram_jpeg(
    output_name: Option<&str>,
    exclude_rects: &[(f64, f64, f64, f64)],
) -> Result<CapturedFrame, String> {
    capture_output_to_ram_jpeg_max_width(output_name, exclude_rects, 1280)
}

/// Masks normalized `(x, y, rw, rh)` UI overlay rectangles directly in a packed RGB buffer
/// before JPEG encoding so Vision LLMs never read back their own floating Live chat bubble
/// and fall into a self-echo repetition loop.
pub fn mask_exclude_rects_in_rgb(
    rgb: &mut [u8],
    w: u32,
    h: u32,
    exclude_rects: &[(f64, f64, f64, f64)],
) {
    if w == 0 || h == 0 || exclude_rects.is_empty() {
        return;
    }
    let expected = (w as usize).saturating_mul(h as usize).saturating_mul(3);
    if rgb.len() < expected {
        return;
    }
    for &(rx, ry, rw, rh) in exclude_rects {
        if rw <= 0.0 || rh <= 0.0 {
            continue;
        }
        let x0 = ((rx.clamp(0.0, 1.0) * (w as f64)).floor() as u32).min(w);
        let y0 = ((ry.clamp(0.0, 1.0) * (h as f64)).floor() as u32).min(h);
        let x1 = (((rx + rw).clamp(0.0, 1.0) * (w as f64)).ceil() as u32).min(w);
        let y1 = (((ry + rh).clamp(0.0, 1.0) * (h as f64)).ceil() as u32).min(h);
        for y in y0..y1 {
            let row_off = (y as usize) * (w as usize) * 3;
            for x in x0..x1 {
                let off = row_off + (x as usize) * 3;
                rgb[off] = 18;
                rgb[off + 1] = 22;
                rgb[off + 2] = 30;
            }
        }
    }
}

pub fn capture_output_to_ram_jpeg_max_width(
    output_name: Option<&str>,
    exclude_rects: &[(f64, f64, f64, f64)],
    max_width: i32,
) -> Result<CapturedFrame, String> {
    let mut cmd = Command::new("/usr/bin/grim");
    if let Some(out) = output_name.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.args(["-o", out]);
    }
    let output = cmd
        .args(["-t", "jpeg", "-q", "80", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| {
            format!(
                "{}: {}",
                t(
                    "Ekran yakalama (grim) başlatılamadı",
                    "Could not start screen capture (grim)"
                ),
                e
            )
        })?;

    if !output.status.success() || output.stdout.is_empty() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "{}: {}",
            t("Ekran görüntüsü alınamadı", "Screen capture failed"),
            stderr.trim()
        ));
    }

    let raw_jpeg = output.stdout;
    let loader = gdk_pixbuf::PixbufLoader::with_mime_type("image/jpeg")
        .map_err(|e| format!("PixbufLoader init error: {e}"))?;
    loader
        .write(&raw_jpeg)
        .map_err(|e| format!("PixbufLoader write error: {e}"))?;
    loader
        .close()
        .map_err(|e| format!("PixbufLoader close error: {e}"))?;
    let pixbuf = loader
        .pixbuf()
        .ok_or_else(|| "Decoded pixbuf is empty".to_string())?;

    let clamp_w = max_width.clamp(320, 1920);
    let (final_pb, jpeg_bytes) = if pixbuf.width() > clamp_w {
        let target_w = clamp_w;
        let target_h = ((pixbuf.height() as f64) * (clamp_w as f64 / pixbuf.width() as f64))
            .round()
            .max(1.0) as i32;
        let scaled = pixbuf
            .scale_simple(target_w, target_h, gdk_pixbuf::InterpType::Bilinear)
            .unwrap_or(pixbuf);
        let reencoded = scaled
            .save_to_bufferv("jpeg", &[("quality", "78")])
            .unwrap_or(raw_jpeg);
        (scaled, reencoded)
    } else {
        (pixbuf, raw_jpeg)
    };

    // Pack tight RGB slice for `compute_masked_dhash`
    let w = final_pb.width().max(1) as u32;
    let h = final_pb.height().max(1) as u32;
    let n_ch = final_pb.n_channels().max(3) as usize;
    let rowstride = final_pb.rowstride() as usize;
    let pixels = unsafe { final_pb.pixels() };
    let mut rgb = Vec::with_capacity((w as usize) * (h as usize) * 3);
    for y in 0..(h as usize) {
        for x in 0..(w as usize) {
            let off = y * rowstride + x * n_ch;
            if off + 2 < pixels.len() {
                rgb.push(pixels[off]);
                rgb.push(pixels[off + 1]);
                rgb.push(pixels[off + 2]);
            } else {
                rgb.extend_from_slice(&[0, 0, 0]);
            }
        }
    }

    let dhash = compute_masked_dhash(&rgb, w, h, exclude_rects);
    let final_jpeg = if !exclude_rects.is_empty() {
        let mut masked_rgb = rgb;
        mask_exclude_rects_in_rgb(&mut masked_rgb, w, h, exclude_rects);
        let masked_pb = gdk_pixbuf::Pixbuf::from_bytes(
            &gtk4::glib::Bytes::from_owned(masked_rgb),
            gdk_pixbuf::Colorspace::Rgb,
            false,
            8,
            w as i32,
            h as i32,
            (w as i32) * 3,
        );
        masked_pb
            .save_to_bufferv("jpeg", &[("quality", "78")])
            .unwrap_or(jpeg_bytes)
    } else {
        jpeg_bytes
    };
    Ok(CapturedFrame {
        vision: VisionAttachment {
            mime_type: "image/jpeg".to_string(),
            base64_data: base64_encode(&final_jpeg),
            width: w as i32,
            height: h as i32,
        },
        dhash,
        captured_at: Instant::now(),
    })
}

// ============================================================================
// Niri Compositor & Lock-Screen Inspection Helpers
// ============================================================================

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct NiriFocusSnapshot {
    focused_output: String,
    app_id: String,
    title: String,
    fullscreen: bool,
    screen_locked: bool,
}

fn query_niri_focused_output_sync() -> Option<String> {
    let sock_path = solar_niri::find_niri_socket().ok()?;
    let mut stream = UnixStream::connect(sock_path).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
    let mut req = serde_json::to_string(&Request::FocusedOutput).ok()?;
    req.push('\n');
    stream.write_all(req.as_bytes()).ok()?;
    stream.flush().ok()?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let reply: niri_ipc::Reply = serde_json::from_str(line.trim()).ok()?;
    if let Ok(Response::FocusedOutput(Some(out))) = reply {
        return Some(out.name);
    }
    None
}

fn query_niri_output_and_global_geometry(
    active_out: &str,
) -> ((f64, f64, f64, f64), (f64, f64, f64, f64)) {
    let fallback = ((0.0, 0.0, 1920.0, 1080.0), (0.0, 0.0, 1920.0, 1080.0));
    let Ok(sock_path) = solar_niri::find_niri_socket() else {
        return fallback;
    };
    let Ok(mut stream) = UnixStream::connect(sock_path) else {
        return fallback;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
    let Ok(mut req) = serde_json::to_string(&Request::Outputs) else {
        return fallback;
    };
    req.push('\n');
    if stream.write_all(req.as_bytes()).is_err() || stream.flush().is_err() {
        return fallback;
    }
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return fallback;
    }
    let Ok(Ok(Response::Outputs(outputs))) = serde_json::from_str::<niri_ipc::Reply>(line.trim())
    else {
        return fallback;
    };

    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut target_geo: Option<(f64, f64, f64, f64)> = None;
    let mut first_geo: Option<(f64, f64, f64, f64)> = None;

    for (name, out) in &outputs {
        if let Some(ref l) = out.logical {
            let geo = (l.x as f64, l.y as f64, l.width.max(1) as f64, l.height.max(1) as f64);
            min_x = min_x.min(geo.0);
            min_y = min_y.min(geo.1);
            max_x = max_x.max(geo.0 + geo.2);
            max_y = max_y.max(geo.1 + geo.3);
            if first_geo.is_none() {
                first_geo = Some(geo);
            }
            if !active_out.is_empty() && name == active_out {
                target_geo = Some(geo);
            }
        }
    }

    let Some(first) = first_geo else {
        return fallback;
    };
    let out_geo = target_geo.unwrap_or(first);
    let global_geo = (min_x, min_y, (max_x - min_x).max(1.0), (max_y - min_y).max(1.0));
    (out_geo, global_geo)
}

fn query_niri_focused_window_sync() -> Option<(String, String)> {
    let sock_path = solar_niri::find_niri_socket().ok()?;
    let mut stream = UnixStream::connect(sock_path).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
    let mut req = serde_json::to_string(&Request::FocusedWindow).ok()?;
    req.push('\n');
    stream.write_all(req.as_bytes()).ok()?;
    stream.flush().ok()?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    if let Ok(Ok(Response::FocusedWindow(Some(win)))) =
        serde_json::from_str::<niri_ipc::Reply>(line.trim())
    {
        return Some((
            win.app_id.unwrap_or_default(),
            win.title.unwrap_or_default(),
        ));
    }
    None
}

async fn query_niri_focus_snapshot() -> NiriFocusSnapshot {
    let mut snap = NiriFocusSnapshot::default();

    // Primary lock-screen check BEFORE Niri IPC so lock-screen detection stays independent
    // of Niri socket availability (`ext-session-lock-v1`: Noctalia lock, swaylock, gtklock).
    if let Some(pstate) = crate::magic_pointer_evdev::read_compositor_pointer_state() {
        if pstate.session_locked {
            snap.screen_locked = true;
        }
    }

    let Ok(client) = solar_niri::NiriClient::new() else {
        return snap;
    };

    if let Ok(Response::FocusedOutput(Some(out))) = client.send_request(Request::FocusedOutput).await
    {
        snap.focused_output = out.name;
    }

    if let Ok(Response::FocusedWindow(Some(win))) =
        client.send_request(Request::FocusedWindow).await
    {
        snap.app_id = win.app_id.unwrap_or_default();
        snap.title = win.title.unwrap_or_default();
        // Check if window occupies full tile / fullscreen heuristic via layout
        if let Some(ws_id) = win.workspace_id {
            if let Ok(Response::Outputs(outputs)) = client.send_request(Request::Outputs).await {
                if let Some(active_out) = outputs.get(&snap.focused_output) {
                    if let Some(logical) = active_out.logical {
                        let (ww, wh) = win.layout.window_size;
                        if ww >= (logical.width as i32) - 4 && wh >= (logical.height as i32) - 4 {
                            snap.fullscreen = true;
                        }
                    }
                }
            }
            let _ = ws_id;
        }
    }

    if !snap.screen_locked {
        if let Ok(Response::Layers(layers)) = client.send_request(Request::Layers).await {
            for layer in layers {
                let ns = layer.namespace.to_ascii_lowercase();
                if ns.contains("lockscreen")
                    || ns.contains("swaylock")
                    || ns.contains("hyprlock")
                    || ns.contains("gtklock")
                    || ns.contains("noctalia-lock")
                {
                    snap.screen_locked = true;
                    break;
                }
            }
        }
    }

    snap
}

// ============================================================================
// Daemon State, Approvals, Prompt Augmentation & IPC Bridge
// ============================================================================

enum LivePendingApproval {
    File(PendingFileProposal),
    Command(PendingCommandProposal),
}

struct LiveDaemonState {
    cfg: SolarConfig,
    secrets: BlazeAiSecrets,
    memory_store: LocalMemoryStore,
    active_output: String,
    focused_app_id: String,
    focused_title: String,
    sensitive_paused: bool,
    copilot_readonly: bool,
    allowlisted_game: Option<String>,
    anticheat_blocked: bool,
    drive_active: bool,
    drive_paused_unfocused: bool,
    drive_goal: String,
    drive_frames: u64,
    drive_in_flight: bool,
    drive_generation: u64,
    drive_controller: SmoothDriveController,
    uinput_executor: Option<Arc<UinputMotorExecutor>>,
    last_telemetry_sent: Instant,
    last_pilot_tick: Instant,
    last_drive_alert: Option<Instant>,
    last_stall_recovery: bool,
    avatar_x: f64,
    avatar_y: f64,
    user_dragged_avatar: bool,
    bubble_open: bool,
    ring_frames: VecDeque<CapturedFrame>,
    last_dhash: Option<u64>,
    pending_approvals: HashMap<String, LivePendingApproval>,
    approval_seq: u64,
    active_recording: Option<ActiveRecording>,
    user_turn_in_flight: bool,
    capture_in_flight: bool,
    proactive_in_flight: bool,
    speaking: bool,
    config_mtime: Option<SystemTime>,
    palette: EdgeAuroraPalette,
    initial_aurora_pending: bool,
    shutdown_flag: Arc<AtomicBool>,
    motor_executor: Box<dyn LiveMotorExecutor>,
}

impl LiveDaemonState {
    fn can_emit_drive_hid(&self) -> bool {
        self.drive_active
            && !self.drive_paused_unfocused
            && !self.anticheat_blocked
            && !self.sensitive_paused
            && self.allowlisted_game.is_some()
            && self.cfg.omnibar.live_game_driver_enabled
            && check_ai_request_consent(&self.cfg.omnibar) == AiConsentVerdict::Allowed
    }

    fn stop_driving(&mut self, now: Instant) -> bool {
        let was_active = self.drive_active || self.uinput_executor.is_some();
        self.drive_generation = self.drive_generation.saturating_add(1);
        self.drive_active = false;
        self.drive_in_flight = false;
        self.drive_paused_unfocused = false;
        self.drive_controller.neutralize(now);
        if let Some(exec) = self.uinput_executor.take() {
            // Deterministically destroy kernel `/dev/uinput` immediately even if stale Arc clones exist
            exec.destroy_sync();
        }
        self.motor_executor = Box::new(ReadOnlyCoPilotExecutor);
        was_active
    }

    fn build_drive_telemetry_event(&self, axes: AppliedAxes) -> serde_json::Value {
        serde_json::json!({
            "type": "drive_telemetry",
            "active": self.drive_active,
            "paused_unfocused": self.drive_paused_unfocused,
            "game_name": self.allowlisted_game.as_deref().unwrap_or(""),
            "goal": self.drive_goal,
            "steer": axes.steer,
            "throttle": axes.throttle,
            "brake": axes.brake,
            "handbrake": axes.handbrake,
            "stall_recovery": axes.stall_recovery,
            "frames_processed": self.drive_frames,
        })
    }

    fn exclude_rects(&self) -> Vec<(f64, f64, f64, f64)> {
        let mut rects = vec![(
            (self.avatar_x - 0.06).clamp(0.0, 1.0),
            (self.avatar_y - 0.09).clamp(0.0, 1.0),
            0.12,
            0.18,
        )];
        if self.bubble_open {
            let bw = 0.36_f64;
            let bh = 0.46_f64;
            let bx = (self.avatar_x - 0.18).clamp(0.0, 1.0 - bw);
            // Match shell.qml's top-edge flip below the avatar so tall/flipped bubbles never self-click.
            let by = if self.avatar_y < 0.48 {
                (self.avatar_y + 0.04).clamp(0.0, 1.0 - bh)
            } else {
                (self.avatar_y - bh - 0.04).clamp(0.0, 1.0)
            };
            rects.push((bx, by, bw, bh));
        }
        rects
    }

    fn build_sync_profile_event(&self) -> serde_json::Value {
        let omni = &self.cfg.omnibar;
        let tk = resolve_theme_tokens(&self.cfg.appearance);
        let studio_theme_json = serde_json::json!({
            "is_light": tk.is_light,
            "shell_hex": tk.shell_hex,
            "canvas_hex": tk.canvas_hex,
            "surface_hex": tk.surface_hex,
            "raised_hex": tk.raised_hex,
            "text_primary": tk.text_primary,
            "text_secondary": tk.text_secondary,
            "text_muted": tk.text_muted,
            "accent_hex": tk.accent_hex,
            "accent_fg": tk.accent_fg,
            "positive": tk.positive,
            "warning": tk.warning,
            "danger": tk.danger,
            "radius_card": tk.radius_card,
            "radius_control": tk.radius_control,
        });
        let palette_json = serde_json::json!({
            "primary": self.palette.primary,
            "secondary": self.palette.secondary,
            "tertiary": self.palette.tertiary,
            "container": self.palette.container,
        });
        serde_json::json!({
            "type": "sync_profile",
            "name": omni.effective_companion_name(),
            "shape": omni.companion_shape.as_str(),
            "expression": omni.companion_expression.as_str(),
            "color": omni.companion_color,
            "glasses": omni.wears_round_glasses(),
            "lang": if ui_lang().is_tr() { "tr" } else { "en" },
            "vision_mode": omni.live_vision_mode.as_str(),
            "vision_mode_label": if ui_lang().is_tr() {
                omni.live_vision_mode.label_tr()
            } else {
                omni.live_vision_mode.label_en()
            },
            "onboarding_seen": omni.live_onboarding_seen,
            "bubble_open": self.bubble_open,
            "is_cloud": omni.is_current_provider_cloud(),
            "provider_label": provider_display_name(omni.ai_provider),
            "model": omni.ai_model,
            "tts_enabled": omni.ai_voice_enabled && omni.ai_voice_tts_auto,
            "desktop_control_enabled": omni.live_desktop_control_enabled,
            "active_output": self.active_output,
            "sensitive_paused": self.sensitive_paused,
            "copilot_readonly": self.copilot_readonly,
            "allowlisted_game": self.allowlisted_game.as_deref().unwrap_or(""),
            "anticheat_blocked": self.anticheat_blocked,
            "live_game_driver_enabled": omni.live_game_driver_enabled,
            "drive_active": self.drive_active,
            "drive_goal": self.drive_goal,
            "motor_mode": if self.drive_active { "uinput_xbox360_v2" } else { self.motor_executor.name() },
            "avatar_x": self.avatar_x,
            "avatar_y": self.avatar_y,
            "palette": palette_json,
            "studio_theme": studio_theme_json
        })
    }

    fn build_status_json(&self) -> serde_json::Value {
        serde_json::json!({
            "ok": true,
            "running": true,
            "pid": std::process::id(),
            "character": self.cfg.omnibar.effective_companion_name(),
            "shape": self.cfg.omnibar.companion_shape.as_str(),
            "expression": self.cfg.omnibar.companion_expression.as_str(),
            "vision_mode": self.cfg.omnibar.live_vision_mode.as_str(),
            "onboarding_seen": self.cfg.omnibar.live_onboarding_seen,
            "tts_enabled": self.cfg.omnibar.ai_voice_enabled && self.cfg.omnibar.ai_voice_tts_auto,
            "desktop_control_enabled": self.cfg.omnibar.live_desktop_control_enabled,
            "active_output": self.active_output,
            "sensitive_paused": self.sensitive_paused,
            "copilot_readonly": self.copilot_readonly,
            "allowlisted_game": self.allowlisted_game,
            "anticheat_blocked": self.anticheat_blocked,
            "live_game_driver_enabled": self.cfg.omnibar.live_game_driver_enabled,
            "drive_active": self.drive_active,
            "drive_paused_unfocused": self.drive_paused_unfocused,
            "drive_goal": self.drive_goal,
            "drive_frames": self.drive_frames,
            "is_cloud": self.cfg.omnibar.is_current_provider_cloud(),
            "provider": self.cfg.omnibar.ai_provider.as_str(),
            "session_id": self.memory_store.active_session_id,
            "ring_frames": self.ring_frames.len(),
            "motor_executor": if self.drive_active { "uinput_xbox360_v2" } else { self.motor_executor.name() },
            "motor_read_only": !self.drive_active,
            "palette": self.palette,
        })
    }
}

fn build_drive_pilot_prompt(game_name: &str, goal: &str, is_tr: bool) -> String {
    if is_tr {
        format!(
            "[BLAZE LIVE SESSİZ SÜRÜŞ PİLOTU — {} | Hedef: \"{}\"]\n\
            Yalnızca ekrandaki kareye bakarak bir sonraki akıcı sürüş komutunu JSON olarak üret.\n\
            KURALLAR:\n\
            - SOHBET ETME ve açıklama yazma! Sadece aşağıdaki tek satırlık `[BLAZE_LIVE_ACTIONS]...[/BLAZE_LIVE_ACTIONS]` bloğunu döndür.\n\
            - Eşzamanlı direksiyon+gaz uygula (`steer`: -1.0..+1.0, `throttle`: 0.0..1.0, virajda 0.35-0.65, `brake`: 0.0..1.0, `handbrake`: false, `duration_ms`: 1500..2200).\n\
            - Sadece gerçek bir kaza/engel acil durumu varsa isteğe bağlı kısa `\"alert\":\"...\"` alanı ekle.\n\
            [BLAZE_LIVE_ACTIONS]{{\"drive\":{{\"steer\":0.0,\"throttle\":0.48,\"brake\":0.0,\"handbrake\":false,\"duration_ms\":1800}},\"expression\":\"excited\"}}[/BLAZE_LIVE_ACTIONS]",
            game_name, goal
        )
    } else {
        format!(
            "[BLAZE LIVE SILENT DRIVING PILOT — {} | Goal: \"{}\"]\n\
            Inspect the live frame and emit the next smooth control packet ONLY.\n\
            RULES:\n\
            - DO NOT chat or narrate! Output strictly the single-line `[BLAZE_LIVE_ACTIONS]...[/BLAZE_LIVE_ACTIONS]` block.\n\
            - Combine steering and throttle simultaneously (`steer`: -1.0..+1.0, `throttle`: 0.0..1.0, `brake`: 0.0..1.0, `handbrake`: false, `duration_ms`: 1500..2200).\n\
            - Only include an optional brief `\"alert\":\"...\"` field on an actual crash or hazard.\n\
            [BLAZE_LIVE_ACTIONS]{{\"drive\":{{\"steer\":0.0,\"throttle\":0.48,\"brake\":0.0,\"handbrake\":false,\"duration_ms\":1800}},\"expression\":\"excited\"}}[/BLAZE_LIVE_ACTIONS]",
            game_name, goal
        )
    }
}

pub fn build_live_turn_prompt(
    user_text: &str,
    proactive: bool,
    focused_app: &str,
    focused_title: &str,
    copilot_readonly: bool,
    drive_active: bool,
    allow_desktop_tools: bool,
    allow_desktop_control: bool,
    is_tr: bool,
) -> String {
    let mut ctx = String::new();
    if is_tr {
        ctx.push_str("[BLAZE LIVE MODU BAĞLAMI]\n");
        ctx.push_str("Kullanıcının ekranında çerçevesiz gezen canlı yoldaşsın. Kısa, doğal ve sesli okumaya uygun yanıt ver.\n");
        if !focused_app.is_empty() || !focused_title.is_empty() {
            ctx.push_str(&format!(
                "Odaklı pencere: app_id='{}', başlık='{}'.\n",
                focused_app, focused_title
            ));
        }
        if drive_active {
            ctx.push_str("Aktif Sanal Xbox 360 Sürüş Modu ETKİN: ekrana bakarak aracı sürebilir veya oyun içi menüde dpad/button ile gezinebilirsin; kesinlikle dosya düzenleme veya komut önerme. Yanıtının sonuna drive alanını da ekleyebilirsin: [BLAZE_LIVE_ACTIONS]{\"drive\":{\"steer\":0.0,\"throttle\":0.45,\"brake\":0.0,\"handbrake\":false,\"duration_ms\":1800,\"button\":null,\"dpad\":null},\"expression\":\"excited\"}[/BLAZE_LIVE_ACTIONS]\n");
        } else if copilot_readonly {
            ctx.push_str("Oyun Salt-Okunur Co-Pilot modu etkin: yalnızca ekrandaki oyunu yorumla, strateji/ipucu ver ve işaret et; kesinlikle dosya düzenleme veya komut önerme.\n");
        } else if !proactive {
            if allow_desktop_tools {
                ctx.push_str("Masaüstü & Uygulama Erişimi ETKİN: Kullanıcı bir uygulama veya oyun başlatmanı isterse 'yapamam' deme; doğrudan [KOMUT_CALISTIR: Kısa Başlık | komut] etiketiyle çalıştır (ör. Steam oyunu için bloklamayan: `nohup xdg-open steam://rungameid/284160 >/dev/null 2>&1 &`, uygulama için: `nohup <uygulama> >/dev/null 2>&1 &`). Kod düzenleme/okuma araçlarını da normal şekilde kullanabilirsin.\n");
            }
            if allow_desktop_control {
                ctx.push_str("Bağımsız Yapay Zeka İmleci & GUI Kontrolü ETKİN: Ekrandaki başka bir pencereye (ör. sağdaki VS Code/editör) tıklayıp kod veya metin yapıştırman istenirse, `\"desktop\"` dizisiyle kendi bağımsız imlecini oraya götürüp yapıştırabilirsin (`type`: `move`|`click`|`paste_text`|`key_combo`|`scroll`, koordinatlar 0.01..=0.99). Örn. soldaki kodu sağdaki editöre yazmak için: `\"desktop\":[{\"type\":\"paste_text\",\"x\":0.75,\"y\":0.50,\"text\":\"<!doctype html>...\",\"select_all\":false,\"save\":false,\"label\":\"VS Code editörüne yazılıyor\"}]`\n");
            }
        }
        ctx.push_str("İsteğe bağlı olarak yanıtın en sonuna şu tek satırlık aksiyon etiketini ekleyebilirsin (koordinatlar 0.0..=1.0 normalize): [BLAZE_LIVE_ACTIONS]{\"move\":{\"x\":0.82,\"y\":0.74},\"point\":{\"x\":0.45,\"y\":0.30,\"label\":\"Kısa etiket\",\"duration_ms\":5000},\"expression\":\"happy\"}[/BLAZE_LIVE_ACTIONS]\n");
        if proactive {
            ctx.push_str("Bu proaktif bir 1 Hz kontrolüdür. Ekranda kullanıcıya gerçekten yardımcı olacak yeni ve önemli bir durum yoksa YALNIZCA `[NOOP]` yaz.\n");
        }
    } else {
        ctx.push_str("[BLAZE LIVE MODE CONTEXT]\n");
        ctx.push_str("You are a frameless roaming desktop companion. Reply concisely in natural, voice-friendly language.\n");
        if !focused_app.is_empty() || !focused_title.is_empty() {
            ctx.push_str(&format!(
                "Focused window: app_id='{}', title='{}'.\n",
                focused_app, focused_title
            ));
        }
        if drive_active {
            ctx.push_str("Active Virtual Xbox 360 Driving Mode is LIVE: steer/drive or navigate game menus via drive JSON (`steer`, `throttle`, `brake`, `handbrake`, `button`, `dpad`, `duration_ms`); never suggest file edits or shell commands.\n");
        } else if copilot_readonly {
            ctx.push_str("Game Read-Only Co-Pilot mode is active: only observe gameplay, offer tips/callouts, and point at UI elements; never suggest file edits or shell commands.\n");
        } else if !proactive {
            if allow_desktop_tools {
                ctx.push_str("Desktop & App Launch Access ACTIVE: When the user asks to launch an app or Steam game, use [KOMUT_CALISTIR: Short Title | command] with non-blocking background execution (e.g. `nohup xdg-open steam://rungameid/284160 >/dev/null 2>&1 &` for BeamNG.drive). Workspace code tools are also available.\n");
            }
            if allow_desktop_control {
                ctx.push_str("Independent AI Cursor & GUI Control ACTIVE: When asked to focus an editor (e.g. VS Code on the right) and write/paste code seen elsewhere on screen, include a `\"desktop\"` array (`type`: `move`|`click`|`paste_text`|`key_combo`|`scroll`, coords 0.01..=0.99). Example: `\"desktop\":[{\"type\":\"paste_text\",\"x\":0.75,\"y\":0.50,\"text\":\"<!doctype html>...\",\"label\":\"Pasting into VS Code\"}]`\n");
            }
        }
        ctx.push_str("Optionally append a single action block at the end (normalized 0.0..=1.0 coords): [BLAZE_LIVE_ACTIONS]{\"move\":{\"x\":0.82,\"y\":0.74},\"point\":{\"x\":0.45,\"y\":0.30,\"label\":\"Short label\",\"duration_ms\":5000},\"expression\":\"happy\"}[/BLAZE_LIVE_ACTIONS]\n");
        if proactive {
            ctx.push_str("This is an automatic proactive watch tick. Unless there is a genuinely helpful new observation on screen, reply ONLY with `[NOOP]`.\n");
        }
    }
    ctx.push_str("\n---\n");
    ctx.push_str(user_text);
    ctx
}

fn push_qml_event(tx: &broadcast::Sender<String>, event: &serde_json::Value) {
    if let Ok(line) = serde_json::to_string(event) {
        let _ = tx.send(line);
    }
}

fn spawn_quickshell_overlay() -> Option<Child> {
    if !Path::new(BLAZE_LIVE_OVERLAY_QML).is_file() {
        warn!("Blaze Live QML overlay not found at {}", BLAZE_LIVE_OVERLAY_QML);
        return None;
    }

    match build_live_quickshell_command(BLAZE_LIVE_OVERLAY_QML)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
    {
        Ok(c) => Some(c),
        Err(e) => {
            warn!("Failed to spawn quickshell blaze-live overlay: {}", e);
            None
        }
    }
}

/// Connects to the running daemon's Unix socket as an event subscriber and streams
/// JSON-line events directly to stdout (used by Quickshell's `Process { stdout: SplitParser }`).
fn stream_events_to_stdout(sock_path: &Path) -> Result<()> {
    let mut stream = UnixStream::connect(sock_path)?;
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    stream.write_all(b"{\"cmd\":\"subscribe_events\"}\n")?;
    stream.flush()?;

    let reader = BufReader::new(stream);
    let mut stdout = std::io::stdout().lock();
    for line_res in reader.lines() {
        let Ok(line) = line_res else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if stdout.write_all(trimmed.as_bytes()).is_err()
            || stdout.write_all(b"\n").is_err()
            || stdout.flush().is_err()
        {
            break;
        }
        if trimmed.contains("\"type\":\"shutdown\"") {
            break;
        }
    }
    Ok(())
}

fn open_kvkk_consent_window(verdict: &AiConsentVerdict) {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("/usr/bin/solar-shell"));
    let mut cmd = Command::new(exe);
    cmd.args(["omnibar", "--studio"]);
    if matches!(verdict, AiConsentVerdict::CloudConsentRequired { .. }) {
        cmd.arg("--open-privacy");
    }
    let _ = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

// ============================================================================
// Public CLI Entrypoint (`solar-shell live ...`)
// ============================================================================

pub async fn run_live_cli(args: &[String]) -> Result<()> {
    let flag = args.get(2).map(|s| s.as_str()).unwrap_or("--toggle");
    let sock = live_socket_path();

    match flag {
        "--stop" | "stop" => {
            stop_live_companion_sync();
            Ok(())
        }
        "--status" | "status" => {
            if check_or_clean_stale_socket(&sock) {
                match send_socket_command(
                    &sock,
                    &serde_json::json!({ "cmd": "status" }),
                    Duration::from_millis(500),
                ) {
                    Ok(val) => {
                        println!("{}", val);
                        return Ok(());
                    }
                    Err(_) => {}
                }
            }
            println!(
                "{}",
                serde_json::json!({
                    "ok": true,
                    "running": false,
                    "socket": sock.to_string_lossy(),
                })
            );
            Ok(())
        }
        "--edge-pulse" | "edge-pulse" => {
            trigger_edge_aurora_pulse();
            Ok(())
        }
        "--uinput-probe" | "uinput-probe" => match run_uinput_probe() {
            Ok(report) => {
                println!("{}", report);
                if report.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
                    Ok(())
                } else {
                    anyhow::bail!("uinput probe failed checks: {}", report)
                }
            }
            Err(err) => {
                println!("{}", serde_json::json!({ "ok": false, "error": err }));
                anyhow::bail!(err)
            }
        },
        "--desktop-probe" | "desktop-probe" => match run_desktop_uinput_probe() {
            Ok(report) => {
                println!("{}", report);
                if report.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
                    Ok(())
                } else {
                    anyhow::bail!("desktop uinput probe failed checks: {}", report)
                }
            }
            Err(err) => {
                println!("{}", serde_json::json!({ "ok": false, "error": err }));
                anyhow::bail!(err)
            }
        },
        "--drive-start" | "drive-start" => {
            let goal = args
                .get(3..)
                .map(|s| s.join(" "))
                .unwrap_or_default()
                .trim()
                .to_string();
            if !check_or_clean_stale_socket(&sock) {
                anyhow::bail!("Blaze Live Companion is not running.");
            }
            let reply = send_socket_command(
                &sock,
                &serde_json::json!({ "cmd": "drive_start", "goal": goal }),
                Duration::from_secs(2),
            )?;
            println!("{}", reply);
            Ok(())
        }
        "--drive-stop" | "drive-stop" => {
            if !check_or_clean_stale_socket(&sock) {
                println!("{}", serde_json::json!({ "ok": true, "drive_active": false }));
                return Ok(());
            }
            let reply = send_socket_command(
                &sock,
                &serde_json::json!({ "cmd": "drive_stop" }),
                Duration::from_secs(2),
            )?;
            println!("{}", reply);
            Ok(())
        }
        "--send" | "send" => {
            let text = args
                .get(3..)
                .map(|s| s.join(" "))
                .unwrap_or_default()
                .trim()
                .to_string();
            if text.is_empty() {
                anyhow::bail!("Usage: solar-shell live --send <message>");
            }
            if !check_or_clean_stale_socket(&sock) {
                anyhow::bail!("Blaze Live Companion is not running.");
            }
            let reply = send_socket_command(
                &sock,
                &serde_json::json!({ "cmd": "send_text", "text": text }),
                Duration::from_secs(2),
            )?;
            println!("{}", reply);
            Ok(())
        }
        "--events" => stream_events_to_stdout(&sock),
        "--ipc" => {
            let raw = args
                .get(3)
                .map(|s| s.as_str())
                .ok_or_else(|| anyhow::anyhow!("Usage: solar-shell live --ipc '<json>'"))?;
            let val: serde_json::Value = serde_json::from_str(raw)?;
            if !check_or_clean_stale_socket(&sock) {
                return Ok(());
            }
            let reply = send_socket_command(&sock, &val, Duration::from_secs(2))?;
            println!("{}", reply);
            Ok(())
        }
        "--daemon" => run_live_daemon().await,
        "--start" | "start" => {
            if check_or_clean_stale_socket(&sock) {
                if let Ok(val) = send_socket_command(
                    &sock,
                    &serde_json::json!({ "cmd": "status" }),
                    Duration::from_millis(400),
                ) {
                    println!("{}", val);
                }
                return Ok(());
            }
            spawn_detached_daemon_and_wait(&sock)
        }
        "--toggle" | "toggle" => {
            if check_or_clean_stale_socket(&sock) {
                stop_live_companion_sync();
                return Ok(());
            }
            spawn_detached_daemon_and_wait(&sock)
        }
        other => {
            anyhow::bail!(
                "Unknown live subcommand '{}'. Valid: --toggle, --start, --stop, --status, --edge-pulse, --uinput-probe, --drive-start [goal], --drive-stop, --send <text>",
                other
            );
        }
    }
}

fn spawn_detached_daemon_and_wait(sock: &Path) -> Result<()> {
    // Fast KVKK pre-flight check before spawning a detached daemon
    let cfg = SolarConfig::load();
    match check_ai_request_consent(&cfg.omnibar) {
        AiConsentVerdict::Allowed => {}
        verdict => {
            info!(
                "Blaze Live blocked by KVKK/Privacy pre-flight ({:?}); opening Blaze AI Motion consent/privacy screen.",
                verdict
            );
            open_kvkk_consent_window(&verdict);
            return Ok(());
        }
    }

    // Also refuse startup cleanly if the Wayland session is locked (`ext-session-lock-v1`)
    if crate::magic_pointer_evdev::read_compositor_pointer_state()
        .is_some_and(|st| st.session_locked)
    {
        info!("Blaze Live launch skipped: session is locked.");
        return Ok(());
    }

    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("/usr/bin/solar-shell"));
    let mut cmd = Command::new(exe);
    cmd.args(["live", "--daemon"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    cmd.spawn()?;

    // Wait up to 2.5s for socket readiness so callers & scripts see deterministic startup
    for _ in 0..50 {
        if check_or_clean_stale_socket(sock) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

fn sync_live_daemon_config_from_disk(
    updated: SolarConfig,
    new_mtime: Option<SystemTime>,
    fresh_secrets: Option<BlazeAiSecrets>,
    state: &Arc<Mutex<LiveDaemonState>>,
    proactive_gate: &Arc<ProactiveGate>,
    qml_tx: &broadcast::Sender<String>,
) {
    proactive_gate.set_cooldown_secs(updated.omnibar.effective_live_proactive_cooldown_sec());
    let needs_palette = {
        let st = state.lock().unwrap();
        st.cfg.display.wallpaper != updated.display.wallpaper
            || st.cfg.appearance != updated.appearance
            || st.cfg.shell != updated.shell
    };
    let new_palette = needs_palette.then(|| resolve_live_edge_aurora_palette(&updated));
    let mut st = state.lock().unwrap();
    let driver_disabled = !updated.omnibar.live_game_driver_enabled;
    let vision_event_driven = updated.omnibar.live_vision_mode == LiveVisionMode::EventDriven;
    st.cfg = updated;
    if let Some(sec) = fresh_secrets {
        st.secrets = sec;
    }
    if let Some(pal) = new_palette {
        st.palette = pal;
    }
    st.config_mtime = new_mtime;
    if vision_event_driven {
        st.ring_frames.clear();
    }
    if driver_disabled && st.stop_driving(Instant::now()) {
        push_qml_event(
            qml_tx,
            &st.build_drive_telemetry_event(AppliedAxes::default()),
        );
    }
    push_qml_event(qml_tx, &st.build_sync_profile_event());
}

// ============================================================================
// Main Live Companion Daemon Loop
// ============================================================================

async fn run_live_daemon() -> Result<()> {
    let cfg = SolarConfig::load();
    let verdict = check_ai_request_consent(&cfg.omnibar);
    if verdict != AiConsentVerdict::Allowed {
        open_kvkk_consent_window(&verdict);
        return Ok(());
    }

    let initial_focus = query_niri_focus_snapshot().await;
    if initial_focus.screen_locked {
        info!("Blaze Live daemon refusing startup on locked session.");
        return Ok(());
    }

    let sock_path = live_socket_path();
    let pid_path = live_pid_path();
    ensure_private_runtime_dir(&sock_path);

    if check_or_clean_stale_socket(&sock_path) {
        info!("Blaze Live daemon already running; exiting duplicate instance.");
        return Ok(());
    }

    let listener = UnixListener::bind(&sock_path)?;
    let _ = fs::set_permissions(&sock_path, fs::Permissions::from_mode(0o600));
    let _ = fs::write(&pid_path, std::process::id().to_string());
    let _ = fs::set_permissions(&pid_path, fs::Permissions::from_mode(0o600));

    let shutdown_flag = Arc::new(AtomicBool::new(false));
    let (qml_out_tx, _qml_out_keepalive) = broadcast::channel::<String>(128);
    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<serde_json::Value>();
    let (sock_req_tx, mut sock_req_rx) =
        mpsc::unbounded_channel::<(serde_json::Value, std::sync::mpsc::Sender<serde_json::Value>)>();

    // Dedicated Live session inside LocalMemoryStore + eager active character soul seeding
    let char_brain = crate::character_brain::CharacterBrainStore::open_default();
    let _ = char_brain.ensure_character_seeded(
        &crate::character_brain::CharacterBrainStore::character_slug(&cfg.omnibar),
        &cfg.omnibar.effective_companion_name(),
    );
    let mut memory_store = LocalMemoryStore::load(cfg.omnibar.ai_persist_chat);
    let _ = memory_store.start_new_chat(
        &format!("Live · {}", cfg.omnibar.effective_companion_name()),
        cfg.omnibar.ai_persist_chat,
    );

    let initial_palette = resolve_live_edge_aurora_palette(&cfg);
    let config_mtime = fs::metadata(SolarConfig::config_path())
        .ok()
        .and_then(|m| m.modified().ok());

    let initial_copilot = is_game_copilot_window(
        &initial_focus.app_id,
        &initial_focus.title,
        initial_focus.fullscreen,
    );
    let initial_anticheat =
        is_anticheat_hard_blocked(&initial_focus.app_id, &initial_focus.title);
    let initial_allowlisted =
        allowlisted_driver_game(&initial_focus.app_id, &initial_focus.title).map(str::to_string);
    let (init_ax, init_ay) = if initial_copilot {
        (0.92, 0.80)
    } else {
        (0.86, 0.78)
    };
    let boot_now = Instant::now();
    let default_goal = t(
        "Yolda güvenli ve akıcı sür",
        "Drive smoothly and safely on the road",
    )
    .to_string();

    let state = Arc::new(Mutex::new(LiveDaemonState {
        sensitive_paused: is_sensitive_window(
            &initial_focus.app_id,
            &initial_focus.title,
            &cfg.omnibar.live_sensitive_app_blocklist,
        ),
        copilot_readonly: initial_copilot,
        allowlisted_game: initial_allowlisted,
        anticheat_blocked: initial_anticheat,
        drive_active: false,
        drive_paused_unfocused: false,
        drive_goal: default_goal,
        drive_frames: 0,
        drive_in_flight: false,
        drive_generation: 1,
        drive_controller: SmoothDriveController::new(boot_now),
        uinput_executor: None,
        last_telemetry_sent: boot_now,
        last_pilot_tick: boot_now
            .checked_sub(Duration::from_secs(2))
            .unwrap_or(boot_now),
        last_drive_alert: None,
        last_stall_recovery: false,
        active_output: initial_focus.focused_output,
        focused_app_id: initial_focus.app_id,
        focused_title: initial_focus.title,
        secrets: BlazeAiSecrets::load(),
        memory_store,
        avatar_x: init_ax,
        avatar_y: init_ay,
        user_dragged_avatar: false,
        bubble_open: false,
        ring_frames: VecDeque::with_capacity(MAX_SILENT_RING_FRAMES + 1),
        last_dhash: None,
        pending_approvals: HashMap::new(),
        approval_seq: 0,
        active_recording: None,
        user_turn_in_flight: false,
        capture_in_flight: false,
        proactive_in_flight: false,
        speaking: false,
        config_mtime,
        palette: initial_palette.clone(),
        initial_aurora_pending: cfg.omnibar.ai_edge_glow_animation,
        shutdown_flag: shutdown_flag.clone(),
        motor_executor: Box::new(ReadOnlyCoPilotExecutor),
        cfg: cfg.clone(),
    }));

    let proactive_gate = Arc::new(ProactiveGate::new(
        cfg.omnibar.effective_live_proactive_cooldown_sec(),
    ));
    let speaker = VoiceSpeaker::new();

    // Spawn Unix socket accept thread BEFORE launching Quickshell so `--events` connects cleanly
    let sock_shutdown = shutdown_flag.clone();
    let sock_state = state.clone();
    let sock_bcast_tx = qml_out_tx.clone();
    let _ = listener.set_nonblocking(true);
    std::thread::spawn(move || {
        while !sock_shutdown.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
                    let _ = stream.set_write_timeout(Some(Duration::from_millis(800)));
                    let Ok(stream_clone) = stream.try_clone() else {
                        continue;
                    };
                    let mut reader = BufReader::new(stream_clone);
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) > 0 {
                        if let Ok(val) = serde_json::from_str::<serde_json::Value>(line.trim()) {
                            let cmd_name = val.get("cmd").and_then(|v| v.as_str()).unwrap_or("");
                            if cmd_name == "subscribe_events" {
                                // Long-lived streaming subscriber for Quickshell overlay
                                let mut sub_rx = sock_bcast_tx.subscribe();
                                let sub_state = sock_state.clone();
                                let sub_shutdown = sock_shutdown.clone();
                                std::thread::spawn(move || {
                                    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                                    // Replay current profile + optional initial edge aurora immediately
                                    let (profile_line, aurora_line) = {
                                        let mut st = sub_state.lock().unwrap();
                                        let p = serde_json::to_string(&st.build_sync_profile_event()).ok();
                                        let a = if st.initial_aurora_pending {
                                            st.initial_aurora_pending = false;
                                            serde_json::to_string(&serde_json::json!({
                                                "type": "edge_aurora",
                                                "output": st.active_output,
                                                "primary": st.palette.primary,
                                                "secondary": st.palette.secondary,
                                                "tertiary": st.palette.tertiary,
                                                "container": st.palette.container,
                                            })).ok()
                                        } else {
                                            None
                                        };
                                        (p, a)
                                    };
                                    if let Some(p) = profile_line {
                                        if stream.write_all(p.as_bytes()).is_err()
                                            || stream.write_all(b"\n").is_err()
                                            || stream.flush().is_err()
                                        {
                                            return;
                                        }
                                    }
                                    if let Some(a) = aurora_line {
                                        if stream.write_all(a.as_bytes()).is_err()
                                            || stream.write_all(b"\n").is_err()
                                            || stream.flush().is_err()
                                        {
                                            return;
                                        }
                                    }
                                    while !sub_shutdown.load(Ordering::SeqCst) {
                                        match sub_rx.blocking_recv() {
                                            Ok(ev) => {
                                                let is_end = ev.contains("\"type\":\"shutdown\"");
                                                if stream.write_all(ev.as_bytes()).is_err()
                                                    || stream.write_all(b"\n").is_err()
                                                    || stream.flush().is_err()
                                                {
                                                    break;
                                                }
                                                if is_end {
                                                    break;
                                                }
                                            }
                                            Err(broadcast::error::RecvError::Lagged(_)) => continue,
                                            Err(broadcast::error::RecvError::Closed) => break,
                                        }
                                    }
                                });
                                continue;
                            }

                            let (rep_tx, rep_rx) = std::sync::mpsc::channel();
                            let _ = sock_req_tx.send((val, rep_tx));
                            let reply = rep_rx
                                .recv_timeout(Duration::from_secs(2))
                                .unwrap_or_else(|_| serde_json::json!({"ok": false, "error": "timeout"}));
                            if let Ok(mut out) = serde_json::to_string(&reply) {
                                out.push('\n');
                                let _ = stream.write_all(out.as_bytes());
                                let _ = stream.flush();
                            }
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(35));
                }
                Err(_) => break,
            }
        }
    });

    let mut overlay_child = spawn_quickshell_overlay();
    let mut overlay_respawns: u8 = 0;

    // SIGTERM / SIGINT handler -> graceful shutdown
    let sig_tx = cmd_tx.clone();
    tokio::spawn(async move {
        let mut sigterm =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = async {
                if let Some(ref mut s) = sigterm {
                    s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {}
        }
        let _ = sig_tx.send(serde_json::json!({ "cmd": "shutdown" }));
    });

    // 1 Hz background scheduler: config hot-watch (KVKK revocation), lock-screen shutdown,
    // Niri focus/sensitive/copilot state, and ContinuousSilent / ContinuousProactive capture.
    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    // Phase 2 System-1 20 Hz (50ms) slew-rate limited actuator ticker (no-op when not driving)
    let mut act_ticker = tokio::time::interval(Duration::from_millis(50));
    act_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    let mut studio_handoff_session: Option<String> = None;

    loop {
        tokio::select! {
            Some((req, rep_tx)) = sock_req_rx.recv() => {
                let cmd = req.get("cmd").and_then(|v| v.as_str()).unwrap_or("");
                match cmd {
                    "ping" => {
                        let _ = rep_tx.send(serde_json::json!({ "ok": true }));
                    }
                    "status" => {
                        let st = state.lock().unwrap();
                        let _ = rep_tx.send(st.build_status_json());
                    }
                    "shutdown" => {
                        let _ = rep_tx.send(serde_json::json!({ "ok": true, "stopping": true }));
                        break;
                    }
                    "drive_start" => {
                        let goal_opt = req
                            .get("goal")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty());
                        let reply = handle_drive_start_async(&state, &qml_out_tx, goal_opt).await;
                        let _ = rep_tx.send(reply);
                    }
                    "drive_stop" => {
                        let reply = handle_drive_stop(&state, &qml_out_tx, None);
                        let _ = rep_tx.send(reply);
                    }
                    "drive_toggle" => {
                        let currently_active = state.lock().unwrap().drive_active;
                        let reply = if currently_active {
                            handle_drive_stop(&state, &qml_out_tx, None)
                        } else {
                            let goal_opt = req
                                .get("goal")
                                .and_then(|v| v.as_str())
                                .map(str::trim)
                                .filter(|s| !s.is_empty());
                            handle_drive_start_async(&state, &qml_out_tx, goal_opt).await
                        };
                        let _ = rep_tx.send(reply);
                    }
                    "edge_aurora" => {
                        let st = state.lock().unwrap();
                        let event = serde_json::json!({
                            "type": "edge_aurora",
                            "output": st.active_output,
                            "primary": req.get("primary").and_then(|v| v.as_str()).unwrap_or(&st.palette.primary),
                            "secondary": req.get("secondary").and_then(|v| v.as_str()).unwrap_or(&st.palette.secondary),
                            "tertiary": req.get("tertiary").and_then(|v| v.as_str()).unwrap_or(&st.palette.tertiary),
                            "container": req.get("container").and_then(|v| v.as_str()).unwrap_or(&st.palette.container),
                        });
                        push_qml_event(&qml_out_tx, &event);
                        let _ = rep_tx.send(serde_json::json!({ "ok": true }));
                    }
                    "point_at" => {
                        let x = req.get("x").and_then(|v| v.as_f64()).unwrap_or(0.5).clamp(0.02, 0.98);
                        let y = req.get("y").and_then(|v| v.as_f64()).unwrap_or(0.5).clamp(0.02, 0.98);
                        let label = req.get("label").and_then(|v| v.as_str()).unwrap_or("");
                        let duration_ms = req.get("duration_ms").and_then(|v| v.as_u64()).unwrap_or(5500).clamp(1500, 12_000);
                        let out = state.lock().unwrap().active_output.clone();
                        push_qml_event(&qml_out_tx, &serde_json::json!({
                            "type": "point_at",
                            "output": out,
                            "x": x,
                            "y": y,
                            "label": label,
                            "duration_ms": duration_ms,
                        }));
                        let _ = rep_tx.send(serde_json::json!({ "ok": true }));
                    }
                    "move_avatar" => {
                        let x = req.get("x").and_then(|v| v.as_f64()).unwrap_or(0.86).clamp(0.05, 0.95);
                        let y = req.get("y").and_then(|v| v.as_f64()).unwrap_or(0.78).clamp(0.05, 0.95);
                        let out = {
                            let mut st = state.lock().unwrap();
                            st.avatar_x = x;
                            st.avatar_y = y;
                            st.active_output.clone()
                        };
                        push_qml_event(&qml_out_tx, &serde_json::json!({
                            "type": "move_avatar",
                            "output": out,
                            "x": x,
                            "y": y,
                        }));
                        let _ = rep_tx.send(serde_json::json!({ "ok": true }));
                    }
                    "ai_cursor_test" => {
                        let x = req.get("x").and_then(|v| v.as_f64()).unwrap_or(0.68).clamp(0.01, 0.99);
                        let y = req.get("y").and_then(|v| v.as_f64()).unwrap_or(0.42).clamp(0.01, 0.99);
                        let mode = req.get("mode").and_then(|v| v.as_str()).unwrap_or("move");
                        let label = req.get("label").and_then(|v| v.as_str()).unwrap_or("");
                        let out = state.lock().unwrap().active_output.clone();
                        push_qml_event(&qml_out_tx, &serde_json::json!({
                            "type": "ai_cursor",
                            "output": out,
                            "x": x,
                            "y": y,
                            "mode": mode,
                            "label": label,
                            "duration_ms": 8000,
                        }));
                        let _ = rep_tx.send(serde_json::json!({ "ok": true }));
                    }
                    "bubble_message" => {
                        let text = req.get("text").and_then(|v| v.as_str()).unwrap_or("");
                        let role = req.get("role").and_then(|v| v.as_str()).unwrap_or("assistant");
                        state.lock().unwrap().bubble_open = true;
                        push_qml_event(&qml_out_tx, &serde_json::json!({
                            "type": "bubble_message",
                            "role": role,
                            "text": text,
                            "streaming": false,
                        }));
                        let _ = rep_tx.send(serde_json::json!({ "ok": true }));
                    }
                    _ => {
                        let _ = cmd_tx.send(req);
                        let _ = rep_tx.send(serde_json::json!({ "ok": true, "queued": true }));
                    }
                }
            }

            Some(cmd_val) = cmd_rx.recv() => {
                let cmd = cmd_val.get("cmd").and_then(|v| v.as_str()).unwrap_or("");
                match cmd {
                    "shutdown" => break,
                    "open_studio" => {
                        let sid = state.lock().unwrap().memory_store.active_session_id.clone();
                        studio_handoff_session = Some(sid);
                        break;
                    }
                    "barge_in" => {
                        speaker.stop();
                        proactive_gate.bump_user_generation();
                        state.lock().unwrap().speaking = false;
                        push_qml_event(&qml_out_tx, &serde_json::json!({
                            "type": "voice_state",
                            "state": "idle",
                            "rms": 0.0,
                        }));
                    }
                    "avatar_dragged" => {
                        if let (Some(x), Some(y)) = (
                            cmd_val.get("x").and_then(|v| v.as_f64()),
                            cmd_val.get("y").and_then(|v| v.as_f64()),
                        ) {
                            if let Some((cx, cy)) = sanitize_drag_coords(x, y) {
                                let mut st = state.lock().unwrap();
                                st.avatar_x = cx;
                                st.avatar_y = cy;
                                st.user_dragged_avatar = true;
                            }
                        }
                    }
                    "bubble_state" => {
                        if let Some(open) = cmd_val.get("open").and_then(|v| v.as_bool()) {
                            state.lock().unwrap().bubble_open = open;
                            if open {
                                let _ = qml_out_tx.send(
                                    serde_json::json!({ "type": "open_bubble" }).to_string(),
                                );
                            }
                        }
                    }
                    "onboarding_complete" => {
                        let mut consent_revoked = false;
                        let mut updated_cfg: Option<SolarConfig> = None;
                        if SolarConfig::update(|c| {
                            if check_ai_request_consent(&c.omnibar) != AiConsentVerdict::Allowed {
                                consent_revoked = true;
                                return;
                            }
                            c.omnibar.live_onboarding_seen = true;
                            updated_cfg = Some(c.clone());
                        })
                        .is_ok()
                        {
                            if consent_revoked {
                                info!("KVKK consent revoked on disk; shutting down Blaze Live Companion immediately.");
                                break;
                            }
                            if let Some(cfg_now) = updated_cfg {
                                let new_mtime = fs::metadata(SolarConfig::config_path())
                                    .ok()
                                    .and_then(|m| m.modified().ok());
                                sync_live_daemon_config_from_disk(
                                    cfg_now,
                                    new_mtime,
                                    None,
                                    &state,
                                    &proactive_gate,
                                    &qml_out_tx,
                                );
                            }
                        }
                    }
                    "cycle_vision_mode" => {
                        let mut consent_revoked = false;
                        let mut updated_cfg: Option<SolarConfig> = None;
                        if SolarConfig::update(|c| {
                            if check_ai_request_consent(&c.omnibar) != AiConsentVerdict::Allowed {
                                consent_revoked = true;
                                return;
                            }
                            c.omnibar.live_vision_mode = c.omnibar.live_vision_mode.next();
                            updated_cfg = Some(c.clone());
                        })
                        .is_ok()
                        {
                            if consent_revoked {
                                info!("KVKK consent revoked on disk; shutting down Blaze Live Companion immediately.");
                                break;
                            }
                            if let Some(cfg_now) = updated_cfg {
                                let new_mtime = fs::metadata(SolarConfig::config_path())
                                    .ok()
                                    .and_then(|m| m.modified().ok());
                                sync_live_daemon_config_from_disk(
                                    cfg_now,
                                    new_mtime,
                                    None,
                                    &state,
                                    &proactive_gate,
                                    &qml_out_tx,
                                );
                            }
                        }
                    }
                    "toggle_provider" => {
                        // Guard transient UI state under short lock; perform secret & locked disk config evaluation outside lock
                        let allowed_now = {
                            let st = state.lock().unwrap();
                            !st.sensitive_paused && !st.drive_active && !st.copilot_readonly
                        };
                        if allowed_now {
                            let fresh_secrets = BlazeAiSecrets::load();
                            let mut consent_revoked = false;
                            let mut computed_plan: Option<LiveProviderTogglePlan> = None;
                            let mut updated_cfg: Option<SolarConfig> = None;
                            match SolarConfig::update(|c| {
                                if check_ai_request_consent(&c.omnibar) != AiConsentVerdict::Allowed
                                {
                                    consent_revoked = true;
                                    return;
                                }
                                let p = plan_live_provider_toggle(&c.omnibar, &fresh_secrets);
                                apply_live_provider_toggle_plan(&mut c.omnibar, &p);
                                computed_plan = Some(p);
                                updated_cfg = Some(c.clone());
                            }) {
                                Ok(()) => {
                                    if consent_revoked {
                                        info!("KVKK consent revoked on disk during toggle_provider; shutting down Live Companion immediately.");
                                        break;
                                    }
                                    if let Some(cfg_now) = updated_cfg {
                                        let new_mtime = fs::metadata(SolarConfig::config_path())
                                            .ok()
                                            .and_then(|m| m.modified().ok());
                                        sync_live_daemon_config_from_disk(
                                            cfg_now,
                                            new_mtime,
                                            Some(fresh_secrets),
                                            &state,
                                            &proactive_gate,
                                            &qml_out_tx,
                                        );
                                    }
                                    match computed_plan {
                                        Some(LiveProviderTogglePlan::BlockedMissingKey) => {
                                            push_qml_event(
                                                &qml_out_tx,
                                                &serde_json::json!({
                                                    "type": "bubble_message",
                                                    "role": "system",
                                                    "text": t(
                                                        "Gemini bulut geçişi için önce Stüdyo -> API & Sağlayıcılar bölümünden API anahtarı eklemelisin.",
                                                        "Add a Gemini API key in Studio -> API & Providers before switching to Cloud."
                                                    ),
                                                    "streaming": false,
                                                }),
                                            );
                                        }
                                        Some(LiveProviderTogglePlan::BlockedConsent) => {
                                            push_qml_event(
                                                &qml_out_tx,
                                                &serde_json::json!({
                                                    "type": "bubble_message",
                                                    "role": "system",
                                                    "text": t(
                                                        "Bulut sağlayıcı için Ayarlar -> Gizlilik & KVKK bölümünden Bulut+Yerel izni gerekir.",
                                                        "Cloud provider requires Cloud+Local consent in Settings -> Privacy."
                                                    ),
                                                    "streaming": false,
                                                }),
                                            );
                                        }
                                        _ => {}
                                    }
                                }
                                Err(err) => {
                                    warn!("Failed to persist Live provider toggle: {}", err);
                                    push_qml_event(
                                        &qml_out_tx,
                                        &serde_json::json!({
                                            "type": "bubble_message",
                                            "role": "system",
                                            "text": t(
                                                "Sağlayıcı ayarı diske kaydedilemedi; mevcut ayar korundu.",
                                                "Could not save provider setting to disk; keeping current provider."
                                            ),
                                            "streaming": false,
                                        }),
                                    );
                                }
                            }
                        }
                    }
                    "set_vision_mode" => {
                        if let Some(raw) = cmd_val.get("mode").and_then(|v| v.as_str()) {
                            let mode = LiveVisionMode::from_str_lossy(raw);
                            let mut consent_revoked = false;
                            let mut updated_cfg: Option<SolarConfig> = None;
                            if SolarConfig::update(|c| {
                                if check_ai_request_consent(&c.omnibar) != AiConsentVerdict::Allowed
                                {
                                    consent_revoked = true;
                                    return;
                                }
                                c.omnibar.live_vision_mode = mode;
                                updated_cfg = Some(c.clone());
                            })
                            .is_ok()
                            {
                                if consent_revoked {
                                    info!("KVKK consent revoked on disk; shutting down Blaze Live Companion immediately.");
                                    break;
                                }
                                if let Some(cfg_now) = updated_cfg {
                                    let new_mtime = fs::metadata(SolarConfig::config_path())
                                        .ok()
                                        .and_then(|m| m.modified().ok());
                                    let fresh_secrets = BlazeAiSecrets::load();
                                    sync_live_daemon_config_from_disk(
                                        cfg_now,
                                        new_mtime,
                                        Some(fresh_secrets),
                                        &state,
                                        &proactive_gate,
                                        &qml_out_tx,
                                    );
                                }
                            }
                        }
                    }
                    "toggle_tts" => {
                        let fresh_secrets = BlazeAiSecrets::load();
                        let mut consent_revoked = false;
                        let mut new_tts_enabled = false;
                        let mut updated_cfg: Option<SolarConfig> = None;
                        if SolarConfig::update(|c| {
                            if check_ai_request_consent(&c.omnibar) != AiConsentVerdict::Allowed {
                                consent_revoked = true;
                                return;
                            }
                            let next = !(c.omnibar.ai_voice_enabled && c.omnibar.ai_voice_tts_auto);
                            c.omnibar.ai_voice_tts_auto = next;
                            if next {
                                c.omnibar.ai_voice_enabled = true;
                            }
                            new_tts_enabled = next;
                            updated_cfg = Some(c.clone());
                        })
                        .is_ok()
                        {
                            if consent_revoked {
                                info!("KVKK consent revoked on disk; shutting down Blaze Live Companion immediately.");
                                break;
                            }
                            if !new_tts_enabled {
                                speaker.stop();
                                state.lock().unwrap().speaking = false;
                                push_qml_event(
                                    &qml_out_tx,
                                    &serde_json::json!({ "type": "voice_state", "state": "idle", "rms": 0.0 }),
                                );
                            }
                            if let Some(cfg_now) = updated_cfg {
                                let new_mtime = fs::metadata(SolarConfig::config_path())
                                    .ok()
                                    .and_then(|m| m.modified().ok());
                                sync_live_daemon_config_from_disk(
                                    cfg_now,
                                    new_mtime,
                                    Some(fresh_secrets),
                                    &state,
                                    &proactive_gate,
                                    &qml_out_tx,
                                );
                            }
                        }
                    }
                    "toggle_desktop_control" => {
                        let allowed_now = {
                            let st = state.lock().unwrap();
                            !st.sensitive_paused && !st.drive_active && !st.copilot_readonly && !st.anticheat_blocked
                        };
                        if allowed_now {
                            let fresh_secrets = BlazeAiSecrets::load();
                            let mut consent_revoked = false;
                            let mut updated_cfg: Option<SolarConfig> = None;
                            if SolarConfig::update(|c| {
                                if check_ai_request_consent(&c.omnibar) != AiConsentVerdict::Allowed {
                                    consent_revoked = true;
                                    return;
                                }
                                c.omnibar.live_desktop_control_enabled =
                                    !c.omnibar.live_desktop_control_enabled;
                                updated_cfg = Some(c.clone());
                            })
                            .is_ok()
                            {
                                if consent_revoked {
                                    info!("KVKK consent revoked on disk; shutting down Blaze Live Companion immediately.");
                                    break;
                                }
                                if let Some(cfg_now) = updated_cfg {
                                    let new_mtime = fs::metadata(SolarConfig::config_path())
                                        .ok()
                                        .and_then(|m| m.modified().ok());
                                    sync_live_daemon_config_from_disk(
                                        cfg_now,
                                        new_mtime,
                                        Some(fresh_secrets),
                                        &state,
                                        &proactive_gate,
                                        &qml_out_tx,
                                    );
                                }
                            }
                        }
                    }
                    "look_now" => {
                        let prompt = if ui_lang().is_tr() {
                            "Şu an ekranımda ne görüyorsun? Kısaca özetle ve gerekiyorsa önemli noktayı işaret et."
                        } else {
                            "What do you see on my screen right now? Summarize briefly and point to anything notable."
                        };
                        dispatch_user_turn(
                            prompt.to_string(),
                            true,
                            state.clone(),
                            proactive_gate.clone(),
                            speaker.clone(),
                            qml_out_tx.clone(),
                        );
                    }
                    "send_text" => {
                        let text = cmd_val
                            .get("text")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        if !text.is_empty() {
                            dispatch_user_turn(
                                text,
                                true,
                                state.clone(),
                                proactive_gate.clone(),
                                speaker.clone(),
                                qml_out_tx.clone(),
                            );
                        }
                    }
                    "start_mic" => {
                        let already_rec = state.lock().unwrap().active_recording.is_some();
                        if !already_rec {
                            handle_toggle_mic(
                                state.clone(),
                                proactive_gate.clone(),
                                speaker.clone(),
                                qml_out_tx.clone(),
                                cmd_tx.clone(),
                            );
                        }
                    }
                    "toggle_mic" => {
                        handle_toggle_mic(
                            state.clone(),
                            proactive_gate.clone(),
                            speaker.clone(),
                            qml_out_tx.clone(),
                            cmd_tx.clone(),
                        );
                    }
                    "vad_finished" => {
                        finalize_mic_and_dispatch(
                            state.clone(),
                            proactive_gate.clone(),
                            speaker.clone(),
                            qml_out_tx.clone(),
                        );
                    }
                    "tool_approval_reply" => {
                        let id = cmd_val.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        let approved = cmd_val.get("approved").and_then(|v| v.as_bool()).unwrap_or(false);
                        handle_tool_approval_reply(&id, approved, state.clone(), qml_out_tx.clone());
                    }
                    _ => {}
                }
            }

            _ = act_ticker.tick() => {
                // Fast-path: zero work when active driving is off
                let now = Instant::now();
                let (pause_exec, resume_exec, axes_apply, spawn_pilot_args) = {
                    let mut st = state.lock().unwrap();
                    if !st.drive_active {
                        (None, None, None, None)
                    } else if st.anticheat_blocked
                        || !st.cfg.omnibar.live_game_driver_enabled
                        || check_ai_request_consent(&st.cfg.omnibar) != AiConsentVerdict::Allowed
                    {
                        // Hard safety abort
                        st.stop_driving(now);
                        push_qml_event(&qml_out_tx, &st.build_sync_profile_event());
                        push_qml_event(&qml_out_tx, &st.build_drive_telemetry_event(AppliedAxes::default()));
                        (None, None, None, None)
                    } else if st.sensitive_paused || st.allowlisted_game.is_none() {
                        // Game unfocused or sensitive window -> atomically pause + neutralize once on transition
                        let changed = !st.drive_paused_unfocused;
                        st.drive_paused_unfocused = true;
                        let pause_ex = if changed {
                            st.drive_generation = st.drive_generation.saturating_add(1);
                            st.drive_in_flight = false;
                            st.drive_controller.neutralize(now);
                            push_qml_event(&qml_out_tx, &st.build_drive_telemetry_event(AppliedAxes::default()));
                            st.uinput_executor.clone()
                        } else {
                            None
                        };
                        (pause_ex, None, None, None)
                    } else {
                        let resumed = st.drive_paused_unfocused;
                        st.drive_paused_unfocused = false;
                        let resume_ex = if resumed { st.uinput_executor.clone() } else { None };
                        let axes = st.drive_controller.step(0.05, now);
                        let exec_opt = st.uinput_executor.clone();
                        let entered_stall = axes.stall_recovery && !st.last_stall_recovery;
                        st.last_stall_recovery = axes.stall_recovery;
                        if entered_stall
                            && st
                                .last_drive_alert
                                .map(|prev| now.saturating_duration_since(prev) >= Duration::from_secs(10))
                                .unwrap_or(true)
                        {
                            st.last_drive_alert = Some(now);
                            push_qml_event(
                                &qml_out_tx,
                                &serde_json::json!({
                                    "type": "bubble_message",
                                    "role": "system",
                                    "text": t(
                                        "Engel algılandı: geri manevra kurtarması devrede.",
                                        "Obstacle detected: reverse escape maneuver active."
                                    ),
                                    "streaming": false,
                                }),
                            );
                        }
                        if now.saturating_duration_since(st.last_telemetry_sent)
                            >= Duration::from_millis(180)
                        {
                            st.last_telemetry_sent = now;
                            push_qml_event(&qml_out_tx, &st.build_drive_telemetry_event(axes));
                        }

                        // System-2 VLM Pilot cadence (~350ms inter-frame gap) when idle for smooth driving
                        let pilot = if !st.drive_in_flight
                            && !st.user_turn_in_flight
                            && st.active_recording.is_none()
                            && now.saturating_duration_since(st.last_pilot_tick)
                                >= Duration::from_millis(350)
                            && st.can_emit_drive_hid()
                        {
                            st.drive_in_flight = true;
                            st.last_pilot_tick = now;
                            Some((
                                st.drive_generation,
                                st.active_output.clone(),
                                st.exclude_rects(),
                                st.allowlisted_game.clone().unwrap_or_else(|| "BeamNG.drive".to_string()),
                                st.drive_goal.clone(),
                            ))
                        } else {
                            None
                        };
                        (None, resume_ex, exec_opt.map(|e| (e, axes)), pilot)
                    }
                };

                if let Some(exec) = pause_exec {
                    exec.set_paused(true);
                }
                if let Some(exec) = resume_exec {
                    exec.set_paused(false);
                }

                if let Some((exec, axes)) = axes_apply {
                    if let Err(err) = exec.apply_axes_sync(axes) {
                        if !err.contains("paused") {
                            warn!("uinput axis write failed ({}); stopping driving safely.", err);
                            handle_drive_stop(
                                &state,
                                &qml_out_tx,
                                Some(t(
                                    "Sanal kontrolcü bağlantısı kesildi, sürüş durduruldu.",
                                    "Virtual controller disconnected, driving stopped.",
                                )),
                            );
                        }
                    }
                }

                if let Some((started_gen, out_name, exclude_rects, game_name, goal)) = spawn_pilot_args {
                    let st_p = state.clone();
                    let qml_p = qml_out_tx.clone();
                    let rt_handle = tokio::runtime::Handle::current();
                    tokio::task::spawn_blocking(move || {
                        run_drive_pilot_frame_blocking(
                            started_gen,
                            out_name,
                            exclude_rects,
                            game_name,
                            goal,
                            st_p,
                            qml_p,
                            rt_handle,
                        );
                    });
                }
            }

            _ = ticker.tick() => {
                // 0. Guard against crashed/exited Quickshell overlay so daemon never sits invisibly
                let overlay_exited = match overlay_child.as_mut() {
                    Some(child) => matches!(child.try_wait(), Ok(Some(_))),
                    None => true,
                };
                if overlay_exited {
                    if overlay_respawns < 2 {
                        overlay_respawns += 1;
                        warn!(
                            "Blaze Live Quickshell overlay exited unexpectedly; respawning ({}/2).",
                            overlay_respawns
                        );
                        overlay_child = spawn_quickshell_overlay();
                    } else {
                        warn!("Blaze Live Quickshell overlay failed repeatedly; exiting daemon cleanly.");
                        break;
                    }
                }

                // 1. Hot-watch config.toml for KVKK revocation or character/palette updates
                let cfg_path = SolarConfig::config_path();
                let current_mtime = fs::metadata(&cfg_path).ok().and_then(|m| m.modified().ok());
                let mtime_changed = {
                    let st = state.lock().unwrap();
                    current_mtime != st.config_mtime
                };
                if mtime_changed {
                    let reloaded = SolarConfig::load();
                    if check_ai_request_consent(&reloaded.omnibar) != AiConsentVerdict::Allowed {
                        info!("KVKK consent revoked while Live Mode running; shutting down immediately.");
                        break;
                    }
                    proactive_gate.set_cooldown_secs(reloaded.omnibar.effective_live_proactive_cooldown_sec());
                    let new_palette = resolve_live_edge_aurora_palette(&reloaded);
                    let mut st = state.lock().unwrap();
                    let driver_disabled = !reloaded.omnibar.live_game_driver_enabled;
                    st.cfg = reloaded;
                    st.secrets = BlazeAiSecrets::load();
                    st.palette = new_palette;
                    st.config_mtime = current_mtime;
                    if driver_disabled && st.stop_driving(Instant::now()) {
                        push_qml_event(&qml_out_tx, &st.build_drive_telemetry_event(AppliedAxes::default()));
                    }
                    push_qml_event(&qml_out_tx, &st.build_sync_profile_event());
                }

                // 2. Check Niri focused window/output + lock screen
                let focus = query_niri_focus_snapshot().await;
                if focus.screen_locked {
                    info!("Screen locked; shutting down Blaze Live Companion immediately.");
                    break;
                }

                let (should_capture, active_out, exclude_rects, prev_dhash, ticker_neutralize) = {
                    let mut st = state.lock().unwrap();
                    let prev_copilot = st.copilot_readonly;
                    let new_sensitive = is_sensitive_window(
                        &focus.app_id,
                        &focus.title,
                        &st.cfg.omnibar.live_sensitive_app_blocklist,
                    );
                    let new_copilot = is_game_copilot_window(
                        &focus.app_id,
                        &focus.title,
                        focus.fullscreen,
                    );
                    let new_anticheat = is_anticheat_hard_blocked(&focus.app_id, &focus.title);
                    let new_allowlisted =
                        allowlisted_driver_game(&focus.app_id, &focus.title).map(str::to_string);
                    let changed = st.active_output != focus.focused_output
                        || st.sensitive_paused != new_sensitive
                        || st.copilot_readonly != new_copilot
                        || st.anticheat_blocked != new_anticheat
                        || st.allowlisted_game != new_allowlisted;
                    if !focus.focused_output.is_empty() {
                        st.active_output = focus.focused_output.clone();
                    }
                    st.focused_app_id = focus.app_id;
                    st.focused_title = focus.title;
                    st.sensitive_paused = new_sensitive;
                    st.anticheat_blocked = new_anticheat;
                    st.allowlisted_game = new_allowlisted;
                    if new_sensitive {
                        st.ring_frames.clear();
                    }
                    // Immediately abort driving if an anti-cheat game gains focus
                    let mut neut_exec = None;
                    if new_anticheat && st.stop_driving(Instant::now()) {
                        push_qml_event(&qml_out_tx, &st.build_drive_telemetry_event(AppliedAxes::default()));
                        push_qml_event(
                            &qml_out_tx,
                            &serde_json::json!({
                                "type": "bubble_message",
                                "role": "system",
                                "text": t(
                                    "Anti-cheat korumalı oyun algılandı: sanal kontrolcü güvenlik için kapatıldı (Salt-Okunur Co-Pilot).",
                                    "Anti-cheat protected game detected: virtual controller disabled for safety (Read-Only Co-Pilot)."
                                ),
                                "streaming": false,
                            }),
                        );
                    } else if st.drive_active && (new_sensitive || st.allowlisted_game.is_none()) {
                        // Immediately atomically pause, bump generation, and neutralize on focus loss / sensitive window!
                        let newly_paused = !st.drive_paused_unfocused;
                        st.drive_paused_unfocused = true;
                        st.drive_controller.neutralize(Instant::now());
                        if newly_paused {
                            st.drive_generation = st.drive_generation.saturating_add(1);
                            st.drive_in_flight = false;
                            neut_exec = st.uinput_executor.clone();
                            push_qml_event(&qml_out_tx, &st.build_drive_telemetry_event(AppliedAxes::default()));
                        }
                    }
                    st.copilot_readonly = new_copilot;
                    // Auto-park avatar cleanly into corner when entering game Co-Pilot unless user positioned it
                    if new_copilot && !prev_copilot && !st.user_dragged_avatar {
                        st.avatar_x = 0.92;
                        st.avatar_y = 0.80;
                        let out_name = st.active_output.clone();
                        push_qml_event(
                            &qml_out_tx,
                            &serde_json::json!({
                                "type": "move_avatar",
                                "output": out_name,
                                "x": 0.92,
                                "y": 0.80,
                            }),
                        );
                    }
                    if changed {
                        push_qml_event(&qml_out_tx, &st.build_sync_profile_event());
                    }

                    let mode = st.cfg.omnibar.live_vision_mode;
                    let capture_ok = mode != LiveVisionMode::EventDriven
                        && !st.sensitive_paused
                        && !st.drive_active
                        && !st.user_turn_in_flight
                        && !st.capture_in_flight
                        && check_ai_request_consent(&st.cfg.omnibar) == AiConsentVerdict::Allowed;
                    if capture_ok {
                        st.capture_in_flight = true;
                    }
                    (
                        capture_ok,
                        st.active_output.clone(),
                        st.exclude_rects(),
                        st.last_dhash,
                        neut_exec,
                    )
                };

                if let Some(exec) = ticker_neutralize {
                    exec.set_paused(true);
                }

                // 3. Background RAM frame ring capture (ContinuousSilent / ContinuousProactive)
                // Guarded by `capture_in_flight` + post-capture TOCTOU re-verification of sensitive/KVKK/mode
                if should_capture {
                    let state_cap = state.clone();
                    let gate_cap = proactive_gate.clone();
                    let speaker_cap = speaker.clone();
                    let qml_cap = qml_out_tx.clone();
                    let cap_max_w = {
                        let st = state.lock().unwrap();
                        if st.cfg.omnibar.is_current_provider_cloud() { 960 } else { 512 }
                    };
                    tokio::task::spawn_blocking(move || {
                        let out_opt = if active_out.is_empty() { None } else { Some(active_out.as_str()) };
                        let frame_res = capture_output_to_ram_jpeg_max_width(out_opt, &exclude_rects, cap_max_w);
                        let Ok(frame) = frame_res else {
                            state_cap.lock().unwrap().capture_in_flight = false;
                            return;
                        };
                        let changed_enough = prev_dhash
                            .map(|prev| dhash_distance(prev, frame.dhash) >= DHASH_CHANGE_THRESHOLD)
                            .unwrap_or(true);
                        let mut trigger_proactive = false;
                        let started_gen = gate_cap.current_generation();
                        {
                            let mut st = state_cap.lock().unwrap();
                            st.capture_in_flight = false;
                            // Re-verify sensitive window, vision mode, and KVKK consent AFTER capture (TOCTOU guard!)
                            if st.sensitive_paused
                                || st.cfg.omnibar.live_vision_mode == LiveVisionMode::EventDriven
                                || check_ai_request_consent(&st.cfg.omnibar) != AiConsentVerdict::Allowed
                            {
                                return;
                            }
                            if !changed_enough {
                                return;
                            }
                            st.last_dhash = Some(frame.dhash);
                            st.ring_frames.push_back(frame.clone());
                            while st.ring_frames.len() > MAX_SILENT_RING_FRAMES {
                                st.ring_frames.pop_front();
                            }
                            let is_busy = st.user_turn_in_flight
                                || st.proactive_in_flight
                                || st.active_recording.is_some()
                                || st.speaking;
                            if st.cfg.omnibar.live_vision_mode == LiveVisionMode::ContinuousProactive
                                && !is_busy
                                && gate_cap.can_trigger(Instant::now())
                            {
                                st.proactive_in_flight = true;
                                trigger_proactive = true;
                            }
                        }
                        if trigger_proactive {
                            run_proactive_inference_blocking(
                                started_gen,
                                frame.vision,
                                state_cap,
                                gate_cap,
                                speaker_cap,
                                qml_cap,
                            );
                        }
                    });
                }
            }
        }
    }

    // Graceful teardown: neutralize & destroy virtual uinput controller FIRST, stop TTS/mic,
    // notify QML overlay, kill child, unlink socket & pid
    shutdown_flag.store(true, Ordering::SeqCst);
    speaker.stop();
    {
        let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
        st.stop_driving(Instant::now());
        if let Some(rec) = st.active_recording.take() {
            rec.cancel();
        }
    }
    push_qml_event(&qml_out_tx, &serde_json::json!({ "type": "shutdown" }));
    std::thread::sleep(Duration::from_millis(100));
    if let Some(ref mut child) = overlay_child {
        let _ = child.kill();
        let _ = child.wait();
    }
    let _ = fs::remove_file(&sock_path);
    let _ = fs::remove_file(&pid_path);

    if let Some(sid) = studio_handoff_session {
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("/usr/bin/solar-shell"));
        let _ = Command::new(exe)
            .args(["omnibar", "--studio", "--session", &sid])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }

    // Exit immediately after graceful teardown so an in-flight blocking Ollama/HTTP worker
    // thread never keeps a zombie daemon process alive after socket & overlay cleanup.
    std::process::exit(0);
}

async fn handle_drive_start_async(
    state: &Arc<Mutex<LiveDaemonState>>,
    qml_tx: &broadcast::Sender<String>,
    goal_opt: Option<&str>,
) -> serde_json::Value {
    // Refresh live Niri focus + fresh config BEFORE validating/creating `/dev/uinput`
    // (eliminates 1s stale focus/Settings/lock window and keeps mutex free during ioctls).
    let fresh_focus = query_niri_focus_snapshot().await;
    if fresh_focus.screen_locked {
        let msg = t(
            "Oturum kilitliyken sürüş modu başlatılamaz.",
            "Cannot start driving mode while session is locked.",
        );
        return serde_json::json!({ "ok": false, "error": msg });
    }
    let fresh_cfg = SolarConfig::load();
    let fresh_sensitive = is_sensitive_window(
        &fresh_focus.app_id,
        &fresh_focus.title,
        &fresh_cfg.omnibar.live_sensitive_app_blocklist,
    );
    let fresh_anticheat = is_anticheat_hard_blocked(&fresh_focus.app_id, &fresh_focus.title);
    let fresh_allowlisted =
        allowlisted_driver_game(&fresh_focus.app_id, &fresh_focus.title).map(str::to_string);

    let (need_new_uinput, game_name) = {
        let mut st = state.lock().unwrap();
        st.cfg = fresh_cfg;
        if !fresh_focus.focused_output.is_empty() {
            st.active_output = fresh_focus.focused_output;
        }
        st.focused_app_id = fresh_focus.app_id;
        st.focused_title = fresh_focus.title;
        st.sensitive_paused = fresh_sensitive;
        st.anticheat_blocked = fresh_anticheat;
        st.allowlisted_game = fresh_allowlisted;

        if !st.cfg.omnibar.live_game_driver_enabled {
            let msg = t(
                "Ayarlarda sanal oyun kontrolcüsü kapalı.",
                "Virtual game controller is disabled in Settings.",
            );
            return serde_json::json!({ "ok": false, "error": msg });
        }
        if check_ai_request_consent(&st.cfg.omnibar) != AiConsentVerdict::Allowed {
            let msg = t(
                "Sürüş modu için önce yapay zeka gizlilik onayı gerekli.",
                "AI privacy consent is required before enabling driving mode.",
            );
            return serde_json::json!({ "ok": false, "error": msg });
        }
        if st.anticheat_blocked {
            let msg = t(
                "Anti-cheat korumalı oyunlarda sanal kontrolcü kesinlikle devre dışıdır (Salt-Okunur Co-Pilot).",
                "Virtual controller is strictly blocked for anti-cheat games (Read-Only Co-Pilot only).",
            );
            push_qml_event(
                qml_tx,
                &serde_json::json!({
                    "type": "bubble_message",
                    "role": "system",
                    "text": msg,
                    "streaming": false,
                }),
            );
            return serde_json::json!({ "ok": false, "error": msg });
        }
        if st.sensitive_paused {
            let msg = t(
                "Hassas pencere algılandı; sürüş modu başlatılamadı.",
                "Sensitive window detected; cannot start driving mode.",
            );
            return serde_json::json!({ "ok": false, "error": msg });
        }
        let Some(gname) = st.allowlisted_game.clone() else {
            let msg = t(
                "Aktif sürüş yalnızca izin listeli tek oyunculu sandbox oyunlarda (ör. BeamNG.drive) açılabilir.",
                "Active driving is only available in allowlisted single-player sandbox games (e.g., BeamNG.drive).",
            );
            push_qml_event(
                qml_tx,
                &serde_json::json!({
                    "type": "bubble_message",
                    "role": "system",
                    "text": msg,
                    "streaming": false,
                }),
            );
            return serde_json::json!({ "ok": false, "error": msg });
        };
        (st.uinput_executor.is_none(), gname)
    };

    // Create `/dev/uinput` device OUTSIDE `state.lock()` on blocking pool
    let created_exec = if need_new_uinput {
        match tokio::task::spawn_blocking(UinputMotorExecutor::new).await {
            Ok(Ok(exec)) => Some(Arc::new(exec)),
            Ok(Err(err)) => {
                push_qml_event(
                    qml_tx,
                    &serde_json::json!({
                        "type": "bubble_message",
                        "role": "system",
                        "text": err,
                        "streaming": false,
                    }),
                );
                return serde_json::json!({ "ok": false, "error": err });
            }
            Err(join_err) => {
                let err = format!("uinput spawn failed: {join_err}");
                return serde_json::json!({ "ok": false, "error": err });
            }
        }
    } else {
        None
    };

    let now = Instant::now();
    let mut st = state.lock().unwrap();
    // Re-verify safety invariants after async creation
    if st.anticheat_blocked
        || st.sensitive_paused
        || st.allowlisted_game.is_none()
        || !st.cfg.omnibar.live_game_driver_enabled
        || check_ai_request_consent(&st.cfg.omnibar) != AiConsentVerdict::Allowed
    {
        if let Some(exec) = created_exec {
            exec.destroy_sync();
        }
        return serde_json::json!({
            "ok": false,
            "error": t("Güvenlik durumu değişti; sürüş başlatılmadı.", "Safety state changed; driving aborted."),
        });
    }
    if let Some(exec) = created_exec {
        if let Some(prev) = st.uinput_executor.replace(exec) {
            prev.destroy_sync();
        }
    } else if let Some(ref exec) = st.uinput_executor {
        exec.set_paused(false);
    }
    if let Some(g) = goal_opt {
        st.drive_goal = g.to_string();
    }
    st.drive_generation = st.drive_generation.saturating_add(1);
    st.drive_active = true;
    st.drive_paused_unfocused = false;
    st.bubble_open = true;
    st.drive_frames = 0;
    st.drive_in_flight = false;
    st.drive_controller.neutralize(now);
    st.last_pilot_tick = now
        .checked_sub(Duration::from_secs(2))
        .unwrap_or(now);

    push_qml_event(qml_tx, &st.build_drive_telemetry_event(AppliedAxes::default()));
    push_qml_event(qml_tx, &st.build_sync_profile_event());
    let banner = if ui_lang().is_tr() {
        format!(
            "{} için sanal Xbox 360 kolu devrede! Hedef: \"{}\". Acil bırakmak için \"dur\" de veya Super+Alt+Boşluk'a bas.",
            game_name, st.drive_goal
        )
    } else {
        format!(
            "Virtual Xbox 360 controller active for {}! Goal: \"{}\". Say \"stop\" or press Super+Alt+Space anytime.",
            game_name, st.drive_goal
        )
    };
    push_qml_event(
        qml_tx,
        &serde_json::json!({
            "type": "bubble_message",
            "role": "system",
            "text": banner,
            "streaming": false,
        }),
    );

    serde_json::json!({
        "ok": true,
        "drive_active": true,
        "game": game_name,
        "goal": st.drive_goal,
    })
}

fn handle_drive_stop(
    state: &Arc<Mutex<LiveDaemonState>>,
    qml_tx: &broadcast::Sender<String>,
    reason_opt: Option<&str>,
) -> serde_json::Value {
    let mut st = state.lock().unwrap();
    let was_active = st.stop_driving(Instant::now());
    push_qml_event(qml_tx, &st.build_sync_profile_event());
    push_qml_event(qml_tx, &st.build_drive_telemetry_event(AppliedAxes::default()));
    if was_active {
        let msg = reason_opt.unwrap_or_else(|| {
            t(
                "Sürüş durduruldu ve sanal kontrolcü serbest bırakıldı.",
                "Driving stopped and virtual controller released.",
            )
        });
        push_qml_event(
            qml_tx,
            &serde_json::json!({
                "type": "bubble_message",
                "role": "system",
                "text": msg,
                "streaming": false,
            }),
        );
    }
    serde_json::json!({ "ok": true, "drive_active": false })
}

struct DriveInFlightGuard(Arc<Mutex<LiveDaemonState>>, u64);
impl Drop for DriveInFlightGuard {
    fn drop(&mut self) {
        if let Ok(mut st) = self.0.lock() {
            // Only clear `drive_in_flight` if this task still belongs to the active generation!
            if st.drive_generation == self.1 {
                st.drive_in_flight = false;
            }
        }
    }
}

fn run_drive_pilot_frame_blocking(
    started_gen: u64,
    active_out: String,
    exclude_rects: Vec<(f64, f64, f64, f64)>,
    game_name: String,
    goal: String,
    state: Arc<Mutex<LiveDaemonState>>,
    qml_tx: broadcast::Sender<String>,
    rt_handle: tokio::runtime::Handle,
) {
    let _guard = DriveInFlightGuard(state.clone(), started_gen);

    let (omni_cfg, secrets, session_id) = {
        let st = state.lock().unwrap();
        if st.drive_generation != started_gen || !st.can_emit_drive_hid() {
            return;
        }
        (
            st.cfg.omnibar.clone(),
            st.secrets.clone(),
            st.memory_store.active_session_id.clone(),
        )
    };

    let out_opt = if active_out.is_empty() {
        None
    } else {
        Some(active_out.as_str())
    };
    let pilot_max_w = if omni_cfg.is_current_provider_cloud() { 768 } else { 448 };
    let Ok(frame) = capture_output_to_ram_jpeg_max_width(out_opt, &exclude_rects, pilot_max_w) else {
        return;
    };

    // Feed dHash into stall-recovery detector (re-verifying generation & ALL safety invariants!)
    {
        let mut st = state.lock().unwrap();
        if st.drive_generation != started_gen || !st.can_emit_drive_hid() {
            return;
        }
        st.drive_controller
            .record_frame_dhash(frame.dhash, Instant::now());
    }

    let mut effective_cfg = prepare_live_effective_config(&omni_cfg, false, false);
    effective_cfg.ai_prompt_enhancer_enabled = false;
    effective_cfg.ai_thinking_mode = false;
    let prompt = build_drive_pilot_prompt(&game_name, &goal, ui_lang().is_tr());
    let empty_history: Vec<ChatMessage> = Vec::new();
    let empty_facts = Vec::new();

    let res = send_chat_completion_with_session_streaming(
        &effective_cfg,
        &secrets,
        &empty_facts,
        &empty_history,
        &prompt,
        &[frame.vision],
        false,
        &session_id,
        None,
        None,
    );

    let Ok(ChatCompletionOutcome::Reply { cleaned_text, .. }) = res else {
        return;
    };

    let parsed = parse_live_actions(&cleaned_text);
    let mut tap_exec: Option<(Arc<UinputMotorExecutor>, Option<String>, Option<(i32, i32)>)> = None;
    let mut alert_to_emit: Option<String> = None;
    {
        let mut st = state.lock().unwrap();
        // Discard stale reply if generation bumped (e.g. EmergencyBrake / Nudge / stop / goal change)
        // OR if ANY safety invariant (allowlist, anti-cheat, sensitive, Settings, KVKK) changed!
        if st.drive_generation != started_gen || !st.can_emit_drive_hid() {
            return;
        }
        if let Some(ref dcmd) = parsed.drive_cmd {
            st.drive_controller.set_target(dcmd.clone(), Instant::now());
            st.drive_frames = st.drive_frames.saturating_add(1);
            if dcmd.button.is_some() || dcmd.dpad.is_some() {
                if let Some(ref exec) = st.uinput_executor {
                    tap_exec = Some((exec.clone(), dcmd.button.clone(), dcmd.dpad));
                }
            }
        }
        // Strictly silent during normal driving: only surface explicit emergency alerts (>= 10s cooldown)
        if let Some(ref alert_msg) = parsed.drive_alert {
            let now = Instant::now();
            if st
                .last_drive_alert
                .map(|prev| now.saturating_duration_since(prev) >= Duration::from_secs(10))
                .unwrap_or(true)
            {
                st.last_drive_alert = Some(now);
                alert_to_emit = Some(alert_msg.clone());
            }
        }
    }

    if let Some((exec, btn_opt, dpad_opt)) = tap_exec {
        let st_tap = state.clone();
        rt_handle.spawn(async move {
            if let Some(btn) = btn_opt {
                let ok = {
                    let st = st_tap.lock().unwrap();
                    st.drive_generation == started_gen && st.can_emit_drive_hid()
                };
                if ok {
                    let _ = exec.tap_button_async(&btn).await;
                }
            }
            if let Some((dx, dy)) = dpad_opt {
                let ok = {
                    let st = st_tap.lock().unwrap();
                    st.drive_generation == started_gen && st.can_emit_drive_hid()
                };
                if ok {
                    let _ = exec.tap_dpad_async(dx, dy).await;
                }
            }
        });
    }

    if let Some(ref expr) = parsed.expression {
        push_qml_event(
            &qml_tx,
            &serde_json::json!({ "type": "set_expression", "expression": expr }),
        );
    }
    if let Some(alert) = alert_to_emit {
        push_qml_event(
            &qml_tx,
            &serde_json::json!({
                "type": "bubble_message",
                "role": "assistant",
                "text": alert,
                "streaming": false,
            }),
        );
    }
}

fn handle_toggle_mic(
    state: Arc<Mutex<LiveDaemonState>>,
    proactive_gate: Arc<ProactiveGate>,
    speaker: VoiceSpeaker,
    qml_tx: broadcast::Sender<String>,
    cmd_tx: mpsc::UnboundedSender<serde_json::Value>,
) {
    // Half-duplex barge-in: stop TTS immediately
    speaker.stop();
    proactive_gate.bump_user_generation();

    let already_recording = state.lock().unwrap().active_recording.is_some();
    if already_recording {
        finalize_mic_and_dispatch(state, proactive_gate, speaker, qml_tx);
        return;
    }

    match ActiveRecording::start_streaming_with_vad(true) {
        Ok((rec, rms_atomic, vad_rx)) => {
            {
                let mut st = state.lock().unwrap();
                st.speaking = false;
                st.active_recording = Some(rec);
            }
            push_qml_event(
                &qml_tx,
                &serde_json::json!({ "type": "voice_state", "state": "listening", "rms": 0.1 }),
            );

            // Stream RMS to QML until VAD endpoints or recording stops
            let state_rms = state.clone();
            let qml_rms = qml_tx.clone();
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_millis(90)).await;
                    let still_rec = state_rms.lock().unwrap().active_recording.is_some();
                    if !still_rec {
                        break;
                    }
                    let rms = f32::from_bits(rms_atomic.load(Ordering::Relaxed));
                    push_qml_event(
                        &qml_rms,
                        &serde_json::json!({ "type": "voice_state", "state": "listening", "rms": rms }),
                    );
                }
            });

            tokio::spawn(async move {
                if vad_rx.recv().await.is_ok() {
                    let _ = cmd_tx.send(serde_json::json!({ "cmd": "vad_finished" }));
                }
            });
        }
        Err(err) => {
            push_qml_event(
                &qml_tx,
                &serde_json::json!({
                    "type": "bubble_message",
                    "role": "system",
                    "text": err,
                    "streaming": false,
                }),
            );
        }
    }
}

fn finalize_mic_and_dispatch(
    state: Arc<Mutex<LiveDaemonState>>,
    proactive_gate: Arc<ProactiveGate>,
    speaker: VoiceSpeaker,
    qml_tx: broadcast::Sender<String>,
) {
    let rec_opt = state.lock().unwrap().active_recording.take();
    let Some(rec) = rec_opt else {
        return;
    };
    push_qml_event(
        &qml_tx,
        &serde_json::json!({ "type": "voice_state", "state": "thinking", "rms": 0.0 }),
    );
    let (omni_cfg, secrets) = {
        let st = state.lock().unwrap();
        (st.cfg.omnibar.clone(), st.secrets.clone())
    };
    tokio::task::spawn_blocking(move || match rec.stop_and_transcribe_for_cfg(&omni_cfg, &secrets) {
        Ok(transcript) if !transcript.trim().is_empty() => {
            dispatch_user_turn(transcript, true, state, proactive_gate, speaker, qml_tx);
        }
        Ok(_) => {
            push_qml_event(
                &qml_tx,
                &serde_json::json!({ "type": "voice_state", "state": "idle", "rms": 0.0 }),
            );
        }
        Err(err) => {
            push_qml_event(
                &qml_tx,
                &serde_json::json!({ "type": "voice_state", "state": "idle", "rms": 0.0 }),
            );
            push_qml_event(
                &qml_tx,
                &serde_json::json!({
                    "type": "bubble_message",
                    "role": "system",
                    "text": err,
                    "streaming": false,
                }),
            );
        }
    });
}

fn dispatch_user_turn(
    user_text: String,
    attach_vision: bool,
    state: Arc<Mutex<LiveDaemonState>>,
    proactive_gate: Arc<ProactiveGate>,
    speaker: VoiceSpeaker,
    qml_tx: broadcast::Sender<String>,
) {
    // Phase 2 <1ms Instant Voice/Chat Driving Reflex Override when actively driving
    let instant_override = {
        let st = state.lock().unwrap();
        if st.drive_active {
            parse_instant_drive_override(&user_text)
        } else {
            None
        }
    };
    if let Some(ov) = instant_override {
        speaker.stop();
        proactive_gate.bump_user_generation();
        // Reset voice state back to idle so voice-triggered reflex commands never leave AvatarCanvas stuck on "thinking"
        push_qml_event(
            &qml_tx,
            &serde_json::json!({ "type": "voice_state", "state": "idle", "rms": 0.0 }),
        );
        push_qml_event(
            &qml_tx,
            &serde_json::json!({
                "type": "bubble_message",
                "role": "user",
                "text": user_text,
                "streaming": false,
            }),
        );
        match ov {
            InstantDriveOverride::StopDriving => {
                handle_drive_stop(&state, &qml_tx, None);
            }
            InstantDriveOverride::EmergencyBrake => {
                let now = Instant::now();
                let (exec_opt, axes, telem) = {
                    let mut st = state.lock().unwrap();
                    if !st.can_emit_drive_hid() {
                        (None, AppliedAxes::default(), st.build_drive_telemetry_event(AppliedAxes::default()))
                    } else {
                        st.drive_generation = st.drive_generation.saturating_add(1);
                        st.drive_in_flight = false;
                        st.drive_controller.set_target(
                            DriveCommand {
                                steer: 0.0,
                                throttle: 0.0,
                                brake: 1.0,
                                handbrake: true,
                                duration_ms: 1400,
                                ..Default::default()
                            },
                            now,
                        );
                        let a = st.drive_controller.step(0.25, now);
                        (
                            st.uinput_executor.clone(),
                            a,
                            st.build_drive_telemetry_event(a),
                        )
                    }
                };
                if let Some(exec) = exec_opt {
                    if exec.apply_axes_sync(axes).is_ok() {
                        push_qml_event(&qml_tx, &telem);
                        push_qml_event(
                            &qml_tx,
                            &serde_json::json!({
                                "type": "bubble_message",
                                "role": "system",
                                "text": t("Acil fren uygulandı!", "Emergency brake applied!"),
                                "streaming": false,
                            }),
                        );
                    } else {
                        push_qml_event(
                            &qml_tx,
                            &serde_json::json!({
                                "type": "bubble_message",
                                "role": "system",
                                "text": t("Oyun odakta olmadığı için kontrolcü nötr tutuldu.", "Game not focused; controller kept neutral."),
                                "streaming": false,
                            }),
                        );
                    }
                } else {
                    push_qml_event(
                        &qml_tx,
                        &serde_json::json!({
                            "type": "bubble_message",
                            "role": "system",
                            "text": t("Oyun odakta olmadığı için kontrolcü nötr tutuldu.", "Game not focused; controller kept neutral."),
                            "streaming": false,
                        }),
                    );
                }
            }
            InstantDriveOverride::ResetVehicle => {
                let exec_opt = {
                    let st = state.lock().unwrap();
                    if st.can_emit_drive_hid() {
                        st.uinput_executor.clone().map(|e| (e, st.drive_generation))
                    } else {
                        None
                    }
                };
                if let Some((exec, gen)) = exec_opt {
                    if let Ok(handle) = tokio::runtime::Handle::try_current() {
                        let st_tap = state.clone();
                        handle.spawn(async move {
                            let ok = {
                                let st = st_tap.lock().unwrap();
                                st.drive_generation == gen && st.can_emit_drive_hid()
                            };
                            if ok {
                                let _ = exec.tap_button_async("reset").await;
                            }
                        });
                    }
                    push_qml_event(
                        &qml_tx,
                        &serde_json::json!({
                            "type": "bubble_message",
                            "role": "system",
                            "text": t("Araç sıfırlanıyor (Select/Back).", "Resetting vehicle (Select/Back)."),
                            "streaming": false,
                        }),
                    );
                } else {
                    push_qml_event(
                        &qml_tx,
                        &serde_json::json!({
                            "type": "bubble_message",
                            "role": "system",
                            "text": t("Oyun odakta olmadığı için araç sıfırlama gönderilmedi.", "Game not focused; vehicle reset suppressed."),
                            "streaming": false,
                        }),
                    );
                }
            }
            InstantDriveOverride::ChangeCamera => {
                let exec_opt = {
                    let st = state.lock().unwrap();
                    if st.can_emit_drive_hid() {
                        st.uinput_executor.clone().map(|e| (e, st.drive_generation))
                    } else {
                        None
                    }
                };
                if let Some((exec, gen)) = exec_opt {
                    if let Ok(handle) = tokio::runtime::Handle::try_current() {
                        let st_tap = state.clone();
                        handle.spawn(async move {
                            let ok = {
                                let st = st_tap.lock().unwrap();
                                st.drive_generation == gen && st.can_emit_drive_hid()
                            };
                            if ok {
                                let _ = exec.tap_button_async("camera").await;
                            }
                        });
                    }
                    push_qml_event(
                        &qml_tx,
                        &serde_json::json!({
                            "type": "bubble_message",
                            "role": "system",
                            "text": t("Kamera açısı değiştiriliyor.", "Switching camera view."),
                            "streaming": false,
                        }),
                    );
                } else {
                    push_qml_event(
                        &qml_tx,
                        &serde_json::json!({
                            "type": "bubble_message",
                            "role": "system",
                            "text": t("Oyun odakta olmadığı için kamera değişimi gönderilmedi.", "Game not focused; camera switch suppressed."),
                            "streaming": false,
                        }),
                    );
                }
            }
            InstantDriveOverride::Nudge(cmd) => {
                let now = Instant::now();
                let (exec_opt, axes, telem) = {
                    let mut st = state.lock().unwrap();
                    if !st.can_emit_drive_hid() {
                        (None, AppliedAxes::default(), st.build_drive_telemetry_event(AppliedAxes::default()))
                    } else {
                        st.drive_generation = st.drive_generation.saturating_add(1);
                        st.drive_in_flight = false;
                        st.drive_controller.set_target(cmd, now);
                        let a = st.drive_controller.step(0.15, now);
                        (
                            st.uinput_executor.clone(),
                            a,
                            st.build_drive_telemetry_event(a),
                        )
                    }
                };
                if let Some(exec) = exec_opt {
                    if exec.apply_axes_sync(axes).is_ok() {
                        push_qml_event(&qml_tx, &telem);
                    }
                }
            }
        }
        return;
    }

    // Concurrency guard: ignore overlapping user turn triggers while a turn is already running
    let started_drive_gen = {
        let mut st = state.lock().unwrap();
        if st.user_turn_in_flight {
            return;
        }
        st.user_turn_in_flight = true;
        st.bubble_open = true;
        // When driving, natural instructions (e.g. "kırmızı spor araba seç ve şehirde gez")
        // immediately become the active pilot's driving objective and preempt older pilot frames!
        if st.drive_active {
            st.drive_goal = user_text.clone();
            st.drive_generation = st.drive_generation.saturating_add(1);
            st.drive_in_flight = false;
            push_qml_event(&qml_tx, &st.build_sync_profile_event());
        }
        st.drive_generation
    };

    // Immediate barge-in & proactive preemption
    speaker.stop();
    proactive_gate.bump_user_generation();

    push_qml_event(
        &qml_tx,
        &serde_json::json!({
            "type": "bubble_message",
            "role": "user",
            "text": user_text,
            "streaming": false,
        }),
    );
    push_qml_event(
        &qml_tx,
        &serde_json::json!({ "type": "voice_state", "state": "thinking", "rms": 0.0 }),
    );
    push_qml_event(
        &qml_tx,
        &serde_json::json!({ "type": "set_expression", "expression": "attentive" }),
    );

    tokio::task::spawn_blocking(move || {
        struct UserTurnInFlightGuard(Arc<Mutex<LiveDaemonState>>);
        impl Drop for UserTurnInFlightGuard {
            fn drop(&mut self) {
                if let Ok(mut st) = self.0.lock() {
                    st.user_turn_in_flight = false;
                }
            }
        }
        let _turn_guard = UserTurnInFlightGuard(state.clone());

        let (
            omni_cfg,
            secrets,
            memory_facts,
            history,
            session_id,
            active_output,
            focused_app,
            focused_title,
            sensitive_paused,
            copilot_readonly,
            exclude_rects,
            cached_ring,
        ) = {
            let mut st = state.lock().unwrap();
            let user_msg = ChatMessage {
                role: ChatRole::User,
                content: user_text.clone(),
                timestamp: Local::now().to_rfc3339(),
                speaker_name: "User".to_string(),
                character_id: None,
                model_tag: String::new(),
                suggested_actions: Vec::new(),
                thinking_text: String::new(),
                file_proposals: Vec::new(),
                web_links: Vec::new(),
                command_proposals: Vec::new(),
                tool_steps: Vec::new(),
                plan_cards: Vec::new(),
                subagent_steps: Vec::new(),
                generated_images: Vec::new(),
                attached_image_count: usize::from(attach_vision && !st.sensitive_paused),
                changed_files: Vec::new(),
                grill_cards: Vec::new(),
                character_learnings: Vec::new(),
                duration_secs: 0,
                cyber_findings: Vec::new(),
                cyber_audit_summary: String::new(),
                cyber_evidence_count: 0,
            };
            let persist_chat = st.cfg.omnibar.ai_persist_chat;
            let _ = st.memory_store.append_message(user_msg, persist_chat);
            let ring_visions: Vec<VisionAttachment> =
                st.ring_frames.iter().map(|f| f.vision.clone()).collect();
            (
                st.cfg.omnibar.clone(),
                st.secrets.clone(),
                st.memory_store.memory_facts.clone(),
                st.memory_store.messages.clone(),
                st.memory_store.active_session_id.clone(),
                st.active_output.clone(),
                st.focused_app_id.clone(),
                st.focused_title.clone(),
                st.sensitive_paused,
                st.copilot_readonly,
                st.exclude_rects(),
                ring_visions,
            )
        };

        // Re-verify KVKK consent right before capture/inference (`_turn_guard` resets `user_turn_in_flight`)
        if check_ai_request_consent(&omni_cfg) != AiConsentVerdict::Allowed {
            push_qml_event(
                &qml_tx,
                &serde_json::json!({ "type": "voice_state", "state": "idle", "rms": 0.0 }),
            );
            push_qml_event(
                &qml_tx,
                &serde_json::json!({
                    "type": "set_expression",
                    "expression": omni_cfg.companion_expression.as_str(),
                }),
            );
            return;
        }

        let mut visions: Vec<VisionAttachment> = Vec::new();
        let is_cloud_route = omni_cfg.is_current_provider_cloud();
        if attach_vision && !sensitive_paused {
            // For Cloud APIs in continuous modes, attach 1 recent temporal frame alongside live frame.
            // For Local Ollama, NEVER stack multiple frames — send strictly 1 crisp <=720px frame so
            // local VLMs (e.g. qwen3.5:4b) respond in 2-5 seconds instead of saturating KV cache!
            if is_cloud_route
                && omni_cfg.live_vision_mode != LiveVisionMode::EventDriven
                && !cached_ring.is_empty()
            {
                if let Some(prev_f) = cached_ring.last() {
                    visions.push(prev_f.clone());
                }
            }
            let out_opt = if active_output.is_empty() {
                None
            } else {
                Some(active_output.as_str())
            };
            let turn_max_w = if is_cloud_route { 1024 } else { 720 };
            match capture_output_to_ram_jpeg_max_width(out_opt, &exclude_rects, turn_max_w) {
                Ok(frame) => {
                    visions.push(frame.vision);
                }
                Err(e) if visions.is_empty() => {
                    warn!("Live screen capture skipped: {}", e);
                }
                Err(_) => {}
            }
            // Post-capture TOCTOU guard covering BOTH Ok and Err paths so pre-sensitive ring frames never leak
            if state.lock().unwrap().sensitive_paused {
                visions.clear();
            }
        }

        let drive_active_now = state.lock().unwrap().drive_active;
        let effective_cfg = prepare_live_effective_config(
            &omni_cfg,
            !(copilot_readonly || drive_active_now),
            is_cloud_route,
        );
        let augmented_prompt = build_live_turn_prompt(
            &user_text,
            false,
            &focused_app,
            &focused_title,
            copilot_readonly,
            drive_active_now,
            effective_cfg.ai_agent_tools_enabled,
            effective_cfg.live_desktop_control_enabled && effective_cfg.ai_agent_tools_enabled,
            ui_lang().is_tr(),
        );
        let llm_history = prepare_live_history_for_turn(history, augmented_prompt, true);

        // Stream live phase, tool steps, and answer deltas directly into the floating QML chat bubble!
        let (live_tx, live_rx) = async_channel::unbounded::<LiveTurnEvent>();
        let model_hint = effective_cfg.ai_model.clone();
        push_qml_event(
            &qml_tx,
            &serde_json::json!({
                "type": "stream_status",
                "status": format!(
                    "{} ({})",
                    t("Düşünüyor", "Thinking"),
                    model_hint
                ),
            }),
        );
        let qml_stream = qml_tx.clone();
        let stream_bridge = std::thread::spawn(move || {
            let mut filter = LiveStreamPreviewFilter::default();
            let mut pending_preview: Option<String> = None;
            let mut last_delta_sent: Option<Instant> = None;
            let throttle = Duration::from_millis(40);

            let flush_preview = |pending: &mut Option<String>, last_sent: &mut Option<Instant>| {
                if let Some(text) = pending.take() {
                    push_qml_event(
                        &qml_stream,
                        &serde_json::json!({
                            "type": "stream_delta",
                            "text": text,
                        }),
                    );
                    *last_sent = Some(Instant::now());
                }
            };

            while let Ok(ev) = live_rx.recv_blocking() {
                match ev {
                    LiveTurnEvent::PhaseChanged(lbl) => {
                        flush_preview(&mut pending_preview, &mut last_delta_sent);
                        push_qml_event(
                            &qml_stream,
                            &serde_json::json!({ "type": "stream_status", "status": lbl }),
                        );
                    }
                    LiveTurnEvent::StepUpdated(step) => {
                        flush_preview(&mut pending_preview, &mut last_delta_sent);
                        push_qml_event(
                            &qml_stream,
                            &serde_json::json!({
                                "type": "stream_status",
                                "status": format!("{}: {}", step.tool, step.target),
                            }),
                        );
                    }
                    LiveTurnEvent::AnswerReset => {
                        let cleared = filter.reset();
                        pending_preview = None;
                        last_delta_sent = None;
                        push_qml_event(
                            &qml_stream,
                            &serde_json::json!({
                                "type": "stream_delta",
                                "text": cleared,
                            }),
                        );
                    }
                    LiveTurnEvent::AnswerDelta(delta) => {
                        let was_suppressed = filter.is_suppressed();
                        if let Some(preview) = filter.push_delta(&delta) {
                            let force_now = preview.is_empty()
                                || filter.is_suppressed()
                                || last_delta_sent
                                    .map(|t0| t0.elapsed() >= throttle)
                                    .unwrap_or(true);
                            pending_preview = Some(preview);
                            if force_now {
                                flush_preview(&mut pending_preview, &mut last_delta_sent);
                            }
                        } else if !was_suppressed && filter.is_suppressed() {
                            flush_preview(&mut pending_preview, &mut last_delta_sent);
                        }
                    }
                    _ => {}
                }
            }
            flush_preview(&mut pending_preview, &mut last_delta_sent);
        });

        let res = send_chat_completion_with_session_streaming(
            &effective_cfg,
            &secrets,
            &memory_facts,
            &llm_history,
            &user_text,
            &visions,
            false,
            &session_id,
            None,
            Some(live_tx),
        );
        let _ = stream_bridge.join();
        push_qml_event(&qml_tx, &serde_json::json!({ "type": "stream_end" }));

        match res {
            Ok(ChatCompletionOutcome::Reply {
                cleaned_text,
                file_proposals,
                command_proposals,
                ..
            }) => {
                let parsed = parse_live_actions(&cleaned_text);
                let display_text = parsed.clean_text.clone();

                let (active_out, auto_tts, voice_id, default_expr) = {
                    let mut st = state.lock().unwrap();
                    if !display_text.trim().is_empty()
                        || !file_proposals.is_empty()
                        || !command_proposals.is_empty()
                    {
                        let assistant_msg = ChatMessage {
                            role: ChatRole::Assistant,
                            content: display_text.clone(),
                            timestamp: Local::now().to_rfc3339(),
                            speaker_name: st.cfg.omnibar.effective_companion_name(),
                            character_id: st.cfg.omnibar.active_character(),
                            model_tag: st.cfg.omnibar.ai_model.clone(),
                            suggested_actions: Vec::new(),
                            thinking_text: String::new(),
                            file_proposals: file_proposals.clone(),
                            web_links: Vec::new(),
                            command_proposals: command_proposals.clone(),
                            tool_steps: Vec::new(),
                            plan_cards: Vec::new(),
                            subagent_steps: Vec::new(),
                            generated_images: Vec::new(),
                            attached_image_count: 0,
                            changed_files: Vec::new(),
                            grill_cards: Vec::new(),
                            character_learnings: Vec::new(),
                            duration_secs: 0,
                            cyber_findings: Vec::new(),
                            cyber_audit_summary: String::new(),
                            cyber_evidence_count: 0,
                        };
                        let persist_chat = st.cfg.omnibar.ai_persist_chat;
                        let _ = st.memory_store.append_message(assistant_msg, persist_chat);
                    }

                    // Queue Studio-parity file & command approvals when NOT in game Co-Pilot or active driving mode
                    if !st.copilot_readonly && !st.drive_active {
                        for fp in file_proposals {
                            st.approval_seq += 1;
                            let id = format!("file-{}", st.approval_seq);
                            let summary = format!("{} ({} B)", fp.display_path, fp.content.len());
                            st.pending_approvals
                                .insert(id.clone(), LivePendingApproval::File(fp));
                            push_qml_event(
                                &qml_tx,
                                &serde_json::json!({
                                    "type": "tool_approval_request",
                                    "id": id,
                                    "kind": "file_edit",
                                    "title": t("Dosya Değişikliği Onayı", "File Edit Approval"),
                                    "summary": summary,
                                }),
                            );
                        }
                        for cp in command_proposals {
                            if cp.blocked_reason.is_some() {
                                continue;
                            }
                            st.approval_seq += 1;
                            let id = format!("cmd-{}", st.approval_seq);
                            let summary = format!("{} — {}", cp.title, cp.command);
                            st.pending_approvals
                                .insert(id.clone(), LivePendingApproval::Command(cp));
                            push_qml_event(
                                &qml_tx,
                                &serde_json::json!({
                                    "type": "tool_approval_request",
                                    "id": id,
                                    "kind": "run_command",
                                    "title": t("Komut Çalıştırma Onayı", "Command Approval"),
                                    "summary": summary,
                                }),
                            );
                        }
                    }

                    (
                        st.active_output.clone(),
                        st.cfg.omnibar.ai_voice_enabled && st.cfg.omnibar.ai_voice_tts_auto,
                        st.cfg.omnibar.effective_tts_voice(),
                        st.cfg.omnibar.companion_expression.as_str().to_string(),
                    )
                };

                emit_parsed_live_actions(&parsed, &active_out, &state, &qml_tx);
                if let Some(ref dcmd) = parsed.drive_cmd {
                    let tap_opt = {
                        let mut st = state.lock().unwrap();
                        if st.drive_generation == started_drive_gen && st.can_emit_drive_hid() {
                            st.drive_controller.set_target(dcmd.clone(), Instant::now());
                            st.drive_frames = st.drive_frames.saturating_add(1);
                            st.uinput_executor.clone().map(|e| (e, dcmd.button.clone(), dcmd.dpad))
                        } else {
                            None
                        }
                    };
                    if let Some((exec, btn_opt, dpad_opt)) = tap_opt {
                        if let Ok(handle) = tokio::runtime::Handle::try_current() {
                            let st_tap = state.clone();
                            handle.spawn(async move {
                                if let Some(btn) = btn_opt {
                                    let ok = {
                                        let st = st_tap.lock().unwrap();
                                        st.drive_generation == started_drive_gen && st.can_emit_drive_hid()
                                    };
                                    if ok {
                                        let _ = exec.tap_button_async(&btn).await;
                                    }
                                }
                                if let Some((dx, dy)) = dpad_opt {
                                    let ok = {
                                        let st = st_tap.lock().unwrap();
                                        st.drive_generation == started_drive_gen && st.can_emit_drive_hid()
                                    };
                                    if ok {
                                        let _ = exec.tap_dpad_async(dx, dy).await;
                                    }
                                }
                            });
                        }
                    }
                }
                if parsed.expression.is_none() {
                    push_qml_event(
                        &qml_tx,
                        &serde_json::json!({ "type": "set_expression", "expression": default_expr }),
                    );
                }
                if !display_text.trim().is_empty() {
                    push_qml_event(
                        &qml_tx,
                        &serde_json::json!({
                            "type": "bubble_message",
                            "role": "assistant",
                            "text": display_text,
                            "streaming": false,
                        }),
                    );
                }

                if !parsed.desktop_actions.is_empty() && effective_cfg.ai_agent_tools_enabled {
                    execute_desktop_actions_sequence(
                        &parsed.desktop_actions,
                        &active_out,
                        &state,
                        &qml_tx,
                    );
                }

                if auto_tts && !display_text.trim().is_empty() {
                    state.lock().unwrap().speaking = true;
                    push_qml_event(
                        &qml_tx,
                        &serde_json::json!({ "type": "voice_state", "state": "speaking", "rms": 0.45 }),
                    );
                    let qml_done = qml_tx.clone();
                    let st_done = state.clone();
                    if let Err(err) = speaker.speak_async(display_text, voice_id, move || {
                        st_done.lock().unwrap().speaking = false;
                        push_qml_event(
                            &qml_done,
                            &serde_json::json!({ "type": "voice_state", "state": "idle", "rms": 0.0 }),
                        );
                    }) {
                        warn!("Live TTS speak_async failed: {}", err);
                        state.lock().unwrap().speaking = false;
                        push_qml_event(
                            &qml_tx,
                            &serde_json::json!({ "type": "voice_state", "state": "idle", "rms": 0.0 }),
                        );
                        push_qml_event(
                            &qml_tx,
                            &serde_json::json!({
                                "type": "bubble_message",
                                "role": "system",
                                "text": err,
                                "streaming": false,
                            }),
                        );
                    }
                } else {
                    push_qml_event(
                        &qml_tx,
                        &serde_json::json!({ "type": "voice_state", "state": "idle", "rms": 0.0 }),
                    );
                }
            }
            Ok(ChatCompletionOutcome::FallbackToWebSearch { url, .. }) => {
                let default_expr = state
                    .lock()
                    .unwrap()
                    .cfg
                    .omnibar
                    .companion_expression
                    .as_str()
                    .to_string();
                push_qml_event(
                    &qml_tx,
                    &serde_json::json!({ "type": "set_expression", "expression": default_expr }),
                );
                push_qml_event(
                    &qml_tx,
                    &serde_json::json!({ "type": "voice_state", "state": "idle", "rms": 0.0 }),
                );
                push_qml_event(
                    &qml_tx,
                    &serde_json::json!({
                        "type": "bubble_message",
                        "role": "system",
                        "text": format!(
                            "{}: {}",
                            t("API anahtarı veya yerel Ollama hazır değil", "API key or local Ollama is not configured"),
                            url
                        ),
                        "streaming": false,
                    }),
                );
            }
            Err(err) => {
                let default_expr = state
                    .lock()
                    .unwrap()
                    .cfg
                    .omnibar
                    .companion_expression
                    .as_str()
                    .to_string();
                push_qml_event(
                    &qml_tx,
                    &serde_json::json!({ "type": "set_expression", "expression": default_expr }),
                );
                push_qml_event(
                    &qml_tx,
                    &serde_json::json!({ "type": "voice_state", "state": "idle", "rms": 0.0 }),
                );
                push_qml_event(
                    &qml_tx,
                    &serde_json::json!({
                        "type": "bubble_message",
                        "role": "system",
                        "text": err,
                        "streaming": false,
                    }),
                );
            }
        }
    });
}

fn run_proactive_inference_blocking(
    started_gen: u64,
    frame_vision: VisionAttachment,
    state: Arc<Mutex<LiveDaemonState>>,
    proactive_gate: Arc<ProactiveGate>,
    speaker: VoiceSpeaker,
    qml_tx: broadcast::Sender<String>,
) {
    struct ProactiveInFlightGuard(Arc<Mutex<LiveDaemonState>>);
    impl Drop for ProactiveInFlightGuard {
        fn drop(&mut self) {
            if let Ok(mut st) = self.0.lock() {
                st.proactive_in_flight = false;
            }
        }
    }
    let _proactive_guard = ProactiveInFlightGuard(state.clone());

    let (omni_cfg, secrets, memory_facts, history, session_id, active_out, app_id, title, copilot) = {
        let st = state.lock().unwrap();
        (
            st.cfg.omnibar.clone(),
            st.secrets.clone(),
            st.memory_store.memory_facts.clone(),
            st.memory_store.messages.clone(),
            st.memory_store.active_session_id.clone(),
            st.active_output.clone(),
            st.focused_app_id.clone(),
            st.focused_title.clone(),
            st.copilot_readonly,
        )
    };

    if check_ai_request_consent(&omni_cfg) != AiConsentVerdict::Allowed {
        return;
    }

    let mut effective_cfg = prepare_live_effective_config(&omni_cfg, false, false);
    effective_cfg.ai_prompt_enhancer_enabled = false;
    effective_cfg.ai_thinking_mode = false;

    let raw_proactive = "Observe the current screen silently.";
    let prompt = build_live_turn_prompt(
        raw_proactive,
        true,
        &app_id,
        &title,
        copilot,
        false,
        false,
        false,
        ui_lang().is_tr(),
    );
    let llm_history = prepare_live_history_for_turn(history, prompt, false);

    let res = send_chat_completion_with_session_streaming(
        &effective_cfg,
        &secrets,
        &memory_facts,
        &llm_history,
        raw_proactive,
        &[frame_vision],
        false,
        &session_id,
        None,
        None,
    );

    let Ok(ChatCompletionOutcome::Reply { cleaned_text, .. }) = res else {
        return;
    };
    let parsed = parse_live_actions(&cleaned_text);
    if !proactive_gate.accept_proactive_result(started_gen, &parsed, Instant::now()) {
        // Silently discarded ([NOOP] or user turn preempted this proactive tick)
        return;
    }

    emit_parsed_live_actions(&parsed, &active_out, &state, &qml_tx);
    state.lock().unwrap().bubble_open = true;
    push_qml_event(
        &qml_tx,
        &serde_json::json!({
            "type": "bubble_message",
            "role": "assistant",
            "text": parsed.clean_text,
            "streaming": false,
            "proactive": true,
        }),
    );

    let (auto_tts, voice_id) = {
        let st = state.lock().unwrap();
        (
            st.cfg.omnibar.ai_voice_enabled && st.cfg.omnibar.ai_voice_tts_auto,
            st.cfg.omnibar.effective_tts_voice(),
        )
    };
    if auto_tts && !parsed.clean_text.trim().is_empty() {
        state.lock().unwrap().speaking = true;
        push_qml_event(
            &qml_tx,
            &serde_json::json!({ "type": "voice_state", "state": "speaking", "rms": 0.45 }),
        );
        let qml_done = qml_tx.clone();
        let st_done = state.clone();
        if speaker
            .speak_async(parsed.clean_text, voice_id, move || {
                st_done.lock().unwrap().speaking = false;
                push_qml_event(
                    &qml_done,
                    &serde_json::json!({ "type": "voice_state", "state": "idle", "rms": 0.0 }),
                );
            })
            .is_err()
        {
            state.lock().unwrap().speaking = false;
            push_qml_event(
                &qml_tx,
                &serde_json::json!({ "type": "voice_state", "state": "idle", "rms": 0.0 }),
            );
        }
    }
}

fn desktop_control_allowed_now(state: &Arc<Mutex<LiveDaemonState>>) -> Option<Vec<(f64, f64, f64, f64)>> {
    // Re-check live session lock, fresh disk config, and live Niri focus BEFORE locking
    // `state` so desktop actuation fails closed even inside the 1 Hz ticker window.
    if let Some(pstate) = crate::magic_pointer_evdev::read_compositor_pointer_state() {
        if pstate.session_locked {
            return None;
        }
    }
    let fresh_cfg = SolarConfig::load();
    if !fresh_cfg.omnibar.live_desktop_control_enabled
        || !fresh_cfg.omnibar.ai_agent_tools_enabled
        || check_ai_request_consent(&fresh_cfg.omnibar) != AiConsentVerdict::Allowed
    {
        return None;
    }
    if let Some((app_id, title)) = query_niri_focused_window_sync() {
        if is_sensitive_window(
            &app_id,
            &title,
            &fresh_cfg.omnibar.live_sensitive_app_blocklist,
        ) || is_anticheat_hard_blocked(&app_id, &title)
            || allowlisted_driver_game(&app_id, &title).is_some()
            || is_game_copilot_window(&app_id, &title, false)
        {
            return None;
        }
    }

    let st = state.lock().unwrap();
    if st.shutdown_flag.load(Ordering::SeqCst)
        || st.sensitive_paused
        || st.anticheat_blocked
        || st.copilot_readonly
        || st.drive_active
        || !st.cfg.omnibar.live_desktop_control_enabled
        || !st.cfg.omnibar.ai_agent_tools_enabled
        || check_ai_request_consent(&st.cfg.omnibar) != AiConsentVerdict::Allowed
    {
        return None;
    }
    Some(st.exclude_rects())
}

fn execute_desktop_actions_sequence(
    actions: &[DesktopAction],
    active_out: &str,
    state: &Arc<Mutex<LiveDaemonState>>,
    qml_tx: &broadcast::Sender<String>,
) {
    let Some(_) = desktop_control_allowed_now(state) else {
        return;
    };

    let (out_geo, global_geo) = query_niri_output_and_global_geometry(active_out);
    let mut actuator: Option<UinputDesktopActuator> = None;

    for action in actions {
        let Some(excludes) = desktop_control_allowed_now(state) else {
            break;
        };
        match action {
            DesktopAction::MoveCursor { x, y, label } => {
                // Visual independent AI cursor glide ONLY — never moves user's OS mouse
                push_qml_event(
                    qml_tx,
                    &serde_json::json!({
                        "type": "ai_cursor",
                        "output": active_out,
                        "x": x,
                        "y": y,
                        "mode": "move",
                        "label": label,
                        "duration_ms": 10_000,
                    }),
                );
                std::thread::sleep(Duration::from_millis(140));
            }
            DesktopAction::Click {
                x,
                y,
                button,
                label,
            } => {
                if is_point_inside_exclude_rects(*x, *y, &excludes) {
                    warn!("Refusing AI desktop click inside Live overlay exclude_rects ({:.2},{:.2})", x, y);
                    continue;
                }
                push_qml_event(
                    qml_tx,
                    &serde_json::json!({
                        "type": "ai_cursor",
                        "output": active_out,
                        "x": x,
                        "y": y,
                        "mode": "click",
                        "label": label,
                        "duration_ms": 10_000,
                    }),
                );
                std::thread::sleep(Duration::from_millis(160));
                if desktop_control_allowed_now(state).is_none() {
                    break;
                }
                if actuator.is_none() {
                    match UinputDesktopActuator::create() {
                        Ok(dev) => actuator = Some(dev),
                        Err(err) => {
                            push_qml_event(
                                qml_tx,
                                &serde_json::json!({
                                    "type": "bubble_message",
                                    "role": "system",
                                    "text": err,
                                    "streaming": false,
                                }),
                            );
                            break;
                        }
                    }
                }
                if let Some(ref mut dev) = actuator {
                    let (ax, ay) = map_output_norm_to_global_abs(*x, *y, out_geo, global_geo);
                    if let Err(err) = dev.click_abs(ax, ay, *button) {
                        warn!("Desktop click failed: {}", err);
                        break;
                    }
                }
            }
            DesktopAction::PasteText {
                x,
                y,
                text,
                select_all,
                save,
                label,
            } => {
                if let (Some(px), Some(py)) = (x, y) {
                    if is_point_inside_exclude_rects(*px, *py, &excludes) {
                        warn!("Refusing AI desktop paste click inside Live overlay exclude_rects ({:.2},{:.2})", px, py);
                        continue;
                    }
                    push_qml_event(
                        qml_tx,
                        &serde_json::json!({
                            "type": "ai_cursor",
                            "output": active_out,
                            "x": px,
                            "y": py,
                            "mode": "paste",
                            "label": label,
                            "duration_ms": 12_000,
                        }),
                    );
                    std::thread::sleep(Duration::from_millis(160));
                }
                if desktop_control_allowed_now(state).is_none() {
                    break;
                }
                if let Err(err) = set_wayland_clipboard_text(text) {
                    push_qml_event(
                        qml_tx,
                        &serde_json::json!({
                            "type": "bubble_message",
                            "role": "system",
                            "text": err,
                            "streaming": false,
                        }),
                    );
                    break;
                }
                if actuator.is_none() {
                    match UinputDesktopActuator::create() {
                        Ok(dev) => actuator = Some(dev),
                        Err(err) => {
                            push_qml_event(
                                qml_tx,
                                &serde_json::json!({
                                    "type": "bubble_message",
                                    "role": "system",
                                    "text": err,
                                    "streaming": false,
                                }),
                            );
                            break;
                        }
                    }
                }
                if let Some(ref mut dev) = actuator {
                    if let (Some(px), Some(py)) = (x, y) {
                        let (ax, ay) =
                            map_output_norm_to_global_abs(*px, *py, out_geo, global_geo);
                        if let Err(err) = dev.click_abs(ax, ay, DesktopMouseButton::Left) {
                            warn!("Desktop paste focus click failed: {}", err);
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(140));
                    }
                    if desktop_control_allowed_now(state).is_none() {
                        break;
                    }
                    if *select_all {
                        let _ = dev.send_key_combo("ctrl+a");
                        std::thread::sleep(Duration::from_millis(55));
                    }
                    if let Err(err) = dev.send_key_combo("ctrl+v") {
                        warn!("Desktop paste Ctrl+V failed: {}", err);
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(140));
                    if *save && desktop_control_allowed_now(state).is_some() {
                        let _ = dev.send_key_combo("ctrl+s");
                    }
                }
            }
            DesktopAction::KeyCombo { keys, label } => {
                if is_blocked_key_combo(keys) {
                    continue;
                }
                if actuator.is_none() {
                    match UinputDesktopActuator::create() {
                        Ok(dev) => actuator = Some(dev),
                        Err(_) => break,
                    }
                }
                if !label.is_empty() {
                    push_qml_event(
                        qml_tx,
                        &serde_json::json!({
                            "type": "stream_status",
                            "status": label,
                        }),
                    );
                }
                if let Some(ref mut dev) = actuator {
                    let _ = dev.send_key_combo(keys);
                    std::thread::sleep(Duration::from_millis(60));
                }
            }
            DesktopAction::Scroll { x, y, delta, label } => {
                if is_point_inside_exclude_rects(*x, *y, &excludes) {
                    continue;
                }
                push_qml_event(
                    qml_tx,
                    &serde_json::json!({
                        "type": "ai_cursor",
                        "output": active_out,
                        "x": x,
                        "y": y,
                        "mode": "scroll",
                        "label": label,
                        "duration_ms": 8000,
                    }),
                );
                if actuator.is_none() {
                    match UinputDesktopActuator::create() {
                        Ok(dev) => actuator = Some(dev),
                        Err(_) => break,
                    }
                }
                if let Some(ref mut dev) = actuator {
                    let (ax, ay) = map_output_norm_to_global_abs(*x, *y, out_geo, global_geo);
                    let _ = dev.scroll_abs(ax, ay, *delta);
                    std::thread::sleep(Duration::from_millis(60));
                }
            }
        }
    }

    if let Some(dev) = actuator {
        dev.destroy_sync();
    }
}

fn emit_parsed_live_actions(
    parsed: &ParsedLiveReply,
    active_out: &str,
    state: &Arc<Mutex<LiveDaemonState>>,
    qml_tx: &broadcast::Sender<String>,
) {
    if let Some(ref expr) = parsed.expression {
        push_qml_event(
            qml_tx,
            &serde_json::json!({ "type": "set_expression", "expression": expr }),
        );
    }
    if let Some(ref mv) = parsed.move_target {
        if let Ok(mut st) = state.lock() {
            st.avatar_x = mv.x;
            st.avatar_y = mv.y;
        }
        push_qml_event(
            qml_tx,
            &serde_json::json!({
                "type": "move_avatar",
                "output": active_out,
                "x": mv.x,
                "y": mv.y,
            }),
        );
    }
    if let Some(ref pt) = parsed.point_target {
        push_qml_event(
            qml_tx,
            &serde_json::json!({
                "type": "point_at",
                "output": active_out,
                "x": pt.x,
                "y": pt.y,
                "label": pt.label,
                "duration_ms": pt.duration_ms,
            }),
        );
    }
}

fn handle_tool_approval_reply(
    id: &str,
    approved: bool,
    state: Arc<Mutex<LiveDaemonState>>,
    qml_tx: broadcast::Sender<String>,
) {
    let pending = state.lock().unwrap().pending_approvals.remove(id);
    let Some(item) = pending else {
        return;
    };
    if !approved {
        push_qml_event(
            &qml_tx,
            &serde_json::json!({
                "type": "bubble_message",
                "role": "system",
                "text": t("İşlem reddedildi.", "Action declined."),
                "streaming": false,
            }),
        );
        return;
    }

    let home_dir = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string()));
    let outcome = match item {
        LivePendingApproval::File(prop) => apply_approved_file_proposal(&prop, &home_dir)
            .map(|p| format!("{}: {}", t("Dosya güncellendi", "File updated"), p.display())),
        LivePendingApproval::Command(prop) => launch_approved_command_in_terminal(&prop).map(|_| {
            format!(
                "{}: {}",
                t("Komut terminalde başlatıldı", "Command launched in terminal"),
                prop.title
            )
        }),
    };

    let msg = match outcome {
        Ok(ok) => ok,
        Err(err) => format!("{}: {}", t("İşlem başarısız", "Action failed"), err),
    };
    push_qml_event(
        &qml_tx,
        &serde_json::json!({
            "type": "bubble_message",
            "role": "system",
            "text": msg,
            "streaming": false,
        }),
    );
}

// ============================================================================
// Unit Tests (Covering all 5 Review Focus Edge Cases)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use solar_common::{AiPrivacyConsentScope, BlazeAiProvider};

    #[test]
    fn sensitive_window_and_game_copilot_classifiers_prevent_false_positives() {
        // Sensitive windows MUST pause grim capture
        assert!(is_sensitive_window("org.keepassxc.KeePassXC", "Database - KeePassXC", &[]));
        assert!(is_sensitive_window("Bitwarden", "Bitwarden Vault", &[]));
        assert!(is_sensitive_window("firefox", "Bank - Private Browsing", &[]));
        assert!(is_sensitive_window("firefox", "Gizli Pencere - Mozilla Firefox", &[]));
        assert!(is_sensitive_window("polkit-gnome-authentication-agent-1", "Authenticate", &[]));
        assert!(is_sensitive_window(
            "custom-bank-app",
            "My Balance",
            &["bank-app".to_string()]
        ));

        // Normal apps MUST NOT trigger sensitive pause
        assert!(!is_sensitive_window("code", "live_companion.rs - Visual Studio Code", &[]));
        assert!(!is_sensitive_window("firefox", "Rust Documentation", &[]));
        assert!(!is_sensitive_window("steam_app_284160", "BeamNG.drive", &[]));

        // Strict Game-Only Co-Pilot classifier:
        // Games -> true
        assert!(is_game_copilot_window("steam_app_284160", "BeamNG.drive", true));
        assert!(is_game_copilot_window("gamescope", "NTE", true));
        assert!(is_game_copilot_window("BeamNG.drive.x64.exe", "BeamNG.drive", false));
        assert!(is_game_copilot_window("net.lutris.Lutris", "Lutris", true));

        // Fullscreen IDEs, terminals, browsers & creative engines -> MUST BE FALSE!
        assert!(!is_game_copilot_window("code", "BlazeFedora - Visual Studio Code", true));
        assert!(!is_game_copilot_window("dev.zed.Zed", "main.rs", true));
        assert!(!is_game_copilot_window("kitty", "nvim", true));
        assert!(!is_game_copilot_window("firefox", "YouTube", true));
        assert!(!is_game_copilot_window("org.blender.Blender", "Scene.blend", true));
        assert!(!is_game_copilot_window("godot", "Godot Engine", true));
        assert!(!is_game_copilot_window("unity", "Unity Editor", true));
        assert!(!is_game_copilot_window("alacritty", "cargo test", true));
    }

    #[test]
    fn masked_dhash_ignores_avatar_rect_and_detects_external_changes() {
        let w = 90u32;
        let h = 80u32;
        let mut frame_a = vec![40u8; (w * h * 3) as usize];
        // Add horizontal gradient pattern outside avatar area
        for y in 0..h {
            for x in 0..w {
                let idx = ((y * w + x) * 3) as usize;
                frame_a[idx] = ((x * 255) / w) as u8;
                frame_a[idx + 1] = ((y * 255) / h) as u8;
                frame_a[idx + 2] = 100;
            }
        }

        // Avatar sits in bottom-right rect (0.78..0.96, 0.70..0.95)
        let avatar_mask = [(0.75, 0.65, 0.25, 0.35)];
        let hash_a = compute_masked_dhash(&frame_a, w, h, &avatar_mask);

        // Mutate pixels strictly INSIDE avatar mask -> hash MUST be identical!
        let mut frame_avatar_moved = frame_a.clone();
        for y in 56..h {
            for x in 70..w {
                let idx = ((y * w + x) * 3) as usize;
                frame_avatar_moved[idx] = 255;
                frame_avatar_moved[idx + 1] = 0;
                frame_avatar_moved[idx + 2] = 255;
            }
        }
        let hash_avatar_only = compute_masked_dhash(&frame_avatar_moved, w, h, &avatar_mask);
        assert_eq!(dhash_distance(hash_a, hash_avatar_only), 0);

        // Mutate pixels OUTSIDE avatar mask (e.g. left half inverted) -> large distance
        let mut frame_scene_changed = frame_a.clone();
        for y in 0..50 {
            for x in 0..50 {
                let idx = ((y * w + x) * 3) as usize;
                frame_scene_changed[idx] = 255 - frame_scene_changed[idx];
                frame_scene_changed[idx + 1] = 255 - frame_scene_changed[idx + 1];
            }
        }
        let hash_scene = compute_masked_dhash(&frame_scene_changed, w, h, &avatar_mask);
        assert!(dhash_distance(hash_a, hash_scene) >= DHASH_CHANGE_THRESHOLD);
    }

    #[test]
    fn parse_live_actions_clamps_bounds_handles_malformed_json_and_strips_tags() {
        // 1. Valid JSON with out-of-bounds coords and unknown expression
        let raw = r#"Sağ viraja dikkat et! [BLAZE_LIVE_ACTIONS]{"move":{"x":1.8,"y":-0.4},"point":{"x":2.5,"y":-1.0,"label":"Fren noktası","duration_ms":99999},"expression":"excited"}[/BLAZE_LIVE_ACTIONS]"#;
        let parsed = parse_live_actions(raw);
        assert!(!parsed.is_noop);
        assert_eq!(parsed.clean_text, "Sağ viraja dikkat et!");
        assert_eq!(
            parsed.move_target,
            Some(ParsedMoveTarget { x: 0.95, y: 0.05 })
        );
        assert_eq!(
            parsed.point_target,
            Some(ParsedPointTarget {
                x: 0.98,
                y: 0.02,
                label: "Fren noktası".to_string(),
                duration_ms: 12_000,
            })
        );
        assert_eq!(parsed.expression.as_deref(), Some("excited"));

        // 2. Malformed JSON & unknown expression -> degrades gracefully, tags stripped
        let broken = r#"Kodda satır 42 eksik. [BLAZE_LIVE_ACTIONS]{"move":{"x":0.5,"y":BROKEN[/BLAZE_LIVE_ACTIONS]"#;
        let parsed_broken = parse_live_actions(broken);
        assert_eq!(parsed_broken.clean_text, "Kodda satır 42 eksik.");
        assert!(parsed_broken.move_target.is_none());

        // 3. Unclosed tag from truncated local Ollama output -> tag stripped cleanly
        let unclosed = r#"Bakıyorum [BLAZE_LIVE_ACTIONS]{"expression":"nonexistent_face""#;
        let parsed_unclosed = parse_live_actions(unclosed);
        assert_eq!(parsed_unclosed.clean_text, "Bakıyorum");
        assert!(parsed_unclosed.expression.is_none());

        // 4. [NOOP] proactive silence
        let noop = parse_live_actions("  [NOOP]  ");
        assert!(noop.is_noop);
        assert!(noop.clean_text.is_empty());
    }

    #[test]
    fn proactive_gate_enforces_cooldown_noop_and_user_preemption() {
        let gate = ProactiveGate::new(12);
        let t0 = Instant::now();
        assert!(gate.can_trigger(t0));

        // NOOP must never be accepted or reset cooldown
        let gen0 = gate.current_generation();
        let noop_reply = parse_live_actions("[NOOP]");
        assert!(!gate.accept_proactive_result(gen0, &noop_reply, t0));
        assert!(gate.can_trigger(t0));

        // User speech/text arriving while proactive inference is in flight preempts it!
        let valid_reply = parse_live_actions("Viraj geliyor!");
        gate.bump_user_generation();
        assert!(!gate.accept_proactive_result(gen0, &valid_reply, t0));

        // Fresh proactive turn on latest generation succeeds and starts 12s cooldown
        let gen1 = gate.current_generation();
        assert!(gate.accept_proactive_result(gen1, &valid_reply, t0));
        assert!(!gate.can_trigger(t0 + Duration::from_secs(5)));
        assert!(gate.can_trigger(t0 + Duration::from_secs(12)));
    }

    #[test]
    fn kvkk_preflight_blocks_missing_and_enforces_local_only_boundary() {
        let mut cfg = OmnibarConfig::default();
        assert_eq!(check_ai_request_consent(&cfg), AiConsentVerdict::MissingConsent);

        cfg.ai_provider = BlazeAiProvider::Gemini;
        cfg.grant_ai_privacy_consent(AiPrivacyConsentScope::LocalOnly, "2026-12-06T12:00:00Z");
        // LocalOnly switches to Ollama -> Allowed
        assert_eq!(check_ai_request_consent(&cfg), AiConsentVerdict::Allowed);

        // Manually forcing Cloud provider under LocalOnly -> blocked!
        cfg.ai_provider = BlazeAiProvider::Gemini;
        assert!(matches!(
            check_ai_request_consent(&cfg),
            AiConsentVerdict::CloudConsentRequired { .. }
        ));
    }

    #[test]
    fn stale_socket_recovery_and_idempotent_stop_in_tempdir() {
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("blaze-live.sock");
        let pid = dir.path().join("blaze-live.pid");

        // Create a stale dead socket file (no listener behind it)
        fs::write(&sock, b"stale").unwrap();
        fs::write(&pid, b"999999").unwrap();
        assert!(sock.exists());

        // Stale socket check MUST detect dead socket, unlink it, and return false
        assert!(!check_or_clean_stale_socket(&sock));
        assert!(!sock.exists());

        // Idempotent stop MUST succeed cleanly even when nothing is running
        stop_live_companion_at(&sock, &pid);
        assert!(!sock.exists());
        assert!(!pid.exists());
    }

    #[tokio::test]
    async fn phase1_motor_executor_is_strictly_read_only() {
        let exec = ReadOnlyCoPilotExecutor;
        assert!(exec.is_read_only());
        let res = exec
            .execute_action(&LiveMotorAction::GamepadAxis {
                axis: "steer".to_string(),
                value: 0.5,
            })
            .await;
        assert!(res.is_err());
    }

    #[test]
    fn parse_live_actions_extracts_phase2_drive_command_and_strips_tag() {
        let raw = r#"Sağa yumuşak dönüyorum! [BLAZE_LIVE_ACTIONS]{"drive":{"steer":0.35,"throttle":0.5,"brake":0.0,"handbrake":false,"duration_ms":1200,"button":"camera"},"expression":"excited"}[/BLAZE_LIVE_ACTIONS]"#;
        let parsed = parse_live_actions(raw);
        assert_eq!(parsed.clean_text, "Sağa yumuşak dönüyorum!");
        assert_eq!(parsed.expression.as_deref(), Some("excited"));
        let dcmd = parsed.drive_cmd.expect("drive command should parse");
        assert!((dcmd.steer - 0.35).abs() < 1e-5);
        assert!((dcmd.throttle - 0.50).abs() < 1e-5);
        assert_eq!(dcmd.duration_ms, 1200);
        assert_eq!(dcmd.button.as_deref(), Some("camera"));

        let prompt = build_drive_pilot_prompt("BeamNG.drive", "Şehirde gez", true);
        assert!(prompt.contains("BeamNG.drive"));
        assert!(prompt.contains("SOHBET ETME"));
        assert!(prompt.contains("BLAZE_LIVE_ACTIONS"));
        assert!(prompt.contains("Şehirde gez"));
    }

    #[test]
    fn live_effective_config_forces_direct_single_model_route_and_quickshell_strips_legacy_env() {
        let mut cfg = OmnibarConfig::default();
        cfg.subagent_router.active_brain = solar_common::AiBrainMode::Hybrid;
        cfg.subagent_router.auto_subagents_enabled = true;
        cfg.ai_agent_tools_enabled = true;
        cfg.ai_web_research_enabled = true;

        let eff_user = prepare_live_effective_config(&cfg, true, false);
        assert_eq!(eff_user.subagent_router.active_brain, solar_common::AiBrainMode::Auto);
        assert!(!eff_user.subagent_router.auto_subagents_enabled);
        assert!(eff_user.ai_agent_tools_enabled);
        assert!(!eff_user.ai_web_research_enabled);

        let eff_pilot = prepare_live_effective_config(&cfg, false, false);
        assert_eq!(eff_pilot.subagent_router.active_brain, solar_common::AiBrainMode::Auto);
        assert!(!eff_pilot.ai_agent_tools_enabled);
        assert!(!eff_pilot.ai_web_research_enabled);

        let cmd = build_live_quickshell_command(BLAZE_LIVE_OVERLAY_QML);
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args, vec!["-p".to_string(), BLAZE_LIVE_OVERLAY_QML.to_string()]);
        let removed: Vec<String> = cmd
            .get_envs()
            .filter_map(|(k, v)| v.is_none().then(|| k.to_string_lossy().into_owned()))
            .collect();
        for key in [
            "LD_LIBRARY_PATH",
            "QT_PLUGIN_PATH",
            "QT_QPA_PLATFORM_PLUGIN_PATH",
            "QML2_IMPORT_PATH",
            "QML_IMPORT_PATH",
        ] {
            assert!(
                removed.iter().any(|k| k == key),
                "expected legacy env {key} to be removed"
            );
        }
    }

    #[test]
    fn wayland_display_picker_prefers_lowest_numeric_socket_and_skips_locks() {
        let picked = pick_wayland_display_from_entries(vec![
            "wayland-10".to_string(),
            "wayland-1.lock".to_string(),
            "wayland-2".to_string(),
            "pipewire-0".to_string(),
        ]);
        assert_eq!(picked.as_deref(), Some("wayland-2"));
        assert_eq!(
            pick_wayland_display_from_entries(vec!["wayland-1.lock".to_string()]),
            None
        );
    }

    #[test]
    fn live_provider_toggle_clears_remote_base_url_and_enforces_kvkk_and_keys() {
        // 1. OpenAiCompatible remote URL -> Local Ollama clears custom URL & resets cloud model
        let mut cfg = OmnibarConfig::default();
        cfg.grant_ai_privacy_consent(
            AiPrivacyConsentScope::CloudAndLocal,
            "2026-12-06T12:00:00Z",
        );
        cfg.ai_provider = solar_common::BlazeAiProvider::OpenAiCompatible;
        cfg.ai_custom_base_url = "https://openrouter.ai/api/v1".to_string();
        cfg.ai_model = "openai/gpt-4o-mini".to_string();
        assert!(cfg.is_current_provider_cloud());

        let empty_secrets = BlazeAiSecrets::default();
        let plan = plan_live_provider_toggle(&cfg, &empty_secrets);
        assert_eq!(
            plan,
            LiveProviderTogglePlan::SwitchToLocal {
                model: "qwen3.5:4b".to_string(),
                clear_custom_base_url: true,
            }
        );
        assert!(apply_live_provider_toggle_plan(&mut cfg, &plan));
        assert_eq!(cfg.ai_provider, solar_common::BlazeAiProvider::Ollama);
        assert_eq!(cfg.ai_model, "qwen3.5:4b");
        assert!(cfg.ai_custom_base_url.is_empty());
        assert!(!cfg.is_current_provider_cloud());

        // 2. Local -> Cloud blocked when Gemini API key is missing
        assert_eq!(
            plan_live_provider_toggle(&cfg, &empty_secrets),
            LiveProviderTogglePlan::BlockedMissingKey
        );

        // 3. Local -> Cloud succeeds with Gemini key + CloudAndLocal consent and clears local custom URL
        cfg.ai_custom_base_url = "http://127.0.0.1:11434".to_string();
        let mut secrets = BlazeAiSecrets::default();
        secrets.gemini_key = "test-gemini-key".to_string();
        let to_cloud = plan_live_provider_toggle(&cfg, &secrets);
        assert_eq!(
            to_cloud,
            LiveProviderTogglePlan::SwitchToCloud {
                model: solar_common::BlazeAiProvider::Gemini
                    .default_model()
                    .to_string(),
                clear_custom_base_url: true,
            }
        );
        assert!(apply_live_provider_toggle_plan(&mut cfg, &to_cloud));
        assert_eq!(cfg.ai_provider, solar_common::BlazeAiProvider::Gemini);
        assert!(cfg.ai_custom_base_url.is_empty());
        assert!(cfg.is_current_provider_cloud());

        // 4. Switching from Gemini with a leftover OpenAI-compatible loopback URL clears it cleanly
        cfg.ai_custom_base_url = "http://127.0.0.1:8080/v1".to_string();
        let to_local_from_gemini = plan_live_provider_toggle(&cfg, &secrets);
        assert_eq!(
            to_local_from_gemini,
            LiveProviderTogglePlan::SwitchToLocal {
                model: "qwen3.5:4b".to_string(),
                clear_custom_base_url: true,
            }
        );
        assert!(apply_live_provider_toggle_plan(
            &mut cfg,
            &to_local_from_gemini
        ));
        assert!(cfg.ai_custom_base_url.is_empty());
        assert_eq!(cfg.effective_ai_base_url(), "http://127.0.0.1:11434");

        // 5. LocalOnly consent blocks Cloud switch even when Gemini key exists
        cfg.grant_ai_privacy_consent(AiPrivacyConsentScope::LocalOnly, "2026-12-06T12:00:00Z");
        assert_eq!(
            plan_live_provider_toggle(&cfg, &secrets),
            LiveProviderTogglePlan::BlockedConsent
        );
    }

    #[test]
    fn live_stream_preview_filter_holds_back_partial_tags_and_handles_answer_reset() {
        let mut f = LiveStreamPreviewFilter::default();
        assert_eq!(f.push_delta("BeamNG "), Some("BeamNG".to_string()));
        // Partial prefix of `[BLAZE_LIVE_ACTIONS` MUST NOT leak token-by-token
        assert_eq!(f.push_delta("["), None);
        assert_eq!(f.push_delta("BLAZE_LIVE_"), None);
        // Full tag stops streaming and preserves clean prose
        assert_eq!(f.push_delta("ACTIONS]{\"move\":{\"x\":0.5}}[/BLAZE_LIVE_ACTIONS]"), None);
        assert!(f.is_suppressed());
        assert_eq!(f.push_delta("trailing"), None);

        // AnswerReset (e.g. after [KOMUT_CALISTIR] step) clears buffer & re-enables streaming
        assert_eq!(f.reset(), "");
        assert!(!f.is_suppressed());
        assert_eq!(f.push_delta("Başlatıldı!"), Some("Başlatıldı!".to_string()));

        // Action-tag-only response with zero leading prose clears cleanly without leaking `[`
        let mut f2 = LiveStreamPreviewFilter::default();
        assert_eq!(f2.push_delta("["), None);
        assert_eq!(f2.push_delta("BLAZE_LIVE_ACTIONS"), Some(String::new()));
        assert!(f2.is_suppressed());

        // False-alarm bracket `[BLAZE]` releases cleanly once it diverges from `[BLAZE_LIVE_ACTIONS`
        let mut f3 = LiveStreamPreviewFilter::default();
        assert_eq!(f3.push_delta("[BLAZE"), None);
        assert_eq!(f3.push_delta("] ok"), Some("[BLAZE] ok".to_string()));
        assert!(!f3.is_suppressed());
    }

    #[test]
    fn live_turn_prompt_gating_and_history_injection_preserve_context_and_archetype() {
        // Desktop tools prompt gated strictly on !proactive && !copilot && !drive && allow_desktop_tools
        let desktop_on = build_live_turn_prompt(
            "steam uzerinden BeamNG baslat",
            false,
            "steam",
            "Steam",
            false,
            false,
            true,
            true,
            true,
        );
        assert!(desktop_on.contains("[KOMUT_CALISTIR:"));
        assert!(desktop_on.contains("284160"));
        assert!(desktop_on.contains("\"desktop\""));

        let desktop_disabled = build_live_turn_prompt(
            "steam uzerinden BeamNG baslat",
            false,
            "steam",
            "Steam",
            false,
            false,
            false,
            false,
            true,
        );
        assert!(!desktop_disabled.contains("[KOMUT_CALISTIR:"));
        assert!(!desktop_disabled.contains("\"desktop\""));

        let copilot = build_live_turn_prompt(
            "ne yapayim?",
            false,
            "nte",
            "NTE",
            true,
            false,
            true,
            true,
            true,
        );
        assert!(!copilot.contains("[KOMUT_CALISTIR:"));
        assert!(!copilot.contains("\"desktop\""));
        assert!(copilot.contains("Salt-Okunur Co-Pilot"));

        let driving = build_live_turn_prompt(
            "saga don",
            false,
            "steam_app_284160",
            "BeamNG.drive",
            false,
            true,
            true,
            true,
            true,
        );
        assert!(!driving.contains("[KOMUT_CALISTIR:"));
        assert!(!driving.contains("\"desktop\""));
        assert!(driving.contains("Xbox 360"));

        // Silent driving pilot prompt MUST enforce JSON-only (no chatter)
        let silent_pilot = build_drive_pilot_prompt("BeamNG.drive", "Yolda akıcı sür", true);
        assert!(silent_pilot.contains("SOHBET ETME"));
        assert!(silent_pilot.contains("\"drive\""));

        let action_with_desktop = parse_live_actions(
            r#"Kod sağdaki editöre yapıştırıldı. [BLAZE_LIVE_ACTIONS]{"desktop":[{"type":"paste_text","x":0.75,"y":0.50,"text":"<p>ok</p>","label":"VS Code"}],"expression":"happy"}[/BLAZE_LIVE_ACTIONS]"#,
        );
        assert_eq!(action_with_desktop.clean_text, "Kod sağdaki editöre yapıştırıldı.");
        assert_eq!(action_with_desktop.desktop_actions.len(), 1);
        assert_eq!(action_with_desktop.expression.as_deref(), Some("happy"));

        // History injection swaps trailing User message so ensure_user_turn_in_history ALWAYS sends
        // augmented_prompt even when ai_prompt_enhancer_enabled == false, while raw user_text
        // stays unpolluted for classify_prompt_archetype!
        let raw_user = "ekranima eris steam uzerinden BeamNG oyununu baslat";
        let raw_msg = ChatMessage {
            role: ChatRole::User,
            content: raw_user.to_string(),
            timestamp: String::new(),
            speaker_name: "User".to_string(),
            character_id: None,
            model_tag: String::new(),
            suggested_actions: Vec::new(),
            thinking_text: String::new(),
            file_proposals: Vec::new(),
            web_links: Vec::new(),
            command_proposals: Vec::new(),
            tool_steps: Vec::new(),
            plan_cards: Vec::new(),
            subagent_steps: Vec::new(),
            generated_images: Vec::new(),
            attached_image_count: 1,
            changed_files: Vec::new(),
            grill_cards: Vec::new(),
            character_learnings: Vec::new(),
            duration_secs: 0,
            cyber_findings: Vec::new(),
            cyber_audit_summary: String::new(),
            cyber_evidence_count: 0,
        };
        let llm_hist = prepare_live_history_for_turn(vec![raw_msg], desktop_on.clone(), true);
        let eff_hist = crate::blazeai::ensure_user_turn_in_history(&llm_hist, raw_user, 1);
        assert_eq!(eff_hist.len(), 1);
        assert_eq!(eff_hist[0].content, desktop_on);
        assert_ne!(
            crate::prompt_enhancer::classify_prompt_archetype(raw_user, false),
            crate::prompt_enhancer::PromptTaskArchetype::CodeGenerationOrFix
        );
    }

    #[test]
    fn mask_exclude_rects_in_rgb_blanks_overlay_bubble_only() {
        let w = 10u32;
        let h = 10u32;
        let mut rgb = vec![240u8; (w * h * 3) as usize];
        mask_exclude_rects_in_rgb(&mut rgb, w, h, &[(0.5, 0.5, 0.5, 0.5)]);
        // Top-left (0, 0) remains untouched
        assert_eq!(&rgb[0..3], &[240, 240, 240]);
        // Bottom-right (7, 7) inside exclude rect is masked to dark neutral slate
        let off = ((7 * w + 7) * 3) as usize;
        assert_eq!(&rgb[off..off + 3], &[18, 22, 30]);
    }

    #[test]
    fn sanitize_drag_coords_rejects_non_finite_and_out_of_range() {
        assert_eq!(sanitize_drag_coords(f64::NAN, 0.5), None);
        assert_eq!(sanitize_drag_coords(0.5, f64::INFINITY), None);
        assert_eq!(sanitize_drag_coords(-0.6, 0.5), None);
        assert_eq!(sanitize_drag_coords(0.5, 1.6), None);
        assert_eq!(sanitize_drag_coords(0.01, 0.99), Some((0.05, 0.95)));
        assert_eq!(sanitize_drag_coords(0.86, 0.78), Some((0.86, 0.78)));
    }
}

pub fn sanitize_drag_coords(x: f64, y: f64) -> Option<(f64, f64)> {
    if !x.is_finite() || !y.is_finite() || x < -0.5 || x > 1.5 || y < -0.5 || y > 1.5 {
        return None;
    }
    Some((x.clamp(0.05, 0.95), y.clamp(0.05, 0.95)))
}
