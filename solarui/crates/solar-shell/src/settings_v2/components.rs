// ==============================================================================
// SolarUI Settings v2 — Flagship ColorOS 16/17 + OriginOS 5/6 Primitives
// - True G2 continuous-curvature superellipse squircle icon badges (Cairo)
// - OriginOS 6 hollow circular radio rings & corner checkmark badges
// - Borderless GroupedCard with leading-offset optical inset hairlines
// - Zero raw GtkDropDown: custom frosted Popover picker rows & segmented pills
// - ColorOS 16/17 About Hero artwork, Storage bar, Security Shield medallion,
//   Battery hero bar, and OriginOS 6 concentric rings & editorial banners
// ==============================================================================

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Adjustment, Box as GtkBox, Button, CenterBox, DrawingArea, Entry, EventControllerMotion,
    Image, Label, Orientation, Overlay, Popover, PositionType, Scale, ScrolledWindow, Switch,
    Widget,
};
use solar_common::{
    accent_fg_for_hex, hex_to_rgb, resolve_expressive_palette, BlazeDesignLanguage,
    BlazeExpressiveScheme,
};
use std::cell::{Cell, RefCell};
use std::f64::consts::PI;
use std::rc::Rc;

thread_local! {
    static ACTIVE_DESIGN_LANGUAGE: Cell<BlazeDesignLanguage> =
        const { Cell::new(BlazeDesignLanguage::BlazeKinetic) };
    static ACTIVE_EXPRESSIVE_SCHEME: Cell<BlazeExpressiveScheme> =
        const { Cell::new(BlazeExpressiveScheme::TonalSpot) };
    static ACTIVE_RAW_ACCENT_HEX: RefCell<String> = const { RefCell::new(String::new()) };
    static ACTIVE_IS_LIGHT: Cell<bool> = const { Cell::new(false) };
}

/// Syncs the UI-thread active `BlazeDesignLanguage` pack used by shared row & radio
/// primitives so all 20 Settings pages automatically render pack-native icons and rings.
pub fn set_active_design_language(lang: BlazeDesignLanguage) {
    ACTIVE_DESIGN_LANGUAGE.with(|c| c.set(lang));
}

pub fn active_design_language() -> BlazeDesignLanguage {
    ACTIVE_DESIGN_LANGUAGE.with(|c| c.get())
}

/// Syncs UI-thread HCT palette seed context (`expressive_scheme`, un-darkened raw
/// `effective_pack_appearance.accent_hex`, and polarity) so Cairo primitives match
/// `theme_expressive.rs` CSS tokens with zero Light-mode HCT drift.
pub fn set_active_expressive_context(
    scheme: BlazeExpressiveScheme,
    raw_accent_hex: &str,
    is_light: bool,
) {
    ACTIVE_EXPRESSIVE_SCHEME.with(|c| c.set(scheme));
    ACTIVE_RAW_ACCENT_HEX.with(|c| {
        let mut s = c.borrow_mut();
        s.clear();
        s.push_str(raw_accent_hex);
    });
    ACTIVE_IS_LIGHT.with(|c| c.set(is_light));
}

pub fn active_expressive_scheme() -> BlazeExpressiveScheme {
    ACTIVE_EXPRESSIVE_SCHEME.with(|c| c.get())
}

pub fn active_raw_accent_hex() -> String {
    ACTIVE_RAW_ACCENT_HEX.with(|c| c.borrow().clone())
}

pub fn active_is_light() -> bool {
    ACTIVE_IS_LIGHT.with(|c| c.get())
}

// ==============================================================================
// Cairo Geometry Helpers (True G2 Superellipse + Rounded Rect)
// ==============================================================================

/// Traces a true G2 continuous-curvature superellipse (squircle) path.
/// Exponent `n = 4.2` matches ColorOS 17 / OriginOS 6 optical corner continuity.
pub fn cairo_superellipse(cr: &cairo::Context, cx: f64, cy: f64, rx: f64, ry: f64, n: f64) {
    let steps = 48;
    for i in 0..=steps {
        let theta = 2.0 * PI * (i as f64) / (steps as f64);
        let ct = theta.cos();
        let st = theta.sin();
        let exp = 2.0 / n;
        let x = cx + rx * ct.abs().powf(exp) * ct.signum();
        let y = cy + ry * st.abs().powf(exp) * st.signum();
        if i == 0 {
            cr.move_to(x, y);
        } else {
            cr.line_to(x, y);
        }
    }
    cr.close_path();
}

pub fn cairo_rounded_rect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI * 0.5, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI * 0.5);
    cr.arc(x + r, y + h - r, r, PI * 0.5, PI);
    cr.arc(x + r, y + r, r, PI, 1.5 * PI);
    cr.close_path();
}

// ==============================================================================
// 1. Monochrome Kinetic Icon Well (Part 1 Stock) & Legacy G2 Squircle Badge
// ==============================================================================

/// Bare razor-crisp monochrome row icon (`Nothing OS 5.0` list clarity — zero gray boxes
/// cluttering passive list rows; centered in a fixed 26px slot for laser-straight indentation).
pub fn bare_row_icon(icon_name: &str, slot_size: i32) -> CenterBox {
    let slot = CenterBox::new();
    slot.add_css_class("v2-row-icon-bare");
    slot.set_size_request(slot_size, slot_size);
    slot.set_hexpand(false);
    slot.set_vexpand(false);
    slot.set_halign(Align::Center);
    slot.set_valign(Align::Center);

    let icon = Image::from_icon_name(icon_name);
    icon.set_pixel_size((slot_size as f64 * 0.68).round() as i32);
    icon.set_halign(Align::Center);
    icon.set_valign(Align::Center);
    icon.add_css_class("v2-kinetic-icon-mono");
    slot.set_center_widget(Some(&icon));
    slot
}

/// Recessed monochrome matte icon well (`Blaze Kinetic` standalone centered mode tiles).
/// Uses `CenterBox` so the symbolic icon sits dead-center inside the square well without
/// propagating `hexpand` to parent rows or navigation items.
pub fn monochrome_icon_well(icon_name: &str, size: i32) -> CenterBox {
    let well = CenterBox::new();
    well.add_css_class("v2-icon-well");
    well.set_size_request(size, size);
    well.set_hexpand(false);
    well.set_vexpand(false);
    well.set_halign(Align::Center);
    well.set_valign(Align::Center);

    let icon = Image::from_icon_name(icon_name);
    icon.set_pixel_size((size as f64 * 0.54).round() as i32);
    icon.set_halign(Align::Center);
    icon.set_valign(Align::Center);
    icon.add_css_class("v2-kinetic-icon-mono");
    well.set_center_widget(Some(&icon));
    well
}

