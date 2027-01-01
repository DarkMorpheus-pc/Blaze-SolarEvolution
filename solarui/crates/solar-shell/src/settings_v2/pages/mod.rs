// ==============================================================================
// SolarUI Settings v2 — Pages Module & Shared Page Context
// ==============================================================================

pub mod appearance;
pub mod connectivity;
pub mod display_desktop;
pub mod shell_motion;
pub mod system;

use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Label, Orientation, ScrolledWindow};
use solar_common::i18n::UiLanguagePref;
use solar_common::{
    BlazeDesignLanguage, BlazeExpressiveScheme, BlazeGlassMaterial, BlazeTitleStyle,
    PerformanceProfile, SolarConfig,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::living_flow::{FluidCloud, FluidCloudTone};
use crate::settings_v2::dot_matrix::dot_matrix_wordmark;

/// Shared reactive context passed to every Settings v2 page.
/// Uses lightweight `Rc<Cell<_>>` + callback slots so theme, accent, language,
/// design language pack, three-voice title style, glass material, SystemUI reload,
/// and Legacy reduced-motion updates synchronize instantly without `Rc` cycles.
#[derive(Clone)]
pub struct PageCtx {
    pub fluid_cloud: FluidCloud,
    pub reduced_motion: Rc<Cell<bool>>,
    pub accent_rgb: Rc<Cell<(u8, u8, u8)>>,
    pub is_light: Rc<Cell<bool>>,
    pub design_language: BlazeDesignLanguage,
    pub title_style: Rc<Cell<BlazeTitleStyle>>,
    pub glass_material: Rc<Cell<BlazeGlassMaterial>>,
    pub expressive_scheme: Rc<Cell<BlazeExpressiveScheme>>,
    pub on_appearance_changed: Rc<dyn Fn(&SolarConfig)>,
    pub on_language_changed: Rc<dyn Fn(UiLanguagePref)>,
    pub on_title_style_changed: Rc<dyn Fn(BlazeTitleStyle)>,
    pub on_glass_material_changed: Rc<dyn Fn(BlazeGlassMaterial)>,
    pub on_expressive_scheme_changed: Rc<dyn Fn(BlazeExpressiveScheme)>,
    pub on_systemui_reload: Rc<dyn Fn(BlazeDesignLanguage)>,
    pub on_navigate: Rc<dyn Fn(&str)>,
    pub on_profile_changed: Rc<dyn Fn(PerformanceProfile)>,
    pub on_quick_mode_sync: Rc<RefCell<Option<Rc<dyn Fn(&SolarConfig)>>>>,
}

impl PageCtx {
    pub fn is_solar_glass(&self) -> bool {
        self.design_language == BlazeDesignLanguage::SolarGlass
    }

    pub fn is_living_expressive(&self) -> bool {
        self.design_language == BlazeDesignLanguage::LivingExpressive
    }

    /// Applies a `SolarConfig` appearance mutation everywhere:
    /// seeds stock pack defaults before `configured = true`,
    /// saves config, synchronizes Niri GPU Kawase blur + GTK/GSettings,
    /// and updates the Settings v2 window CSS, Cairo cells, and topbar mode pill.
    pub fn apply_appearance_live(&self, mutate: impl FnOnce(&mut SolarConfig)) {
        let mut cfg = SolarConfig::load();
        let migrated = crate::settings_v2::theme::effective_pack_appearance(
            &cfg.effective_appearance(),
        );
        cfg.set_appearance(migrated);
        mutate(&mut cfg);
        let calibrated = crate::settings_v2::theme::effective_pack_appearance(&cfg.appearance);
        cfg.set_appearance(calibrated);
        if let Err(e) = cfg.save() {
            tracing::warn!("Settings v2 failed to save appearance config: {}", e);
        }
        crate::appearance_sync::sync_system_appearance(&cfg);
        (self.on_appearance_changed)(&cfg);
    }

    pub fn toast(&self, message: &str, tone: FluidCloudTone) {
        self.fluid_cloud.widget().set_visible(true);
        self.fluid_cloud.pulse(message, tone, false);
    }
}

/// Builds a calm, borderless, generously spaced page scroll canvas.
/// Renders the page display header in Nothing OS 5.0's three-voice typography:
/// - `EditorialSerif` (default): architectural light Serif (`Noto Serif`, 31px, 400)
/// - `DotMatrix`: pure-Rust Cairo 5x7 circular LED dot-matrix with Blaze Ember trailing dot
/// - `CleanSans`: calm Swiss grotesk sans-serif
pub fn page_canvas(ctx: &PageCtx, title: &str, subtitle: &str) -> (ScrolledWindow, GtkBox) {
    let scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .hexpand(true)
        .vexpand(true)
        .build();

    let outer = GtkBox::new(Orientation::Vertical, 0);
    outer.set_hexpand(true);
    outer.set_margin_start(32);
    outer.set_margin_end(32);
    outer.set_margin_top(6);
    outer.set_margin_bottom(36);

    let col = GtkBox::new(Orientation::Vertical, 14);
    col.set_hexpand(true);
    col.set_halign(Align::Fill);

    let hdr = GtkBox::new(Orientation::Vertical, 5);
    hdr.set_margin_bottom(6);

    if ctx.is_solar_glass() || ctx.is_living_expressive() {
        let t_lbl = Label::new(Some(title));
        t_lbl.add_css_class("v2-page-title");
        t_lbl.set_halign(Align::Start);
        t_lbl.set_xalign(0.0);
        t_lbl.set_wrap(true);
        hdr.append(&t_lbl);
    } else {
        match ctx.title_style.get() {
            BlazeTitleStyle::DotMatrix => {
                let char_count = title.chars().count();
                let pitch = if char_count > 18 {
                    3.0
                } else if char_count > 13 {
                    3.5
                } else {
                    3.8
                };
                let dm = dot_matrix_wordmark(
                    title,
                    pitch,
                    ctx.is_light.clone(),
                    ctx.accent_rgb.clone(),
                    true,
                );
                dm.set_margin_top(4);
                dm.set_margin_bottom(4);
                hdr.append(&dm);
            }
            BlazeTitleStyle::EditorialSerif => {
                let t_lbl = Label::new(Some(title));
                t_lbl.add_css_class("v2-page-title-serif");
                t_lbl.set_halign(Align::Start);
                t_lbl.set_xalign(0.0);
                t_lbl.set_wrap(true);
                hdr.append(&t_lbl);
            }
            BlazeTitleStyle::CleanSans => {
                let t_lbl = Label::new(Some(title));
                t_lbl.add_css_class("v2-page-title");
                t_lbl.set_halign(Align::Start);
                t_lbl.set_xalign(0.0);
                t_lbl.set_wrap(true);
                hdr.append(&t_lbl);
            }
        }
    }

    if !subtitle.is_empty() {
        let s_lbl = Label::new(Some(subtitle));
        s_lbl.add_css_class("v2-page-subtitle");
        s_lbl.set_halign(Align::Start);
        s_lbl.set_xalign(0.0);
        s_lbl.set_wrap(true);
        hdr.append(&s_lbl);
    }

    col.append(&hdr);
    outer.append(&col);
    scroll.set_child(Some(&outer));
    (scroll, col)
}

/// Compact pill status notice label that updates cleanly on user actions.
pub fn status_pill(initial: &str) -> Label {
    let lbl = Label::new(Some(initial));
    lbl.add_css_class("v2-chip");
    lbl.set_halign(Align::Start);
    lbl.set_wrap(true);
    lbl.set_xalign(0.0);
    if initial.is_empty() {
        lbl.set_visible(false);
    }
    lbl
}

pub fn set_status_pill(lbl: &Label, text: &str, kind: &str) {
    lbl.remove_css_class("v2-chip");
    lbl.remove_css_class("v2-chip-ok");
    lbl.remove_css_class("v2-chip-warn");
    lbl.remove_css_class("v2-chip-danger");
    lbl.remove_css_class("v2-chip-accent");
    let cls = match kind {
        "ok" => "v2-chip-ok",
        "warn" => "v2-chip-warn",
        "danger" => "v2-chip-danger",
        "accent" => "v2-chip-accent",
        _ => "v2-chip",
    };
    lbl.add_css_class(cls);
    lbl.set_text(text);
    lbl.set_visible(!text.is_empty());
}
