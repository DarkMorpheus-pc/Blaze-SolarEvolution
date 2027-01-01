// ==============================================================================
// SolarUI Settings v2 — Blaze Kinetic / Tactile (Part 1 Stock Design System)
// Calibrated directly against Nothing OS 5.0 (4K official design deck,
// Nothing Phone (3) real-device Settings, Geist + Editorial Serif + Ndot 5x7
// three-voice typography) fused with OriginOS 6 / ColorOS 17 desktop ergonomics:
// - Pure zero-blue neutral monochrome surfaces (Kinetic Carbon & Matte Porcelain)
// - Three-voice typography: Editorial Serif / 5x7 Dot-Matrix / Clean Sans titles,
//   light 400-weight Geist/DM Sans UI rows, JetBrains Mono hardware telemetry
// - Bare razor-crisp monochrome icons (zero gray boxes on passive list rows)
// - Authentic Nothing OS 5.0 filled capsule switches & dotted calibration sliders
// - Complete PerformanceProfile::Legacy reduced-motion CSS gate
// ==============================================================================

use gtk4::gdk;
use gtk4::CssProvider;
use solar_common::{
    resolve_theme_tokens, BlazeAppearanceConfig, BlazeDesignLanguage, BlazeThemePreset,
    ResolvedThemeTokens, StudioDensityMode,
};

/// Returns an appearance config calibrated for `settings_v2` under the active
/// `BlazeDesignLanguage` pack:
/// - `BlazeKinetic`: unconfigured `#38bdf8` activates Blaze Ember (`#e02626` dark /
///   `#d71921` light), and `#e02626 <-> #d71921` tracks Light/Dark polarity cleanly.
/// - `SolarGlass`: stock Solar Cyan `#38bdf8` (dark) <-> Solar Sapphire `#0071e3` (light)
///   tracks Light/Dark polarity cleanly for WCAG AA contrast.
/// - Any explicit custom user swatch (Emerald, Amber, Cobalt, etc.) survives untouched.
pub fn effective_pack_appearance(appearance: &BlazeAppearanceConfig) -> BlazeAppearanceConfig {
    let mut eff = appearance.clone();
    match eff.design_language {
        BlazeDesignLanguage::BlazeKinetic => {
            let is_legacy_unconfigured =
                !eff.configured && eff.accent_hex.eq_ignore_ascii_case("#38bdf8");
            if is_legacy_unconfigured {
                eff.accent_hex = eff
                    .design_language
                    .default_accent_hex(eff.preset.is_light())
                    .to_string();
            } else if eff.preset.is_light() && eff.accent_hex.eq_ignore_ascii_case("#e02626") {
                eff.accent_hex = "#d71921".to_string();
            } else if !eff.preset.is_light() && eff.accent_hex.eq_ignore_ascii_case("#d71921") {
                eff.accent_hex = "#e02626".to_string();
            }
        }
        BlazeDesignLanguage::SolarGlass => {
            let is_stock_hex = eff.accent_hex.eq_ignore_ascii_case("#38bdf8")
                || eff.accent_hex.eq_ignore_ascii_case("#0071e3")
                || eff.accent_hex.eq_ignore_ascii_case("#e02626")
                || eff.accent_hex.eq_ignore_ascii_case("#d71921")
                || eff.accent_hex.eq_ignore_ascii_case("#d0bcff")
                || eff.accent_hex.eq_ignore_ascii_case("#6750a4");
            if !eff.configured && is_stock_hex {
                eff.accent_hex = eff
                    .design_language
                    .default_accent_hex(eff.preset.is_light())
                    .to_string();
            } else if eff.preset.is_light() && eff.accent_hex.eq_ignore_ascii_case("#38bdf8") {
                eff.accent_hex = "#0071e3".to_string();
            } else if !eff.preset.is_light() && eff.accent_hex.eq_ignore_ascii_case("#0071e3") {
                eff.accent_hex = "#38bdf8".to_string();
            }
        }
        BlazeDesignLanguage::LivingExpressive => {
            let is_stock_hex = eff.accent_hex.eq_ignore_ascii_case("#38bdf8")
                || eff.accent_hex.eq_ignore_ascii_case("#0071e3")
                || eff.accent_hex.eq_ignore_ascii_case("#e02626")
                || eff.accent_hex.eq_ignore_ascii_case("#d71921")
                || eff.accent_hex.eq_ignore_ascii_case("#d0bcff")
                || eff.accent_hex.eq_ignore_ascii_case("#6750a4");
            if !eff.configured && is_stock_hex {
                eff.accent_hex = eff
                    .design_language
                    .default_accent_hex(eff.preset.is_light())
                    .to_string();
            } else if eff.preset.is_light() && eff.accent_hex.eq_ignore_ascii_case("#d0bcff") {
                eff.accent_hex = "#6750a4".to_string();
            } else if !eff.preset.is_light() && eff.accent_hex.eq_ignore_ascii_case("#6750a4") {
                eff.accent_hex = "#d0bcff".to_string();
            }
        }
    }
    eff
}

/// Backwards-compatible alias for `effective_pack_appearance`.
pub fn effective_kinetic_appearance(appearance: &BlazeAppearanceConfig) -> BlazeAppearanceConfig {
    effective_pack_appearance(appearance)
}

pub fn tokens_for(appearance: &BlazeAppearanceConfig) -> ResolvedThemeTokens {
    let eff = effective_pack_appearance(appearance);
    resolve_theme_tokens(&eff)
}

/// Generates the complete self-contained GTK4 stylesheet for `settings_v2`
/// dispatching cleanly between all three implemented `BlazeDesignLanguage` packs
/// (zero Frankenstein leakage between Part 1 `BlazeKinetic`, Part 2 `SolarGlass`,
/// and Part 3 `LivingExpressive`).
pub fn generate_v2_css(appearance: &BlazeAppearanceConfig) -> String {
    match appearance.design_language {
        BlazeDesignLanguage::SolarGlass => super::theme_glass::generate_glass_css(appearance),
        BlazeDesignLanguage::LivingExpressive => {
            super::theme_expressive::generate_expressive_css(appearance)
        }
        BlazeDesignLanguage::BlazeKinetic => generate_kinetic_css(appearance),
    }
}