/// Nothing OS 3.5 Modular Bento Toggle Card:
/// Bare crisp 18px monochrome icon top-left, tactile switch top-right,
/// calm Medium title + quiet muted subtitle anchored bottom-left.
pub fn bento_toggle_card(
    icon_name: &str,
    title: &str,
    subtitle: &str,
    initial: bool,
    ember_active: bool,
    on_toggle: impl Fn(bool) + 'static,
) -> (GtkBox, Switch) {
    let card = GtkBox::new(Orientation::Vertical, 12);
    card.add_css_class("v2-bento-toggle");
    card.set_hexpand(true);
    card.set_vexpand(true);

    let top = GtkBox::new(Orientation::Horizontal, 8);
    let img = Image::from_icon_name(icon_name);
    img.set_pixel_size(19);
    img.add_css_class("v2-bento-icon");
    img.set_halign(Align::Start);
    img.set_valign(Align::Center);
    top.append(&img);

    let sp = GtkBox::new(Orientation::Horizontal, 0);
    sp.set_hexpand(true);
    top.append(&sp);

    let sw = Switch::new();
    sw.add_css_class("v2-switch");
    if ember_active {
        sw.add_css_class("v2-switch-ember");
    }
    sw.set_active(initial);
    sw.set_valign(Align::Center);
    sw.connect_active_notify(move |s| on_toggle(s.is_active()));
    top.append(&sw);
    card.append(&top);

    let bottom = GtkBox::new(Orientation::Vertical, 2);
    bottom.set_valign(Align::End);
    bottom.set_vexpand(true);
    let tl = Label::new(Some(title));
    tl.add_css_class("v2-row-title");
    tl.set_halign(Align::Start);
    tl.set_xalign(0.0);
    tl.set_wrap(true);
    bottom.append(&tl);

    if !subtitle.is_empty() {
        let sl = Label::new(Some(subtitle));
        sl.add_css_class("v2-row-sub");
        sl.set_halign(Align::Start);
        sl.set_xalign(0.0);
        sl.set_wrap(true);
        bottom.append(&sl);
    }
    card.append(&bottom);
    (card, sw)
}

/// ColorOS 16/17 + Apple Liquid Glass G2 Superellipse (`n=4.2`) Optical Squircle Icon Badge:
/// deep two-stop luminous gradient + 45-degree diagonal glass refraction sheen + bright
/// specular perimeter catchlight + crisp centered white symbolic glyph.
pub fn squircle_badge(
    icon_name: &str,
    top_hex: &str,
    bottom_hex: &str,
    size: i32,
) -> Overlay {
    let (tr, tg, tb) = hex_to_rgb(top_hex);
    let (br, bg, bb) = hex_to_rgb(bottom_hex);

    let bg_area = DrawingArea::new();
    bg_area.set_content_width(size);
    bg_area.set_content_height(size);
    bg_area.set_valign(Align::Center);
    bg_area.set_halign(Align::Center);
    bg_area.set_draw_func(move |_, cr, w, h| {
        let wf = w as f64;
        let hf = h as f64;
        let cx = wf * 0.5;
        let cy = hf * 0.5;
        let rx = wf * 0.475;
        let ry = hf * 0.475;

        // Deep ColorOS 17 luminous two-stop gradient inside true G2 superellipse
        cairo_superellipse(cr, cx, cy, rx, ry, 4.2);
        let grad = cairo::LinearGradient::new(0.0, 0.0, wf * 0.4, hf);
        grad.add_color_stop_rgba(0.0, tr as f64 / 255.0, tg as f64 / 255.0, tb as f64 / 255.0, 1.0);
        grad.add_color_stop_rgba(1.0, br as f64 / 255.0, bg as f64 / 255.0, bb as f64 / 255.0, 1.0);
        let _ = cr.set_source(&grad);
        let _ = cr.fill_preserve();

        // Apple Liquid Glass 45-degree diagonal top-left specular refraction sheen
        let sheen = cairo::LinearGradient::new(0.0, 0.0, wf * 0.72, hf * 0.72);
        sheen.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.40);
        sheen.add_color_stop_rgba(0.45, 1.0, 1.0, 1.0, 0.08);
        sheen.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.0);
        let _ = cr.set_source(&sheen);
        let _ = cr.fill_preserve();

        // Directional optical glass outer rim (brighter top-left, softer bottom-right)
        let rim = cairo::LinearGradient::new(0.0, 0.0, wf, hf);
        rim.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.56);
        rim.add_color_stop_rgba(0.55, 1.0, 1.0, 1.0, 0.14);
        rim.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.24);
        let _ = cr.set_source(&rim);
        cr.set_line_width(1.05);
        let _ = cr.stroke();
    });

    let icon = Image::from_icon_name(icon_name);
    icon.set_pixel_size((size as f64 * 0.54).round() as i32);
    icon.set_halign(Align::Center);
    icon.set_valign(Align::Center);
    icon.add_css_class("v2-badge-icon");

    let overlay = Overlay::new();
    overlay.set_child(Some(&bg_area));
    overlay.add_overlay(&icon);
    overlay.set_valign(Align::Center);
    overlay.set_halign(Align::Center);
    overlay
}

/// Material 3 Expressive flat pastel tonal icon container (`primaryContainer`,
/// `secondaryContainer`, or `tertiaryContainer` + contrasting `on*Container` glyph).
pub fn tonal_icon_badge(icon_name: &str, role_idx: usize, size: i32) -> CenterBox {
    let slot = CenterBox::new();
    let (bg_cls, fg_cls) = match role_idx % 3 {
        0 => ("v2-exp-icon-p", "v2-exp-icon-glyph-p"),
        1 => ("v2-exp-icon-t", "v2-exp-icon-glyph-t"),
        _ => ("v2-exp-icon-s", "v2-exp-icon-glyph-s"),
    };
    slot.add_css_class(bg_cls);
    slot.set_size_request(size, size);
    slot.set_hexpand(false);
    slot.set_vexpand(false);
    slot.set_halign(Align::Center);
    slot.set_valign(Align::Center);

    let icon = Image::from_icon_name(icon_name);
    icon.set_pixel_size((size as f64 * 0.56).round() as i32);
    icon.set_halign(Align::Center);
    icon.set_valign(Align::Center);
    icon.add_css_class(fg_cls);
    slot.set_center_widget(Some(&icon));
    slot
}

fn tonal_role_for_hex(hex: &str) -> usize {
    let sum: usize = hex.bytes().map(|b| b as usize).sum();
    sum % 3
}

/// Pack-aware row leading icon: renders bare monochrome icon under `BlazeKinetic`,
/// luminous Liquid Glass G2 squircle gem under `SolarGlass`, and flat pastel HCT
/// tonal icon chip under `LivingExpressive`.
pub fn pack_row_icon(ic: RowIcon<'_>, size: i32) -> Widget {
    match active_design_language() {
        BlazeDesignLanguage::SolarGlass => {
            squircle_badge(ic.icon_name, ic.top_hex, ic.bottom_hex, size + 2).upcast()
        }
        BlazeDesignLanguage::LivingExpressive => {
            tonal_icon_badge(ic.icon_name, tonal_role_for_hex(ic.top_hex), size + 6).upcast()
        }
        BlazeDesignLanguage::BlazeKinetic => bare_row_icon(ic.icon_name, size).upcast(),
    }
}

/// Pack-aware centered mode tile icon (Performance, Power, Shell, SolarWallpaper):
/// renders recessed matte monochrome well under `BlazeKinetic`, luminous G2
/// Liquid Glass squircle gem under `SolarGlass`, and plump pastel HCT tonal chip
/// under `LivingExpressive`.
pub fn pack_mode_tile_icon(
    icon_name: &str,
    top_hex: &str,
    bottom_hex: &str,
    size: i32,
) -> Widget {
    match active_design_language() {
        BlazeDesignLanguage::SolarGlass => {
            squircle_badge(icon_name, top_hex, bottom_hex, size).upcast()
        }
        BlazeDesignLanguage::LivingExpressive => {
            tonal_icon_badge(icon_name, tonal_role_for_hex(top_hex), size + 4).upcast()
        }
        BlazeDesignLanguage::BlazeKinetic => monochrome_icon_well(icon_name, size).upcast(),
    }
}

// ==============================================================================
// 2. OriginOS 6 / ColorOS 17 Hollow Circular Radio Ring & Corner Checkmark
// ==============================================================================

