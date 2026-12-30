// ==============================================================================
// SolarUI Settings v2 — Living Expressive (Part 3) Pure-Rust Cairo 35-Shape Art
// Implements Google Material 3 Expressive organic shapes (`12-sided cookie`,
// `4-leaf clover`, `sunny`, `soft burst`) with real Google HCT tonal color
// harmony (`resolve_expressive_palette`) and Vivo OriginOS 6 serene spacing.
// - Zero dot-matrix elements (strict separation from Part 1 Blaze Kinetic)
// - Zero specular glass 3D sheen (strict separation from Part 2 Solar Glass)
// - Fully reactive to `is_light`, `accent_rgb`, and `expressive_scheme` cells
// ==============================================================================

use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, DrawingArea, Label, Orientation, Overlay};
use solar_common::{
    resolve_expressive_palette, t, BlazeExpressiveScheme, ResolvedExpressivePalette,
};
use std::cell::Cell;
use std::f64::consts::PI;
use std::rc::Rc;

use crate::settings_v2::components::{active_raw_accent_hex, cairo_rounded_rect};

fn rgb_to_hex(rgb: (u8, u8, u8)) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb.0, rgb.1, rgb.2)
}

/// Resolves the live HCT palette using the un-darkened raw seed hex synced from
/// `effective_pack_appearance` so Cairo art matches `theme_expressive.rs` CSS with
/// zero Light-mode HCT drift.
fn resolve_live_palette(
    accent_rgb: (u8, u8, u8),
    is_light: bool,
    scheme: BlazeExpressiveScheme,
) -> ResolvedExpressivePalette {
    let raw = active_raw_accent_hex();
    let seed = if raw.is_empty() {
        rgb_to_hex(accent_rgb)
    } else {
        raw
    };
    resolve_expressive_palette(&seed, is_light, scheme)
}

fn to_f(rgb: (u8, u8, u8)) -> (f64, f64, f64) {
    (
        rgb.0 as f64 / 255.0,
        rgb.1 as f64 / 255.0,
        rgb.2 as f64 / 255.0,
    )
}

/// Official Material 3 Expressive scalloped organic shape (`8-sided / 10-sided /
/// 12-sided cookie` & `sunny` from `m3e_shape_02.png`).
pub fn cairo_scalloped_cookie(
    cr: &cairo::Context,
    cx: f64,
    cy: f64,
    radius: f64,
    lobes: usize,
    amplitude: f64,
) {
    let steps = (lobes * 14).max(84);
    let lobes_f = lobes as f64;
    for i in 0..=steps {
        let theta = (i as f64 / steps as f64) * 2.0 * PI;
        let r = radius * (1.0 + amplitude * (lobes_f * theta).cos());
        let x = cx + r * theta.cos();
        let y = cy + r * theta.sin();
        if i == 0 {
            cr.move_to(x, y);
        } else {
            cr.line_to(x, y);
        }
    }
    cr.close_path();
}

/// Official Material 3 Expressive `4-leaf clover` organic shape (`m3e_shape_02.png`).
pub fn cairo_four_leaf_clover(cr: &cairo::Context, cx: f64, cy: f64, radius: f64) {
    let steps = 96;
    for i in 0..=steps {
        let theta = (i as f64 / steps as f64) * 2.0 * PI;
        let wave = (4.0 * (theta + PI * 0.25)).cos();
        let r = radius * (0.86 + 0.16 * wave);
        let x = cx + r * theta.cos();
        let y = cy + r * theta.sin();
        if i == 0 {
            cr.move_to(x, y);
        } else {
            cr.line_to(x, y);
        }
    }
    cr.close_path();
}

