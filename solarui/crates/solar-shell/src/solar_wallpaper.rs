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
use niri_ipc::{Event, Output, Reply, Request, Response, Window, Workspace};
use serde::{Deserialize, Serialize};
use solar_common::config::{SolarConfig, SolarWallpaperConfig, SolarWallpaperMode};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::io::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub const BUILTIN_SOLARWALLPAPERS_DIR: &str = "/usr/share/backgrounds/blazeos/solarwallpapers";
pub const SOLARWALLPAPER_BG_QML: &str = "/usr/share/solarui/solarwallpaper-bg";

const PLAYER_W: i32 = 1920;
const PLAYER_H: i32 = 1080;
const PLAYER_FPS: u32 = 24;
const HW_LOOP_W: i32 = 1920;
const HW_LOOP_H: i32 = 1080;
const HW_LOOP_FPS: u32 = 24;
const SW_LOOP_W: i32 = 1280;
const SW_LOOP_H: i32 = 720;
const SW_LOOP_FPS: u32 = 8;

static LOOP_TERM_REQUESTED: AtomicBool = AtomicBool::new(false);
static LOOP_WAKE_PIPE_WR: AtomicI32 = AtomicI32::new(-1);

extern "C" fn handle_loop_termination_signal(_sig: libc::c_int) {
    LOOP_TERM_REQUESTED.store(true, Ordering::SeqCst);
    let fd = LOOP_WAKE_PIPE_WR.load(Ordering::Relaxed);
    if fd >= 0 {
        let byte: u8 = 1;
        unsafe {
            libc::write(fd, &byte as *const u8 as *const libc::c_void, 1);
        }
    }
}

/// Resolves a verified Qt6-ABI-compatible Quickshell binary via `solar-common`
/// (preferring RPM-managed `/usr/bin/quickshell` over stale `/usr/bin/quickshell-fedora`).
pub fn find_quickshell_binary() -> PathBuf {
    solar_common::resolve_quickshell_binary()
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

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum SolarWallpaperKind {
    #[default]
    Video,
    Shader,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackPurpose {
    Loop,
    Transition,
}

fn default_shader_speed() -> f32 {
    1.0
}

fn default_sort_order() -> i32 {
    100
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SolarWallpaperColorVariant {
    pub id: String,
    pub label_tr: String,
    pub label_en: String,
    #[serde(default)]
    pub hex: String,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default)]
    pub poster_light: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SolarWallpaperMeta {
    pub id: String,
    #[serde(default)]
    pub kind: SolarWallpaperKind,
    pub title_tr: String,
    pub title_en: String,
    pub entry: String,
    #[serde(default)]
    pub transition_video: Option<String>,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default)]
    pub poster_dark: Option<String>,
    #[serde(default)]
    pub poster_light: Option<String>,
    #[serde(default)]
    pub thumb: Option<String>,
    #[serde(default)]
    pub supports_transition: Option<bool>,
    #[serde(default)]
    pub baked_ease_out: bool,
    #[serde(default)]
    pub theme_adaptive: bool,
    #[serde(default)]
    pub fps_hw: Option<u32>,
    #[serde(default)]
    pub fps_sw: Option<u32>,
    #[serde(default = "default_shader_speed")]
    pub speed: f32,
    #[serde(default)]
    pub accent_reactive: bool,
    #[serde(default)]
    pub color_variants: Vec<SolarWallpaperColorVariant>,
    #[serde(default = "default_sort_order")]
    pub sort_order: i32,
}

impl SolarWallpaperMeta {
    pub fn effective_supports_transition(&self) -> bool {
        self.supports_transition.unwrap_or(true)
    }

    pub fn effective_fps_hw(&self) -> u32 {
        self.fps_hw.unwrap_or(match self.kind {
            SolarWallpaperKind::Shader => 60,
            SolarWallpaperKind::Video => HW_LOOP_FPS,
        })
    }

    pub fn effective_fps_sw(&self) -> u32 {
        self.fps_sw.unwrap_or(match self.kind {
            SolarWallpaperKind::Shader => 12,
            SolarWallpaperKind::Video => SW_LOOP_FPS,
        })
    }
}

#[derive(Debug, Clone)]
pub struct BuiltinSolarWallpaper {
    pub id: String,
    pub kind: SolarWallpaperKind,
    pub title_tr: String,
    pub title_en: String,
    pub video_path: String,
    pub thumb_path: String,
    pub poster_path: Option<String>,
    pub transition_video_path: Option<String>,
    pub supports_transition: bool,
    pub theme_adaptive: bool,
    pub fps_hw: u32,
    pub fps_sw: u32,
    pub sort_order: i32,
}

fn is_safe_wallpaper_id(id: &str) -> bool {
    let trimmed = id.trim();
    !trimmed.is_empty()
        && trimmed == id
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn resolve_safe_meta_file(dir: &Path, rel: &str) -> Option<PathBuf> {
    let trimmed = rel.trim();
    if trimmed.is_empty() {
        return None;
    }
    let p = Path::new(trimmed);
    if p.is_absolute() {
        return None;
    }
    for comp in p.components() {
        match comp {
            std::path::Component::Normal(_) => {}
            _ => return None,
        }
    }
    let full = dir.join(p);
    let sym_meta = fs::symlink_metadata(&full).ok()?;
    if sym_meta.file_type().is_symlink() || !sym_meta.file_type().is_file() {
        return None;
    }
    let canon_dir = fs::canonicalize(dir).ok()?;
    let canon_file = fs::canonicalize(&full).ok()?;
    if !canon_file.starts_with(&canon_dir) {
        return None;
    }
    Some(full)
}

pub fn user_solarwallpapers_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("solarui/solarwallpapers");
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    PathBuf::from(home).join(".local/share/solarui/solarwallpapers")
}

pub fn is_shader_path(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.to_ascii_lowercase().ends_with(".frag.qsb"))
        .unwrap_or(false)
}

pub fn is_supported_wallpaper_asset(path: &Path) -> bool {
    is_supported_video_path(path) || is_shader_path(path)
}

fn asset_stem_id(path: &Path) -> Option<String> {
    let fname = path.file_name()?.to_str()?;
    let lower = fname.to_ascii_lowercase();
    if lower.ends_with(".frag.qsb") && fname.len() > ".frag.qsb".len() {
        return Some(fname[..fname.len() - ".frag.qsb".len()].to_string());
    }
    path.file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.to_string())
}

pub fn load_meta_for_asset(asset_path: &Path) -> Option<SolarWallpaperMeta> {
    let parent = asset_path.parent()?;
    if let Some(stem) = asset_stem_id(asset_path) {
        let direct = parent.join(format!("{stem}.meta.json"));
        if let Ok(raw) = fs::read_to_string(&direct) {
            if let Ok(meta) = serde_json::from_str::<SolarWallpaperMeta>(&raw) {
                return Some(meta);
            }
        }
    }
    let target_name = asset_path.file_name()?.to_str()?;
    let rd = fs::read_dir(parent).ok()?;
    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let Some(fname) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !fname.ends_with(".meta.json") {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&p) else {
            continue;
        };
        let Ok(meta) = serde_json::from_str::<SolarWallpaperMeta>(&raw) else {
            continue;
        };
        if meta.entry == target_name
            || meta.transition_video.as_deref() == Some(target_name)
        {
            return Some(meta);
        }
    }
    None
}

pub fn normalize_optional_hex_accent(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let hex = trimmed.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("#{}", hex.to_ascii_lowercase()))
}

pub fn resolve_effective_poster_with_accent(
    asset_path: &Path,
    is_dark: bool,
    accent_override: &str,
) -> Option<PathBuf> {
    if let (Some(norm_hex), Some(parent), Some(meta)) = (
        normalize_optional_hex_accent(accent_override),
        asset_path.parent(),
        load_meta_for_asset(asset_path),
    ) {
        if let Some(variant) = meta.color_variants.iter().find(|v| {
            normalize_optional_hex_accent(&v.hex).as_deref() == Some(norm_hex.as_str())
        }) {
            let candidates: [Option<&str>; 2] = if is_dark {
                [variant.poster.as_deref(), variant.poster_light.as_deref()]
            } else {
                [variant.poster_light.as_deref(), variant.poster.as_deref()]
            };
            for cand in candidates.into_iter().flatten() {
                if let Some(p) = resolve_safe_meta_file(parent, cand) {
                    return Some(p);
                }
            }
        }
    }
    resolve_effective_poster(asset_path, is_dark)
}

pub fn resolve_effective_poster(asset_path: &Path, is_dark: bool) -> Option<PathBuf> {
    let parent = asset_path.parent()?;
    if let Some(meta) = load_meta_for_asset(asset_path) {
        let candidates: [Option<&str>; 3] = if is_dark {
            [
                meta.poster_dark.as_deref(),
                meta.poster.as_deref(),
                meta.poster_light.as_deref(),
            ]
        } else {
            [
                meta.poster_light.as_deref(),
                meta.poster.as_deref(),
                meta.poster_dark.as_deref(),
            ]
        };
        for cand in candidates.into_iter().flatten() {
            if let Some(p) = resolve_safe_meta_file(parent, cand) {
                return Some(p);
            }
        }
    }

    let stem = asset_stem_id(asset_path)?;
    let theme_suffix = if is_dark { "poster_dark" } else { "poster_light" };
    for name in [
        format!("{stem}.{theme_suffix}.jpg"),
        format!("{stem}.{theme_suffix}.png"),
        format!("{stem}.poster.jpg"),
        format!("{stem}.poster.jpeg"),
        format!("{stem}.poster.png"),
    ] {
        let cand = parent.join(name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

pub fn resolve_runtime_poster_for_shader(
    asset_path: &Path,
    is_dark: bool,
    static_wallpaper_fallback: Option<&str>,
) -> String {
    if let Some(p) = resolve_effective_poster(asset_path, is_dark) {
        return p.to_string_lossy().into_owned();
    }
    if let Some(static_path) = static_wallpaper_fallback {
        let trimmed = static_path.trim();
        if !trimmed.is_empty() && Path::new(trimmed).is_file() {
            return trimmed.to_string();
        }
    }
    String::new()
}

pub fn resolve_source_video_for_purpose(asset_path: &Path, purpose: PackPurpose) -> PathBuf {
    if purpose == PackPurpose::Transition {
        if let (Some(parent), Some(meta)) = (asset_path.parent(), load_meta_for_asset(asset_path)) {
            if let Some(ref tv) = meta.transition_video {
                if let Some(tv_path) = resolve_safe_meta_file(parent, tv) {
                    return tv_path;
                }
            }
        }
    }
    asset_path.to_path_buf()
}

pub fn discover_solarwallpapers_in(dirs: &[PathBuf]) -> Vec<BuiltinSolarWallpaper> {
    let mut seen_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut out: Vec<BuiltinSolarWallpaper> = Vec::new();

    for dir in dirs {
        let Ok(rd) = fs::read_dir(dir) else {
            continue;
        };
        let mut meta_files: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.ends_with(".meta.json"))
                        .unwrap_or(false)
            })
            .collect();
        meta_files.sort();

        for mp in meta_files {
            let Ok(raw) = fs::read_to_string(&mp) else {
                continue;
            };
            let Ok(meta) = serde_json::from_str::<SolarWallpaperMeta>(&raw) else {
                tracing::warn!("Skipping malformed SolarWallpaper metadata {}", mp.display());
                continue;
            };
            if !is_safe_wallpaper_id(&meta.id) || seen_ids.contains(&meta.id) {
                continue;
            }
            let Some(entry_path) = resolve_safe_meta_file(dir, &meta.entry) else {
                tracing::warn!(
                    "Skipping SolarWallpaper '{}' with missing or unsafe entry '{}'",
                    meta.id,
                    meta.entry
                );
                continue;
            };
            let valid_entry = match meta.kind {
                SolarWallpaperKind::Shader => is_shader_path(&entry_path),
                SolarWallpaperKind::Video => is_supported_video_path(&entry_path),
            };
            if !valid_entry {
                continue;
            }

            let thumb_path = meta
                .thumb
                .as_deref()
                .and_then(|t| resolve_safe_meta_file(dir, t))
                .or_else(|| resolve_safe_meta_file(dir, &format!("{}.thumb.jpg", meta.id)))
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();

            let poster_path = meta
                .poster
                .as_deref()
                .and_then(|p| resolve_safe_meta_file(dir, p))
                .map(|p| p.to_string_lossy().into_owned());

            let transition_video_path = meta
                .transition_video
                .as_deref()
                .and_then(|t| resolve_safe_meta_file(dir, t))
                .filter(|p| is_supported_video_path(p))
                .map(|p| p.to_string_lossy().into_owned());

            seen_ids.insert(meta.id.clone());
            out.push(BuiltinSolarWallpaper {
                id: meta.id.clone(),
                kind: meta.kind,
                title_tr: meta.title_tr.clone(),
                title_en: meta.title_en.clone(),
                video_path: entry_path.to_string_lossy().into_owned(),
                thumb_path,
                poster_path,
                transition_video_path,
                supports_transition: meta.effective_supports_transition(),
                theme_adaptive: meta.theme_adaptive,
                fps_hw: meta.effective_fps_hw(),
                fps_sw: meta.effective_fps_sw(),
                sort_order: meta.sort_order,
            });
        }

        // Preserve legacy built-in clips lacking .meta.json
        let legacy_defs = [
            ("solar_eclipse", "Solar Tutulma", "Solar Eclipse", 80),
            ("alpine_aurora", "Kuzey Işıkları", "Alpine Aurora", 90),
        ];
        for (id, tr, en, order) in legacy_defs {
            if seen_ids.contains(id) {
                continue;
            }
            let vp = dir.join(format!("{id}.webm"));
            let tp = dir.join(format!("{id}.thumb.jpg"));
            if vp.is_file() {
                seen_ids.insert(id.to_string());
                out.push(BuiltinSolarWallpaper {
                    id: id.to_string(),
                    kind: SolarWallpaperKind::Video,
                    title_tr: tr.to_string(),
                    title_en: en.to_string(),
                    video_path: vp.to_string_lossy().into_owned(),
                    thumb_path: tp.to_string_lossy().into_owned(),
                    poster_path: None,
                    transition_video_path: None,
                    supports_transition: true,
                    theme_adaptive: false,
                    fps_hw: HW_LOOP_FPS,
                    fps_sw: SW_LOOP_FPS,
                    sort_order: order,
                });
            }
        }
    }

    out.sort_by(|a, b| a.sort_order.cmp(&b.sort_order).then_with(|| a.id.cmp(&b.id)));
    out
}

pub fn list_builtin_solarwallpapers() -> Vec<BuiltinSolarWallpaper> {
    discover_solarwallpapers_in(&[
        PathBuf::from(BUILTIN_SOLARWALLPAPERS_DIR),
        user_solarwallpapers_dir(),
    ])
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WallpaperUiCapabilities {
    pub kind: SolarWallpaperKind,
    pub supports_transition: bool,
    pub can_sync_sddm: bool,
    pub badge_tr: String,
    pub badge_en: String,
    pub color_variants: Vec<SolarWallpaperColorVariant>,
}

pub fn ui_capabilities_for_asset(asset_path: &Path, is_dark: bool) -> WallpaperUiCapabilities {
    let meta = load_meta_for_asset(asset_path);
    let kind = if is_shader_path(asset_path)
        || meta
            .as_ref()
            .is_some_and(|m| m.kind == SolarWallpaperKind::Shader)
    {
        SolarWallpaperKind::Shader
    } else {
        SolarWallpaperKind::Video
    };

    let supports_transition = meta
        .as_ref()
        .map(|m| m.effective_supports_transition())
        .unwrap_or(true);

    let can_sync_sddm = match kind {
        SolarWallpaperKind::Shader => resolve_effective_poster(asset_path, is_dark).is_some(),
        SolarWallpaperKind::Video => asset_path.is_file(),
    };

    let fps_hw = meta
        .as_ref()
        .map(|m| m.effective_fps_hw())
        .unwrap_or(match kind {
            SolarWallpaperKind::Shader => 60,
            SolarWallpaperKind::Video => HW_LOOP_FPS,
        });

    let color_variants = meta
        .as_ref()
        .map(|m| m.color_variants.clone())
        .unwrap_or_default();

    let (badge_tr, badge_en) = match kind {
        SolarWallpaperKind::Shader => (
            format!("GPU Shader · {} FPS", fps_hw),
            format!("GPU Shader · {} FPS", fps_hw),
        ),
        SolarWallpaperKind::Video => {
            if fps_hw >= 60 {
                (
                    format!("3D Video · {} FPS", fps_hw),
                    format!("3D Video · {} FPS", fps_hw),
                )
            } else {
                (
                    format!("Video · {} FPS", fps_hw),
                    format!("Video · {} FPS", fps_hw),
                )
            }
        }
    };

    WallpaperUiCapabilities {
        kind,
        supports_transition,
        can_sync_sddm,
        badge_tr,
        badge_en,
        color_variants,
    }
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

/// Deterministic 64-bit FNV-1a cache key derived from format version, purpose, canonical path, size, and mtime.
pub fn pack_cache_key_for_purpose(path: &Path, purpose: PackPurpose) -> String {
    let resolved = resolve_source_video_for_purpose(path, purpose);
    let mut h: u64 = 0xcbf29ce484222325;
    let mut feed = |bytes: &[u8]| {
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    };
    let tag: &[u8] = match purpose {
        PackPurpose::Loop => b"swp-v3:loop:",
        PackPurpose::Transition => b"swp-v3:transition:",
    };
    feed(tag);
    let canon = fs::canonicalize(&resolved).unwrap_or(resolved);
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

pub fn pack_cache_key(path: &Path) -> String {
    pack_cache_key_for_purpose(path, PackPurpose::Loop)
}

pub(crate) fn cache_root_dir() -> PathBuf {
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

pub fn loop_state_path() -> PathBuf {
    solar_common::get_solar_runtime_dir().join("swp_state.json")
}

pub fn loop_frame_pointer_path() -> PathBuf {
    solar_common::get_solar_runtime_dir().join("swp_frame.txt")
}

pub fn loop_backend_fallback_path() -> PathBuf {
    solar_common::get_solar_runtime_dir().join("swp_backend_fallback")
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
///   - `frame_last.jpg`  (resting desktop wallpaper in Transition mode)
///   - `forward.webm`    (normalized <= 6s or built-in 1080p VP9 clip)
///   - `reverse.webm`    (pre-reversed Desktop -> SDDM clip; skipped in `Loop` mode until needed)
pub fn prepare_video_pack_in_mode_for_purpose(
    video_path: &Path,
    cache_base: &Path,
    need_reverse: bool,
    purpose: PackPurpose,
) -> Result<SolarWallpaperPack> {
    let resolved_path = resolve_source_video_for_purpose(video_path, purpose);
    if !is_supported_video_path(&resolved_path) {
        bail!("Unsupported or missing video file: {}", resolved_path.display());
    }
    let key = pack_cache_key_for_purpose(video_path, purpose);
    let pack_dir = cache_base.join(&key);
    let manifest_path = pack_dir.join("manifest.json");
    let pid = std::process::id();
    let manifest_tmp = pack_dir.join(format!("manifest.json.tmp.{}", pid));

    let read_valid_cached = |mpath: &Path| -> (Option<SolarWallpaperPack>, Option<SolarWallpaperPack>) {
        if let Ok(raw) = fs::read_to_string(mpath) {
            if let Ok(pack) = serde_json::from_str::<SolarWallpaperPack>(&raw) {
                let has_core = Path::new(&pack.first_frame).is_file()
                    && Path::new(&pack.forward_video).is_file();
                let has_rev = !pack.reverse_video.is_empty()
                    && Path::new(&pack.reverse_video).is_file()
                    && !pack.last_frame.is_empty()
                    && Path::new(&pack.last_frame).is_file();
                if has_core && (!need_reverse || has_rev) {
                    return (Some(pack), None);
                }
                if has_core {
                    return (None, Some(pack));
                }
            }
        }
        (None, None)
    };

    if let (Some(ready), _) = read_valid_cached(&manifest_path) {
        return Ok(ready);
    }

    fs::create_dir_all(&pack_dir)?;
    // Serialize concurrent pack builds (e.g. detached warm-reverse vs apply) with per-pack flock
    let _pack_lock = acquire_apply_lock(&pack_dir.join(".prepare.lock"))?;
    let (ready_after_lock, cached_pack) = read_valid_cached(&manifest_path);
    if let Some(ready) = ready_after_lock {
        return Ok(ready);
    }

    let src = resolved_path.to_string_lossy().into_owned();
    let forward_p = pack_dir.join("forward.webm");
    let forward_tmp = pack_dir.join(format!("tmp.{}.forward.webm", pid));
    let reverse_p = pack_dir.join("reverse.webm");
    let reverse_tmp = pack_dir.join(format!("tmp.{}.reverse.webm", pid));
    let first_p = pack_dir.join("frame_first.jpg");
    let first_tmp = pack_dir.join(format!("tmp.{}.frame_first.jpg", pid));
    let last_p = pack_dir.join("frame_last.jpg");
    let last_tmp = pack_dir.join(format!("tmp.{}.frame_last.jpg", pid));

    let forward_s = forward_p.to_string_lossy().into_owned();
    let forward_tmp_s = forward_tmp.to_string_lossy().into_owned();
    let reverse_s = reverse_p.to_string_lossy().into_owned();
    let reverse_tmp_s = reverse_tmp.to_string_lossy().into_owned();
    let first_s = first_p.to_string_lossy().into_owned();
    let first_tmp_s = first_tmp.to_string_lossy().into_owned();
    let last_s = last_p.to_string_lossy().into_owned();
    let last_tmp_s = last_tmp.to_string_lossy().into_owned();

    // 1. Reuse already-cached forward.webm + frame_first.jpg when upgrading Loop -> Transition
    let reuse_forward = cached_pack.is_some() && forward_p.is_file() && first_p.is_file();
    if !reuse_forward {
        let is_builtin_webm = resolved_path.starts_with(BUILTIN_SOLARWALLPAPERS_DIR)
            && resolved_path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("webm"))
                .unwrap_or(false);

        if is_builtin_webm {
            fs::copy(&resolved_path, &forward_tmp)?;
            fs::rename(&forward_tmp, &forward_p)?;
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
                &forward_tmp_s,
            ])?;
            fs::rename(&forward_tmp, &forward_p)?;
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
            &first_tmp_s,
        ])?;
        fs::rename(&first_tmp, &first_p)?;
    }

    let (final_reverse_s, final_last_s) = if need_reverse {
        // 3. Generate pre-reversed clip lazily for smooth Desktop -> SDDM rewind (preserving native FPS)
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
            &reverse_tmp_s,
        ])?;
        fs::rename(&reverse_tmp, &reverse_p)?;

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
            &last_tmp_s,
        ])?;
        fs::rename(&last_tmp, &last_p)?;
        (reverse_s, last_s)
    } else {
        let rev = if reverse_p.is_file() {
            reverse_s
        } else {
            String::new()
        };
        let last = if last_p.is_file() {
            last_s
        } else {
            first_s.clone()
        };
        (rev, last)
    };

    let pack = SolarWallpaperPack {
        source_video: src,
        forward_video: forward_s,
        reverse_video: final_reverse_s,
        first_frame: first_s,
        last_frame: final_last_s,
    };
    if let Err(e) = write_atomic_file(
        &manifest_path,
        &manifest_tmp,
        serde_json::to_string_pretty(&pack)?.as_bytes(),
    ) {
        tracing::warn!(
            "Failed to persist wallpaper manifest at {}: {e}",
            manifest_path.display()
        );
    }
    Ok(pack)
}