pub fn hollow_radio_ring(
    active: Rc<Cell<bool>>,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
    is_light: Rc<Cell<bool>>,
) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(20);
    area.set_content_height(20);
    area.set_valign(Align::Center);
    area.set_halign(Align::Center);
    let pack = active_design_language();
    area.set_draw_func(move |_, cr, w, h| {
        let cx = w as f64 * 0.5;
        let cy = h as f64 * 0.5;
        let light = is_light.get();
        if active.get() {
            match pack {
                BlazeDesignLanguage::SolarGlass => {
                    let (ar, ag, ab) = accent_rgb.get();
                    let (arf, agf, abf) = (ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0);
                    // Soft luminous optical aura behind selected glass ring
                    cr.set_source_rgba(arf, agf, abf, if light { 0.16 } else { 0.24 });
                    cr.arc(cx, cy, 9.5, 0.0, 2.0 * PI);
                    let _ = cr.fill();
                    cr.set_source_rgba(arf, agf, abf, 0.98);
                    cr.set_line_width(4.8);
                    cr.arc(cx, cy, 6.7, 0.0, 2.0 * PI);
                    let _ = cr.stroke();
                }
                BlazeDesignLanguage::LivingExpressive => {
                    let raw = active_raw_accent_hex();
                    let seed = if raw.is_empty() {
                        let (ar, ag, ab) = accent_rgb.get();
                        format!("#{:02x}{:02x}{:02x}", ar, ag, ab)
                    } else {
                        raw
                    };
                    let pal =
                        resolve_expressive_palette(&seed, light, active_expressive_scheme());
                    let (ar, ag, ab) = pal.primary_rgb;
                    let (arf, agf, abf) = (ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0);
                    // Material 3 Expressive crisp outer ring + bold centered solid dot in active HCT primary
                    cr.set_source_rgba(arf, agf, abf, 0.98);
                    cr.set_line_width(2.2);
                    cr.arc(cx, cy, 8.2, 0.0, 2.0 * PI);
                    let _ = cr.stroke();
                    cr.arc(cx, cy, 4.8, 0.0, 2.0 * PI);
                    let _ = cr.fill();
                }
                BlazeDesignLanguage::BlazeKinetic => {
                    // Nothing OS 5.0 stark monochrome thick hollow donut ring (`nos5_bb_notif_settings.jpg`)
                    if light {
                        cr.set_source_rgba(0.10, 0.10, 0.10, 0.96);
                    } else {
                        cr.set_source_rgba(0.96, 0.96, 0.96, 0.96);
                    }
                    cr.set_line_width(5.2);
                    cr.arc(cx, cy, 6.7, 0.0, 2.0 * PI);
                    let _ = cr.stroke();
                }
            }
        } else {
            if light {
                cr.set_source_rgba(0.0, 0.0, 0.0, 0.26);
            } else {
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.30);
            }
            cr.set_line_width(1.6);
            cr.arc(cx, cy, 8.0, 0.0, 2.0 * PI);
            let _ = cr.stroke();
        }
    });
    area
}

/// OriginOS 6 corner checkmark badge (`Font style` reference): tiny rounded square
/// accent tile with crisp white check stroke tucked into bottom-right of active cards.
pub fn corner_check_badge(
    active: Rc<Cell<bool>>,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(20);
    area.set_content_height(20);
    area.set_halign(Align::End);
    area.set_valign(Align::End);
    area.set_margin_end(6);
    area.set_margin_bottom(6);
    area.set_draw_func(move |_, cr, w, h| {
        if !active.get() {
            return;
        }
        let wf = w as f64;
        let hf = h as f64;
        let ((r, g, b), (fr, fg, fb)) =
            if active_design_language() == BlazeDesignLanguage::LivingExpressive {
                let raw = active_raw_accent_hex();
                let seed = if raw.is_empty() {
                    let (ar, ag, ab) = accent_rgb.get();
                    format!("#{:02x}{:02x}{:02x}", ar, ag, ab)
                } else {
                    raw
                };
                let pal = resolve_expressive_palette(
                    &seed,
                    active_is_light(),
                    active_expressive_scheme(),
                );
                (pal.primary_rgb, hex_to_rgb(&pal.on_primary))
            } else {
                let rgb = accent_rgb.get();
                let hex = format!("#{:02x}{:02x}{:02x}", rgb.0, rgb.1, rgb.2);
                (rgb, hex_to_rgb(accent_fg_for_hex(&hex)))
            };
        cairo_rounded_rect(cr, 1.0, 1.0, wf - 2.0, hf - 2.0, 6.0);
        cr.set_source_rgba(r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, 1.0);
        let _ = cr.fill();

        cr.set_source_rgba(fr as f64 / 255.0, fg as f64 / 255.0, fb as f64 / 255.0, 0.98);
        cr.set_line_width(2.0);
        cr.set_line_cap(cairo::LineCap::Round);
        cr.set_line_join(cairo::LineJoin::Round);
        cr.move_to(wf * 0.27, hf * 0.53);
        cr.line_to(wf * 0.44, hf * 0.69);
        cr.line_to(wf * 0.74, hf * 0.34);
        let _ = cr.stroke();
    });
    area
}

// ==============================================================================
// 3. Borderless Inset-Grouped Card Container + Section Label
// ==============================================================================

pub fn section_label(text: &str) -> Label {
    let lbl = Label::new(Some(text));
    lbl.add_css_class("v2-section-title");
    lbl.set_halign(Align::Start);
    lbl
}

pub struct GroupedCard {
    root: GtkBox,
    count: usize,
    prev_had_icon: bool,
    segmented: bool,
}

impl GroupedCard {
    pub fn new() -> Self {
        let segmented = active_design_language() == BlazeDesignLanguage::LivingExpressive;
        let root = GtkBox::new(Orientation::Vertical, if segmented { 3 } else { 0 });
        root.add_css_class("v2-card");
        Self {
            root,
            count: 0,
            prev_had_icon: false,
            segmented,
        }
    }

    pub fn add_row(&mut self, row: &impl IsA<Widget>, has_leading_icon: bool) {
        if self.segmented {
            row.add_css_class("v2-exp-row");
        } else if self.count > 0 {
            let sep = GtkBox::new(Orientation::Horizontal, 0);
            sep.add_css_class(if self.prev_had_icon && has_leading_icon {
                "v2-hairline-inset"
            } else {
                "v2-hairline"
            });
            self.root.append(&sep);
        }
        self.root.append(row);
        self.count += 1;
        self.prev_had_icon = has_leading_icon;
    }

    pub fn widget(&self) -> &GtkBox {
        &self.root
    }

    pub fn into_widget(self) -> GtkBox {
        self.root
    }
}

/// Optional leading badge descriptor for rows.
#[derive(Clone, Copy)]
pub struct RowIcon<'a> {
    pub icon_name: &'a str,
    pub top_hex: &'a str,
    pub bottom_hex: &'a str,
}

fn build_row_text_col(title: &str, subtitle: Option<&str>) -> GtkBox {
    let col = GtkBox::new(Orientation::Vertical, 2);
    col.set_hexpand(true);
    col.set_valign(Align::Center);

    let t_lbl = Label::new(Some(title));
    t_lbl.add_css_class("v2-row-title");
    t_lbl.set_halign(Align::Start);
    t_lbl.set_wrap(true);
    t_lbl.set_xalign(0.0);
    col.append(&t_lbl);

    if let Some(sub) = subtitle {
        if !sub.is_empty() {
            let s_lbl = Label::new(Some(sub));
            s_lbl.add_css_class("v2-row-sub");
            s_lbl.set_halign(Align::Start);
            s_lbl.set_wrap(true);
            s_lbl.set_xalign(0.0);
            col.append(&s_lbl);
        }
    }
    col
}

