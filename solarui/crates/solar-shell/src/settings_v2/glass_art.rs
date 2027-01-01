// ==============================================================================
// SolarUI Settings v2 — Solar Glass (Part 2) Pure-Rust Cairo Optical Art Engine
// Fuses Apple macOS Tahoe 26 / iOS 26 Liquid Glass optical refraction & specular
// catchlights with Oppo ColorOS 16/17 Luminous Rendering Engine & Vivo OriginOS 6
// calm light-and-shadow depth.
// - Zero dot-matrix elements (strict separation from Part 1 Blaze Kinetic)
// - Reactive to `is_light` and `accent_rgb` cells for instant live repainting
// ==============================================================================

use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, DrawingArea, Label, Orientation, Overlay};
use solar_common::t;
use std::cell::Cell;
use std::f64::consts::PI;
use std::rc::Rc;

use crate::settings_v2::components::{cairo_rounded_rect, cairo_superellipse};

/// Overlapping refractive crystal glass prism artwork for the `Solar Glass`
/// Design Language Pack selector card (48x42px).
pub fn solar_glass_pack_art(
    is_light: Rc<Cell<bool>>,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(48);
    area.set_content_height(42);
    area.set_valign(Align::Center);

    area.set_draw_func(move |_, cr, w, h| {
        let wf = w as f64;
        let hf = h as f64;
        let light = is_light.get();
        let (ar, ag, ab) = accent_rgb.get();
        let (arf, agf, abf) = (ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0);

        // Back luminous orb (warm solar violet-cyan refraction)
        let orb = cairo::RadialGradient::new(
            wf * 0.68,
            hf * 0.34,
            2.0,
            wf * 0.66,
            hf * 0.38,
            wf * 0.44,
        );
        orb.add_color_stop_rgba(0.0, arf, agf, abf, if light { 0.88 } else { 0.92 });
        orb.add_color_stop_rgba(0.60, 0.38, 0.56, 0.98, if light { 0.48 } else { 0.54 });
        orb.add_color_stop_rgba(1.0, arf, agf, abf, 0.0);
        let _ = cr.set_source(&orb);
        cr.arc(wf * 0.66, hf * 0.38, wf * 0.38, 0.0, 2.0 * PI);
        let _ = cr.fill();

        // Rear frosted glass squircle
        cairo_superellipse(cr, wf * 0.60, hf * 0.40, 14.5, 13.5, 4.2);
        let rear = cairo::LinearGradient::new(wf * 0.3, hf * 0.1, wf * 0.9, hf * 0.8);
        rear.add_color_stop_rgba(0.0, arf, agf, abf, if light { 0.42 } else { 0.48 });
        rear.add_color_stop_rgba(1.0, 0.48, 0.34, 0.96, if light { 0.34 } else { 0.40 });
        let _ = cr.set_source(&rear);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(1.0, 1.0, 1.0, if light { 0.72 } else { 0.34 });
        cr.set_line_width(1.0);
        let _ = cr.stroke();

        // Front refractive Liquid Glass lens tile with top-left specular catchlight
        cairo_superellipse(cr, wf * 0.40, hf * 0.58, 15.0, 13.5, 4.2);
        let front = cairo::LinearGradient::new(wf * 0.1, hf * 0.25, wf * 0.75, hf * 0.92);
        if light {
            front.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.90);
            front.add_color_stop_rgba(0.55, 0.92, 0.96, 1.0, 0.68);
            front.add_color_stop_rgba(1.0, arf, agf, abf, 0.24);
        } else {
            front.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.34);
            front.add_color_stop_rgba(0.55, 0.74, 0.86, 1.0, 0.14);
            front.add_color_stop_rgba(1.0, arf, agf, abf, 0.26);
        }
        let _ = cr.set_source(&front);
        let _ = cr.fill_preserve();

        // Crisp optical perimeter specular stroke
        let rim = cairo::LinearGradient::new(wf * 0.1, hf * 0.25, wf * 0.72, hf * 0.90);
        rim.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, if light { 0.98 } else { 0.78 });
        rim.add_color_stop_rgba(0.65, 1.0, 1.0, 1.0, if light { 0.40 } else { 0.22 });
        rim.add_color_stop_rgba(1.0, arf, agf, abf, 0.70);
        let _ = cr.set_source(&rim);
        cr.set_line_width(1.2);
        let _ = cr.stroke();
    });
    area
}

