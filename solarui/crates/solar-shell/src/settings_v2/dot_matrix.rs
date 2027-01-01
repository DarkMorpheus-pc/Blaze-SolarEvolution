// ==============================================================================
// SolarUI Settings v2 — Pure-Rust Cairo 5x7 Circular LED Dot-Matrix Engine
// Modeled directly on the crisp circular LED dot-matrix typography of Nothing OS
// (`NOTHING` 5x7 wordmark, Glyph Matrix gauges, and Blaze Kinetic 90/8/2 optics).
// - Zero external font dependency: guaranteed identical rendering on Live ISO,
//   QEMU, Wayland, and Broadway, with complete Turkish (Ç Ğ İ Ö Ş Ü) support.
// ==============================================================================

use gtk4::prelude::*;
use gtk4::{Align, DrawingArea, Image, Overlay};
use std::cell::Cell;
use std::f64::consts::PI;
use std::rc::Rc;

/// Converts a string to uppercase honoring Turkish dotted/dotless `i`/`ı` rules,
/// while preserving ASCII `I` inside known English/technical brand tokens
/// (`Wi-Fi`, `SolarEvolution`, `Circle`, `Omnibar`, `Kinetic`, etc.) and respecting
/// active UI language when invoked via `upper_for_display`.
pub fn turkish_upper(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut token = String::new();
    let flush_token = |tok: &mut String, dst: &mut String| {
        if tok.is_empty() {
            return;
        }
        let lower = tok.to_ascii_lowercase();
        let is_ascii_brand = matches!(
            lower.as_str(),
            "wi" | "fi"
                | "solarevolution"
                | "solarwallpaper"
                | "omnibar"
                | "circle"
                | "noctalia"
                | "caelestia"
                | "kinetic"
                | "blaze"
                | "ai"
                | "fedora"
                | "niri"
                | "sddm"
                | "wayland"
                | "display"
                | "search"
                | "to"
                | "bar"
                | "motion"
                | "flatpak"
                | "systemui"
                | "pixie"
                | "linux"
                | "gpu"
                | "kawase"
                | "sentinel"
                | "freeze"
                | "guard"
                | "pixel"
                | "live"
                | "loop"
                | "icon"
                | "cursor"
        );
        if is_ascii_brand {
            dst.push_str(&tok.to_ascii_uppercase());
        } else {
            for ch in tok.chars() {
                match ch {
                    'i' => dst.push('İ'),
                    'ı' => dst.push('I'),
                    'ç' => dst.push('Ç'),
                    'ğ' => dst.push('Ğ'),
                    'ö' => dst.push('Ö'),
                    'ş' => dst.push('Ş'),
                    'ü' => dst.push('Ü'),
                    other => {
                        for up in other.to_uppercase() {
                            dst.push(up);
                        }
                    }
                }
            }
        }
        tok.clear();
    };

    for ch in input.chars() {
        if ch.is_alphabetic() {
            token.push(ch);
        } else {
            flush_token(&mut token, &mut out);
            out.push(ch);
        }
    }
    flush_token(&mut token, &mut out);
    out
}

/// Uppercases display labels for the 5x7 dot-matrix engine according to active UI language.
pub fn upper_for_display(input: &str) -> String {
    if solar_common::i18n::ui_lang().is_en() {
        input.to_uppercase()
    } else {
        turkish_upper(input)
    }
}

/// Returns a 7-row × 5-column bitmask (bit 4 = leftmost col, bit 0 = rightmost col)
/// matching the exact crisp circular dot-matrix proportions of the Nothing logo.
pub fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'Ç' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10001, 0b01110, 0b00100],
        'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'Ğ' => [0b01010, 0b01110, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'İ' => [0b00100, 0b00000, 0b01110, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'Ö' => [0b01010, 0b00000, 0b01110, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'Ş' => [0b01111, 0b10000, 0b01110, 0b00001, 0b11110, 0b00100, 0b00100],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'Ü' => [0b01010, 0b00000, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10011, 0b10101, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        '·' => [0b00000, 0b00000, 0b00000, 0b00100, 0b00000, 0b00000, 0b00000],
        ':' => [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        '%' => [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
        '&' => [0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101],
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        _ => [0b00000; 7],
    }
}