fn generate_kinetic_css(appearance: &BlazeAppearanceConfig) -> String {
    let eff = effective_pack_appearance(appearance);
    let tokens = resolve_theme_tokens(&eff);
    let (ar, ag, ab) = tokens.accent_rgb;
    let is_light = tokens.is_light;
    let is_glass = tokens.is_glass;
    let compact = eff.density == StudioDensityMode::Compact;

    // 1. Strict 90/8/2 Zero-Blue Pure Monochrome (Nothing OS 5.0 Dark & Light)
    let (
        win_bg,
        rail_bg,
        rail_seam,
        card_bg,
        card_shadow,
        card_hover_bg,
        recessed_bg,
        recessed_hover_bg,
        nav_active_bg,
        nav_active_shadow,
        nav_hover_bg,
        hairline_color,
        seg_active_bg,
        seg_active_shadow,
        popover_bg,
        popover_border,
        popover_shadow,
        well_bg,
        stark_inv_bg,
        stark_inv_fg,
        switch_off_bg,
        switch_off_thumb,
        switch_on_bg,
        switch_on_thumb,
        slider_dot_unlit,
        slider_dot_lit,
        slider_thumb_bg,
        micro_dot_bg,
        pill_sec_bg,
        pill_sec_hover_bg,
        keycap_bg,
        keycap_shadow,
        win_ctrl_hover,
        win_ctrl_fg,
        curtain_bg,
        text_primary,
        text_secondary,
        text_muted,
    ) = if is_glass && !is_light {
        // Real Niri GPU Kawase Frosted Dark Glass (Nothing OS 5.0 Translucent a=0.60..0.88)
        let alpha = (tokens.glass_opacity_pct as f64 / 100.0).clamp(0.55, 0.90);
        let rail_alpha = (alpha + 0.06).min(0.92);
        (
            format!("rgba(6, 6, 6, {:.2})", alpha),
            format!("rgba(12, 12, 12, {:.2})", rail_alpha),
            "rgba(255, 255, 255, 0.07)".to_string(),
            "rgba(255, 255, 255, 0.065)".to_string(),
            "inset 0 1px 0 rgba(255, 255, 255, 0.11), 0 8px 24px rgba(0, 0, 0, 0.30)".to_string(),
            "rgba(255, 255, 255, 0.095)".to_string(),
            "rgba(255, 255, 255, 0.075)".to_string(),
            "rgba(255, 255, 255, 0.12)".to_string(),
            "rgba(255, 255, 255, 0.11)".to_string(),
            "inset 0 1px 0 rgba(255, 255, 255, 0.14), 0 4px 12px rgba(0, 0, 0, 0.24)".to_string(),
            "rgba(255, 255, 255, 0.055)".to_string(),
            "rgba(255, 255, 255, 0.075)".to_string(),
            "rgba(255, 255, 255, 0.16)".to_string(),
            "inset 0 1px 0 rgba(255, 255, 255, 0.18), 0 2px 6px rgba(0, 0, 0, 0.24)".to_string(),
            "rgba(18, 18, 18, 0.96)".to_string(),
            "rgba(255, 255, 255, 0.11)".to_string(),
            "0 18px 42px rgba(0, 0, 0, 0.56)".to_string(),
            "rgba(255, 255, 255, 0.08)".to_string(),
            "#f5f5f5".to_string(),
            "#080808".to_string(),
            "#3c3c3c".to_string(),
            "#e8e8e8".to_string(),
            "#f5f5f5".to_string(),
            "#0a0a0a".to_string(),
            "rgba(255, 255, 255, 0.22)".to_string(),
            "rgba(245, 245, 245, 0.95)".to_string(),
            "#ffffff".to_string(),
            "rgba(255, 255, 255, 0.038)".to_string(),
            "rgba(255, 255, 255, 0.09)".to_string(),
            "rgba(255, 255, 255, 0.145)".to_string(),
            "rgba(255, 255, 255, 0.10)".to_string(),
            "inset 0 -1px 0 rgba(0, 0, 0, 0.35), inset 0 1px 0 rgba(255, 255, 255, 0.12)".to_string(),
            "rgba(255, 255, 255, 0.11)".to_string(),
            "rgba(245, 245, 245, 0.78)".to_string(),
            "rgba(6, 6, 6, 0.90)".to_string(),
            "#f5f5f5",
            "#9a9a9a",
            "#6e6e6e",
        )
    } else if is_glass && is_light {
        // Real Niri GPU Kawase Frosted Light Glass (pure zero-blue neutral translucency)
        let alpha = (tokens.glass_opacity_pct as f64 / 100.0).clamp(0.58, 0.92);
        let rail_alpha = (alpha - 0.04).max(0.54);
        (
            format!("rgba(240, 240, 240, {:.2})", alpha),
            format!("rgba(232, 232, 232, {:.2})", rail_alpha),
            "rgba(0, 0, 0, 0.06)".to_string(),
            "rgba(255, 255, 255, 0.78)".to_string(),
            "inset 0 1px 0 rgba(255, 255, 255, 0.94), 0 3px 14px rgba(0, 0, 0, 0.04)"
                .to_string(),
            "rgba(255, 255, 255, 0.90)".to_string(),
            "rgba(0, 0, 0, 0.06)".to_string(),
            "rgba(0, 0, 0, 0.095)".to_string(),
            "rgba(255, 255, 255, 0.92)".to_string(),
            "0 2px 10px rgba(0, 0, 0, 0.055), inset 0 1px 0 rgba(255, 255, 255, 0.96)"
                .to_string(),
            "rgba(0, 0, 0, 0.04)".to_string(),
            "rgba(0, 0, 0, 0.065)".to_string(),
            "#ffffff".to_string(),
            "0 2px 7px rgba(0, 0, 0, 0.075)".to_string(),
            "rgba(255, 255, 255, 0.96)".to_string(),
            "rgba(0, 0, 0, 0.08)".to_string(),
            "0 14px 36px rgba(0, 0, 0, 0.13)".to_string(),
            "rgba(0, 0, 0, 0.06)".to_string(),
            "#111111".to_string(),
            "#ffffff".to_string(),
            "#c2c2c2".to_string(),
            "#ffffff".to_string(),
            "#141414".to_string(),
            "#ffffff".to_string(),
            "rgba(0, 0, 0, 0.22)".to_string(),
            "rgba(17, 17, 17, 0.92)".to_string(),
            "#ffffff".to_string(),
            "rgba(0, 0, 0, 0.036)".to_string(),
            "rgba(0, 0, 0, 0.06)".to_string(),
            "rgba(0, 0, 0, 0.105)".to_string(),
            "rgba(0, 0, 0, 0.065)".to_string(),
            "inset 0 -1px 0 rgba(0, 0, 0, 0.10)".to_string(),
            "rgba(0, 0, 0, 0.075)".to_string(),
            "rgba(17, 17, 17, 0.72)".to_string(),
            "rgba(240, 240, 240, 0.92)".to_string(),
            "#111111",
            "#626262",
            "#8a8a8a",
        )
    } else if is_light {
        // Nothing OS 5.0 Pure Neutral Architectural Light (#F0F0F0 canvas + pure #FFFFFF cards)
        let is_warm = tokens.preset == BlazeThemePreset::WarmPaperLight;
        (
            if is_warm { "#f2efe9" } else { "#f0f0f0" }.to_string(),
            if is_warm { "#e9e5dd" } else { "#e8e8e8" }.to_string(),
            "rgba(0, 0, 0, 0.06)".to_string(),
            "#ffffff".to_string(),
            "0 1px 6px rgba(0, 0, 0, 0.032), 0 0 0 1px rgba(0, 0, 0, 0.026)".to_string(),
            "#fafafa".to_string(),
            if is_warm { "#e1dcd2" } else { "#e3e3e3" }.to_string(),
            if is_warm { "#d7d1c5" } else { "#d9d9d9" }.to_string(),
            "#ffffff".to_string(),
            "0 2px 8px rgba(0, 0, 0, 0.055), 0 0 0 1px rgba(0, 0, 0, 0.024)".to_string(),
            "rgba(0, 0, 0, 0.04)".to_string(),
            "rgba(0, 0, 0, 0.065)".to_string(),
            "#ffffff".to_string(),
            "0 1px 6px rgba(0, 0, 0, 0.08)".to_string(),
            "#ffffff".to_string(),
            "rgba(0, 0, 0, 0.08)".to_string(),
            "0 14px 36px rgba(0, 0, 0, 0.12)".to_string(),
            "rgba(0, 0, 0, 0.06)".to_string(),
            "#111111".to_string(),
            "#ffffff".to_string(),
            "#c2c2c2".to_string(),
            "#ffffff".to_string(),
            "#141414".to_string(),
            "#ffffff".to_string(),
            "rgba(0, 0, 0, 0.22)".to_string(),
            "rgba(17, 17, 17, 0.92)".to_string(),
            "#ffffff".to_string(),
            "rgba(0, 0, 0, 0.036)".to_string(),
            if is_warm { "#e8e3da" } else { "#e9e9e9" }.to_string(),
            if is_warm { "#ded8cd" } else { "#dfdfdf" }.to_string(),
            "#eaeaea".to_string(),
            "inset 0 -1px 0 rgba(0, 0, 0, 0.11), 0 1px 2px rgba(0, 0, 0, 0.04)".to_string(),
            "rgba(0, 0, 0, 0.065)".to_string(),
            "#444444".to_string(),
            "rgba(240, 240, 240, 0.94)".to_string(),
            "#111111",
            "#626262",
            "#8a8a8a",
        )
    } else {
        // Nothing OS 5.0 Pure Neutral Dark (#060606 canvas + #161616 charcoal cards, zero blue cast)
        let (canvas, rail, card, hover, recessed, nav_act) = match tokens.preset {
            BlazeThemePreset::PureOled => (
                "#000000",
                "#080808",
                "#131313",
                "#1a1a1a",
                "#1b1b1b",
                "#181818",
            ),
            BlazeThemePreset::WarmCarbon => (
                "#0d0c0b",
                "#141211",
                "#1c1a18",
                "#23211e",
                "#24221f",
                "#24211f",
            ),
            BlazeThemePreset::MidnightSlate => (
                "#0a0e16",
                "#0f1420",
                "#161d2c",
                "#1d2638",
                "#1d2638",
                "#212c42",
            ),
            _ => (
                "#060606",
                "#0d0d0d",
                "#161616",
                "#1d1d1d",
                "#1e1e1e",
                "#1b1b1b",
            ),
        };
        (
            canvas.to_string(),
            rail.to_string(),
            "rgba(255, 255, 255, 0.055)".to_string(),
            card.to_string(),
            "inset 0 1px 0 rgba(255, 255, 255, 0.052), 0 4px 16px rgba(0, 0, 0, 0.34)".to_string(),
            hover.to_string(),
            recessed.to_string(),
            "rgba(255, 255, 255, 0.105)".to_string(),
            nav_act.to_string(),
            "inset 0 1px 0 rgba(255, 255, 255, 0.08), 0 4px 12px rgba(0, 0, 0, 0.28)".to_string(),
            "rgba(255, 255, 255, 0.045)".to_string(),
            "rgba(255, 255, 255, 0.065)".to_string(),
            "#2a2a2a".to_string(),
            "inset 0 1px 0 rgba(255, 255, 255, 0.10), 0 2px 6px rgba(0, 0, 0, 0.32)".to_string(),
            "#181818".to_string(),
            "rgba(255, 255, 255, 0.09)".to_string(),
            "0 18px 42px rgba(0, 0, 0, 0.62)".to_string(),
            "rgba(255, 255, 255, 0.065)".to_string(),
            "#f5f5f5".to_string(),
            "#080808".to_string(),
            "#383838".to_string(),
            "#e8e8e8".to_string(),
            "#f5f5f5".to_string(),
            "#0a0a0a".to_string(),
            "rgba(255, 255, 255, 0.20)".to_string(),
            "rgba(245, 245, 245, 0.94)".to_string(),
            "#ffffff".to_string(),
            "rgba(255, 255, 255, 0.036)".to_string(),
            "rgba(255, 255, 255, 0.08)".to_string(),
            "rgba(255, 255, 255, 0.13)".to_string(),
            "rgba(255, 255, 255, 0.085)".to_string(),
            "inset 0 -1px 0 rgba(0, 0, 0, 0.42), inset 0 1px 0 rgba(255, 255, 255, 0.09)"
                .to_string(),
            "rgba(255, 255, 255, 0.09)".to_string(),
            "#b4b4b4".to_string(),
            "rgba(6, 6, 6, 0.92)".to_string(),
            "#f5f5f5",
            "#9a9a9a",
            "#6e6e6e",
        )
    };

    // 2. Smooth G2 curve radius ramp calibrated for Nothing OS 5.0 + desktop ergonomics
    let (r_card, r_tile, r_nav) = match eff.radius_scale {
        solar_common::StudioRadiusScale::Sharp => (14, 12, 10),
        solar_common::StudioRadiusScale::Balanced => (22, 18, 14),
        solar_common::StudioRadiusScale::Soft => (26, 22, 16),
    };

    let row_pad_v = if compact { 10 } else { 13 };
    let row_min_h = if compact { 46 } else { 54 };
    let nav_pad_v = if compact { 6 } else { 8 };

    let accent_hex = &tokens.accent_hex;
    let accent_fg = tokens.accent_fg;
    let accent_soft = format!(
        "rgba({}, {}, {}, {:.2})",
        ar,
        ag,
        ab,
        if is_light { 0.10 } else { 0.16 }
    );
    let accent_soft_hover = format!(
        "rgba({}, {}, {}, {:.2})",
        ar,
        ag,
        ab,
        if is_light { 0.16 } else { 0.24 }
    );
    // Strict matte canvas on Kinetic; subtle ambient specular wash only on Frosted Glass
    let canvas_bg_img = if is_glass {
        format!(
            "radial-gradient(ellipse 68% 36% at 50% 0%, rgba({}, {}, {}, {:.3}), transparent 75%)",
            ar,
            ag,
            ab,
            if is_light { 0.045 } else { 0.075 }
        )
    } else {
        "none".to_string()
    };

    let dur_fast = (140.0 / eff.animation_speed.clamp(0.5, 2.0)).round() as u32;
    let dur_med = (190.0 / eff.animation_speed.clamp(0.5, 2.0)).round() as u32;

    format!(
        r#"
/* ==========================================================================
 * SolarUI Settings v2 — Blaze Kinetic / Tactile (Nothing OS 5.0 Calibrated)
 * ========================================================================== */

window.v2-window {{
    background-color: {win_bg};
    color: {text_primary};
    font-family: 'Geist', 'DM Sans', 'Google Sans Flex', 'Adwaita Sans', 'Noto Sans', sans-serif;
    font-size: 14px;
    border: none;
}}

window.v2-window * {{
    outline: none;
}}

/* Voice 1: Nothing OS 5.0 Editorial Serif Display Headers */
window.v2-window label.v2-page-title-serif,
.v2-page-title-serif {{
    font-family: 'Noto Serif', 'Bitstream Charter', 'Liberation Serif', Georgia, serif;
    font-size: 31px;
    font-weight: 400;
    letter-spacing: -0.45px;
    color: {text_primary};
}}

window.v2-window label.v2-rail-title-serif,
.v2-rail-title-serif {{
    font-family: 'Noto Serif', 'Bitstream Charter', 'Liberation Serif', Georgia, serif;
    font-size: 24px;
    font-weight: 400;
    letter-spacing: -0.35px;
    color: {text_primary};
}}

/* Voice 3: Technical Hardware Monospace (JetBrains Mono + Tabular Numerals) */
window.v2-window .v2-mono,
window.v2-window .v2-micro-label,
window.v2-window .v2-tabular,
window.v2-window .v2-keycap,
window.v2-window .v2-search-kbd,
window.v2-window .v2-chip,
window.v2-window .v2-chip-accent,
window.v2-window .v2-chip-ok,
window.v2-window .v2-chip-warn,
window.v2-window .v2-chip-danger,
window.v2-window .v2-hero-num {{
    font-family: 'JetBrains Mono', 'CaskaydiaCove Nerd Font Mono', 'Adwaita Mono', monospace;
    font-feature-settings: "tnum" 1;
}}

.v2-micro-label {{
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.9px;
    color: {text_muted};
}}

/* ── Left Recessed Navigation Rail ───────────────────────────────────────── */
.v2-rail {{
    background-color: {rail_bg};
    border-right: 1px solid {rail_seam};
}}

.v2-rail-title {{
    font-size: 21px;
    font-weight: 600;
    letter-spacing: -0.45px;
    color: {text_primary};
}}

button.v2-rail-profile-btn {{
    background-image: none;
    background-color: {card_bg};
    border: none;
    border-radius: {r_tile}px;
    box-shadow: {card_shadow};
    padding: 10px 12px;
    color: {text_primary};
    transition: background-color {dur_fast}ms ease, box-shadow {dur_fast}ms ease;
}}

button.v2-rail-profile-btn:hover {{
    background-color: {card_hover_bg};
}}

.v2-rail-profile-title {{
    font-size: 13px;
    font-weight: 500;
    color: {text_primary};
}}

.v2-rail-profile-sub {{
    font-size: 11px;
    font-weight: 500;
    color: {text_secondary};
}}

/* Floating full-pill search box */
.v2-search-pill {{
    background-color: {recessed_bg};
    border: none;
    border-radius: 999px;
    padding: 2px 12px;
    min-height: 36px;
    transition: background-color {dur_fast}ms ease, box-shadow {dur_fast}ms ease;
}}

.v2-search-pill:hover {{
    background-color: {recessed_hover_bg};
}}

.v2-search-pill:focus-within {{
    background-color: {card_bg};
    box-shadow: 0 0 0 2px rgba({ar}, {ag}, {ab}, 0.45), {card_shadow};
}}

.v2-search-entry {{
    background: transparent;
    border: none;
    box-shadow: none;
    color: {text_primary};
    font-size: 13.5px;
    min-height: 30px;
    padding: 0 4px;
}}

.v2-search-entry text placeholder {{
    color: {text_muted};
}}

.v2-search-kbd {{
    font-size: 10px;
    font-weight: 600;
    color: {text_muted};
    background-color: {keycap_bg};
    border-radius: 6px;
    padding: 2px 6px;
}}

/* Rail category headings — calm Nothing OS 5.0 sentence case */
.v2-rail-cat {{
    font-size: 11.5px;
    font-weight: 500;
    color: {text_muted};
    padding: 13px 12px 4px 12px;
}}

/* Rail navigation items: bare monochrome glyphs -> floating active pill + 6px Ember dot */
button.v2-nav-btn {{
    background-image: none;
    background-color: transparent;
    border: none;
    box-shadow: none;
    border-radius: {r_nav}px;
    padding: {nav_pad_v}px 11px;
    color: {text_primary};
    transition: background-color {dur_fast}ms ease, box-shadow {dur_fast}ms ease;
}}

button.v2-nav-btn:hover {{
    background-color: {nav_hover_bg};
}}

button.v2-nav-btn.v2-nav-active {{
    background-color: {nav_active_bg};
    box-shadow: {nav_active_shadow};
}}

.v2-nav-well {{
    background-color: transparent;
    border-radius: 8px;
    min-width: 24px;
    min-height: 24px;
    transition: opacity {dur_fast}ms ease;
}}

.v2-nav-well image {{
    color: {text_primary};
    opacity: 0.72;
}}

button.v2-nav-btn:hover .v2-nav-well image,
button.v2-nav-btn.v2-nav-active .v2-nav-well image {{
    color: {text_primary};
    opacity: 1.0;
}}

.v2-nav-ember-dot {{
    min-width: 6px;
    min-height: 6px;
    border-radius: 999px;
    background-color: transparent;
    transition: background-color {dur_fast}ms ease;
}}

button.v2-nav-btn.v2-nav-active .v2-nav-ember-dot {{
    background-color: {accent_hex};
}}

.v2-nav-label {{
    font-size: 13.5px;
    font-weight: 400;
    color: {text_primary};
}}

button.v2-nav-btn.v2-nav-active .v2-nav-label {{
    font-weight: 500;
    color: {text_primary};
}}

/* Bare monochrome row icons (Nothing OS 5.0 zero-box list clarity) */
.v2-row-icon-bare {{
    background-color: transparent;
}}

/* Recessed icon wells strictly for standalone centered mode tiles */
.v2-icon-well {{
    background-color: {well_bg};
    border-radius: 11px;
}}

image.v2-kinetic-icon-mono {{
    color: {text_primary};
    opacity: 0.84;
}}

image.v2-kinetic-icon-inv {{
    color: {stark_inv_fg};
    opacity: 1.0;
}}

image.v2-bento-icon {{
    color: {text_primary};
    opacity: 0.84;
}}

/* ── Right Calm Content Canvas & Frameless Floating Header ───────────────── */
.v2-canvas-wrap {{
    background-image: {canvas_bg_img};
}}

.v2-topbar {{
    background: transparent;
    border: none;
    padding: 12px 22px 4px 22px;
}}

button.v2-circle-btn {{
    background-image: none;
    background-color: {recessed_bg};
    border: none;
    border-radius: 999px;
    min-width: 32px;
    min-height: 32px;
    padding: 0;
    color: {text_primary};
    transition: background-color {dur_fast}ms ease, opacity {dur_fast}ms ease;
}}

button.v2-circle-btn:hover {{
    background-color: {recessed_hover_bg};
}}

button.v2-circle-btn:disabled {{
    opacity: 0.36;
}}

.v2-breadcrumb-chip {{
    font-size: 12px;
    font-weight: 500;
    color: {text_secondary};
    background-color: {recessed_bg};
    border-radius: 999px;
    padding: 5px 12px;
}}

button.v2-win-btn {{
    background-image: none;
    background-color: transparent;
    border: none;
    border-radius: 999px;
    min-width: 30px;
    min-height: 30px;
    padding: 0;
    color: {win_ctrl_fg};
    transition: background-color {dur_fast}ms ease, color {dur_fast}ms ease;
}}

button.v2-win-btn:hover {{
    background-color: {win_ctrl_hover};
    color: {text_primary};
}}

button.v2-win-close:hover {{
    background-color: {accent_hex};
    color: {accent_fg};
}}

/* ── Page Display Header & Calm Section Headings ─────────────────────────── */
.v2-page-title {{
    font-size: 27px;
    font-weight: 500;
    letter-spacing: -0.5px;
    color: {text_primary};
}}

.v2-page-subtitle {{
    font-size: 13.5px;
    font-weight: 400;
    color: {text_secondary};
}}

.v2-section-title {{
    font-size: 12.5px;
    font-weight: 500;
    color: {text_secondary};
    padding: 8px 0 4px 14px;
}}

/* ── Borderless Inset-Grouped Cards, Micro-Dot Telemetry & Bento Surfaces ── */
.v2-card {{
    background-color: {card_bg};
    border: none;
    border-radius: {r_card}px;
    box-shadow: {card_shadow};
    padding: 4px 0;
}}

.v2-card-padded {{
    background-color: {card_bg};
    border: none;
    border-radius: {r_card}px;
    box-shadow: {card_shadow};
    padding: 18px 20px;
}}

.v2-dot-grid-card {{
    background-color: {card_bg};
    background-image: radial-gradient(circle, {micro_dot_bg} 1.0px, transparent 1.0px);
    background-size: 14px 14px;
    border: none;
    border-radius: {r_card}px;
    box-shadow: {card_shadow};
    padding: 18px 20px;
}}

.v2-bento-tile {{
    background-color: {card_bg};
    border: none;
    border-radius: {r_tile}px;
    box-shadow: {card_shadow};
    padding: 16px 18px;
    transition: background-color {dur_fast}ms ease, box-shadow {dur_fast}ms ease;
}}

.v2-bento-tile:hover {{
    background-color: {card_hover_bg};
}}

.v2-bento-toggle {{
    background-color: {card_bg};
    border: none;
    border-radius: {r_tile}px;
    box-shadow: {card_shadow};
    padding: 15px 16px;
    transition: background-color {dur_fast}ms ease;
}}

.v2-bento-toggle:hover {{
    background-color: {card_hover_bg};
}}

/* Modular Design Language Pack Selector Cards */
button.v2-pack-card {{
    background-image: none;
    background-color: {card_bg};
    border: 1.5px solid transparent;
    border-radius: {r_tile}px;
    box-shadow: {card_shadow};
    padding: 13px 14px;
    color: {text_primary};
    transition: background-color {dur_fast}ms ease, border-color {dur_fast}ms ease, box-shadow {dur_fast}ms ease;
}}

button.v2-pack-card:hover {{
    background-color: {card_hover_bg};
}}

button.v2-pack-card.v2-pack-active {{
    border: 1.5px solid {stark_inv_bg};
    box-shadow: 0 0 0 1px rgba({ar}, {ag}, {ab}, 0.20), {card_shadow};
}}

button.v2-pack-card:disabled {{
    opacity: 0.62;
    background-image: none;
    background-color: {recessed_bg};
    box-shadow: none;
}}

/* Blaze Kinetic Part 1 — Hardware Live Preview Stage & Gallery Tiles */
.v2-preview-hero-card {{
    background-color: {card_bg};
    background-image: radial-gradient(circle, {micro_dot_bg} 1.0px, transparent 1.0px);
    background-size: 14px 14px;
    border: none;
    border-radius: {r_card}px;
    box-shadow: {card_shadow};
    padding: 16px 18px;
}}

button.v2-preview-tile {{
    background-image: none;
    background-color: {card_bg};
    border: 1.5px solid transparent;
    border-radius: {r_tile}px;
    box-shadow: {card_shadow};
    padding: 8px;
    color: {text_primary};
    transition: background-color {dur_fast}ms ease, border-color {dur_fast}ms ease, box-shadow {dur_fast}ms ease;
}}

button.v2-preview-tile:hover {{
    background-color: {card_hover_bg};
    border-color: {micro_dot_bg};
}}

button.v2-preview-tile.v2-preview-tile-active {{
    border: 1.5px solid {stark_inv_bg};
    box-shadow: 0 0 0 1px rgba({ar}, {ag}, {ab}, 0.24), {card_shadow};
}}

button.v2-variant-chip {{
    background-image: none;
    background-color: {recessed_bg};
    border: 1px solid transparent;
    border-radius: 999px;
    padding: 4px 12px;
    color: {text_secondary};
    font-size: 11px;
    font-weight: 600;
    transition: background-color {dur_fast}ms ease, border-color {dur_fast}ms ease, color {dur_fast}ms ease;
}}

button.v2-variant-chip:hover {{
    background-color: {card_hover_bg};
    color: {text_primary};
}}

button.v2-variant-chip.v2-variant-active {{
    background-color: {stark_inv_bg};
    border-color: {stark_inv_bg};
    color: {stark_inv_fg};
}}

.v2-status-live-pill {{
    background-color: {recessed_bg};
    border-radius: 999px;
    padding: 4px 11px;
}}

.v2-row {{
    padding: {row_pad_v}px 18px;
    min-height: {row_min_h}px;
}}

button.v2-row-btn {{
    background-image: none;
    background-color: transparent;
    border: none;
    box-shadow: none;
    border-radius: 14px;
    padding: {row_pad_v}px 14px;
    margin: 2px 4px;
    min-height: {row_min_h}px;
    color: {text_primary};
    transition: background-color {dur_fast}ms ease;
}}

button.v2-row-btn:hover {{
    background-color: {nav_hover_bg};
}}

.v2-row-title {{
    font-size: 14.5px;
    font-weight: 400;
    color: {text_primary};
}}

.v2-row-sub {{
    font-size: 12.5px;
    font-weight: 400;
    color: {text_secondary};
}}

.v2-row-val {{
    font-size: 13px;
    font-weight: 400;
    color: {text_secondary};
}}

.v2-chevron {{
    color: {text_muted};
    opacity: 0.72;
}}

/* Leading-offset optical inset hairlines */
.v2-hairline {{
    background-color: {hairline_color};
    min-height: 1px;
    margin-left: 18px;
    margin-right: 18px;
}}

.v2-hairline-inset {{
    background-color: {hairline_color};
    min-height: 1px;
    margin-left: 58px;
    margin-right: 18px;
}}

/* ── Floating Segmented Pill Control ─────────────────────────────────────── */
.v2-seg-track {{
    background-color: {recessed_bg};
    border: none;
    border-radius: 999px;
    padding: 3px;
}}

button.v2-seg-btn {{
    background-image: none;
    background-color: transparent;
    border: none;
    box-shadow: none;
    border-radius: 999px;
    padding: 5px 12px;
    min-height: 26px;
    font-size: 12.5px;
    font-weight: 400;
    color: {text_secondary};
    transition: background-color {dur_fast}ms ease, color {dur_fast}ms ease, box-shadow {dur_fast}ms ease;
}}

button.v2-seg-btn:hover {{
    color: {text_primary};
}}

button.v2-seg-btn.v2-seg-active {{
    background-image: none;
    background-color: {seg_active_bg};
    color: {text_primary};
    font-weight: 500;
    box-shadow: {seg_active_shadow};
}}

/* ── Full-Pill Tactile Buttons ───────────────────────────────────────────── */
button.v2-pill-btn {{
    background-image: none;
    background-color: {pill_sec_bg};
    border: none;
    border-radius: 999px;
    padding: 7px 16px;
    min-height: 34px;
    font-size: 13px;
    font-weight: 500;
    color: {text_primary};
    transition: background-color {dur_fast}ms ease;
}}

button.v2-pill-btn:hover {{
    background-color: {pill_sec_hover_bg};
}}

button.v2-pill-accent {{
    background-image: none;
    background-color: {accent_soft};
    border: none;
    border-radius: 999px;
    padding: 7px 16px;
    min-height: 34px;
    font-size: 13px;
    font-weight: 600;
    color: {accent_hex};
    transition: background-color {dur_fast}ms ease;
}}

button.v2-pill-accent:hover {{
    background-color: {accent_soft_hover};
}}

button.v2-pill-primary {{
    background-image: none;
    background-color: {accent_hex};
    border: none;
    border-radius: 999px;
    padding: 8px 18px;
    min-height: 36px;
    font-size: 13px;
    font-weight: 600;
    color: {accent_fg};
    box-shadow: 0 4px 14px rgba({ar}, {ag}, {ab}, 0.28);
    transition: opacity {dur_fast}ms ease, box-shadow {dur_fast}ms ease;
}}

button.v2-pill-primary:hover {{
    opacity: 0.92;
}}

button.v2-pill-danger {{
    background-image: none;
    background-color: rgba(239, 68, 68, 0.14);
    border: none;
    border-radius: 999px;
    padding: 7px 16px;
    min-height: 34px;
    font-size: 13px;
    font-weight: 600;
    color: #ef4444;
    transition: background-color {dur_fast}ms ease;
}}

button.v2-pill-danger:hover {{
    background-color: rgba(239, 68, 68, 0.22);
}}

/* ── Borderless Recessed Text Input Pill ─────────────────────────────────── */
entry.v2-input,
passwordentry.v2-input {{
    background-color: {recessed_bg};
    border: none;
    border-radius: 12px;
    padding: 6px 12px;
    min-height: 36px;
    color: {text_primary};
    font-size: 13.5px;
    box-shadow: none;
}}

entry.v2-input:focus-within,
passwordentry.v2-input:focus-within {{
    background-color: {card_bg};
    box-shadow: 0 0 0 2px rgba({ar}, {ag}, {ab}, 0.45);
}}

/* ── Authentic Nothing OS 5.0 Filled Capsule Tactile Switch ──────────────── */
switch.v2-switch {{
    background-image: none;
    background-color: {switch_off_bg};
    border: none;
    border-radius: 999px;
    min-width: 48px;
    min-height: 26px;
    padding: 0;
    box-shadow: none;
    transition: background-color {dur_med}ms ease;
}}

switch.v2-switch:checked {{
    background-color: {switch_on_bg};
}}

switch.v2-switch.v2-switch-ember:checked {{
    background-color: {accent_hex};
}}

switch.v2-switch > slider {{
    background-image: none;
    background-color: {switch_off_thumb};
    border: none;
    border-radius: 999px;
    min-width: 20px;
    min-height: 20px;
    margin: 3px;
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.18);
    transition: all {dur_med}ms cubic-bezier(0.22, 1.0, 0.36, 1.0);
}}

switch.v2-switch:checked > slider {{
    background-image: none;
    background-color: {switch_on_thumb};
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.22);
}}

