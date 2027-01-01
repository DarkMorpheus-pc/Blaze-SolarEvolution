// ==============================================================================
// Blaze Magic Pointer — Googlebook-Inspired Fullscreen Visual Selection &
// Compact Frosted-Glass Blaze AI Motion Multimodal Prompt Overlay (Pure Rust)
// ==============================================================================

use crate::blazeai::{
    ensure_user_turn_in_history, probe_ollama_models, send_chat_completion_with_session,
    BlazeAiSecrets, ChatCompletionOutcome, LocalMemoryStore,
};
use crate::companion_avatar::{build_static_mini_avatar_custom, resolve_character_visuals};
use crate::magic_pointer_evdev::magic_pointer_overlay_lock_path;
use crate::studio_views::{character_role_title, provider_display_name};
use crate::voice_pipeline::{base64_encode, VisionAttachment};
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CssProvider, DrawingArea, Entry,
    EventControllerKey, EventControllerMotion, GestureDrag, Image as GtkImage, Label, Orientation,
    Overlay, PolicyType, Popover, ScrolledWindow, Separator,
};
use solar_common::config::SolarConfig;
use solar_common::{
    t, BlazeAiProvider, CompanionCharacter, CompanionExpression, CompanionShape, OmnibarConfig,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::f64::consts::PI;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, Instant};

const MAX_REGIONS: usize = 4;
const PILL_WIDTH: f64 = 516.0;
const PILL_EST_HEIGHT: f64 = 236.0;

/// Resolves the active companion's display name and customized visual attributes
/// `(name, shape, expression, color_hex, wears_glasses)` identically to Blaze AI Motion.
pub fn resolve_active_companion_visuals(
    cfg: &OmnibarConfig,
) -> (String, CompanionShape, CompanionExpression, String, bool) {
    let name = cfg.effective_companion_name();
    if let Some(ch) = cfg.active_character() {
        let (shape, expr, color, glasses) = resolve_character_visuals(ch, cfg);
        (name, shape, expr, color, glasses)
    } else {
        (
            name,
            cfg.companion_shape,
            cfg.companion_expression,
            cfg.companion_color.clone(),
            cfg.wears_round_glasses(),
        )
    }
}

fn format_compact_model_label(cfg: &OmnibarConfig) -> String {
    let model = cfg.effective_ai_model();
    let short = model
        .rsplit('/')
        .next()
        .unwrap_or(&model)
        .trim();
    if short.is_empty() {
        provider_display_name(cfg.ai_provider).to_string()
    } else {
        short.to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectionRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Computes a padded, viewport-clamped selection rectangle from freehand lasso or box points.
/// Returns `None` if the gesture is too small (< 18x18 px, e.g. accidental click).
pub fn compute_selection_rect(
    points: &[(f64, f64)],
    canvas_w: f64,
    canvas_h: f64,
) -> Option<SelectionRect> {
    if points.len() < 2 || canvas_w <= 0.0 || canvas_h <= 0.0 {
        return None;
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    for &(px, py) in points {
        if !px.is_finite() || !py.is_finite() {
            continue;
        }
        if px < min_x {
            min_x = px;
        }
        if py < min_y {
            min_y = py;
        }
        if px > max_x {
            max_x = px;
        }
        if py > max_y {
            max_y = py;
        }
    }

    if !min_x.is_finite() || !max_x.is_finite() {
        return None;
    }

    let raw_w = max_x - min_x;
    let raw_h = max_y - min_y;
    if raw_w < 18.0 || raw_h < 18.0 {
        return None;
    }

    let pad = 6.0;
    let x = (min_x - pad).clamp(0.0, (canvas_w - 18.0).max(0.0));
    let y = (min_y - pad).clamp(0.0, (canvas_h - 18.0).max(0.0));
    let x2 = (max_x + pad).clamp(x + 18.0, canvas_w);
    let y2 = (max_y + pad).clamp(y + 18.0, canvas_h);

    Some(SelectionRect {
        x,
        y,
        w: (x2 - x).max(18.0),
        h: (y2 - y).max(18.0),
    })
}

/// Computes `(margin_start, margin_top)` to anchor the compact Blaze AI Motion prompt pill
/// smoothly below (or above if near the bottom edge) the latest selection rectangle.
pub fn compute_pill_anchor(
    anchor: SelectionRect,
    canvas_w: f64,
    canvas_h: f64,
    pill_w: f64,
    pill_h: f64,
) -> (i32, i32) {
    let margin = 16.0;
    let center_x = anchor.x + anchor.w * 0.5;
    let x = (center_x - pill_w * 0.5).clamp(margin, (canvas_w - pill_w - margin).max(margin));

    let below_y = anchor.y + anchor.h + 16.0;
    let above_y = anchor.y - pill_h - 16.0;
    let y = if below_y + pill_h + margin <= canvas_h {
        below_y
    } else if above_y >= margin {
        above_y
    } else {
        (canvas_h - pill_h - margin).max(margin)
    };

    (x.round() as i32, y.round() as i32)
}

#[derive(Clone)]
struct CapturedRegion {
    id: u64,
    output_name: String,
    rect: SelectionRect,
    thumb: gdk_pixbuf::Pixbuf,
    vision: VisionAttachment,
}

/// Shared cross-monitor state so users can circle items on any connected monitor,
/// compare regions across different displays, and dismiss all monitor overlays with one Esc.
struct SharedOverlayState {
    started_at: Instant,
    regions: Vec<CapturedRegion>,
    next_region_id: u64,
    active_pill_output: Option<String>,
    windows: Vec<ApplicationWindow>,
    canvases: Vec<DrawingArea>,
    pill_refreshers: Vec<(String, Rc<dyn Fn()>)>,
    closing: bool,
}

impl SharedOverlayState {
    fn new() -> Self {
        Self {
            started_at: Instant::now(),
            regions: Vec::new(),
            next_region_id: 1,
            active_pill_output: None,
            windows: Vec::new(),
            canvases: Vec::new(),
            pill_refreshers: Vec::new(),
            closing: false,
        }
    }

    fn queue_draw_all(&self) {
        for cv in &self.canvases {
            cv.queue_draw();
        }
    }
}

struct MonitorOverlayState {
    mouse_x: f64,
    mouse_y: f64,
    pointer_inside: bool,
    hovering_pill: bool,
    dragging: bool,
    active_points: Vec<(f64, f64)>,
    canvas_w: f64,
    canvas_h: f64,
}

impl MonitorOverlayState {
    fn new(init_w: f64, init_h: f64, init_inside: bool) -> Self {
        Self {
            mouse_x: init_w * 0.5,
            mouse_y: init_h * 0.5,
            pointer_inside: init_inside,
            hovering_pill: false,
            dragging: false,
            active_points: Vec::new(),
            canvas_w: init_w.max(1.0),
            canvas_h: init_h.max(1.0),
        }
    }
}

/// Queries active (enabled) Niri output names via `niri msg --json outputs`.
pub fn query_active_niri_outputs() -> Vec<String> {
    let Ok(out) = Command::new("niri").args(["msg", "--json", "outputs"]).output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
        return Vec::new();
    };
    let Some(obj) = val.as_object() else {
        return Vec::new();
    };
    let mut names: Vec<String> = obj
        .iter()
        .filter(|(_, data)| data.get("logical").map(|l| !l.is_null()).unwrap_or(false))
        .map(|(name, _)| name.clone())
        .collect();
    names.sort();
    names
}

fn query_focused_niri_output() -> Option<String> {
    let out = Command::new("niri")
        .args(["msg", "--json", "focused-output"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let val: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    val.get("name").and_then(|v| v.as_str()).map(|s| s.to_string())
}

/// Maps each GTK monitor's connector name to its authoritative Niri output name.
/// Falls back deterministically when GTK omits a connector string or Niri is unavailable.
pub fn match_monitors_to_outputs(
    connectors: &[Option<String>],
    niri_outputs: &[String],
) -> Vec<Option<String>> {
    let mut used = std::collections::HashSet::new();
    let mut result = vec![None; connectors.len()];

    for (idx, conn) in connectors.iter().enumerate() {
        if let Some(c) = conn.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            if niri_outputs.is_empty() || niri_outputs.iter().any(|o| o == c) {
                used.insert(c.to_string());
                result[idx] = Some(c.to_string());
            }
        }
    }

    let mut remaining = niri_outputs.iter().filter(|o| !used.contains(o.as_str()));
    for slot in &mut result {
        if slot.is_none() {
            if let Some(next_out) = remaining.next() {
                *slot = Some(next_out.clone());
            }
        }
    }
    result
}

fn capture_single_output_to_png(output_name: Option<&str>, idx: usize) -> Option<PathBuf> {
    let rt_dir = solar_common::get_solar_runtime_dir();
    let _ = fs::create_dir_all(&rt_dir);
    let _ = fs::set_permissions(&rt_dir, fs::Permissions::from_mode(0o700));
    let tmp_png = rt_dir.join(format!("magic-screen-{}-{}.png", std::process::id(), idx));

    let mut cmd = Command::new("/usr/bin/grim");
    if let Some(out) = output_name.filter(|s| !s.trim().is_empty()) {
        cmd.args(["-o", out]);
    }
    let ok = cmd
        .arg(&tmp_png)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    if ok && tmp_png.is_file() {
        Some(tmp_png)
    } else {
        let _ = fs::remove_file(&tmp_png);
        None
    }
}

fn capture_single_output_pixbuf(output_name: Option<&str>, idx: usize) -> Option<gdk_pixbuf::Pixbuf> {
    let tmp_png = capture_single_output_to_png(output_name, idx)?;
    let pixbuf = gdk_pixbuf::Pixbuf::from_file(&tmp_png).ok();
    let _ = fs::remove_file(&tmp_png);
    pixbuf
}

/// Captures each connected output in parallel with `grim -o <output>` so multi-monitor
/// setups render 1:1 native captures per screen instead of squishing all monitors into one.
pub fn capture_outputs_parallel(output_names: &[String]) -> HashMap<String, gdk_pixbuf::Pixbuf> {
    let mut unique: Vec<String> = Vec::new();
    for name in output_names {
        if !name.trim().is_empty() && !unique.contains(name) {
            unique.push(name.clone());
        }
    }
    if unique.is_empty() {
        return HashMap::new();
    }
    if unique.len() == 1 {
        let mut map = HashMap::new();
        if let Some(pb) = capture_single_output_pixbuf(Some(&unique[0]), 0) {
            map.insert(unique[0].clone(), pb);
        }
        return map;
    }

    let handles: Vec<_> = unique
        .into_iter()
        .enumerate()
        .map(|(idx, name)| {
            std::thread::spawn(move || {
                let png = capture_single_output_to_png(Some(&name), idx);
                (name, png)
            })
        })
        .collect();

    let mut map = HashMap::new();
    for h in handles {
        if let Ok((name, Some(png))) = h.join() {
            if let Ok(pb) = gdk_pixbuf::Pixbuf::from_file(&png) {
                map.insert(name, pb);
            }
            let _ = fs::remove_file(&png);
        }
    }
    map
}

pub(crate) fn push_region_bounded<T>(regions: &mut Vec<T>, item: T, max_regions: usize) {
    if max_regions == 0 {
        return;
    }
    while regions.len() >= max_regions {
        regions.remove(0);
    }
    regions.push(item);
}

fn crop_region_from_pixbuf(
    screen: &gdk_pixbuf::Pixbuf,
    rect: SelectionRect,
    canvas_w: f64,
    canvas_h: f64,
) -> Option<(gdk_pixbuf::Pixbuf, VisionAttachment)> {
    let img_w = screen.width();
    let img_h = screen.height();
    if img_w <= 0 || img_h <= 0 || canvas_w <= 0.0 || canvas_h <= 0.0 {
        return None;
    }

    let sx = (img_w as f64) / canvas_w;
    let sy = (img_h as f64) / canvas_h;

    let cx = ((rect.x * sx).round() as i32).clamp(0, img_w - 1);
    let cy = ((rect.y * sy).round() as i32).clamp(0, img_h - 1);
    let cw = ((rect.w * sx).round() as i32).clamp(1, img_w - cx);
    let ch = ((rect.h * sy).round() as i32).clamp(1, img_h - cy);

    let cropped = screen.new_subpixbuf(cx, cy, cw, ch);

    // Build crisp 64x64 thumbnail preserving aspect ratio
    let (tw, th) = if cw >= ch {
        let w = 64;
        let h = ((ch as f64 / cw as f64) * 64.0).round().clamp(24.0, 64.0) as i32;
        (w, h)
    } else {
        let h = 64;
        let w = ((cw as f64 / ch as f64) * 64.0).round().clamp(24.0, 64.0) as i32;
        (w, h)
    };
    let thumb = cropped
        .scale_simple(tw, th, gdk_pixbuf::InterpType::Bilinear)
        .unwrap_or_else(|| cropped.clone());

    // Downscale vision payload to <= 1024px longest side for fast, crisp AI inference
    let vision_pb = if cw > 1024 || ch > 1024 {
        let ratio = 1024.0 / (cw.max(ch) as f64);
        let vw = ((cw as f64 * ratio).round() as i32).max(16);
        let vh = ((ch as f64 * ratio).round() as i32).max(16);
        cropped
            .scale_simple(vw, vh, gdk_pixbuf::InterpType::Bilinear)
            .unwrap_or(cropped)
    } else {
        cropped
    };

    let jpeg_bytes = vision_pb
        .save_to_bufferv("jpeg", &[("quality", "85")])
        .ok()?;

    let vision = VisionAttachment {
        mime_type: "image/jpeg".to_string(),
        base64_data: base64_encode(&jpeg_bytes),
        width: vision_pb.width(),
        height: vision_pb.height(),
    };

    Some((thumb, vision))
}

fn draw_rounded_rect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI * 0.5, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI * 0.5);
    cr.arc(x + r, y + h - r, r, PI * 0.5, PI);
    cr.arc(x + r, y + r, r, PI, PI * 1.5);
    cr.close_path();
}

/// Draws a luminous 4-point neon star sparkle (Googlebook Magic Pointer signature).
fn draw_four_point_star(cr: &cairo::Context, cx: f64, cy: f64, outer_r: f64, alpha: f64) {
    let inner_r = outer_r * 0.28;

    // Soft prismatic neon glow behind the star
    let glow = cairo::RadialGradient::new(cx, cy, 0.5, cx, cy, outer_r * 1.9);
    glow.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.88 * alpha);
    glow.add_color_stop_rgba(0.38, 0.22, 0.78, 1.0, 0.65 * alpha);
    glow.add_color_stop_rgba(0.72, 0.50, 0.45, 0.98, 0.30 * alpha);
    glow.add_color_stop_rgba(1.0, 0.20, 0.82, 0.60, 0.0);
    let _ = cr.set_source(&glow);
    cr.arc(cx, cy, outer_r * 1.9, 0.0, PI * 2.0);
    let _ = cr.fill();

    // Crisp pure-white star core
    cr.move_to(cx, cy - outer_r);
    cr.curve_to(cx + inner_r * 0.4, cy - inner_r * 0.4, cx + inner_r * 0.4, cy - inner_r * 0.4, cx + outer_r, cy);
    cr.curve_to(cx + inner_r * 0.4, cy + inner_r * 0.4, cx + inner_r * 0.4, cy + inner_r * 0.4, cx, cy + outer_r);
    cr.curve_to(cx - inner_r * 0.4, cy + inner_r * 0.4, cx - inner_r * 0.4, cy + inner_r * 0.4, cx - outer_r, cy);
    cr.curve_to(cx - inner_r * 0.4, cy - inner_r * 0.4, cx - inner_r * 0.4, cy - inner_r * 0.4, cx, cy - outer_r);
    cr.close_path();
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.98 * alpha);
    let _ = cr.fill();
}