/// Computes exact `(width, height)` in logical pixels for a 5x7 dot-matrix wordmark.
pub fn measure_dot_matrix_text(text: &str, pitch: f64, trailing_ember_dot: bool) -> (i32, i32) {
    let up = upper_for_display(text);
    let mut cols: f64 = 0.0;
    for (i, ch) in up.chars().enumerate() {
        if i > 0 {
            cols += 1.55; // crisp inter-character spacing matching NOTHING wordmark
        }
        cols += if ch == ' ' { 2.8 } else { 5.0 };
    }
    if trailing_ember_dot {
        cols += 2.3;
    }
    let w = (cols * pitch + pitch * 1.1).ceil().max(16.0) as i32;
    let h = (7.0 * pitch + pitch * 0.9).ceil().max(16.0) as i32;
    (w, h)
}

/// Draws a crisp circular-LED 5x7 dot-matrix wordmark directly via Cairo (`cr.arc`).
/// Identical in optical spirit to the Nothing circular dot wordmark, with optional
/// surgical Blaze Ember trailing status dot (`●`).
pub fn dot_matrix_wordmark(
    text: &str,
    pitch: f64,
    is_light: Rc<Cell<bool>>,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
    trailing_ember_dot: bool,
) -> DrawingArea {
    let upper = upper_for_display(text);
    let (w, h) = measure_dot_matrix_text(&upper, pitch, trailing_ember_dot);
    let area = DrawingArea::new();
    area.set_content_width(w);
    area.set_content_height(h);
    area.set_halign(Align::Start);
    area.set_valign(Align::Center);

    area.set_draw_func(move |_, cr, _aw, _ah| {
        let light = is_light.get();
        let (ir, ig, ib) = if light {
            (0.067, 0.067, 0.067) // pure neutral #111111
        } else {
            (0.96, 0.96, 0.96) // pure neutral #f5f5f5
        };
        let (ar, ag, ab) = accent_rgb.get();
        // Bold circular LED dots closely kissing like the reference NOTHING wordmark
        let radius = (pitch * 0.44).max(1.12);
        let top_pad = pitch * 0.50;
        let mut x_cursor = pitch * 0.55;

        for (idx, ch) in upper.chars().enumerate() {
            if idx > 0 {
                x_cursor += pitch * 1.55;
            }
            if ch == ' ' {
                x_cursor += pitch * 2.8;
                continue;
            }
            let rows = glyph_5x7(ch);
            for (r_idx, &row_bits) in rows.iter().enumerate() {
                for c_idx in 0..5 {
                    let bit = (row_bits >> (4 - c_idx)) & 1;
                    if bit == 1 {
                        let cx = x_cursor + (c_idx as f64) * pitch;
                        let cy = top_pad + (r_idx as f64) * pitch;
                        cr.arc(cx, cy, radius, 0.0, 2.0 * PI);
                        cr.set_source_rgba(ir, ig, ib, 1.0);
                        let _ = cr.fill();
                    }
                }
            }
            x_cursor += pitch * 5.0;
        }

        if trailing_ember_dot {
            let cx = x_cursor + pitch * 1.45;
            let cy = top_pad + 6.0 * pitch;
            cr.arc(cx, cy, (radius * 1.12).max(1.4), 0.0, 2.0 * PI);
            cr.set_source_rgba(
                ar as f64 / 255.0,
                ag as f64 / 255.0,
                ab as f64 / 255.0,
                1.0,
            );
            let _ = cr.fill();
        }
    });
    area
}