switch.v2-switch.v2-switch-ember:checked > slider {{
    background-image: none;
    background-color: {accent_fg};
}}

/* ── Nothing OS 5.0 Dotted Calibration Slider ────────────────────────────── */
scale.v2-scale {{
    padding: 6px 0;
}}

scale.v2-scale trough {{
    background-color: transparent;
    background-image: radial-gradient(circle, {slider_dot_unlit} 1.6px, transparent 1.8px);
    background-size: 9px 6px;
    background-position: left center;
    background-repeat: repeat-x;
    border: none;
    border-radius: 999px;
    min-height: 6px;
}}

scale.v2-scale trough highlight {{
    background-color: transparent;
    background-image: radial-gradient(circle, {slider_dot_lit} 1.8px, transparent 2.0px);
    background-size: 9px 6px;
    background-position: left center;
    background-repeat: repeat-x;
    border-radius: 999px;
    min-height: 6px;
}}

scale.v2-scale trough slider {{
    background-image: none;
    background-color: {slider_thumb_bg};
    border: 3.5px solid {accent_hex};
    border-radius: 999px;
    min-width: 15px;
    min-height: 15px;
    margin: -7px 0;
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.22);
    transition: border-width {dur_fast}ms ease, box-shadow {dur_fast}ms ease;
}}