/// Luminous translucent crystal Solar Prism emblem for the floating Liquid Glass
/// sidebar profile card (`BlazeOS · SolarEvolution`).
pub fn solar_glass_prism_emblem(
    size: i32,
    is_light: Rc<Cell<bool>>,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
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
        let light = is_light.get();
        let (ar, ag, ab) = accent_rgb.get();
        let (arf, agf, abf) = (ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0);

        // True G2 superellipse crystal gem
        cairo_superellipse(cr, cx, cy, wf * 0.46, hf * 0.46, 4.2);
        let bg = cairo::LinearGradient::new(0.0, 0.0, wf, hf);
        bg.add_color_stop_rgba(0.0, (arf * 0.92 + 0.08).min(1.0), (agf * 0.92 + 0.08).min(1.0), 1.0, 1.0);
        bg.add_color_stop_rgba(0.55, arf * 0.78, agf * 0.76, (abf * 0.95).min(1.0), 1.0);
        bg.add_color_stop_rgba(1.0, 0.24, 0.26, 0.78, 1.0);
        let _ = cr.set_source(&bg);
        let _ = cr.fill_preserve();

        // Warm internal solar refraction glow at top-right
        let sun = cairo::RadialGradient::new(wf * 0.74, hf * 0.26, 1.0, wf * 0.70, hf * 0.30, wf * 0.58);
        sun.add_color_stop_rgba(0.0, 1.0, 0.88, 0.56, 0.86);
        sun.add_color_stop_rgba(0.45, 1.0, 0.56, 0.32, 0.34);
        sun.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.0);
        let _ = cr.set_source(&sun);
        let _ = cr.fill_preserve();

        // 45-degree diagonal Liquid Glass refraction highlight
        let sheen = cairo::LinearGradient::new(0.0, 0.0, wf * 0.75, hf * 0.75);
        sheen.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, if light { 0.44 } else { 0.38 });
        sheen.add_color_stop_rgba(0.48, 1.0, 1.0, 1.0, 0.05);
        sheen.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.0);
        let _ = cr.set_source(&sheen);
        let _ = cr.fill_preserve();

        // Specular perimeter catchlight
        cr.set_source_rgba(1.0, 1.0, 1.0, if light { 0.64 } else { 0.46 });
        cr.set_line_width(1.1);
        let _ = cr.stroke();

        // Centered glowing translucent crystal disc (solar eclipse lens)
        cr.arc(cx, cy, wf * 0.21, 0.0, 2.0 * PI);
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.94);
        let _ = cr.fill();

        cr.arc(cx, cy, wf * 0.31, 0.0, 2.0 * PI);
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.34);
        cr.set_line_width(1.2);
        let _ = cr.stroke();
    });
    area
}