// ==============================================================================
// 4. Standardized ColorOS 16/17 + OriginOS 5/6 Rows
// ==============================================================================

pub fn row_switch(
    icon: Option<RowIcon<'_>>,
    title: &str,
    subtitle: Option<&str>,
    initial: bool,
    on_toggle: impl Fn(bool) + 'static,
) -> (GtkBox, Switch) {
    let row = GtkBox::new(Orientation::Horizontal, 14);
    row.add_css_class("v2-row");

    if let Some(ic) = icon {
        row.append(&pack_row_icon(ic, 26));
    }
    row.append(&build_row_text_col(title, subtitle));

    let sw = Switch::new();
    sw.add_css_class("v2-switch");
    sw.set_active(initial);
    sw.set_valign(Align::Center);
    sw.connect_active_notify(move |s| on_toggle(s.is_active()));
    row.append(&sw);
    (row, sw)
}

/// Borderless Value Picker Row — replaces raw `GtkDropDown` everywhere!
/// Displays `Title` on the left and quiet `Current Value ›` on the right.
/// Clicking opens a frosted G2 floating `Popover` with OriginOS 6 hollow-ring radio rows.
pub fn row_picker(
    icon: Option<RowIcon<'_>>,
    title: &str,
    subtitle: Option<&str>,
    options: Vec<String>,
    initial_idx: usize,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
    is_light: Rc<Cell<bool>>,
    on_select: impl Fn(usize, &str) + 'static,
) -> (Button, Label, Rc<Cell<usize>>) {
    let selected = Rc::new(Cell::new(initial_idx.min(options.len().saturating_sub(1))));
    let opts = Rc::new(options);

    let btn = Button::new();
    btn.add_css_class("v2-row-btn");

    let inner = GtkBox::new(Orientation::Horizontal, 12);
    if let Some(ic) = icon {
        inner.append(&pack_row_icon(ic, 26));
    }
    inner.append(&build_row_text_col(title, subtitle));

    let val_lbl = Label::new(Some(
        opts.get(selected.get()).map(|s| s.as_str()).unwrap_or("—"),
    ));
    val_lbl.add_css_class("v2-row-val");
    val_lbl.set_valign(Align::Center);
    val_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    val_lbl.set_max_width_chars(26);
    inner.append(&val_lbl);

    let chev = Image::from_icon_name("go-next-symbolic");
    chev.set_pixel_size(14);
    chev.add_css_class("v2-chevron");
    chev.set_valign(Align::Center);
    inner.append(&chev);

    btn.set_child(Some(&inner));

    // Floating frosted popover attached to the picker row
    let popover = Popover::new();
    popover.add_css_class("v2-popover");
    popover.set_has_arrow(false);
    popover.set_autohide(true);
    popover.set_position(PositionType::Bottom);
    popover.set_parent(&btn);

    let list_box = GtkBox::new(Orientation::Vertical, 2);
    let scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .propagate_natural_height(true)
        .max_content_height(320)
        .min_content_width(240)
        .child(&list_box)
        .build();
    popover.set_child(Some(&scroll));

    let on_select_rc: Rc<dyn Fn(usize, &str)> = Rc::new(on_select);
    let ring_states: Rc<RefCell<Vec<(glib::WeakRef<Button>, Rc<Cell<bool>>, glib::WeakRef<DrawingArea>)>>> =
        Rc::new(RefCell::new(Vec::new()));

    for (idx, opt_label) in opts.iter().enumerate() {
        let item_btn = Button::new();
        item_btn.add_css_class("v2-pop-item");
        let is_sel = Rc::new(Cell::new(idx == selected.get()));
        if is_sel.get() {
            item_btn.add_css_class("v2-pop-selected");
        }

        let row_h = GtkBox::new(Orientation::Horizontal, 12);
        let lbl = Label::new(Some(opt_label));
        lbl.add_css_class("v2-row-title");
        lbl.set_halign(Align::Start);
        lbl.set_hexpand(true);
        lbl.set_xalign(0.0);
        row_h.append(&lbl);

        let ring = hollow_radio_ring(is_sel.clone(), accent_rgb.clone(), is_light.clone());
        row_h.append(&ring);
        item_btn.set_child(Some(&row_h));

        ring_states
            .borrow_mut()
            .push((item_btn.downgrade(), is_sel, ring.downgrade()));

        let sel_c = selected.clone();
        let val_w = val_lbl.downgrade();
        let opts_c = opts.clone();
        let pop_w = popover.downgrade();
        let rings_c = ring_states.clone();
        let cb = on_select_rc.clone();
        item_btn.connect_clicked(move |_| {
            sel_c.set(idx);
            if let Some(txt) = opts_c.get(idx) {
                if let Some(val_c) = val_w.upgrade() {
                    val_c.set_text(txt);
                }
                for (i, (bw, st, daw)) in rings_c.borrow().iter().enumerate() {
                    let active = i == idx;
                    st.set(active);
                    if let Some(b) = bw.upgrade() {
                        if active {
                            b.add_css_class("v2-pop-selected");
                        } else {
                            b.remove_css_class("v2-pop-selected");
                        }
                    }
                    if let Some(da) = daw.upgrade() {
                        da.queue_draw();
                    }
                }
                if let Some(p) = pop_w.upgrade() {
                    p.popdown();
                }
                cb(idx, txt);
            }
        });
        list_box.append(&item_btn);
    }

    let pop_w = popover.downgrade();
    let rings_c = ring_states.clone();
    btn.connect_clicked(move |_| {
        for (_, _, daw) in rings_c.borrow().iter() {
            if let Some(da) = daw.upgrade() {
                da.queue_draw();
            }
        }
        if let Some(p) = pop_w.upgrade() {
            p.popup();
        }
    });

    // Cleanly unparent popover and drop WeakRef vec when row button is destroyed
    let pop_destroy_w = popover.downgrade();
    let rings_clear = ring_states;
    btn.connect_destroy(move |_| {
        if let Some(p) = pop_destroy_w.upgrade() {
            p.unparent();
        }
        rings_clear.borrow_mut().clear();
    });

    (btn, val_lbl, selected)
}

/// ColorOS 17 inline floating segmented pill row (ideal for 2..=4 choices).
pub fn row_segmented(
    icon: Option<RowIcon<'_>>,
    title: &str,
    subtitle: Option<&str>,
    options: &[&str],
    initial_idx: usize,
    on_select: impl Fn(usize) + 'static,
) -> (GtkBox, Vec<Button>) {
    let row = GtkBox::new(Orientation::Horizontal, 14);
    row.add_css_class("v2-row");

    if let Some(ic) = icon {
        row.append(&pack_row_icon(ic, 26));
    }
    row.append(&build_row_text_col(title, subtitle));

    let (track, btns) = segmented_pill(options, initial_idx, on_select);
    track.set_valign(Align::Center);
    row.append(&track);
    (row, btns)
}