/// Traces BlazeOS's stock Moga-Cursor (`left_ptr`) rounded boomerang silhouette
/// with its exact hotspot at `(0.0, 0.0)`. Base geometry measured from the 64px
/// `Moga-Cursor/cursors/left_ptr` bitmap (30x38px body, stemless concave belly).
fn trace_moga_cursor_path(cr: &cairo::Context, scale: f64) {
    let s = scale;
    cr.new_path();
    // Start just below the rounded top apex on the vertical left spine
    cr.move_to(0.5 * s, 4.2 * s);
    // Rounded top-left pointer apex (hotspot at 0, 0)
    cr.curve_to(0.5 * s, 0.2 * s, 3.6 * s, -0.4 * s, 6.8 * s, 2.0 * s);
    // Straight upper-right diagonal edge
    cr.line_to(26.2 * s, 19.6 * s);
    // Rounded right wing tip
    cr.curve_to(29.8 * s, 22.8 * s, 29.6 * s, 27.2 * s, 25.0 * s, 27.8 * s);
    // Signature Moga-Cursor gentle concave bottom curve
    cr.curve_to(17.2 * s, 28.0 * s, 12.2 * s, 29.6 * s, 7.6 * s, 35.4 * s);
    // Rounded bottom-left lobe returning to vertical left spine
    cr.curve_to(5.0 * s, 38.4 * s, 0.5 * s, 37.6 * s, 0.5 * s, 33.4 * s);
    cr.close_path();
}

/// Draws the custom glowing white Moga-Cursor Magic Pointer + rotating rainbow neon halo + orbiting sparkle.
fn draw_magic_cursor(cr: &cairo::Context, x: f64, y: f64, elapsed_s: f64, show_hint: bool) {
    let cx = x + 9.0;
    let cy = y + 13.0;

    // 1. Entry neon sparkle burst (first 0.55s)
    if elapsed_s < 0.55 {
        let p = (elapsed_s / 0.55).clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - p).powi(3);
        let burst_alpha = (1.0 - p).powf(0.8);
        let burst_r = 16.0 + 42.0 * ease;

        // Expanding luminous ring
        cr.set_line_width(2.2 * (1.0 - p * 0.6));
        cr.set_source_rgba(0.35, 0.80, 1.0, 0.55 * burst_alpha);
        cr.arc(cx, cy, burst_r, 0.0, PI * 2.0);
        let _ = cr.stroke();

        // 8 prismatic micro-glints flying radially outward
        let palette = [
            (0.22, 0.78, 1.0),
            (0.20, 0.86, 0.62),
            (1.0, 0.80, 0.25),
            (0.58, 0.48, 1.0),
        ];
        for i in 0..8 {
            let ang = (i as f64) * (PI / 4.0) + elapsed_s * 1.4;
            let dist = 12.0 + burst_r * (0.85 + 0.25 * ((i % 2) as f64));
            let gx = cx + ang.cos() * dist;
            let gy = cy + ang.sin() * dist;
            let (r, g, b) = palette[i % palette.len()];
            cr.set_source_rgba(r, g, b, 0.92 * burst_alpha);
            cr.arc(gx, gy, 2.8 * (1.0 - p * 0.5), 0.0, PI * 2.0);
            let _ = cr.fill();
        }
    }

    // 2. Rotating multi-hue neon aura around Moga-Cursor silhouette
    let spin = elapsed_s * 2.4;
    let halo_spots = [
        (0.0, (0.22, 0.74, 0.98)),          // sky cyan
        (PI * 0.5, (0.20, 0.86, 0.60)),     // emerald
        (PI, (1.0, 0.78, 0.24)),            // solar gold
        (PI * 1.5, (0.60, 0.44, 1.0)),      // luminous violet-indigo
    ];
    for (offset, (r, g, b)) in halo_spots {
        let a = spin + offset;
        let hx = cx + a.cos() * 7.5;
        let hy = cy + a.sin() * 8.0;
        let grad = cairo::RadialGradient::new(hx, hy, 1.0, hx, hy, 24.0);
        grad.add_color_stop_rgba(0.0, r, g, b, 0.74);
        grad.add_color_stop_rgba(0.52, r, g, b, 0.28);
        grad.add_color_stop_rgba(1.0, r, g, b, 0.0);
        let _ = cr.set_source(&grad);
        cr.arc(hx, hy, 24.0, 0.0, PI * 2.0);
        let _ = cr.fill();
    }

    // 3. Exact BlazeOS Moga-Cursor rounded silhouette with layered prismatic rim + pure white body
    cr.save().ok();
    cr.translate(x, y);
    let moga_scale = 0.72; // 21.6 x 27.4 px luminous Moga pointer
    trace_moga_cursor_path(cr, moga_scale);

    // Animated rotating linear gradient hugging the Moga contour
    let g_ang = elapsed_s * 1.3;
    let gx0 = 10.5 - g_ang.cos() * 14.0;
    let gy0 = 13.5 - g_ang.sin() * 16.0;
    let gx1 = 10.5 + g_ang.cos() * 14.0;
    let gy1 = 13.5 + g_ang.sin() * 16.0;

    // Outer wide prismatic bloom
    let bloom = cairo::LinearGradient::new(gx0, gy0, gx1, gy1);
    bloom.add_color_stop_rgba(0.0, 0.24, 0.82, 1.0, 0.44);
    bloom.add_color_stop_rgba(0.35, 0.22, 0.90, 0.64, 0.42);
    bloom.add_color_stop_rgba(0.70, 1.0, 0.80, 0.26, 0.42);
    bloom.add_color_stop_rgba(1.0, 0.62, 0.46, 1.0, 0.46);
    let _ = cr.set_source(&bloom);
    cr.set_line_width(7.2);
    cr.set_line_join(cairo::LineJoin::Round);
    let _ = cr.stroke_preserve();

    // Crisp bright prismatic neon rim
    let rim = cairo::LinearGradient::new(gx0, gy0, gx1, gy1);
    rim.add_color_stop_rgba(0.0, 0.36, 0.88, 1.0, 0.98);
    rim.add_color_stop_rgba(0.38, 0.30, 0.94, 0.70, 0.98);
    rim.add_color_stop_rgba(0.72, 1.0, 0.84, 0.36, 0.98);
    rim.add_color_stop_rgba(1.0, 0.68, 0.54, 1.0, 0.98);
    let _ = cr.set_source(&rim);
    cr.set_line_width(3.0);
    cr.set_line_join(cairo::LineJoin::Round);
    let _ = cr.stroke_preserve();

    // Pure luminous white Moga-Cursor body
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.99);
    let _ = cr.fill();
    cr.restore().ok();

    // 4. Orbiting neon 4-point sparkle star beside Moga-Cursor shoulder
    let pulse = 0.88 + 0.16 * (elapsed_s * 4.5).sin();
    draw_four_point_star(cr, x + 23.0, y - 4.0, 9.5 * pulse, 1.0);

    // 5. Floating frosted sapphire-indigo hint pill before first selection
    if show_hint {
        let hint = t(
            "Blaze AI'ya sormak için bir alanı seçin  ·  Esc ile kapat",
            "Circle or drag anything to ask Blaze AI  ·  Esc to close",
        );
        cr.select_font_face("DM Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
        cr.set_font_size(13.0);
        if let Ok(ext) = cr.text_extents(hint) {
            let pw = ext.width() + 28.0;
            let ph = 34.0;
            let px = x + 32.0;
            let py = y + 10.0;

            draw_rounded_rect(cr, px, py, pw, ph, 17.0);
            let bg = cairo::LinearGradient::new(px, py, px + pw, py + ph);
            bg.add_color_stop_rgba(0.0, 0.10, 0.22, 0.48, 0.90);
            bg.add_color_stop_rgba(1.0, 0.14, 0.18, 0.42, 0.92);
            let _ = cr.set_source(&bg);
            let _ = cr.fill_preserve();

            cr.set_line_width(1.2);
            cr.set_source_rgba(0.45, 0.72, 1.0, 0.55);
            let _ = cr.stroke();

            cr.set_source_rgba(0.95, 0.97, 1.0, 0.96);
            cr.move_to(px + 14.0, py + 21.5);
            let _ = cr.show_text(hint);
        }
    }
}

