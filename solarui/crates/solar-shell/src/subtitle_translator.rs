//! BlazeOS Real-Time Game Subtitle Auto-Translator (Zero-VRAM, Anti-Cheat-Safe)
//!
//! Architecture:
//!   1. Captures ONLY the configured subtitle crop region via `grim -g ... -t ppm -`
//!      (tiny strip, zero disk writes, ~2-3 Hz poll cadence).
//!   2. Computes a 16x4 luminance signature + pixel-diff gate (<0.5 ms CPU); static frames
//!      skip OCR and translation completely (0% extra CPU).
//!   3. Applies a high-contrast subtitle binarizer (isolating bright white/yellow game text)
//!      before handing the cropped strip to `tesseract` (or RapidOCR ONNX fallback).
//!   4. Filters HUD/FPS noise, deduplicates near-identical frames (Levenshtein >= 0.88),
//!      and serves repeated lines in 0 ms from a 512-entry in-memory LRU cache.
//!   5. Sends cache misses to persistent CPU-only INT8 worker `/usr/libexec/blaze-subtitle-worker`
//!      running either `marian_fast` (~50 MB, 15-40 ms) or `nllb_multilingual` (~350 MB, 200 langs).
//!   6. Renders translated text on a 100% click-through Wayland LayerShell overlay
//!      (`/usr/share/quickshell/blaze-subtitle/shell.qml`, `mask: Region {}`).
//!
//! Never injects DLLs, never attaches to or reads game memory, and leaves 100% of GPU VRAM
//! untouched for the game.

use serde::{Deserialize, Serialize};
use solar_common::{
    get_solar_runtime_dir, normalize_subtitle_lang, GameSubtitleConfig, SolarConfig,
    SubtitleEngineMode, SubtitleOverlayMode,
};
use std::collections::{HashMap, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tracing::{info, warn};

const MAX_CAPTURE_BYTES: usize = 16 * 1024 * 1024;
const MAX_SUBTITLE_CHARS: usize = 512;
const LRU_CAPACITY: usize = 512;
const ROI_DIFF_THRESHOLD: f32 = 0.035;
const DEDUP_SIMILARITY_THRESHOLD: f32 = 0.88;
const SELF_OCR_ECHO_THRESHOLD: f32 = 0.72;

static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);
static OVERLAY_SEQ: AtomicU64 = AtomicU64::new(1);

fn next_overlay_seq() -> u64 {
    OVERLAY_SEQ.fetch_add(1, Ordering::Relaxed)
}