/// Overlapping Material 3 Expressive 4-leaf clover + scalloped sunny gem artwork
/// for the `Living Expressive` Design Language Pack selector card (48x42px).
pub fn expressive_pack_art(
    is_light: Rc<Cell<bool>>,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
    scheme: Rc<Cell<BlazeExpressiveScheme>>,
) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(48);
    area.set_content_height(42);
    area.set_valign(Align::Center);

    area.set_draw_func(move |_, cr, w, h| {
        let wf = w as f64;
        let hf = h as f64;
        let light = is_light.get();
        let raw = active_raw_accent_hex();
        let seed_hex = if raw.is_empty() {
            rgb_to_hex(accent_rgb.get())
        } else {
            raw.to_ascii_lowercase()
        };
        // Always preview expressive lavender/iris harmony when user is on monochrome/red stock
        let preview_seed = if seed_hex == "#e02626"
            || seed_hex == "#d71921"
            || seed_hex == "#e4e4e7"
            || seed_hex == "#171717"
        {
            "#6750a4".to_string()
        } else {
            seed_hex
        };
        let pal = resolve_expressive_palette(&preview_seed, light, scheme.get());
        let (pr, pg, pb) = to_f(pal.primary_rgb);
        let (tcr, tcg, tcb) = to_f(pal.tertiary_container_rgb);
        let (tr, tg, tb) = to_f(pal.tertiary_rgb);
        let (pcr, pcg, pcb) = to_f(pal.primary_container_rgb);

        // Back organic tertiary scalloped sunny
        cairo_scalloped_cookie(cr, wf * 0.64, hf * 0.38, 13.5, 9, 0.085);
        cr.set_source_rgba(tcr, tcg, tcb, 0.96);
        let _ = cr.fill();

        // Subtle tertiary core dot inside back shape
        cr.arc(wf * 0.64, hf * 0.38, 4.6, 0.0, 2.0 * PI);
        cr.set_source_rgba(tr, tg, tb, 0.85);
        let _ = cr.fill();

        // Front playful 4-leaf clover in vivid primaryContainer with solid primary inner petal
        cairo_four_leaf_clover(cr, wf * 0.36, hf * 0.58, 14.5);
        cr.set_source_rgba(pcr, pcg, pcb, 0.98);
        let _ = cr.fill();

        cairo_four_leaf_clover(cr, wf * 0.36, hf * 0.58, 8.2);
        cr.set_source_rgba(pr, pg, pb, 0.96);
        let _ = cr.fill();
    });
    area
}

/// Scalloped 12-sided cookie Material 3 Expressive brand medallion for the tonal
/// navigation sidebar profile card (`BlazeOS · SolarEvolution`).
pub fn expressive_brand_medallion(
    size: i32,
    is_light: Rc<Cell<bool>>,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
    scheme: Rc<Cell<BlazeExpressiveScheme>>,
) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(size);
    area.set_content_height(size);
    area.set_halign(Align::Center);
    area.set_valign(Align::Center);

    area.set_draw_func(move |_, cr, w, h| {
        let wf = w as f64;
        let hf = h as f64;
        let cx = wf * 0.5;
        let cy = hf * 0.5;
        let pal = resolve_live_palette(accent_rgb.get(), is_light.get(), scheme.get());
        let (pcr, pcg, pcb) = to_f(pal.primary_container_rgb);
        let (pr, pg, pb) = to_f(pal.primary_rgb);
        let (tr, tg, tb) = to_f(pal.tertiary_rgb);

        // 10-sided scalloped cookie base in primaryContainer
        cairo_scalloped_cookie(cr, cx, cy, wf * 0.44, 10, 0.075);
        cr.set_source_rgba(pcr, pcg, pcb, 1.0);
        let _ = cr.fill();

        // Inner bold 4-leaf clover in solid primary
        cairo_four_leaf_clover(cr, cx, cy, wf * 0.25);
        cr.set_source_rgba(pr, pg, pb, 0.96);
        let _ = cr.fill();

        // Playful tertiary center dot
        cr.arc(cx, cy, wf * 0.085, 0.0, 2.0 * PI);
        cr.set_source_rgba(tr, tg, tb, 1.0);
        let _ = cr.fill();
    });
    area
}