/// Iconic BlazeOS Solar Eclipse Dot-Matrix Emblem (dark/light concept hero):
/// crisp circular LED dot core + Blaze Ember right-hemisphere solar rays.
pub fn dot_matrix_solar_emblem(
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
        let (ir, ig, ib) = if light {
            (0.067, 0.067, 0.067)
        } else {
            (0.96, 0.96, 0.96)
        };
        let (ar, ag, ab) = accent_rgb.get();
        let (arf, agf, abf) = (ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0);

        let grid = 13;
        let step = (wf.min(hf) - 6.0) / (grid as f64);
        let dot_r = step * 0.34;
        let half = (grid - 1) as f64 * 0.5;

        for gy in 0..grid {
            for gx in 0..grid {
                let dx = gx as f64 - half;
                let dy = gy as f64 - half;
                let dist = (dx * dx + dy * dy).sqrt();
                let x = cx + dx * step;
                let y = cy + dy * step;

                // Inner solar core disc + 8 cardinal/diagonal rays
                let in_core = dist <= 3.15;
                let on_ray = dist > 3.6
                    && dist <= 6.1
                    && (dx.abs() < 0.45
                        || dy.abs() < 0.45
                        || (dx.abs() - dy.abs()).abs() < 0.55);

                if in_core || on_ray {
                    // Right-side crescent & rays ignite in Blaze Ember red!
                    let is_ember = dx >= 1.5 || (dx > 0.4 && dist > 2.4);
                    if is_ember {
                        cr.set_source_rgba(arf, agf, abf, 0.98);
                    } else {
                        cr.set_source_rgba(ir, ig, ib, 0.96);
                    }
                    cr.arc(x, y, dot_r, 0.0, 2.0 * PI);
                    let _ = cr.fill();
                }
            }
        }
    });
    area
}

/// Nothing OS 5.0 About Showcase Hardware Schematic (`nos5_bb_about.jpg` spirit):
/// Minimalist exposed desktop hardware blueprint featuring concentric precision guides,
/// circular LED Solar Eclipse core, corner registration crosshairs, and one iconic
/// tiny Blaze Ember Red square marker.
pub fn dot_matrix_hardware_schematic(
    os_ver: String,
    is_light: Rc<Cell<bool>>,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(228);
    area.set_content_height(198);
    area.set_hexpand(true);
    area.set_vexpand(true);

    area.set_draw_func(move |_, cr, w, h| {
        let wf = w as f64;
        let hf = h as f64;
        let light = is_light.get();
        let (ir, ig, ib) = if light {
            (0.067, 0.067, 0.067) // pure neutral #111111
        } else {
            (0.96, 0.96, 0.96) // pure neutral #f5f5f5
        };
        let (ar, ag, ab) = accent_rgb.get();
        let (arf, agf, abf) = (ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0);

        // Exposed minimalist hardware chassis silhouette (rounded architectural rectangle)
        let pad_x = (wf - 164.0).max(16.0) * 0.5;
        let pad_y = 12.0;
        let bw = (wf - pad_x * 2.0).max(120.0);
        let bh = (hf - 38.0).max(120.0);
        let cx = wf * 0.5;
        let cy = pad_y + bh * 0.37;
        crate::settings_v2::components::cairo_rounded_rect(cr, pad_x, pad_y, bw, bh, 18.0);
        cr.set_source_rgba(ir, ig, ib, if light { 0.04 } else { 0.05 });
        let _ = cr.fill_preserve();
        cr.set_source_rgba(ir, ig, ib, if light { 0.14 } else { 0.14 });
        cr.set_line_width(1.0);
        let _ = cr.stroke();

        // Subtle exposed internal division hairlines (Nothing Phone 3 backplate homage)
        cr.set_source_rgba(ir, ig, ib, if light { 0.09 } else { 0.10 });
        cr.set_line_width(0.9);
        cr.move_to(pad_x + 12.0, pad_y + bh * 0.74);
        cr.line_to(pad_x + bw - 12.0, pad_y + bh * 0.74);
        let _ = cr.stroke();

        // Concentric hardware optical rings scaled safely against chassis height
        // so outer ring bottom (cy + max_r <= pad_y + bh*0.66) never touches division hairline (bh*0.74)
        let max_r = (bh * 0.29).min(52.0);
        for (rad, alpha) in [(max_r, 0.10), (max_r * 0.80, 0.16)] {
            cr.arc(cx, cy, rad, 0.0, 2.0 * PI);
            cr.set_source_rgba(ir, ig, ib, alpha);
            cr.set_line_width(1.0);
            let _ = cr.stroke();
        }

        // Precision 11x11 Circular LED Dot-Matrix Solar Eclipse Core
        let grid = 11;
        let step = (max_r * 0.142).clamp(6.0, 7.4);
        let dot_r = (step * 0.345).clamp(2.1, 2.55);
        let half = (grid - 1) as f64 * 0.5;
        for gy in 0..grid {
            for gx in 0..grid {
                let dx = gx as f64 - half;
                let dy = gy as f64 - half;
                let dist = (dx * dx + dy * dy).sqrt();
                let x = cx + dx * step;
                let y = cy + dy * step;

                let in_core = dist <= 2.65;
                let on_ray = dist > 3.1
                    && dist <= 5.2
                    && (dx.abs() < 0.45
                        || dy.abs() < 0.45
                        || (dx.abs() - dy.abs()).abs() < 0.55);

                if in_core || on_ray {
                    let is_ember = dx >= 1.2 || (dx > 0.3 && dist > 2.2);
                    if is_ember {
                        cr.set_source_rgba(arf, agf, abf, 0.98);
                    } else {
                        cr.set_source_rgba(ir, ig, ib, 0.94);
                    }
                    cr.arc(x, y, dot_r, 0.0, 2.0 * PI);
                    let _ = cr.fill();
                }
            }
        }

        // Iconic Nothing Phone (3) tiny red hardware square indicator (bottom-left of plate)
        cr.rectangle(pad_x + 16.0, pad_y + bh - 24.0, 7.0, 7.0);
        cr.set_source_rgba(arf, agf, abf, 0.98);
        let _ = cr.fill();

        // Corner screw/registration ticks inside chassis plate
        for (tx, ty) in [
            (pad_x + 12.0, pad_y + 12.0),
            (pad_x + bw - 12.0, pad_y + 12.0),
            (pad_x + bw - 12.0, pad_y + bh - 12.0),
        ] {
            cr.arc(tx, ty, 2.1, 0.0, 2.0 * PI);
            cr.set_source_rgba(ir, ig, ib, 0.24);
            let _ = cr.fill();
        }

        // Monospace hardware revision imprint at bottom-right of plate
        cr.select_font_face(
            "JetBrains Mono",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Normal,
        );
        cr.set_font_size(9.5);
        cr.set_source_rgba(ir, ig, ib, 0.48);
        let imprint = format!("SOLAR · {}", os_ver);
        if let Ok(ext) = cr.text_extents(&imprint) {
            cr.move_to(pad_x + bw - 14.0 - ext.width(), pad_y + bh - 17.0);
            let _ = cr.show_text(&imprint);
        }
    });
    area
}