pub fn segmented_pill(
    options: &[&str],
    initial_idx: usize,
    on_select: impl Fn(usize) + 'static,
) -> (GtkBox, Vec<Button>) {
    let track = GtkBox::new(Orientation::Horizontal, 2);
    track.add_css_class("v2-seg-track");
    let cb: Rc<dyn Fn(usize)> = Rc::new(on_select);
    let mut strong_btns: Vec<Button> = Vec::new();
    let weak_btns: Rc<RefCell<Vec<glib::WeakRef<Button>>>> = Rc::new(RefCell::new(Vec::new()));

    for (idx, label) in options.iter().enumerate() {
        let b = Button::with_label(label);
        b.add_css_class("v2-seg-btn");
        if idx == initial_idx {
            b.add_css_class("v2-seg-active");
        }
        weak_btns.borrow_mut().push(b.downgrade());
        strong_btns.push(b.clone());
        track.append(&b);
    }

    for (idx, b) in strong_btns.iter().enumerate() {
        let all = weak_btns.clone();
        let cb_c = cb.clone();
        b.connect_clicked(move |_| {
            for (i, other_w) in all.borrow().iter().enumerate() {
                if let Some(other) = other_w.upgrade() {
                    if i == idx {
                        other.add_css_class("v2-seg-active");
                    } else {
                        other.remove_css_class("v2-seg-active");
                    }
                }
            }
            cb_c(idx);
        });
    }

    (track, strong_btns)
}

/// OriginOS 6 thin-track hollow-ring slider row with live tabular readout pill.
pub fn row_slider(
    icon: Option<RowIcon<'_>>,
    title: &str,
    subtitle: Option<&str>,
    min: f64,
    max: f64,
    step: f64,
    initial: f64,
    fmt_val: impl Fn(f64) -> String + 'static,
    on_change: impl Fn(f64) + 'static,
) -> (GtkBox, Scale, Label) {
    let outer = GtkBox::new(Orientation::Vertical, 6);
    outer.add_css_class("v2-row");

    let top = GtkBox::new(Orientation::Horizontal, 12);
    if let Some(ic) = icon {
        top.append(&pack_row_icon(ic, 26));
    }
    top.append(&build_row_text_col(title, subtitle));

    let val_lbl = Label::new(Some(&fmt_val(initial)));
    val_lbl.add_css_class("v2-chip-accent");
    val_lbl.add_css_class("v2-tabular");
    val_lbl.set_valign(Align::Center);
    top.append(&val_lbl);
    outer.append(&top);

    let adj = Adjustment::new(initial.clamp(min, max), min, max, step, step * 2.0, 0.0);
    let scale = Scale::new(Orientation::Horizontal, Some(&adj));
    scale.add_css_class("v2-scale");
    scale.set_draw_value(false);
    scale.set_hexpand(true);
    let val_c = val_lbl.clone();
    scale.connect_value_changed(move |sc| {
        let v = sc.value();
        val_c.set_text(&fmt_val(v));
        on_change(v);
    });
    outer.append(&scale);

    (outer, scale, val_lbl)
}

pub fn row_action(
    icon: Option<RowIcon<'_>>,
    title: &str,
    subtitle: Option<&str>,
    button_label: &str,
    primary: bool,
    on_click: impl Fn(&Button) + 'static,
) -> (GtkBox, Button) {
    let row = GtkBox::new(Orientation::Horizontal, 14);
    row.add_css_class("v2-row");
    if let Some(ic) = icon {
        row.append(&pack_row_icon(ic, 26));
    }
    row.append(&build_row_text_col(title, subtitle));

    let btn = Button::with_label(button_label);
    btn.add_css_class(if primary {
        "v2-pill-primary"
    } else {
        "v2-pill-btn"
    });
    btn.set_valign(Align::Center);
    btn.connect_clicked(on_click);
    row.append(&btn);
    (row, btn)
}

pub fn row_nav(
    icon: Option<RowIcon<'_>>,
    title: &str,
    subtitle: Option<&str>,
    trailing_val: Option<&str>,
    on_click: impl Fn() + 'static,
) -> Button {
    let btn = Button::new();
    btn.add_css_class("v2-row-btn");

    let inner = GtkBox::new(Orientation::Horizontal, 12);
    if let Some(ic) = icon {
        inner.append(&pack_row_icon(ic, 26));
    }
    inner.append(&build_row_text_col(title, subtitle));

    if let Some(v) = trailing_val {
        let lbl = Label::new(Some(v));
        lbl.add_css_class("v2-row-val");
        lbl.set_valign(Align::Center);
        inner.append(&lbl);
    }

    let chev = Image::from_icon_name("go-next-symbolic");
    chev.set_pixel_size(14);
    chev.add_css_class("v2-chevron");
    chev.set_valign(Align::Center);
    inner.append(&chev);

    btn.set_child(Some(&inner));
    btn.connect_clicked(move |_| on_click());
    btn
}

pub fn row_kv(key: &str, value: &str) -> (GtkBox, Label) {
    let row = GtkBox::new(Orientation::Horizontal, 14);
    row.add_css_class("v2-row");

    let k = Label::new(Some(key));
    k.add_css_class("v2-row-title");
    k.set_halign(Align::Start);
    k.set_hexpand(true);
    row.append(&k);

    let v = Label::new(Some(value));
    v.add_css_class("v2-row-val");
    v.add_css_class("v2-tabular");
    v.set_halign(Align::End);
    v.set_selectable(true);
    v.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    v.set_max_width_chars(38);
    row.append(&v);

    (row, v)
}

pub fn row_text_input(
    title: &str,
    subtitle: Option<&str>,
    initial: &str,
    placeholder: &str,
    submit_label: &str,
    on_submit: impl Fn(String) + 'static,
) -> (GtkBox, Entry) {
    let row = GtkBox::new(Orientation::Horizontal, 12);
    row.add_css_class("v2-row");
    row.append(&build_row_text_col(title, subtitle));

    let entry = Entry::new();
    entry.add_css_class("v2-input");
    entry.set_text(initial);
    entry.set_placeholder_text(Some(placeholder));
    entry.set_width_chars(18);
    entry.set_valign(Align::Center);
    row.append(&entry);

    let btn = Button::with_label(submit_label);
    btn.add_css_class("v2-pill-accent");
    btn.set_valign(Align::Center);
    let cb: Rc<dyn Fn(String)> = Rc::new(on_submit);
    {
        let e = entry.clone();
        let cb_c = cb.clone();
        btn.connect_clicked(move |_| cb_c(e.text().to_string()));
    }
    {
        let cb_c = cb.clone();
        entry.connect_activate(move |e| cb_c(e.text().to_string()));
    }
    row.append(&btn);

    (row, entry)
}

// ==============================================================================
// 5. ColorOS 17 Pointer-Following Radial Ambient Edge Glow Wrapper
// ==============================================================================

pub fn wrap_hover_glow(
    child: &impl IsA<Widget>,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
    reduced_motion: Rc<Cell<bool>>,
    corner_radius: f64,
) -> Overlay {
    let pos: Rc<Cell<Option<(f64, f64)>>> = Rc::new(Cell::new(None));
    let glow = DrawingArea::new();
    glow.set_can_target(false);
    glow.set_hexpand(true);
    glow.set_vexpand(true);

    let pos_d = pos.clone();
    let rgb_d = accent_rgb.clone();
    let rm_d = reduced_motion.clone();
    glow.set_draw_func(move |_, cr, w, h| {
        if rm_d.get() {
            return;
        }
        let Some((px, py)) = pos_d.get() else { return };
        let (r, g, b) = rgb_d.get();
        let wf = w as f64;
        let hf = h as f64;
        cairo_rounded_rect(cr, 0.5, 0.5, wf - 1.0, hf - 1.0, corner_radius);
        cr.clip();

        let rad = cairo::RadialGradient::new(px, py, 6.0, px, py, 210.0);
        rad.add_color_stop_rgba(0.0, r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, 0.14);
        rad.add_color_stop_rgba(1.0, r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, 0.0);
        let _ = cr.set_source(&rad);
        let _ = cr.paint();

        cairo_rounded_rect(cr, 0.75, 0.75, wf - 1.5, hf - 1.5, corner_radius);
        let edge = cairo::RadialGradient::new(px, py, 4.0, px, py, 160.0);
        edge.add_color_stop_rgba(0.0, r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, 0.48);
        edge.add_color_stop_rgba(1.0, r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, 0.0);
        let _ = cr.set_source(&edge);
        cr.set_line_width(1.25);
        let _ = cr.stroke();
    });

    let overlay = Overlay::new();
    overlay.set_child(Some(child));
    overlay.add_overlay(&glow);

    let motion = EventControllerMotion::new();
    let pos_m = pos.clone();
    let glow_m = glow.downgrade();
    let rm_m = reduced_motion.clone();
    motion.connect_motion(move |_, x, y| {
        if rm_m.get() {
            return;
        }
        pos_m.set(Some((x, y)));
        if let Some(g) = glow_m.upgrade() {
            g.queue_draw();
        }
    });
    let pos_l = pos;
    let glow_l = glow.downgrade();
    motion.connect_leave(move |_| {
        pos_l.set(None);
        if let Some(g) = glow_l.upgrade() {
            g.queue_draw();
        }
    });
    overlay.add_controller(motion);
    overlay
}