/// Flagship Material 3 Expressive `About` Hero Showcase:
/// dynamic HCT tonal organic shapes (`12-sided cookie`, `4-leaf clover`, soft pill blobs)
/// + bold Google Sans Flex `BlazeOS SolarEvolution` display typography + tonal pill badges.
pub fn expressive_about_hero(
    os_version: String,
    base_label: String,
    is_light: Rc<Cell<bool>>,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
    scheme: Rc<Cell<BlazeExpressiveScheme>>,
) -> Overlay {
    let art = DrawingArea::new();
    art.set_content_height(216);
    art.set_hexpand(true);

    let light_d = is_light.clone();
    let accent_d = accent_rgb.clone();
    let scheme_d = scheme.clone();
    art.set_draw_func(move |_, cr, w, h| {
        let wf = w as f64;
        let hf = h as f64;
        let light = light_d.get();
        let pal = resolve_live_palette(accent_d.get(), light, scheme_d.get());
        let (pcr, pcg, pcb) = to_f(pal.primary_container_rgb);
        let (scr, scg, scb) = to_f(pal.secondary_container_rgb);
        let (tcr, tcg, tcb) = to_f(pal.tertiary_container_rgb);
        let (pr, pg, pb) = to_f(pal.primary_rgb);
        let (tr, tg, tb) = to_f(pal.tertiary_rgb);

        cairo_rounded_rect(cr, 0.0, 0.0, wf, hf, 28.0);
        cr.clip();

        // Base tonal primaryContainer wash
        let bg = cairo::LinearGradient::new(0.0, 0.0, wf, hf);
        bg.add_color_stop_rgb(0.0, pcr, pcg, pcb);
        bg.add_color_stop_rgb(0.58, scr, scg, scb);
        bg.add_color_stop_rgb(1.0, tcr, tcg, tcb);
        let _ = cr.set_source(&bg);
        let _ = cr.paint();

        // Large decorative 12-sided scalloped cookie floating on the right
        cairo_scalloped_cookie(cr, wf * 0.87, hf * 0.50, hf * 0.58, 12, 0.065);
        cr.set_source_rgba(pr, pg, pb, if light { 0.14 } else { 0.22 });
        let _ = cr.fill();

        // Decorative 4-leaf clover anchored softly at bottom-left
        cairo_four_leaf_clover(cr, wf * 0.10, hf * 0.84, hf * 0.44);
        cr.set_source_rgba(tr, tg, tb, if light { 0.16 } else { 0.24 });
        let _ = cr.fill();

        // Smaller playful accent sunny accent near top-left
        cairo_scalloped_cookie(cr, wf * 0.18, hf * 0.20, 26.0, 8, 0.09);
        cr.set_source_rgba(pr, pg, pb, if light { 0.13 } else { 0.18 });
        let _ = cr.fill();
    });

    let overlay = Overlay::new();
    overlay.set_child(Some(&art));

    let content = GtkBox::new(Orientation::Vertical, 6);
    content.set_halign(Align::Center);
    content.set_valign(Align::Center);

    let title = Label::new(Some("BlazeOS SolarEvolution"));
    title.add_css_class("v2-exp-hero-title");
    content.append(&title);

    let ver = Label::new(Some(&format!("{} · {}", os_version, base_label)));
    ver.add_css_class("v2-exp-hero-ver");
    ver.add_css_class("v2-tabular");
    content.append(&ver);

    let pills = GtkBox::new(Orientation::Horizontal, 8);
    pills.set_halign(Align::Center);
    pills.set_margin_top(8);

    let live_pill = Label::new(Some(t("Sistem güncel", "Version up to date")));
    live_pill.add_css_class("v2-exp-hero-pill");
    pills.append(&live_pill);

    let pack_pill = Label::new(Some("Living Expressive · Part 3"));
    pack_pill.add_css_class("v2-exp-hero-pill");
    pills.append(&pack_pill);

    content.append(&pills);
    overlay.add_overlay(&content);
    overlay
}