/// Nothing OS 3.5 Circular Dot-Matrix LED Telemetry Ring (32 crisp circular LEDs)
/// over an ultra-faint micro-dot hardware backdrop (`concept_blaze_kinetic_dark`).
pub fn dot_matrix_led_ring(
    ratio: f64,
    is_light: Rc<Cell<bool>>,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
    size: i32,
) -> DrawingArea {
    let clamped = ratio.clamp(0.0, 1.0);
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

        let total_dots = 32usize;
        let lit_dots = ((clamped * total_dots as f64).round() as usize).clamp(1, total_dots);
        // Peak 25% of lit arc glows Blaze Ember red (matching Kinetic Carbon concept!)
        let ember_count = (lit_dots / 4).max(if clamped >= 0.08 { 3 } else { 1 }).min(lit_dots);
        let ring_r = wf.min(hf) * 0.40;
        let dot_r = (wf.min(hf) * 0.032).clamp(2.4, 4.2);

        for i in 0..total_dots {
            let angle = -PI * 0.5 + (2.0 * PI * i as f64) / (total_dots as f64);
            let x = cx + ring_r * angle.cos();
            let y = cy + ring_r * angle.sin();

            if i < ember_count {
                cr.set_source_rgba(arf, agf, abf, 0.98);
            } else if i < lit_dots {
                if light {
                    cr.set_source_rgba(0.067, 0.067, 0.067, 0.94);
                } else {
                    cr.set_source_rgba(0.96, 0.96, 0.96, 0.94);
                }
            } else if light {
                cr.set_source_rgba(0.067, 0.067, 0.067, 0.14);
            } else {
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
            }
            cr.arc(x, y, dot_r, 0.0, 2.0 * PI);
            let _ = cr.fill();
        }
    });
    area
}