/// Flagship ColorOS 17 Luminous + Apple Liquid Glass `About` Solar Horizon Showcase:
/// luminous optical glass atmosphere + refractive crystal horizon arc + centered
/// geometric sans `BlazeOS SolarEvolution` typography + floating Liquid Glass status pills.
pub fn solar_glass_about_hero(
    os_version: String,
    base_label: String,
    is_light: Rc<Cell<bool>>,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
) -> Overlay {
    let art = DrawingArea::new();
    art.set_content_height(216);
    art.set_hexpand(true);

    let light_d = is_light.clone();
    let accent_d = accent_rgb.clone();
    art.set_draw_func(move |_, cr, w, h| {
        let wf = w as f64;
        let hf = h as f64;
        let light = light_d.get();
        let (ar, ag, ab) = accent_d.get();
        let (arf, agf, abf) = (ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0);

        cairo_rounded_rect(cr, 0.0, 0.0, wf, hf, 24.0);
        cr.clip();

        // Base atmospheric gradient (neutral obsidian cosmos in dark / luminous pearl sky in light)
        let bg = cairo::LinearGradient::new(0.0, 0.0, wf, hf);
        if light {
            bg.add_color_stop_rgb(0.0, 0.92, 0.95, 0.99);
            bg.add_color_stop_rgb(0.52, 0.95, 0.94, 0.99);
            bg.add_color_stop_rgb(1.0, 0.99, 0.95, 0.91);
        } else {
            bg.add_color_stop_rgb(0.0, 0.07, 0.08, 0.12);
            bg.add_color_stop_rgb(0.52, 0.10, 0.11, 0.17);
            bg.add_color_stop_rgb(1.0, 0.12, 0.09, 0.13);
        }
        let _ = cr.set_source(&bg);
        let _ = cr.paint();

        // Upper-right warm Solar Horizon flare (ColorOS 16/17 About hero homage)
        let sun = cairo::RadialGradient::new(
            wf * 0.78,
            hf * 0.14,
            10.0,
            wf * 0.74,
            hf * 0.20,
            wf * 0.46,
        );
        if light {
            sun.add_color_stop_rgba(0.0, 1.0, 0.76, 0.42, 0.68);
            sun.add_color_stop_rgba(0.42, 0.98, 0.56, 0.36, 0.34);
            sun.add_color_stop_rgba(1.0, 1.0, 0.60, 0.40, 0.0);
        } else {
            sun.add_color_stop_rgba(0.0, 1.0, 0.78, 0.38, 0.86);
            sun.add_color_stop_rgba(0.36, 0.95, 0.44, 0.24, 0.56);
            sun.add_color_stop_rgba(0.76, 0.48, 0.18, 0.38, 0.18);
            sun.add_color_stop_rgba(1.0, 0.0, 0.0, 0.0, 0.0);
        }
        let _ = cr.set_source(&sun);
        let _ = cr.paint();

        // Lower-left luminous Solar Cyan / accent refractive glass orb
        let orb = cairo::RadialGradient::new(
            wf * 0.24,
            hf * 1.06,
            14.0,
            wf * 0.28,
            hf * 1.04,
            wf * 0.48,
        );
        if light {
            orb.add_color_stop_rgba(0.0, arf, agf, abf, 0.56);
            orb.add_color_stop_rgba(0.50, 0.44, 0.58, 0.98, 0.28);
            orb.add_color_stop_rgba(1.0, arf, agf, abf, 0.0);
        } else {
            orb.add_color_stop_rgba(0.0, arf, agf, abf, 0.82);
            orb.add_color_stop_rgba(0.48, 0.38, 0.34, 0.92, 0.52);
            orb.add_color_stop_rgba(1.0, 0.0, 0.0, 0.0, 0.0);
        }
        let _ = cr.set_source(&orb);
        let _ = cr.paint();

        // Refractive curved Liquid Glass lens horizon spanning bottom third
        cr.save().ok();
        cr.arc(wf * 0.5, hf * 2.15, hf * 1.62, PI * 1.15, PI * 1.85);
        let lens_rim = cairo::LinearGradient::new(wf * 0.15, hf * 0.5, wf * 0.85, hf * 0.5);
        lens_rim.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.06);
        lens_rim.add_color_stop_rgba(0.5, 1.0, 1.0, 1.0, if light { 0.88 } else { 0.38 });
        lens_rim.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.06);
        let _ = cr.set_source(&lens_rim);
        cr.set_line_width(1.8);
        let _ = cr.stroke();
        cr.restore().ok();

        // Subtle chromatic optical caustic highlight near bottom edge (WWDC25 Liquid Glass nod)
        let caustic = cairo::LinearGradient::new(wf * 0.22, hf - 2.0, wf * 0.78, hf - 2.0);
        caustic.add_color_stop_rgba(0.0, arf, agf, abf, 0.0);
        caustic.add_color_stop_rgba(0.32, arf, agf, abf, if light { 0.45 } else { 0.36 });
        caustic.add_color_stop_rgba(0.52, 1.0, 0.86, 0.55, if light { 0.50 } else { 0.38 });
        caustic.add_color_stop_rgba(0.72, 0.68, 0.48, 1.0, if light { 0.42 } else { 0.34 });
        caustic.add_color_stop_rgba(1.0, 0.68, 0.48, 1.0, 0.0);
        cr.set_line_width(2.0);
        cr.move_to(wf * 0.18, hf - 1.5);
        cr.line_to(wf * 0.82, hf - 1.5);
        let _ = cr.set_source(&caustic);
        let _ = cr.stroke();

        // Specular optical perimeter rim (brighter on top-left)
        cairo_rounded_rect(cr, 0.75, 0.75, wf - 1.5, hf - 1.5, 23.25);
        let rim = cairo::LinearGradient::new(0.0, 0.0, wf, hf);
        if light {
            rim.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.96);
            rim.add_color_stop_rgba(0.5, 1.0, 1.0, 1.0, 0.45);
            rim.add_color_stop_rgba(1.0, 0.20, 0.35, 0.55, 0.14);
        } else {
            rim.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.34);
            rim.add_color_stop_rgba(0.5, 1.0, 1.0, 1.0, 0.12);
            rim.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.20);
        }
        let _ = cr.set_source(&rim);
        cr.set_line_width(1.2);
        let _ = cr.stroke();
    });

    let overlay = Overlay::new();
    overlay.set_child(Some(&art));

    let content = GtkBox::new(Orientation::Vertical, 6);
    content.set_halign(Align::Center);
    content.set_valign(Align::Center);

    let brand = Label::new(Some("BlazeOS SolarEvolution"));
    brand.add_css_class("v2-glass-hero-brand");
    content.append(&brand);

    let ver = Label::new(Some(&format!("{} · {}", os_version, base_label)));
    ver.add_css_class("v2-glass-hero-ver");
    ver.add_css_class("v2-tabular");
    content.append(&ver);

    // Floating translucent Liquid Glass status capsules (`c17_sp_about_phone.png` spirit)
    let pills = GtkBox::new(Orientation::Horizontal, 8);
    pills.set_halign(Align::Center);
    pills.set_margin_top(8);

    let live_pill = Label::new(Some(t("Sistem güncel", "Version up to date")));
    live_pill.add_css_class("v2-glass-hero-pill");
    pills.append(&live_pill);

    let pack_pill = Label::new(Some("Solar Glass · Part 2"));
    pack_pill.add_css_class("v2-glass-hero-pill");
    pills.append(&pack_pill);

    content.append(&pills);
    overlay.add_overlay(&content);
    overlay
}