scale.v2-scale trough slider:hover {{
    box-shadow: 0 0 0 5px rgba({ar}, {ag}, {ab}, 0.18), 0 2px 6px rgba(0, 0, 0, 0.22);
}}

/* ── Choice Cards (Theme Tiles, Shell Cards, Mode Selector Tiles) ────────── */
button.v2-choice-card {{
    background-image: none;
    background-color: {card_bg};
    border: 1.5px solid transparent;
    border-radius: {r_tile}px;
    box-shadow: {card_shadow};
    padding: 12px;
    color: {text_primary};
    transition: background-color {dur_fast}ms ease, border-color {dur_fast}ms ease, box-shadow {dur_fast}ms ease;
}}

button.v2-choice-card:hover {{
    background-color: {card_hover_bg};
}}

button.v2-choice-card.v2-choice-active {{
    border: 1.5px solid {stark_inv_bg};
    box-shadow: 0 0 0 2px rgba({ar}, {ag}, {ab}, 0.16), {card_shadow};
}}

button.v2-mode-col {{
    background-image: none;
    background-color: transparent;
    border: none;
    border-radius: 16px;
    padding: 14px 10px;
    color: {text_primary};
    transition: background-color {dur_fast}ms ease;
}}

button.v2-mode-col:hover {{
    background-color: {nav_hover_bg};
}}