/// Chunky Material 3 Expressive 3-arc HCT tonal telemetry rings (`primary`,
/// `secondary`, `tertiary`) anchored inside a soft scalloped cookie medallion.
pub fn expressive_telemetry_rings(
    cpu_ratio: f64,
    ram_ratio: f64,
    disk_ratio: f64,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
    is_light: Rc<Cell<bool>>,
    scheme: Rc<Cell<BlazeExpressiveScheme>>,
    size: i32,
) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(size);
    area.set_content_height(size);
    area.set_valign(Align::Center);
    area.set_halign(Align::Center);

    area.set_draw_func(move |_, cr, w, h| {
        let cx = w as f64 * 0.5;
        let cy = h as f64 * 0.5;
        let min_d = w.min(h) as f64;
        let light = is_light.get();
        let pal = resolve_live_palette(accent_rgb.get(), light, scheme.get());
        let (pcr, pcg, pcb) = to_f(pal.primary_container_rgb);
        let (pr, pg, pb) = to_f(pal.primary_rgb);
        let (sr, sg, sb) = to_f(pal.secondary_rgb);
        let (tr, tg, tb) = to_f(pal.tertiary_rgb);

        // Soft 12-sided scalloped backdrop container
        cairo_scalloped_cookie(cr, cx, cy, min_d * 0.46, 12, 0.045);
        cr.set_source_rgba(pcr, pcg, pcb, if light { 0.48 } else { 0.30 });
        let _ = cr.fill();

        let rings: [(f64, f64, (f64, f64, f64)); 3] = [
            (min_d * 0.37, cpu_ratio.clamp(0.08, 1.0), (pr, pg, pb)),
            (min_d * 0.26, ram_ratio.clamp(0.08, 1.0), (tr, tg, tb)),
            (min_d * 0.155, disk_ratio.clamp(0.08, 1.0), (sr, sg, sb)),
        ];
        let stroke = (min_d * 0.082).clamp(6.4, 10.2);
        let track_alpha = if light { 0.16 } else { 0.18 };

        cr.set_line_cap(cairo::LineCap::Round);
        for (rad, ratio, (r, g, b)) in rings {
            cr.set_line_width(stroke);
            cr.set_source_rgba(r, g, b, track_alpha);
            cr.arc(cx, cy, rad, 0.0, 2.0 * PI);
            let _ = cr.stroke();

            let start = -PI * 0.5;
            let end = start + 2.0 * PI * ratio;
            cr.set_source_rgba(r, g, b, 0.98);
            cr.arc(cx, cy, rad, start, end);
            let _ = cr.stroke();
        }
    });
    area
}

/// Chunky Android 16 QPR1 Material 3 Expressive segmented pill storage bar
/// (`18px` tall rounded capsules with crisp `3px` tonal separation gaps).
pub fn expressive_storage_bar(
    used_ratio: f64,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
    is_light: Rc<Cell<bool>>,
    scheme: Rc<Cell<BlazeExpressiveScheme>>,
) -> DrawingArea {
    let ratio = used_ratio.clamp(0.0, 1.0);
    let area = DrawingArea::new();
    area.set_content_height(18);
    area.set_hexpand(true);

    area.set_draw_func(move |_, cr, w, h| {
        let wf = w as f64;
        let hf = h as f64;
        let r = hf * 0.5;
        let light = is_light.get();
        let pal = resolve_live_palette(accent_rgb.get(), light, scheme.get());
        let (pr, pg, pb) = to_f(pal.primary_rgb);
        let (tr, tg, tb) = to_f(pal.tertiary_rgb);
        let (sr, sg, sb) = to_f(pal.secondary_rgb);
        let (scr, scg, scb) = to_f(pal.secondary_container_rgb);

        // Full tonal track capsule
        cairo_rounded_rect(cr, 0.0, 0.0, wf, hf, r);
        cr.set_source_rgba(scr, scg, scb, if light { 0.85 } else { 0.55 });
        let _ = cr.fill();

        if ratio > 0.01 {
            let _ = cr.save();
            cairo_rounded_rect(cr, 0.0, 0.0, wf, hf, r);
            cr.clip();

            let used_w = (wf * ratio).max(hf * 2.0).min(wf);
            let gap = 3.0;
            let segments: [(f64, (f64, f64, f64)); 4] = [
                (0.54, (pr, pg, pb)),
                (0.22, (tr, tg, tb)),
                (0.14, (sr, sg, sb)),
                (0.10, (0.14, 0.72, 0.52)),
            ];
            let mut x = 0.0;
            for (idx, (frac, (cr_c, cg_c, cb_c))) in segments.iter().enumerate() {
                let remaining = (wf - x).max(0.0);
                if remaining <= 0.5 {
                    break;
                }
                let raw_w = used_w * frac;
                let seg_w = (raw_w - if idx < 3 { gap } else { 0.0 })
                    .max(4.0)
                    .min(remaining);
                let corner = if idx == 0 || idx == 3 { r.min(seg_w * 0.5) } else { 4.5 };
                cairo_rounded_rect(cr, x, 0.0, seg_w, hf, corner);
                cr.set_source_rgba(*cr_c, *cg_c, *cb_c, 0.98);
                let _ = cr.fill();
                x += raw_w;
            }
            let _ = cr.restore();
        }
    });
    area
}