/// Luminous 3-arc optical telemetry rings (CPU / RAM / Disk) for `Solar Glass`
/// Personalization and Performance hero cards (OriginOS 6 + ColorOS 17 glow).
pub fn solar_glass_telemetry_rings(
    cpu_ratio: f64,
    ram_ratio: f64,
    disk_ratio: f64,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
    is_light: Rc<Cell<bool>>,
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
        let (ar, ag, ab) = accent_rgb.get();
        let (arf, agf, abf) = (ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0);

        // Soft luminous ambient optical disc behind rings
        let halo = cairo::RadialGradient::new(cx, cy, min_d * 0.08, cx, cy, min_d * 0.48);
        halo.add_color_stop_rgba(0.0, arf, agf, abf, if light { 0.14 } else { 0.22 });
        halo.add_color_stop_rgba(1.0, arf, agf, abf, 0.0);
        let _ = cr.set_source(&halo);
        let _ = cr.paint();

        let rings: [(f64, f64, (f64, f64, f64)); 3] = [
            (min_d * 0.40, cpu_ratio.clamp(0.06, 1.0), (arf, agf, abf)),
            (min_d * 0.29, ram_ratio.clamp(0.06, 1.0), (0.56, 0.38, 0.98)),
            (min_d * 0.18, disk_ratio.clamp(0.06, 1.0), (0.09, 0.76, 0.52)),
        ];
        let stroke = (min_d * 0.076).clamp(5.6, 9.4);
        let track_alpha = if light { 0.13 } else { 0.15 };

        cr.set_line_cap(cairo::LineCap::Round);
        for (rad, ratio, (r, g, b)) in rings {
            // Recessed translucent glass track
            cr.set_line_width(stroke);
            cr.set_source_rgba(r, g, b, track_alpha);
            cr.arc(cx, cy, rad, 0.0, 2.0 * PI);
            let _ = cr.stroke();

            // Glowing luminous arc
            let start = -PI * 0.5;
            let end = start + 2.0 * PI * ratio;
            cr.set_source_rgba(r, g, b, 0.96);
            cr.arc(cx, cy, rad, start, end);
            let _ = cr.stroke();

            // Whisper-crisp optical specular highlight along arc spine
            cr.set_line_width((stroke * 0.26).max(1.3));
            cr.set_source_rgba(1.0, 1.0, 1.0, if light { 0.42 } else { 0.36 });
            cr.arc(cx, cy, rad, start, end);
            let _ = cr.stroke();
        }
    });
    area
}