/* ── Frosted Floating Popover Sheets (Zero Raw GtkDropDown!) ─────────────── */
popover.v2-popover > contents {{
    background-color: {popover_bg};
    border: 1px solid {popover_border};
    border-radius: 20px;
    box-shadow: {popover_shadow};
    padding: 6px;
    color: {text_primary};
}}

popover.v2-popover arrow {{
    background-color: {popover_bg};
    border: 1px solid {popover_border};
}}

.v2-pop-item {{
    background: transparent;
    border: none;
    border-radius: 13px;
    padding: 10px 14px;
    color: {text_primary};
    transition: background-color {dur_fast}ms ease;
}}

.v2-pop-item:hover {{
    background-color: {nav_hover_bg};
}}

.v2-pop-item.v2-pop-selected {{
    background-color: {accent_soft};
}}

/* ── Status Chips, Keycaps & Tabular Metrics ─────────────────────────────── */
.v2-chip {{
    font-size: 11px;
    font-weight: 500;
    color: {text_secondary};
    background-color: {recessed_bg};
    border-radius: 999px;
    padding: 3px 10px;
}}

.v2-chip-accent {{
    font-size: 11px;
    font-weight: 600;
    color: {accent_hex};
    background-color: {accent_soft};
    border-radius: 999px;
    padding: 3px 10px;
}}