/// 3-Row Precision Dot-Matrix LED Bar for Storage & Battery (`concept_blaze_kinetic_light`).
/// Primary share renders in stark obsidian/white dots; secondary share renders in Blaze Ember;
/// remaining capacity renders in recessed matte dots.
pub fn dot_matrix_led_bar(
    rows: usize,
    used_ratio: f64,
    primary_fraction_of_used: f64,
    is_light: Rc<Cell<bool>>,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
) -> DrawingArea {
    let rows = rows.clamp(2, 4);
    let used = used_ratio.clamp(0.0, 1.0);
    let prim_frac = primary_fraction_of_used.clamp(0.0, 1.0);
    let area = DrawingArea::new();
    area.set_content_height((rows as i32) * 11 + 4);
    area.set_hexpand(true);

    area.set_draw_func(move |_, cr, w, h| {
        let wf = w as f64;
        let hf = h as f64;
        let light = is_light.get();
        let (ar, ag, ab) = accent_rgb.get();
        let (arf, agf, abf) = (ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0);

        let pitch = 10.5;
        let cols = ((wf - 4.0) / pitch).floor().max(12.0) as usize;
        let used_cols = (cols as f64 * used).round() as usize;
        let prim_cols = (used_cols as f64 * prim_frac).round() as usize;
        let dot_r = 3.2;
        let total_w = (cols.saturating_sub(1) as f64) * pitch;
        let start_x = ((wf - total_w) * 0.5).max(4.0);
        let total_h = (rows.saturating_sub(1) as f64) * pitch;
        let start_y = (hf - total_h) * 0.5;

        for r in 0..rows {
            for c in 0..cols {
                let x = start_x + (c as f64) * pitch;
                let y = start_y + (r as f64) * pitch;

                if c < prim_cols {
                    if light {
                        cr.set_source_rgba(0.067, 0.067, 0.067, 0.94);
                    } else {
                        cr.set_source_rgba(0.96, 0.96, 0.96, 0.94);
                    }
                } else if c < used_cols {
                    cr.set_source_rgba(arf, agf, abf, 0.96);
                } else if light {
                    cr.set_source_rgba(0.067, 0.067, 0.067, 0.14);
                } else {
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
                }
                cr.arc(x, y, dot_r, 0.0, 2.0 * PI);
                let _ = cr.fill();
            }
        }
    });
    area
}

/// Miniature 7x7 dot-matrix waveform artwork for the `Blaze Kinetic` Design Language Pack card.
pub fn dot_matrix_pack_art(
    is_light: Rc<Cell<bool>>,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(48);
    area.set_content_height(42);
    area.set_valign(Align::Center);

    area.set_draw_func(move |_, cr, w, h| {
        let light = is_light.get();
        let (ar, ag, ab) = accent_rgb.get();
        let pattern: [[u8; 7]; 6] = [
            [0, 0, 0, 0, 1, 2, 1],
            [0, 0, 0, 1, 1, 1, 0],
            [0, 0, 1, 1, 0, 1, 1],
            [0, 1, 1, 0, 1, 0, 0],
            [1, 2, 1, 1, 0, 0, 0],
            [1, 1, 0, 0, 0, 0, 0],
        ];
        let pitch = 6.2;
        let ox = (w as f64 - 6.0 * pitch) * 0.5;
        let oy = (h as f64 - 5.0 * pitch) * 0.5;
        for (r, row) in pattern.iter().enumerate() {
            for (c, &cell) in row.iter().enumerate() {
                let x = ox + c as f64 * pitch;
                let y = oy + r as f64 * pitch;
                match cell {
                    2 => cr.set_source_rgba(
                        ar as f64 / 255.0,
                        ag as f64 / 255.0,
                        ab as f64 / 255.0,
                        1.0,
                    ),
                    1 => {
                        if light {
                            cr.set_source_rgba(0.07, 0.08, 0.10, 0.92);
                        } else {
                            cr.set_source_rgba(0.95, 0.96, 0.99, 0.94);
                        }
                    }
                    _ => {
                        if light {
                            cr.set_source_rgba(0.10, 0.12, 0.16, 0.12);
                        } else {
                            cr.set_source_rgba(1.0, 1.0, 1.0, 0.11);
                        }
                    }
                }
                cr.arc(x, y, 2.0, 0.0, 2.0 * PI);
                let _ = cr.fill();
            }
        }
    });
    area
}