/// Multi-segment refractive Liquid Glass storage bar (`c17_sp_about_phone.png` +
/// Apple Liquid Glass specular top reflection).
pub fn solar_glass_storage_bar(
    used_ratio: f64,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
    is_light: Rc<Cell<bool>>,
) -> DrawingArea {
    let ratio = used_ratio.clamp(0.0, 1.0);
    let area = DrawingArea::new();
    area.set_content_height(14);
    area.set_hexpand(true);

    area.set_draw_func(move |_, cr, w, h| {
        let wf = w as f64;
        let hf = h as f64;
        let r = hf * 0.5;
        let light = is_light.get();

        // Recessed translucent glass trough
        cairo_rounded_rect(cr, 0.5, 0.5, wf - 1.0, hf - 1.0, r);
        if light {
            cr.set_source_rgba(0.08, 0.14, 0.26, 0.085);
        } else {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.09);
        }
        let _ = cr.fill_preserve();
        cr.set_source_rgba(1.0, 1.0, 1.0, if light { 0.72 } else { 0.14 });
        cr.set_line_width(0.9);
        let _ = cr.stroke();

        if ratio > 0.005 {
            cr.save().ok();
            cairo_rounded_rect(cr, 1.0, 1.0, wf - 2.0, hf - 2.0, (r - 0.5).max(1.0));
            cr.clip();

            let (ar, ag, ab) = accent_rgb.get();
            let used_w = ((wf - 2.0) * ratio).max(hf);
            let segments: [(f64, (f64, f64, f64)); 4] = [
                (0.54, (ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0)),
                (0.22, (0.55, 0.36, 0.96)),
                (0.14, (0.98, 0.62, 0.16)),
                (0.10, (0.14, 0.78, 0.54)),
            ];
            let mut x = 1.0;
            for (i, (frac, (sr, sg, sb))) in segments.iter().enumerate() {
                let gap = if i < 3 { 2.5 } else { 0.0 };
                let sw = (used_w * frac - gap).max(2.0);
                cr.set_source_rgba(*sr, *sg, *sb, 0.95);
                cr.rectangle(x, 1.0, sw, hf - 2.0);
                let _ = cr.fill();
                x += sw + gap;
            }

            // Continuous glossy Liquid Glass upper specular reflection across filled bar
            let sheen = cairo::LinearGradient::new(0.0, 1.0, 0.0, hf * 0.58);
            sheen.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.44);
            sheen.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.0);
            let _ = cr.set_source(&sheen);
            cr.rectangle(1.0, 1.0, used_w, hf * 0.55);
            let _ = cr.fill();
            cr.restore().ok();
        }
    });
    area
}