.v2-chip-ok {{
    font-size: 11px;
    font-weight: 600;
    color: #10b981;
    background-color: rgba(16, 185, 129, 0.14);
    border-radius: 999px;
    padding: 3px 10px;
}}

.v2-chip-warn {{
    font-size: 11px;
    font-weight: 600;
    color: #f59e0b;
    background-color: rgba(245, 158, 11, 0.15);
    border-radius: 999px;
    padding: 3px 10px;
}}

.v2-chip-danger {{
    font-size: 11px;
    font-weight: 600;
    color: #ef4444;
    background-color: rgba(239, 68, 68, 0.15);
    border-radius: 999px;
    padding: 3px 10px;
}}

.v2-keycap {{
    font-size: 11.5px;
    font-weight: 600;
    color: {text_primary};
    background-color: {keycap_bg};
    border-radius: 8px;
    padding: 4px 9px;
    box-shadow: {keycap_shadow};
}}

.v2-hero-num {{
    font-size: 32px;
    font-weight: 600;
    letter-spacing: -0.8px;
    color: {text_primary};
}}

/* ── Accent Swatch Buttons ───────────────────────────────────────────────── */
.v2-swatch-btn {{
    border: none;
    border-radius: 999px;
    min-width: 34px;
    min-height: 34px;
    padding: 0;
    background: transparent;
}}

/* ── Scrollbars: Ultra-slender floating thumb ────────────────────────────── */
window.v2-window scrollbar {{
    background: transparent;
    border: none;
}}

window.v2-window scrollbar slider {{
    background-color: rgba({ar}, {ag}, {ab}, 0.24);
    border-radius: 999px;
    min-width: 4px;
    min-height: 32px;
}}

window.v2-window scrollbar slider:hover {{
    background-color: rgba({ar}, {ag}, {ab}, 0.46);
}}

/* ── SystemUI Reload Transition Curtain & Self-Contained FluidCloud Toast ── */
.v2-systemui-curtain {{
    background-color: {curtain_bg};
}}

.lf-fluid-cloud {{
    background-color: {popover_bg};
    border: 1px solid {popover_border};
    border-radius: 999px;
    padding: 7px 15px;
    box-shadow: {popover_shadow};
}}

.lf-cloud-dot {{
    border-radius: 999px;
    background-color: {accent_hex};
}}

.lf-fluid-cloud.cloud-ok .lf-cloud-dot {{
    background-color: #10b981;
}}

.lf-fluid-cloud.cloud-warn .lf-cloud-dot {{
    background-color: #f59e0b;
}}

.lf-fluid-cloud.cloud-danger .lf-cloud-dot {{
    background-color: #ef4444;
}}

.lf-cloud-text {{
    font-size: 12.5px;
    font-weight: 500;
    color: {text_primary};
}}

/* ── Legacy Squircle Icon Helper (retained for Part 2 SolarGlass) ────────── */
image.v2-badge-icon {{
    color: #ffffff;
    -gtk-icon-shadow: 0 1px 2px rgba(0, 0, 0, 0.22);
}}

/* ── Circle to Search Inline Tutorial Video Card ─────────────────────────── */
.v2-tutorial-frame {{
    background-color: #09090b;
    border: 1px solid {hairline_color};
    border-radius: 15px;
    box-shadow: 0 8px 22px rgba(0, 0, 0, 0.28);
}}
.v2-tutorial-badge {{
    font-family: 'JetBrains Mono', 'Adwaita Mono', monospace;
    font-size: 9.5px;
    font-weight: 700;
    letter-spacing: 0.65px;
    color: #f5f5f5;
    background-color: rgba(8, 8, 10, 0.78);
    border: 1px solid rgba(255, 255, 255, 0.16);
    border-radius: 999px;
    padding: 3px 9px;
}}
button.v2-tutorial-ctrl-btn {{
    background-image: none;
    background-color: rgba(8, 8, 10, 0.76);
    border: 1px solid rgba(255, 255, 255, 0.20);
    border-radius: 999px;
    min-width: 28px;
    min-height: 28px;
    padding: 0;
    color: #f5f5f5;
}}
button.v2-tutorial-ctrl-btn:hover {{
    background-color: {accent_hex};
    border-color: {accent_hex};
    color: {accent_fg};
}}
.v2-tutorial-caption {{
    font-family: 'JetBrains Mono', 'Adwaita Mono', monospace;
    font-size: 10.5px;
    color: {text_secondary};
}}
.v2-mp-toggle-box {{
    background-color: {recessed_bg};
    border-radius: 14px;
    padding: 10px 13px;
}}