/// Circular Dot-Matrix Security Shield Emblem for `Sistem Sağlığı`.
pub fn dot_matrix_shield_emblem(
    healthy: usize,
    total: usize,
    is_light: Rc<Cell<bool>>,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(104);
    area.set_content_height(104);
    area.set_halign(Align::Center);
    area.set_valign(Align::Center);
    let all_ok = total > 0 && healthy == total;

    area.set_draw_func(move |_, cr, w, h| {
        let cx = w as f64 * 0.5;
        let cy = h as f64 * 0.5;
        let light = is_light.get();
        let (ar, ag, ab) = accent_rgb.get();

        // Outer 24-dot circular status ring
        let dots = 24usize;
        let lit = if total == 0 {
            0
        } else {
            (dots * healthy) / total
        };
        for i in 0..dots {
            let a = -PI * 0.5 + 2.0 * PI * (i as f64) / (dots as f64);
            let x = cx + 41.0 * a.cos();
            let y = cy + 41.0 * a.sin();
            if i < lit {
                if all_ok {
                    cr.set_source_rgba(0.09, 0.76, 0.50, 0.96);
                } else {
                    cr.set_source_rgba(ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0, 0.96);
                }
            } else if light {
                cr.set_source_rgba(0.10, 0.12, 0.16, 0.14);
            } else {
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
            }
            cr.arc(x, y, 2.7, 0.0, 2.0 * PI);
            let _ = cr.fill();
        }

        // Crisp inner monochrome geometric shield
        cr.move_to(cx, cy - 20.0);
        cr.line_to(cx + 16.0, cy - 13.0);
        cr.line_to(cx + 14.0, cy + 3.0);
        cr.curve_to(cx + 12.0, cy + 14.0, cx + 3.0, cy + 19.0, cx, cy + 21.0);
        cr.curve_to(cx - 3.0, cy + 19.0, cx - 12.0, cy + 14.0, cx - 14.0, cy + 3.0);
        cr.line_to(cx - 16.0, cy - 13.0);
        cr.close_path();
        if light {
            cr.set_source_rgba(0.07, 0.08, 0.10, 0.92);
        } else {
            cr.set_source_rgba(0.95, 0.96, 0.99, 0.94);
        }
        let _ = cr.fill();

        // Checkmark inside inverted shield
        if light {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.98);
        } else {
            cr.set_source_rgba(0.06, 0.07, 0.09, 0.98);
        }
        cr.set_line_width(2.6);
        cr.set_line_cap(cairo::LineCap::Round);
        cr.set_line_join(cairo::LineJoin::Round);
        cr.move_to(cx - 6.5, cy + 0.5);
        cr.line_to(cx - 1.2, cy + 5.8);
        cr.line_to(cx + 7.5, cy - 5.2);
        let _ = cr.stroke();
    });
    area
}

/// Surgical 6px Blaze Ember active indicator dot (`●`) for active rail pills & status labels.
pub fn ember_status_dot(
    visible_cell: Rc<Cell<bool>>,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
    size: i32,
) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(size);
    area.set_content_height(size);
    area.set_valign(Align::Center);
    area.set_halign(Align::Center);
    area.set_draw_func(move |_, cr, w, h| {
        if !visible_cell.get() {
            return;
        }
        let (r, g, b) = accent_rgb.get();
        cr.arc(
            w as f64 * 0.5,
            h as f64 * 0.5,
            (w.min(h) as f64) * 0.42,
            0.0,
            2.0 * PI,
        );
        cr.set_source_rgba(r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, 1.0);
        let _ = cr.fill();
    });
    area
}

/// Stark monochrome legend indicator dot (`#111111` light / `#f5f5f5` dark) matching the
/// primary ink LED dots in `dot_matrix_led_bar` and `dot_matrix_led_ring`.
pub fn neutral_status_dot(is_light: Rc<Cell<bool>>, size: i32) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(size);
    area.set_content_height(size);
    area.set_valign(Align::Center);
    area.set_halign(Align::Center);
    area.set_draw_func(move |_, cr, w, h| {
        if is_light.get() {
            cr.set_source_rgba(0.067, 0.067, 0.067, 0.92);
        } else {
            cr.set_source_rgba(0.96, 0.96, 0.96, 0.92);
        }
        cr.arc(
            w as f64 * 0.5,
            h as f64 * 0.5,
            (w.min(h) as f64) * 0.42,
            0.0,
            2.0 * PI,
        );
        let _ = cr.fill();
    });
    area
}