/// Helper drawing a rounded rectangle with independent left & right corner radii
/// (used for Android 16 QPR1 split battery bar segments with full outer & 4px inner corners).
fn cairo_asym_rounded_rect(
    cr: &cairo::Context,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    r_left: f64,
    r_right: f64,
) {
    let half_h = h * 0.5;
    let rl = r_left.min(half_h).min(w * 0.5).max(0.0);
    let rr = r_right.min(half_h).min(w * 0.5).max(0.0);
    cr.new_sub_path();
    cr.arc(x + w - rr, y + rr, rr, -PI * 0.5, 0.0);
    cr.arc(x + w - rr, y + h - rr, rr, 0.0, PI * 0.5);
    cr.arc(x + rl, y + h - rl, rl, PI * 0.5, PI);
    cr.arc(x + rl, y + rl, rl, PI, 1.5 * PI);
    cr.close_path();
}

/// Chunky Android 16 QPR1 Material 3 Expressive Split Battery Hero Bar (`a16_vid_battery.jpg`):
/// bold `26px` tall capsule split into Active Fill Pill + `4px` clean gap + Inactive Tonal Track
/// Pill + concentric right-end `primary` stop-indicator dot.
pub fn expressive_battery_bar(
    pct: f64,
    is_charging: bool,
    is_light: Rc<Cell<bool>>,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
    scheme: Rc<Cell<BlazeExpressiveScheme>>,
) -> DrawingArea {
    let ratio = (pct / 100.0).clamp(0.0, 1.0);
    let area = DrawingArea::new();
    area.set_content_height(26);
    area.set_hexpand(true);

    area.set_draw_func(move |_, cr, w, h| {
        let wf = w as f64;
        let hf = h as f64;
        let r = hf * 0.5;
        let light = is_light.get();
        let pal = resolve_live_palette(accent_rgb.get(), light, scheme.get());
        let (scr, scg, scb) = to_f(pal.secondary_container_rgb);
        let (pr, pg, pb) = to_f(pal.primary_rgb);

        let (fr, fg, fb) = if is_charging {
            (pr, pg, pb)
        } else if pct < 20.0 {
            (0.88, 0.25, 0.25)
        } else if pct < 45.0 {
            (0.92, 0.58, 0.14)
        } else {
            (pr, pg, pb)
        };

        if ratio >= 0.97 {
            cairo_rounded_rect(cr, 0.0, 0.0, wf, hf, r);
            cr.set_source_rgba(fr, fg, fb, 0.98);
            let _ = cr.fill();
            return;
        }

        let gap = 4.0;
        let mut draw_stop_dot = false;
        if ratio <= 0.01 {
            cairo_rounded_rect(cr, 0.0, 0.0, wf, hf, r);
            cr.set_source_rgba(scr, scg, scb, if light { 0.94 } else { 0.64 });
            let _ = cr.fill();
            draw_stop_dot = wf >= hf;
        } else {
            let fill_w = (wf * ratio).max(hf).min((wf - hf - gap).max(hf)).min(wf);
            cairo_asym_rounded_rect(cr, 0.0, 0.0, fill_w, hf, r, 4.5);
            cr.set_source_rgba(fr, fg, fb, 0.98);
            let _ = cr.fill();

            let track_x = fill_w + gap;
            let track_w = (wf - track_x).max(0.0);
            if track_w > 6.0 {
                cairo_asym_rounded_rect(cr, track_x, 0.0, track_w, hf, 4.5, r);
                cr.set_source_rgba(scr, scg, scb, if light { 0.94 } else { 0.64 });
                let _ = cr.fill();
                draw_stop_dot = true;
            }
        }

        // End stop-indicator dot (`a16_vid_battery.jpg` & `m3e_slider_01.png` signature detail)
        if draw_stop_dot {
            cr.arc(wf - r, hf * 0.5, 2.5, 0.0, 2.0 * PI);
            cr.set_source_rgba(pr, pg, pb, 0.68);
            let _ = cr.fill();
        }
    });
    area
}