pub fn prepare_video_pack_in_mode(
    video_path: &Path,
    cache_base: &Path,
    need_reverse: bool,
) -> Result<SolarWallpaperPack> {
    let purpose = if need_reverse {
        PackPurpose::Transition
    } else {
        PackPurpose::Loop
    };
    prepare_video_pack_in_mode_for_purpose(video_path, cache_base, need_reverse, purpose)
}

pub fn prepare_video_pack_in(video_path: &Path, cache_base: &Path) -> Result<SolarWallpaperPack> {
    prepare_video_pack_in_mode_for_purpose(video_path, cache_base, true, PackPurpose::Transition)
}

pub fn prepare_video_pack_for_mode(
    video_path: &Path,
    need_reverse: bool,
) -> Result<SolarWallpaperPack> {
    prepare_video_pack_in_mode(video_path, &cache_root_dir(), need_reverse)
}

pub fn prepare_video_pack_for_purpose(
    video_path: &Path,
    need_reverse: bool,
    purpose: PackPurpose,
) -> Result<SolarWallpaperPack> {
    prepare_video_pack_in_mode_for_purpose(video_path, &cache_root_dir(), need_reverse, purpose)
}

pub fn prepare_video_pack(video_path: &Path) -> Result<SolarWallpaperPack> {
    prepare_video_pack_in_mode_for_purpose(
        video_path,
        &cache_root_dir(),
        true,
        PackPurpose::Transition,
    )
}

pub fn load_pack_for_purpose_with_reverse(
    cfg: &SolarWallpaperConfig,
    cache_base: &Path,
    purpose: PackPurpose,
    need_reverse: bool,
) -> Option<SolarWallpaperPack> {
    let vp = Path::new(&cfg.video_path);
    if is_shader_path(vp) {
        return None;
    }
    let resolved_src = resolve_source_video_for_purpose(vp, purpose);

    // Try explicit cfg.cache_dir only when it matches the resolved purpose source (or source missing on disk)
    if !cfg.cache_dir.trim().is_empty() {
        let m = Path::new(&cfg.cache_dir).join("manifest.json");
        if let Ok(raw) = fs::read_to_string(m) {
            if let Ok(pack) = serde_json::from_str::<SolarWallpaperPack>(&raw) {
                let src_matches = !resolved_src.is_file()
                    || pack.source_video == resolved_src.to_string_lossy();
                let core_ok = Path::new(&pack.forward_video).is_file()
                    && Path::new(&pack.first_frame).is_file();
                let rev_ok = !need_reverse
                    || (!pack.reverse_video.is_empty()
                        && Path::new(&pack.reverse_video).is_file()
                        && Path::new(&pack.last_frame).is_file());
                if src_matches && core_ok && rev_ok {
                    return Some(pack);
                }
            }
        }
    }

    if is_supported_video_path(&resolved_src) {
        return prepare_video_pack_in_mode_for_purpose(vp, cache_base, need_reverse, purpose).ok();
    }
    None
}

pub fn load_pack_for_purpose(
    cfg: &SolarWallpaperConfig,
    cache_base: &Path,
    purpose: PackPurpose,
) -> Option<SolarWallpaperPack> {
    load_pack_for_purpose_with_reverse(cfg, cache_base, purpose, purpose == PackPurpose::Transition)
}

pub fn load_active_pack_from_cfg(
    cfg: &SolarWallpaperConfig,
    cache_base: &Path,
) -> Option<SolarWallpaperPack> {
    let purpose = if cfg.mode == SolarWallpaperMode::Transition {
        PackPurpose::Transition
    } else {
        PackPurpose::Loop
    };
    load_pack_for_purpose(cfg, cache_base, purpose)
}

pub fn load_active_pack() -> Option<SolarWallpaperPack> {
    let cfg = SolarConfig::load().solar_wallpaper;
    load_active_pack_from_cfg(&cfg, &cache_root_dir())
}

fn proc_is_zombie(pid: i32) -> bool {
    let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return true;
    };
    let Some(end_comm) = stat.rfind(')') else {
        return false;
    };
    stat[end_comm + 1..]
        .trim_start()
        .starts_with('Z')
}

fn kill_pid_file(pid_path: &Path) {
    if let Ok(raw) = fs::read_to_string(pid_path) {
        if let Ok(pid) = raw.trim().parse::<i32>() {
            if pid > 1 && pid != std::process::id() as i32 {
                unsafe {
                    libc::kill(pid, libc::SIGTERM);
                }
                for _ in 0..40 {
                    let alive = unsafe { libc::kill(pid, 0) == 0 };
                    if !alive || proc_is_zombie(pid) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
                if unsafe { libc::kill(pid, 0) == 0 } && !proc_is_zombie(pid) {
                    unsafe {
                        libc::kill(pid, libc::SIGKILL);
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
            }
        }
    }
    let _ = fs::remove_file(pid_path);
}

fn remove_loop_runtime_files(rt: &Path) {
    let _ = fs::remove_file(rt.join("swp_0.jpg"));
    let _ = fs::remove_file(rt.join("swp_1.jpg"));
    let _ = fs::remove_file(rt.join("swp_2.jpg"));
    let _ = fs::remove_file(rt.join("swp_current.txt.tmp"));
    let _ = fs::remove_file(rt.join("swp_current.txt"));
    let _ = fs::remove_file(rt.join("swp_state.json.tmp"));
    let _ = fs::remove_file(rt.join("swp_state.json"));
    let _ = fs::remove_file(rt.join("swp_frame.txt.tmp"));
    let _ = fs::remove_file(rt.join("swp_frame.txt"));
    let _ = fs::remove_file(rt.join("swp_backend_fallback"));
}

/// Cleans daemon runtime files only if `solarwallpaper-loop.pid` still belongs to `my_pid`,
/// preventing a shutting-down daemon from tearing down a freshly spawned replacement.
pub fn cleanup_loop_daemon_if_owner(rt: &Path, my_pid: u32, my_qs_pid: Option<u32>) -> bool {
    let pid_path = rt.join("solarwallpaper-loop.pid");
    let owner_matches = match fs::read_to_string(&pid_path) {
        Ok(raw) => raw.trim().parse::<u32>().ok() == Some(my_pid),
        Err(_) => false,
    };
    if let Some(qpid) = my_qs_pid {
        let qs_path = rt.join("solarwallpaper-qs.pid");
        if let Ok(raw) = fs::read_to_string(&qs_path) {
            if raw.trim().parse::<u32>().ok() == Some(qpid) {
                let _ = fs::remove_file(&qs_path);
            }
        }
    }
    if !owner_matches {
        return false;
    }
    let _ = fs::remove_file(&pid_path);
    remove_loop_runtime_files(rt);
    true
}

pub fn stop_loop_daemon() {
    kill_pid_file(&loop_daemon_pid_path());
    kill_pid_file(&loop_bg_pid_path());
    // Sweep any orphaned solarwallpaper-bg Quickshell surface owned by this user
    // without touching unrelated shells, editors, or transition overlays.
    let uid = solar_common::current_uid().to_string();
    let pat = format!("(quickshell|qs).*--path {}", SOLARWALLPAPER_BG_QML);
    let _ = Command::new("pkill")
        .args(["-u", &uid, "-f", &pat])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let rt = solar_common::get_solar_runtime_dir();
    remove_loop_runtime_files(&rt);
}

/// Spawns `solar-shell sync-appearance` in its own detached session (`setsid`)
/// so scene switching returns quickly without blocking UI AND survives short-lived CLI callers.
fn spawn_detached_appearance_sync() {
    let bin = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("/usr/bin/solar-shell"));
    let mut cmd = Command::new(bin);
    cmd.arg("sync-appearance")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    if let Ok(mut child) = cmd.spawn() {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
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

pub fn acquire_apply_lock(lock_path: &Path) -> Result<fs::File> {
    if let Some(parent) = lock_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let f = fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .open(lock_path)?;
    let rc = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) };
    if rc != 0 {
        return Err(std::io::Error::last_os_error()).context("flock swp_apply.lock failed");
    }
    Ok(f)
}

pub fn effective_mode_for_asset(
    mode: SolarWallpaperMode,
    _kind: SolarWallpaperKind,
) -> SolarWallpaperMode {
    mode
}

pub fn resolve_mode_on_gallery_select(current: SolarWallpaperMode) -> SolarWallpaperMode {
    match current {
        SolarWallpaperMode::Static => SolarWallpaperMode::Transition,
        other => other,
    }
}

pub fn should_chain_login_transition(cfg: &SolarWallpaperConfig, already_played: bool) -> bool {
    if already_played || cfg.mode != SolarWallpaperMode::Loop {
        return false;
    }
    let vp = Path::new(&cfg.video_path);
    if is_shader_path(vp) || !is_supported_video_path(vp) {
        return false;
    }
    resolve_source_video_for_purpose(vp, PackPurpose::Transition) != vp
}

pub fn try_acquire_nonblocking_lock(lock_path: &Path) -> Result<Option<fs::File>> {
    if let Some(parent) = lock_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let f = fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .open(lock_path)?;
    let rc = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc != 0 {
        let err = std::io::Error::last_os_error();
        if err.kind() == std::io::ErrorKind::WouldBlock
            || err.raw_os_error() == Some(libc::EWOULDBLOCK)
            || err.raw_os_error() == Some(libc::EAGAIN)
        {
            return Ok(None);
        }
        return Err(err).context("flock non-blocking lock failed");
    }
    Ok(Some(f))
}

pub fn resolve_sddm_frame_path_for_cfg(
    cfg: &SolarConfig,
    cache_base: &Path,
) -> Result<PathBuf> {
    let vp = Path::new(&cfg.solar_wallpaper.video_path);
    if is_shader_path(vp) {
        let is_dark = !cfg.effective_appearance().preset.is_light();
        return resolve_effective_poster_with_accent(
            vp,
            is_dark,
            &cfg.solar_wallpaper.accent_override,
        )
        .ok_or_else(|| {
            anyhow::anyhow!(
                "No poster image found alongside shader {}",
                vp.display()
            )
        });
    }
    let pack = load_pack_for_purpose_with_reverse(
        &cfg.solar_wallpaper,
        cache_base,
        PackPurpose::Transition,
        false,
    )
    .ok_or_else(|| anyhow::anyhow!("No active SolarWallpaper video pack"))?;
    Ok(PathBuf::from(pack.first_frame))
}

pub fn sync_active_wallpaper_to_sddm() -> Result<()> {
    let cfg = SolarConfig::load();
    let frame_path = resolve_sddm_frame_path_for_cfg(&cfg, &cache_root_dir())?;
    sync_first_frame_to_sddm(&frame_path)
}

fn is_loop_daemon_running() -> bool {
    let Ok(raw) = fs::read_to_string(loop_daemon_pid_path()) else {
        return false;
    };
    let Ok(pid) = raw.trim().parse::<i32>() else {
        return false;
    };
    pid > 1 && unsafe { libc::kill(pid, 0) == 0 } && !proc_is_zombie(pid)
}

pub fn probe_video_fps_clamped(path: &Path, max_fps: u32) -> u32 {
    let out = Command::new("/usr/bin/ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=r_frame_rate",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .output();
    if let Ok(o) = out {
        if o.status.success() {
            let s = String::from_utf8_lossy(&o.stdout);
            let line = s.trim();
            let parsed = if let Some((num, den)) = line.split_once('/') {
                match (num.trim().parse::<f64>(), den.trim().parse::<f64>()) {
                    (Ok(n), Ok(d)) if d > 0.0 => Some((n / d).round() as u32),
                    _ => None,
                }
            } else {
                line.parse::<f64>().ok().map(|v| v.round() as u32)
            };
            if let Some(fps) = parsed {
                return fps.clamp(12, max_fps.max(12));
            }
        }
    }
    PLAYER_FPS.min(max_fps.max(12))
}

/// Applies SolarWallpaper mode cleanly across config, desktop shells, and loop daemon.
pub fn apply_solar_wallpaper_mode(
    mode: SolarWallpaperMode,
    video_path: Option<&str>,
) -> Result<SolarWallpaperConfig> {
    let lock_path = solar_common::get_solar_runtime_dir().join("swp_apply.lock");
    let _apply_guard = acquire_apply_lock(&lock_path)?;

    stop_loop_daemon();

    let mut cfg = SolarConfig::load();
    if let Some(vp) = video_path {
        if !vp.trim().is_empty() {
            cfg.solar_wallpaper.video_path = vp.trim().to_string();
        }
    }
    let asset_path = PathBuf::from(&cfg.solar_wallpaper.video_path);
    let kind = if is_shader_path(&asset_path) {
        SolarWallpaperKind::Shader
    } else {
        SolarWallpaperKind::Video
    };
    let effective_mode = effective_mode_for_asset(mode, kind);
    cfg.solar_wallpaper.mode = effective_mode;

    match effective_mode {
        SolarWallpaperMode::Static => {
            cfg.save()?;
            Ok(cfg.solar_wallpaper)
        }
        SolarWallpaperMode::Transition => {
            if kind == SolarWallpaperKind::Shader {
                if !asset_path.is_file() {
                    bail!("Shader file missing: {}", asset_path.display());
                }
                cfg.solar_wallpaper.cache_dir.clear();
                cfg.save()?;
                spawn_detached_appearance_sync();
                let is_dark = !cfg.effective_appearance().preset.is_light();
                if let Some(poster) = resolve_effective_poster_with_accent(
                    &asset_path,
                    is_dark,
                    &cfg.solar_wallpaper.accent_override,
                ) {
                    let _ = crate::wallpaper::apply_wallpaper_preserve_video_mode(
                        &poster.to_string_lossy(),
                        true,
                    );
                }
                // Brief 320ms settle so Noctalia/Caelestia finishes mapping its static fallback
                // before solarwallpaper-bg maps cleanly on top (eliminates z-order race).
                spawn_detached_loop_daemon(320);
                return Ok(cfg.solar_wallpaper);
            }
            let pack = prepare_video_pack_for_purpose(&asset_path, true, PackPurpose::Transition)?;
            if let Some(parent) = Path::new(&pack.forward_video).parent() {
                cfg.solar_wallpaper.cache_dir = parent.to_string_lossy().into_owned();
            }
            cfg.save()?;
            // Desktop rests cleanly on exact Final Frame at 0% idle CPU/GPU
            let _ = crate::wallpaper::apply_wallpaper_preserve_video_mode(&pack.last_frame, true);
            Ok(cfg.solar_wallpaper)
        }
        SolarWallpaperMode::Loop => {
            if kind == SolarWallpaperKind::Shader {
                if !asset_path.is_file() {
                    bail!("Shader file missing: {}", asset_path.display());
                }
                cfg.solar_wallpaper.cache_dir.clear();
                cfg.save()?;
                spawn_detached_appearance_sync();
                let is_dark = !cfg.effective_appearance().preset.is_light();
                if let Some(poster) = resolve_effective_poster_with_accent(
                    &asset_path,
                    is_dark,
                    &cfg.solar_wallpaper.accent_override,
                ) {
                    let _ = crate::wallpaper::apply_wallpaper_preserve_video_mode(
                        &poster.to_string_lossy(),
                        true,
                    );
                }
                // Brief 320ms settle so Noctalia/Caelestia finishes mapping its static fallback
                // before solarwallpaper-bg maps cleanly on top (eliminates z-order race).
                spawn_detached_loop_daemon(320);
                return Ok(cfg.solar_wallpaper);
            }

            let pack = prepare_video_pack_for_purpose(&asset_path, false, PackPurpose::Loop)?;
            if let Some(parent) = Path::new(&pack.forward_video).parent() {
                cfg.solar_wallpaper.cache_dir = parent.to_string_lossy().into_owned();
            }
            cfg.save()?;
            // Sync Niri backdrop layer-rules in a detached setsid process so scene switching stays snappy
            spawn_detached_appearance_sync();
            // Prefer open-bloom poster if available, otherwise frame 0 as static fallback underneath the live layer
            let is_dark = !cfg.effective_appearance().preset.is_light();
            let fallback_still = resolve_effective_poster(&asset_path, is_dark)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| pack.first_frame.clone());
            let _ = crate::wallpaper::apply_wallpaper_preserve_video_mode(&fallback_still, true);
            // Brief 320ms settle so active shell's static fallback maps underneath solarwallpaper-bg
            spawn_detached_loop_daemon(320);
            spawn_detached_reverse_pack_warmup(&asset_path);
            Ok(cfg.solar_wallpaper)
        }
    }
}

fn daemon_mode_active(cfg: &SolarWallpaperConfig) -> bool {
    cfg.mode == SolarWallpaperMode::Loop
        || (cfg.mode == SolarWallpaperMode::Transition
            && is_shader_path(Path::new(&cfg.video_path)))
}

/// Restarts the active SolarWallpaper daemon after a desktop shell switch
/// so `solar-wallpaper-bg` (and fallback `solar-wallpaper-bottom` for unpatched end4-pC)
/// always maps cleanly above the newly launched shell's static background surface.
pub fn refresh_loop_for_active_shell() {
    let cfg = SolarConfig::load();
    if !daemon_mode_active(&cfg.solar_wallpaper) {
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
    let full_cfg = SolarConfig::load();
    let cfg = &full_cfg.solar_wallpaper;
    match cfg.mode {
        SolarWallpaperMode::Static => Ok(()),
        SolarWallpaperMode::Transition => {
            if is_shader_path(Path::new(&cfg.video_path)) {
                crate::appearance_sync::sync_system_appearance_headless(&full_cfg);
                spawn_detached_loop_daemon(1500);
                return Ok(());
            }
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
            crate::appearance_sync::sync_system_appearance_headless(&full_cfg);
            let stamp = solar_common::get_solar_runtime_dir().join("solarwallpaper-login.played");
            if should_chain_login_transition(cfg, stamp.exists()) {
                if let Some(parent) = stamp.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let _ = fs::write(&stamp, "1\n");
                // Prepare forward transition pack BEFORE spawning the background loop daemon so
                // cold first-login never shows the open loop before the unfold begins, and give
                // desktop shells ~1100ms to map underneath the fullscreen transition window.
                let _ = load_pack_for_purpose_with_reverse(
                    cfg,
                    &cache_root_dir(),
                    PackPurpose::Transition,
                    false,
                );
                spawn_detached_loop_daemon(1100);
                run_transition_player(TransitionDirection::Forward, PostTransitionAction::None);
                return Ok(());
            }
            // Allow active desktop shell's static background layer to map first so
            // solar-wallpaper-bg maps cleanly above it in Niri's backdrop layer.
            spawn_detached_loop_daemon(1500);
            Ok(())
        }
    }
}

fn is_fullscreen_or_gamezone() -> bool {
    crate::magic_pointer_evdev::is_fullscreen_or_game_active()
}

fn resolve_forward_transition_end_image(
    pack: &SolarWallpaperPack,
    asset_path: &Path,
    is_dark: bool,
) -> String {
    if !pack.last_frame.is_empty() && pack.last_frame != pack.first_frame {
        pack.last_frame.clone()
    } else {
        resolve_effective_poster(asset_path, is_dark)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

struct LoopDaemonCleanupGuard {
    rt: PathBuf,
    my_pid: u32,
    qs_child: Option<std::process::Child>,
}

impl Drop for LoopDaemonCleanupGuard {
    fn drop(&mut self) {
        let qs_pid = self.qs_child.as_ref().map(|c| c.id());
        if let Some(ref mut c) = self.qs_child {
            let _ = c.kill();
            let _ = c.wait();
        }
        let wr_fd = LOOP_WAKE_PIPE_WR.swap(-1, Ordering::SeqCst);
        if wr_fd >= 0 {
            unsafe {
                libc::close(wr_fd);
            }
        }
        cleanup_loop_daemon_if_owner(&self.rt, self.my_pid, qs_pid);
    }
}

const SOLARWALLPAPER_TRANSITION_QML: &str = "/usr/share/solarui/solarwallpaper-transition";

pub fn resolve_transition_overlay_qml_dir() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(env_dir) = std::env::var("SOLARUI_WP_TRANSITION_DIR") {
        if !env_dir.trim().is_empty() {
            candidates.push(PathBuf::from(env_dir));
        }
    }
    candidates.push(PathBuf::from(SOLARWALLPAPER_TRANSITION_QML));
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(
                dir.join("../../../blazeos_custom_apps/usr/share/solarui/solarwallpaper-transition"),
            );
            candidates.push(
                dir.join("../../blazeos_custom_apps/usr/share/solarui/solarwallpaper-transition"),
            );
        }
    }
    candidates
        .into_iter()
        .find(|d| d.join("shell.qml").is_file())
}

pub fn is_super_wallpaper_lock_active(cfg: &SolarConfig) -> bool {
    let sw = &cfg.solar_wallpaper;
    let vp = Path::new(&sw.video_path);
    match sw.mode {
        SolarWallpaperMode::Static => false,
        SolarWallpaperMode::Transition | SolarWallpaperMode::Loop => {
            is_shader_path(vp) || is_supported_video_path(vp)
        }
    }
}

/// Fast non-blocking lookup of a cached transition pack with both forward & reverse clips.
/// Verifies `pack.source_video` matches the configured asset so stale `cache_dir` values
/// never play a previous wallpaper, and never runs FFmpeg on `Super+L`.
pub fn resolve_cached_reverse_pack_fast(
    cfg: &SolarWallpaperConfig,
    cache_base: &Path,
) -> Option<SolarWallpaperPack> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    let vp = Path::new(&cfg.video_path);
    let resolved_src = resolve_source_video_for_purpose(vp, PackPurpose::Transition);
    if !cfg.cache_dir.trim().is_empty() {
        candidates.push(PathBuf::from(&cfg.cache_dir));
    }
    candidates.push(cache_base.join(pack_cache_key_for_purpose(vp, PackPurpose::Transition)));
    for dir in candidates {
        let Ok(raw) = fs::read_to_string(dir.join("manifest.json")) else {
            continue;
        };
        let Ok(pack) = serde_json::from_str::<SolarWallpaperPack>(&raw) else {
            continue;
        };
        let src_matches = !resolved_src.is_file()
            || pack.source_video == resolved_src.to_string_lossy();
        if !src_matches {
            continue;
        }
        if !pack.forward_video.is_empty()
            && !pack.reverse_video.is_empty()
            && !pack.first_frame.is_empty()
            && !pack.last_frame.is_empty()
            && Path::new(&pack.forward_video).is_file()
            && Path::new(&pack.reverse_video).is_file()
            && Path::new(&pack.first_frame).is_file()
            && Path::new(&pack.last_frame).is_file()
        {
            return Some(pack);
        }
    }
    None
}

/// Strictly cache-read-only lookup of `first_frame` (Frame 0) without invoking FFmpeg.
fn resolve_cached_first_frame_fast(
    cfg: &SolarWallpaperConfig,
    cache_base: &Path,
) -> Option<String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    let vp = Path::new(&cfg.video_path);
    let resolved_src = resolve_source_video_for_purpose(vp, PackPurpose::Transition);
    if !cfg.cache_dir.trim().is_empty() {
        candidates.push(PathBuf::from(&cfg.cache_dir));
    }
    candidates.push(cache_base.join(pack_cache_key_for_purpose(vp, PackPurpose::Transition)));
    candidates.push(cache_base.join(pack_cache_key_for_purpose(vp, PackPurpose::Loop)));
    for dir in candidates {
        let Ok(raw) = fs::read_to_string(dir.join("manifest.json")) else {
            continue;
        };
        let Ok(pack) = serde_json::from_str::<SolarWallpaperPack>(&raw) else {
            continue;
        };
        let src_matches = !resolved_src.is_file()
            || pack.source_video == resolved_src.to_string_lossy()
            || pack.source_video == vp.to_string_lossy();
        if src_matches && !pack.first_frame.is_empty() && Path::new(&pack.first_frame).is_file() {
            return Some(pack.first_frame);
        }
    }
    None
}