/* ── PerformanceProfile::Legacy Complete Reduced-Motion Gate ─────────────── */
window.v2-reduced-motion *,
window.v2-reduced-motion *:hover,
window.v2-reduced-motion *:active,
window.v2-reduced-motion switch.v2-switch,
window.v2-reduced-motion switch.v2-switch > slider,
window.v2-reduced-motion scale.v2-scale trough slider,
window.v2-reduced-motion scale.v2-scale trough slider:hover,
window.v2-reduced-motion button.v2-choice-card,
window.v2-reduced-motion button.v2-pack-card,
window.v2-reduced-motion button.v2-preview-tile,
window.v2-reduced-motion button.v2-variant-chip,
window.v2-reduced-motion .v2-bento-toggle,
window.v2-reduced-motion button.v2-rail-profile-btn,
window.v2-reduced-motion button.v2-row-btn,
window.v2-reduced-motion button.v2-nav-btn,
window.v2-reduced-motion .v2-nav-well,
window.v2-reduced-motion .v2-nav-ember-dot,
window.v2-reduced-motion button.v2-seg-btn,
window.v2-reduced-motion button.v2-pill-btn,
window.v2-reduced-motion button.v2-pill-accent,
window.v2-reduced-motion button.v2-pill-primary,
window.v2-reduced-motion button.v2-pill-danger,
window.v2-reduced-motion button.v2-mode-col,
window.v2-reduced-motion .v2-bento-tile,
window.v2-reduced-motion button.v2-circle-btn,
window.v2-reduced-motion button.v2-win-btn {{
    transition: none;
    animation: none;
    transform: none;
}}
"#,
        win_bg = win_bg,
        rail_bg = rail_bg,
        rail_seam = rail_seam,
        card_bg = card_bg,
        card_shadow = card_shadow,
        card_hover_bg = card_hover_bg,
        recessed_bg = recessed_bg,
        recessed_hover_bg = recessed_hover_bg,
        nav_active_bg = nav_active_bg,
        nav_active_shadow = nav_active_shadow,
        nav_hover_bg = nav_hover_bg,
        hairline_color = hairline_color,
        seg_active_bg = seg_active_bg,
        seg_active_shadow = seg_active_shadow,
        popover_bg = popover_bg,
        popover_border = popover_border,
        popover_shadow = popover_shadow,
        well_bg = well_bg,
        stark_inv_bg = stark_inv_bg,
        stark_inv_fg = stark_inv_fg,
        switch_off_bg = switch_off_bg,
        switch_off_thumb = switch_off_thumb,
        switch_on_bg = switch_on_bg,
        switch_on_thumb = switch_on_thumb,
        slider_dot_unlit = slider_dot_unlit,
        slider_dot_lit = slider_dot_lit,
        slider_thumb_bg = slider_thumb_bg,
        micro_dot_bg = micro_dot_bg,
        pill_sec_bg = pill_sec_bg,
        pill_sec_hover_bg = pill_sec_hover_bg,
        keycap_bg = keycap_bg,
        keycap_shadow = keycap_shadow,
        win_ctrl_hover = win_ctrl_hover,
        win_ctrl_fg = win_ctrl_fg,
        curtain_bg = curtain_bg,
        text_primary = text_primary,
        text_secondary = text_secondary,
        text_muted = text_muted,
        r_card = r_card,
        r_tile = r_tile,
        r_nav = r_nav,
        row_pad_v = row_pad_v,
        row_min_h = row_min_h,
        nav_pad_v = nav_pad_v,
        accent_hex = accent_hex,
        accent_fg = accent_fg,
        accent_soft = accent_soft,
        accent_soft_hover = accent_soft_hover,
        canvas_bg_img = canvas_bg_img,
        ar = ar,
        ag = ag,
        ab = ab,
        dur_fast = dur_fast,
        dur_med = dur_med,
    )
}

/// Installs or updates the dedicated `settings_v2` stylesheet on the default display.
pub fn install_v2_css(appearance: &BlazeAppearanceConfig) -> CssProvider {
    let provider = CssProvider::new();
    provider.load_from_string(&generate_v2_css(appearance));
    if let Some(display) = gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_USER + 20,
        );
    }
    provider
}

pub fn refresh_v2_css(provider: &CssProvider, appearance: &BlazeAppearanceConfig) {
    provider.load_from_string(&generate_v2_css(appearance));
    crate::ai_privacy::attach_shared_privacy_css();
}

#[cfg(test)]
mod tests {
    use super::*;
    use solar_common::BlazeThemePreset;

    #[test]
    fn v2_css_covers_kinetic_dark_light_glass_and_reduced_motion() {
        let mut dark = BlazeAppearanceConfig::default();
        dark.preset = BlazeThemePreset::AntigravityObsidian;
        let css_dark = generate_v2_css(&dark);
        assert!(css_dark.contains("Noto Serif"));
        assert!(css_dark.contains("Geist"));
        assert!(css_dark.contains("JetBrains Mono"));
        assert!(css_dark.contains("#060606"));
        assert!(css_dark.contains("#161616"));
        assert!(css_dark.contains("#e02626"));
        assert!(css_dark.contains("v2-reduced-motion"));
        assert!(css_dark.contains("v2-hairline-inset"));
        assert!(css_dark.contains("v2-dot-grid-card"));
        assert!(css_dark.contains("border: 3.5px solid"));

        let mut light = BlazeAppearanceConfig::default();
        light.preset = BlazeThemePreset::PorcelainLight;
        let css_light = generate_v2_css(&light);
        assert!(css_light.contains("#f0f0f0"));
        assert!(css_light.contains("#ffffff"));
        assert!(css_light.contains("#c2c2c2"));
        assert!(css_light.contains("#d71921"));

        let mut glass = BlazeAppearanceConfig::default();
        glass.preset = BlazeThemePreset::FrostedDark;
        glass.glass_opacity_pct = 68;
        let css_glass = generate_v2_css(&glass);
        assert!(css_glass.contains("rgba(6, 6, 6, 0.68)"));
    }

    #[test]
    fn effective_kinetic_appearance_preserves_explicit_user_accent() {
        let mut custom = BlazeAppearanceConfig::default();
        custom.configured = true;
        custom.accent_hex = "#10b981".to_string();
        let tok = tokens_for(&custom);
        assert_eq!(tok.accent_hex, "#10b981");

        // Explicit user choice of legacy Ice Blue (#38bdf8) with configured=true must survive!
        let mut explicit_ice = BlazeAppearanceConfig::default();
        explicit_ice.configured = true;
        explicit_ice.accent_hex = "#38bdf8".to_string();
        assert_eq!(tokens_for(&explicit_ice).accent_hex, "#38bdf8");

        // Fresh unconfigured stock default activates Blaze Ember (#e02626) and keeps it
        // even after seeding a non-accent mutation (e.g. changing title_style)
        let mut stock_cfg = solar_common::SolarConfig::default();
        let mut seeded = effective_kinetic_appearance(&stock_cfg.effective_appearance());
        seeded.set_title_style(solar_common::BlazeTitleStyle::DotMatrix);
        stock_cfg.set_appearance(seeded);
        assert!(stock_cfg.appearance.configured);
        assert_eq!(tokens_for(&stock_cfg.effective_appearance()).accent_hex, "#e02626");

        // Round-trip regression guard: Light preset -> non-accent edit (persists #d71921) ->
        // back to Dark preset MUST restore dark stock Blaze Ember (#e02626) instead of sticking on #d71921!
        let mut light_roundtrip = solar_common::SolarConfig::default();
        light_roundtrip.appearance.preset = BlazeThemePreset::PorcelainLight;
        let mut seeded_light =
            effective_kinetic_appearance(&light_roundtrip.effective_appearance());
        assert_eq!(seeded_light.accent_hex, "#d71921");
        seeded_light.set_title_style(solar_common::BlazeTitleStyle::CleanSans);
        light_roundtrip.set_appearance(seeded_light);
        assert_eq!(
            tokens_for(&light_roundtrip.effective_appearance()).accent_hex,
            "#d71921"
        );
        let mut back_to_dark =
            effective_kinetic_appearance(&light_roundtrip.effective_appearance());
        back_to_dark.preset = BlazeThemePreset::AntigravityObsidian;
        light_roundtrip.set_appearance(back_to_dark);
        assert_eq!(
            tokens_for(&light_roundtrip.effective_appearance()).accent_hex,
            "#e02626"
        );
    }

    #[test]
    fn solar_glass_css_emits_floating_sidebar_capsule_controls_and_legacy_gate() {
        let mut dark = BlazeAppearanceConfig::default();
        dark.design_language = BlazeDesignLanguage::SolarGlass;
        dark.preset = BlazeThemePreset::FrostedDark;
        dark.glass_material = solar_common::BlazeGlassMaterial::Regular;
        let css_dark = generate_v2_css(&dark);
        assert!(css_dark.contains("margin: 10px 0 10px 10px;"));
        assert!(css_dark.contains("min-width: 64px;"));
        assert!(css_dark.contains("min-width: 30px;"));
        assert!(css_dark.contains("min-width: 28px;"));
        assert!(css_dark.contains(".v2-nav-capsule"));
        assert!(css_dark.contains(".lf-fluid-cloud.cloud-ok"));
        assert!(css_dark.contains(".lf-fluid-cloud.cloud-warn"));
        assert!(css_dark.contains("#38bdf8"));
        assert!(css_dark.contains("v2-reduced-motion"));
        assert!(!css_dark.contains("Noto Serif"));

        // Clear / Regular / Frosted material variants produce distinct optical CSS
        let mut clear_dark = dark.clone();
        clear_dark.glass_material = solar_common::BlazeGlassMaterial::Clear;
        let mut frosted_dark = dark.clone();
        frosted_dark.glass_material = solar_common::BlazeGlassMaterial::Frosted;
        let css_clear = generate_v2_css(&clear_dark);
        let css_frosted = generate_v2_css(&frosted_dark);
        assert_ne!(css_dark, css_clear);
        assert_ne!(css_dark, css_frosted);
        assert_ne!(css_clear, css_frosted);

        let mut light = dark.clone();
        light.preset = BlazeThemePreset::FrostedLight;
        light.glass_material = solar_common::BlazeGlassMaterial::Clear;
        let css_light = generate_v2_css(&light);
        assert!(css_light.contains("#0071e3"));
        assert_ne!(css_dark, css_light);

        // Light -> Dark round-trip restores #38bdf8 cleanly
        let mut seeded_light = effective_pack_appearance(&light);
        seeded_light.configured = true;
        assert_eq!(seeded_light.accent_hex, "#0071e3");
        seeded_light.preset = BlazeThemePreset::FrostedDark;
        assert_eq!(tokens_for(&seeded_light).accent_hex, "#38bdf8");

        // Unconfigured manual/layered SolarGlass config with custom accent preserves Emerald
        let mut custom_unconfigured = dark.clone();
        custom_unconfigured.configured = false;
        custom_unconfigured.accent_hex = "#10b981".to_string();
        assert_eq!(effective_pack_appearance(&custom_unconfigured).accent_hex, "#10b981");
    }