extern "C" fn handle_stop_signal(_sig: libc::c_int) {
    STOP_REQUESTED.store(true, Ordering::SeqCst);
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineInstallInfo {
    pub installed: bool,
    #[serde(default)]
    pub pairs: Vec<String>,
    #[serde(default)]
    pub languages: Vec<String>,
    #[serde(default)]
    pub size_mb: f64,
    #[serde(default)]
    pub est_size_mb: u32,
    #[serde(default)]
    pub est_latency_ms: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkerStatusReport {
    pub ok: bool,
    #[serde(default)]
    pub venv_ready: bool,
    #[serde(default)]
    pub ctranslate2_available: bool,
    #[serde(default)]
    pub sentencepiece_available: bool,
    #[serde(default)]
    pub argostranslate_available: bool,
    #[serde(default)]
    pub rapidocr_available: bool,
    #[serde(default)]
    pub tesseract_available: bool,
    #[serde(default)]
    pub grim_available: bool,
    #[serde(default)]
    pub engines: HashMap<String, EngineInstallInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitleTranslationResult {
    pub ok: bool,
    #[serde(default)]
    pub translated: String,
    #[serde(default)]
    pub detected_source: String,
    #[serde(default)]
    pub engine: String,
    #[serde(default)]
    pub latency_ms: u64,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct OverlayStatePayload {
    seq: u64,
    visible: bool,
    shutdown: bool,
    instant_hide: bool,
    translated: String,
    source_text: String,
    badge: String,
    overlay_mode: String,
    region_x: f32,
    region_y: f32,
    region_w: f32,
    region_h: f32,
    font_size_px: u32,
    bg_opacity: f32,
    show_badge: bool,
    ttl_ms: u64,
}

impl OverlayStatePayload {
    fn hidden(cfg: &GameSubtitleConfig, shutdown: bool) -> Self {
        Self::hidden_with_mode(cfg, shutdown, false)
    }

    fn hidden_with_mode(cfg: &GameSubtitleConfig, shutdown: bool, instant_hide: bool) -> Self {
        let clean = cfg.sanitized();
        Self {
            seq: next_overlay_seq(),
            visible: false,
            shutdown,
            instant_hide,
            translated: String::new(),
            source_text: String::new(),
            badge: String::new(),
            overlay_mode: clean.overlay_mode.as_str().to_string(),
            region_x: clean.capture_region[0],
            region_y: clean.capture_region[1],
            region_w: clean.capture_region[2],
            region_h: clean.capture_region[3],
            font_size_px: clean.font_size_px,
            bg_opacity: clean.bg_opacity,
            show_badge: clean.show_latency_badge,
            ttl_ms: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub fn subtitle_lock_path() -> PathBuf {
    get_solar_runtime_dir().join("subtitle-translator.lock")
}

pub fn subtitle_pid_path() -> PathBuf {
    get_solar_runtime_dir().join("subtitle-translator.pid")
}

pub fn subtitle_overlay_state_path() -> PathBuf {
    get_solar_runtime_dir().join("subtitle-overlay.json")
}

pub fn find_subtitle_worker() -> PathBuf {
    for candidate in [
        PathBuf::from("/usr/libexec/blaze-subtitle-worker"),
        PathBuf::from("blazeos_custom_apps/usr/libexec/blaze-subtitle-worker"),
    ] {
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from("/usr/libexec/blaze-subtitle-worker")
}

pub fn find_subtitle_overlay_dir() -> Option<PathBuf> {
    for candidate in [
        PathBuf::from("/usr/share/quickshell/blaze-subtitle"),
        PathBuf::from("blazeos_custom_apps/usr/share/quickshell/blaze-subtitle"),
    ] {
        if candidate.join("shell.qml").is_file() {
            return Some(candidate);
        }
    }
    None
}

fn write_private_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path.parent().ok_or("Missing parent directory")?;
    fs::create_dir_all(parent).map_err(|e| format!("Cannot create runtime dir: {e}"))?;
    let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = parent.join(format!(
        ".{}.tmp.{}.{}.{}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("sub"),
        std::process::id(),
        nonce,
        next_overlay_seq()
    ));
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&tmp)
        .map_err(|e| format!("Cannot open temp state file: {e}"))?;
    f.write_all(bytes)
        .map_err(|e| format!("Cannot write state file: {e}"))?;
    drop(f);
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Cannot replace state file: {e}")
    })
}

fn cmdline_is_subtitle_daemon(cmdline: &str) -> bool {
    (cmdline.contains("solar-shell")
        || cmdline.contains("blaze-ai-motion")
        || cmdline.contains("solar-settings")
        || cmdline.contains("solar-omnibar"))
        && cmdline.contains("subtitle")
}

pub fn is_subtitle_daemon_running() -> Option<u32> {
    let raw = fs::read_to_string(subtitle_pid_path()).ok()?;
    let pid = raw.trim().parse::<u32>().ok()?;
    if pid <= 1 {
        return None;
    }
    let cmdline = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let text = String::from_utf8_lossy(&cmdline);
    if cmdline_is_subtitle_daemon(&text) {
        Some(pid)
    } else {
        None
    }
}

pub fn stop_subtitle_daemon_sync() {
    if let Some(pid) = is_subtitle_daemon_running() {
        unsafe {
            libc::kill(pid as libc::pid_t, libc::SIGTERM);
        }
        for _ in 0..20 {
            if is_subtitle_daemon_running().is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    // Signal any lingering overlay to close cleanly
    let shutdown_payload = OverlayStatePayload::hidden(&GameSubtitleConfig::default(), true);
    if let Ok(bytes) = serde_json::to_vec(&shutdown_payload) {
        let _ = write_private_atomic(&subtitle_overlay_state_path(), &bytes);
    }
    let _ = fs::remove_file(subtitle_pid_path());
}

pub fn ensure_subtitle_daemon_state(want_running: bool) {
    let cfg = SolarConfig::load();
    if !want_running || !cfg.omnibar.allows_local_ai() {
        stop_subtitle_daemon_sync();
        return;
    }
    if is_subtitle_daemon_running().is_some() {
        return;
    }
    let exe = if Path::new("/usr/bin/solar-shell").is_file() {
        PathBuf::from("/usr/bin/solar-shell")
    } else {
        std::env::current_exe().unwrap_or_else(|_| PathBuf::from("/usr/bin/solar-shell"))
    };
    let mut cmd = Command::new(exe);
    cmd.args(["subtitle", "daemon"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    match cmd.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => warn!("Could not start game subtitle daemon: {e}"),
    }
}

pub fn query_worker_status() -> Result<WorkerStatusReport, String> {
    let worker = find_subtitle_worker();
    let out = Command::new("python3")
        .arg(&worker)
        .arg("--status")
        .output()
        .map_err(|e| format!("Subtitle worker invocation failed: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("Invalid subtitle worker status JSON: {e}"))
}

pub fn install_translation_engine(
    engine: SubtitleEngineMode,
    source: &str,
    target: &str,
    mut on_progress: impl FnMut(u8, &str),
) -> Result<String, String> {
    let cfg = SolarConfig::load();
    if !cfg.omnibar.allows_local_ai() {
        return Err(
            "Yerel yapay zeka / KVKK onayı etkin değil. Önce Gizlilik & KVKK sekmesinden yerel AI onayını verin."
                .to_string(),
        );
    }
    let worker = find_subtitle_worker();
    let tgt = normalize_subtitle_lang(target, false);
    let src_norm = normalize_subtitle_lang(source, true);
    let src = if src_norm == "auto" {
        if tgt == "en" {
            "tr".to_string()
        } else {
            "en".to_string()
        }
    } else {
        src_norm
    };
    let mut child = Command::new("python3")
        .arg(&worker)
        .args([
            "--install",
            engine.as_str(),
            "--source",
            &src,
            "--target",
            &tgt,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Cannot launch subtitle installer: {e}"))?;

    let mut final_msg = String::new();
    let mut final_err: Option<String> = None;
    if let Some(stdout) = child.stdout.take() {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) {
                if v.get("type").and_then(|t| t.as_str()) == Some("progress") {
                    let pct = v.get("percent").and_then(|p| p.as_u64()).unwrap_or(0).min(100) as u8;
                    let detail = v.get("detail").and_then(|d| d.as_str()).unwrap_or("");
                    on_progress(pct, detail);
                } else if v.get("ok").and_then(|o| o.as_bool()) == Some(true) {
                    final_msg = v
                        .get("detail")
                        .and_then(|d| d.as_str())
                        .unwrap_or("Model kuruldu")
                        .to_string();
                } else if v.get("ok").and_then(|o| o.as_bool()) == Some(false) {
                    final_err = v
                        .get("error")
                        .and_then(|e| e.as_str())
                        .map(|s| s.to_string());
                }
            }
        }
    }
    let status = child
        .wait()
        .map_err(|e| format!("Subtitle installer wait failed: {e}"))?;
    if !status.success() {
        if let Some(err) = final_err {
            return Err(err);
        }
        return Err(format!("Subtitle engine install exited with {status}"));
    }
    if let Some(err) = final_err {
        return Err(err);
    }
    Ok(if final_msg.is_empty() {
        format!("{} kuruldu", engine.as_str())
    } else {
        final_msg
    })
}

fn build_test_cli_args(trimmed: &str, clean_cfg: &GameSubtitleConfig) -> Vec<String> {
    vec![
        format!("--test={trimmed}"),
        "--engine".to_string(),
        clean_cfg.engine.as_str().to_string(),
        "--source".to_string(),
        clean_cfg.source_lang.clone(),
        "--target".to_string(),
        clean_cfg.target_lang.clone(),
    ]
}

pub fn translate_once_cli_test(
    text: &str,
    cfg: &GameSubtitleConfig,
) -> Result<SubtitleTranslationResult, String> {
    let full_cfg = SolarConfig::load();
    if !full_cfg.omnibar.allows_local_ai() {
        return Err(
            "Yerel yapay zeka / KVKK onayı etkin değil. Önce Gizlilik & KVKK sekmesinden onay verin."
                .to_string(),
        );
    }
    let clean_cfg = cfg.sanitized();
    let trimmed: String = text.trim().chars().take(MAX_SUBTITLE_CHARS).collect();
    if trimmed.is_empty() {
        return Err("Test edilecek altyazı metni boş.".to_string());
    }
    let worker = find_subtitle_worker();
    let cli_args = build_test_cli_args(&trimmed, &clean_cfg);
    let out = Command::new("python3")
        .arg(&worker)
        .args(&cli_args)
        .output()
        .map_err(|e| format!("Subtitle worker test failed: {e}"))?;
    let parsed: SubtitleTranslationResult = serde_json::from_slice(&out.stdout).map_err(|e| {
        let stderr = String::from_utf8_lossy(&out.stderr);
        format!("Invalid translation worker output ({e}): {stderr}")
    })?;
    if !parsed.ok {
        return Err(parsed
            .error
            .unwrap_or_else(|| "Translation failed".to_string()));
    }
    Ok(parsed)
}

/// Computes normalized pixel capture rectangle from monitor dimensions and config ROI.
pub fn compute_capture_rect(screen_w: i32, screen_h: i32, region: [f32; 4]) -> CaptureRect {
    let sw = screen_w.max(320);
    let sh = screen_h.max(240);
    let rx = region[0].clamp(0.0, 0.85);
    let ry = region[1].clamp(0.0, 0.90);
    let rw = region[2].clamp(0.15, 1.0 - rx);
    let rh = region[3].clamp(0.08, 1.0 - ry);
    let x = ((sw as f32) * rx).round() as i32;
    let y = ((sh as f32) * ry).round() as i32;
    let w = (((sw as f32) * rw).round() as i32).max(64).min(sw - x);
    let h = (((sh as f32) * rh).round() as i32).max(32).min(sh - y);
    CaptureRect { x, y, w, h }
}

/// Parses binary P6 PPM image into `(width, height, rgb_slice)`.
pub fn parse_ppm_p6(data: &[u8]) -> Option<(usize, usize, &[u8])> {
    if data.len() < 11
        || data.len() > MAX_CAPTURE_BYTES
        || !data.starts_with(b"P6")
        || !(data[2].is_ascii_whitespace() || data[2] == b'#')
    {
        return None;
    }
    let mut i = 2usize;
    let mut tokens = [0usize; 3];
    let mut t_idx = 0usize;
    while t_idx < 3 && i < data.len() {
        while i < data.len() && data[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < data.len() && data[i] == b'#' {
            while i < data.len() && data[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        let start = i;
        while i < data.len() && !data[i].is_ascii_whitespace() {
            i += 1;
        }
        if start == i {
            return None;
        }
        let val = std::str::from_utf8(&data[start..i]).ok()?.parse::<usize>().ok()?;
        tokens[t_idx] = val;
        t_idx += 1;
    }
    if t_idx != 3 || i >= data.len() || tokens[0] == 0 || tokens[1] == 0 || tokens[2] != 255 {
        return None;
    }
    // Skip single whitespace byte separating header and binary pixel data
    i += 1;
    let expected = tokens[0].checked_mul(tokens[1])?.checked_mul(3)?;
    if data.len().saturating_sub(i) < expected {
        return None;
    }
    Some((tokens[0], tokens[1], &data[i..i + expected]))
}

/// Computes a fast 64-bucket (16x4) average luminance signature for subtitle strip change detection.
pub fn compute_roi_signature(width: usize, height: usize, rgb: &[u8]) -> [u8; 64] {
    let mut sig = [0u8; 64];
    let Some(expected) = width.checked_mul(height).and_then(|px| px.checked_mul(3)) else {
        return sig;
    };
    if width == 0 || height == 0 || expected == 0 || rgb.len() < expected {
        return sig;
    }
    let gx = 16usize;
    let gy = 4usize;
    for by in 0..gy {
        let y0 = by * height / gy;
        let y1 = ((by + 1) * height / gy).max(y0 + 1).min(height);
        for bx in 0..gx {
            let x0 = bx * width / gx;
            let x1 = ((bx + 1) * width / gx).max(x0 + 1).min(width);
            let mut sum = 0u64;
            let mut cnt = 0u64;
            let step_x = ((x1 - x0) / 8).max(1);
            let step_y = ((y1 - y0) / 4).max(1);
            let mut y = y0;
            while y < y1 {
                let mut x = x0;
                while x < x1 {
                    let idx = (y * width + x) * 3;
                    let luma = (77u32 * rgb[idx] as u32
                        + 150u32 * rgb[idx + 1] as u32
                        + 29u32 * rgb[idx + 2] as u32)
                        >> 8;
                    sum += luma as u64;
                    cnt += 1;
                    x += step_x;
                }
                y += step_y;
            }
            sig[by * gx + bx] = if cnt > 0 { (sum / cnt) as u8 } else { 0 };
        }
    }
    sig
}

/// Returns normalized mean absolute difference (`0.0..=1.0`) between two ROI signatures.
pub fn roi_signature_diff(a: &[u8; 64], b: &[u8; 64]) -> f32 {
    let total: u32 = a
        .iter()
        .zip(b.iter())
        .map(|(&x, &y)| x.abs_diff(y) as u32)
        .sum();
    (total as f32) / (64.0 * 255.0)
}

/// Isolates high-contrast game subtitle glyphs (white / bright yellow / pale cyan)
/// into a crisp black-text-on-white-background P5 PGM buffer for fast, accurate OCR.
pub fn preprocess_ppm_to_subtitle_pgm(width: usize, height: usize, rgb: &[u8]) -> Vec<u8> {
    let Some(pixels) = width.checked_mul(height) else {
        return Vec::new();
    };
    let Some(expected_rgb) = pixels.checked_mul(3) else {
        return Vec::new();
    };
    if pixels == 0 || rgb.len() < expected_rgb || expected_rgb > MAX_CAPTURE_BYTES {
        return Vec::new();
    }
    let header = format!("P5\n{width} {height}\n255\n");
    let mut out = Vec::with_capacity(header.len().saturating_add(pixels));
    out.extend_from_slice(header.as_bytes());
    for chunk in rgb[..expected_rgb].chunks_exact(3) {
        let (r, g, b) = (chunk[0] as u16, chunk[1] as u16, chunk[2] as u16);
        let luma = (77 * r + 150 * g + 29 * b) >> 8;
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let is_white_glyph = luma >= 188 && (max_c - min_c) <= 58;
        let is_yellow_glyph = r >= 190 && g >= 175 && b <= 135 && luma >= 165;
        // Black ink (0) on pure white paper (255) gives optimal Tesseract accuracy
        out.push(if is_white_glyph || is_yellow_glyph { 0 } else { 255 });
    }
    out
}

/// Filters OCR noise such as FPS readouts, lone punctuation, and short HUD counters.
pub fn sanitize_ocr_subtitle(raw: &str) -> Option<String> {
    let collapsed = raw
        .replace('\r', " ")
        .replace('\n', " ")
        .replace('|', "I")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let trimmed: String = collapsed.trim().chars().take(MAX_SUBTITLE_CHARS).collect();
    if trimmed.chars().count() < 3 {
        return None;
    }
    let alpha_count = trimmed.chars().filter(|c| c.is_alphabetic()).count();
    if alpha_count < 2 {
        return None;
    }
    let upper = trimmed.to_ascii_uppercase();
    if (upper.ends_with("FPS") || upper.ends_with("MS") || upper.ends_with("HZ"))
        && trimmed.split_whitespace().count() <= 2
    {
        return None;
    }
    Some(trimmed)
}

/// Normalized Levenshtein similarity (`0.0..=1.0`) for OCR flicker deduplication.
pub fn normalized_similarity(a: &str, b: &str) -> f32 {
    if a == b {
        return 1.0;
    }
    let ca: Vec<char> = a.chars().collect();
    let cb: Vec<char> = b.chars().collect();
    let max_len = ca.len().max(cb.len());
    if max_len == 0 {
        return 1.0;
    }
    let mut prev: Vec<usize> = (0..=cb.len()).collect();
    let mut curr = vec![0usize; cb.len() + 1];
    for (i, &ac) in ca.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &bc) in cb.iter().enumerate() {
            let cost = usize::from(ac != bc);
            curr[j + 1] = (prev[j + 1] + 1)
                .min(curr[j] + 1)
                .min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    1.0 - (prev[cb.len()] as f32 / max_len as f32)
}

/// Fast 512-entry LRU cache so repeated RPG / combat / UI subtitles translate in 0 ms.
pub struct TranslationLruCache {
    cap: usize,
    map: HashMap<String, (String, String)>,
    order: VecDeque<String>,
}

impl TranslationLruCache {
    pub fn new(cap: usize) -> Self {
        Self {
            cap: cap.max(16),
            map: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    pub fn get(&mut self, key: &str) -> Option<(String, String)> {
        let val = self.map.get(key)?.clone();
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            self.order.remove(pos);
        }
        self.order.push_back(key.to_string());
        Some(val)
    }

    pub fn insert(&mut self, key: String, translated: String, detected_src: String) {
        if self.map.contains_key(&key) {
            if let Some(pos) = self.order.iter().position(|k| k == &key) {
                self.order.remove(pos);
            }
        } else if self.order.len() >= self.cap {
            if let Some(oldest) = self.order.pop_front() {
                self.map.remove(&oldest);
            }
        }
        self.order.push_back(key.clone());
        self.map.insert(key, (translated, detected_src));
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }
}

/// Persistent worker handle wrapping `/usr/libexec/blaze-subtitle-worker --serve`.
struct PersistentWorker {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    engine: SubtitleEngineMode,
}

impl PersistentWorker {
    fn spawn(cfg: &GameSubtitleConfig) -> Result<Self, String> {
        let worker = find_subtitle_worker();
        let mut child = Command::new("python3")
            .arg(&worker)
            .args([
                "--serve",
                "--engine",
                cfg.engine.as_str(),
                "--source",
                &cfg.source_lang,
                "--target",
                &cfg.target_lang,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Cannot spawn subtitle worker: {e}"))?;
        let stdin = child.stdin.take().ok_or("Missing worker stdin")?;
        let stdout_raw = child.stdout.take().ok_or("Missing worker stdout")?;
        let mut stdout = BufReader::new(stdout_raw);
        let mut ready_line = String::new();
        stdout
            .read_line(&mut ready_line)
            .map_err(|e| format!("Subtitle worker startup read failed: {e}"))?;
        if !ready_line.contains("\"ready\"") {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Subtitle worker did not emit ready handshake".to_string());
        }
        Ok(Self {
            child,
            stdin,
            stdout,
            engine: cfg.engine,
        })
    }

    fn translate(
        &mut self,
        text: &str,
        source: &str,
        target: &str,
    ) -> Result<SubtitleTranslationResult, String> {
        let req = serde_json::json!({
            "op": "translate",
            "text": text,
            "source": source,
            "target": target,
        });
        writeln!(self.stdin, "{req}")
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("Worker write failed: {e}"))?;
        let mut line = String::new();
        let n = self
            .stdout
            .read_line(&mut line)
            .map_err(|e| format!("Worker read failed: {e}"))?;
        if n == 0 {
            return Err("Subtitle worker exited unexpectedly".to_string());
        }
        serde_json::from_str(&line).map_err(|e| format!("Worker JSON decode failed: {e}"))
    }

    fn ocr_bytes(&mut self, img_bytes: &[u8]) -> Option<String> {
        let b64 = encode_base64(img_bytes);
        let req = serde_json::json!({
            "op": "ocr",
            "image_b64": b64,
        });
        writeln!(self.stdin, "{req}")
            .and_then(|_| self.stdin.flush())
            .ok()?;
        let mut line = String::new();
        let n = self.stdout.read_line(&mut line).ok()?;
        if n == 0 {
            return None;
        }
        let v: serde_json::Value = serde_json::from_str(&line).ok()?;
        if v.get("ok").and_then(|o| o.as_bool()) == Some(true) {
            v.get("text").and_then(|t| t.as_str()).map(|s| s.to_string())
        } else {
            None
        }
    }
}

impl Drop for PersistentWorker {
    fn drop(&mut self) {
        let _ = writeln!(self.stdin, "{{\"op\":\"quit\"}}");
        let _ = self.stdin.flush();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct OverlaySupervisor {
    child: Option<Child>,
}

impl OverlaySupervisor {
    fn launch(state_path: &Path) -> Self {
        let Some(qml_dir) = find_subtitle_overlay_dir() else {
            return Self { child: None };
        };
        let qs_bin = [
            PathBuf::from("/usr/bin/quickshell-fedora"),
            PathBuf::from("/usr/bin/qs"),
            PathBuf::from("/usr/bin/quickshell"),
        ]
        .into_iter()
        .find(|p| p.is_file());
        let Some(qs_bin) = qs_bin else {
            return Self { child: None };
        };
        let mut cmd = Command::new(qs_bin);
        cmd.env_remove("LD_LIBRARY_PATH")
            .env_remove("QT_PLUGIN_PATH")
            .env_remove("QT_QPA_PLATFORM_PLUGIN_PATH")
            .env_remove("QML2_IMPORT_PATH")
            .env_remove("QML_IMPORT_PATH")
            .env("QT_QPA_PLATFORM", "wayland")
            .env("QS_ICON_THEME", "Colloid-Grey-Dark")
            .env("BLAZE_SUBTITLE_STATE_FILE", state_path)
            .args(["--path"])
            .arg(&qml_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let child = cmd.spawn().ok();
        Self { child }
    }
}

impl Drop for OverlaySupervisor {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn detect_focused_output_geometry() -> (i32, i32, i32, i32) {
    if let Ok(out) = Command::new("niri").args(["msg", "-j", "focused-output"]).output() {
        if out.status.success() {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                if let Some(log) = v.get("logical") {
                    let x = log.get("x").and_then(|n| n.as_i64()).unwrap_or(0) as i32;
                    let y = log.get("y").and_then(|n| n.as_i64()).unwrap_or(0) as i32;
                    let w = log.get("width").and_then(|n| n.as_i64()).unwrap_or(1920) as i32;
                    let h = log.get("height").and_then(|n| n.as_i64()).unwrap_or(1080) as i32;
                    return (x, y, w.max(320), h.max(240));
                }
            }
        }
    }
    (0, 0, 1920, 1080)
}

fn is_game_or_fullscreen_focused() -> bool {
    let Ok(out) = Command::new("niri").args(["msg", "-j", "focused-window"]).output() else {
        return true;
    };
    if !out.status.success() {
        return false;
    }
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
        return false;
    };
    if v.is_null() {
        return false;
    }
    let app_id = v
        .get("app_id")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let is_fullscreen = v
        .get("layout")
        .and_then(|l| l.get("window_size"))
        .and_then(|s| s.as_array())
        .map(|arr| {
            let (_, _, ow, oh) = detect_focused_output_geometry();
            let ww = arr.first().and_then(|n| n.as_i64()).unwrap_or(0) as i32;
            let wh = arr.get(1).and_then(|n| n.as_i64()).unwrap_or(0) as i32;
            ww >= ow - 4 && wh >= oh - 4
        })
        .unwrap_or(false);
    let known_game = app_id.starts_with("steam_app_")
        || app_id.contains("gamescope")
        || app_id.contains(".exe")
        || app_id.contains("wine")
        || app_id.contains("proton")
        || app_id.contains("lutris")
        || app_id.contains("heroic")
        || app_id.contains("retroarch")
        || app_id.contains("ryujinx")
        || app_id.contains("dolphin-emu")
        || app_id.contains("pcsx2")
        || app_id.contains("rpcs3");
    is_fullscreen || known_game
}

fn capture_roi_ppm(rect: CaptureRect) -> Option<Vec<u8>> {
    let geom = format!("{},{} {}x{}", rect.x, rect.y, rect.w, rect.h);
    let out = Command::new("grim")
        .args(["-g", &geom, "-t", "ppm", "-"])
        .output()
        .ok()?;
    if !out.status.success() || out.stdout.len() > MAX_CAPTURE_BYTES {
        return None;
    }
    Some(out.stdout)
}

fn run_tesseract_ocr(pgm_bytes: &[u8], source_lang: &str) -> Option<String> {
    let tess_lang = match source_lang {
        "ja" => "jpn+eng",
        "ko" => "kor+eng",
        "zh" => "chi_sim+eng",
        "ru" => "rus+eng",
        "de" => "deu+eng",
        "fr" => "fra+eng",
        "es" => "spa+eng",
        "tr" => "tur+eng",
        _ => "eng",
    };
    let mut child = Command::new("tesseract")
        .args(["stdin", "stdout", "--psm", "6", "-l", tess_lang])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(pgm_bytes);
    }
    let out = child.wait_with_output().ok()?;
    if !out.status.success() {
        // Retry with pure English if secondary tessdata pack wasn't installed
        if tess_lang != "eng" {
            return run_tesseract_ocr(pgm_bytes, "en");
        }
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

fn format_engine_badge(engine: SubtitleEngineMode, detected_src: &str, target: &str, ms: u64, cached: bool) -> String {
    let name = match engine {
        SubtitleEngineMode::MarianFast => "Hızlı",
        SubtitleEngineMode::NllbMultilingual => "NLLB-200",
    };
    let pair = format!("{}->{}", detected_src.to_ascii_uppercase(), target.to_ascii_uppercase());
    if cached {
        format!("{name} · {pair} · 0 ms")
    } else {
        format!("{name} · {pair} · {ms} ms")
    }
}

fn is_self_ocr_echo(ocr_clean: &str, last_translated: &str) -> bool {
    if last_translated.is_empty() || ocr_clean.is_empty() {
        return false;
    }
    if normalized_similarity(ocr_clean, last_translated) >= SELF_OCR_ECHO_THRESHOLD {
        return true;
    }
    let lo_ocr = ocr_clean.to_lowercase();
    let lo_tr = last_translated.to_lowercase();
    // Guard against overlay badge + translated text concatenated by OCR
    lo_tr.len() >= 8 && lo_ocr.contains(&lo_tr)
}

pub fn publish_preview_overlay(cfg: &GameSubtitleConfig, source_text: &str, translated: &str, badge: &str) {
    let clean = cfg.sanitized();
    let state_path = subtitle_overlay_state_path();
    let payload = OverlayStatePayload {
        seq: next_overlay_seq(),
        visible: true,
        shutdown: false,
        instant_hide: false,
        translated: translated.to_string(),
        source_text: source_text.to_string(),
        badge: badge.to_string(),
        overlay_mode: clean.overlay_mode.as_str().to_string(),
        region_x: clean.capture_region[0],
        region_y: clean.capture_region[1],
        region_w: clean.capture_region[2],
        region_h: clean.capture_region[3],
        font_size_px: clean.font_size_px,
        bg_opacity: clean.bg_opacity,
        show_badge: clean.show_latency_badge,
        ttl_ms: 4500,
    };
    if let Ok(bytes) = serde_json::to_vec(&payload) {
        let _ = write_private_atomic(&state_path, &bytes);
    }
}

pub fn run_subtitle_daemon() -> Result<(), String> {
    let initial_cfg = SolarConfig::load();
    if !initial_cfg.omnibar.allows_local_ai() {
        return Err("Yerel yapay zeka / KVKK onayı gerekli.".to_string());
    }
    if !initial_cfg.game_subtitle.enabled {
        return Ok(());
    }

    let lock_path = subtitle_lock_path();
    let _lock: File = solar_common::persistence::try_lock(&lock_path)
        .map_err(|_| "Subtitle translator daemon is already running".to_string())?;
    write_private_atomic(&subtitle_pid_path(), format!("{}\n", std::process::id()).as_bytes())?;

    STOP_REQUESTED.store(false, Ordering::SeqCst);
    unsafe {
        libc::signal(libc::SIGTERM, handle_stop_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGINT, handle_stop_signal as *const () as libc::sighandler_t);
    }

    let state_path = subtitle_overlay_state_path();
    let init_payload = OverlayStatePayload::hidden(&initial_cfg.game_subtitle, false);
    if let Ok(bytes) = serde_json::to_vec(&init_payload) {
        let _ = write_private_atomic(&state_path, &bytes);
    }

    let _overlay = OverlaySupervisor::launch(&state_path);
    let mut worker: Option<PersistentWorker> = None;
    let mut cache = TranslationLruCache::new(LRU_CAPACITY);
    let mut prev_sig: Option<[u8; 64]> = None;
    let mut last_source_text = String::new();
    let mut last_translated_text = String::new();
    let mut last_visible_payload: Option<OverlayStatePayload> = None;
    let mut overlay_visible = false;
    let mut last_visible_at = Instant::now();
    let mut last_cover_probe_at = Instant::now();

    info!("Blaze Game Subtitle Auto-Translator daemon started");

    while !STOP_REQUESTED.load(Ordering::SeqCst) {
        let full_cfg = SolarConfig::load();
        if !full_cfg.omnibar.allows_local_ai() || !full_cfg.game_subtitle.enabled {
            break;
        }
        let sub_cfg = full_cfg.game_subtitle.sanitized();

        if sub_cfg.auto_pause_when_not_gaming && !is_game_or_fullscreen_focused() {
            prev_sig = None;
            if overlay_visible {
                let hide = OverlayStatePayload::hidden(&sub_cfg, false);
                if let Ok(bytes) = serde_json::to_vec(&hide) {
                    let _ = write_private_atomic(&state_path, &bytes);
                }
                overlay_visible = false;
                last_visible_payload = None;
            }
            std::thread::sleep(Duration::from_millis(sub_cfg.poll_interval_ms.max(600) as u64));
            continue;
        }

        // Reload persistent worker if user switched between MarianMT Fast Mode and NLLB-200
        if worker
            .as_ref()
            .is_some_and(|w| w.engine != sub_cfg.engine)
        {
            worker = None;
        }

        // In optional Cover mode, the overlay sits over capture_region; briefly clear it on
        // spaced probe intervals so grim never captures our own translated pill in a loop.
        let mut hid_for_cover_probe = false;
        if sub_cfg.overlay_mode == SubtitleOverlayMode::Cover && overlay_visible {
            if last_visible_at.elapsed() >= Duration::from_millis(6500) {
                overlay_visible = false;
                last_visible_payload = None;
                last_source_text.clear();
                last_translated_text.clear();
            } else if last_cover_probe_at.elapsed() < Duration::from_millis(1200) {
                std::thread::sleep(Duration::from_millis(sub_cfg.poll_interval_ms as u64));
                continue;
            } else {
                let hide = OverlayStatePayload::hidden_with_mode(&sub_cfg, false, true);
                if let Ok(bytes) = serde_json::to_vec(&hide) {
                    let _ = write_private_atomic(&state_path, &bytes);
                }
                hid_for_cover_probe = true;
                last_cover_probe_at = Instant::now();
                // Allow Quickshell FileView / 250ms reload timer + Wayland frame commit to clear cleanly
                std::thread::sleep(Duration::from_millis(300));
            }
        }

        let (ox, oy, ow, oh) = detect_focused_output_geometry();
        let mut rect = compute_capture_rect(ow, oh, sub_cfg.capture_region);
        rect.x += ox;
        rect.y += oy;

        let mut published_new_line = false;
        if let Some(ppm_bytes) = capture_roi_ppm(rect) {
            if let Some((w, h, rgb)) = parse_ppm_p6(&ppm_bytes) {
                let sig = compute_roi_signature(w, h, rgb);
                let changed = prev_sig
                    .map(|p| roi_signature_diff(&p, &sig) >= ROI_DIFF_THRESHOLD)
                    .unwrap_or(true);
                if changed {
                    prev_sig = Some(sig);
                    let pgm = preprocess_ppm_to_subtitle_pgm(w, h, rgb);
                    let prefer_rapidocr = sub_cfg.engine == SubtitleEngineMode::NllbMultilingual
                        && matches!(sub_cfg.source_lang.as_str(), "auto" | "ja" | "ko" | "zh" | "ru");
                    // Only fall back from Tesseract to RapidOCR if Tesseract binary failed/unavailable (None),
                    // NOT when Tesseract ran cleanly on a blank gameplay frame and returned empty text.
                    let raw_ocr_opt = if prefer_rapidocr {
                        if worker.is_none() {
                            worker = PersistentWorker::spawn(&sub_cfg).ok();
                        }
                        worker
                            .as_mut()
                            .and_then(|wkr| wkr.ocr_bytes(&ppm_bytes))
                            .or_else(|| run_tesseract_ocr(&pgm, &sub_cfg.source_lang))
                    } else {
                        run_tesseract_ocr(&pgm, &sub_cfg.source_lang).or_else(|| {
                            if worker.is_none() {
                                worker = PersistentWorker::spawn(&sub_cfg).ok();
                            }
                            worker.as_mut().and_then(|wkr| wkr.ocr_bytes(&ppm_bytes))
                        })
                    };
                    if let Some(clean_src) = raw_ocr_opt.as_deref().and_then(sanitize_ocr_subtitle) {
                        let is_echo = is_self_ocr_echo(&clean_src, &last_translated_text);
                        let same_as_prev = !last_source_text.is_empty()
                            && normalized_similarity(&last_source_text, &clean_src)
                                >= DEDUP_SIMILARITY_THRESHOLD;
                        if !is_echo && !same_as_prev {
                            let cache_key = format!(
                                "{}|{}|{}|{}",
                                sub_cfg.engine.as_str(),
                                sub_cfg.source_lang,
                                sub_cfg.target_lang,
                                clean_src
                            );
                            let translated_pair = if let Some((tr, det)) = cache.get(&cache_key) {
                                Some((tr, det, 0u64, true))
                            } else {
                                if worker.is_none() {
                                    worker = PersistentWorker::spawn(&sub_cfg).ok();
                                }
                                if let Some(wkr) = worker.as_mut() {
                                    match wkr.translate(
                                        &clean_src,
                                        &sub_cfg.source_lang,
                                        &sub_cfg.target_lang,
                                    ) {
                                        Ok(res) if res.ok && !res.translated.is_empty() => {
                                            cache.insert(
                                                cache_key,
                                                res.translated.clone(),
                                                res.detected_source.clone(),
                                            );
                                            Some((
                                                res.translated,
                                                res.detected_source,
                                                res.latency_ms,
                                                false,
                                            ))
                                        }
                                        Ok(_) => None,
                                        Err(e) => {
                                            warn!("Subtitle worker error (will restart): {e}");
                                            worker = None;
                                            None
                                        }
                                    }
                                } else {
                                    None
                                }
                            };
                            if let Some((translated, det_src, ms, cached)) = translated_pair {
                                last_source_text = clean_src.clone();
                                last_translated_text = translated.clone();
                                last_visible_at = Instant::now();
                                last_cover_probe_at = Instant::now();
                                let badge = format_engine_badge(
                                    sub_cfg.engine,
                                    &det_src,
                                    &sub_cfg.target_lang,
                                    ms,
                                    cached,
                                );
                                let payload = OverlayStatePayload {
                                    seq: next_overlay_seq(),
                                    visible: true,
                                    shutdown: false,
                                    instant_hide: false,
                                    translated,
                                    source_text: clean_src,
                                    badge,
                                    overlay_mode: sub_cfg.overlay_mode.as_str().to_string(),
                                    region_x: sub_cfg.capture_region[0],
                                    region_y: sub_cfg.capture_region[1],
                                    region_w: sub_cfg.capture_region[2],
                                    region_h: sub_cfg.capture_region[3],
                                    font_size_px: sub_cfg.font_size_px,
                                    bg_opacity: sub_cfg.bg_opacity,
                                    show_badge: sub_cfg.show_latency_badge,
                                    ttl_ms: 6500,
                                };
                                if let Ok(bytes) = serde_json::to_vec(&payload) {
                                    let _ = write_private_atomic(&state_path, &bytes);
                                }
                                last_visible_payload = Some(payload);
                                overlay_visible = true;
                                published_new_line = true;
                            }
                        }
                    } else if last_visible_at.elapsed() > Duration::from_secs(3) {
                        last_source_text.clear();
                        last_translated_text.clear();
                    }
                }
            }
        }

        // Restore Cover pill if we briefly hid it for probing and the underlying line did not change
        if hid_for_cover_probe && !published_new_line {
            let elapsed_ms = last_visible_at.elapsed().as_millis() as u64;
            let remaining_ms = 6500u64.saturating_sub(elapsed_ms);
            if remaining_ms > 250 {
                if let Some(mut prev_payload) = last_visible_payload.clone() {
                    prev_payload.seq = next_overlay_seq();
                    prev_payload.ttl_ms = remaining_ms;
                    if let Ok(bytes) = serde_json::to_vec(&prev_payload) {
                        let _ = write_private_atomic(&state_path, &bytes);
                    }
                }
            } else {
                overlay_visible = false;
                last_visible_payload = None;
            }
        }

        std::thread::sleep(Duration::from_millis(sub_cfg.poll_interval_ms as u64));
    }

    let shutdown = OverlayStatePayload::hidden(&initial_cfg.game_subtitle, true);
    if let Ok(bytes) = serde_json::to_vec(&shutdown) {
        let _ = write_private_atomic(&state_path, &bytes);
    }
    let _ = fs::remove_file(subtitle_pid_path());
    Ok(())
}

pub fn run_subtitle_cli(args: &[String]) -> Result<(), String> {
    let sub = args.get(2).map(|s| s.as_str()).unwrap_or("status");
    match sub {
        "status" => {
            let cfg = SolarConfig::load().game_subtitle.sanitized();
            let running_pid = is_subtitle_daemon_running();
            let worker_status = query_worker_status().ok();
            let out = serde_json::json!({
                "enabled": cfg.enabled,
                "running_pid": running_pid,
                "engine": cfg.engine.as_str(),
                "source_lang": cfg.source_lang,
                "target_lang": cfg.target_lang,
                "overlay_mode": cfg.overlay_mode.as_str(),
                "capture_region": cfg.capture_region,
                "poll_interval_ms": cfg.poll_interval_ms,
                "auto_pause_when_not_gaming": cfg.auto_pause_when_not_gaming,
                "worker": worker_status,
            });
            println!(
                "{}",
                serde_json::to_string_pretty(&out).unwrap_or_else(|_| "{}".to_string())
            );
            Ok(())
        }
        "start" => {
            let full = SolarConfig::load();
            if !full.omnibar.allows_local_ai() {
                return Err(
                    "Yerel AI / KVKK onayı etkin değil. Önce Blaze AI Motion Ayarları -> Gizlilik & KVKK sekmesinden onay verin."
                        .to_string(),
                );
            }
            let _ = SolarConfig::update(|c| c.game_subtitle.enabled = true);
            ensure_subtitle_daemon_state(true);
            println!("Blaze Game Subtitle Auto-Translator started.");
            Ok(())
        }
        "stop" => {
            let _ = SolarConfig::update(|c| c.game_subtitle.enabled = false);
            stop_subtitle_daemon_sync();
            println!("Blaze Game Subtitle Auto-Translator stopped.");
            Ok(())
        }
        "toggle" => {
            let running = is_subtitle_daemon_running().is_some();
            if running {
                let _ = SolarConfig::update(|c| c.game_subtitle.enabled = false);
                stop_subtitle_daemon_sync();
                println!("Subtitle translator OFF");
            } else {
                let full = SolarConfig::load();
                if !full.omnibar.allows_local_ai() {
                    return Err("Yerel AI / KVKK onayı etkin değil.".to_string());
                }
                let _ = SolarConfig::update(|c| c.game_subtitle.enabled = true);
                ensure_subtitle_daemon_state(true);
                println!("Subtitle translator ON");
            }
            Ok(())
        }
        "daemon" => run_subtitle_daemon(),
        "install-engine" => {
            let raw_eng = args
                .get(3)
                .map(|s| s.as_str())
                .ok_or("Usage: solar-shell subtitle install-engine <marian_fast|nllb_multilingual> [--source en] [--target tr]")?;
            let eng = SubtitleEngineMode::from_str_lossy(raw_eng);
            let cfg = SolarConfig::load().game_subtitle.sanitized();
            let src = args
                .windows(2)
                .find(|w| w[0] == "--source")
                .map(|w| w[1].as_str())
                .unwrap_or_else(|| if cfg.source_lang == "auto" { "en" } else { &cfg.source_lang });
            let tgt = args
                .windows(2)
                .find(|w| w[0] == "--target")
                .map(|w| w[1].as_str())
                .unwrap_or(&cfg.target_lang);
            let msg = install_translation_engine(eng, src, tgt, |pct, detail| {
                println!("[{pct:3}%] {detail}");
            })?;
            println!("OK: {msg}");
            Ok(())
        }
        "test" => {
            let sample = args
                .get(3)
                .map(|s| s.as_str())
                .ok_or("Usage: solar-shell subtitle test \"<sample subtitle text>\"")?;
            let cfg = SolarConfig::load().game_subtitle.sanitized();
            let res = translate_once_cli_test(sample, &cfg)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&res).unwrap_or_else(|_| "{}".to_string())
            );
            Ok(())
        }
        other => Err(format!(
            "Unknown subtitle subcommand '{other}'. Valid: status, start, stop, toggle, daemon, install-engine, test"
        )),
    }
}

/// Pure-Rust RFC 4648 standard Base64 encoder (zero external crate dependencies).
fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_rect_clamps_normalized_roi_safely() {
        let r = compute_capture_rect(1920, 1080, [0.12, 0.78, 0.76, 0.18]);
        assert_eq!(r.x, 230);
        assert_eq!(r.y, 842);
        assert_eq!(r.w, 1459);
        assert_eq!(r.h, 194);

        // Out-of-bounds values must clamp within screen bounds
        let bad = compute_capture_rect(1280, 720, [-1.0, 2.0, 5.0, 5.0]);
        assert!(bad.x >= 0 && bad.y >= 0);
        assert!(bad.x + bad.w <= 1280);
        assert!(bad.y + bad.h <= 720);
    }

    #[test]
    fn ppm_parser_and_roi_diff_detect_text_change_and_skip_static_frames() {
        let mut frame_a = b"P6\n32 8\n255\n".to_vec();
        frame_a.extend(vec![10u8; 32 * 8 * 3]);
        let (w, h, rgb_a) = parse_ppm_p6(&frame_a).expect("valid ppm");
        assert_eq!((w, h), (32, 8));
        let sig_a = compute_roi_signature(w, h, rgb_a);
        assert_eq!(roi_signature_diff(&sig_a, &sig_a), 0.0);

        // Bright white subtitle band added in middle rows
        let mut frame_b = b"P6\n32 8\n255\n".to_vec();
        let mut pixels_b = vec![10u8; 32 * 8 * 3];
        for y in 2..6 {
            for x in 4..28 {
                let idx = (y * 32 + x) * 3;
                pixels_b[idx] = 245;
                pixels_b[idx + 1] = 245;
                pixels_b[idx + 2] = 245;
            }
        }
        frame_b.extend(&pixels_b);
        let (_, _, rgb_b) = parse_ppm_p6(&frame_b).expect("valid ppm b");
        let sig_b = compute_roi_signature(w, h, rgb_b);
        assert!(roi_signature_diff(&sig_a, &sig_b) > ROI_DIFF_THRESHOLD);

        // Subtitle contrast binarizer isolates white text as black (0) on white (255)
        let pgm = preprocess_ppm_to_subtitle_pgm(w, h, rgb_b);
        assert!(pgm.starts_with(b"P5\n32 8\n255\n"));
        let body = &pgm[b"P5\n32 8\n255\n".len()..];
        assert_eq!(body[0], 255); // dark background -> white paper
        assert_eq!(body[3 * 32 + 10], 0); // bright white glyph -> black ink
    }

    #[test]
    fn ocr_sanitizer_rejects_fps_hud_noise_and_accepts_dialogue() {
        assert_eq!(sanitize_ocr_subtitle("120 FPS"), None);
        assert_eq!(sanitize_ocr_subtitle("14 ms"), None);
        assert_eq!(sanitize_ocr_subtitle("00:42"), None);
        assert_eq!(sanitize_ocr_subtitle(".."), None);
        assert_eq!(
            sanitize_ocr_subtitle("  Stay behind me,\n  the gate is opening!  "),
            Some("Stay behind me, the gate is opening!".to_string())
        );
    }

    #[test]
    fn levenshtein_similarity_and_lru_cache_behave_deterministically() {
        assert!(
            normalized_similarity(
                "Stay behind me, the gate is opening!",
                "Stay behind me, the gate is opening."
            ) >= DEDUP_SIMILARITY_THRESHOLD
        );
        assert!(
            normalized_similarity(
                "Stay behind me, the gate is opening!",
                "Defeat the dragon before sunset!"
            ) < 0.5
        );

        let mut cache = TranslationLruCache::new(16);
        for i in 0..20 {
            cache.insert(format!("k{i}"), format!("v{i}"), "en".into());
        }
        assert_eq!(cache.len(), 16);
        assert!(cache.get("k0").is_none());
        assert_eq!(cache.get("k19"), Some(("v19".into(), "en".into())));
    }

    #[test]
    fn game_subtitle_config_defaults_and_sanitization_are_safe() {
        let def = GameSubtitleConfig::default();
        assert!(!def.enabled);
        assert_eq!(def.engine, SubtitleEngineMode::MarianFast);
        assert_eq!(def.source_lang, "auto");
        assert_eq!(def.target_lang, "tr");
        assert_eq!(def.overlay_mode, SubtitleOverlayMode::Above);
        assert!(def.auto_pause_when_not_gaming);

        let mut dirty = def.clone();
        dirty.poll_interval_ms = 5;
        dirty.font_size_px = 200;
        dirty.bg_opacity = f32::NAN;
        dirty.target_lang = "invalid-xyz".into();
        let clean = dirty.sanitized();
        assert_eq!(clean.poll_interval_ms, 200);
        assert_eq!(clean.font_size_px, 48);
        assert!((clean.bg_opacity - 0.82).abs() < 0.01);
        assert_eq!(clean.target_lang, "tr");
    }

    #[test]
    fn ppm_hardening_echo_guard_and_dash_prefixed_cli_args_are_safe() {
        // Malformed magic "P61" must be rejected
        assert!(parse_ppm_p6(b"P61 2 2 255\n0123456789ab").is_none());
        // Overflowing dimensions must never panic
        assert_eq!(compute_roi_signature(usize::MAX, 4, &[0u8; 16]), [0u8; 64]);
        assert!(preprocess_ppm_to_subtitle_pgm(usize::MAX, 4, &[0u8; 16]).is_empty());

        // Self-OCR echo guard rejects overlay feedback loop
        assert!(is_self_ocr_echo(
            "Arkanda kal, kapı açılıyor!",
            "Arkanda kal, kapı açılıyor!"
        ));
        assert!(is_self_ocr_echo(
            "Arkanda kal, kapı açılıyor! Hızlı EN->TR 24 ms",
            "Arkanda kal, kapı açılıyor!"
        ));
        assert!(!is_self_ocr_echo(
            "Stay behind me, the gate is opening!",
            "Arkanda kal, kapı açılıyor!"
        ));

        // Dash-prefixed dialogue must use --test=<value> so argparse never treats it as a flag
        let cfg = GameSubtitleConfig::default();
        let args = build_test_cli_args("- Stay back!", &cfg);
        assert_eq!(args[0], "--test=- Stay back!");
        let args_help = build_test_cli_args("--help", &cfg);
        assert_eq!(args_help[0], "--test=--help");

        // Both solar-shell and blaze-ai-motion daemon cmdlines must be recognized
        assert!(cmdline_is_subtitle_daemon("/usr/bin/solar-shell\0subtitle\0daemon\0"));
        assert!(cmdline_is_subtitle_daemon("/usr/bin/blaze-ai-motion\0subtitle\0daemon\0"));
        assert!(!cmdline_is_subtitle_daemon("/usr/bin/python3\0other.py\0"));
    }

    #[test]
    fn encode_base64_matches_rfc4648_vectors() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foob"), "Zm9vYg==");
        assert_eq!(encode_base64(b"fooba"), "Zm9vYmE=");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
    }
}