/// ColorOS 17 + Apple Liquid Glass luminous capsule battery bar with glossy top glass sheen.
pub fn solar_glass_battery_bar(
    pct: f64,
    is_charging: bool,
    is_light: Rc<Cell<bool>>,
) -> DrawingArea {
    let ratio = (pct / 100.0).clamp(0.0, 1.0);
    let area = DrawingArea::new();
    area.set_content_height(30);
    area.set_hexpand(true);

    area.set_draw_func(move |_, cr, w, h| {
        let wf = w as f64;
        let hf = h as f64;
        let r = 13.0;
        let light = is_light.get();

        cairo_rounded_rect(cr, 0.5, 0.5, wf - 1.0, hf - 1.0, r);
        if light {
            cr.set_source_rgba(0.08, 0.14, 0.26, 0.09);
        } else {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.09);
        }
        let _ = cr.fill_preserve();
        cr.set_source_rgba(1.0, 1.0, 1.0, if light { 0.72 } else { 0.16 });
        cr.set_line_width(1.0);
        let _ = cr.stroke();

        if ratio > 0.01 {
            cr.save().ok();
            cairo_rounded_rect(cr, 1.5, 1.5, wf - 3.0, hf - 3.0, r - 1.0);
            cr.clip();

            let fw = ((wf - 3.0) * ratio).max(r * 1.4);
            let grad = cairo::LinearGradient::new(1.5, 0.0, fw, 0.0);
            if pct <= 15.0 && !is_charging {
                grad.add_color_stop_rgb(0.0, 0.92, 0.24, 0.26);
                grad.add_color_stop_rgb(1.0, 0.98, 0.44, 0.30);
            } else if pct <= 30.0 && !is_charging {
                grad.add_color_stop_rgb(0.0, 0.95, 0.60, 0.10);
                grad.add_color_stop_rgb(1.0, 0.99, 0.74, 0.24);
            } else {
                grad.add_color_stop_rgb(0.0, 0.08, 0.72, 0.34);
                grad.add_color_stop_rgb(1.0, 0.20, 0.86, 0.46);
            }
            let _ = cr.set_source(&grad);
            cairo_rounded_rect(cr, 1.5, 1.5, fw, hf - 3.0, r - 1.0);
            let _ = cr.fill();

            // Upper glass specular sheen
            let sheen = cairo::LinearGradient::new(0.0, 1.5, 0.0, hf * 0.56);
            sheen.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.38);
            sheen.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.0);
            let _ = cr.set_source(&sheen);
            cairo_rounded_rect(cr, 1.5, 1.5, fw, hf * 0.52, r - 1.0);
            let _ = cr.fill();
            cr.restore().ok();
        }
    });
    area
}

