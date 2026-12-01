// ==============================================================================
// Blaze Magic Pointer — Googlebook-Inspired Fullscreen Visual Selection &
// Compact Frosted-Glass Blaze AI Motion Multimodal Prompt Overlay (Pure Rust)
// ==============================================================================

use crate::blazeai::{
    send_chat_completion_with_session, BlazeAiSecrets, ChatCompletionOutcome, LocalMemoryStore,
};
use crate::magic_pointer_evdev::magic_pointer_overlay_lock_path;
use crate::voice_pipeline::{base64_encode, VisionAttachment};
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CssProvider, DrawingArea, Entry,
    EventControllerKey, EventControllerMotion, GestureDrag, Image as GtkImage, Label, Orientation,
    Overlay, PolicyType, ScrolledWindow,
};
use solar_common::config::SolarConfig;
use solar_common::t;
use std::cell::RefCell;
use std::f64::consts::PI;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, Instant};

const MAX_REGIONS: usize = 4;
const PILL_WIDTH: f64 = 480.0;
const PILL_EST_HEIGHT: f64 = 188.0;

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
    rect: SelectionRect,
    thumb: gdk_pixbuf::Pixbuf,
    vision: VisionAttachment,
}

struct OverlayState {
    started_at: Instant,
    mouse_x: f64,
    mouse_y: f64,
    pointer_inside: bool,
    hovering_pill: bool,
    dragging: bool,
    active_points: Vec<(f64, f64)>,
    regions: Vec<CapturedRegion>,
    next_region_id: u64,
    canvas_w: f64,
    canvas_h: f64,
}

impl OverlayState {
    fn new() -> Self {
        Self {
            started_at: Instant::now(),
            mouse_x: 640.0,
            mouse_y: 360.0,
            pointer_inside: true,
            hovering_pill: false,
            dragging: false,
            active_points: Vec::new(),
            regions: Vec::new(),
            next_region_id: 1,
            canvas_w: 1280.0,
            canvas_h: 800.0,
        }
    }
}