fn magic_pointer_pill_css() -> String {
    let cfg = SolarConfig::load();
    let tokens = solar_common::theme::resolve_theme_tokens(&cfg.appearance);
    let is_light = tokens.is_light;
    let card_bg = if is_light {
        "linear-gradient(135deg, rgba(244, 247, 255, 0.94), rgba(232, 240, 255, 0.92))"
    } else {
        "linear-gradient(135deg, rgba(16, 26, 52, 0.92), rgba(22, 28, 56, 0.90))"
    };
    let fg = if is_light { "#0f172a" } else { "#f8fafc" };
    let muted = if is_light { "#475569" } else { "#cbd5e1" };
    let entry_bg = if is_light {
        "rgba(255, 255, 255, 0.85)"
    } else {
        "rgba(8, 12, 24, 0.62)"
    };
    let chip_bg = if is_light {
        "rgba(15, 23, 42, 0.07)"
    } else {
        "rgba(255, 255, 255, 0.09)"
    };
    let pop_bg = if is_light {
        "rgba(248, 250, 255, 0.98)"
    } else {
        "rgba(14, 20, 38, 0.98)"
    };
    let border_subtle = if is_light {
        "rgba(15, 23, 42, 0.14)"
    } else {
        "rgba(255, 255, 255, 0.14)"
    };
    let accent = &tokens.accent_hex;
    let accent_fg = tokens.accent_fg;

    format!(
        r#"
window.magic-pointer-window {{
    background-color: #05070c;
}}
.mp-pill-card {{
    background: {card_bg};
    border: 1.5px solid alpha({accent}, 0.62);
    border-radius: 20px;
    padding: 14px 16px;
    box-shadow: 0 18px 46px rgba(0, 0, 0, 0.58), 0 0 28px alpha({accent}, 0.24);
    color: {fg};
    font-family: "DM Sans", sans-serif;
    font-variation-settings: "opsz" 14;
}}
.mp-title {{
    font-size: 13px;
    font-weight: 600;
    color: {fg};
}}
.mp-sub {{
    font-size: 11px;
    color: {muted};
}}
.mp-thumb-card {{
    background: {chip_bg};
    border: 1px solid alpha({accent}, 0.45);
    border-radius: 12px;
    padding: 3px;
}}
.mp-thumb-rm {{
    min-width: 18px;
    min-height: 18px;
    padding: 0;
    border-radius: 999px;
    background: rgba(15, 23, 42, 0.85);
    color: #f8fafc;
    font-size: 10px;
    border: 1px solid rgba(255, 255, 255, 0.22);
}}
.mp-selector-btn {{
    background: {chip_bg};
    color: {fg};
    border: 1px solid {border_subtle};
    border-radius: 999px;
    padding: 4px 10px 4px 6px;
    font-size: 12px;
    font-weight: 600;
    min-height: 30px;
}}
.mp-selector-btn:hover {{
    background: alpha({accent}, 0.18);
    border-color: alpha({accent}, 0.55);
}}
.mp-model-btn {{
    background: {chip_bg};
    color: {fg};
    border: 1px solid {border_subtle};
    border-radius: 999px;
    padding: 4px 11px;
    font-size: 11.5px;
    font-weight: 500;
    min-height: 30px;
}}
.mp-model-btn:hover {{
    background: alpha({accent}, 0.18);
    border-color: alpha({accent}, 0.55);
}}
.mp-caret {{
    color: {muted};
    font-size: 11px;
}}
popover.mp-popover > contents {{
    background: {pop_bg};
    border: 1px solid alpha({accent}, 0.45);
    border-radius: 14px;
    padding: 8px;
    box-shadow: 0 14px 36px rgba(0, 0, 0, 0.48);
    color: {fg};
    font-family: "DM Sans", sans-serif;
}}
.mp-pop-heading {{
    font-size: 11px;
    font-weight: 700;
    color: {muted};
    padding: 2px 6px 4px 6px;
}}
.mp-pop-row {{
    background: transparent;
    color: {fg};
    border: 1px solid transparent;
    border-radius: 10px;
    padding: 6px 8px;
    font-size: 12px;
    font-weight: 500;
}}
.mp-pop-row:hover {{
    background: {chip_bg};
    border-color: {border_subtle};
}}
.mp-pop-row-active {{
    background: alpha({accent}, 0.18);
    border-color: alpha({accent}, 0.58);
}}
.mp-pop-name {{
    font-size: 12.5px;
    font-weight: 600;
    color: {fg};
}}
.mp-pop-sub {{
    font-size: 11px;
    color: {muted};
}}
.mp-chip {{
    background: {chip_bg};
    color: {fg};
    border: 1px solid {border_subtle};
    border-radius: 999px;
    padding: 4px 11px;
    font-size: 12px;
    font-weight: 500;
}}
.mp-chip:hover {{
    background: alpha({accent}, 0.24);
    border-color: alpha({accent}, 0.65);
}}
.mp-entry {{
    background: {entry_bg};
    color: {fg};
    border: 1px solid rgba(148, 163, 184, 0.30);
    border-radius: 12px;
    padding: 8px 12px;
    font-size: 13px;
    min-height: 36px;
}}
.mp-entry:focus {{
    border-color: {accent};
}}
.mp-send-btn {{
    background: {accent};
    color: {accent_fg};
    border-radius: 12px;
    padding: 8px 14px;
    font-weight: 700;
    font-size: 12px;
    border: none;
}}
.mp-send-btn:hover {{
    opacity: 0.92;
}}
.mp-close-btn {{
    background: transparent;
    color: {muted};
    border-radius: 999px;
    min-width: 26px;
    min-height: 26px;
    padding: 0;
    border: 1px solid rgba(148, 163, 184, 0.24);
}}
.mp-close-btn:hover {{
    background: rgba(248, 113, 113, 0.20);
    color: #fca5a5;
}}
.mp-answer-box {{
    background: {entry_bg};
    border: 1px solid rgba(148, 163, 184, 0.22);
    border-radius: 12px;
    padding: 10px 12px;
}}
.mp-answer-label {{
    font-size: 13px;
    color: {fg};
}}
"#
    )
}