/// Monochrome Kinetic Icon Well (`Blaze Kinetic` signature — ZERO rainbow candy gradients):
/// Recessed matte neutral well when inactive; high-contrast stark inverted square/squircle
/// (`#FFFFFF` well + `#0B0C0E` glyph on dark; `#111316` well + `#FFFFFF` glyph on light) when active.
#[allow(dead_code)]
pub fn kinetic_icon_well(
    icon_name: &str,
    active_cell: Rc<Cell<bool>>,
    is_light: Rc<Cell<bool>>,
    size: i32,
) -> (Overlay, DrawingArea, Image) {
    let bg = DrawingArea::new();
    bg.set_content_width(size);
    bg.set_content_height(size);
    bg.set_valign(Align::Center);
    bg.set_halign(Align::Center);

    let act_d = active_cell.clone();
    let light_d = is_light.clone();
    bg.set_draw_func(move |_, cr, w, h| {
        let wf = w as f64;
        let hf = h as f64;
        crate::settings_v2::components::cairo_superellipse(
            cr,
            wf * 0.5,
            hf * 0.5,
            wf * 0.47,
            hf * 0.47,
            4.2,
        );
        let light = light_d.get();
        if act_d.get() {
            if light {
                cr.set_source_rgb(0.067, 0.075, 0.086); // stark obsidian
            } else {
                cr.set_source_rgb(0.96, 0.97, 0.99); // stark white
            }
        } else if light {
            cr.set_source_rgba(0.07, 0.09, 0.13, 0.075);
        } else {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.065);
        }
        let _ = cr.fill();
    });

    let icon = Image::from_icon_name(icon_name);
    icon.set_pixel_size((size as f64 * 0.54).round() as i32);
    icon.set_halign(Align::Center);
    icon.set_valign(Align::Center);
    if active_cell.get() {
        icon.add_css_class("v2-kinetic-icon-inv");
    } else {
        icon.add_css_class("v2-kinetic-icon-mono");
    }

    let ov = Overlay::new();
    ov.set_child(Some(&bg));
    ov.add_overlay(&icon);
    ov.set_valign(Align::Center);
    ov.set_halign(Align::Center);
    (ov, bg, icon)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turkish_upper_handles_dotted_and_dotless_i() {
        assert_eq!(turkish_upper("Kişiselleştirme"), "KİŞİSELLEŞTİRME");
        assert_eq!(turkish_upper("Blaze SolarEvolution"), "BLAZE SOLAREVOLUTION");
        assert_eq!(turkish_upper("Blaze AI Motion"), "BLAZE AI MOTION");
        assert_eq!(turkish_upper("Linux Çekirdeği"), "LINUX ÇEKİRDEĞİ");
        assert_eq!(turkish_upper("Wi-Fi"), "WI-FI");
        assert_eq!(turkish_upper("Circle to Search"), "CIRCLE TO SEARCH");
        assert_eq!(turkish_upper("Güç ve Pil"), "GÜÇ VE PİL");
        assert_eq!(turkish_upper("Sistem Sağlığı"), "SİSTEM SAĞLIĞI");
    }

    #[test]
    fn upper_for_display_switches_cleanly_between_tr_and_en() {
        use solar_common::i18n::{set_active_ui_lang, ui_lang, UiLang};
        let prev = ui_lang();
        set_active_ui_lang(UiLang::En);
        assert_eq!(upper_for_display("Design Language Pack"), "DESIGN LANGUAGE PACK");
        assert_eq!(upper_for_display("Personalization"), "PERSONALIZATION");
        set_active_ui_lang(UiLang::Tr);
        assert_eq!(upper_for_display("Kişiselleştirme"), "KİŞİSELLEŞTİRME");
        assert_eq!(upper_for_display("Blaze AI Motion"), "BLAZE AI MOTION");
        set_active_ui_lang(prev);
    }

    #[test]
    fn dot_matrix_glyphs_and_dimensions_are_non_empty() {
        for ch in "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789ÇĞİÖŞÜ.:-/%&+".chars() {
            let bits = glyph_5x7(ch);
            assert!(
                bits.iter().any(|&b| b != 0),
                "glyph `{}` must have at least one lit circular dot",
                ch
            );
        }
        let (w, h) = measure_dot_matrix_text("BLAZE SOLAREVOLUTION", 3.6, true);
        assert!(w > 200 && h > 20);
    }
}