// ==============================================================================
// 6. Signature Visual Hero Widgets (ColorOS 16/17 + OriginOS 5/6 Artwork)
// ==============================================================================

/// ColorOS 16/17 `About device` luminous gradient hero artwork banner
/// (inspired directly by ColorOS 16/17 About screen: glowing solar horizon orb +
/// crisp centered Blaze SolarEvolution display typography + glass status pill).
#[allow(dead_code)]
pub fn about_hero_banner(
    os_version: String,
    base_label: String,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
) -> Overlay {
    let art = DrawingArea::new();
    art.set_content_height(196);
    art.set_hexpand(true);
    art.set_draw_func(move |_, cr, w, h| {
        let wf = w as f64;
        let hf = h as f64;
        let (ar, ag, ab) = accent_rgb.get();
        let (arf, agf, abf) = (ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0);

        cairo_rounded_rect(cr, 0.0, 0.0, wf, hf, 24.0);
        cr.clip();

        // Deep cosmos base gradient
        let bg = cairo::LinearGradient::new(0.0, 0.0, wf, hf);
        bg.add_color_stop_rgb(0.0, 0.07, 0.06, 0.11);
        bg.add_color_stop_rgb(0.5, 0.13, 0.08, 0.12);
        bg.add_color_stop_rgb(1.0, 0.06, 0.09, 0.16);
        let _ = cr.set_source(&bg);
        let _ = cr.paint();

        // Upper-right solar flare orb (warm amber-coral like ColorOS 16/17 hero)
        let sun = cairo::RadialGradient::new(wf * 0.72, hf * 0.22, 12.0, wf * 0.68, hf * 0.25, wf * 0.52);
        sun.add_color_stop_rgba(0.0, 1.0, 0.80, 0.36, 0.92);
        sun.add_color_stop_rgba(0.35, 0.94, 0.42, 0.20, 0.72);
        sun.add_color_stop_rgba(0.75, 0.45, 0.14, 0.32, 0.25);
        sun.add_color_stop_rgba(1.0, 0.0, 0.0, 0.0, 0.0);
        let _ = cr.set_source(&sun);
        let _ = cr.paint();

        // Lower-left luminous eclipse sphere using active accent tint
        let orb = cairo::RadialGradient::new(wf * 0.32, hf * 1.12, 18.0, wf * 0.38, hf * 1.15, wf * 0.48);
        orb.add_color_stop_rgba(0.0, arf, agf, abf, 0.85);
        orb.add_color_stop_rgba(0.45, 0.48, 0.30, 0.88, 0.65);
        orb.add_color_stop_rgba(0.78, 0.18, 0.10, 0.32, 0.20);
        orb.add_color_stop_rgba(1.0, 0.0, 0.0, 0.0, 0.0);
        let _ = cr.set_source(&orb);
        let _ = cr.paint();

        // Smooth refractive glass horizon arc across bottom
        cr.arc(wf * 0.5, hf * 1.92, hf * 1.38, PI * 1.15, PI * 1.85);
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.22);
        cr.set_line_width(1.6);
        let _ = cr.stroke();

        // Top specular rim
        cairo_rounded_rect(cr, 0.75, 0.75, wf - 1.5, hf - 1.5, 23.5);
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.16);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
    });

    let overlay = Overlay::new();
    overlay.set_child(Some(&art));

    let content = GtkBox::new(Orientation::Vertical, 6);
    content.set_halign(Align::Center);
    content.set_valign(Align::Center);

    let brand = Label::new(Some("Blaze SolarEvolution"));
    brand.add_css_class("v2-hero-brand");
    content.append(&brand);

    let ver = Label::new(Some(&os_version));
    ver.add_css_class("v2-hero-ver");
    content.append(&ver);

    let pill_text = if base_label.to_ascii_lowercase().contains("blaze")
        || base_label.trim().is_empty()
    {
        "Fedora 45 · Wayland / Niri".to_string()
    } else {
        format!("{} · Wayland / Niri", base_label)
    };
    let pill = Label::new(Some(&pill_text));
    pill.add_css_class("v2-hero-pill");
    pill.set_halign(Align::Center);
    content.append(&pill);

    overlay.add_overlay(&content);
    overlay
}

/// ColorOS 16/17 multi-segment rounded storage progress bar.
#[allow(dead_code)]
pub fn storage_bar_widget(
    used_ratio: f64,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
    is_light: Rc<Cell<bool>>,
) -> DrawingArea {
    let ratio = used_ratio.clamp(0.0, 1.0);
    let area = DrawingArea::new();
    area.set_content_height(12);
    area.set_hexpand(true);
    area.set_draw_func(move |_, cr, w, h| {
        let wf = w as f64;
        let hf = h as f64;
        let r = hf * 0.5;
        cairo_rounded_rect(cr, 0.0, 0.0, wf, hf, r);
        if is_light.get() {
            cr.set_source_rgba(0.10, 0.14, 0.22, 0.085);
        } else {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.10);
        }
        let _ = cr.fill();

        if ratio > 0.005 {
            cairo_rounded_rect(cr, 0.0, 0.0, wf, hf, r);
            cr.clip();

            let (ar, ag, ab) = accent_rgb.get();
            let used_w = (wf * ratio).max(hf);
            // Segmented ColorOS 16/17 aesthetic (System / Apps / Media / Cache proportions of used space)
            let segments: [(f64, (f64, f64, f64)); 4] = [
                (0.56, (ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0)),
                (0.20, (0.55, 0.36, 0.96)),
                (0.14, (0.96, 0.62, 0.14)),
                (0.10, (0.16, 0.78, 0.54)),
            ];
            let mut x = 0.0;
            for (i, (frac, (sr, sg, sb))) in segments.iter().enumerate() {
                let sw = (used_w * frac - if i < 3 { 2.0 } else { 0.0 }).max(2.0);
                cr.set_source_rgba(*sr, *sg, *sb, 0.95);
                cr.rectangle(x, 0.0, sw, hf);
                let _ = cr.fill();
                x += sw + 2.0;
            }
        }
    });
    area
}