/// Material 3 Expressive 10-lobe `Sunny` scalloped shield medallion for System Health.
pub fn expressive_shield_emblem(
    healthy: bool,
    is_light: Rc<Cell<bool>>,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
    scheme: Rc<Cell<BlazeExpressiveScheme>>,
) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(96);
    area.set_content_height(96);
    area.set_halign(Align::Center);
    area.set_valign(Align::Center);

    area.set_draw_func(move |_, cr, w, h| {
        let cx = w as f64 * 0.5;
        let cy = h as f64 * 0.5;
        let light = is_light.get();
        let pal = resolve_live_palette(accent_rgb.get(), light, scheme.get());
        let (bg_r, bg_g, bg_b) = if healthy {
            to_f(pal.primary_container_rgb)
        } else {
            to_f(pal.tertiary_container_rgb)
        };
        let (fg_r, fg_g, fg_b) = if healthy {
            to_f(pal.primary_rgb)
        } else {
            (0.92, 0.58, 0.14)
        };
        let (chk_r, chk_g, chk_b) = if healthy {
            to_f(solar_common::hex_to_rgb(&pal.on_primary))
        } else {
            (1.0, 1.0, 1.0)
        };

        // 10-lobe Sunny scalloped backdrop
        cairo_scalloped_cookie(cr, cx, cy, 42.0, 10, 0.08);
        cr.set_source_rgba(bg_r, bg_g, bg_b, 1.0);
        let _ = cr.fill();

        // Bold flat-tonal sculpted shield inside
        cr.move_to(cx, cy - 21.0);
        cr.line_to(cx + 17.5, cy - 13.5);
        cr.line_to(cx + 15.5, cy + 3.5);
        cr.curve_to(cx + 13.5, cy + 15.0, cx + 4.0, cy + 20.5, cx, cy + 22.5);
        cr.curve_to(cx - 4.0, cy + 20.5, cx - 13.5, cy + 15.0, cx - 15.5, cy + 3.5);
        cr.line_to(cx - 17.5, cy - 13.5);
        cr.close_path();
        cr.set_source_rgba(fg_r, fg_g, fg_b, 1.0);
        let _ = cr.fill();

        // Crisp checkmark in onPrimary ink
        cr.set_source_rgba(chk_r, chk_g, chk_b, 0.98);
        cr.set_line_width(3.0);
        cr.set_line_cap(cairo::LineCap::Round);
        cr.set_line_join(cairo::LineJoin::Round);
        cr.move_to(cx - 7.0, cy + 0.5);
        cr.line_to(cx - 1.4, cy + 6.0);
        cr.line_to(cx + 8.5, cy - 5.5);
        let _ = cr.stroke();
    });
    area
}