    #[test]
    fn living_expressive_css_emits_hct_segmented_cards_vertical_slider_and_legacy_gate() {
        let mut dark = BlazeAppearanceConfig::default();
        dark.design_language = BlazeDesignLanguage::LivingExpressive;
        dark.preset = BlazeThemePreset::AntigravityObsidian;
        dark.expressive_scheme = solar_common::BlazeExpressiveScheme::Vibrant;
        let css_dark = generate_v2_css(&dark);
        assert!(css_dark.contains("Google Sans Flex"));
        assert!(css_dark.contains(".v2-card > .v2-exp-row:first-child"));
        assert!(css_dark.contains("min-width: 54px;"));
        assert!(css_dark.contains("min-height: 32px;"));
        assert!(css_dark.contains("object-select-symbolic"));
        assert!(css_dark.contains("window-close-symbolic"));
        assert!(css_dark.contains("min-height: 16px;"));
        assert!(css_dark.contains("min-width: 5px;"));
        assert!(css_dark.contains("background-position: right center;"));
        assert!(css_dark.contains("min-width: 3px;"));
        assert!(css_dark.contains(".v2-card > button.v2-exp-row:first-child:last-child:active"));
        assert!(css_dark.contains("999px 6px 6px 999px"));
        assert!(css_dark.contains("cubic-bezier(0.42, 1.67, 0.21, 0.90)"));
        assert!(css_dark.contains("cubic-bezier(0.31, 0.94, 0.34, 1.00)"));
        assert!(css_dark.contains(".v2-exp-icon-p"));
        assert!(css_dark.contains(".v2-chip-danger"));
        assert!(css_dark.contains("entry.v2-input:focus-within"));
        assert!(css_dark.contains(".lf-fluid-cloud.cloud-ok"));
        assert!(css_dark.contains(".lf-fluid-cloud.cloud-warn"));
        assert!(css_dark.contains(".lf-fluid-cloud.cloud-danger"));
        assert!(css_dark.contains("v2-reduced-motion"));
        assert!(!css_dark.contains("Noto Serif"));

        // FrostedDark emits translucent rgba window + opaque Legacy fallback inside v2-reduced-motion
        let mut frosted_dark = dark.clone();
        frosted_dark.preset = BlazeThemePreset::FrostedDark;
        let css_frosted_dark = generate_v2_css(&frosted_dark);
        let dark_pal = solar_common::resolve_expressive_palette(
            "#d0bcff",
            false,
            solar_common::BlazeExpressiveScheme::Vibrant,
        );
        assert!(css_frosted_dark.contains("background-color: rgba("));
        assert!(css_frosted_dark.contains(&format!(
            "window.v2-reduced-motion {{\n    background-color: {};",
            dark_pal.surface
        )));

        // Vibrant / TonalSpot / Expressive HCT scheme variants emit distinct CSS palettes
        let mut soft_dark = dark.clone();
        soft_dark.expressive_scheme = solar_common::BlazeExpressiveScheme::TonalSpot;
        let mut playful_dark = dark.clone();
        playful_dark.expressive_scheme = solar_common::BlazeExpressiveScheme::Expressive;
        let css_soft = generate_v2_css(&soft_dark);
        let css_playful = generate_v2_css(&playful_dark);
        assert_ne!(css_dark, css_soft);
        assert_ne!(css_dark, css_playful);
        assert_ne!(css_soft, css_playful);

        // Light mode emits WCAG AA semantic chip inks + Light -> Dark round-trip restores #d0bcff cleanly
        let mut light = dark.clone();
        light.preset = BlazeThemePreset::PorcelainLight;
        let seeded_light = effective_pack_appearance(&light);
        assert_eq!(seeded_light.accent_hex, "#6750a4");
        let css_light = generate_v2_css(&light);
        assert!(css_light.contains("#065f46"));
        assert!(css_light.contains("#92400e"));
        assert!(css_light.contains("#b91c1c"));
        assert_ne!(css_dark, css_light);

        let mut back_dark = seeded_light;
        back_dark.configured = true;
        back_dark.preset = BlazeThemePreset::AntigravityObsidian;
        assert_eq!(tokens_for(&back_dark).accent_hex, "#d0bcff");

        // Unconfigured custom Emerald swatch survives untouched
        let mut custom_unconfigured = dark.clone();
        custom_unconfigured.configured = false;
        custom_unconfigured.accent_hex = "#10b981".to_string();
        assert_eq!(
            effective_pack_appearance(&custom_unconfigured).accent_hex,
            "#10b981"
        );
    }

    #[test]
    fn preview_stage_and_gallery_css_emitted_across_all_three_packs() {
        for pack in BlazeDesignLanguage::ALL {
            let mut cfg = BlazeAppearanceConfig::default();
            cfg.design_language = pack;
            cfg.preset = BlazeThemePreset::AntigravityObsidian;
            let css = generate_v2_css(&cfg);
            assert!(
                css.contains(".v2-preview-hero-card"),
                "missing .v2-preview-hero-card for {pack:?}"
            );
            assert!(
                css.contains("button.v2-preview-tile"),
                "missing button.v2-preview-tile for {pack:?}"
            );
            assert!(
                css.contains("button.v2-preview-tile.v2-preview-tile-active"),
                "missing active tile rule for {pack:?}"
            );
            assert!(
                css.contains("button.v2-variant-chip"),
                "missing button.v2-variant-chip for {pack:?}"
            );
            assert!(
                css.contains("window.v2-reduced-motion button.v2-preview-tile"),
                "missing reduced-motion tile rule for {pack:?}"
            );
            assert!(
                css.contains("window.v2-reduced-motion button.v2-variant-chip"),
                "missing reduced-motion variant chip rule for {pack:?}"
            );
            assert!(
                css.contains(".v2-tutorial-frame"),
                "missing .v2-tutorial-frame rule for {pack:?}"
            );
            assert!(
                css.contains("button.v2-tutorial-ctrl-btn"),
                "missing button.v2-tutorial-ctrl-btn rule for {pack:?}"
            );
            // Verify tutorial CSS is NOT spliced inside window.v2-reduced-motion selector list
            let tut_pos = css.find(".v2-tutorial-frame").unwrap();
            let rm_pos = css.find("window.v2-reduced-motion *,").unwrap();
            assert!(
                tut_pos < rm_pos,
                ".v2-tutorial-frame must precede window.v2-reduced-motion selector block for {pack:?}"
            );
            assert_eq!(
                css.matches('{').count(),
                css.matches('}').count(),
                "unbalanced CSS braces for {pack:?}"
            );
        }
        let mut glass_cfg = BlazeAppearanceConfig::default();
        glass_cfg.design_language = BlazeDesignLanguage::SolarGlass;
        let glass_css = generate_v2_css(&glass_cfg);
        assert!(glass_css.contains("window.v2-reduced-motion .v2-preview-hero-card"));
        assert!(glass_css.contains("button.v2-variant-chip:not(.v2-variant-active)"));
    }
}
