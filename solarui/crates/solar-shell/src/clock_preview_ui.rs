//! Interactive Cairo visual preview picker for BlazeOS Pixel-inspired lock & SDDM clock styles.

use cairo::Context;
use gtk4::prelude::*;
use gtk4::{Box as GtkBox, Button, DrawingArea, Grid, Label, Orientation};
use pangocairo::pango::FontDescription;
use std::cell::RefCell;
use std::collections::HashMap;
use std::f64::consts::PI;
use std::rc::Rc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockStyleOption {
    pub id: &'static str,
    pub label_tr: &'static str,
    pub label_en: &'static str,
    pub subtitle_tr: &'static str,
    pub subtitle_en: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClockFontAction {
    Keep,
    Set(String),
    Reset,
}

pub const CLOCK_STYLE_OPTIONS: &[ClockStyleOption] = &[
    ClockStyleOption {
        id: "classic",
        label_tr: "Klasik",
        label_en: "Classic",
        subtitle_tr: "Varsayılan sade düzen",
        subtitle_en: "Default clean layout",
    },
    ClockStyleOption {
        id: "dynamic",
        label_tr: "Dynamic 2x2",
        label_en: "Dynamic 2x2",
        subtitle_tr: "Eğimli iki tonlu büyük saat",
        subtitle_en: "Tilted two-tone stacked clock",
    },
    ClockStyleOption {
        id: "small",
        label_tr: "Small Yatay",
        label_en: "Small Compact",
        subtitle_tr: "Üstte kompakt saat ve tarih",
        subtitle_en: "Compact header clock & date",
    },
    ClockStyleOption {
        id: "overlap",
        label_tr: "Number Overlap",
        label_en: "Number Overlap",
        subtitle_tr: "Kesimli üst üste binen rakamlar",
        subtitle_en: "Die-cut overlapping numerals",
    },
    ClockStyleOption {
        id: "inflate",
        label_tr: "Inflate Balonlu",
        label_en: "Inflate Balloon",
        subtitle_tr: "4 tonlu şişkin balon kontur",
        subtitle_en: "4-tone puffy outlined bubbles",
    },
    ClockStyleOption {
        id: "puff",
        label_tr: "Puff (DynaPuff)",
        label_en: "Puff (DynaPuff)",
        subtitle_tr: "Esnek yuvarlak balon stili",
        subtitle_en: "Playful variable puff style",
    },
    ClockStyleOption {
        id: "liquid",
        label_tr: "Liquid Glass (macOS)",
        label_en: "Liquid Glass (macOS)",
        subtitle_tr: "Yarı saydam sıvı cam ve ışık kırılımı",
        subtitle_en: "Translucent liquid glass with specular bevel",
    },
    ClockStyleOption {
        id: "frosted",
        label_tr: "Frosted Glass (macOS)",
        label_en: "Frosted Glass (macOS)",
        subtitle_tr: "Yumuşak buzlu cam parlaklığı",
        subtitle_en: "Soft luminous frosted glass numerals",
    },
];

pub fn sddm_clock_fields_from_kv(kv: &HashMap<String, String>) -> (String, String) {
    let style = kv
        .get("clockStyle")
        .map(|s| solar_common::lock_clock::normalize_clock_style(s).to_string())
        .unwrap_or_else(|| "classic".to_string());
    let custom_font = kv
        .get("customClockFont")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    (style, custom_font)
}

pub fn build_sddm_options_args(
    clock_style: &str,
    use_24h: Option<bool>,
    auto_color: Option<bool>,
    cursor_theme: Option<&str>,
    cursor_size: Option<&str>,
    font_action: &ClockFontAction,
) -> Vec<String> {
    let mut args = vec![
        "--set-options".to_string(),
        "--clock-style".to_string(),
        solar_common::lock_clock::normalize_clock_style(clock_style).to_string(),
    ];
    if let Some(v) = use_24h {
        args.push("--clock-24h".to_string());
        args.push(if v { "true" } else { "false" }.to_string());
    }
    if let Some(v) = auto_color {
        args.push("--auto-color".to_string());
        args.push(if v { "true" } else { "false" }.to_string());
    }
    if let Some(theme) = cursor_theme {
        args.push("--cursor-theme".to_string());
        args.push(theme.to_string());
    }
    if let Some(size) = cursor_size {
        args.push("--cursor-size".to_string());
        args.push(size.to_string());
    }
    match font_action {
        ClockFontAction::Keep => {}
        ClockFontAction::Set(path) if !path.trim().is_empty() => {
            args.push("--set-clock-font".to_string());
            args.push(path.trim().to_string());
        }
        ClockFontAction::Set(_) => {}
        ClockFontAction::Reset => {
            args.push("--reset-clock-font".to_string());
        }
    }
    args
}

fn parse_accent_rgb(hex: &str) -> (f64, f64, f64) {
    let clean = hex.trim().trim_start_matches('#');
    if clean.is_ascii() && clean.len() >= 6 {
        let r = u8::from_str_radix(&clean[0..2], 16).unwrap_or(56) as f64 / 255.0;
        let g = u8::from_str_radix(&clean[2..4], 16).unwrap_or(189) as f64 / 255.0;
        let b = u8::from_str_radix(&clean[4..6], 16).unwrap_or(248) as f64 / 255.0;
        (r, g, b)
    } else {
        (0.22, 0.74, 0.97)
    }
}

fn mix_rgb(a: (f64, f64, f64), b: (f64, f64, f64), t: f64) -> (f64, f64, f64) {
    (
        a.0 + (b.0 - a.0) * t,
        a.1 + (b.1 - a.1) * t,
        a.2 + (b.2 - a.2) * t,
    )
}

fn draw_centered_glyph(
    cr: &Context,
    glyph: &str,
    font_desc_str: &str,
    cx: f64,
    cy: f64,
    deg: f64,
    fill: (f64, f64, f64),
    stroke: Option<((f64, f64, f64), f64)>,
) {
    let layout = pangocairo::functions::create_layout(cr);
    let desc = FontDescription::from_string(font_desc_str);
    layout.set_font_description(Some(&desc));
    layout.set_text(glyph);
    let (w, h) = layout.pixel_size();
    let _ = cr.save();
    cr.translate(cx, cy);
    cr.rotate(deg * PI / 180.0);
    cr.move_to(-(w as f64) / 2.0, -(h as f64) / 2.0);
    pangocairo::functions::layout_path(cr, &layout);
    if let Some((sc, sw)) = stroke {
        cr.set_source_rgb(sc.0, sc.1, sc.2);
        cr.set_line_width(sw);
        cr.set_line_join(cairo::LineJoin::Round);
        let _ = cr.stroke_preserve();
    }
    cr.set_source_rgb(fill.0, fill.1, fill.2);
    let _ = cr.fill();
    let _ = cr.restore();
}

fn draw_clock_preview(cr: &Context, width: i32, height: i32, style: &str, accent: (f64, f64, f64)) {
    let w = width as f64;
    let h = height as f64;
    let r = 10.0;

    // Rounded mini wallpaper canvas
    cr.new_sub_path();
    cr.arc(w - r, r, r, -PI / 2.0, 0.0);
    cr.arc(w - r, h - r, r, 0.0, PI / 2.0);
    cr.arc(r, h - r, r, PI / 2.0, PI);
    cr.arc(r, r, r, PI, 3.0 * PI / 2.0);
    cr.close_path();
    let _ = cr.save();
    cr.clip();

    let bg_top = mix_rgb((0.06, 0.09, 0.14), accent, 0.20);
    let bg_bot = mix_rgb((0.04, 0.05, 0.09), accent, 0.07);
    let grad = cairo::LinearGradient::new(0.0, 0.0, w, h);
    grad.add_color_stop_rgb(0.0, bg_top.0, bg_top.1, bg_top.2);
    grad.add_color_stop_rgb(1.0, bg_bot.0, bg_bot.1, bg_bot.2);
    let _ = cr.set_source(&grad);
    let _ = cr.paint();

    let bright = mix_rgb(accent, (1.0, 1.0, 1.0), 0.25);
    let warm_mid = mix_rgb(accent, (0.12, 0.14, 0.20), 0.22);
    let pastel = mix_rgb(accent, (1.0, 1.0, 1.0), 0.72);
    let soft_alt = mix_rgb(accent, (0.85, 0.88, 1.0), 0.58);
    let deep = mix_rgb(accent, (0.04, 0.08, 0.16), 0.58);
    let slate = mix_rgb(accent, (0.18, 0.24, 0.36), 0.48);
    let dark_stroke = mix_rgb(accent, (0.02, 0.04, 0.09), 0.78);

    match style {
        "dynamic" => {
            let f = "Google Sans Flex Heavy 27";
            draw_centered_glyph(cr, "1", f, w * 0.40, h * 0.31, -5.0, bright, None);
            draw_centered_glyph(cr, "7", f, w * 0.60, h * 0.32, 4.0, warm_mid, None);
            draw_centered_glyph(cr, "3", f, w * 0.41, h * 0.69, 4.0, warm_mid, None);
            draw_centered_glyph(cr, "9", f, w * 0.61, h * 0.68, -5.0, bright, None);
        }
        "small" => {
            let f = "Google Sans Flex Heavy 17";
            draw_centered_glyph(cr, "1", f, w * 0.20, h * 0.30, -3.0, bright, None);
            draw_centered_glyph(cr, "7", f, w * 0.30, h * 0.30, 3.0, warm_mid, None);
            draw_centered_glyph(cr, ":", f, w * 0.37, h * 0.28, 0.0, warm_mid, None);
            draw_centered_glyph(cr, "3", f, w * 0.44, h * 0.30, -3.0, bright, None);
            draw_centered_glyph(cr, "9", f, w * 0.54, h * 0.30, 3.0, warm_mid, None);
            // Tiny date pill line beneath compact clock
            cr.set_source_rgba(pastel.0, pastel.1, pastel.2, 0.75);
            cr.rectangle(w * 0.15, h * 0.50, w * 0.42, 4.0);
            let _ = cr.fill();
        }
        "overlap" => {
            let f = "Google Sans Flex Heavy 29";
            let cut = Some((bg_bot, 4.4));
            draw_centered_glyph(cr, "0", f, w * 0.42, h * 0.33, 0.0, pastel, None);
            draw_centered_glyph(cr, "3", f, w * 0.57, h * 0.33, 0.0, soft_alt, cut);
            draw_centered_glyph(cr, "3", f, w * 0.42, h * 0.65, 0.0, soft_alt, cut);
            draw_centered_glyph(cr, "5", f, w * 0.57, h * 0.65, 0.0, pastel, cut);
        }
        "inflate" => {
            let f = "Cherry Bomb One Bold 25";
            draw_centered_glyph(cr, "2", f, w * 0.41, h * 0.32, -6.0, deep, Some(((0.97, 0.98, 1.0), 3.6)));
            draw_centered_glyph(cr, "1", f, w * 0.59, h * 0.33, 6.0, pastel, Some((dark_stroke, 3.6)));
            draw_centered_glyph(cr, "3", f, w * 0.42, h * 0.67, -4.0, soft_alt, Some((dark_stroke, 3.6)));
            draw_centered_glyph(cr, "7", f, w * 0.58, h * 0.68, 7.0, slate, Some(((0.97, 0.98, 1.0), 3.6)));
        }
        "puff" => {
            let f = "DynaPuff Bold 25";
            draw_centered_glyph(cr, "2", f, w * 0.41, h * 0.32, -5.0, pastel, Some((dark_stroke, 3.2)));
            draw_centered_glyph(cr, "1", f, w * 0.59, h * 0.31, 5.0, deep, Some(((0.97, 0.98, 1.0), 3.2)));
            draw_centered_glyph(cr, "3", f, w * 0.42, h * 0.67, -3.0, slate, Some(((0.97, 0.98, 1.0), 3.2)));
            draw_centered_glyph(cr, "7", f, w * 0.59, h * 0.68, 6.0, soft_alt, Some((dark_stroke, 3.2)));
        }
        "liquid" => {
            // Miniature alpine sky & snow peak canvas to clearly illustrate optical glass refraction
            let sky = cairo::LinearGradient::new(0.0, 0.0, 0.0, h);
            sky.add_color_stop_rgb(0.0, 0.28, 0.48, 0.72);
            sky.add_color_stop_rgb(0.45, 0.62, 0.76, 0.88);
            sky.add_color_stop_rgb(1.0, 0.14, 0.22, 0.34);
            let _ = cr.set_source(&sky);
            let _ = cr.paint();

            cr.move_to(0.0, h);
            cr.line_to(0.0, h * 0.62);
            cr.line_to(w * 0.28, h * 0.36);
            cr.line_to(w * 0.52, h * 0.54);
            cr.line_to(w * 0.78, h * 0.30);
            cr.line_to(w, h * 0.50);
            cr.line_to(w, h);
            cr.close_path();
            cr.set_source_rgba(0.10, 0.16, 0.26, 0.85);
            let _ = cr.fill();

            let f = "Google Sans Flex Bold 26";
            let layout = pangocairo::functions::create_layout(cr);
            let desc = FontDescription::from_string(f);
            layout.set_font_description(Some(&desc));
            layout.set_text("12:21");
            let (tw, th) = layout.pixel_size();
            let gx = (w - tw as f64) / 2.0;
            let gy = (h - th as f64) / 2.0;

            // Soft floating shadow
            let _ = cr.save();
            cr.move_to(gx, gy + 2.0);
            pangocairo::functions::layout_path(cr, &layout);
            cr.set_source_rgba(0.02, 0.05, 0.12, 0.42);
            let _ = cr.fill();
            let _ = cr.restore();

            // Refracted translucent crystal body + sculpted specular rim
            let _ = cr.save();
            cr.move_to(gx, gy);
            pangocairo::functions::layout_path(cr, &layout);
            let body = cairo::LinearGradient::new(0.0, gy, 0.0, gy + th as f64);
            body.add_color_stop_rgba(0.0, 0.94, 0.98, 1.0, 0.66);
            body.add_color_stop_rgba(0.42, 0.68, 0.82, 0.96, 0.36);
            body.add_color_stop_rgba(0.70, 0.42, 0.58, 0.78, 0.44);
            body.add_color_stop_rgba(1.0, 0.88, 0.95, 1.0, 0.62);
            let _ = cr.set_source(&body);
            let _ = cr.fill_preserve();

            cr.set_line_width(1.6);
            let rim = cairo::LinearGradient::new(gx, gy, gx + tw as f64, gy + th as f64);
            rim.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.95);
            rim.add_color_stop_rgba(0.5, 0.78, 0.89, 1.0, 0.55);
            rim.add_color_stop_rgba(1.0, 0.96, 0.99, 1.0, 0.90);
            let _ = cr.set_source(&rim);
            let _ = cr.stroke();
            let _ = cr.restore();
        }
        "frosted" => {
            // Miniature Sonoma ridge & misty horizon canvas to illustrate vibrant frosted glass
            let sky = cairo::LinearGradient::new(0.0, 0.0, 0.0, h);
            sky.add_color_stop_rgb(0.0, 0.74, 0.79, 0.84);
            sky.add_color_stop_rgb(0.45, 0.22, 0.34, 0.54);
            sky.add_color_stop_rgb(1.0, 0.26, 0.36, 0.16);
            let _ = cr.set_source(&sky);
            let _ = cr.paint();

            let f = "Google Sans Flex SemiBold 26";
            let layout = pangocairo::functions::create_layout(cr);
            let desc = FontDescription::from_string(f);
            layout.set_font_description(Some(&desc));
            layout.set_text("10:55");
            let (tw, th) = layout.pixel_size();
            let gx = (w - tw as f64) / 2.0;
            let gy = (h - th as f64) / 2.0;

            let _ = cr.save();
            cr.move_to(gx, gy);
            pangocairo::functions::layout_path(cr, &layout);
            let frost = cairo::LinearGradient::new(0.0, gy, 0.0, gy + th as f64);
            frost.add_color_stop_rgba(0.0, 0.98, 0.99, 1.0, 0.95);
            frost.add_color_stop_rgba(0.52, 0.74, 0.84, 0.99, 0.88);
            frost.add_color_stop_rgba(1.0, 0.92, 0.95, 0.92, 0.92);
            let _ = cr.set_source(&frost);
            let _ = cr.fill_preserve();
            cr.set_line_width(0.9);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.75);
            let _ = cr.stroke();
            let _ = cr.restore();
        }
        _ => {
            let f = "Sans SemiBold 22";
            draw_centered_glyph(cr, "17", f, w * 0.50, h * 0.34, 0.0, bright, None);
            draw_centered_glyph(cr, "39", f, w * 0.50, h * 0.66, 0.0, pastel, None);
        }
    }

    let _ = cr.restore();
}