/// Reactive HCT role legend indicator dot (`role`: 0 = primary, 1 = tertiary, 2 = secondary).
/// Reads live `accent_rgb`, `is_light`, and `scheme` on every draw so swatch & scheme
/// changes repaint every legend dot immediately.
pub fn expressive_legend_dot(
    role: u8,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
    is_light: Rc<Cell<bool>>,
    scheme: Rc<Cell<BlazeExpressiveScheme>>,
    size: i32,
) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(size);
    area.set_content_height(size);
    area.set_valign(Align::Center);
    area.set_halign(Align::Center);

    area.set_draw_func(move |_, cr, w, h| {
        let cx = w as f64 * 0.5;
        let cy = h as f64 * 0.5;
        let r = (w.min(h) as f64) * 0.44;
        let pal = resolve_live_palette(accent_rgb.get(), is_light.get(), scheme.get());
        let (cr_c, cg_c, cb_c) = match role {
            0 => to_f(pal.primary_rgb),
            1 => to_f(pal.tertiary_rgb),
            2 => to_f(pal.secondary_rgb),
            _ => (0.14, 0.72, 0.52),
        };
        cr.arc(cx, cy, r, 0.0, 2.0 * PI);
        cr.set_source_rgba(cr_c, cg_c, cb_c, 0.98);
        let _ = cr.fill();
    });
    area
}

/// Pixel Android 16 QPR1 3-segment Material You / M3 Expressive HCT pie color swatch
/// (`a16_vid_wallpaper_style.jpg` & `a16_vid_settings_spacing_toggles.jpg`):
/// top semicircle = `primary`, bottom-left quarter = `secondary`, bottom-right quarter = `tertiary`,
/// updating live when the user toggles `Tonal | Canlı | Artistik` or Dark/Light polarity.
pub fn draw_expressive_pie_swatch(
    cr: &cairo::Context,
    w: f64,
    h: f64,
    seed_hex: &str,
    selected: bool,
    is_light: bool,
    scheme: BlazeExpressiveScheme,
) {
    let cx = w * 0.5;
    let cy = h * 0.5;
    let pal = resolve_expressive_palette(seed_hex, is_light, scheme);
    let (pr, pg, pb) = to_f(pal.primary_rgb);
    let (sr, sg, sb) = to_f(pal.secondary_rgb);
    let (tr, tg, tb) = to_f(pal.tertiary_rgb);
    let (opr, opg, opb) = to_f(solar_common::hex_to_rgb(&pal.on_primary));

    if selected {
        cr.arc(cx, cy, 15.4, 0.0, 2.0 * PI);
        cr.set_source_rgba(pr, pg, pb, 0.94);
        cr.set_line_width(2.2);
        let _ = cr.stroke();
    }

    let rad = if selected { 11.4 } else { 12.6 };

    // Top semicircle: primary
    cr.new_sub_path();
    cr.move_to(cx, cy);
    cr.arc(cx, cy, rad, PI, 2.0 * PI);
    cr.close_path();
    cr.set_source_rgb(pr, pg, pb);
    let _ = cr.fill();

    // Bottom-left quarter: secondary
    cr.new_sub_path();
    cr.move_to(cx, cy);
    cr.arc(cx, cy, rad, PI * 0.5, PI);
    cr.close_path();
    cr.set_source_rgb(sr, sg, sb);
    let _ = cr.fill();

    // Bottom-right quarter: tertiary
    cr.new_sub_path();
    cr.move_to(cx, cy);
    cr.arc(cx, cy, rad, 0.0, PI * 0.5);
    cr.close_path();
    cr.set_source_rgb(tr, tg, tb);
    let _ = cr.fill();

    if selected {
        // Centered circular checkmark pill in primary + WCAG-guaranteed onPrimary stroke
        cr.arc(cx, cy, 6.6, 0.0, 2.0 * PI);
        cr.set_source_rgb(pr, pg, pb);
        let _ = cr.fill();

        cr.set_source_rgba(opr, opg, opb, 0.98);
        cr.set_line_width(1.9);
        cr.set_line_cap(cairo::LineCap::Round);
        cr.set_line_join(cairo::LineJoin::Round);
        cr.move_to(cx - 3.3, cy + 0.3);
        cr.line_to(cx - 0.8, cy + 2.8);
        cr.line_to(cx + 3.8, cy - 2.6);
        let _ = cr.stroke();
    }
}