/// ColorOS 17 thick chunky rounded green/accent battery bar (`c17_sp_battery_settings.png`).
#[allow(dead_code)]
pub fn battery_hero_bar(pct: f64, is_charging: bool, is_light: Rc<Cell<bool>>) -> DrawingArea {
    let ratio = (pct / 100.0).clamp(0.0, 1.0);
    let area = DrawingArea::new();
    area.set_content_height(30);
    area.set_hexpand(true);
    area.set_draw_func(move |_, cr, w, h| {
        let wf = w as f64;
        let hf = h as f64;
        let r = 11.0;

        cairo_rounded_rect(cr, 0.0, 0.0, wf, hf, r);
        if is_light.get() {
            cr.set_source_rgba(0.10, 0.14, 0.22, 0.10);
        } else {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.10);
        }
        let _ = cr.fill();

        if ratio > 0.01 {
            cairo_rounded_rect(cr, 0.0, 0.0, wf, hf, r);
            cr.clip();

            let fw = (wf * ratio).max(r * 1.4);
            let grad = cairo::LinearGradient::new(0.0, 0.0, fw, 0.0);
            if pct <= 15.0 && !is_charging {
                grad.add_color_stop_rgb(0.0, 0.92, 0.26, 0.26);
                grad.add_color_stop_rgb(1.0, 0.98, 0.45, 0.30);
            } else if pct <= 30.0 && !is_charging {
                grad.add_color_stop_rgb(0.0, 0.94, 0.62, 0.10);
                grad.add_color_stop_rgb(1.0, 0.98, 0.74, 0.20);
            } else {
                grad.add_color_stop_rgb(0.0, 0.10, 0.70, 0.26);
                grad.add_color_stop_rgb(1.0, 0.18, 0.84, 0.36);
            }
            let _ = cr.set_source(&grad);
            cairo_rounded_rect(cr, 0.0, 0.0, fw, hf, r);
            let _ = cr.fill();
        }
    });
    area
}

/// OriginOS 6 Health concentric metric rings (CPU Load / Memory / Storage).
#[allow(dead_code)]
pub fn concentric_rings_gauge(
    outer_ratio: f64,
    mid_ratio: f64,
    inner_ratio: f64,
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
        let (ar, ag, ab) = accent_rgb.get();
        let rings: [(f64, f64, (f64, f64, f64)); 3] = [
            (
                (w.min(h) as f64) * 0.41,
                outer_ratio.clamp(0.04, 1.0),
                (ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0),
            ),
            (
                (w.min(h) as f64) * 0.30,
                mid_ratio.clamp(0.04, 1.0),
                (0.96, 0.56, 0.16),
            ),
            (
                (w.min(h) as f64) * 0.19,
                inner_ratio.clamp(0.04, 1.0),
                (0.16, 0.78, 0.48),
            ),
        ];
        let stroke = ((w.min(h) as f64) * 0.082).clamp(6.0, 11.0);
        let track_alpha = if is_light.get() { 0.14 } else { 0.16 };

        cr.set_line_width(stroke);
        cr.set_line_cap(cairo::LineCap::Round);
        for (rad, ratio, (r, g, b)) in rings {
            cr.set_source_rgba(r, g, b, track_alpha);
            cr.arc(cx, cy, rad, 0.0, 2.0 * PI);
            let _ = cr.stroke();

            cr.set_source_rgba(r, g, b, 0.96);
            let start = -PI * 0.5;
            cr.arc(cx, cy, rad, start, start + 2.0 * PI * ratio);
            let _ = cr.stroke();
        }
    });
    area
}

/// ColorOS 17 Security Shield Hero Medallion (`c17_beebom_protection_settings.jpg`).
#[allow(dead_code)]
pub fn security_shield_hero(
    healthy: usize,
    total: usize,
    is_light: Rc<Cell<bool>>,
) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(112);
    area.set_content_height(112);
    area.set_halign(Align::Center);
    area.set_valign(Align::Center);
    let all_ok = total > 0 && healthy == total;
    area.set_draw_func(move |_, cr, w, h| {
        let cx = w as f64 * 0.5;
        let cy = h as f64 * 0.5;
        let (cr_g, cg_g, cb_g) = if all_ok {
            (0.09, 0.74, 0.49)
        } else {
            (0.96, 0.62, 0.12)
        };

        // Soft ambient radial halo
        let halo = cairo::RadialGradient::new(cx, cy, 10.0, cx, cy, 54.0);
        halo.add_color_stop_rgba(0.0, cr_g, cg_g, cb_g, if is_light.get() { 0.24 } else { 0.34 });
        halo.add_color_stop_rgba(1.0, cr_g, cg_g, cb_g, 0.0);
        let _ = cr.set_source(&halo);
        let _ = cr.paint();

        // Outer translucent disc
        cr.arc(cx, cy, 36.0, 0.0, 2.0 * PI);
        cr.set_source_rgba(cr_g, cg_g, cb_g, 0.18);
        let _ = cr.fill();

        // Shield silhouette
        cr.move_to(cx, cy - 22.0);
        cr.line_to(cx + 18.0, cy - 14.0);
        cr.line_to(cx + 16.0, cy + 4.0);
        cr.curve_to(cx + 14.0, cy + 16.0, cx + 4.0, cy + 22.0, cx, cy + 24.0);
        cr.curve_to(cx - 4.0, cy + 22.0, cx - 14.0, cy + 16.0, cx - 16.0, cy + 4.0);
        cr.line_to(cx - 18.0, cy - 14.0);
        cr.close_path();
        let sg = cairo::LinearGradient::new(cx, cy - 22.0, cx, cy + 24.0);
        sg.add_color_stop_rgb(0.0, (cr_g + 0.14).min(1.0), (cg_g + 0.14).min(1.0), (cb_g + 0.14).min(1.0));
        sg.add_color_stop_rgb(1.0, cr_g * 0.85, cg_g * 0.85, cb_g * 0.85);
        let _ = cr.set_source(&sg);
        let _ = cr.fill();

        // Crisp white checkmark inside shield
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.96);
        cr.set_line_width(3.0);
        cr.set_line_cap(cairo::LineCap::Round);
        cr.set_line_join(cairo::LineJoin::Round);
        cr.move_to(cx - 7.5, cy + 0.5);
        cr.line_to(cx - 1.5, cy + 6.5);
        cr.line_to(cx + 9.0, cy - 6.0);
        let _ = cr.stroke();
    });
    area
}