/// Luminous translucent ColorOS 17 + Liquid Glass Security Shield medallion (`Sistem Sağlığı`).
pub fn solar_glass_shield_emblem(
    healthy: usize,
    total: usize,
    is_light: Rc<Cell<bool>>,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(114);
    area.set_content_height(114);
    area.set_halign(Align::Center);
    area.set_valign(Align::Center);
    let all_ok = total > 0 && healthy == total;

    area.set_draw_func(move |_, cr, w, h| {
        let cx = w as f64 * 0.5;
        let cy = h as f64 * 0.5;
        let light = is_light.get();
        let (ar, ag, ab) = accent_rgb.get();
        let (cr_g, cg_g, cb_g) = if all_ok {
            (0.09, 0.74, 0.50)
        } else {
            (ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0)
        };

        // Layered concentric light-field aura (`c17_beebom_protection_settings.jpg`)
        let halo = cairo::RadialGradient::new(cx, cy, 8.0, cx, cy, 56.0);
        halo.add_color_stop_rgba(0.0, cr_g, cg_g, cb_g, if light { 0.28 } else { 0.36 });
        halo.add_color_stop_rgba(0.65, cr_g, cg_g, cb_g, if light { 0.08 } else { 0.10 });
        halo.add_color_stop_rgba(1.0, cr_g, cg_g, cb_g, 0.0);
        let _ = cr.set_source(&halo);
        let _ = cr.paint();

        // Outer translucent Liquid Glass circular lens disc
        cr.arc(cx, cy, 38.0, 0.0, 2.0 * PI);
        let disc = cairo::LinearGradient::new(cx - 34.0, cy - 34.0, cx + 34.0, cy + 34.0);
        if light {
            disc.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.92);
            disc.add_color_stop_rgba(1.0, cr_g, cg_g, cb_g, 0.16);
        } else {
            disc.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.20);
            disc.add_color_stop_rgba(1.0, cr_g, cg_g, cb_g, 0.22);
        }
        let _ = cr.set_source(&disc);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(1.0, 1.0, 1.0, if light { 0.92 } else { 0.36 });
        cr.set_line_width(1.2);
        let _ = cr.stroke();

        // Sculpted gradient glass shield
        cr.move_to(cx, cy - 21.0);
        cr.line_to(cx + 17.5, cy - 13.5);
        cr.line_to(cx + 15.5, cy + 3.5);
        cr.curve_to(cx + 13.5, cy + 15.0, cx + 4.0, cy + 20.5, cx, cy + 22.5);
        cr.curve_to(cx - 4.0, cy + 20.5, cx - 13.5, cy + 15.0, cx - 15.5, cy + 3.5);
        cr.line_to(cx - 17.5, cy - 13.5);
        cr.close_path();

        let sg = cairo::LinearGradient::new(cx - 14.0, cy - 21.0, cx + 14.0, cy + 22.0);
        sg.add_color_stop_rgb(0.0, (cr_g + 0.18).min(1.0), (cg_g + 0.18).min(1.0), (cb_g + 0.18).min(1.0));
        sg.add_color_stop_rgb(1.0, cr_g * 0.80, cg_g * 0.80, cb_g * 0.80);
        let _ = cr.set_source(&sg);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.42);
        cr.set_line_width(1.0);
        let _ = cr.stroke();

        // Crisp white checkmark
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.98);
        cr.set_line_width(2.8);
        cr.set_line_cap(cairo::LineCap::Round);
        cr.set_line_join(cairo::LineJoin::Round);
        cr.move_to(cx - 7.0, cy + 0.5);
        cr.line_to(cx - 1.4, cy + 6.0);
        cr.line_to(cx + 8.5, cy - 5.5);
        let _ = cr.stroke();
    });
    area
}

/// Crisp glowing colored legend indicator dot for `Solar Glass` storage & telemetry legends.
pub fn glass_legend_dot(rgb: (f64, f64, f64), size: i32) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(size);
    area.set_content_height(size);
    area.set_valign(Align::Center);
    area.set_halign(Align::Center);
    area.set_draw_func(move |_, cr, w, h| {
        let cx = w as f64 * 0.5;
        let cy = h as f64 * 0.5;
        let r = (w.min(h) as f64) * 0.42;
        cr.arc(cx, cy, r, 0.0, 2.0 * PI);
        cr.set_source_rgba(rgb.0, rgb.1, rgb.2, 0.96);
        let _ = cr.fill();
    });
    area
}

/// Reactive accent-driven legend dot for `Solar Glass` CPU / System telemetry legends.
/// Reads `accent_rgb` dynamically on every draw so swatch or Light/Dark changes repaint live.
pub fn glass_accent_legend_dot(accent_rgb: Rc<Cell<(u8, u8, u8)>>, size: i32) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(size);
    area.set_content_height(size);
    area.set_valign(Align::Center);
    area.set_halign(Align::Center);
    area.set_draw_func(move |_, cr, w, h| {
        let cx = w as f64 * 0.5;
        let cy = h as f64 * 0.5;
        let r = (w.min(h) as f64) * 0.42;
        let (ar, ag, ab) = accent_rgb.get();
        cr.arc(cx, cy, r, 0.0, 2.0 * PI);
        cr.set_source_rgba(ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0, 0.96);
        let _ = cr.fill();
    });
    area
}