pub fn resolve_super_wallpaper_lock_frame_in(
    cfg: &SolarConfig,
    cache_base: &Path,
) -> Option<String> {
    let sw = &cfg.solar_wallpaper;
    let vp = Path::new(&sw.video_path);
    let is_dark = !cfg.effective_appearance().preset.is_light();
    if is_shader_path(vp) {
        return resolve_effective_poster_with_accent(vp, is_dark, &sw.accent_override)
            .map(|p| p.to_string_lossy().into_owned());
    }
    if let Some(pack) = resolve_cached_reverse_pack_fast(sw, cache_base) {
        return Some(pack.first_frame);
    }
    if let Some(first) = resolve_cached_first_frame_fast(sw, cache_base) {
        return Some(first);
    }
    resolve_effective_poster_with_accent(vp, is_dark, &sw.accent_override)
        .map(|p| p.to_string_lossy().into_owned())
}

pub fn resolve_super_wallpaper_lock_frame(cfg: &SolarConfig) -> Option<String> {
    resolve_super_wallpaper_lock_frame_in(cfg, &cache_root_dir())
}

#[allow(clippy::too_many_arguments)]
pub fn build_video_transition_state_json(
    owner_pid: u32,
    direction: &str,
    phase: &str,
    video_path: &str,
    start_frame: &str,
    end_frame: &str,
    baked_ease_out: bool,
    use_background_layer: bool,
    hold_at_end: bool,
) -> serde_json::Value {
    serde_json::json!({
        "owner_pid": owner_pid,
        "direction": direction,
        "phase": phase,
        "video_path": video_path,
        "start_frame": start_frame,
        "end_frame": end_frame,
        "baked_ease_out": baked_ease_out,
        "use_background_layer": use_background_layer,
        "hold_at_end": hold_at_end,
    })
}

pub struct PreLockTransitionHandle {
    state_path: PathBuf,
    rest_marker: PathBuf,
    child: Option<std::process::Child>,
    state_template: serde_json::Value,
    released: bool,
}

impl PreLockTransitionHandle {
    pub fn release_after_lock(mut self) {
        self.cleanup_inner("done");
        self.released = true;
    }