/// OriginOS 6 minimalist editorial vector banner (`o6_sp_everyday_3.jpg` / `o6_x300p_09.jpg`)
/// rendering a clean stylized desktop monitor + lock clock / motion motif directly on canvas.
pub fn motion_editorial_banner(
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
    is_light: Rc<Cell<bool>>,
) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_height(152);
    area.set_hexpand(true);
    area.set_draw_func(move |_, cr, w, h| {
        let cx = w as f64 * 0.5;
        let cy = h as f64 * 0.5;
        let (ar, ag, ab) = accent_rgb.get();
        let light = is_light.get();

        // Soft organic backdrop oval (OriginOS 6 Motion Prompts motif)
        cr.save().ok();
        cr.translate(cx, cy);
        cr.scale(1.65, 1.0);
        cr.arc(0.0, 0.0, 62.0, 0.0, 2.0 * PI);
        if light {
            cr.set_source_rgba(ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0, 0.10);
        } else {
            cr.set_source_rgba(ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0, 0.14);
        }
        let _ = cr.fill();
        cr.restore().ok();

        // Stylized minimalist desktop display bezel
        let mw = 152.0;
        let mh = 96.0;
        let mx = cx - mw * 0.5;
        let my = cy - mh * 0.5 - 6.0;
        cairo_rounded_rect(cr, mx, my, mw, mh, 14.0);
        if light {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.94);
        } else {
            cr.set_source_rgba(0.11, 0.13, 0.18, 0.96);
        }
        let _ = cr.fill_preserve();
        cr.set_source_rgba(
            if light { 0.45 } else { 0.72 },
            if light { 0.50 } else { 0.78 },
            if light { 0.60 } else { 0.88 },
            0.35,
        );
        cr.set_line_width(1.6);
        let _ = cr.stroke();

        // Frosted inner wallpaper horizon inside mini screen
        cairo_rounded_rect(cr, mx + 7.0, my + 7.0, mw - 14.0, mh - 14.0, 9.0);
        let wg = cairo::LinearGradient::new(mx, my, mx + mw, my + mh);
        wg.add_color_stop_rgba(0.0, ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0, 0.34);
        wg.add_color_stop_rgba(1.0, 0.46, 0.32, 0.92, 0.22);
        let _ = cr.set_source(&wg);
        let _ = cr.fill();

        // Lock clock typography bars + floating dynamic pill inside screen
        cairo_rounded_rect(cr, cx - 22.0, my + 16.0, 44.0, 8.0, 4.0);
        cr.set_source_rgba(1.0, 1.0, 1.0, if light { 0.90 } else { 0.82 });
        let _ = cr.fill();

        cairo_rounded_rect(cr, cx - 32.0, my + 34.0, 64.0, 22.0, 6.0);
        cr.set_source_rgba(1.0, 1.0, 1.0, if light { 0.72 } else { 0.20 });
        let _ = cr.fill();

        // Four subtle OriginOS motion cue dots at corners of screen
        for (dx, dy) in [(-56.0, -24.0), (56.0, -24.0), (-56.0, 16.0), (56.0, 16.0)] {
            cr.arc(cx + dx, cy + dy - 4.0, 3.0, 0.0, 2.0 * PI);
            cr.set_source_rgba(ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0, 0.75);
            let _ = cr.fill();
        }

        // Minimal stand neck & base
        cairo_rounded_rect(cr, cx - 18.0, my + mh + 5.0, 36.0, 5.0, 2.5);
        cr.set_source_rgba(
            if light { 0.40 } else { 0.75 },
            if light { 0.45 } else { 0.80 },
            if light { 0.55 } else { 0.90 },
            0.36,
        );
        let _ = cr.fill();
    });
    area
}

/// Visual mini-desktop preview tile for Theme Preset selection (4x2 gallery in Personalization).
/// Reads reactive `accent_rgb` so accent swatch changes repaint all 8 mini previews live.
pub fn theme_mini_preview(
    canvas_hex: &str,
    card_hex: &str,
    accent_rgb: Rc<Cell<(u8, u8, u8)>>,
    is_glass: bool,
    is_light: bool,
) -> DrawingArea {
    let (cr_c, cg_c, cb_c) = hex_to_rgb(canvas_hex);
    let (sr_c, sg_c, sb_c) = hex_to_rgb(card_hex);

    let area = DrawingArea::new();
    area.set_content_height(74);
    area.set_hexpand(true);
    area.set_draw_func(move |_, cr, w, h| {
        let wf = w as f64;
        let hf = h as f64;
        let (ar_c, ag_c, ab_c) = accent_rgb.get();
        cairo_rounded_rect(cr, 0.0, 0.0, wf, hf, 12.0);
        cr.clip();

        if is_glass {
            // Vivid blurred wallpaper backdrop behind frosted mini-window
            let bg = cairo::LinearGradient::new(0.0, 0.0, wf, hf);
            if is_light {
                bg.add_color_stop_rgb(0.0, 0.74, 0.86, 0.98);
                bg.add_color_stop_rgb(0.55, 0.88, 0.82, 0.96);
                bg.add_color_stop_rgb(1.0, 0.96, 0.86, 0.80);
            } else {
                bg.add_color_stop_rgb(0.0, 0.12, 0.24, 0.42);
                bg.add_color_stop_rgb(0.55, 0.26, 0.16, 0.42);
                bg.add_color_stop_rgb(1.0, 0.10, 0.26, 0.34);
            }
            let _ = cr.set_source(&bg);
            let _ = cr.paint();
        } else {
            cr.set_source_rgb(
                cr_c as f64 / 255.0,
                cg_c as f64 / 255.0,
                cb_c as f64 / 255.0,
            );
            let _ = cr.paint();
        }

        // Miniature split-pane Settings window inside preview
        let pad = 8.0;
        let wx = pad;
        let wy = pad;
        let ww = wf - pad * 2.0;
        let wh = hf - pad * 2.0;
        cairo_rounded_rect(cr, wx, wy, ww, wh, 8.0);
        let win_alpha = if is_glass { 0.68 } else { 1.0 };
        cr.set_source_rgba(
            sr_c as f64 / 255.0,
            sg_c as f64 / 255.0,
            sb_c as f64 / 255.0,
            win_alpha,
        );
        let _ = cr.fill_preserve();
        cr.set_source_rgba(
            if is_light { 0.0 } else { 1.0 },
            if is_light { 0.0 } else { 1.0 },
            if is_light { 0.0 } else { 1.0 },
            if is_glass { 0.22 } else { 0.08 },
        );
        cr.set_line_width(1.0);
        let _ = cr.stroke();

        // Mini left rail indicator + active accent pill
        let rail_w = ww * 0.28;
        cairo_rounded_rect(cr, wx + 5.0, wy + 8.0, rail_w - 6.0, 8.0, 4.0);
        cr.set_source_rgba(
            ar_c as f64 / 255.0,
            ag_c as f64 / 255.0,
            ab_c as f64 / 255.0,
            0.85,
        );
        let _ = cr.fill();

        for i in 1..3 {
            cairo_rounded_rect(
                cr,
                wx + 5.0,
                wy + 8.0 + (i as f64) * 12.0,
                rail_w - 10.0,
                6.0,
                3.0,
            );
            cr.set_source_rgba(
                if is_light { 0.1 } else { 1.0 },
                if is_light { 0.15 } else { 1.0 },
                if is_light { 0.22 } else { 1.0 },
                0.16,
            );
            let _ = cr.fill();
        }

        // Mini right-pane card + glowing pill switch
        let cx0 = wx + rail_w + 6.0;
        let cw = ww - rail_w - 12.0;
        cairo_rounded_rect(cr, cx0, wy + 8.0, cw, wh - 16.0, 6.0);
        cr.set_source_rgba(
            if is_light { 0.1 } else { 1.0 },
            if is_light { 0.15 } else { 1.0 },
            if is_light { 0.22 } else { 1.0 },
            if is_light { 0.06 } else { 0.08 },
        );
        let _ = cr.fill();

        // Mini accent switch on right
        cairo_rounded_rect(cr, cx0 + cw - 20.0, wy + 15.0, 14.0, 8.0, 4.0);
        cr.set_source_rgb(
            ar_c as f64 / 255.0,
            ag_c as f64 / 255.0,
            ab_c as f64 / 255.0,
        );
        let _ = cr.fill();
        cr.arc(cx0 + cw - 10.0, wy + 19.0, 2.8, 0.0, 2.0 * PI);
        cr.set_source_rgb(1.0, 1.0, 1.0);
        let _ = cr.fill();
    });
    area
}

/// Small helper to debounce async callbacks safely on the GTK main loop.
pub fn run_async<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    on_done: impl FnOnce(T) + 'static,
) {
    let (tx, rx) = async_channel::bounded::<T>(1);
    std::thread::spawn(move || {
        let _ = tx.send_blocking(work());
    });
    glib::spawn_future_local(async move {
        if let Ok(res) = rx.recv().await {
            on_done(res);
        }
    });
}