pub fn build_clock_style_picker<F>(
    initial_style: &str,
    accent_hex: &str,
    is_en: bool,
    on_select: F,
) -> (GtkBox, Rc<RefCell<String>>)
where
    F: Fn(String) + 'static,
{
    let root = GtkBox::new(Orientation::Vertical, 8);
    let selected = Rc::new(RefCell::new(
        solar_common::lock_clock::normalize_clock_style(initial_style).to_string(),
    ));
    let accent = parse_accent_rgb(accent_hex);

    let grid = Grid::new();
    grid.set_row_spacing(10);
    grid.set_column_spacing(10);
    grid.set_column_homogeneous(true);

    let buttons: Rc<RefCell<Vec<(&'static str, Button)>>> = Rc::new(RefCell::new(Vec::new()));
    let on_select_rc: Rc<dyn Fn(String)> = Rc::new(on_select);

    for (idx, opt) in CLOCK_STYLE_OPTIONS.iter().enumerate() {
        let btn = Button::new();
        btn.add_css_class("clock-style-card");
        if *selected.borrow() == opt.id {
            btn.add_css_class("clock-style-card-active");
        }
        btn.set_hexpand(true);

        let inner = GtkBox::new(Orientation::Vertical, 6);
        inner.set_margin_top(6);
        inner.set_margin_bottom(6);
        inner.set_margin_start(6);
        inner.set_margin_end(6);

        let da = DrawingArea::new();
        da.set_content_width(140);
        da.set_content_height(84);
        da.set_hexpand(true);
        let style_id = opt.id;
        da.set_draw_func(move |_, cr, w, h| {
            draw_clock_preview(cr, w, h, style_id, accent);
        });
        inner.append(&da);

        let title = Label::new(Some(if is_en { opt.label_en } else { opt.label_tr }));
        title.add_css_class("setting-label");
        title.set_halign(gtk4::Align::Start);
        inner.append(&title);

        let sub = Label::new(Some(if is_en { opt.subtitle_en } else { opt.subtitle_tr }));
        sub.add_css_class("settings-meta");
        sub.set_halign(gtk4::Align::Start);
        sub.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        inner.append(&sub);

        btn.set_child(Some(&inner));

        let sel_c = selected.clone();
        let btns_c = buttons.clone();
        let cb_c = on_select_rc.clone();
        let chosen_id = opt.id;
        btn.connect_clicked(move |_| {
            *sel_c.borrow_mut() = chosen_id.to_string();
            for (id, b) in btns_c.borrow().iter() {
                if *id == chosen_id {
                    b.add_css_class("clock-style-card-active");
                } else {
                    b.remove_css_class("clock-style-card-active");
                }
            }
            cb_c(chosen_id.to_string());
        });

        buttons.borrow_mut().push((opt.id, btn.clone()));
        let col = (idx % 3) as i32;
        let row = (idx / 3) as i32;
        grid.attach(&btn, col, row, 1, 1);
    }

    root.append(&grid);
    (root, selected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_style_options_expose_all_six_styles_in_order() {
        let ids: Vec<&str> = CLOCK_STYLE_OPTIONS.iter().map(|o| o.id).collect();
        assert_eq!(
            ids,
            vec!["classic", "dynamic", "small", "overlap", "inflate", "puff", "liquid", "frosted"]
        );
        for opt in CLOCK_STYLE_OPTIONS {
            assert!(!opt.label_tr.is_empty());
            assert!(!opt.label_en.is_empty());
            assert!(!opt.subtitle_tr.is_empty());
            assert!(!opt.subtitle_en.is_empty());
        }
    }

    #[test]
    fn sddm_clock_fields_from_kv_reads_and_normalizes_style_and_font() {
        let mut kv = HashMap::new();
        kv.insert("clockStyle".to_string(), "INFLATE".to_string());
        kv.insert(
            "customClockFont".to_string(),
            "/var/lib/blaze/sddm/custom-clock-font.ttf".to_string(),
        );
        let (style, font) = sddm_clock_fields_from_kv(&kv);
        assert_eq!(style, "inflate");
        assert_eq!(font, "/var/lib/blaze/sddm/custom-clock-font.ttf");

        let mut bad = HashMap::new();
        bad.insert("clockStyle".to_string(), "invalid_xyz".to_string());
        let (fallback, empty_font) = sddm_clock_fields_from_kv(&bad);
        assert_eq!(fallback, "classic");
        assert_eq!(empty_font, "");
    }

    #[test]
    fn build_sddm_options_args_batches_style_options_and_font_into_single_call() {
        let args = build_sddm_options_args(
            "puff",
            Some(true),
            Some(false),
            Some("Moga-Cursor"),
            Some("32"),
            &ClockFontAction::Set("/tmp/MyFont.ttf".to_string()),
        );
        assert_eq!(args[0], "--set-options");
        assert!(args.windows(2).any(|w| w == ["--clock-style", "puff"]));
        assert!(args.windows(2).any(|w| w == ["--clock-24h", "true"]));
        assert!(args.windows(2).any(|w| w == ["--auto-color", "false"]));
        assert!(args.windows(2).any(|w| w == ["--cursor-theme", "Moga-Cursor"]));
        assert!(args.windows(2).any(|w| w == ["--cursor-size", "32"]));
        assert!(args.windows(2).any(|w| w == ["--set-clock-font", "/tmp/MyFont.ttf"]));

        let reset_args = build_sddm_options_args(
            "overlap",
            None,
            None,
            None,
            None,
            &ClockFontAction::Reset,
        );
        assert_eq!(reset_args[0], "--set-options");
        assert!(reset_args.windows(2).any(|w| w == ["--clock-style", "overlap"]));
        assert!(reset_args.iter().any(|a| a == "--reset-clock-font"));
        assert!(!reset_args.iter().any(|a| a == "--set-clock-font"));
    }

    #[test]
    fn parse_accent_rgb_handles_non_ascii_without_panicking() {
        let fallback = parse_accent_rgb("#🔥12345");
        assert!((fallback.0 - 0.22).abs() < 0.01);
        let ok = parse_accent_rgb("#FF8000");
        assert!((ok.0 - 1.0).abs() < 0.01);
        assert!((ok.1 - 0.502).abs() < 0.01);
        assert!((ok.2 - 0.0).abs() < 0.01);
    }
}