    fn cleanup_inner(&mut self, final_phase: &str) {
        let mut st = self.state_template.clone();
        st["phase"] = serde_json::Value::String(final_phase.to_string());
        let tmp = self
            .state_path
            .with_extension(format!("json.tmp.{}", std::process::id()));
        if let Ok(bytes) = serde_json::to_vec(&st) {
            let _ = write_atomic_file(&self.state_path, &tmp, &bytes);
        }
        if let Some(ref mut c) = self.child {
            let deadline = Instant::now() + Duration::from_millis(450);
            while Instant::now() < deadline {
                if matches!(c.try_wait(), Ok(Some(_))) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            let _ = c.kill();
            let _ = c.wait();
        }
        self.child = None;
        let _ = fs::remove_file(&self.state_path);
        let _ = fs::remove_file(&self.rest_marker);
    }
}

impl Drop for PreLockTransitionHandle {
    fn drop(&mut self) {
        if !self.released {
            self.cleanup_inner("abort");
        }
    }
}

fn spawn_quickshell_video_transition_child(
    qml_dir: &Path,
    rt_dir: &Path,
) -> Option<std::process::Child> {
    let qs_bin = solar_common::resolve_quickshell_binary_checked()?;
    let mut cmd = Command::new(&qs_bin);
    cmd.env_remove("LD_LIBRARY_PATH")
        .env_remove("QT_PLUGIN_PATH")
        .env_remove("QT_QPA_PLATFORM_PLUGIN_PATH")
        .env_remove("QML2_IMPORT_PATH")
        .env_remove("QML_IMPORT_PATH")
        .env("QT_QPA_PLATFORM", "wayland")
        .env("QS_NO_RELOAD_POPUP", "1")
        .env("SOLAR_RUNTIME_DIR", rt_dir)
        .env("XDG_RUNTIME_DIR", rt_dir.parent().unwrap_or(rt_dir))
        .args(["--no-duplicate", "--path"])
        .arg(qml_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Ok(wd) = std::env::var("WAYLAND_DISPLAY") {
        cmd.env("WAYLAND_DISPLAY", wd);
    }
    cmd.spawn().ok()
}

/// Runs bounded pre-lock SuperWallpaper reverse animation before `Super+L` locks the screen.
/// Never blocks on uncached FFmpeg encodes: if `reverse.webm` is missing, spawns background
/// cache warm-up and returns `None` immediately so locking stays instant.
pub fn prepare_pre_lock_transition(cfg: &SolarConfig) -> Option<PreLockTransitionHandle> {
    if !is_super_wallpaper_lock_active(cfg) {
        return None;
    }
    let vp = PathBuf::from(&cfg.solar_wallpaper.video_path);
    if is_shader_path(&vp) {
        if trigger_shader_motion(cfg, "super_reverse", 900) {
            std::thread::sleep(Duration::from_millis(920));
        }
        return None;
    }

    let Some(pack) = resolve_cached_reverse_pack_fast(&cfg.solar_wallpaper, &cache_root_dir())
    else {
        // Warm reverse pack asynchronously in a detached helper so it survives lock CLI exit
        // without ever delaying this Super+L lock.
        spawn_detached_reverse_pack_warmup(&vp);
        return None;
    };

    if std::env::var("WAYLAND_DISPLAY")
        .map(|v| v.trim().is_empty())
        .unwrap_or(true)
        || !has_qt6_multimedia_qml(None)
    {
        return None;
    }
    let qml_dir = resolve_transition_overlay_qml_dir()?;
    let rt = solar_common::get_solar_runtime_dir();
    let _ = fs::create_dir_all(&rt);
    let state_path = rt.join("swp_transition.json");
    let rest_marker = rt.join("swp_transition_at_rest");
    let _ = fs::remove_file(&rest_marker);

    let baked = load_meta_for_asset(&vp)
        .map(|m| m.baked_ease_out)
        .unwrap_or(false);
    let st = build_video_transition_state_json(
        std::process::id(),
        "reverse",
        "play",
        &pack.reverse_video,
        &pack.last_frame,
        &pack.first_frame,
        baked,
        false,
        true,
    );
    let tmp = rt.join(format!("swp_transition.json.tmp.{}", std::process::id()));
    if write_atomic_file(&state_path, &tmp, &serde_json::to_vec(&st).ok()?).is_err() {
        return None;
    }

    if is_loop_daemon_running() {
        stop_loop_daemon();
    }

    let mut child = spawn_quickshell_video_transition_child(&qml_dir, &rt)?;
    // Hard 3.2s ceiling guarantees Super+L can never hang on media decode
    let deadline = Instant::now() + Duration::from_millis(3200);
    while Instant::now() < deadline {
        if rest_marker.is_file() {
            break;
        }
        if matches!(child.try_wait(), Ok(Some(_))) {
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }

    Some(PreLockTransitionHandle {
        state_path,
        rest_marker,
        child: Some(child),
        state_template: st,
        released: false,
    })
}

fn are_all_outputs_currently_occluded() -> bool {
    let Ok(out) = Command::new("/usr/bin/niri")
        .args(["msg", "-j", "windows"])
        .stdin(Stdio::null())
        .output()
    else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let Ok(ws_out) = Command::new("/usr/bin/niri")
        .args(["msg", "-j", "workspaces"])
        .stdin(Stdio::null())
        .output()
    else {
        return false;
    };
    if !ws_out.status.success() {
        return false;
    }
    let Ok(wins) = serde_json::from_slice::<Vec<serde_json::Value>>(&out.stdout) else {
        return false;
    };
    let Ok(wss) = serde_json::from_slice::<Vec<serde_json::Value>>(&ws_out.stdout) else {
        return false;
    };
    let active_ws_ids: std::collections::HashSet<u64> = wss
        .iter()
        .filter(|w| w["is_active"].as_bool().unwrap_or(false))
        .filter_map(|w| w["id"].as_u64())
        .collect();
    if active_ws_ids.is_empty() {
        return false;
    }
    let mut covered_ws: std::collections::HashSet<u64> = std::collections::HashSet::new();
    for w in &wins {
        let Some(ws_id) = w["workspace_id"].as_u64() else {
            continue;
        };
        if !active_ws_ids.contains(&ws_id) {
            continue;
        }
        let is_floating = w["is_floating"].as_bool().unwrap_or(false);
        if !is_floating {
            covered_ws.insert(ws_id);
        }
    }
    active_ws_ids.iter().all(|id| covered_ws.contains(id))
}

fn run_quickshell_video_transition(
    direction: TransitionDirection,
    action: PostTransitionAction,
    clip_path: &str,
    start_img: &str,
    end_img: &str,
    baked_ease_out: bool,
) -> bool {
    if std::env::var("WAYLAND_DISPLAY")
        .map(|v| v.trim().is_empty())
        .unwrap_or(true)
        || !has_qt6_multimedia_qml(None)
    {
        return false;
    }
    let Some(qml_dir) = resolve_transition_overlay_qml_dir() else {
        return false;
    };
    let rt = solar_common::get_solar_runtime_dir();
    let _ = fs::create_dir_all(&rt);
    let state_path = rt.join("swp_transition.json");
    let rest_marker = rt.join("swp_transition_at_rest");
    let _ = fs::remove_file(&rest_marker);

    let dir_str = match direction {
        TransitionDirection::Forward => "forward",
        TransitionDirection::Reverse => "reverse",
    };
    let use_bg = direction == TransitionDirection::Forward
        && action == PostTransitionAction::None
        && are_all_outputs_currently_occluded();
    let st = build_video_transition_state_json(
        std::process::id(),
        dir_str,
        "play",
        clip_path,
        start_img,
        end_img,
        baked_ease_out,
        use_bg,
        false,
    );
    let tmp = rt.join(format!("swp_transition.json.tmp.{}", std::process::id()));
    let Ok(bytes) = serde_json::to_vec(&st) else {
        return false;
    };
    if write_atomic_file(&state_path, &tmp, &bytes).is_err() {
        return false;
    }
    let Some(mut child) = spawn_quickshell_video_transition_child(&qml_dir, &rt) else {
        let _ = fs::remove_file(&state_path);
        return false;
    };
    let deadline = Instant::now() + Duration::from_millis(6500);
    while Instant::now() < deadline {
        if matches!(child.try_wait(), Ok(Some(_))) {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_file(&state_path);
    let _ = fs::remove_file(&rest_marker);
    if action != PostTransitionAction::None {
        execute_post_action(action);
    }
    true
}

pub fn detect_unlock_edge(prev_locked: &mut bool, now_locked: bool) -> bool {
    let unlocked = *prev_locked && !now_locked;
    *prev_locked = now_locked;
    unlocked
}

/// Ignores transient unreadable/missing pointer-state reads (`None`) so a racing file write
/// never resets `prev_locked` to `false` or fires spurious/duplicate unlock bursts.
pub fn update_unlock_watcher_state(prev_locked: &mut bool, now_locked: Option<bool>) -> bool {
    let Some(locked) = now_locked else {
        return false;
    };
    detect_unlock_edge(prev_locked, locked)
}

fn inotify_batch_mentions_target(buf: &[u8], target_name: &str) -> bool {
    let header_sz = std::mem::size_of::<libc::inotify_event>();
    let mut off = 0usize;
    while off + header_sz <= buf.len() {
        let ev = unsafe { std::ptr::read_unaligned(buf.as_ptr().add(off) as *const libc::inotify_event) };
        if (ev.mask & libc::IN_Q_OVERFLOW) != 0 {
            return true;
        }
        let name_len = ev.len as usize;
        let name_start = off + header_sz;
        let name_end = name_start.saturating_add(name_len).min(buf.len());
        if name_len > 0 && name_start < name_end {
            let raw = &buf[name_start..name_end];
            let nul_pos = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
            if let Ok(name) = std::str::from_utf8(&raw[..nul_pos]) {
                if name == target_name {
                    return true;
                }
            }
        }
        let step = header_sz.saturating_add(name_len);
        if step == 0 {
            break;
        }
        off = off.saturating_add(step);
    }
    false
}

pub fn handle_session_unlock() {
    // Always clear the shared SuperWallpaper lock bridge and restore any staged
    // Noctalia `[lockscreen]` override on unlock so static locks never see stale Frame 0.
    crate::lock_manager::write_super_wallpaper_lock_state(false, None);
    if let Err(err) = crate::noctalia_config::restore_super_wallpaper_lock_override() {
        tracing::warn!("Failed to restore Noctalia lockscreen config on unlock: {err}");
    }

    let cfg = SolarConfig::load();
    if !is_super_wallpaper_lock_active(&cfg) {
        return;
    }
    let vp = PathBuf::from(&cfg.solar_wallpaper.video_path);
    if is_shader_path(&vp) {
        if !trigger_shader_motion(&cfg, "super_forward", 2500) {
            spawn_detached_loop_daemon(0);
        }
        return;
    }
    match cfg.solar_wallpaper.mode {
        SolarWallpaperMode::Transition => {
            run_transition_player(TransitionDirection::Forward, PostTransitionAction::None);
        }
        SolarWallpaperMode::Loop => {
            run_transition_player(TransitionDirection::Forward, PostTransitionAction::None);
            if !is_loop_daemon_running() {
                spawn_detached_loop_daemon(150);
            }
        }
        SolarWallpaperMode::Static => {}
    }
}

/// Zero-CPU inotify watcher on `$XDG_RUNTIME_DIR/solar/niri-pointer-state.json`
/// triggering SuperWallpaper forward dives cleanly on every session unlock (`Super+L`,
/// suspend/lid-close, or shell menu lock).
pub fn spawn_unlock_transition_watcher() {
    std::thread::spawn(|| {
        let rt = solar_common::get_solar_runtime_dir();
        let _ = fs::create_dir_all(&rt);
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
        if fd < 0 {
            return;
        }
        let Ok(c_dir) = std::ffi::CString::new(rt.to_string_lossy().as_bytes()) else {
            unsafe { libc::close(fd) };
            return;
        };
        let wd = unsafe {
            libc::inotify_add_watch(
                fd,
                c_dir.as_ptr(),
                libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_CREATE,
            )
        };
        if wd < 0 {
            unsafe { libc::close(fd) };
            return;
        }

        let mut prev_locked = crate::magic_pointer_evdev::read_compositor_pointer_state()
            .map(|st| st.session_locked)
            .unwrap_or(false);
        let mut buf = [0u8; 4096];
        loop {
            let n = unsafe { libc::read(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
            if n < 0 {
                if std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
                    continue;
                }
                break;
            }
            if n == 0 {
                break;
            }
            if !inotify_batch_mentions_target(&buf[..n as usize], "niri-pointer-state.json") {
                continue;
            }
            let now_locked = crate::magic_pointer_evdev::read_compositor_pointer_state()
                .map(|st| st.session_locked);
            if update_unlock_watcher_state(&mut prev_locked, now_locked) {
                std::thread::spawn(handle_session_unlock);
            }
        }
        unsafe { libc::close(fd) };
    });
}

/// Pure-Rust fullscreen cinematic video transition player (Forward: SDDM->Desktop,
/// Reverse: Desktop->SDDM/Lock). Prefers multi-monitor VA-API Quickshell overlay when
/// available, with GTK4 ffmpeg RGB24 fallback.
pub fn run_transition_player(direction: TransitionDirection, action: PostTransitionAction) {
    let trans_lock_path = solar_common::get_solar_runtime_dir().join("swp_transition.lock");
    let _transition_guard = match try_acquire_nonblocking_lock(&trans_lock_path) {
        Ok(Some(guard)) => guard,
        Ok(None) => {
            // Another transition player is already running; avoid overlapping windows/pack races.
            if action != PostTransitionAction::None {
                execute_post_action(action);
            }
            return;
        }
        Err(_) => {
            if action != PostTransitionAction::None {
                execute_post_action(action);
            }
            return;
        }
    };

    let cfg = SolarConfig::load();
    let vp = PathBuf::from(&cfg.solar_wallpaper.video_path);
    if is_shader_path(&vp) {
        let (motion_mode, dur_ms) = match direction {
            TransitionDirection::Forward => ("super_forward", 2500),
            TransitionDirection::Reverse => ("super_reverse", 1800),
        };
        if trigger_shader_motion(&cfg, motion_mode, dur_ms) && action != PostTransitionAction::None {
            std::thread::sleep(Duration::from_millis(dur_ms as u64 + 120));
        }
        execute_post_action(action);
        return;
    }

    let was_loop_active = direction == TransitionDirection::Reverse
        && cfg.solar_wallpaper.mode == SolarWallpaperMode::Loop
        && is_loop_daemon_running();
    let resume_loop_after_preview =
        was_loop_active && action == PostTransitionAction::None;

    let need_reverse = direction == TransitionDirection::Reverse;
    let pack_opt = load_pack_for_purpose_with_reverse(
        &cfg.solar_wallpaper,
        &cache_root_dir(),
        PackPurpose::Transition,
        need_reverse,
    );
    let Some(pack) = pack_opt else {
        execute_post_action(action);
        return;
    };

    if was_loop_active {
        stop_loop_daemon();
    }

    let (start_img, end_img, clip_path) = match direction {
        TransitionDirection::Forward => {
            // Forward-only packs may not have reverse.webm yet; prefer open poster if available,
            // otherwise leave empty so the player holds the last decoded frame during fade-out.
            let is_dark = !cfg.effective_appearance().preset.is_light();
            let final_still = resolve_forward_transition_end_image(&pack, &vp, is_dark);
            (pack.first_frame, final_still, pack.forward_video)
        }
        TransitionDirection::Reverse => (pack.last_frame, pack.first_frame, pack.reverse_video),
    };

    let baked_ease_out = load_meta_for_asset(&vp)
        .map(|m| m.baked_ease_out)
        .unwrap_or(false);
    if run_quickshell_video_transition(
        direction,
        action,
        &clip_path,
        &start_img,
        &end_img,
        baked_ease_out,
    ) {
        if resume_loop_after_preview {
            spawn_detached_loop_daemon(150);
        }
        return;
    }

    let tier = detect_gpu_decode_tier(Path::new("/sys"), Path::new("/dev/dri"));
    let (play_w, play_h, play_fps) = match tier {
        GpuDecodeTier::HardwareGpu { .. } => {
            let fps = probe_video_fps_clamped(Path::new(&clip_path), 60);
            (PLAYER_W, PLAYER_H, fps)
        }
        GpuDecodeTier::SoftwareAdaptive => (SW_LOOP_W, SW_LOOP_H, 15u32),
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
        win.set_default_size(play_w, play_h);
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
            let frame_bytes = (play_w as usize) * (play_h as usize) * 3;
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
                        play_w, play_h, play_w, play_h, play_fps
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
                    let frame_dur = Duration::from_micros(1_000_000 / (play_fps.max(1) as u64));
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
            let stride = (play_w as usize) * 3;
            while let Ok(item) = rx.recv().await {
                match item {
                    Some(rgb) => {
                        let bytes = glib::Bytes::from_owned(rgb);
                        let tex = gdk::MemoryTexture::new(
                            play_w,
                            play_h,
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
                // Smooth 220ms fade-out into identical static desktop or pre-warmed live Loop underneath
                let start_fade = Instant::now();
                glib::timeout_add_local(Duration::from_millis(16), move || {
                    let p = (start_fade.elapsed().as_secs_f64() / 0.22).clamp(0.0, 1.0);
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

    if resume_loop_after_preview {
        spawn_detached_loop_daemon(150);
    }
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
            let _ = Command::new("solar-lock").status();
        }
    }
}

fn spawn_quickshell_bg_surface() -> Option<std::process::Child> {
    if !Path::new(SOLARWALLPAPER_BG_QML).is_dir() {
        return None;
    }
    let qs_bin = solar_common::resolve_quickshell_binary_checked()?;
    let uid = solar_common::current_uid();
    let rt_dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| format!("/run/user/{}", uid));

    let mut cmd = Command::new(&qs_bin);
    let active_engine = SolarConfig::load().shell.engine;
    // On fresh ISO systems, end4-pC / ii-p3drovfx natively hide their static wallpaper
    // when swp_current.txt is active (keeping their desktop clock visible on top of Backdrop!).
    // On older dnf-upgrade systems without the QML hook, spawn the WlrLayer.Bottom companion.
    let end4_has_hook = fs::read_to_string("/usr/share/quickshell/end4-pC/modules/ii/background/Background.qml")
        .map(|s| s.contains("solarLoopActive"))
        .unwrap_or(false);
    let ii_has_hook = fs::read_to_string("/usr/share/quickshell/ii-p3drovfx/modules/ii/background/BackgroundRoot.qml")
        .map(|s| s.contains("solarLoopActive"))
        .unwrap_or(false);
    let need_bottom_layer =
        if (active_engine == solar_common::config::ShellEngine::End4Pc && !end4_has_hook)
            || (active_engine == solar_common::config::ShellEngine::IiP3drovfx && !ii_has_hook)
        {
            "1"
        } else {
            "0"
        };
    // Clean legacy Qt/Caelestia override paths so Fedora's native Quickshell loads cleanly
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GpuDecodeTier {
    HardwareGpu {
        driver: String,
        render_node: Option<PathBuf>,
    },
    SoftwareAdaptive,
}

impl GpuDecodeTier {
    pub fn spec(&self) -> (i32, i32, u32, u8, usize, u64, usize, bool) {
        match self {
            Self::HardwareGpu { .. } => (HW_LOOP_W, HW_LOOP_H, HW_LOOP_FPS, 2, 2, 16, 360, true),
            Self::SoftwareAdaptive => (SW_LOOP_W, SW_LOOP_H, SW_LOOP_FPS, 5, 1, 16, 128, false),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WallpaperPauseReason {
    FullscreenOrGame,
    WorkspaceOccluded,
    GameZoneActive,
    ScreenLocked,
    DpmsOff,
    PowerSave,
}

impl WallpaperPauseReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::FullscreenOrGame => "fullscreen_or_game",
            Self::WorkspaceOccluded => "workspace_occluded",
            Self::GameZoneActive => "gamezone_active",
            Self::ScreenLocked => "screen_locked",
            Self::DpmsOff => "dpms_off",
            Self::PowerSave => "power_save",
        }
    }
}

fn default_true_bool() -> bool {
    true
}

fn default_accent_hex() -> String {
    "#38bdf8".to_string()
}

fn default_motion_mode() -> String {
    "loop".to_string()
}

fn default_motion_duration_ms() -> u32 {
    2500
}

pub fn resolve_active_accent_hex(cfg: &SolarConfig) -> String {
    normalize_optional_hex_accent(&cfg.solar_wallpaper.accent_override)
        .unwrap_or_else(|| cfg.effective_appearance().accent_hex)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WallpaperRuntimeState {
    pub backend: String,
    pub paused: bool,
    pub pause_reason: Option<String>,
    pub video_path: String,
    #[serde(default)]
    pub shader_path: Option<String>,
    pub poster_path: String,
    pub fps: u32,
    pub width: i32,
    pub height: i32,
    #[serde(default = "default_shader_speed")]
    pub shader_speed: f32,
    #[serde(default)]
    pub shader_software_mode: bool,
    #[serde(default = "default_true_bool")]
    pub dark_mode: bool,
    #[serde(default = "default_accent_hex")]
    pub accent_hex: String,
    #[serde(default)]
    pub ring_manifest_path: Option<String>,
    #[serde(default = "default_motion_mode")]
    pub motion_mode: String,
    #[serde(default)]
    pub motion_nonce: u64,
    #[serde(default = "default_motion_duration_ms")]
    pub motion_duration_ms: u32,
}

#[cfg(test)]
fn write_state_file_locked(rt: &Path, st: &WallpaperRuntimeState) -> Result<()> {
    let _state_lock = acquire_apply_lock(&rt.join("swp_state.lock"))?;
    let state_path = rt.join("swp_state.json");
    let state_tmp = rt.join(format!("swp_state.json.tmp.{}", std::process::id()));
    let bytes = serde_json::to_vec(st)?;
    write_atomic_file(&state_path, &state_tmp, &bytes)
}

/// Triggers a bounded ease-out forward burst or pre-lock reverse rewind on a live shader surface
/// by incrementing `motion_nonce` atomically under `swp_state.lock`.
pub fn trigger_shader_motion_in(
    rt: &Path,
    cfg: &SolarConfig,
    motion_mode: &str,
    duration_ms: u32,
) -> bool {
    let Ok(_state_lock) = acquire_apply_lock(&rt.join("swp_state.lock")) else {
        return false;
    };
    let state_path = rt.join("swp_state.json");
    let Ok(raw) = fs::read_to_string(&state_path) else {
        return false;
    };
    let Ok(mut st) = serde_json::from_str::<WallpaperRuntimeState>(&raw) else {
        return false;
    };
    if st.backend != "shader" {
        return false;
    }
    let is_dark = !cfg.effective_appearance().preset.is_light();
    st.dark_mode = is_dark;
    st.accent_hex = resolve_active_accent_hex(cfg);
    if let Some(ref sp) = st.shader_path {
        if let Some(poster) = resolve_effective_poster_with_accent(
            Path::new(sp),
            is_dark,
            &cfg.solar_wallpaper.accent_override,
        ) {
            st.poster_path = poster.to_string_lossy().into_owned();
        }
    }
    st.motion_mode = motion_mode.to_string();
    st.motion_nonce = st.motion_nonce.saturating_add(1).max(1);
    st.motion_duration_ms = duration_ms.clamp(250, 8000);
    if motion_mode == "super_forward" || motion_mode == "super_reverse" {
        st.paused = false;
        st.pause_reason = None;
    }
    let tmp = rt.join(format!("swp_state.json.tmp.{}", std::process::id()));
    serde_json::to_vec(&st)
        .ok()
        .and_then(|bytes| write_atomic_file(&state_path, &tmp, &bytes).ok())
        .is_some()
}

pub fn trigger_shader_motion(cfg: &SolarConfig, motion_mode: &str, duration_ms: u32) -> bool {
    if !is_loop_daemon_running() {
        return false;
    }
    let rt = solar_common::get_solar_runtime_dir();
    trigger_shader_motion_in(&rt, cfg, motion_mode, duration_ms)
}

/// Pushes live BlazeOS Light/Dark & accent updates directly into an active shader loop's
/// `swp_state.json` without restarting Quickshell or clobbering active pause/motion state.
pub fn sync_appearance_to_active_loop_in(rt: &Path, cfg: &SolarConfig) -> bool {
    let Ok(_state_lock) = acquire_apply_lock(&rt.join("swp_state.lock")) else {
        return false;
    };
    let state_path = rt.join("swp_state.json");
    let Ok(raw) = fs::read_to_string(&state_path) else {
        return false;
    };
    let Ok(mut st) = serde_json::from_str::<WallpaperRuntimeState>(&raw) else {
        return false;
    };
    if st.backend != "shader" {
        return false;
    }
    let app = cfg.effective_appearance();
    let is_dark = !app.preset.is_light();
    st.dark_mode = is_dark;
    st.accent_hex = resolve_active_accent_hex(cfg);
    if let Some(ref sp) = st.shader_path {
        if let Some(poster) = resolve_effective_poster_with_accent(
            Path::new(sp),
            is_dark,
            &cfg.solar_wallpaper.accent_override,
        ) {
            st.poster_path = poster.to_string_lossy().into_owned();
        }
    }
    let tmp = rt.join(format!("swp_state.json.tmp.{}", std::process::id()));
    serde_json::to_vec(&st)
        .ok()
        .and_then(|bytes| write_atomic_file(&state_path, &tmp, &bytes).ok())
        .is_some()
}

pub fn sync_appearance_to_active_loop(cfg: &SolarConfig) {
    if !is_loop_daemon_running() {
        return;
    }
    let rt = solar_common::get_solar_runtime_dir();
    let _ = sync_appearance_to_active_loop_in(&rt, cfg);
}

/// Spawns a detached `solar-shell solar-wallpaper warm-reverse <path>` worker to pre-build
/// the 60 FPS reverse transition pack in the background without blocking `apply` or `Super+L`.
pub fn spawn_detached_reverse_pack_warmup(asset_path: &Path) {
    if is_shader_path(asset_path) || !asset_path.is_file() {
        return;
    }
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("solar-shell"));
    let mut cmd = Command::new(exe);
    cmd.args(["solar-wallpaper", "warm-reverse"])
        .arg(asset_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
    }
    let _ = cmd.spawn();
}

/// Synchronously warms the cached Transition pack (including 60 FPS `reverse.webm`) for a
/// video asset under a nonblocking flock so concurrent warmups coalesce cleanly.
pub fn warm_reverse_pack_for_asset(asset_path: &Path) {
    if is_shader_path(asset_path) || !asset_path.is_file() {
        return;
    }
    let lock_path = solar_common::get_solar_runtime_dir().join("swp_warm_reverse.lock");
    let Ok(Some(_guard)) = try_acquire_nonblocking_lock(&lock_path) else {
        return;
    };
    let _ = prepare_video_pack_for_purpose(asset_path, true, PackPurpose::Transition);
}

/// Temporarily pauses or resumes an active `solarwallpaper-bg` surface during a
/// shell-switch transition so two decoders/shaders never contend for GPU bandwidth.
pub(crate) fn set_active_loop_transition_pause(paused: bool) -> bool {
    if !is_loop_daemon_running() {
        return false;
    }
    let rt = solar_common::get_solar_runtime_dir();
    let Ok(_state_lock) = acquire_apply_lock(&rt.join("swp_state.lock")) else {
        return false;
    };
    let state_path = rt.join("swp_state.json");
    let Ok(raw) = fs::read_to_string(&state_path) else {
        return false;
    };
    let Ok(mut st) = serde_json::from_str::<WallpaperRuntimeState>(&raw) else {
        return false;
    };
    if paused {
        if st.paused {
            return false;
        }
        st.paused = true;
        st.pause_reason = Some("shell_transition".to_string());
    } else if st.pause_reason.as_deref() == Some("shell_transition") {
        st.paused = false;
        st.pause_reason = None;
    } else {
        return false;
    }
    let tmp = rt.join(format!("swp_state.json.tmp.{}", std::process::id()));
    serde_json::to_vec(&st)
        .ok()
        .and_then(|bytes| write_atomic_file(&state_path, &tmp, &bytes).ok())
        .is_some()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedFrameRing {
    width: i32,
    height: i32,
    fps: u32,
    frames: Vec<String>,
    #[serde(default)]
    ready_path: String,
}

/// Checks whether Qt6 Multimedia QML module is installed on the system without
/// hard-depending on `qt6-qtmultimedia` at QML parse time.
pub fn has_qt6_multimedia_qml(qml_root_override: Option<&Path>) -> bool {
    if std::env::var("SOLAR_WP_FORCE_FALLBACK")
        .ok()
        .as_deref()
        == Some("1")
    {
        return false;
    }
    let root = qml_root_override.unwrap_or_else(|| Path::new("/usr/lib64/qt6/qml"));
    root.join("QtMultimedia/qmldir").is_file()
}

/// Classifies GPU decode capabilities under `<sys_root>/class/drm` and `<dri_root>/renderD*`.
/// Virtual/software adapters (`virtio_gpu`, `bochs-drm`, `qxl`, `simpledrm`, etc.) stay on
/// `SoftwareAdaptive` (720p @ 8 FPS) so VMs/non-VA-API hosts do not spike CPU decoding.
pub fn detect_gpu_decode_tier(sys_root: &Path, dri_root: &Path) -> GpuDecodeTier {
    let render_node = fs::read_dir(dri_root).ok().and_then(|rd| {
        let mut nodes: Vec<PathBuf> = rd
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                name.starts_with("renderD").then(|| e.path())
            })
            .collect();
        nodes.sort();
        nodes.into_iter().next()
    });

    let software_drivers = [
        "virtio_gpu",
        "virtio-pci",
        "bochs-drm",
        "qxl",
        "vkms",
        "vgem",
        "simpledrm",
        "efidrm",
        "vesadrm",
        "cirrus",
        "vmwgfx",
    ];

    let drm_dir = sys_root.join("class/drm");
    let mut detected_hw_driver: Option<String> = None;
    if let Ok(entries) = fs::read_dir(&drm_dir) {
        let mut cards: Vec<PathBuf> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                (name.starts_with("card") && !name.contains('-')).then(|| e.path())
            })
            .collect();
        cards.sort();
        for card in cards {
            let Ok(uevent) = fs::read_to_string(card.join("device/uevent")) else {
                continue;
            };
            for line in uevent.lines() {
                if let Some(driver) = line.strip_prefix("DRIVER=") {
                    let trimmed = driver.trim().to_ascii_lowercase();
                    if trimmed.is_empty() || software_drivers.contains(&trimmed.as_str()) {
                        continue;
                    }
                    if render_node.is_some()
                        || matches!(trimmed.as_str(), "amdgpu" | "i915" | "xe" | "nvidia" | "nouveau")
                    {
                        detected_hw_driver = Some(trimmed);
                        break;
                    }
                }
            }
            if detected_hw_driver.is_some() {
                break;
            }
        }
    }

    match detected_hw_driver {
        Some(driver) => GpuDecodeTier::HardwareGpu {
            driver,
            render_node,
        },
        None => GpuDecodeTier::SoftwareAdaptive,
    }
}

fn ensure_cached_frame_ring(
    pack: &SolarWallpaperPack,
    tier: &GpuDecodeTier,
) -> Result<CachedFrameRing> {
    let pack_dir = Path::new(&pack.forward_video)
        .parent()
        .context("Wallpaper pack missing parent directory")?;
    let (w, h, fps, quality, threads, max_secs, max_frames, try_hwaccel) = tier.spec();
    let ring_dir = pack_dir.join(format!("frames_{}x{}_{}fps", w, h, fps));
    let ready_path = ring_dir.join("ready.json");

    let ready_s = ready_path.to_string_lossy().into_owned();
    if let Ok(raw) = fs::read_to_string(&ready_path) {
        if let Ok(mut ring) = serde_json::from_str::<CachedFrameRing>(&raw) {
            if !ring.frames.is_empty() && ring.frames.iter().all(|f| Path::new(f).is_file()) {
                if ring.ready_path.is_empty() {
                    ring.ready_path = ready_s;
                }
                return Ok(ring);
            }
        }
    }

    fs::create_dir_all(&ring_dir)?;
    let vf = format!(
        "fps={},scale={}:{}:force_original_aspect_ratio=increase,crop={}:{}",
        fps, w, h, w, h
    );
    let out_pattern = ring_dir.join("frame_%04d.jpg").to_string_lossy().into_owned();
    let threads_s = threads.to_string();
    let max_secs_s = max_secs.to_string();
    let max_frames_s = max_frames.to_string();
    let quality_s = quality.to_string();

    let run_extract = |use_hwaccel: bool| -> std::io::Result<std::process::Output> {
        let mut cmd = Command::new("/usr/bin/ffmpeg");
        cmd.args(["-y", "-hide_banner", "-loglevel", "error"]);
        if use_hwaccel {
            cmd.args(["-hwaccel", "auto"]);
        }
        cmd.args([
            "-threads",
            &threads_s,
            "-t",
            &max_secs_s,
            "-i",
            &pack.forward_video,
            "-an",
            "-vf",
            &vf,
            "-frames:v",
            &max_frames_s,
            "-q:v",
            &quality_s,
            &out_pattern,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null());
        unsafe {
            cmd.pre_exec(|| {
                libc::nice(19);
                Ok(())
            });
        }
        cmd.output()
    };

    let ok = if try_hwaccel {
        matches!(run_extract(true), Ok(ref o) if o.status.success())
            || matches!(run_extract(false), Ok(ref o) if o.status.success())
    } else {
        matches!(run_extract(false), Ok(ref o) if o.status.success())
    };

    let mut frames: Vec<String> = fs::read_dir(&ring_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            (name.starts_with("frame_") && name.ends_with(".jpg") && p.is_file())
                .then(|| p.to_string_lossy().into_owned())
        })
        .collect();
    frames.sort();

    if !ok && frames.is_empty() {
        let fallback = ring_dir.join("frame_0001.jpg");
        fs::copy(&pack.first_frame, &fallback)?;
        frames.push(fallback.to_string_lossy().into_owned());
    } else if frames.is_empty() {
        let fallback = ring_dir.join("frame_0001.jpg");
        fs::copy(&pack.first_frame, &fallback)?;
        frames.push(fallback.to_string_lossy().into_owned());
    }

    let ready_s = ready_path.to_string_lossy().into_owned();
    let ring = CachedFrameRing {
        width: w,
        height: h,
        fps,
        frames,
        ready_path: ready_s,
    };
    let ready_tmp = ring_dir.join("ready.json.tmp");
    fs::write(&ready_tmp, serde_json::to_vec(&ring)?)?;
    fs::rename(&ready_tmp, &ready_path)?;
    Ok(ring)
}

fn window_covers_output(win: &Window, out_w: f64, out_h: f64) -> bool {
    if out_w <= 0.0 || out_h <= 0.0 {
        return false;
    }
    let cov_w = win.layout.tile_size.0.max(win.layout.window_size.0 as f64);
    let cov_h = win.layout.tile_size.1.max(win.layout.window_size.1 as f64);
    cov_w >= out_w * 0.94 && cov_h >= out_h * 0.90
}

/// Evaluates Niri IPC state to determine whether every visible monitor's backdrop is occluded,
/// GameZone is running on an active workspace, or all outputs are powered off.
pub fn evaluate_niri_occlusion(
    outputs: &HashMap<String, Output>,
    workspaces: &[Workspace],
    windows: &[Window],
    overview_open: bool,
) -> Option<WallpaperPauseReason> {
    if overview_open {
        return None;
    }

    let active_ws_ids: Vec<u64> = workspaces
        .iter()
        .filter(|ws| ws.is_active && ws.name.as_deref() != Some("background"))
        .map(|ws| ws.id)
        .collect();

    if windows.iter().any(|w| {
        w.app_id
            .as_deref()
            .is_some_and(|id| id.eq_ignore_ascii_case("solar-gamezone"))
            && w.workspace_id.is_some_and(|id| active_ws_ids.contains(&id))
    }) {
        return Some(WallpaperPauseReason::GameZoneActive);
    }

    if !outputs.is_empty()
        && outputs
            .values()
            .all(|o| o.current_mode.is_none() || o.logical.is_none())
    {
        return Some(WallpaperPauseReason::DpmsOff);
    }

    let active_outputs: Vec<&Output> = outputs.values().filter(|o| o.logical.is_some()).collect();
    if active_outputs.is_empty() {
        return None;
    }

    let all_outputs_occluded = active_outputs.iter().all(|out| {
        let Some(logical) = out.logical else {
            return false;
        };
        let out_w = logical.width as f64;
        let out_h = logical.height as f64;
        let active_ws_for_out: Vec<u64> = workspaces
            .iter()
            .filter(|ws| {
                ws.is_active
                    && ws.name.as_deref() != Some("background")
                    && ws.output.as_deref() == Some(out.name.as_str())
            })
            .map(|ws| ws.id)
            .collect();
        windows.iter().any(|w| {
            w.workspace_id
                .is_some_and(|wid| active_ws_for_out.contains(&wid))
                && window_covers_output(w, out_w, out_h)
        })
    });

    if all_outputs_occluded {
        Some(WallpaperPauseReason::WorkspaceOccluded)
    } else {
        None
    }
}

fn read_trimmed_lower(path: &Path) -> Option<String> {
    if path.is_symlink() || !path.is_file() {
        return None;
    }
    fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_ascii_lowercase())
}

/// Evaluates slow system pause signals under mockable `/sys`, `/run`, and `/proc` roots:
/// session lock (`LOCKED_HINT=1` or locker process), DRM connector DPMS != On, and
/// power-save profiles / critically low discharging battery.
pub fn evaluate_system_pause_signals(
    sys_root: &Path,
    run_root: &Path,
    proc_root: &Path,
    uid: u32,
) -> Option<WallpaperPauseReason> {
    let sessions_dir = run_root.join("systemd/sessions");
    if let Ok(rd) = fs::read_dir(&sessions_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_symlink() || !p.is_file() {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&p) else {
                continue;
            };
            let mut match_uid = false;
            let mut active = false;
            let mut locked = false;
            for line in raw.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    let val = v.trim();
                    match k.trim() {
                        "UID" => match_uid = val.parse::<u32>().ok() == Some(uid),
                        "ACTIVE" => active = matches!(val, "1" | "yes" | "true"),
                        "LOCKED_HINT" => locked = matches!(val, "1" | "yes" | "true"),
                        _ => {}
                    }
                }
            }
            if match_uid && active && locked {
                return Some(WallpaperPauseReason::ScreenLocked);
            }
        }
    }

    if let Ok(rd) = fs::read_dir(proc_root) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            let Ok(meta) = fs::metadata(entry.path()) else {
                continue;
            };
            if meta.uid() != uid {
                continue;
            }
            if let Some(comm) = read_trimmed_lower(&entry.path().join("comm")) {
                if matches!(comm.as_str(), "swaylock" | "gtklock" | "hyprlock" | "waylock") {
                    return Some(WallpaperPauseReason::ScreenLocked);
                }
                if (comm.contains("qs") || comm.contains("quickshell"))
                    && fs::read(entry.path().join("cmdline"))
                        .map(|bytes| String::from_utf8_lossy(&bytes).contains("blaze-lock"))
                        .unwrap_or(false)
                {
                    return Some(WallpaperPauseReason::ScreenLocked);
                }
            }
        }
    }

    let drm_dir = sys_root.join("class/drm");
    if let Ok(rd) = fs::read_dir(&drm_dir) {
        let mut connected_dpms = Vec::new();
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with("card") || !name.contains('-') {
                continue;
            }
            let conn = entry.path();
            let status = read_trimmed_lower(&conn.join("status"));
            let enabled = read_trimmed_lower(&conn.join("enabled"));
            if status.as_deref() == Some("connected") || enabled.as_deref() == Some("enabled") {
                if let Some(dpms) = read_trimmed_lower(&conn.join("dpms")) {
                    connected_dpms.push(dpms);
                }
            }
        }
        if !connected_dpms.is_empty() && connected_dpms.iter().all(|s| s != "on") {
            return Some(WallpaperPauseReason::DpmsOff);
        }
    }

    if read_trimmed_lower(&sys_root.join("firmware/acpi/platform_profile")).as_deref()
        == Some("low-power")
    {
        return Some(WallpaperPauseReason::PowerSave);
    }
    if read_trimmed_lower(&sys_root.join("devices/system/cpu/cpu0/cpufreq/energy_performance_preference"))
        .as_deref()
        == Some("power")
    {
        return Some(WallpaperPauseReason::PowerSave);
    }
    let power_dir = sys_root.join("class/power_supply");
    if let Ok(rd) = fs::read_dir(&power_dir) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with("BAT") {
                continue;
            }
            let bat = entry.path();
            if read_trimmed_lower(&bat.join("status")).as_deref() == Some("discharging") {
                if let Some(cap_s) = read_trimmed_lower(&bat.join("capacity")) {
                    if cap_s.parse::<u32>().ok().is_some_and(|c| c <= 20) {
                        return Some(WallpaperPauseReason::PowerSave);
                    }
                }
            }
        }
    }

    None
}