fn capture_frozen_screen_pixbuf() -> Option<gdk_pixbuf::Pixbuf> {
    let rt_dir = solar_common::get_solar_runtime_dir();
    let _ = fs::create_dir_all(&rt_dir);
    let _ = fs::set_permissions(&rt_dir, fs::Permissions::from_mode(0o700));
    let tmp_png = rt_dir.join(format!("magic-screen-{}.png", std::process::id()));

    let ok = Command::new("/usr/bin/grim")
        .arg(&tmp_png)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    let pixbuf = if ok && tmp_png.is_file() {
        gdk_pixbuf::Pixbuf::from_file(&tmp_png).ok()
    } else {
        None
    };
    let _ = fs::remove_file(&tmp_png);
    pixbuf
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
    let accent = &tokens.accent_hex;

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
    background: rgba(255, 255, 255, 0.08);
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
.mp-chip {{
    background: {chip_bg};
    color: {fg};
    border: 1px solid rgba(255, 255, 255, 0.14);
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
    color: #06101e;
    border-radius: 12px;
    padding: 8px 14px;
    font-weight: 700;
    font-size: 12px;
    border: none;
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

/// Launches the fullscreen Wayland Blaze Magic Pointer overlay.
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

    let frozen_screen = Rc::new(capture_frozen_screen_pixbuf());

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

        let win = ApplicationWindow::builder()
            .application(app)
            .title("Blaze Magic Pointer")
            .decorated(false)
            .build();
        win.add_css_class("magic-pointer-window");
        win.set_default_size(1280, 800);
        win.fullscreen();

        let state = Rc::new(RefCell::new(OverlayState::new()));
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

        // Track pointer entering/leaving the pill so custom cursor hides over UI controls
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
            hover_ctrl.connect_leave(move |_| {
                st_leave.borrow_mut().hovering_pill = false;
                cv_leave.queue_draw();
            });
            pill_card.add_controller(hover_ctrl);
        }

        // Top row: thumbnails + title + close button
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
            let w = win.clone();
            close_btn.connect_clicked(move |_| w.close());
        }
        top_row.append(&close_btn);
        pill_card.append(&top_row);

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
        prompt_entry.set_placeholder_text(Some(t(
            "Bu seçimi Blaze AI Motion'a sor...",
            "Ask Blaze AI Motion about this selection...",
        )));
        let send_btn = Button::with_label(t("Sor", "Ask"));
        send_btn.add_css_class("mp-send-btn");
        input_row.append(&prompt_entry);
        input_row.append(&send_btn);
        pill_card.append(&input_row);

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
            let w = win.clone();
            open_studio_btn.connect_clicked(move |_| {
                let _ = Command::new("solar-shell").arg("omnibar").spawn();
                w.close();
            });
        }
        answer_actions.append(&copy_btn);
        answer_actions.append(&open_studio_btn);
        answer_wrap.append(&answer_actions);
        pill_card.append(&answer_wrap);

        overlay.add_overlay(&pill_card);
        win.set_child(Some(&overlay));

        // Helper to refresh thumbnails and pill anchor position
        let refresh_pill: Rc<dyn Fn()> = {
            let state = state.clone();
            let thumbs_box = thumbs_box.clone();
            let pill_card = pill_card.clone();
            let chip_compare = chip_compare.clone();
            let canvas = canvas.clone();
            let prompt_entry = prompt_entry.clone();

            Rc::new(move || {
                while let Some(child) = thumbs_box.first_child() {
                    thumbs_box.remove(&child);
                }
                let (regions_snap, cw, ch) = {
                    let st = state.borrow();
                    (st.regions.clone(), st.canvas_w, st.canvas_h)
                };

                if regions_snap.is_empty() {
                    pill_card.set_visible(false);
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
                    let st_rm = state.clone();
                    let cv_rm = canvas.clone();
                    let pill_rm = pill_card.clone();
                    let tb_rm = thumbs_box.clone();
                    let cmp_rm = chip_compare.clone();
                    rm.connect_clicked(move |_| {
                        let empty = {
                            let mut st = st_rm.borrow_mut();
                            st.regions.retain(|r| r.id != reg_id);
                            cmp_rm.set_visible(st.regions.len() >= 2);
                            st.regions.is_empty()
                        };
                        if empty {
                            pill_rm.set_visible(false);
                        }
                        if let Some(parent_card) = tb_rm.first_child() {
                            // Remove corresponding widget cleanly
                            let mut cur = Some(parent_card);
                            while let Some(w) = cur {
                                let next = w.next_sibling();
                                if w.widget_name().as_str() == format!("reg-{}", reg_id) {
                                    tb_rm.remove(&w);
                                    break;
                                }
                                cur = next;
                            }
                        }
                        cv_rm.queue_draw();
                    });
                    card.set_widget_name(&format!("reg-{}", reg_id));
                    card.add_overlay(&rm);
                    thumbs_box.append(&card);
                }

                if let Some(last) = regions_snap.last() {
                    let (ax, ay) = compute_pill_anchor(last.rect, cw, ch, PILL_WIDTH, PILL_EST_HEIGHT);
                    pill_card.set_margin_start(ax);
                    pill_card.set_margin_top(ay);
                }
                pill_card.set_visible(true);
                prompt_entry.grab_focus();
                canvas.queue_draw();
            })
        };

        // Helper to dispatch multimodal query to Blaze AI Motion's configured provider
        let submit_query: Rc<dyn Fn(String)> = {
            let state = state.clone();
            let answer_wrap = answer_wrap.clone();
            let answer_lbl = answer_lbl.clone();
            let send_btn = send_btn.clone();

            Rc::new(move |prompt_text: String| {
                let prompt = prompt_text.trim().to_string();
                if prompt.is_empty() {
                    return;
                }
                let visions: Vec<VisionAttachment> = state
                    .borrow()
                    .regions
                    .iter()
                    .map(|r| r.vision.clone())
                    .collect();
                if visions.is_empty() {
                    return;
                }

                answer_wrap.set_visible(true);
                answer_lbl.set_text(t(
                    "Blaze AI Motion görseli inceliyor...",
                    "Blaze AI Motion is analyzing your selection...",
                ));
                send_btn.set_sensitive(false);

                let (tx, rx) = async_channel::bounded::<String>(1);
                std::thread::spawn(move || {
                    let cfg = SolarConfig::load().omnibar;
                    let secrets = BlazeAiSecrets::load();
                    let facts = LocalMemoryStore::load(false).memory_facts;

                    let reply = match send_chat_completion_with_session(
                        &cfg,
                        &secrets,
                        &facts,
                        &[],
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

        // Pointer motion tracking on canvas
        {
            let motion = EventControllerMotion::new();
            let st = state.clone();
            let cv = canvas.clone();
            motion.connect_motion(move |_, x, y| {
                let mut s = st.borrow_mut();
                s.mouse_x = x;
                s.mouse_y = y;
                s.pointer_inside = true;
                cv.queue_draw();
            });
            canvas.add_controller(motion);
        }

        // Freehand circle / box drag controller
        {
            let drag = GestureDrag::new();
            let st_begin = state.clone();
            let cv_begin = canvas.clone();
            drag.connect_drag_begin(move |_, sx, sy| {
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
            drag.connect_drag_update(move |g, ox, oy| {
                if let Some((sx, sy)) = g.start_point() {
                    let px = sx + ox;
                    let py = sy + oy;
                    let mut s = st_upd.borrow_mut();
                    s.mouse_x = px;
                    s.mouse_y = py;
                    s.active_points.push((px, py));
                    cv_upd.queue_draw();
                }
            });

            let st_end = state.clone();
            let scr_end = frozen_screen.clone();
            let refresh_end = refresh_pill.clone();
            let cv_end = canvas.clone();
            drag.connect_drag_end(move |g, ox, oy| {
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
                        if let Some((thumb, vision)) = crop_region_from_pixbuf(screen_pb, rect, cw, ch) {
                            let mut s = st_end.borrow_mut();
                            if s.regions.len() >= MAX_REGIONS {
                                s.regions.remove(0);
                            }
                            let id = s.next_region_id;
                            s.next_region_id += 1;
                            s.regions.push(CapturedRegion {
                                id,
                                rect,
                                thumb,
                                vision,
                            });
                        }
                    }
                    refresh_end();
                } else {
                    cv_end.queue_draw();
                }
            });
            canvas.add_controller(drag);
        }

        // Escape key closes overlay instantly
        {
            let key_ctrl = EventControllerKey::new();
            let w = win.clone();
            key_ctrl.connect_key_pressed(move |_, key, _, _| {
                if key == gdk::Key::Escape {
                    w.close();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            win.add_controller(key_ctrl);
        }

        // 60 FPS Cairo Drawing Callback
        {
            let st_draw = state.clone();
            let scr_draw = frozen_screen.clone();
            canvas.set_draw_func(move |_area, cr, width, height| {
                let w = width as f64;
                let h = height as f64;
                let (mx, my, inside, hover_pill, dragging, elapsed_s, active_pts, regions) = {
                    let mut s = st_draw.borrow_mut();
                    s.canvas_w = w;
                    s.canvas_h = h;
                    (
                        s.mouse_x,
                        s.mouse_y,
                        s.pointer_inside,
                        s.hovering_pill,
                        s.dragging,
                        s.started_at.elapsed().as_secs_f64(),
                        s.active_points.clone(),
                        s.regions.iter().map(|r| (r.id, r.rect)).collect::<Vec<_>>(),
                    )
                };

                // 1. Frozen desktop screenshot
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

                // 2. Soft dim veil outside selected regions (using even-odd cutout)
                let dim_alpha = if !regions.is_empty() || dragging {
                    0.46
                } else {
                    0.18
                };
                cr.save().ok();
                cr.set_fill_rule(cairo::FillRule::EvenOdd);
                cr.rectangle(0.0, 0.0, w, h);
                for &(_, r) in &regions {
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

                // 3. Glowing animated prismatic frame around each captured region
                let phase = (elapsed_s * 0.7).sin() * 0.5 + 0.5;
                for (idx, &(_, r)) in regions.iter().enumerate() {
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

                    // Numbered pill badge at top-left corner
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
                    let _ = cr.show_text(&(idx + 1).to_string());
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

                // 5. Custom Magic Pointer cursor + neon sparkle (hidden while interacting with prompt pill)
                if inside && !hover_pill {
                    let show_hint = regions.is_empty() && !dragging;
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

        // Clean up single-instance lock on window close
        {
            let lp = lock_cleanup.clone();
            win.connect_close_request(move |_| {
                let _ = fs::remove_file(&lp);
                glib::Propagation::Proceed
            });
        }

        // Optional deterministic multi-region demo preview (used by QEMU visual verification)
        if demo_select {
            let st_demo = state.clone();
            let scr_demo = frozen_screen.clone();
            let ref_demo = refresh_pill.clone();
            let ent_demo = prompt_entry.clone();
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
                    let mut s = st_demo.borrow_mut();
                    for rect in [r1, r2] {
                        if let Some((thumb, vision)) = crop_region_from_pixbuf(pb, rect, cw, ch) {
                            let id = s.next_region_id;
                            s.next_region_id += 1;
                            s.regions.push(CapturedRegion {
                                id,
                                rect,
                                thumb,
                                vision,
                            });
                        }
                    }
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

        win.present();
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
}