/// Launches the fullscreen Wayland Blaze Magic Pointer overlay across every active monitor.
/// Each output receives its own native `grim -o <output>` frozen capture and fullscreen window,
/// sharing cross-monitor selections so regions can be circled and compared across screens.
/// Pass `demo_select = true` only for automated visual verification harnesses.
pub fn launch_magic_pointer_overlay(demo_select: bool) {
    let lock_path = magic_pointer_overlay_lock_path();
    if let Some(parent) = lock_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if lock_path.exists() {
        if let Ok(raw) = fs::read_to_string(&lock_path) {
            if let Ok(pid) = raw.trim().parse::<u32>() {
                if pid != std::process::id() && PathBuf::from(format!("/proc/{}", pid)).exists() {
                    return;
                }
            }
        }
    }
    let _ = fs::write(&lock_path, format!("{}\n", std::process::id()));

    let niri_outputs = query_active_niri_outputs();
    let focused_output = query_focused_niri_output();
    let per_output_captures = Rc::new(capture_outputs_parallel(&niri_outputs));
    let fallback_capture = Rc::new(if per_output_captures.is_empty() {
        capture_single_output_pixbuf(None, 0)
    } else {
        None
    });

    let app = Application::builder()
        .application_id("tr.com.blazeos.MagicPointer")
        .flags(gtk4::gio::ApplicationFlags::NON_UNIQUE)
        .build();

    let lock_cleanup = lock_path.clone();
    app.connect_activate(move |app| {
        let provider = CssProvider::new();
        provider.load_from_string(&magic_pointer_pill_css());
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_USER + 10,
            );
        }
        crate::ai_privacy::attach_shared_privacy_css();

        // Enumerate all connected GDK monitors and map each one to its exact Niri output name.
        let mut gdk_monitors: Vec<gdk::Monitor> = Vec::new();
        if let Some(display) = gdk::Display::default() {
            let list = display.monitors();
            for i in 0..list.n_items() {
                if let Some(obj) = list.item(i) {
                    if let Ok(mon) = obj.downcast::<gdk::Monitor>() {
                        gdk_monitors.push(mon);
                    }
                }
            }
        }
        let connectors: Vec<Option<String>> = gdk_monitors
            .iter()
            .map(|m| m.connector().map(|s| s.to_string()))
            .collect();
        let matched_outputs = match_monitors_to_outputs(&connectors, &niri_outputs);

        let monitor_specs: Vec<(Option<gdk::Monitor>, String, f64, f64)> = if gdk_monitors.is_empty()
        {
            let name = focused_output
                .clone()
                .or_else(|| niri_outputs.first().cloned())
                .unwrap_or_else(|| "default".to_string());
            vec![(None, name, 1280.0, 800.0)]
        } else {
            gdk_monitors
                .into_iter()
                .enumerate()
                .map(|(idx, mon)| {
                    let geom = mon.geometry();
                    let w = (geom.width().max(320)) as f64;
                    let h = (geom.height().max(240)) as f64;
                    let out_name = matched_outputs
                        .get(idx)
                        .and_then(|o| o.clone())
                        .or_else(|| mon.connector().map(|s| s.to_string()))
                        .unwrap_or_else(|| format!("monitor-{}", idx));
                    (Some(mon), out_name, w, h)
                })
                .collect()
        };

        let primary_focus_output = focused_output
            .clone()
            .filter(|f| monitor_specs.iter().any(|(_, n, _, _)| n == f))
            .unwrap_or_else(|| monitor_specs[0].1.clone());

        let shared = Rc::new(RefCell::new(SharedOverlayState::new()));
        let close_all_windows: Rc<dyn Fn()> = {
            let sh = shared.clone();
            let lp = lock_cleanup.clone();
            Rc::new(move || {
                let wins = {
                    let mut s = sh.borrow_mut();
                    if s.closing {
                        return;
                    }
                    s.closing = true;
                    // Break Rc cycles cleanly so every monitor window, Pixbuf, and 60 FPS timer drops immediately.
                    s.pill_refreshers.clear();
                    s.canvases.clear();
                    std::mem::take(&mut s.windows)
                };
                let _ = fs::remove_file(&lp);
                for w in wins {
                    w.close();
                }
            })
        };

        let refresh_all_pills: Rc<dyn Fn()> = {
            let sh = shared.clone();
            Rc::new(move || {
                let callbacks: Vec<Rc<dyn Fn()>> = sh
                    .borrow()
                    .pill_refreshers
                    .iter()
                    .map(|(_, cb)| cb.clone())
                    .collect();
                for cb in callbacks {
                    cb();
                }
                sh.borrow().queue_draw_all();
            })
        };

        for (mon_opt, output_name, init_w, init_h) in monitor_specs {
            let is_primary_focus = output_name == primary_focus_output;
            let frozen_screen: Rc<Option<gdk_pixbuf::Pixbuf>> = Rc::new(
                per_output_captures
                    .get(&output_name)
                    .cloned()
                    .or_else(|| {
                        if per_output_captures.len() == 1 {
                            per_output_captures.values().next().cloned()
                        } else {
                            None
                        }
                    })
                    .or_else(|| (*fallback_capture).clone()),
            );

            let win = ApplicationWindow::builder()
                .application(app)
                .title(format!("Blaze Magic Pointer ({})", output_name))
                .decorated(false)
                .build();
            win.add_css_class("magic-pointer-window");
            win.set_default_size(init_w as i32, init_h as i32);
            if let Some(ref mon) = mon_opt {
                win.fullscreen_on_monitor(mon);
            } else {
                win.fullscreen();
            }

            let state = Rc::new(RefCell::new(MonitorOverlayState::new(
                init_w,
                init_h,
                is_primary_focus,
            )));
            let overlay = Overlay::new();
            overlay.set_hexpand(true);
            overlay.set_vexpand(true);

            let canvas = DrawingArea::new();
            canvas.set_hexpand(true);
            canvas.set_vexpand(true);
            if let Some(blank) = gdk::Cursor::from_name("none", None) {
                canvas.set_cursor(Some(&blank));
            }
            overlay.set_child(Some(&canvas));

            shared.borrow_mut().windows.push(win.clone());
            shared.borrow_mut().canvases.push(canvas.clone());

            // ── Compact Frosted-Glass Blaze AI Motion Prompt Pill ───────────────
            let pill_card = GtkBox::new(Orientation::Vertical, 10);
            pill_card.add_css_class("mp-pill-card");
            pill_card.set_size_request(PILL_WIDTH as i32, -1);
            pill_card.set_halign(Align::Start);
            pill_card.set_valign(Align::Start);
            pill_card.set_visible(false);
            if let Some(default_cur) = gdk::Cursor::from_name("default", None) {
                pill_card.set_cursor(Some(&default_cur));
            }

            let open_popovers = Rc::new(Cell::new(0u32));

            {
                let hover_ctrl = EventControllerMotion::new();
                let st_enter = state.clone();
                let cv_enter = canvas.clone();
                hover_ctrl.connect_enter(move |_, _, _| {
                    st_enter.borrow_mut().hovering_pill = true;
                    cv_enter.queue_draw();
                });
                let st_leave = state.clone();
                let cv_leave = canvas.clone();
                let pops_leave = open_popovers.clone();
                hover_ctrl.connect_leave(move |_| {
                    if pops_leave.get() == 0 {
                        st_leave.borrow_mut().hovering_pill = false;
                        cv_leave.queue_draw();
                    }
                });
                pill_card.add_controller(hover_ctrl);
            }

            // Top row: thumbnails + hint + close button
            let top_row = GtkBox::new(Orientation::Horizontal, 8);
            let thumbs_box = GtkBox::new(Orientation::Horizontal, 8);
            thumbs_box.set_hexpand(true);
            top_row.append(&thumbs_box);

            let title_col = GtkBox::new(Orientation::Vertical, 2);
            title_col.set_valign(Align::Center);
            let brand_lbl = Label::new(Some("Blaze AI Motion"));
            brand_lbl.add_css_class("mp-title");
            brand_lbl.set_halign(Align::End);
            let hint_lbl = Label::new(Some(t(
                "+ Başka alan seçebilirsiniz",
                "+ Circle another area to compare",
            )));
            hint_lbl.add_css_class("mp-sub");
            hint_lbl.set_halign(Align::End);
            title_col.append(&brand_lbl);
            title_col.append(&hint_lbl);
            top_row.append(&title_col);

            let close_btn = Button::with_label("×");
            close_btn.add_css_class("mp-close-btn");
            close_btn.set_valign(Align::Start);
            {
                let close_all = close_all_windows.clone();
                close_btn.connect_clicked(move |_| close_all());
            }
            top_row.append(&close_btn);
            pill_card.append(&top_row);

        // Synced Blaze AI Motion Companion Character & Model selector strip
        let selector_row = GtkBox::new(Orientation::Horizontal, 8);

        let char_btn = Button::new();
        char_btn.add_css_class("mp-selector-btn");
        char_btn.set_tooltip_text(Some(t(
            "Aktif Blaze AI Motion karakterini seç",
            "Select active Blaze AI Motion character",
        )));
        let char_btn_box = GtkBox::new(Orientation::Horizontal, 6);
        let char_avatar_slot = GtkBox::new(Orientation::Horizontal, 0);
        char_avatar_slot.set_valign(Align::Center);
        let char_name_lbl = Label::new(None);
        char_name_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        char_name_lbl.set_max_width_chars(16);
        let char_caret = Label::new(Some("▾"));
        char_caret.add_css_class("mp-caret");
        char_btn_box.append(&char_avatar_slot);
        char_btn_box.append(&char_name_lbl);
        char_btn_box.append(&char_caret);
        char_btn.set_child(Some(&char_btn_box));
        selector_row.append(&char_btn);

        let model_btn = Button::new();
        model_btn.add_css_class("mp-model-btn");
        model_btn.set_hexpand(true);
        model_btn.set_halign(Align::End);
        model_btn.set_tooltip_text(Some(t(
            "Bulut veya yerel yapay zeka modelini seç",
            "Select cloud or local AI model",
        )));
        let model_btn_box = GtkBox::new(Orientation::Horizontal, 6);
        let model_name_lbl = Label::new(None);
        model_name_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        model_name_lbl.set_max_width_chars(24);
        let model_caret = Label::new(Some("▾"));
        model_caret.add_css_class("mp-caret");
        model_btn_box.append(&model_name_lbl);
        model_btn_box.append(&model_caret);
        model_btn.set_child(Some(&model_btn_box));
        selector_row.append(&model_btn);

        let (route_badge_btn, route_badge_lbl) =
            crate::ai_privacy::build_route_badge_button(&SolarConfig::load().omnibar);
        selector_row.append(&route_badge_btn);
        pill_card.append(&selector_row);

        // Quick smart action chips
        let chips_row = GtkBox::new(Orientation::Horizontal, 6);
        let chip_explain = Button::with_label(t("Açıkla", "Explain"));
        let chip_translate = Button::with_label(t("Çevir", "Translate"));
        let chip_ocr = Button::with_label(t("Metni çıkar", "Extract text"));
        let chip_compare = Button::with_label(t("Karşılaştır", "Compare"));
        chip_compare.set_visible(false);
        for b in [&chip_explain, &chip_translate, &chip_ocr, &chip_compare] {
            b.add_css_class("mp-chip");
            chips_row.append(b);
        }
        pill_card.append(&chips_row);

        // Prompt input + Send button
        let input_row = GtkBox::new(Orientation::Horizontal, 8);
        let prompt_entry = Entry::new();
        prompt_entry.add_css_class("mp-entry");
        prompt_entry.set_hexpand(true);
        let send_btn = Button::with_label(t("Sor", "Ask"));
        send_btn.add_css_class("mp-send-btn");
        input_row.append(&prompt_entry);
        input_row.append(&send_btn);
        pill_card.append(&input_row);

        // Sync active character avatar, name, model label, route badge, and placeholder from SolarConfig
        let sync_ai_selectors: Rc<dyn Fn()> = {
            let char_avatar_slot = char_avatar_slot.clone();
            let char_name_lbl = char_name_lbl.clone();
            let model_name_lbl = model_name_lbl.clone();
            let route_b = route_badge_btn.clone();
            let route_l = route_badge_lbl.clone();
            let prompt_entry = prompt_entry.clone();
            Rc::new(move || {
                let cfg = SolarConfig::load().omnibar;
                let (comp_name, shape, expr, color_hex, glasses) =
                    resolve_active_companion_visuals(&cfg);
                while let Some(child) = char_avatar_slot.first_child() {
                    char_avatar_slot.remove(&child);
                }
                let mini = build_static_mini_avatar_custom(shape, expr, &color_hex, glasses, 22);
                char_avatar_slot.append(&mini);
                char_name_lbl.set_text(&comp_name);

                let model_text = format_compact_model_label(&cfg);
                model_name_lbl.set_text(&model_text);
                crate::ai_privacy::update_route_badge(&route_b, &route_l, &cfg);

                let placeholder = t(
                    "Bu seçimi {} ile sor...",
                    "Ask {} about this selection...",
                )
                .replace("{}", &comp_name);
                prompt_entry.set_placeholder_text(Some(&placeholder));
            })
        };
        sync_ai_selectors();

        // Centered KVKK / Privacy Consent Gate overlay (shown before any AI interaction if unconsented)
        let consent_overlay_wrap = GtkBox::new(Orientation::Vertical, 0);
        consent_overlay_wrap.set_halign(Align::Center);
        consent_overlay_wrap.set_valign(Align::Center);
        consent_overlay_wrap.set_size_request(640, -1);
        consent_overlay_wrap.set_visible(false);
        if let Some(default_cur) = gdk::Cursor::from_name("default", None) {
            consent_overlay_wrap.set_cursor(Some(&default_cur));
        }
        {
            let hover_gate = EventControllerMotion::new();
            let st_e = state.clone();
            let cv_e = canvas.clone();
            hover_gate.connect_enter(move |_, _, _| {
                st_e.borrow_mut().hovering_pill = true;
                cv_e.queue_draw();
            });
            consent_overlay_wrap.add_controller(hover_gate);
        }

        let pending_cloud_selection: Rc<RefCell<Option<(BlazeAiProvider, String)>>> =
            Rc::new(RefCell::new(None));

        let show_consent_gate: Rc<dyn Fn(crate::ai_privacy::ConsentGateMode)> = {
            let wrap = consent_overlay_wrap.clone();
            let st_g = state.clone();
            let sh_g = shared.clone();
            let cv_g = canvas.clone();
            let sync_g = sync_ai_selectors.clone();
            let close_all_g = close_all_windows.clone();
            let pill_g = pill_card.clone();
            let pend_g = pending_cloud_selection.clone();
            let my_out_g = output_name.clone();
            Rc::new(move |mode: crate::ai_privacy::ConsentGateMode| {
                while let Some(ch) = wrap.first_child() {
                    wrap.remove(&ch);
                }
                let wrap_ok = wrap.clone();
                let st_ok = st_g.clone();
                let sh_ok = sh_g.clone();
                let cv_ok = cv_g.clone();
                let sync_ok = sync_g.clone();
                let pill_ok = pill_g.clone();
                let pend_ok = pend_g.clone();
                let my_out_ok = my_out_g.clone();
                let on_accepted: Rc<dyn Fn(solar_common::AiPrivacyConsentScope)> = Rc::new(move |scope| {
                    if let Some((prov, model_id)) = pend_ok.borrow_mut().take() {
                        if scope == solar_common::AiPrivacyConsentScope::CloudAndLocal {
                            let _ = SolarConfig::update(|c| {
                                c.omnibar.ai_provider = prov;
                                c.omnibar.ai_model = model_id;
                            });
                        }
                    }
                    wrap_ok.set_visible(false);
                    st_ok.borrow_mut().hovering_pill = false;
                    let should_show_pill = {
                        let sh = sh_ok.borrow();
                        !sh.regions.is_empty()
                            && sh.active_pill_output.as_deref() == Some(my_out_ok.as_str())
                    };
                    if should_show_pill {
                        pill_ok.set_visible(true);
                    }
                    sync_ok();
                    cv_ok.queue_draw();
                });
                let wrap_c = wrap.clone();
                let st_c = st_g.clone();
                let cv_c = cv_g.clone();
                let sync_c = sync_g.clone();
                let close_all_c = close_all_g.clone();
                let pend_c = pend_g.clone();
                let is_upgrade_or_view = matches!(
                    mode,
                    crate::ai_privacy::ConsentGateMode::UpgradeToCloud
                        | crate::ai_privacy::ConsentGateMode::ReadOnlyViewer
                );
                let on_cancel: Rc<dyn Fn()> = Rc::new(move || {
                    pend_c.borrow_mut().take();
                    if is_upgrade_or_view {
                        wrap_c.set_visible(false);
                        st_c.borrow_mut().hovering_pill = false;
                        sync_c();
                        cv_c.queue_draw();
                    } else {
                        close_all_c();
                    }
                });
                let card = crate::ai_privacy::build_ai_consent_gate_panel(
                    mode,
                    on_accepted,
                    Some(on_cancel),
                );
                wrap.append(&card);
                if mode == crate::ai_privacy::ConsentGateMode::FullCard {
                    pill_g.set_visible(false);
                }
                st_g.borrow_mut().hovering_pill = true;
                wrap.set_visible(true);
                cv_g.queue_draw();
            })
        };

        {
            let show_g = show_consent_gate.clone();
            route_badge_btn.connect_clicked(move |_| {
                let cfg = SolarConfig::load().omnibar;
                match crate::ai_privacy::check_ai_request_consent(&cfg) {
                    crate::ai_privacy::AiConsentVerdict::Allowed => {
                        show_g(crate::ai_privacy::ConsentGateMode::ReadOnlyViewer);
                    }
                    crate::ai_privacy::AiConsentVerdict::CloudConsentRequired { .. } => {
                        show_g(crate::ai_privacy::ConsentGateMode::UpgradeToCloud);
                    }
                    _ => {
                        show_g(crate::ai_privacy::ConsentGateMode::FullCard);
                    }
                }
            });
        }

        // Character selector popover (mirrors Blaze AI Motion companion roster & customizations)
        let char_pop = Popover::new();
        char_pop.set_parent(&char_btn);
        char_pop.set_has_arrow(false);
        char_pop.add_css_class("mp-popover");
        {
            let pop_w = char_pop.downgrade();
            char_btn.connect_destroy(move |_| {
                if let Some(p) = pop_w.upgrade() {
                    p.unparent();
                }
            });
        }
        {
            let pops_s = open_popovers.clone();
            let st_s = state.clone();
            let cv_s = canvas.clone();
            char_pop.connect_show(move |_| {
                pops_s.set(pops_s.get().saturating_add(1));
                st_s.borrow_mut().hovering_pill = true;
                cv_s.queue_draw();
            });
            let pops_c = open_popovers.clone();
            char_pop.connect_closed(move |_| {
                pops_c.set(pops_c.get().saturating_sub(1));
            });
        }
        let char_pop_box = GtkBox::new(Orientation::Vertical, 4);
        char_pop_box.set_size_request(255, -1);
        char_pop.set_child(Some(&char_pop_box));

        {
            let pbox = char_pop_box.clone();
            let pop = char_pop.clone();
            let sync_cb = sync_ai_selectors.clone();
            char_btn.connect_clicked(move |_| {
                while let Some(ch) = pbox.first_child() {
                    pbox.remove(&ch);
                }
                let cfg = SolarConfig::load();
                let active_ch = cfg.omnibar.active_character();

                let hdr = Label::new(Some(t(
                    "Blaze AI Karakteri",
                    "Blaze AI Character",
                )));
                hdr.add_css_class("mp-pop-heading");
                hdr.set_halign(Align::Start);
                pbox.append(&hdr);

                for ch in CompanionCharacter::ALL {
                    let is_act = active_ch == Some(ch);
                    let btn = Button::new();
                    btn.add_css_class("mp-pop-row");
                    if is_act {
                        btn.add_css_class("mp-pop-row-active");
                    }
                    let row = GtkBox::new(Orientation::Horizontal, 8);
                    let (vis_shape, vis_expr, vis_color, vis_glasses) =
                        resolve_character_visuals(ch, &cfg.omnibar);
                    let mini = build_static_mini_avatar_custom(
                        vis_shape,
                        vis_expr,
                        &vis_color,
                        vis_glasses,
                        24,
                    );
                    row.append(&mini);

                    let txt = GtkBox::new(Orientation::Vertical, 1);
                    txt.set_hexpand(true);
                    let nl = Label::new(Some(ch.display_name()));
                    nl.add_css_class("mp-pop-name");
                    nl.set_halign(Align::Start);
                    let rl = Label::new(Some(character_role_title(ch)));
                    rl.add_css_class("mp-pop-sub");
                    rl.set_halign(Align::Start);
                    rl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                    txt.append(&nl);
                    txt.append(&rl);
                    row.append(&txt);
                    btn.set_child(Some(&row));

                    let pop_c = pop.clone();
                    let sync_c = sync_cb.clone();
                    btn.connect_clicked(move |_| {
                        let _ = SolarConfig::update(|c| {
                            c.omnibar.apply_character_preset(ch);
                        });
                        pop_c.popdown();
                        sync_c();
                    });
                    pbox.append(&btn);
                }
                pop.popup();
            });
        }

        // Model selector popover (Cloud API models + live downloaded local Ollama models)
        let model_pop = Popover::new();
        model_pop.set_parent(&model_btn);
        model_pop.set_has_arrow(false);
        model_pop.add_css_class("mp-popover");
        {
            let pop_w = model_pop.downgrade();
            model_btn.connect_destroy(move |_| {
                if let Some(p) = pop_w.upgrade() {
                    p.unparent();
                }
            });
        }
        {
            let pops_s = open_popovers.clone();
            let st_s = state.clone();
            let cv_s = canvas.clone();
            model_pop.connect_show(move |_| {
                pops_s.set(pops_s.get().saturating_add(1));
                st_s.borrow_mut().hovering_pill = true;
                cv_s.queue_draw();
            });
            let pops_c = open_popovers.clone();
            model_pop.connect_closed(move |_| {
                pops_c.set(pops_c.get().saturating_sub(1));
            });
        }
        let model_pop_scroll = ScrolledWindow::new();
        model_pop_scroll.set_policy(PolicyType::Never, PolicyType::Automatic);
        model_pop_scroll.set_max_content_height(310);
        model_pop_scroll.set_propagate_natural_height(true);
        let model_pop_box = GtkBox::new(Orientation::Vertical, 4);
        model_pop_box.set_size_request(265, -1);
        model_pop_scroll.set_child(Some(&model_pop_box));
        model_pop.set_child(Some(&model_pop_scroll));

        {
            let pbox = model_pop_box.clone();
            let pop = model_pop.clone();
            let sync_cb = sync_ai_selectors.clone();
            let show_consent_gate = show_consent_gate.clone();
            let pending_cloud_selection = pending_cloud_selection.clone();
            model_btn.connect_clicked(move |_| {
                while let Some(ch) = pbox.first_child() {
                    pbox.remove(&ch);
                }
                let cfg = SolarConfig::load();
                let cur_prov = cfg.omnibar.ai_provider;
                let cur_model = cfg.omnibar.effective_ai_model();

                let hdr1 = Label::new(Some(t("Bulut API Modelleri", "Cloud API Models")));
                hdr1.add_css_class("mp-pop-heading");
                hdr1.set_halign(Align::Start);
                pbox.append(&hdr1);

                let mut cloud_entries: Vec<(BlazeAiProvider, String)> = vec![
                    (BlazeAiProvider::Gemini, "gemini-3.8-flash".to_string()),
                    (BlazeAiProvider::Gemini, "gemini-3.8-pro".to_string()),
                    (BlazeAiProvider::Gemini, "gemini-3.5-flash-lite".to_string()),
                    (
                        BlazeAiProvider::OpenAi,
                        BlazeAiProvider::OpenAi.default_model().to_string(),
                    ),
                    (
                        BlazeAiProvider::Anthropic,
                        BlazeAiProvider::Anthropic.default_model().to_string(),
                    ),
                    (
                        BlazeAiProvider::OpenAiCompatible,
                        BlazeAiProvider::OpenAiCompatible.default_model().to_string(),
                    ),
                ];
                if cur_prov != BlazeAiProvider::Ollama
                    && !cloud_entries
                        .iter()
                        .any(|(p, m)| *p == cur_prov && *m == cur_model)
                {
                    cloud_entries.insert(0, (cur_prov, cur_model.clone()));
                }

                for (prov, m_id) in cloud_entries {
                    let is_act = cur_prov == prov && cur_model == m_id;
                    let b = Button::new();
                    b.add_css_class("mp-pop-row");
                    if is_act {
                        b.add_css_class("mp-pop-row-active");
                    }
                    let col = GtkBox::new(Orientation::Vertical, 1);
                    let l1 = Label::new(Some(&m_id));
                    l1.add_css_class("mp-pop-name");
                    l1.set_halign(Align::Start);
                    l1.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                    let l2 = Label::new(Some(provider_display_name(prov)));
                    l2.add_css_class("mp-pop-sub");
                    l2.set_halign(Align::Start);
                    col.append(&l1);
                    col.append(&l2);
                    b.set_child(Some(&col));

                    let pop_c = pop.clone();
                    let sync_c = sync_cb.clone();
                    let m_sel = m_id.clone();
                    let show_up = show_consent_gate.clone();
                    let pend_sel = pending_cloud_selection.clone();
                    b.connect_clicked(move |_| {
                        let cur_omn = SolarConfig::load().omnibar;
                        let target_is_cloud = crate::ai_privacy::is_cloud_provider_target(
                            prov,
                            if cur_omn.ai_provider == prov {
                                &cur_omn.ai_custom_base_url
                            } else {
                                ""
                            },
                        );
                        pop_c.popdown();
                        if target_is_cloud && !cur_omn.allows_cloud_ai() {
                            // Do NOT mutate SolarConfig before Cloud consent is explicitly accepted!
                            *pend_sel.borrow_mut() = Some((prov, m_sel.clone()));
                            show_up(crate::ai_privacy::ConsentGateMode::UpgradeToCloud);
                            return;
                        }
                        let _ = SolarConfig::update(|c| {
                            c.omnibar.ai_provider = prov;
                            c.omnibar.ai_model = m_sel.clone();
                        });
                        sync_c();
                    });
                    pbox.append(&b);
                }

                pbox.append(&Separator::new(Orientation::Horizontal));

                let hdr2 = Label::new(Some(t(
                    "İndirilen Yerel Modeller",
                    "Downloaded Local Models",
                )));
                hdr2.add_css_class("mp-pop-heading");
                hdr2.set_halign(Align::Start);
                pbox.append(&hdr2);

                let ollama_url = if cur_prov == BlazeAiProvider::Ollama {
                    cfg.omnibar.effective_ai_base_url()
                } else {
                    BlazeAiProvider::Ollama.default_base_url().to_string()
                };
                let locals = if crate::ai_privacy::ensure_provider_probe_allowed(
                    &cfg.omnibar,
                    BlazeAiProvider::Ollama,
                    &ollama_url,
                )
                .is_ok()
                {
                    probe_ollama_models(&ollama_url).unwrap_or_default()
                } else {
                    Vec::new()
                };
                if locals.is_empty() {
                    let emp = Label::new(Some(t(
                        "Yerel Ollama modeli bulunamadı.",
                        "No local Ollama models detected.",
                    )));
                    emp.add_css_class("mp-pop-sub");
                    emp.set_halign(Align::Start);
                    emp.set_margin_start(6);
                    pbox.append(&emp);
                } else {
                    for lm in locals.into_iter().take(10) {
                        let is_act = cur_prov == BlazeAiProvider::Ollama && cur_model == lm;
                        let b = Button::new();
                        b.add_css_class("mp-pop-row");
                        if is_act {
                            b.add_css_class("mp-pop-row-active");
                        }
                        let col = GtkBox::new(Orientation::Vertical, 1);
                        let l1 = Label::new(Some(&lm));
                        l1.add_css_class("mp-pop-name");
                        l1.set_halign(Align::Start);
                        l1.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                        let l2 = Label::new(Some(provider_display_name(BlazeAiProvider::Ollama)));
                        l2.add_css_class("mp-pop-sub");
                        l2.set_halign(Align::Start);
                        col.append(&l1);
                        col.append(&l2);
                        b.set_child(Some(&col));

                        let pop_c = pop.clone();
                        let sync_c = sync_cb.clone();
                        b.connect_clicked(move |_| {
                            let _ = SolarConfig::update(|c| {
                                c.omnibar.ai_provider = BlazeAiProvider::Ollama;
                                c.omnibar.ai_model = lm.clone();
                            });
                            pop_c.popdown();
                            sync_c();
                        });
                        pbox.append(&b);
                    }
                }
                pop.popup();
            });
        }

        // Inline answer drawer (hidden until prompt is submitted)
        let answer_wrap = GtkBox::new(Orientation::Vertical, 8);
        answer_wrap.add_css_class("mp-answer-box");
        answer_wrap.set_visible(false);

        let answer_scroll = ScrolledWindow::new();
        answer_scroll.set_policy(PolicyType::Never, PolicyType::Automatic);
        answer_scroll.set_max_content_height(210);
        answer_scroll.set_propagate_natural_height(true);

        let answer_lbl = Label::new(None);
        answer_lbl.add_css_class("mp-answer-label");
        answer_lbl.set_wrap(true);
        answer_lbl.set_selectable(true);
        answer_lbl.set_xalign(0.0);
        answer_scroll.set_child(Some(&answer_lbl));
        answer_wrap.append(&answer_scroll);

        let answer_actions = GtkBox::new(Orientation::Horizontal, 8);
        let copy_btn = Button::with_label(t("Kopyala", "Copy"));
        copy_btn.add_css_class("mp-chip");
        {
            let lbl = answer_lbl.clone();
            copy_btn.connect_clicked(move |_| {
                let text = lbl.text().to_string();
                if let Some(display) = gdk::Display::default() {
                    display.clipboard().set_text(&text);
                }
            });
        }
        let open_studio_btn = Button::with_label(t("Blaze AI Motion'da Aç", "Open in Blaze AI Motion"));
        open_studio_btn.add_css_class("mp-chip");
        {
            let close_all = close_all_windows.clone();
            open_studio_btn.connect_clicked(move |_| {
                let _ = Command::new("solar-shell").arg("omnibar").spawn();
                close_all();
            });
        }
        answer_actions.append(&copy_btn);
        answer_actions.append(&open_studio_btn);
        answer_wrap.append(&answer_actions);
        pill_card.append(&answer_wrap);

        overlay.add_overlay(&pill_card);
        overlay.add_overlay(&consent_overlay_wrap);
        win.set_child(Some(&overlay));

        // Helper to refresh thumbnails and pill anchor position on this monitor
        let refresh_pill: Rc<dyn Fn()> = {
            let state = state.clone();
            let shared = shared.clone();
            let refresh_all = refresh_all_pills.clone();
            let thumbs_box = thumbs_box.clone();
            let pill_card = pill_card.clone();
            let chip_compare = chip_compare.clone();
            let canvas = canvas.clone();
            let prompt_entry = prompt_entry.clone();
            let my_output = output_name.clone();

            Rc::new(move || {
                while let Some(child) = thumbs_box.first_child() {
                    thumbs_box.remove(&child);
                }
                let (regions_snap, active_out) = {
                    let sh = shared.borrow();
                    (sh.regions.clone(), sh.active_pill_output.clone())
                };
                let (cw, ch) = {
                    let st = state.borrow();
                    (st.canvas_w, st.canvas_h)
                };

                if regions_snap.is_empty() || active_out.as_deref() != Some(my_output.as_str()) {
                    pill_card.set_visible(false);
                    // GTK4/Wayland does not reliably fire `leave` on hidden widgets; reset hover so cursor stays visible!
                    state.borrow_mut().hovering_pill = false;
                    canvas.queue_draw();
                    return;
                }

                chip_compare.set_visible(regions_snap.len() >= 2);

                for reg in &regions_snap {
                    let card = Overlay::new();
                    card.add_css_class("mp-thumb-card");
                    let texture = gdk::Texture::for_pixbuf(&reg.thumb);
                    let pic = GtkImage::from_paintable(Some(&texture));
                    pic.set_pixel_size(52);
                    card.set_child(Some(&pic));

                    let rm = Button::with_label("×");
                    rm.add_css_class("mp-thumb-rm");
                    rm.set_halign(Align::End);
                    rm.set_valign(Align::Start);
                    let reg_id = reg.id;
                    let sh_rm = shared.clone();
                    let refresh_rm = refresh_all.clone();
                    rm.connect_clicked(move |_| {
                        {
                            let mut sh = sh_rm.borrow_mut();
                            sh.regions.retain(|r| r.id != reg_id);
                            if sh.regions.is_empty() {
                                sh.active_pill_output = None;
                            } else if let Some(last) = sh.regions.last() {
                                sh.active_pill_output = Some(last.output_name.clone());
                            }
                        }
                        refresh_rm();
                    });
                    card.set_widget_name(&format!("reg-{}", reg_id));
                    card.add_overlay(&rm);
                    thumbs_box.append(&card);
                }

                if let Some(last_here) = regions_snap
                    .iter()
                    .rev()
                    .find(|r| r.output_name == my_output)
                    .or_else(|| regions_snap.last())
                {
                    let (ax, ay) =
                        compute_pill_anchor(last_here.rect, cw, ch, PILL_WIDTH, PILL_EST_HEIGHT);
                    pill_card.set_margin_start(ax);
                    pill_card.set_margin_top(ay);
                }
                pill_card.set_visible(true);
                prompt_entry.grab_focus();
                canvas.queue_draw();
            })
        };
        shared
            .borrow_mut()
            .pill_refreshers
            .push((output_name.clone(), refresh_pill.clone()));

        // Helper to dispatch multimodal query to Blaze AI Motion's configured provider
        let submit_query: Rc<dyn Fn(String)> = {
            let shared = shared.clone();
            let answer_wrap = answer_wrap.clone();
            let answer_lbl = answer_lbl.clone();
            let send_btn = send_btn.clone();
            let show_g = show_consent_gate.clone();

            Rc::new(move |prompt_text: String| {
                let cfg_now = SolarConfig::load().omnibar;
                match crate::ai_privacy::check_ai_request_consent(&cfg_now) {
                    crate::ai_privacy::AiConsentVerdict::Allowed => {}
                    crate::ai_privacy::AiConsentVerdict::CloudConsentRequired { .. } => {
                        show_g(crate::ai_privacy::ConsentGateMode::UpgradeToCloud);
                        return;
                    }
                    _ => {
                        show_g(crate::ai_privacy::ConsentGateMode::FullCard);
                        return;
                    }
                }
                let prompt = prompt_text.trim().to_string();
                if prompt.is_empty() {
                    return;
                }
                let visions: Vec<VisionAttachment> = shared
                    .borrow()
                    .regions
                    .iter()
                    .map(|r| r.vision.clone())
                    .collect();
                if visions.is_empty() {
                    return;
                }

                let active_name = SolarConfig::load().omnibar.effective_companion_name();
                answer_wrap.set_visible(true);
                let loading_msg = t(
                    "{} görseli inceliyor...",
                    "{} is analyzing your selection...",
                )
                .replace("{}", &active_name);
                answer_lbl.set_text(&loading_msg);
                send_btn.set_sensitive(false);

                let (tx, rx) = async_channel::bounded::<String>(1);
                std::thread::spawn(move || {
                    let cfg = SolarConfig::load().omnibar;
                    let secrets = BlazeAiSecrets::load();
                    let facts = LocalMemoryStore::load(false).memory_facts;
                    let user_history = ensure_user_turn_in_history(&[], &prompt, visions.len());

                    let reply = match send_chat_completion_with_session(
                        &cfg,
                        &secrets,
                        &facts,
                        &user_history,
                        &prompt,
                        &visions,
                        false,
                        "magic-pointer",
                        None,
                    ) {
                        Ok(ChatCompletionOutcome::Reply {
                            cleaned_text,
                            raw_text,
                            ..
                        }) => {
                            if cleaned_text.trim().is_empty() {
                                raw_text
                            } else {
                                cleaned_text
                            }
                        }
                        Ok(ChatCompletionOutcome::FallbackToWebSearch { .. }) => t(
                            "Görsel analizi için Blaze AI Motion içinde bir Gemini API anahtarı veya yerel Ollama görsel modeli (örn. qwen2.5vl) yapılandırın.",
                            "Configure a Gemini API key or a local Ollama vision model in Blaze AI Motion to analyze screen selections.",
                        )
                        .to_string(),
                        Err(e) => format!(
                            "{}: {}",
                            t("Blaze AI yanıt veremedi", "Blaze AI could not reply"),
                            e
                        ),
                    };
                    let _ = tx.send_blocking(reply);
                });

                let lbl = answer_lbl.clone();
                let btn = send_btn.clone();
                glib::MainContext::default().spawn_local(async move {
                    if let Ok(reply) = rx.recv().await {
                        lbl.set_text(&reply);
                    }
                    btn.set_sensitive(true);
                });
            })
        };

        // Wire quick chips, entry Enter, and Send button
        {
            let sub = submit_query.clone();
            let ent = prompt_entry.clone();
            send_btn.connect_clicked(move |_| sub(ent.text().to_string()));
        }
        {
            let sub = submit_query.clone();
            prompt_entry.connect_activate(move |e| sub(e.text().to_string()));
        }
        for (btn, prompt_tr, prompt_en) in [
            (
                &chip_explain,
                "Seçili ekrandaki içeriği kısa ve net şekilde açıkla.",
                "Explain what is shown in the selected screen area concisely.",
            ),
            (
                &chip_translate,
                "Seçili alandaki metni doğal Türkçeye çevir.",
                "Translate the text in the selected area clearly into English.",
            ),
            (
                &chip_ocr,
                "Seçili alandaki tüm metni olduğu gibi temiz şekilde çıkar.",
                "Extract all visible text from the selected area cleanly.",
            ),
            (
                &chip_compare,
                "Seçtiğim görselleri karşılaştır ve ortak/farklı noktalarını özetle.",
                "Compare these selected regions and summarize key similarities and differences.",
            ),
        ] {
            let sub = submit_query.clone();
            let ent = prompt_entry.clone();
            let p = t(prompt_tr, prompt_en).to_string();
            btn.connect_clicked(move |_| {
                ent.set_text(&p);
                sub(p.clone());
            });
        }

        // Pointer motion tracking on canvas (also hides cursor cleanly on monitors pointer left)
        {
            let motion = EventControllerMotion::new();
            let st_m = state.clone();
            let cv_m = canvas.clone();
            motion.connect_motion(move |_, x, y| {
                let mut s = st_m.borrow_mut();
                s.mouse_x = x;
                s.mouse_y = y;
                s.pointer_inside = true;
                cv_m.queue_draw();
            });
            let st_l = state.clone();
            let cv_l = canvas.clone();
            motion.connect_leave(move |_| {
                st_l.borrow_mut().pointer_inside = false;
                cv_l.queue_draw();
            });
            canvas.add_controller(motion);
        }

        // Freehand circle / box drag controller
        {
            let drag = GestureDrag::new();
            let st_begin = state.clone();
            let cv_begin = canvas.clone();
            let gate_begin = consent_overlay_wrap.clone();
            drag.connect_drag_begin(move |_, sx, sy| {
                if gate_begin.is_visible() {
                    return;
                }
                let mut s = st_begin.borrow_mut();
                s.dragging = true;
                s.mouse_x = sx;
                s.mouse_y = sy;
                s.active_points.clear();
                s.active_points.push((sx, sy));
                cv_begin.queue_draw();
            });

            let st_upd = state.clone();
            let cv_upd = canvas.clone();
            let gate_upd = consent_overlay_wrap.clone();
            drag.connect_drag_update(move |g, ox, oy| {
                if gate_upd.is_visible() {
                    return;
                }
                if let Some((sx, sy)) = g.start_point() {
                    let px = sx + ox;
                    let py = sy + oy;
                    let mut s = st_upd.borrow_mut();
                    if !s.dragging {
                        return;
                    }
                    s.mouse_x = px;
                    s.mouse_y = py;
                    s.active_points.push((px, py));
                    cv_upd.queue_draw();
                }
            });

            let st_end = state.clone();
            let sh_end = shared.clone();
            let scr_end = frozen_screen.clone();
            let refresh_end = refresh_all_pills.clone();
            let cv_end = canvas.clone();
            let gate_end = consent_overlay_wrap.clone();
            let out_end = output_name.clone();
            drag.connect_drag_end(move |g, ox, oy| {
                if gate_end.is_visible() {
                    return;
                }
                let (pts, cw, ch) = {
                    let mut s = st_end.borrow_mut();
                    if let Some((sx, sy)) = g.start_point() {
                        s.active_points.push((sx + ox, sy + oy));
                    }
                    s.dragging = false;
                    let p = std::mem::take(&mut s.active_points);
                    (p, s.canvas_w, s.canvas_h)
                };

                if let Some(rect) = compute_selection_rect(&pts, cw, ch) {
                    if let Some(ref screen_pb) = *scr_end {
                        if let Some((thumb, vision)) =
                            crop_region_from_pixbuf(screen_pb, rect, cw, ch)
                        {
                            let mut sh = sh_end.borrow_mut();
                            let id = sh.next_region_id;
                            sh.next_region_id += 1;
                            push_region_bounded(
                                &mut sh.regions,
                                CapturedRegion {
                                    id,
                                    output_name: out_end.clone(),
                                    rect,
                                    thumb,
                                    vision,
                                },
                                MAX_REGIONS,
                            );
                            sh.active_pill_output = Some(out_end.clone());
                        }
                    }
                    refresh_end();
                } else {
                    cv_end.queue_draw();
                }
            });
            canvas.add_controller(drag);
        }

        // Escape key dismisses open popovers / viewer overlay first, then closes ALL monitor overlays
        {
            let key_ctrl = EventControllerKey::new();
            let close_all_esc = close_all_windows.clone();
            let cp = char_pop.clone();
            let mp = model_pop.clone();
            let gate_esc = consent_overlay_wrap.clone();
            let st_esc = state.clone();
            let cv_esc = canvas.clone();
            let pend_esc = pending_cloud_selection.clone();
            key_ctrl.connect_key_pressed(move |_, key, _, _| {
                if key == gdk::Key::Escape {
                    if cp.is_visible() {
                        cp.popdown();
                        return glib::Propagation::Stop;
                    }
                    if mp.is_visible() {
                        mp.popdown();
                        return glib::Propagation::Stop;
                    }
                    if gate_esc.is_visible() && SolarConfig::load().omnibar.has_valid_ai_consent() {
                        pend_esc.borrow_mut().take();
                        gate_esc.set_visible(false);
                        st_esc.borrow_mut().hovering_pill = false;
                        cv_esc.queue_draw();
                        return glib::Propagation::Stop;
                    }
                    close_all_esc();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            win.add_controller(key_ctrl);
        }

        // 60 FPS Cairo Drawing Callback (isolated 1:1 per monitor)
        {
            let st_draw = state.clone();
            let sh_draw = shared.clone();
            let scr_draw = frozen_screen.clone();
            let my_out_draw = output_name.clone();
            canvas.set_draw_func(move |_area, cr, width, height| {
                let w = width as f64;
                let h = height as f64;
                let (mx, my, inside, hover_pill, dragging, active_pts) = {
                    let mut s = st_draw.borrow_mut();
                    s.canvas_w = w;
                    s.canvas_h = h;
                    (
                        s.mouse_x,
                        s.mouse_y,
                        s.pointer_inside,
                        s.hovering_pill,
                        s.dragging,
                        s.active_points.clone(),
                    )
                };
                let (elapsed_s, total_regions, regions_here) = {
                    let sh = sh_draw.borrow();
                    let list: Vec<(usize, SelectionRect)> = sh
                        .regions
                        .iter()
                        .enumerate()
                        .filter(|(_, r)| r.output_name == my_out_draw)
                        .map(|(global_idx, r)| (global_idx + 1, r.rect))
                        .collect();
                    (
                        sh.started_at.elapsed().as_secs_f64(),
                        sh.regions.len(),
                        list,
                    )
                };

                // 1. Frozen desktop screenshot for THIS monitor only (1:1 aspect ratio)
                if let Some(ref pb) = *scr_draw {
                    let sx = w / (pb.width().max(1) as f64);
                    let sy = h / (pb.height().max(1) as f64);
                    cr.save().ok();
                    cr.scale(sx, sy);
                    cr.set_source_pixbuf(pb, 0.0, 0.0);
                    let _ = cr.paint();
                    cr.restore().ok();
                } else {
                    cr.set_source_rgb(0.04, 0.05, 0.09);
                    let _ = cr.paint();
                }

                // 2. Soft dim veil outside selected regions on this monitor (using even-odd cutout)
                let dim_alpha = if total_regions > 0 || dragging {
                    0.46
                } else {
                    0.18
                };
                cr.save().ok();
                cr.set_fill_rule(cairo::FillRule::EvenOdd);
                cr.rectangle(0.0, 0.0, w, h);
                for &(_, r) in &regions_here {
                    draw_rounded_rect(cr, r.x, r.y, r.w, r.h, 14.0);
                }
                if dragging {
                    if let Some(live_r) = compute_selection_rect(&active_pts, w, h) {
                        draw_rounded_rect(cr, live_r.x, live_r.y, live_r.w, live_r.h, 14.0);
                    }
                }
                cr.set_source_rgba(0.02, 0.03, 0.07, dim_alpha);
                let _ = cr.fill();
                cr.restore().ok();

                // 3. Glowing animated prismatic frame around each captured region on this monitor
                let phase = (elapsed_s * 0.7).sin() * 0.5 + 0.5;
                for &(badge_num, r) in &regions_here {
                    draw_rounded_rect(cr, r.x, r.y, r.w, r.h, 14.0);
                    let grad = cairo::LinearGradient::new(
                        r.x,
                        r.y + r.h * phase * 0.3,
                        r.x + r.w,
                        r.y + r.h,
                    );
                    grad.add_color_stop_rgba(0.0, 0.22, 0.78, 1.0, 0.96);
                    grad.add_color_stop_rgba(0.5, 0.20, 0.88, 0.62, 0.96);
                    grad.add_color_stop_rgba(1.0, 0.58, 0.48, 1.0, 0.96);
                    let _ = cr.set_source(&grad);
                    cr.set_line_width(2.6);
                    let _ = cr.stroke();

                    // Global numbered pill badge at top-left corner (matches cross-monitor tray)
                    let bx = r.x + 8.0;
                    let by = r.y + 8.0;
                    draw_rounded_rect(cr, bx, by, 22.0, 22.0, 11.0);
                    cr.set_source_rgba(0.10, 0.22, 0.48, 0.92);
                    let _ = cr.fill_preserve();
                    cr.set_source_rgba(0.45, 0.80, 1.0, 0.85);
                    cr.set_line_width(1.2);
                    let _ = cr.stroke();
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.98);
                    cr.select_font_face("DM Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
                    cr.set_font_size(12.0);
                    cr.move_to(bx + 7.2, by + 15.2);
                    let _ = cr.show_text(&badge_num.to_string());
                }

                // 4. Live glowing prismatic lasso trail while dragging
                if dragging && active_pts.len() >= 2 {
                    if let Some(live_r) = compute_selection_rect(&active_pts, w, h) {
                        draw_rounded_rect(cr, live_r.x, live_r.y, live_r.w, live_r.h, 14.0);
                        cr.set_source_rgba(0.35, 0.80, 1.0, 0.45);
                        cr.set_line_width(1.6);
                        cr.set_dash(&[6.0, 5.0], elapsed_s * 30.0);
                        let _ = cr.stroke();
                        cr.set_dash(&[], 0.0);
                    }

                    // Outer soft neon stroke + bright inner core along freehand path
                    for &(lw, alpha) in &[(9.0, 0.24), (4.5, 0.72), (2.0, 0.98)] {
                        cr.move_to(active_pts[0].0, active_pts[0].1);
                        for &(px, py) in &active_pts[1..] {
                            cr.line_to(px, py);
                        }
                        if lw > 3.0 {
                            let lg = cairo::LinearGradient::new(
                                active_pts[0].0,
                                active_pts[0].1,
                                mx,
                                my,
                            );
                            lg.add_color_stop_rgba(0.0, 0.22, 0.78, 1.0, alpha);
                            lg.add_color_stop_rgba(0.5, 0.22, 0.88, 0.62, alpha);
                            lg.add_color_stop_rgba(1.0, 0.98, 0.78, 0.24, alpha);
                            let _ = cr.set_source(&lg);
                        } else {
                            cr.set_source_rgba(1.0, 1.0, 1.0, alpha);
                        }
                        cr.set_line_width(lw);
                        cr.set_line_cap(cairo::LineCap::Round);
                        cr.set_line_join(cairo::LineJoin::Round);
                        let _ = cr.stroke();
                    }
                }

                // 5. Custom Magic Pointer cursor + neon sparkle (only on monitor containing pointer)
                if inside && !hover_pill {
                    let show_hint = total_regions == 0 && !dragging;
                    draw_magic_cursor(cr, mx, my, elapsed_s, show_hint);
                }
            });
        }

        // 60 FPS animation tick while overlay is open
        {
            let cv_tick = canvas.clone();
            let win_weak = win.downgrade();
            glib::timeout_add_local(Duration::from_millis(16), move || {
                if win_weak.upgrade().is_none() {
                    return glib::ControlFlow::Break;
                }
                cv_tick.queue_draw();
                glib::ControlFlow::Continue
            });
        }

        // Closing any monitor window closes all monitor windows and cleans lock cleanly
        {
            let close_all_req = close_all_windows.clone();
            let sh_req = shared.clone();
            win.connect_close_request(move |_| {
                if !sh_req.borrow().closing {
                    close_all_req();
                }
                glib::Propagation::Proceed
            });
        }

        // Optional deterministic multi-region demo preview / consent gate on focused monitor
        if is_primary_focus {
            if !SolarConfig::load().omnibar.has_valid_ai_consent() {
                show_consent_gate(crate::ai_privacy::ConsentGateMode::FullCard);
            } else if demo_select {
                let st_demo = state.clone();
                let sh_demo = shared.clone();
                let scr_demo = frozen_screen.clone();
                let ref_demo = refresh_all_pills.clone();
                let ent_demo = prompt_entry.clone();
                let out_demo = output_name.clone();
                glib::timeout_add_local_once(Duration::from_millis(450), move || {
                    let (cw, ch) = {
                        let s = st_demo.borrow();
                        (s.canvas_w, s.canvas_h)
                    };
                    let r1 = SelectionRect {
                        x: cw * 0.10,
                        y: ch * 0.14,
                        w: cw * 0.28,
                        h: ch * 0.30,
                    };
                    let r2 = SelectionRect {
                        x: cw * 0.44,
                        y: ch * 0.18,
                        w: cw * 0.32,
                        h: ch * 0.30,
                    };
                    if let Some(ref pb) = *scr_demo {
                        let mut sh = sh_demo.borrow_mut();
                        for rect in [r1, r2] {
                            if let Some((thumb, vision)) =
                                crop_region_from_pixbuf(pb, rect, cw, ch)
                            {
                                let id = sh.next_region_id;
                                sh.next_region_id += 1;
                                push_region_bounded(
                                    &mut sh.regions,
                                    CapturedRegion {
                                        id,
                                        output_name: out_demo.clone(),
                                        rect,
                                        thumb,
                                        vision,
                                    },
                                    MAX_REGIONS,
                                );
                            }
                        }
                        sh.active_pill_output = Some(out_demo.clone());
                        let mut s = st_demo.borrow_mut();
                        s.mouse_x = r2.x + r2.w - 28.0;
                        s.mouse_y = r2.y + 34.0;
                    }
                    ent_demo.set_text(t(
                        "Bu iki alanı karşılaştır ve özetle",
                        "Compare these two regions and summarize them",
                    ));
                    ref_demo();
                });
            }
        }

        win.present();
        }
    });

    app.run_with_args::<&str>(&[]);
    let _ = fs::remove_file(&lock_path);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_selection_rect_handles_freehand_lasso_and_rejects_tiny_clicks() {
        // Tiny 4x4 click must be ignored
        assert!(compute_selection_rect(&[(100.0, 100.0), (104.0, 104.0)], 1280.0, 800.0).is_none());

        // Freehand circle points around (400, 300) with radius 80
        let pts: Vec<(f64, f64)> = (0..24)
            .map(|i| {
                let a = (i as f64 / 24.0) * PI * 2.0;
                (400.0 + a.cos() * 80.0, 300.0 + a.sin() * 80.0)
            })
            .collect();
        let rect = compute_selection_rect(&pts, 1280.0, 800.0).expect("must produce bbox");
        assert!((rect.x - 314.0).abs() < 2.0);
        assert!((rect.y - 214.0).abs() < 2.0);
        assert!((rect.w - 172.0).abs() < 2.0);
        assert!((rect.h - 172.0).abs() < 2.0);
    }

    #[test]
    fn compute_pill_anchor_flips_above_when_selection_is_near_bottom() {
        let top_sel = SelectionRect {
            x: 300.0,
            y: 100.0,
            w: 240.0,
            h: 160.0,
        };
        let (x1, y1) = compute_pill_anchor(top_sel, 1280.0, 800.0, 480.0, 188.0);
        assert!(y1 >= 270, "Pill should anchor below top selection, got y={y1}");
        assert!(x1 >= 16 && x1 + 480 <= 1280);

        let bot_sel = SelectionRect {
            x: 900.0,
            y: 620.0,
            w: 320.0,
            h: 150.0,
        };
        let (x2, y2) = compute_pill_anchor(bot_sel, 1280.0, 800.0, 480.0, 188.0);
        assert!(y2 < 620, "Pill must flip above bottom selection, got y={y2}");
        assert!(x2 + 480 <= 1264, "Pill must clamp inside right margin, got x={x2}");
    }

    #[test]
    fn resolve_active_companion_visuals_preserves_manual_customizations() {
        let mut cfg = OmnibarConfig::default();
        cfg.apply_character_preset(CompanionCharacter::Stolas);
        cfg.companion_color = "#eab308".to_string();
        cfg.companion_shape = CompanionShape::Circle;
        let (name, shape, _expr, color, glasses) = resolve_active_companion_visuals(&cfg);
        assert_eq!(name, "Stolas");
        assert_eq!(shape, CompanionShape::Circle);
        assert_eq!(color, "#eab308");
        assert!(glasses);
    }

    #[test]
    fn match_monitors_to_outputs_maps_connectors_and_handles_missing_metadata() {
        let niri = vec!["DP-1".to_string(), "HDMI-A-1".to_string(), "eDP-1".to_string()];
        let mapped = match_monitors_to_outputs(
            &[Some("HDMI-A-1".to_string()), None, Some("DP-1".to_string())],
            &niri,
        );
        assert_eq!(
            mapped,
            vec![
                Some("HDMI-A-1".to_string()),
                Some("eDP-1".to_string()),
                Some("DP-1".to_string()),
            ]
        );
    }

    #[test]
    fn crop_region_from_pixbuf_preserves_independent_aspect_ratios_across_landscape_and_portrait_monitors() {
        // Landscape 2K monitor (2560x1440 scaled 1.25 -> logical 2048x1152)
        let pb_land = gdk_pixbuf::Pixbuf::new(gdk_pixbuf::Colorspace::Rgb, false, 8, 2560, 1440)
            .expect("landscape pixbuf");
        let sel_land = SelectionRect {
            x: 100.0,
            y: 100.0,
            w: 400.0,
            h: 200.0,
        };
        let (_thumb_l, vis_l) =
            crop_region_from_pixbuf(&pb_land, sel_land, 2048.0, 1152.0).expect("crop landscape");
        assert_eq!(vis_l.width, 500);
        assert_eq!(vis_l.height, 250);

        // Rotated portrait monitor (1080x1920 @ 1.0x)
        let pb_port = gdk_pixbuf::Pixbuf::new(gdk_pixbuf::Colorspace::Rgb, false, 8, 1080, 1920)
            .expect("portrait pixbuf");
        let sel_port = SelectionRect {
            x: 80.0,
            y: 400.0,
            w: 300.0,
            h: 600.0,
        };
        let (_thumb_p, vis_p) =
            crop_region_from_pixbuf(&pb_port, sel_port, 1080.0, 1920.0).expect("crop portrait");
        assert_eq!(vis_p.width, 300);
        assert_eq!(vis_p.height, 600);
    }

    #[test]
    fn shared_region_list_evicts_oldest_across_monitors_at_max_regions() {
        let mut items: Vec<&str> = Vec::new();
        for tag in ["DP-1#1", "HDMI-A-1#2", "DP-1#3", "HDMI-A-1#4", "DP-1#5"] {
            push_region_bounded(&mut items, tag, MAX_REGIONS);
        }
        assert_eq!(items, vec!["HDMI-A-1#2", "DP-1#3", "HDMI-A-1#4", "DP-1#5"]);
    }
}