#[derive(Default)]
struct LoopControlState {
    niri_pause: Option<WallpaperPauseReason>,
    sys_pause: Option<WallpaperPauseReason>,
    should_stop: bool,
}

impl LoopControlState {
    fn effective_pause(&self) -> Option<WallpaperPauseReason> {
        self.sys_pause.or(self.niri_pause)
    }
}

pub fn apply_workspace_activated(
    workspaces: &mut [Workspace],
    activated_id: u64,
    focused: bool,
) {
    let target_output = workspaces
        .iter()
        .find(|w| w.id == activated_id)
        .and_then(|w| w.output.clone());
    for w in workspaces.iter_mut() {
        if w.id == activated_id {
            w.is_active = true;
            w.is_focused = focused;
        } else {
            if target_output.is_some() && w.output == target_output {
                w.is_active = false;
            }
            if focused {
                w.is_focused = false;
            }
        }
    }
}

fn query_niri_outputs_sync(sock_path: &Path) -> HashMap<String, Output> {
    let Ok(mut stream) = UnixStream::connect(sock_path) else {
        return HashMap::new();
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let Ok(mut req) = serde_json::to_vec(&Request::Outputs) else {
        return HashMap::new();
    };
    req.push(b'\n');
    if stream.write_all(&req).is_err() || stream.flush().is_err() {
        return HashMap::new();
    }
    let mut line = String::new();
    let mut reader = BufReader::new(stream);
    if reader.read_line(&mut line).is_err() {
        return HashMap::new();
    }
    match serde_json::from_str::<Reply>(line.trim()) {
        Ok(Ok(Response::Outputs(outputs))) => outputs,
        _ => HashMap::new(),
    }
}

fn evaluate_niri_pause_reason(
    pause_on_fullscreen: bool,
    outputs: &HashMap<String, Output>,
    workspaces: &[Workspace],
    windows: &[Window],
    overview_open: bool,
) -> Option<WallpaperPauseReason> {
    if !pause_on_fullscreen {
        return None;
    }
    if let Some(niri_reason) = evaluate_niri_occlusion(outputs, workspaces, windows, overview_open) {
        return Some(niri_reason);
    }
    if is_fullscreen_or_gamezone() {
        return Some(WallpaperPauseReason::FullscreenOrGame);
    }
    None
}

fn spawn_niri_occlusion_watcher(shared: Arc<(Mutex<LoopControlState>, Condvar)>) {
    std::thread::spawn(move || {
        let mut windows_map: BTreeMap<u64, Window> = BTreeMap::new();
        let mut workspaces: Vec<Workspace> = Vec::new();
        let mut overview_open = false;

        loop {
            if LOOP_TERM_REQUESTED.load(Ordering::Relaxed) {
                let (lock, cvar) = &*shared;
                if let Ok(mut st) = lock.lock() {
                    st.should_stop = true;
                    cvar.notify_all();
                }
                break;
            }
            let Ok(sock_path) = solar_niri::client::find_niri_socket() else {
                std::thread::sleep(Duration::from_secs(3));
                continue;
            };
            let Ok(mut stream) = UnixStream::connect(&sock_path) else {
                std::thread::sleep(Duration::from_secs(3));
                continue;
            };
            let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
            let Ok(mut req) = serde_json::to_vec(&Request::EventStream) else {
                std::thread::sleep(Duration::from_secs(3));
                continue;
            };
            req.push(b'\n');
            if stream.write_all(&req).is_err() || stream.flush().is_err() {
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }

            let mut outputs = query_niri_outputs_sync(&sock_path);
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 {
                let trimmed = line.trim();
                let parsed_event = if let Ok(ev) = serde_json::from_str::<Event>(trimmed) {
                    Some(ev)
                } else {
                    match serde_json::from_str::<Reply>(trimmed) {
                        Ok(Ok(Response::Handled)) => None,
                        _ => None,
                    }
                };
                line.clear();

                let Some(ev) = parsed_event else {
                    continue;
                };
                if LOOP_TERM_REQUESTED.load(Ordering::Relaxed) {
                    break;
                }

                let mut need_eval = false;
                let mut refresh_outputs = false;
                match ev {
                    Event::WindowsChanged { windows } => {
                        windows_map = windows.into_iter().map(|w| (w.id, w)).collect();
                        need_eval = true;
                    }
                    Event::WindowOpenedOrChanged { window } => {
                        if window.is_focused {
                            for w in windows_map.values_mut() {
                                w.is_focused = false;
                            }
                        }
                        windows_map.insert(window.id, window);
                        need_eval = true;
                    }
                    Event::WindowClosed { id } => {
                        windows_map.remove(&id);
                        need_eval = true;
                    }
                    Event::WindowFocusChanged { id } => {
                        for w in windows_map.values_mut() {
                            w.is_focused = Some(w.id) == id;
                        }
                        need_eval = true;
                    }
                    Event::WindowLayoutsChanged { changes } => {
                        for (id, layout) in changes {
                            if let Some(w) = windows_map.get_mut(&id) {
                                w.layout = layout;
                            }
                        }
                        need_eval = true;
                    }
                    Event::WorkspacesChanged { workspaces: ws } => {
                        workspaces = ws;
                        need_eval = true;
                        refresh_outputs = true;
                    }
                    Event::WorkspaceActivated { id, focused } => {
                        apply_workspace_activated(&mut workspaces, id, focused);
                        need_eval = true;
                    }
                    Event::OverviewOpenedOrClosed { is_open } => {
                        overview_open = is_open;
                        need_eval = true;
                    }
                    _ => {}
                }

                if need_eval {
                    if refresh_outputs {
                        outputs = query_niri_outputs_sync(&sock_path);
                    }
                    let cfg = SolarConfig::load().solar_wallpaper;
                    let win_vec: Vec<Window> = windows_map.values().cloned().collect();
                    let niri_reason = evaluate_niri_pause_reason(
                        cfg.pause_on_fullscreen,
                        &outputs,
                        &workspaces,
                        &win_vec,
                        overview_open,
                    );
                    let sys_reason = evaluate_system_pause_signals(
                        Path::new("/sys"),
                        Path::new("/run"),
                        Path::new("/proc"),
                        solar_common::current_uid(),
                    );
                    let stop_now = !daemon_mode_active(&cfg);
                    let (lock, cvar) = &*shared;
                    if let Ok(mut st) = lock.lock() {
                        let prev_effective = st.effective_pause();
                        st.niri_pause = niri_reason;
                        st.sys_pause = sys_reason;
                        if stop_now {
                            st.should_stop = true;
                        }
                        let new_effective = st.effective_pause();
                        if prev_effective != new_effective || (stop_now && st.should_stop) {
                            cvar.notify_all();
                        }
                    }
                }
            }
            if LOOP_TERM_REQUESTED.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

fn write_atomic_file(target: &Path, tmp: &Path, contents: &[u8]) -> Result<()> {
    fs::write(tmp, contents)?;
    fs::rename(tmp, target)?;
    Ok(())
}

/// Runs the continuous live video wallpaper daemon behind all desktop windows
/// via Quickshell `WlrLayer.Background` (`mask: Region {}`) using direct QtMultimedia
/// GPU playback when available or a one-shot cached frame ring with event-driven
/// 0%-CPU auto-pause on occlusion, lock, DPMS off, and power-save profiles.
pub fn run_loop_daemon() -> Result<()> {
    let rt = solar_common::get_solar_runtime_dir();
    fs::create_dir_all(&rt)?;
    let my_pid = std::process::id();
    {
        // Serialize overlapping loop-daemon startups so stop -> claim PID is atomic and never orphans Quickshell
        let _startup_guard = acquire_apply_lock(&rt.join("swp_daemon_start.lock"))?;
        stop_loop_daemon();
        LOOP_TERM_REQUESTED.store(false, Ordering::SeqCst);
        unsafe {
            libc::signal(
                libc::SIGTERM,
                handle_loop_termination_signal as *const () as usize,
            );
            libc::signal(
                libc::SIGINT,
                handle_loop_termination_signal as *const () as usize,
            );
        }
        fs::write(loop_daemon_pid_path(), format!("{my_pid}\n"))?;
    }

    // RAII guard ensures every early return or `?` error path after claiming the PID
    // tears down any spawned Quickshell child, closes the wake pipe, and removes runtime files
    // only if this daemon is still the recorded owner.
    let mut daemon_guard = LoopDaemonCleanupGuard {
        rt: rt.clone(),
        my_pid,
        qs_child: None,
    };

    if let Ok(raw_delay) = std::env::var("SOLAR_WP_START_DELAY_MS") {
        if let Ok(delay_ms) = raw_delay.trim().parse::<u64>() {
            let mut rem = delay_ms.min(5000);
            while rem > 0 && !LOOP_TERM_REQUESTED.load(Ordering::Relaxed) {
                let step = rem.min(100);
                std::thread::sleep(Duration::from_millis(step));
                rem -= step;
                if !daemon_mode_active(&SolarConfig::load().solar_wallpaper) {
                    return Ok(());
                }
            }
        }
    }

    if LOOP_TERM_REQUESTED.load(Ordering::Relaxed)
        || !daemon_mode_active(&SolarConfig::load().solar_wallpaper)
    {
        return Ok(());
    }

    let full_cfg = SolarConfig::load();
    let asset_path = PathBuf::from(&full_cfg.solar_wallpaper.video_path);
    let is_shader = is_shader_path(&asset_path);
    let shader_meta = is_shader.then(|| load_meta_for_asset(&asset_path)).flatten();

    let pack_opt: Option<SolarWallpaperPack> = if is_shader {
        None
    } else {
        Some(
            load_pack_for_purpose(
                &full_cfg.solar_wallpaper,
                &cache_root_dir(),
                PackPurpose::Loop,
            )
            .ok_or_else(|| anyhow::anyhow!("No prepared SolarWallpaper video pack found"))?,
        )
    };

    let tier = detect_gpu_decode_tier(Path::new("/sys"), Path::new("/dev/dri"));
    let (tier_w, tier_h, tier_fps, _, _, _, _, _) = tier.spec();
    let shader_software_mode = matches!(tier, GpuDecodeTier::SoftwareAdaptive);
    let mut use_qtmultimedia = !is_shader && has_qt6_multimedia_qml(None);
    let mut cached_ring: Option<CachedFrameRing> = if is_shader || use_qtmultimedia {
        None
    } else if let Some(ref pack) = pack_opt {
        Some(ensure_cached_frame_ring(pack, &tier)?)
    } else {
        None
    };

    let init_app = full_cfg.effective_appearance();
    let init_dark = !init_app.preset.is_light();
    let static_wall_fallback = crate::wallpaper::current_effective_wallpaper();
    let initial_poster = if is_shader {
        resolve_effective_poster_with_accent(
            &asset_path,
            init_dark,
            &full_cfg.solar_wallpaper.accent_override,
        )
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| {
            resolve_runtime_poster_for_shader(
                &asset_path,
                init_dark,
                Some(static_wall_fallback.as_str()),
            )
        })
    } else {
        resolve_effective_poster(&asset_path, init_dark)
            .map(|p| p.to_string_lossy().into_owned())
            .or_else(|| pack_opt.as_ref().map(|p| p.first_frame.clone()))
            .unwrap_or_default()
    };

    let ptr_path = loop_current_pointer_path();
    let ptr_tmp = rt.join("swp_current.txt.tmp");
    let ptr_marker = if initial_poster.is_empty() {
        asset_path.to_string_lossy().into_owned()
    } else {
        initial_poster.clone()
    };
    if let Err(e) = write_atomic_file(
        &ptr_path,
        &ptr_tmp,
        format!("active|{}\n", ptr_marker).as_bytes(),
    ) {
        tracing::warn!("Failed to write current wallpaper pointer {}: {e}", ptr_path.display());
    }

    let frame_ptr_path = loop_frame_pointer_path();
    let frame_ptr_tmp = rt.join(format!("swp_frame.txt.tmp.{}", my_pid));
    let fallback_marker = loop_backend_fallback_path();
    let _ = fs::remove_file(&fallback_marker);

    let frame_seq: u64 = 1;
    let initial_frame = cached_ring
        .as_ref()
        .and_then(|r| r.frames.first())
        .map(|s| s.as_str())
        .unwrap_or(&initial_poster);
    if !initial_frame.is_empty() {
        if let Err(e) = write_atomic_file(
            &frame_ptr_path,
            &frame_ptr_tmp,
            format!("{}|{}\n", frame_seq, initial_frame).as_bytes(),
        ) {
            tracing::warn!("Failed to write frame pointer {}: {e}", frame_ptr_path.display());
        }
    }

    let initial_cfg = full_cfg.solar_wallpaper.clone();
    let initial_niri = evaluate_niri_pause_reason(
        initial_cfg.pause_on_fullscreen,
        &HashMap::new(),
        &[],
        &[],
        false,
    );
    let initial_sys = evaluate_system_pause_signals(
        Path::new("/sys"),
        Path::new("/run"),
        Path::new("/proc"),
        solar_common::current_uid(),
    );
    let initial_pause = initial_sys.or(initial_niri);
    let shared = Arc::new((
        Mutex::new(LoopControlState {
            niri_pause: initial_niri,
            sys_pause: initial_sys,
            should_stop: false,
        }),
        Condvar::new(),
    ));

    let shader_speed = shader_meta.as_ref().map(|m| m.speed).unwrap_or(1.0);
    let shader_fps_hw = shader_meta
        .as_ref()
        .map(|m| m.effective_fps_hw())
        .unwrap_or(60);
    let shader_fps_sw = shader_meta
        .as_ref()
        .map(|m| m.effective_fps_sw())
        .unwrap_or(12);

    let is_shader_super_mode =
        is_shader && full_cfg.solar_wallpaper.mode == SolarWallpaperMode::Transition;
    let initial_motion_mode = if is_shader_super_mode {
        "super_forward"
    } else {
        "loop"
    };
    let initial_motion_nonce: u64 = if is_shader_super_mode { 1 } else { 0 };

    let write_state_snapshot = |backend: &str,
                                paused: bool,
                                reason: Option<WallpaperPauseReason>,
                                fps: u32,
                                w: i32,
                                h: i32,
                                ring_manifest_path: Option<String>| {
        let Ok(_state_lock) = acquire_apply_lock(&rt.join("swp_state.lock")) else {
            return;
        };
        let state_path = rt.join("swp_state.json");
        let existing = fs::read_to_string(&state_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<WallpaperRuntimeState>(&raw).ok());
        let live_cfg = SolarConfig::load();
        let live_app = live_cfg.effective_appearance();
        let live_dark = !live_app.preset.is_light();
        let live_poster = if is_shader {
            resolve_effective_poster_with_accent(
                &asset_path,
                live_dark,
                &live_cfg.solar_wallpaper.accent_override,
            )
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| initial_poster.clone())
        } else {
            initial_poster.clone()
        };
        let (motion_mode, motion_nonce, motion_duration_ms) = match existing {
            Some(prev) if prev.backend == backend => {
                (prev.motion_mode, prev.motion_nonce, prev.motion_duration_ms)
            }
            _ => (
                initial_motion_mode.to_string(),
                initial_motion_nonce,
                2500u32,
            ),
        };
        let st = WallpaperRuntimeState {
            backend: backend.to_string(),
            paused,
            pause_reason: reason.map(|r| r.as_str().to_string()),
            video_path: pack_opt
                .as_ref()
                .map(|p| p.forward_video.clone())
                .unwrap_or_default(),
            shader_path: is_shader.then(|| asset_path.to_string_lossy().into_owned()),
            poster_path: live_poster,
            fps,
            width: w,
            height: h,
            shader_speed,
            shader_software_mode,
            dark_mode: live_dark,
            accent_hex: resolve_active_accent_hex(&live_cfg),
            ring_manifest_path,
            motion_mode,
            motion_nonce,
            motion_duration_ms,
        };
        let state_tmp = rt.join(format!("swp_state.json.tmp.{}", std::process::id()));
        if let Ok(bytes) = serde_json::to_vec(&st) {
            if let Err(e) = write_atomic_file(&state_path, &state_tmp, &bytes) {
                tracing::warn!("Failed to write wallpaper runtime state: {e}");
            }
        }
    };

    let active_w = cached_ring.as_ref().map(|r| r.width).unwrap_or(tier_w);
    let active_h = cached_ring.as_ref().map(|r| r.height).unwrap_or(tier_h);
    let active_fps = if is_shader {
        if shader_software_mode {
            shader_fps_sw
        } else {
            shader_fps_hw
        }
    } else {
        cached_ring.as_ref().map(|r| r.fps).unwrap_or(tier_fps)
    };
    let active_ring_path = if is_shader || use_qtmultimedia {
        None
    } else {
        cached_ring
            .as_ref()
            .and_then(|r| (!r.ready_path.is_empty()).then(|| r.ready_path.clone()))
    };
    let init_backend = if is_shader {
        "shader"
    } else if use_qtmultimedia {
        "qtmultimedia"
    } else {
        "frame_ring"
    };
    write_state_snapshot(
        init_backend,
        initial_pause.is_some(),
        initial_pause,
        active_fps,
        active_w,
        active_h,
        active_ring_path,
    );

    if LOOP_TERM_REQUESTED.load(Ordering::Relaxed) {
        return Ok(());
    }

    // Spawn native Fedora 45 Quickshell WlrLayer.Background surface
    daemon_guard.qs_child = spawn_quickshell_bg_surface();
    if let Some(ref c) = daemon_guard.qs_child {
        let _ = fs::write(loop_bg_pid_path(), format!("{}\n", c.id()));
    }

    let mut pipe_fds = [-1i32; 2];
    if unsafe { libc::pipe(pipe_fds.as_mut_ptr()) } == 0 {
        unsafe {
            let flags = libc::fcntl(pipe_fds[1], libc::F_GETFL);
            if flags >= 0 {
                libc::fcntl(pipe_fds[1], libc::F_SETFL, flags | libc::O_NONBLOCK);
            }
        }
        LOOP_WAKE_PIPE_WR.store(pipe_fds[1], Ordering::SeqCst);
        let shared_wake = shared.clone();
        let read_fd = pipe_fds[0];
        std::thread::spawn(move || {
            let mut buf = [0u8; 16];
            loop {
                let n = unsafe {
                    libc::read(read_fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len())
                };
                if n <= 0 {
                    break;
                }
                let (lock, cvar) = &*shared_wake;
                if let Ok(mut st) = lock.lock() {
                    st.should_stop = true;
                    cvar.notify_all();
                }
            }
            unsafe {
                libc::close(read_fd);
            }
        });
    }

    spawn_niri_occlusion_watcher(shared.clone());

    let mut last_written_state: (bool, bool, Option<WallpaperPauseReason>) = (
        use_qtmultimedia,
        initial_pause.is_some(),
        initial_pause,
    );
    let mut last_slow_poll = Instant::now();

    loop {
        if LOOP_TERM_REQUESTED.load(Ordering::Relaxed) {
            break;
        }

        if !is_shader && use_qtmultimedia && fallback_marker.exists() {
            use_qtmultimedia = false;
            if cached_ring.is_none() {
                if let Some(ref pack) = pack_opt {
                    cached_ring = Some(ensure_cached_frame_ring(pack, &tier)?);
                }
            }
        }

        // Reap and auto-recover Quickshell surface if it exited unexpectedly (zero <defunct> zombies)
        let need_respawn = match daemon_guard.qs_child.as_mut() {
            Some(c) => matches!(c.try_wait(), Ok(Some(_))),
            None => true,
        };
        if need_respawn {
            daemon_guard.qs_child = spawn_quickshell_bg_surface();
            if let Some(ref c) = daemon_guard.qs_child {
                let _ = fs::write(loop_bg_pid_path(), format!("{}\n", c.id()));
            }
        }

        // Periodically re-check slow system signals (battery/profile/lock) without polling fast
        if last_slow_poll.elapsed() >= Duration::from_secs(10) {
            last_slow_poll = Instant::now();
            let cfg = SolarConfig::load().solar_wallpaper;
            if !daemon_mode_active(&cfg) {
                break;
            }
            let sys_reason = evaluate_system_pause_signals(
                Path::new("/sys"),
                Path::new("/run"),
                Path::new("/proc"),
                solar_common::current_uid(),
            );
            let (lock, _) = &*shared;
            if let Ok(mut st) = lock.lock() {
                st.sys_pause = sys_reason;
            }
        }

        let (paused, pause_reason, should_stop) = {
            let (lock, _) = &*shared;
            let guard = lock.lock().expect("loop control mutex poisoned");
            let reason = guard.effective_pause();
            (reason.is_some(), reason, guard.should_stop)
        };
        if should_stop || LOOP_TERM_REQUESTED.load(Ordering::Relaxed) {
            break;
        }

        let current_tuple = (use_qtmultimedia, paused, pause_reason);
        if current_tuple != last_written_state {
            let w = cached_ring.as_ref().map(|r| r.width).unwrap_or(tier_w);
            let h = cached_ring.as_ref().map(|r| r.height).unwrap_or(tier_h);
            let fps = if is_shader {
                if shader_software_mode {
                    shader_fps_sw
                } else {
                    shader_fps_hw
                }
            } else {
                cached_ring.as_ref().map(|r| r.fps).unwrap_or(tier_fps)
            };
            let ring_path = if is_shader || use_qtmultimedia {
                None
            } else {
                cached_ring
                    .as_ref()
                    .and_then(|r| (!r.ready_path.is_empty()).then(|| r.ready_path.clone()))
            };
            let cur_backend = if is_shader {
                "shader"
            } else if use_qtmultimedia {
                "qtmultimedia"
            } else {
                "frame_ring"
            };
            write_state_snapshot(
                cur_backend,
                paused,
                pause_reason,
                fps,
                w,
                h,
                ring_path,
            );
            last_written_state = current_tuple;
        }

        // QML drives both QtMultimedia playback and ready.json frame_ring locally on its own Timer,
        // so the Rust controller sleeps event-driven with zero filesystem churn.
        let wait_dur = if paused {
            Duration::from_secs(10)
        } else {
            Duration::from_secs(5)
        };

        let (lock, cvar) = &*shared;
        let guard = lock.lock().expect("loop control mutex poisoned");
        if !guard.should_stop && !LOOP_TERM_REQUESTED.load(Ordering::Relaxed) {
            let _ = cvar.wait_timeout(guard, wait_dur);
        }
    }

    drop(daemon_guard);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use niri_ipc::{LogicalOutput, Transform, WindowLayout};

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

    #[test]
    fn gpu_decode_tier_classifies_virtual_and_hardware_adapters() {
        let td = tempfile::tempdir().unwrap();
        let vm_sys = td.path().join("vm/sys");
        let vm_dri = td.path().join("vm/dri");
        fs::create_dir_all(vm_sys.join("class/drm/card0/device")).unwrap();
        fs::create_dir_all(&vm_dri).unwrap();
        fs::write(vm_sys.join("class/drm/card0/device/uevent"), "DRIVER=virtio_gpu\n").unwrap();
        assert_eq!(
            detect_gpu_decode_tier(&vm_sys, &vm_dri),
            GpuDecodeTier::SoftwareAdaptive
        );
        assert_eq!(
            detect_gpu_decode_tier(&vm_sys, &vm_dri).spec(),
            (1280, 720, 8, 5, 1, 16, 128, false)
        );

        let hw_sys = td.path().join("hw/sys");
        let hw_dri = td.path().join("hw/dri");
        fs::create_dir_all(hw_sys.join("class/drm/card0/device")).unwrap();
        fs::create_dir_all(&hw_dri).unwrap();
        fs::write(hw_sys.join("class/drm/card0/device/uevent"), "DRIVER=amdgpu\n").unwrap();
        fs::write(hw_dri.join("renderD128"), b"").unwrap();
        assert!(matches!(
            detect_gpu_decode_tier(&hw_sys, &hw_dri),
            GpuDecodeTier::HardwareGpu { ref driver, render_node: Some(_) } if driver == "amdgpu"
        ));
    }

    fn make_output(name: &str, active: bool) -> (String, Output) {
        (
            name.to_string(),
            Output {
                name: name.to_string(),
                make: "Test".into(),
                model: "Monitor".into(),
                serial: None,
                physical_size: None,
                modes: vec![],
                current_mode: active.then_some(0),
                is_custom_mode: false,
                vrr_supported: false,
                vrr_enabled: false,
                logical: active.then_some(LogicalOutput {
                    x: 0,
                    y: 0,
                    width: 1920,
                    height: 1080,
                    scale: 1.0,
                    transform: Transform::Normal,
                }),
            },
        )
    }

    fn make_window(id: u64, ws_id: u64, app_id: &str, tile_w: f64, tile_h: f64) -> Window {
        Window {
            id,
            title: Some(app_id.into()),
            app_id: Some(app_id.into()),
            pid: Some(1000 + id as i32),
            workspace_id: Some(ws_id),
            is_focused: true,
            is_floating: false,
            is_urgent: false,
            layout: WindowLayout {
                pos_in_scrolling_layout: None,
                tile_size: (tile_w, tile_h),
                window_size: (tile_w as i32, tile_h as i32),
                tile_pos_in_workspace_view: Some((0.0, 0.0)),
                window_offset_in_tile: (0.0, 0.0),
            },
            focus_timestamp: None,
        }
    }

    #[test]
    fn niri_occlusion_pauses_only_when_all_active_outputs_covered() {
        let outputs: HashMap<String, Output> = [make_output("DP-1", true)].into_iter().collect();
        let workspaces = vec![Workspace {
            id: 1,
            idx: 1,
            name: Some("1".into()),
            output: Some("DP-1".into()),
            is_urgent: false,
            is_active: true,
            is_focused: true,
            active_window_id: Some(10),
        }];

        // Empty workspace keeps animation running.
        assert_eq!(evaluate_niri_occlusion(&outputs, &workspaces, &[], false), None);

        // Half-screen tiled window leaves wallpaper visible.
        let half = vec![make_window(10, 1, "kitty", 960.0, 1036.0)];
        assert_eq!(evaluate_niri_occlusion(&outputs, &workspaces, &half, false), None);

        // Maximized window covering >= 94% W and >= 90% H pauses backdrop.
        let full = vec![make_window(10, 1, "firefox", 1920.0, 1036.0)];
        assert_eq!(
            evaluate_niri_occlusion(&outputs, &workspaces, &full, false),
            Some(WallpaperPauseReason::WorkspaceOccluded)
        );

        // Overview keeps backdrop visible.
        assert_eq!(evaluate_niri_occlusion(&outputs, &workspaces, &full, true), None);

        // GameZone pauses immediately even if smaller.
        let gz = vec![make_window(11, 1, "solar-gamezone", 1200.0, 720.0)];
        assert_eq!(
            evaluate_niri_occlusion(&outputs, &workspaces, &gz, false),
            Some(WallpaperPauseReason::GameZoneActive)
        );

        // DPMS off on all outputs pauses.
        let dpms_off: HashMap<String, Output> = [make_output("DP-1", false)].into_iter().collect();
        assert_eq!(
            evaluate_niri_occlusion(&dpms_off, &workspaces, &[], false),
            Some(WallpaperPauseReason::DpmsOff)
        );
    }

    #[test]
    fn system_pause_signals_detect_powersave_lock_and_dpms() {
        let td = tempfile::tempdir().unwrap();
        let sys = td.path().join("sys");
        let run = td.path().join("run");
        let proc_root = td.path().join("proc");
        fs::create_dir_all(sys.join("firmware/acpi")).unwrap();
        fs::create_dir_all(run.join("systemd/sessions")).unwrap();
        fs::create_dir_all(&proc_root).unwrap();

        assert_eq!(evaluate_system_pause_signals(&sys, &run, &proc_root, 1000), None);

        fs::write(sys.join("firmware/acpi/platform_profile"), "low-power\n").unwrap();
        assert_eq!(
            evaluate_system_pause_signals(&sys, &run, &proc_root, 1000),
            Some(WallpaperPauseReason::PowerSave)
        );

        fs::write(sys.join("firmware/acpi/platform_profile"), "balanced\n").unwrap();
        fs::write(
            run.join("systemd/sessions/1"),
            "UID=1000\nACTIVE=1\nLOCKED_HINT=1\n",
        )
        .unwrap();
        assert_eq!(
            evaluate_system_pause_signals(&sys, &run, &proc_root, 1000),
            Some(WallpaperPauseReason::ScreenLocked)
        );
    }

    #[test]
    fn workspace_activation_deactivates_sibling_workspaces_and_unpauses_on_empty_workspace() {
        let outputs: HashMap<String, Output> = [
            make_output("DP-1", true),
            make_output("DP-2", true),
        ]
        .into_iter()
        .collect();
        let mut workspaces = vec![
            Workspace {
                id: 1,
                idx: 1,
                name: Some("1".into()),
                output: Some("DP-1".into()),
                is_urgent: false,
                is_active: true,
                is_focused: true,
                active_window_id: Some(10),
            },
            Workspace {
                id: 2,
                idx: 2,
                name: Some("2".into()),
                output: Some("DP-1".into()),
                is_urgent: false,
                is_active: false,
                is_focused: false,
                active_window_id: None,
            },
            Workspace {
                id: 3,
                idx: 1,
                name: Some("1".into()),
                output: Some("DP-2".into()),
                is_urgent: false,
                is_active: true,
                is_focused: false,
                active_window_id: Some(20),
            },
        ];
        let windows = vec![
            make_window(10, 1, "firefox", 1920.0, 1036.0),
            make_window(20, 3, "kitty", 1920.0, 1036.0),
        ];

        assert_eq!(
            evaluate_niri_occlusion(&outputs, &workspaces, &windows, false),
            Some(WallpaperPauseReason::WorkspaceOccluded)
        );

        // Switching DP-1 to empty workspace 2 deactivates workspace 1 while keeping DP-2 workspace 3 active.
        apply_workspace_activated(&mut workspaces, 2, true);
        assert!(!workspaces[0].is_active);
        assert!(workspaces[1].is_active);
        assert!(workspaces[2].is_active);
        assert_eq!(
            evaluate_niri_occlusion(&outputs, &workspaces, &windows, false),
            None
        );

        // Decoupled LoopControlState preserves niri occlusion after sys unlock clears sys_pause.
        let mut st = LoopControlState {
            niri_pause: Some(WallpaperPauseReason::WorkspaceOccluded),
            sys_pause: Some(WallpaperPauseReason::ScreenLocked),
            should_stop: false,
        };
        assert_eq!(st.effective_pause(), Some(WallpaperPauseReason::ScreenLocked));
        st.sys_pause = None;
        assert_eq!(st.effective_pause(), Some(WallpaperPauseReason::WorkspaceOccluded));
    }

    #[test]
    fn cleanup_loop_daemon_preserves_newer_owner_pid_and_state() {
        let td = tempfile::tempdir().unwrap();
        let rt = td.path();
        fs::write(rt.join("solarwallpaper-loop.pid"), "22222\n").unwrap();
        fs::write(rt.join("solarwallpaper-qs.pid"), "22223\n").unwrap();
        fs::write(rt.join("swp_current.txt"), "active|/tmp/frame.jpg\n").unwrap();
        fs::write(rt.join("swp_state.json"), "{}\n").unwrap();

        // Dying old PID 11111 must not delete files owned by replacement PID 22222.
        assert!(!cleanup_loop_daemon_if_owner(rt, 11111, Some(11112)));
        assert!(rt.join("solarwallpaper-loop.pid").is_file());
        assert!(rt.join("solarwallpaper-qs.pid").is_file());
        assert!(rt.join("swp_current.txt").is_file());

        // Matching owner PID 22222 cleans up cleanly.
        assert!(cleanup_loop_daemon_if_owner(rt, 22222, Some(22223)));
        assert!(!rt.join("solarwallpaper-loop.pid").exists());
        assert!(!rt.join("solarwallpaper-qs.pid").exists());
        assert!(!rt.join("swp_current.txt").exists());
        assert!(!rt.join("swp_state.json").exists());
    }

    #[test]
    fn hardware_tier_spec_and_runtime_state_include_crisp_1080p_and_ring_manifest() {
        let gpu = GpuDecodeTier::HardwareGpu {
            driver: "nvidia".into(),
            render_node: Some(PathBuf::from("/dev/dri/renderD129")),
        };
        assert_eq!(gpu.spec(), (1920, 1080, 24, 2, 2, 16, 360, true));

        let st = WallpaperRuntimeState {
            backend: "frame_ring".into(),
            paused: false,
            pause_reason: None,
            video_path: "/tmp/forward.webm".into(),
            shader_path: None,
            poster_path: "/tmp/first.jpg".into(),
            fps: 24,
            width: 1920,
            height: 1080,
            shader_speed: 1.0,
            shader_software_mode: false,
            dark_mode: true,
            accent_hex: "#38bdf8".into(),
            ring_manifest_path: Some("/tmp/frames_1920x1080_24fps/ready.json".into()),
            motion_mode: "loop".into(),
            motion_nonce: 0,
            motion_duration_ms: 2500,
        };
        let json = serde_json::to_string(&st).unwrap();
        let parsed: WallpaperRuntimeState = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, st);
    }

    #[test]
    fn loop_mode_pack_loader_accepts_lazy_pack_without_reverse_video() {
        let td = tempfile::tempdir().unwrap();
        let pack_dir = td.path().join("pack");
        fs::create_dir_all(&pack_dir).unwrap();
        let fwd = pack_dir.join("forward.webm");
        let first = pack_dir.join("frame_first.jpg");
        fs::write(&fwd, b"webm").unwrap();
        fs::write(&first, b"jpg").unwrap();

        let pack = SolarWallpaperPack {
            source_video: "/nonexistent/source.webm".into(),
            forward_video: fwd.to_string_lossy().into_owned(),
            reverse_video: String::new(),
            first_frame: first.to_string_lossy().into_owned(),
            last_frame: first.to_string_lossy().into_owned(),
        };
        fs::write(
            pack_dir.join("manifest.json"),
            serde_json::to_string_pretty(&pack).unwrap(),
        )
        .unwrap();

        let loop_cfg = SolarWallpaperConfig {
            mode: SolarWallpaperMode::Loop,
            video_path: "/nonexistent/source.webm".into(),
            cache_dir: pack_dir.to_string_lossy().into_owned(),
            pause_on_fullscreen: true,
            sync_sddm_first_frame: false,
            accent_override: String::new(),
        };
        assert!(load_active_pack_from_cfg(&loop_cfg, td.path()).is_some());

        let trans_cfg = SolarWallpaperConfig {
            mode: SolarWallpaperMode::Transition,
            ..loop_cfg
        };
        assert!(load_active_pack_from_cfg(&trans_cfg, td.path()).is_none());
    }

    #[test]
    fn apply_lock_creates_lock_file_and_acquires_exclusive_flock() {
        let td = tempfile::tempdir().unwrap();
        let lock_path = td.path().join("nested/swp_apply.lock");
        let guard = acquire_apply_lock(&lock_path).unwrap();
        assert!(lock_path.is_file());
        drop(guard);
        let guard2 = acquire_apply_lock(&lock_path).unwrap();
        drop(guard2);
    }

    #[test]
    fn shader_path_detection_accepts_frag_qsb_and_rejects_raw_frag() {
        let td = tempfile::tempdir().unwrap();
        let qsb = td.path().join("prism_squircle.frag.qsb");
        let raw_frag = td.path().join("prism_squircle.frag");
        let clip = td.path().join("kinetic_bloom.webm");
        fs::write(&qsb, b"qsb").unwrap();
        fs::write(&raw_frag, b"#version 440").unwrap();
        fs::write(&clip, b"webm").unwrap();

        assert!(is_shader_path(&qsb));
        assert!(!is_shader_path(&raw_frag));
        assert!(!is_shader_path(&clip));
        assert!(is_supported_wallpaper_asset(&qsb));
        assert!(is_supported_wallpaper_asset(&clip));
        assert!(!is_supported_wallpaper_asset(&raw_frag));
    }

    #[test]
    fn discover_solarwallpapers_loads_meta_json_skips_corrupt_and_traversal_and_keeps_legacy_webm() {
        let td = tempfile::tempdir().unwrap();
        let parent = td.path();
        let dir = parent.join("wallpapers");
        fs::create_dir_all(&dir).unwrap();

        // Create REAL outside target files in parent so traversal/symlink checks are genuinely exercised!
        let outside_qsb = parent.join("outside.frag.qsb");
        let outside_thumb = parent.join("victim.thumb.jpg");
        fs::write(&outside_qsb, b"secret-qsb").unwrap();
        fs::write(&outside_thumb, b"secret-thumb").unwrap();

        // Valid shader pack via .meta.json
        fs::write(dir.join("prism_squircle.frag.qsb"), b"qsb").unwrap();
        fs::write(dir.join("prism_squircle.poster.jpg"), b"jpg").unwrap();
        fs::write(dir.join("prism_squircle.thumb.jpg"), b"thumb").unwrap();
        fs::write(
            dir.join("prism_squircle.meta.json"),
            r#"{
                "id": "prism_squircle",
                "kind": "shader",
                "title_tr": "Prizma Squircle",
                "title_en": "Prism Squircle",
                "entry": "prism_squircle.frag.qsb",
                "poster": "prism_squircle.poster.jpg",
                "thumb": "prism_squircle.thumb.jpg",
                "supports_transition": false,
                "theme_adaptive": true,
                "fps_hw": 60,
                "fps_sw": 12,
                "sort_order": 10
            }"#,
        )
        .unwrap();

        // Corrupt JSON must be skipped gracefully
        fs::write(dir.join("broken.meta.json"), "{not-json").unwrap();

        // Path traversal entry pointing to a REAL parent file must be rejected
        fs::write(
            dir.join("evil_entry.meta.json"),
            r#"{
                "id": "evil_entry",
                "kind": "shader",
                "title_tr": "Evil",
                "title_en": "Evil",
                "entry": "../outside.frag.qsb"
            }"#,
        )
        .unwrap();

        // Traversal inside meta.id with thumb: null must be rejected (cannot reach ../victim.thumb.jpg)
        fs::write(dir.join("sneaky.frag.qsb"), b"qsb").unwrap();
        fs::write(
            dir.join("evil_id.meta.json"),
            r#"{
                "id": "../victim",
                "kind": "shader",
                "title_tr": "Evil ID",
                "title_en": "Evil ID",
                "entry": "sneaky.frag.qsb"
            }"#,
        )
        .unwrap();

        // Symlink inside dir pointing outside dir must be rejected
        std::os::unix::fs::symlink(&outside_qsb, dir.join("symlink_escape.frag.qsb")).unwrap();
        fs::write(
            dir.join("evil_symlink.meta.json"),
            r#"{
                "id": "evil_symlink",
                "kind": "shader",
                "title_tr": "Evil Symlink",
                "title_en": "Evil Symlink",
                "entry": "symlink_escape.frag.qsb"
            }"#,
        )
        .unwrap();

        // Legacy built-in webm without .meta.json must still appear
        fs::write(dir.join("solar_eclipse.webm"), b"webm").unwrap();
        fs::write(dir.join("solar_eclipse.thumb.jpg"), b"thumb").unwrap();

        let items = discover_solarwallpapers_in(&[dir]);
        assert_eq!(items.len(), 2, "unexpected items: {:?}", items);
        assert_eq!(items[0].id, "prism_squircle");
        assert_eq!(items[0].kind, SolarWallpaperKind::Shader);
        assert!(!items[0].supports_transition);
        assert!(items[0].theme_adaptive);
        assert_eq!(items[0].fps_hw, 60);
        assert_eq!(items[1].id, "solar_eclipse");
        assert_eq!(items[1].kind, SolarWallpaperKind::Video);
        assert!(items[1].supports_transition);
    }

    #[test]
    fn resolve_effective_poster_selects_dark_light_or_sibling_and_none_for_standalone() {
        let td = tempfile::tempdir().unwrap();
        let dir = td.path();

        let qsb = dir.join("prism_squircle.frag.qsb");
        let p_light = dir.join("prism_squircle.poster.jpg");
        let p_dark = dir.join("prism_squircle.poster_dark.jpg");
        fs::write(&qsb, b"qsb").unwrap();
        fs::write(&p_light, b"light").unwrap();
        fs::write(&p_dark, b"dark").unwrap();
        fs::write(
            dir.join("prism_squircle.meta.json"),
            r#"{
                "id": "prism_squircle",
                "kind": "shader",
                "title_tr": "Prizma Squircle",
                "title_en": "Prism Squircle",
                "entry": "prism_squircle.frag.qsb",
                "poster": "prism_squircle.poster.jpg",
                "poster_dark": "prism_squircle.poster_dark.jpg",
                "poster_light": "prism_squircle.poster.jpg"
            }"#,
        )
        .unwrap();

        assert_eq!(resolve_effective_poster(&qsb, true), Some(p_dark));
        assert_eq!(resolve_effective_poster(&qsb, false), Some(p_light));

        // Sibling poster without .meta.json
        let sib_qsb = dir.join("custom_wave.frag.qsb");
        let sib_poster = dir.join("custom_wave.poster.png");
        fs::write(&sib_qsb, b"qsb").unwrap();
        fs::write(&sib_poster, b"png").unwrap();
        assert_eq!(resolve_effective_poster(&sib_qsb, true), Some(sib_poster));

        // Standalone custom .frag.qsb with no poster returns None
        let lone_qsb = dir.join("lone.frag.qsb");
        fs::write(&lone_qsb, b"qsb").unwrap();
        assert_eq!(resolve_effective_poster(&lone_qsb, true), None);
    }

    #[test]
    fn pack_cache_key_separates_loop_and_transition_and_resolves_transition_video() {
        let td = tempfile::tempdir().unwrap();
        let dir = td.path();
        let loop_clip = dir.join("kinetic_bloom.webm");
        let trans_clip = dir.join("kinetic_bloom_transition.webm");
        fs::write(&loop_clip, b"loop-data").unwrap();
        fs::write(&trans_clip, b"trans-data").unwrap();
        fs::write(
            dir.join("kinetic_bloom.meta.json"),
            r#"{
                "id": "kinetic_bloom",
                "kind": "video",
                "title_tr": "Kinetik Yaprak",
                "title_en": "Kinetic Bloom",
                "entry": "kinetic_bloom.webm",
                "transition_video": "kinetic_bloom_transition.webm",
                "supports_transition": true,
                "fps_hw": 60,
                "fps_sw": 12
            }"#,
        )
        .unwrap();

        assert_eq!(
            resolve_source_video_for_purpose(&loop_clip, PackPurpose::Loop),
            loop_clip
        );
        assert_eq!(
            resolve_source_video_for_purpose(&loop_clip, PackPurpose::Transition),
            trans_clip
        );
        assert_ne!(
            pack_cache_key_for_purpose(&loop_clip, PackPurpose::Loop),
            pack_cache_key_for_purpose(&loop_clip, PackPurpose::Transition)
        );
    }

    #[test]
    fn shader_runtime_state_roundtrips_and_appearance_sync_preserves_pause_state() {
        let td = tempfile::tempdir().unwrap();
        let rt = td.path();
        let shader = td.path().join("prism_squircle.frag.qsb");
        let p_light = td.path().join("prism_squircle.poster.jpg");
        let p_dark = td.path().join("prism_squircle.poster_dark.jpg");
        fs::write(&shader, b"qsb").unwrap();
        fs::write(&p_light, b"light").unwrap();
        fs::write(&p_dark, b"dark").unwrap();
        fs::write(
            td.path().join("prism_squircle.meta.json"),
            r#"{
                "id": "prism_squircle",
                "kind": "shader",
                "title_tr": "Prizma Squircle",
                "title_en": "Prism Squircle",
                "entry": "prism_squircle.frag.qsb",
                "poster": "prism_squircle.poster.jpg",
                "poster_dark": "prism_squircle.poster_dark.jpg",
                "poster_light": "prism_squircle.poster.jpg",
                "theme_adaptive": true
            }"#,
        )
        .unwrap();

        let init = WallpaperRuntimeState {
            backend: "shader".into(),
            paused: true,
            pause_reason: Some("workspace_occluded".into()),
            video_path: String::new(),
            shader_path: Some(shader.to_string_lossy().into_owned()),
            poster_path: p_dark.to_string_lossy().into_owned(),
            fps: 60,
            width: 1920,
            height: 1080,
            shader_speed: 1.0,
            shader_software_mode: false,
            dark_mode: true,
            accent_hex: "#38bdf8".into(),
            ring_manifest_path: None,
            motion_mode: "loop".into(),
            motion_nonce: 0,
            motion_duration_ms: 2500,
        };
        fs::write(
            rt.join("swp_state.json"),
            serde_json::to_vec(&init).unwrap(),
        )
        .unwrap();

        let mut light_cfg = SolarConfig::default();
        let mut app = light_cfg.effective_appearance();
        app.preset = solar_common::BlazeThemePreset::PorcelainLight;
        app.accent_hex = "#10b981".into();
        light_cfg.set_appearance(app);

        assert!(sync_appearance_to_active_loop_in(rt, &light_cfg));
        let updated: WallpaperRuntimeState =
            serde_json::from_str(&fs::read_to_string(rt.join("swp_state.json")).unwrap()).unwrap();
        assert!(!updated.dark_mode);
        assert_eq!(updated.accent_hex, "#10b981");
        assert_eq!(updated.poster_path, p_light.to_string_lossy());
        assert!(updated.paused, "paused state must be preserved across theme toggle");
        assert_eq!(updated.pause_reason.as_deref(), Some("workspace_occluded"));
    }

    #[test]
    fn shader_assets_support_transition_and_loop_modes() {
        assert_eq!(
            effective_mode_for_asset(SolarWallpaperMode::Transition, SolarWallpaperKind::Shader),
            SolarWallpaperMode::Transition
        );
        assert_eq!(
            effective_mode_for_asset(SolarWallpaperMode::Loop, SolarWallpaperKind::Shader),
            SolarWallpaperMode::Loop
        );
        assert_eq!(
            effective_mode_for_asset(SolarWallpaperMode::Static, SolarWallpaperKind::Shader),
            SolarWallpaperMode::Static
        );
        assert_eq!(
            effective_mode_for_asset(SolarWallpaperMode::Transition, SolarWallpaperKind::Video),
            SolarWallpaperMode::Transition
        );
    }

    #[test]
    fn chained_login_transition_triggers_in_loop_mode_only_when_transition_video_exists_and_not_yet_played() {
        let td = tempfile::tempdir().unwrap();
        let dir = td.path();
        let loop_clip = dir.join("kinetic_bloom.webm");
        let trans_clip = dir.join("kinetic_bloom_transition.webm");
        let plain_clip = dir.join("solar_eclipse.webm");
        let shader = dir.join("silk_wave.frag.qsb");
        fs::write(&loop_clip, b"loop").unwrap();
        fs::write(&trans_clip, b"trans").unwrap();
        fs::write(&plain_clip, b"plain").unwrap();
        fs::write(&shader, b"qsb").unwrap();
        fs::write(
            dir.join("kinetic_bloom.meta.json"),
            r#"{
                "id": "kinetic_bloom",
                "kind": "video",
                "title_tr": "Kinetik Yaprak",
                "title_en": "Kinetic Bloom",
                "entry": "kinetic_bloom.webm",
                "transition_video": "kinetic_bloom_transition.webm"
            }"#,
        )
        .unwrap();

        let chained_cfg = SolarWallpaperConfig {
            mode: SolarWallpaperMode::Loop,
            video_path: loop_clip.to_string_lossy().into_owned(),
            ..SolarWallpaperConfig::default()
        };
        assert!(should_chain_login_transition(&chained_cfg, false));
        assert!(!should_chain_login_transition(&chained_cfg, true));

        let plain_cfg = SolarWallpaperConfig {
            mode: SolarWallpaperMode::Loop,
            video_path: plain_clip.to_string_lossy().into_owned(),
            ..SolarWallpaperConfig::default()
        };
        assert!(!should_chain_login_transition(&plain_cfg, false));

        let shader_cfg = SolarWallpaperConfig {
            mode: SolarWallpaperMode::Loop,
            video_path: shader.to_string_lossy().into_owned(),
            ..SolarWallpaperConfig::default()
        };
        assert!(!should_chain_login_transition(&shader_cfg, false));
    }

    #[test]
    fn standalone_shader_without_poster_rejects_sddm_sync_cleanly() {
        let td = tempfile::tempdir().unwrap();
        let dir = td.path();
        let lone_qsb = dir.join("lone.frag.qsb");
        fs::write(&lone_qsb, b"qsb").unwrap();

        let mut cfg = SolarConfig::default();
        cfg.solar_wallpaper.mode = SolarWallpaperMode::Loop;
        cfg.solar_wallpaper.video_path = lone_qsb.to_string_lossy().into_owned();
        assert!(resolve_sddm_frame_path_for_cfg(&cfg, dir).is_err());

        // Shader with poster resolves cleanly
        let poster = dir.join("lone.poster.jpg");
        fs::write(&poster, b"jpg").unwrap();
        assert_eq!(
            resolve_sddm_frame_path_for_cfg(&cfg, dir).unwrap(),
            poster
        );
    }

    #[test]
    fn wallpaper_ui_capabilities_disable_transition_for_shaders_and_sddm_when_poster_missing() {
        let td = tempfile::tempdir().unwrap();
        let dir = td.path();

        let shader_with_poster = dir.join("prism_squircle.frag.qsb");
        fs::write(&shader_with_poster, b"qsb").unwrap();
        fs::write(dir.join("prism_squircle.poster.jpg"), b"jpg").unwrap();
        fs::write(
            dir.join("prism_squircle.meta.json"),
            r#"{
                "id": "prism_squircle",
                "kind": "shader",
                "title_tr": "Prizma Squircle",
                "title_en": "Prism Squircle",
                "entry": "prism_squircle.frag.qsb",
                "poster": "prism_squircle.poster.jpg",
                "fps_hw": 60
            }"#,
        )
        .unwrap();

        let cap_shader = ui_capabilities_for_asset(&shader_with_poster, true);
        assert_eq!(cap_shader.kind, SolarWallpaperKind::Shader);
        assert!(cap_shader.supports_transition);
        assert!(cap_shader.can_sync_sddm);
        assert!(cap_shader.badge_en.contains("GPU Shader"));
        assert!(cap_shader.badge_en.contains("60 FPS"));

        let lone_shader = dir.join("lone.frag.qsb");
        fs::write(&lone_shader, b"qsb").unwrap();
        let cap_lone = ui_capabilities_for_asset(&lone_shader, true);
        assert_eq!(cap_lone.kind, SolarWallpaperKind::Shader);
        assert!(cap_lone.supports_transition);
        assert!(!cap_lone.can_sync_sddm);

        let video = dir.join("kinetic_bloom.webm");
        fs::write(&video, b"webm").unwrap();
        fs::write(
            dir.join("kinetic_bloom.meta.json"),
            r#"{
                "id": "kinetic_bloom",
                "kind": "video",
                "title_tr": "Kinetik Yaprak",
                "title_en": "Kinetic Bloom",
                "entry": "kinetic_bloom.webm",
                "supports_transition": true,
                "fps_hw": 60
            }"#,
        )
        .unwrap();
        let cap_vid = ui_capabilities_for_asset(&video, true);
        assert_eq!(cap_vid.kind, SolarWallpaperKind::Video);
        assert!(cap_vid.supports_transition);
        assert!(cap_vid.can_sync_sddm);
        assert!(cap_vid.badge_en.contains("60 FPS"));
    }

    #[test]
    fn transition_lock_prevents_overlapping_previews_and_releases_cleanly() {
        let td = tempfile::tempdir().unwrap();
        let lock_path = td.path().join("swp_transition.lock");
        let first = try_acquire_nonblocking_lock(&lock_path).unwrap();
        assert!(first.is_some(), "first transition preview must acquire lock");
        let second = try_acquire_nonblocking_lock(&lock_path).unwrap();
        assert!(
            second.is_none(),
            "rapid overlapping transition preview must be rejected while first holds lock"
        );
        drop(first);
        let third = try_acquire_nonblocking_lock(&lock_path).unwrap();
        assert!(
            third.is_some(),
            "transition lock must be reacquirable once previous run drops it"
        );
    }

    #[test]
    fn standalone_shader_runtime_poster_falls_back_to_static_wallpaper_while_sddm_stays_disabled() {
        let td = tempfile::tempdir().unwrap();
        let lone_qsb = td.path().join("lone.frag.qsb");
        let static_wall = td.path().join("desktop.jpg");
        fs::write(&lone_qsb, b"qsb").unwrap();
        fs::write(&static_wall, b"jpg").unwrap();

        // Explicit poster remains None (keeps SDDM sync disabled in UI & CLI)
        assert_eq!(resolve_effective_poster(&lone_qsb, true), None);

        // Runtime poster fallback preserves the user's current static wallpaper so QML never blanks to #050810
        let fallback = resolve_runtime_poster_for_shader(
            &lone_qsb,
            true,
            Some(static_wall.to_string_lossy().as_ref()),
        );
        assert_eq!(fallback, static_wall.to_string_lossy());
    }

    #[test]
    fn sddm_sync_uses_forward_only_transition_pack_without_requiring_reverse_clip() {
        let td = tempfile::tempdir().unwrap();
        let pack_dir = td.path().join("trans_pack");
        fs::create_dir_all(&pack_dir).unwrap();
        let fwd = pack_dir.join("forward.webm");
        let first = pack_dir.join("frame_first.jpg");
        fs::write(&fwd, b"webm").unwrap();
        fs::write(&first, b"jpg").unwrap();

        let pack = SolarWallpaperPack {
            source_video: "/nonexistent/kinetic_bloom_transition.webm".into(),
            forward_video: fwd.to_string_lossy().into_owned(),
            reverse_video: String::new(),
            first_frame: first.to_string_lossy().into_owned(),
            last_frame: first.to_string_lossy().into_owned(),
        };
        fs::write(
            pack_dir.join("manifest.json"),
            serde_json::to_string_pretty(&pack).unwrap(),
        )
        .unwrap();

        let mut cfg = SolarConfig::default();
        cfg.solar_wallpaper.mode = SolarWallpaperMode::Loop;
        cfg.solar_wallpaper.video_path = "/nonexistent/kinetic_bloom_transition.webm".into();
        cfg.solar_wallpaper.cache_dir = pack_dir.to_string_lossy().into_owned();

        let sddm_frame = resolve_sddm_frame_path_for_cfg(&cfg, td.path()).unwrap();
        assert_eq!(sddm_frame, first);
    }

    #[test]
    fn forward_transition_end_image_never_reverts_to_frame_zero_for_legacy_video_without_poster() {
        let td = tempfile::tempdir().unwrap();
        let legacy_vid = td.path().join("alpine_aurora.webm");
        fs::write(&legacy_vid, b"webm").unwrap();
        let first = td.path().join("frame_first.jpg");
        fs::write(&first, b"jpg0").unwrap();

        let forward_only_pack = SolarWallpaperPack {
            source_video: legacy_vid.to_string_lossy().into_owned(),
            forward_video: legacy_vid.to_string_lossy().into_owned(),
            reverse_video: String::new(),
            first_frame: first.to_string_lossy().into_owned(),
            last_frame: first.to_string_lossy().into_owned(),
        };

        // Must return empty so TransitionPlayer holds the last decoded video frame instead of flashing Frame 0.
        assert_eq!(
            resolve_forward_transition_end_image(&forward_only_pack, &legacy_vid, true),
            ""
        );

        // Once a dedicated open poster exists (e.g., kinetic_bloom.poster.jpg), prefer that poster.
        let poster = td.path().join("alpine_aurora.poster.jpg");
        fs::write(&poster, b"poster").unwrap();
        assert_eq!(
            resolve_forward_transition_end_image(&forward_only_pack, &legacy_vid, true),
            poster.to_string_lossy()
        );

        // When pack has a distinct last_frame, prefer pack.last_frame.
        let last = td.path().join("frame_last.jpg");
        fs::write(&last, b"jpg_last").unwrap();
        let full_pack = SolarWallpaperPack {
            last_frame: last.to_string_lossy().into_owned(),
            ..forward_only_pack
        };
        assert_eq!(
            resolve_forward_transition_end_image(&full_pack, &legacy_vid, true),
            last.to_string_lossy()
        );
    }

    #[test]
    fn loop_daemon_cleanup_guard_cleans_owner_on_early_exit_and_ignores_missing_pid() {
        let td = tempfile::tempdir().unwrap();
        let rt = td.path();
        fs::write(rt.join("swp_state.json"), "{}\n").unwrap();

        // Missing PID file must not claim ownership or delete runtime state.
        assert!(!cleanup_loop_daemon_if_owner(rt, 55555, None));
        assert!(rt.join("swp_state.json").is_file());

        // When PID file belongs to this guard, dropping on early `?` error cleans up runtime files.
        fs::write(rt.join("solarwallpaper-loop.pid"), "55555\n").unwrap();
        fs::write(rt.join("swp_current.txt"), "active|poster.jpg\n").unwrap();
        let simulated_early_error = || -> anyhow::Result<()> {
            let _guard = LoopDaemonCleanupGuard {
                rt: rt.to_path_buf(),
                my_pid: 55555,
                qs_child: None,
            };
            anyhow::bail!("simulated ensure_cached_frame_ring error");
        };
        assert!(simulated_early_error().is_err());
        assert!(!rt.join("solarwallpaper-loop.pid").exists());
        assert!(!rt.join("swp_current.txt").exists());
        assert!(!rt.join("swp_state.json").exists());
    }

    #[test]
    fn color_variant_poster_rejects_traversal_and_invalid_accent_override() {
        let td = tempfile::tempdir().unwrap();
        let outer_secret = td.path().join("escape.jpg");
        fs::write(&outer_secret, b"secret").unwrap();
        let dir = td.path().join("wallpapers");
        fs::create_dir_all(&dir).unwrap();

        let qsb = dir.join("liquid_glass.frag.qsb");
        let p_default = dir.join("liquid_glass.poster.jpg");
        let p_amber = dir.join("liquid_glass.poster_amber.jpg");
        let p_amber_light = dir.join("liquid_glass.poster_amber_light.jpg");
        let p_symlink = dir.join("liquid_glass.poster_sym.jpg");
        fs::write(&qsb, b"qsb").unwrap();
        fs::write(&p_default, b"def").unwrap();
        fs::write(&p_amber, b"amb").unwrap();
        fs::write(&p_amber_light, b"amb_l").unwrap();
        std::os::unix::fs::symlink(&outer_secret, &p_symlink).unwrap();

        fs::write(
            dir.join("liquid_glass.meta.json"),
            r##"{
                "id": "liquid_glass",
                "kind": "shader",
                "title_tr": "Sıvı Cam Küreler",
                "title_en": "Liquid Glass Spheres",
                "entry": "liquid_glass.frag.qsb",
                "poster": "liquid_glass.poster.jpg",
                "baked_ease_out": false,
                "color_variants": [
                    { "id": "sapphire", "label_tr": "Okyanus Mavi", "label_en": "Ocean Blue", "hex": "#2f8cff", "poster": "liquid_glass.poster.jpg" },
                    { "id": "amber", "label_tr": "Turuncu", "label_en": "Solar Amber", "hex": "#ff6a24", "poster": "liquid_glass.poster_amber.jpg", "poster_light": "liquid_glass.poster_amber_light.jpg" },
                    { "id": "evil_trav", "label_tr": "Bad1", "label_en": "Bad1", "hex": "#112233", "poster": "../escape.jpg" },
                    { "id": "evil_sym", "label_tr": "Bad2", "label_en": "Bad2", "hex": "#445566", "poster": "liquid_glass.poster_sym.jpg" }
                ]
            }"##,
        )
        .unwrap();

        assert_eq!(
            normalize_optional_hex_accent("#FF6A24"),
            Some("#ff6a24".to_string())
        );
        assert_eq!(normalize_optional_hex_accent("javascript:alert(1)"), None);
        assert_eq!(normalize_optional_hex_accent("#12"), None);
        assert_eq!(normalize_optional_hex_accent(""), None);

        assert_eq!(
            resolve_effective_poster_with_accent(&qsb, true, "#ff6a24"),
            Some(p_amber)
        );
        assert_eq!(
            resolve_effective_poster_with_accent(&qsb, false, "#FF6A24"),
            Some(p_amber_light)
        );
        assert_eq!(
            resolve_effective_poster_with_accent(&qsb, true, "#112233"),
            Some(p_default.clone())
        );
        assert_eq!(
            resolve_effective_poster_with_accent(&qsb, true, "#445566"),
            Some(p_default.clone())
        );
        assert_eq!(
            resolve_effective_poster_with_accent(&qsb, true, ""),
            Some(p_default)
        );

        let cap = ui_capabilities_for_asset(&qsb, true);
        assert_eq!(cap.color_variants.len(), 4);
    }

    #[test]
    fn shader_superwallpaper_motion_state_and_accent_override_sync() {
        let td = tempfile::tempdir().unwrap();
        let rt = td.path();
        let qsb = rt.join("liquid_glass.frag.qsb");
        let p_def = rt.join("liquid_glass.poster.jpg");
        let p_amber = rt.join("liquid_glass.poster_amber.jpg");
        fs::write(&qsb, b"qsb").unwrap();
        fs::write(&p_def, b"def").unwrap();
        fs::write(&p_amber, b"amb").unwrap();
        fs::write(
            rt.join("liquid_glass.meta.json"),
            r##"{
                "id": "liquid_glass",
                "kind": "shader",
                "title_tr": "Sıvı Cam",
                "title_en": "Liquid Glass",
                "entry": "liquid_glass.frag.qsb",
                "poster": "liquid_glass.poster.jpg",
                "color_variants": [
                    { "id": "amber", "label_tr": "Turuncu", "label_en": "Amber", "hex": "#ff6a24", "poster": "liquid_glass.poster_amber.jpg" }
                ]
            }"##,
        )
        .unwrap();

        let init = WallpaperRuntimeState {
            backend: "shader".into(),
            paused: false,
            pause_reason: None,
            video_path: String::new(),
            shader_path: Some(qsb.to_string_lossy().into_owned()),
            poster_path: p_def.to_string_lossy().into_owned(),
            fps: 60,
            width: 1920,
            height: 1080,
            shader_speed: 1.0,
            shader_software_mode: false,
            dark_mode: true,
            accent_hex: "#38bdf8".into(),
            ring_manifest_path: None,
            motion_mode: "super_rest".into(),
            motion_nonce: 1,
            motion_duration_ms: 2500,
        };
        write_state_file_locked(rt, &init).unwrap();

        let mut cfg = SolarConfig::default();
        cfg.solar_wallpaper.mode = SolarWallpaperMode::Transition;
        cfg.solar_wallpaper.video_path = qsb.to_string_lossy().into_owned();
        cfg.solar_wallpaper.accent_override = "#ff6a24".into();

        assert!(trigger_shader_motion_in(rt, &cfg, "super_forward", 2500));
        let after_burst: WallpaperRuntimeState =
            serde_json::from_str(&fs::read_to_string(rt.join("swp_state.json")).unwrap()).unwrap();
        assert_eq!(after_burst.motion_mode, "super_forward");
        assert_eq!(after_burst.motion_nonce, 2);
        assert_eq!(after_burst.motion_duration_ms, 2500);
        assert_eq!(after_burst.accent_hex, "#ff6a24");
        assert_eq!(after_burst.poster_path, p_amber.to_string_lossy());

        // Appearance sync preserves motion_nonce without re-triggering burst, and honors accent_override
        assert!(sync_appearance_to_active_loop_in(rt, &cfg));
        let after_sync: WallpaperRuntimeState =
            serde_json::from_str(&fs::read_to_string(rt.join("swp_state.json")).unwrap()).unwrap();
        assert_eq!(after_sync.motion_nonce, 2);
        assert_eq!(after_sync.accent_hex, "#ff6a24");

        // Clearing accent_override returns to system accent and default poster
        cfg.solar_wallpaper.accent_override.clear();
        cfg.appearance.accent_hex = "#10b981".into();
        assert!(sync_appearance_to_active_loop_in(rt, &cfg));
        let after_clear: WallpaperRuntimeState =
            serde_json::from_str(&fs::read_to_string(rt.join("swp_state.json")).unwrap()).unwrap();
        assert_eq!(after_clear.accent_hex, "#10b981");
        assert_eq!(after_clear.poster_path, p_def.to_string_lossy());
    }

    #[test]
    fn pre_lock_skips_rewind_when_reverse_pack_missing() {
        let td = tempfile::tempdir().unwrap();
        let pack_dir = td.path().join("forward_only");
        fs::create_dir_all(&pack_dir).unwrap();
        let fwd = pack_dir.join("forward.webm");
        let first = pack_dir.join("frame_first.jpg");
        fs::write(&fwd, b"webm").unwrap();
        fs::write(&first, b"jpg").unwrap();
        let pack = SolarWallpaperPack {
            source_video: "/nonexistent/super_saturn_transition.webm".into(),
            forward_video: fwd.to_string_lossy().into_owned(),
            reverse_video: String::new(),
            first_frame: first.to_string_lossy().into_owned(),
            last_frame: first.to_string_lossy().into_owned(),
        };
        fs::write(
            pack_dir.join("manifest.json"),
            serde_json::to_string_pretty(&pack).unwrap(),
        )
        .unwrap();

        let mut cfg = SolarConfig::default();
        cfg.solar_wallpaper.mode = SolarWallpaperMode::Transition;
        cfg.solar_wallpaper.video_path = "/nonexistent/super_saturn_transition.webm".into();
        cfg.solar_wallpaper.cache_dir = pack_dir.to_string_lossy().into_owned();

        // Missing reverse.webm must return None immediately without blocking on ffmpeg
        assert!(resolve_cached_reverse_pack_fast(&cfg.solar_wallpaper, td.path()).is_none());

        // Once reverse.webm + last_frame exist, fast resolver returns the pack cleanly
        let rev = pack_dir.join("reverse.webm");
        let last = pack_dir.join("frame_last.jpg");
        fs::write(&rev, b"rev").unwrap();
        fs::write(&last, b"last").unwrap();
        let full_pack = SolarWallpaperPack {
            reverse_video: rev.to_string_lossy().into_owned(),
            last_frame: last.to_string_lossy().into_owned(),
            ..pack
        };
        fs::write(
            pack_dir.join("manifest.json"),
            serde_json::to_string_pretty(&full_pack).unwrap(),
        )
        .unwrap();
        assert!(resolve_cached_reverse_pack_fast(&cfg.solar_wallpaper, td.path()).is_some());
    }

    #[test]
    fn transition_overlay_state_carries_owner_pid_and_ceiling_fields() {
        let val = build_video_transition_state_json(
            4242,
            "reverse",
            "play",
            "/tmp/reverse.webm",
            "/tmp/last.jpg",
            "/tmp/first.jpg",
            true,
            false,
            true,
        );
        assert_eq!(val["owner_pid"], 4242);
        assert_eq!(val["direction"], "reverse");
        assert_eq!(val["phase"], "play");
        assert_eq!(val["video_path"], "/tmp/reverse.webm");
        assert_eq!(val["start_frame"], "/tmp/last.jpg");
        assert_eq!(val["end_frame"], "/tmp/first.jpg");
        assert_eq!(val["baked_ease_out"], true);
        assert_eq!(val["use_background_layer"], false);
        assert_eq!(val["hold_at_end"], true);
    }

    #[test]
    fn unlock_edge_detector_fires_only_on_true_to_false_transition() {
        let mut prev_locked = false;
        assert!(!detect_unlock_edge(&mut prev_locked, false));
        assert!(!detect_unlock_edge(&mut prev_locked, true));
        assert!(!detect_unlock_edge(&mut prev_locked, true));
        assert!(detect_unlock_edge(&mut prev_locked, false));
        assert!(!detect_unlock_edge(&mut prev_locked, false));

        // Transient None reads must never clear prev_locked or cause duplicate bursts
        let mut watch_locked = true;
        assert!(!update_unlock_watcher_state(&mut watch_locked, None));
        assert!(watch_locked);
        assert!(!update_unlock_watcher_state(&mut watch_locked, Some(true)));
        assert!(update_unlock_watcher_state(&mut watch_locked, Some(false)));
        assert!(!update_unlock_watcher_state(&mut watch_locked, Some(false)));
    }

    #[test]
    fn daemon_mode_active_keeps_shader_transition_alive_and_stops_video_transition() {
        let td = tempfile::tempdir().unwrap();
        let qsb = td.path().join("liquid_glass.frag.qsb");
        let vid = td.path().join("super_saturn.webm");
        fs::write(&qsb, b"QSB").unwrap();
        fs::write(&vid, b"WEBM").unwrap();

        let mut sw = SolarWallpaperConfig::default();
        sw.mode = SolarWallpaperMode::Transition;
        sw.video_path = qsb.to_string_lossy().into_owned();
        assert!(daemon_mode_active(&sw));

        sw.video_path = vid.to_string_lossy().into_owned();
        assert!(!daemon_mode_active(&sw));

        sw.mode = SolarWallpaperMode::Loop;
        assert!(daemon_mode_active(&sw));

        sw.mode = SolarWallpaperMode::Static;
        assert!(!daemon_mode_active(&sw));
    }

    #[test]
    fn stale_cache_dir_is_rejected_and_lock_frame_never_runs_ffmpeg_on_miss() {
        let td = tempfile::tempdir().unwrap();
        let vid_a = td.path().join("saturn.webm");
        let vid_b = td.path().join("earth.webm");
        let poster_b = td.path().join("earth.poster.jpg");
        fs::write(&vid_a, b"not-a-real-video-a").unwrap();
        fs::write(&vid_b, b"not-a-real-video-b").unwrap();
        fs::write(&poster_b, b"poster-b").unwrap();

        let stale_dir = td.path().join("stale_pack");
        fs::create_dir_all(&stale_dir).unwrap();
        let fwd = stale_dir.join("forward.webm");
        let rev = stale_dir.join("reverse.webm");
        let f0 = stale_dir.join("frame_first.jpg");
        let f1 = stale_dir.join("frame_last.jpg");
        for p in [&fwd, &rev, &f0, &f1] {
            fs::write(p, b"ok").unwrap();
        }
        let stale_pack = SolarWallpaperPack {
            source_video: vid_a.to_string_lossy().into_owned(),
            forward_video: fwd.to_string_lossy().into_owned(),
            reverse_video: rev.to_string_lossy().into_owned(),
            first_frame: f0.to_string_lossy().into_owned(),
            last_frame: f1.to_string_lossy().into_owned(),
        };
        fs::write(
            stale_dir.join("manifest.json"),
            serde_json::to_vec(&stale_pack).unwrap(),
        )
        .unwrap();

        let mut cfg = SolarConfig::default();
        cfg.solar_wallpaper.mode = SolarWallpaperMode::Transition;
        cfg.solar_wallpaper.video_path = vid_b.to_string_lossy().into_owned();
        cfg.solar_wallpaper.cache_dir = stale_dir.to_string_lossy().into_owned();

        // Stale pack from saturn.webm must NOT match earth.webm
        assert!(resolve_cached_reverse_pack_fast(&cfg.solar_wallpaper, td.path()).is_none());
        // Lock frame lookup must NOT invoke FFmpeg on uncached earth.webm; returns poster fallback immediately
        assert_eq!(
            resolve_super_wallpaper_lock_frame_in(&cfg, td.path()).as_deref(),
            Some(poster_b.to_string_lossy().as_ref())
        );
    }

    #[test]
    fn sddm_frame_resolution_honors_shader_accent_override() {
        let td = tempfile::tempdir().unwrap();
        let qsb = td.path().join("liquid_glass.frag.qsb");
        let default_p = td.path().join("liquid_glass.poster.jpg");
        let amber_p = td.path().join("liquid_glass.poster_amber.jpg");
        fs::write(&qsb, b"QSB").unwrap();
        fs::write(&default_p, b"DEF").unwrap();
        fs::write(&amber_p, b"AMB").unwrap();
        fs::write(
            td.path().join("liquid_glass.meta.json"),
            r##"{
  "id": "liquid_glass",
  "kind": "shader",
  "title_tr": "Sıvı Cam",
  "title_en": "Liquid Glass",
  "entry": "liquid_glass.frag.qsb",
  "poster": "liquid_glass.poster.jpg",
  "color_variants": [
    {"id": "amber", "label_tr": "Turuncu", "label_en": "Amber", "hex": "#ff6a24", "poster": "liquid_glass.poster_amber.jpg"}
  ]
}"##,
        )
        .unwrap();

        let mut cfg = SolarConfig::default();
        cfg.solar_wallpaper.video_path = qsb.to_string_lossy().into_owned();
        cfg.solar_wallpaper.accent_override = "#ff6a24".into();
        let resolved = resolve_sddm_frame_path_for_cfg(&cfg, td.path()).unwrap();
        assert_eq!(resolved, amber_p);
    }

    #[test]
    fn default_mode_on_card_click_uses_superwallpaper_transition() {
        assert_eq!(
            resolve_mode_on_gallery_select(SolarWallpaperMode::Static),
            SolarWallpaperMode::Transition
        );
        assert_eq!(
            resolve_mode_on_gallery_select(SolarWallpaperMode::Loop),
            SolarWallpaperMode::Loop
        );
        assert_eq!(
            resolve_mode_on_gallery_select(SolarWallpaperMode::Transition),
            SolarWallpaperMode::Transition
        );
    }
}
