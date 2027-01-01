// ==============================================================================
// SolarUI Settings v2 — Living Expressive (Part 3) Dedicated CSS Engine
// Calibrated directly against:
// - Google Material 3 Expressive (`m3.material.io` / Google I/O 2025) & live
//   Android 16 QPR1 Pixel Settings (`a16_qpr1_settings.jpg`, `m3e_blog_07.jpg`,
//   `m3e_blog_10.jpg`, `m3e_slider_01.png`, `m3e_slider_02.png`):
//   * Real Google HCT dynamic tonal roles (`resolve_expressive_palette` via
//     `material-colors`: `SchemeVibrant`, `SchemeTonalSpot`, `SchemeExpressive`)
//   * Android 16 QPR1 / Dec 2025 Expressive Segmented Tonal Row Cards (`.v2-card > .v2-exp-row`:
//     `20px` `LargeIncreased` outer corners, tight `4px` `ExtraSmall` inner corners, `3px` tonal gap, `16px` `:active` morph)
//   * Soft tonal M3 navigation rail + full-pill `primary_container` active tab
//   * Expressive Google Sans Flex typography (`29px 700` display titles,
//     `primary`-colored `13.5px 600` section headings, zero Serif/dot-matrix)
//   * Official M3 Expressive switch (`54x32px`) with `outline` border OFF, checkmark/cross thumb icons & `:active` widen
//   * Official `XS` `16px` pill slider track + right-end concentric stop dot + `5x32px` narrowing vertical handle
//   * Official `May 2025` Connected Button Groups + `m3.material.io` Spatial vs Effects spring physics
// - Vivo OriginOS 6 serene desktop breathing space
// - Subtle frosted translucent veil on `FrostedDark` / `FrostedLight`
// - Complete PerformanceProfile::Legacy reduced-motion & opaque degradation gate
// ==============================================================================

use solar_common::{
    resolve_expressive_palette, resolve_theme_tokens, BlazeAppearanceConfig, StudioDensityMode,
    StudioRadiusScale,
};

use super::theme::effective_pack_appearance;

pub fn generate_expressive_css(appearance: &BlazeAppearanceConfig) -> String {
    let eff = effective_pack_appearance(appearance);
    let tokens = resolve_theme_tokens(&eff);
    let is_light = tokens.is_light;
    let is_glass_preset = tokens.is_glass;
    let compact = eff.density == StudioDensityMode::Compact;

    let pal = resolve_expressive_palette(&eff.accent_hex, is_light, eff.expressive_scheme);
    let (pr, pg, pb) = pal.primary_rgb;
    let (sr, sg, sb) = pal.surface_rgb;
    let (slr, slg, slb) = pal.surface_low_rgb;

    // Gentle frosted tonal veil on FrostedDark/FrostedLight (never washing out dark surfaces)
    let win_alpha = if is_light {
        (eff.clamped_opacity_pct() as f64 / 100.0 + 0.14).clamp(0.82, 0.96)
    } else {
        let user_bias = (eff.clamped_opacity_pct() as f64 - 74.0) / 180.0;
        (0.92 + user_bias).clamp(0.86, 0.97)
    };

    let win_bg = if is_glass_preset {
        format!("rgba({}, {}, {}, {:.2})", sr, sg, sb, win_alpha)
    } else {
        pal.surface.clone()
    };
    let win_opaque_bg = pal.surface.clone();

    let rail_bg = if is_glass_preset {
        format!(
            "rgba({}, {}, {}, {:.2})",
            slr,
            slg,
            slb,
            if is_light { 0.88 } else { 0.90 }
        )
    } else {
        pal.surface_container_low.clone()
    };
    let rail_opaque_bg = pal.surface_container_low.clone();

    // Android 16 QPR1 tonal card hierarchy:
    // Light -> pure bright `surfaceContainerLowest` cards lifted off warm tonal `surface`
    // Dark  -> rich warm `surfaceContainer` / `surfaceContainerHigh` cards lifted off deep `surface`
    let card_bg = if is_light {
        pal.surface_container_lowest.clone()
    } else {
        pal.surface_container.clone()
    };
    let card_hover_bg = if is_light {
        pal.surface_container_low.clone()
    } else {
        pal.surface_container_high.clone()
    };
    let card_elevated_bg = pal.surface_container_high.clone();
    let recessed_bg = pal.surface_container_highest.clone();

    // Gentle expressive ambient color aura (subtle M3E tonal warmth — not Apple glass sheen)
    let canvas_bg_img = if is_light {
        format!(
            "radial-gradient(ellipse 68% 42% at 80% 0%, rgba({}, {}, {}, 0.09), transparent 72%), radial-gradient(ellipse 50% 38% at 10% 100%, rgba({}, {}, {}, 0.07), transparent 72%)",
            pal.primary_container_rgb.0,
            pal.primary_container_rgb.1,
            pal.primary_container_rgb.2,
            pal.tertiary_container_rgb.0,
            pal.tertiary_container_rgb.1,
            pal.tertiary_container_rgb.2
        )
    } else {
        format!(
            "radial-gradient(ellipse 72% 44% at 78% 0%, rgba({}, {}, {}, 0.14), transparent 74%), radial-gradient(ellipse 52% 38% at 12% 100%, rgba({}, {}, {}, 0.10), transparent 72%)",
            pal.primary_container_rgb.0,
            pal.primary_container_rgb.1,
            pal.primary_container_rgb.2,
            pal.tertiary_container_rgb.0,
            pal.tertiary_container_rgb.1,
            pal.tertiary_container_rgb.2
        )
    };

    // Official Material 3 Expressive May 2025 / Dec 2025 Shape Scale:
    // Balanced -> LargeIncreased (20px) outer / ExtraSmall (4px) inner (`components_lists`)
    let (r_outer, r_inner, r_tile) = match eff.radius_scale {
        StudioRadiusScale::Sharp => (12, 4, 12),
        StudioRadiusScale::Balanced => (20, 4, 20),
        StudioRadiusScale::Soft => (28, 6, 24),
    };

    let row_pad_v = if compact { 11 } else { 14 };
    let row_min_h = if compact { 48 } else { 56 };
    let nav_pad_v = if compact { 6 } else { 8 };

    // Official Google Material 3 Expressive Motion Physics (`m3.material.io/styles/motion/overview/specs`)
    // Strictly separates bouncy Spatial springs (shape/position/size) from overshoot-free Effects springs (color/opacity)
    let speed = eff.animation_speed.clamp(0.5, 2.0);
    let dur_eff_fast = (150.0 / speed).round() as u32;
    let dur_eff_def = (200.0 / speed).round() as u32;
    let dur_sp_fast = (350.0 / speed).round() as u32;
    let dur_sp_def = (500.0 / speed).round() as u32;
    let eff_fast = "cubic-bezier(0.31, 0.94, 0.34, 1.00)";
    let eff_def = "cubic-bezier(0.34, 0.80, 0.34, 1.00)";
    let sp_fast = "cubic-bezier(0.42, 1.67, 0.21, 0.90)";
    let sp_def = "cubic-bezier(0.38, 1.21, 0.22, 1.00)";

    let primary = &pal.primary;
    let on_primary = &pal.on_primary;
    let primary_container = &pal.primary_container;
    let on_primary_container = &pal.on_primary_container;
    let secondary_container = &pal.secondary_container;
    let on_secondary_container = &pal.on_secondary_container;
    let tertiary_container = &pal.tertiary_container;
    let on_tertiary_container = &pal.on_tertiary_container;
    let text_primary = &pal.on_surface;
    let text_secondary = &pal.on_surface_variant;
    let outline = &pal.outline;
    let outline_variant = &pal.outline_variant;
    let surface_high = &pal.surface_container_high;

    let subtle_shadow = if is_light {
        "0 2px 10px rgba(0, 0, 0, 0.04)"
    } else {
        "0 2px 12px rgba(0, 0, 0, 0.22)"
    };
    let popover_shadow = if is_light {
        "0 14px 36px rgba(0, 0, 0, 0.14)"
    } else {
        "0 18px 44px rgba(0, 0, 0, 0.56)"
    };
    let curtain_bg = format!("rgba({}, {}, {}, 0.94)", sr, sg, sb);
    let switch_thumb_off = pal.outline.clone();

    // WCAG AA (>= 4.5:1) polarity-calibrated semantic badge & danger pill inks
    let (ok_fg, ok_bg, warn_fg, warn_bg, danger_fg, danger_bg, danger_hover_bg) = if is_light {
        (
            "#065f46",
            "rgba(16, 185, 129, 0.14)",
            "#92400e",
            "rgba(245, 158, 11, 0.15)",
            "#b91c1c",
            "rgba(220, 38, 38, 0.13)",
            "rgba(220, 38, 38, 0.22)",
        )
    } else {
        (
            "#34d399",
            "rgba(16, 185, 129, 0.18)",
            "#fbbf24",
            "rgba(245, 158, 11, 0.18)",
            "#f87171",
            "rgba(220, 38, 38, 0.20)",
            "rgba(220, 38, 38, 0.32)",
        )
    };

    format!(
        r#"
/* ==========================================================================
 * SolarUI Settings v2 — Living Expressive (Part 3: Material 3 Expressive)
 * ========================================================================== */

window.v2-window {{
    background-color: {win_bg};
    background-image: {canvas_bg_img};
    color: {text_primary};
    font-family: 'Google Sans Flex', 'DM Sans', 'Adwaita Sans', 'Noto Sans', sans-serif;
    font-size: 14px;
    border: none;
}}

window.v2-window * {{
    outline: none;
}}

/* Expressive Variable Display Typography (Zero Serif, Zero Dot-Matrix) */
window.v2-window label.v2-page-title,
window.v2-window label.v2-page-title-serif,
.v2-page-title {{
    font-family: 'Google Sans Flex', 'DM Sans', 'Adwaita Sans', sans-serif;
    font-size: 29px;
    font-weight: 700;
    letter-spacing: -0.65px;
    color: {text_primary};
}}

window.v2-window label.v2-rail-title,
window.v2-window label.v2-rail-title-serif,
.v2-rail-title {{
    font-family: 'Google Sans Flex', 'DM Sans', 'Adwaita Sans', sans-serif;
    font-size: 22px;
    font-weight: 700;
    letter-spacing: -0.50px;
    color: {text_primary};
}}

window.v2-window .v2-tabular,
window.v2-window .v2-mono,
window.v2-window .v2-keycap,
window.v2-window .v2-search-kbd,
window.v2-window .v2-hero-num {{
    font-feature-settings: "tnum" 1;
}}

window.v2-window .v2-keycap,
window.v2-window .v2-search-kbd {{
    font-family: 'JetBrains Mono', 'CaskaydiaCove Nerd Font Mono', 'Adwaita Mono', monospace;
}}

.v2-micro-label {{
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.70px;
    color: {text_secondary};
}}

/* ── Soft Tonal Material 3 Expressive Navigation Rail ────────────────────── */
.v2-rail {{
    background-color: {rail_bg};
    border-right: 1px solid {outline_variant};
    border-radius: 0 {r_outer}px {r_outer}px 0;
    margin: 0;
}}

button.v2-rail-profile-btn {{
    background-image: none;
    background-color: {primary_container};
    border: none;
    border-radius: {r_tile}px;
    box-shadow: none;
    padding: 11px 13px;
    color: {on_primary_container};
    transition: background-color {dur_eff_fast}ms {eff_fast}, border-radius {dur_sp_def}ms {sp_def};
}}

button.v2-rail-profile-btn:hover {{
    background-color: {secondary_container};
    border-radius: 16px;
}}

.v2-rail-profile-title {{
    font-size: 14px;
    font-weight: 700;
    letter-spacing: -0.20px;
    color: {on_primary_container};
}}

.v2-rail-profile-sub {{
    font-size: 11.5px;
    font-weight: 500;
    color: {on_primary_container};
    opacity: 0.82;
}}

/* Material 3 Expressive Full-Pill Tonal Search Bar */
.v2-search-pill {{
    background-color: {recessed_bg};
    border: 1.5px solid transparent;
    border-radius: 999px;
    padding: 2px 13px;
    min-height: 38px;
    transition: background-color {dur_eff_fast}ms {eff_fast}, border-color {dur_eff_fast}ms {eff_fast};
}}

.v2-search-pill:focus-within {{
    background-color: {card_bg};
    border-color: {primary};
}}

entry.v2-search-entry {{
    background-color: transparent;
    border: none;
    box-shadow: none;
    color: {text_primary};
    font-size: 13.5px;
    min-height: 32px;
    padding: 0 4px;
}}

entry.v2-search-entry text placeholder {{
    color: {text_secondary};
}}

.v2-search-kbd {{
    font-size: 10px;
    font-weight: 700;
    color: {on_secondary_container};
    background-color: {secondary_container};
    border: none;
    border-radius: 999px;
    padding: 2px 8px;
}}

.v2-rail-cat {{
    font-size: 11.5px;
    font-weight: 700;
    letter-spacing: 0.35px;
    color: {primary};
    margin: 14px 12px 4px 12px;
}}

button.v2-nav-btn {{
    background-image: none;
    background-color: transparent;
    border: none;
    box-shadow: none;
    border-radius: 999px;
    padding: {nav_pad_v}px 10px;
    margin: 1px 0;
    color: {text_secondary};
    transition: background-color {dur_eff_fast}ms {eff_fast}, color {dur_eff_fast}ms {eff_fast}, border-radius {dur_sp_fast}ms {sp_fast};
}}

button.v2-nav-btn:hover {{
    background-color: {surface_high};
    color: {text_primary};
}}

button.v2-nav-btn.v2-nav-active {{
    background-image: none;
    background-color: {primary_container};
    border: none;
    box-shadow: none;
    color: {on_primary_container};
}}

.v2-nav-label {{
    font-size: 13.5px;
    font-weight: 500;
}}

button.v2-nav-btn.v2-nav-active .v2-nav-label {{
    font-weight: 700;
    color: {on_primary_container};
}}

button.v2-nav-btn.v2-nav-active .v2-exp-icon-p,
button.v2-nav-btn.v2-nav-active .v2-exp-icon-s,
button.v2-nav-btn.v2-nav-active .v2-exp-icon-t {{
    background-color: transparent;
}}

button.v2-nav-btn.v2-nav-active image.v2-exp-icon-glyph-p,
button.v2-nav-btn.v2-nav-active image.v2-exp-icon-glyph-s,
button.v2-nav-btn.v2-nav-active image.v2-exp-icon-glyph-t {{
    color: {on_primary_container};
}}

/* Hide Kinetic red dot under Living Expressive */
.v2-nav-ember-dot {{
    min-width: 0;
    min-height: 0;
    opacity: 0;
}}

/* ── Right Calm OriginOS Content Canvas & Connected Tonal Toolbar Pills ──── */
.v2-canvas-wrap {{
    background-color: transparent;
}}

.v2-topbar {{
    background-color: transparent;
    border: none;
    padding: 12px 24px 8px 24px;
}}

.v2-nav-capsule {{
    background-color: {card_elevated_bg};
    border: none;
    border-radius: 999px;
    box-shadow: none;
    padding: 3px;
}}

.v2-nav-capsule button.v2-circle-btn {{
    background-color: transparent;
    border: none;
    box-shadow: none;
    min-width: 28px;
    min-height: 28px;
}}

.v2-nav-capsule button.v2-circle-btn:hover {{
    background-color: {secondary_container};
    color: {on_secondary_container};
}}

button.v2-circle-btn {{
    background-image: none;
    background-color: {card_elevated_bg};
    border: none;
    box-shadow: none;
    border-radius: 999px;
    min-width: 34px;
    min-height: 34px;
    padding: 0;
    color: {text_primary};
    transition: background-color {dur_eff_fast}ms {eff_fast}, border-radius {dur_sp_fast}ms {sp_fast};
}}

button.v2-circle-btn:hover {{
    background-color: {secondary_container};
    border-radius: 12px;
}}

button.v2-circle-btn:disabled {{
    opacity: 0.38;
}}

.v2-breadcrumb-chip {{
    font-size: 12px;
    font-weight: 700;
    color: {on_tertiary_container};
    background-color: {tertiary_container};
    border: none;
    box-shadow: none;
    border-radius: 999px;
    padding: 6px 14px;
}}

.v2-win-capsule {{
    background-color: {card_elevated_bg};
    border: none;
    border-radius: 999px;
    box-shadow: none;
    padding: 3px;
}}

button.v2-win-btn {{
    background-image: none;
    background-color: transparent;
    border: none;
    box-shadow: none;
    border-radius: 999px;
    min-width: 28px;
    min-height: 28px;
    padding: 0;
    color: {text_secondary};
    transition: background-color {dur_eff_fast}ms {eff_fast}, color {dur_eff_fast}ms {eff_fast};
}}

button.v2-win-btn:hover {{
    background-color: {recessed_bg};
    color: {text_primary};
}}

button.v2-win-btn.v2-win-close:hover {{
    background-color: #dc2626;
    color: #ffffff;
}}

/* ── Page Headers & Expressive Primary-Tinted Section Titles ─────────────── */
.v2-page-subtitle {{
    font-size: 13.5px;
    font-weight: 400;
    color: {text_secondary};
}}

.v2-section-title {{
    font-size: 13.5px;
    font-weight: 700;
    letter-spacing: -0.05px;
    color: {primary};
    margin: 14px 6px 4px 6px;
}}

/* ── Android 16 QPR1 Segmented Tonal Row Cards (`m3e_blog_10.jpg`) ───────── */
.v2-card {{
    background-color: transparent;
    border: none;
    border-radius: 0;
    box-shadow: none;
    padding: 0;
}}

.v2-card > .v2-exp-row {{
    background-color: {card_bg};
    border: none;
    border-radius: {r_inner}px;
    box-shadow: {subtle_shadow};
    margin: 0;
    transition: background-color {dur_eff_fast}ms {eff_fast}, border-radius {dur_sp_fast}ms {sp_fast};
}}

.v2-card > .v2-exp-row:first-child {{
    border-radius: {r_outer}px {r_outer}px {r_inner}px {r_inner}px;
}}

.v2-card > .v2-exp-row:last-child {{
    border-radius: {r_inner}px {r_inner}px {r_outer}px {r_outer}px;
}}

.v2-card > .v2-exp-row:first-child:last-child {{
    border-radius: {r_outer}px;
}}

.v2-card > button.v2-exp-row:hover {{
    background-color: {card_hover_bg};
}}

.v2-card > button.v2-exp-row:active,
.v2-card > button.v2-exp-row:first-child:active,
.v2-card > button.v2-exp-row:last-child:active,
.v2-card > button.v2-exp-row:first-child:last-child:active {{
    border-radius: 16px;
}}

.v2-card-padded {{
    background-color: {card_bg};
    border: none;
    border-radius: {r_outer}px;
    box-shadow: {subtle_shadow};
    padding: 20px 22px;
}}

.v2-dot-grid-card {{
    background-color: {card_bg};
    border: none;
    border-radius: {r_outer}px;
    box-shadow: {subtle_shadow};
    padding: 20px 22px;
}}

.v2-bento-tile,
.v2-bento-toggle {{
    background-color: {card_bg};
    border: none;
    border-radius: {r_tile}px;
    box-shadow: {subtle_shadow};
    padding: 18px 20px;
    transition: background-color {dur_eff_fast}ms {eff_fast}, border-radius {dur_sp_def}ms {sp_def};
}}

.v2-bento-toggle:hover,
.v2-bento-tile:hover {{
    background-color: {card_hover_bg};
    border-radius: 16px;
}}

.v2-bento-icon {{
    color: {primary};
}}

/* Modular Design Language Pack Selector Cards */
button.v2-pack-card {{
    background-image: none;
    background-color: {card_bg};
    border: 2px solid transparent;
    border-radius: {r_tile}px;
    box-shadow: {subtle_shadow};
    padding: 17px;
    color: {text_primary};
    transition: background-color {dur_eff_fast}ms {eff_fast}, border-color {dur_eff_fast}ms {eff_fast}, border-radius {dur_sp_def}ms {sp_def};
}}

button.v2-pack-card:hover {{
    background-color: {card_hover_bg};
    border-radius: 18px;
}}

button.v2-pack-card.v2-pack-active {{
    background-color: {primary_container};
    border: 2px solid {primary};
    color: {on_primary_container};
    box-shadow: 0 6px 20px rgba({pr}, {pg}, {pb}, 0.18);
}}

button.v2-pack-card.v2-pack-active .v2-row-title {{
    color: {on_primary_container};
}}

button.v2-pack-card.v2-pack-active .v2-row-sub {{
    color: {on_primary_container};
    opacity: 0.84;
}}

button.v2-pack-card:disabled {{
    opacity: 0.50;
}}

/* Living Expressive Part 3 — M3 Expressive Tonal Preview Stage & Morphing Tiles */
.v2-preview-hero-card {{
    background-image: none;
    background-color: {card_bg};
    border: none;
    border-radius: 28px;
    box-shadow: {subtle_shadow};
    padding: 18px 20px;
}}

button.v2-preview-tile {{
    background-image: none;
    background-color: {card_bg};
    border: 2px solid transparent;
    border-radius: {r_tile}px;
    box-shadow: {subtle_shadow};
    padding: 9px;
    color: {text_primary};
    transition: background-color {dur_eff_fast}ms {eff_fast}, border-color {dur_eff_fast}ms {eff_fast}, border-radius {dur_sp_def}ms {sp_def};
}}

button.v2-preview-tile:hover {{
    background-color: {card_hover_bg};
    border-radius: 18px;
}}

button.v2-preview-tile.v2-preview-tile-active {{
    background-color: {primary_container};
    border: 2px solid {primary};
    color: {on_primary_container};
    box-shadow: 0 6px 20px rgba({pr}, {pg}, {pb}, 0.18);
}}

button.v2-preview-tile.v2-preview-tile-active .v2-row-title {{
    color: {on_primary_container};
}}

button.v2-preview-tile.v2-preview-tile-active .v2-row-sub {{
    color: {on_primary_container};
    opacity: 0.84;
}}

button.v2-variant-chip {{
    background-image: none;
    background-color: {recessed_bg};
    border: 1.5px solid transparent;
    border-radius: 999px;
    padding: 5px 14px;
    color: {text_secondary};
    font-size: 11px;
    font-weight: 600;
    transition: background-color {dur_eff_fast}ms {eff_fast}, border-radius {dur_sp_def}ms {sp_def};
}}

button.v2-variant-chip:hover {{
    background-color: {card_hover_bg};
    border-radius: 12px;
    color: {text_primary};
}}

button.v2-variant-chip.v2-variant-active {{
    background-color: {primary_container};
    border-color: {primary};
    color: {on_primary_container};
}}

.v2-status-live-pill {{
    background-color: {tertiary_container};
    border: none;
    border-radius: 999px;
    padding: 4px 11px;
}}

.v2-status-live-pill .v2-micro-label {{
    color: {on_tertiary_container};
}}

/* ── Row Layout (Inside Segmented Tonal Cards) ───────────────────────────── */
.v2-row {{
    padding: {row_pad_v}px 20px;
    min-height: {row_min_h}px;
}}

button.v2-row-btn {{
    background-image: none;
    background-color: transparent;
    border: none;
    box-shadow: none;
    border-radius: {r_inner}px;
    padding: {row_pad_v}px 18px;
    margin: 0;
    min-height: {row_min_h}px;
    color: {text_primary};
    transition: background-color {dur_eff_fast}ms {eff_fast}, border-radius {dur_sp_fast}ms {sp_fast};
}}

button.v2-row-btn:hover {{
    background-color: {card_hover_bg};
}}

.v2-row-title {{
    font-size: 14.5px;
    font-weight: 600;
    color: {text_primary};
}}

.v2-row-sub {{
    font-size: 12.5px;
    font-weight: 400;
    color: {text_secondary};
}}

.v2-row-val {{
    font-size: 13.5px;
    font-weight: 600;
    color: {text_secondary};
}}

.v2-chevron {{
    color: {text_secondary};
    opacity: 0.80;
}}

.v2-hairline,
.v2-hairline-inset {{
    background-color: {outline_variant};
    min-height: 1px;
    margin: 0 20px;
}}

/* ── Material 3 Expressive Thick Scaling-Thumb Switch with checkmark / cross Handle Icons (`54x32px`) */
switch.v2-switch {{
    background-image: none;
    background-color: {recessed_bg};
    border: 2px solid {outline};
    border-radius: 999px;
    min-width: 54px;
    min-height: 32px;
    padding: 2px;
    box-shadow: none;
    transition: background-color {dur_eff_fast}ms {eff_fast}, border-color {dur_eff_fast}ms {eff_fast};
}}

switch.v2-switch > slider {{
    background-color: {switch_thumb_off};
    color: {recessed_bg};
    background-image: -gtk-icontheme("window-close-symbolic");
    background-size: 11px 11px;
    background-repeat: no-repeat;
    background-position: center;
    border: none;
    border-radius: 999px;
    min-width: 20px;
    min-height: 20px;
    margin: 2px;
    box-shadow: none;
    transition: background-color {dur_eff_fast}ms {eff_fast}, color {dur_eff_fast}ms {eff_fast}, margin {dur_sp_fast}ms {sp_fast}, min-width {dur_sp_fast}ms {sp_fast}, min-height {dur_sp_fast}ms {sp_fast};
}}

switch.v2-switch:checked {{
    background-color: {primary};
    border-color: {primary};
}}

switch.v2-switch:checked > slider {{
    background-color: {on_primary};
    color: {primary};
    background-image: -gtk-icontheme("object-select-symbolic");
    background-size: 14px 14px;
    background-repeat: no-repeat;
    background-position: center;
    min-width: 24px;
    min-height: 24px;
    margin: 0px;
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.20);
}}

switch.v2-switch:active > slider {{
    min-width: 26px;
}}

/* ── Official Material 3 Expressive 16dp Track + Stop Dot + Narrowing Vertical Handle ── */
scale.v2-scale {{
    padding: 13px 4px;
}}

scale.v2-scale trough {{
    background-color: {secondary_container};
    background-image: radial-gradient(circle, {primary} 2.5px, transparent 3.1px);
    background-size: 16px 16px;
    background-position: right center;
    background-repeat: no-repeat;
    border: none;
    border-radius: 999px;
    min-height: 16px;
}}

scale.v2-scale trough highlight {{
    background-image: none;
    background-color: {primary};
    border-radius: 999px 4px 4px 999px;
    min-height: 16px;
}}

scale.v2-scale trough slider {{
    background-image: none;
    background-color: {primary};
    border: 3px solid {card_bg};
    border-radius: 999px;
    min-width: 5px;
    min-height: 32px;
    margin: -11px 0;
    box-shadow: none;
    transition: background-color {dur_eff_fast}ms {eff_fast}, min-width {dur_sp_fast}ms {sp_fast};
}}

scale.v2-scale trough slider:hover {{
    background-color: {primary};
    box-shadow: 0 0 0 4px rgba({pr}, {pg}, {pb}, 0.20);
}}

scale.v2-scale trough slider:active {{
    min-width: 3px;
}}

/* ── Official Material 3 Expressive Connected Button Group (`May 2025` Shape Morph) ──── */
.v2-seg-track {{
    background-color: transparent;
    border: none;
    border-radius: 0;
    padding: 0;
    box-shadow: none;
}}

button.v2-seg-btn {{
    background-image: none;
    background-color: {secondary_container};
    border: none;
    box-shadow: none;
    border-radius: 6px;
    padding: 7px 15px;
    font-size: 12.5px;
    font-weight: 600;
    color: {on_secondary_container};
    transition: background-color {dur_eff_fast}ms {eff_fast}, color {dur_eff_fast}ms {eff_fast}, border-radius {dur_sp_fast}ms {sp_fast};
}}

button.v2-seg-btn:first-child {{
    border-radius: 999px 6px 6px 999px;
}}

button.v2-seg-btn:last-child {{
    border-radius: 6px 999px 999px 6px;
}}

button.v2-seg-btn:first-child:last-child {{
    border-radius: 999px;
}}

button.v2-seg-btn:hover {{
    background-color: {primary_container};
    color: {on_primary_container};
}}

button.v2-seg-btn:active {{
    border-radius: 10px;
}}

button.v2-seg-btn.v2-seg-active,
button.v2-seg-btn.v2-seg-active:hover {{
    background-image: none;
    background-color: {primary};
    border: none;
    border-radius: 999px;
    color: {on_primary};
    font-weight: 700;
    box-shadow: none;
}}

/* ── Expressive Tonal & Filled Pill Buttons ──────────────────────────────── */
button.v2-pill-btn {{
    background-image: none;
    background-color: {secondary_container};
    border: none;
    box-shadow: none;
    border-radius: 999px;
    padding: 8px 18px;
    font-size: 13px;
    font-weight: 600;
    color: {on_secondary_container};
    transition: background-color {dur_eff_fast}ms {eff_fast}, color {dur_eff_fast}ms {eff_fast}, border-radius {dur_sp_fast}ms {sp_fast};
}}

button.v2-pill-btn:hover {{
    background-color: {primary_container};
    color: {on_primary_container};
    border-radius: 14px;
}}

button.v2-pill-accent {{
    background-image: none;
    background-color: {primary_container};
    border: none;
    box-shadow: none;
    border-radius: 999px;
    padding: 8px 18px;
    font-size: 13px;
    font-weight: 700;
    color: {on_primary_container};
    transition: background-color {dur_eff_fast}ms {eff_fast}, color {dur_eff_fast}ms {eff_fast}, border-radius {dur_sp_fast}ms {sp_fast};
}}

button.v2-pill-accent:hover {{
    background-color: {primary};
    color: {on_primary};
    border-radius: 14px;
}}

button.v2-pill-primary {{
    background-image: none;
    background-color: {primary};
    border: none;
    border-radius: 999px;
    padding: 9px 20px;
    font-size: 13px;
    font-weight: 700;
    color: {on_primary};
    box-shadow: none;
    transition: opacity {dur_eff_fast}ms {eff_fast}, border-radius {dur_sp_fast}ms {sp_fast};
}}

button.v2-pill-primary:hover {{
    opacity: 0.92;
    border-radius: 14px;
}}

button.v2-pill-danger {{
    background-image: none;
    background-color: {danger_bg};
    border: none;
    box-shadow: none;
    border-radius: 999px;
    padding: 8px 18px;
    font-size: 13px;
    font-weight: 700;
    color: {danger_fg};
    transition: background-color {dur_eff_fast}ms {eff_fast}, border-radius {dur_sp_fast}ms {sp_fast};
}}

button.v2-pill-danger:hover {{
    background-color: {danger_hover_bg};
    border-radius: 14px;
}}

/* Filter & Status Chips */
.v2-chip {{
    font-size: 11.5px;
    font-weight: 700;
    color: {on_secondary_container};
    background-color: {secondary_container};
    border: none;
    border-radius: 999px;
    padding: 4px 11px;
}}

.v2-chip-accent {{
    font-size: 11.5px;
    font-weight: 700;
    color: {on_primary_container};
    background-color: {primary_container};
    border: none;
    border-radius: 999px;
    padding: 4px 11px;
}}

.v2-chip-ok {{
    font-size: 11.5px;
    font-weight: 700;
    color: {ok_fg};
    background-color: {ok_bg};
    border: none;
    border-radius: 999px;
    padding: 4px 11px;
}}

.v2-chip-warn {{
    font-size: 11.5px;
    font-weight: 700;
    color: {warn_fg};
    background-color: {warn_bg};
    border: none;
    border-radius: 999px;
    padding: 4px 11px;
}}

.v2-chip-danger {{
    font-size: 11.5px;
    font-weight: 700;
    color: {danger_fg};
    background-color: {danger_bg};
    border: none;
    border-radius: 999px;
    padding: 4px 11px;
}}

button.v2-filter-chip {{
    background-image: none;
    background-color: {card_bg};
    border: none;
    box-shadow: none;
    border-radius: 999px;
    padding: 7px 16px;
    font-size: 12.5px;
    font-weight: 600;
    color: {text_secondary};
    transition: background-color {dur_eff_fast}ms {eff_fast}, color {dur_eff_fast}ms {eff_fast}, border-radius {dur_sp_fast}ms {sp_fast};
}}

button.v2-filter-chip:hover {{
    background-color: {surface_high};
    color: {text_primary};
}}

button.v2-filter-chip.v2-chip-selected {{
    background-color: {primary_container};
    color: {on_primary_container};
    font-weight: 700;
    border-radius: 14px;
}}

/* ── Choice Cards & Expressive Mode Tiles ────────────────────────────────── */
button.v2-choice-card {{
    background-image: none;
    background-color: {card_bg};
    border: 2px solid transparent;
    box-shadow: {subtle_shadow};
    border-radius: {r_tile}px;
    padding: 12px;
    color: {text_primary};
    transition: background-color {dur_eff_fast}ms {eff_fast}, border-color {dur_eff_fast}ms {eff_fast}, border-radius {dur_sp_def}ms {sp_def};
}}

button.v2-choice-card:hover {{
    background-color: {card_hover_bg};
    border-radius: 18px;
}}

button.v2-choice-card.v2-choice-active {{
    border: 2px solid {primary};
    background-color: {primary_container};
    color: {on_primary_container};
}}

button.v2-choice-card.v2-choice-active .v2-row-title,
button.v2-choice-card.v2-choice-active .v2-hero-num {{
    color: {on_primary_container};
}}

button.v2-choice-card.v2-choice-active .v2-row-sub {{
    color: {on_primary_container};
    opacity: 0.84;
}}

button.v2-mode-col {{
    background-image: none;
    background-color: transparent;
    border: none;
    box-shadow: none;
    border-radius: 18px;
    padding: 14px 10px;
    color: {text_primary};
    transition: background-color {dur_eff_fast}ms {eff_fast}, border-radius {dur_sp_fast}ms {sp_fast};
}}

button.v2-mode-col:hover {{
    background-color: {card_hover_bg};
    border-radius: 22px;
}}

button.v2-swatch-btn {{
    background-image: none;
    background-color: transparent;
    border: none;
    box-shadow: none;
    padding: 0;
    min-width: 34px;
    min-height: 34px;
    border-radius: 999px;
}}

/* ── Material 3 Expressive Tonal Popovers ────────────────────────────────── */
popover.v2-popover > contents {{
    background-color: {card_elevated_bg};
    border: 1px solid {outline_variant};
    border-radius: 24px;
    box-shadow: {popover_shadow};
    color: {text_primary};
    padding: 8px;
}}

button.v2-pop-item {{
    background-image: none;
    background-color: transparent;
    border: none;
    box-shadow: none;
    border-radius: 14px;
    padding: 9px 12px;
    color: {text_primary};
    transition: background-color {dur_eff_fast}ms {eff_fast};
}}

button.v2-pop-item:hover {{
    background-color: {recessed_bg};
}}

button.v2-pop-item.v2-pop-selected {{
    background-color: {primary_container};
    color: {on_primary_container};
}}

button.v2-pop-item.v2-pop-selected .v2-row-title {{
    color: {on_primary_container};
}}

/* ── Text Inputs & Keycaps ───────────────────────────────────────────────── */
entry.v2-input,
passwordentry.v2-input {{
    background-color: {recessed_bg};
    border: 1.5px solid {outline_variant};
    border-radius: 14px;
    padding: 8px 14px;
    color: {text_primary};
    font-size: 13.5px;
    box-shadow: none;
}}

entry.v2-input:focus-within,
passwordentry.v2-input:focus-within {{
    border-color: {primary};
    background-color: {card_bg};
}}

.v2-keycap {{
    background-color: {secondary_container};
    border: none;
    border-radius: 10px;
    padding: 5px 11px;
    font-size: 11.5px;
    font-weight: 700;
    color: {on_secondary_container};
    box-shadow: none;
}}

/* ── Expressive About Hero & Telemetry Typography ────────────────────────── */
.v2-exp-hero-title {{
    font-family: 'Google Sans Flex', 'DM Sans', 'Adwaita Sans', sans-serif;
    font-size: 31px;
    font-weight: 800;
    letter-spacing: -0.75px;
    color: {on_primary_container};
}}

.v2-exp-hero-ver {{
    font-size: 14px;
    font-weight: 600;
    color: {on_primary_container};
    opacity: 0.86;
}}

.v2-exp-hero-pill {{
    font-size: 11.5px;
    font-weight: 700;
    color: {on_primary};
    background-color: {primary};
    border: none;
    border-radius: 999px;
    padding: 5px 14px;
}}

.v2-hero-num {{
    font-size: 34px;
    font-weight: 800;
    letter-spacing: -0.9px;
    color: {text_primary};
}}

/* ── SystemUI Reload Curtain ─────────────────────────────────────────────── */
.v2-systemui-curtain {{
    background-color: {curtain_bg};
}}

.v2-curtain-badge {{
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 1.4px;
    color: {on_primary_container};
    background-color: {primary_container};
    border: none;
    border-radius: 999px;
    padding: 5px 14px;
}}

.v2-curtain-title {{
    font-size: 23px;
    font-weight: 700;
    letter-spacing: -0.4px;
    color: {text_primary};
}}

.v2-curtain-sub {{
    font-size: 13px;
    color: {text_secondary};
}}

/* ── Subtle Tonal Scrollbars ─────────────────────────────────────────────── */
scrollbar slider {{
    background-color: {outline_variant};
    border-radius: 999px;
    min-width: 6px;
    min-height: 30px;
}}

/* ── FluidCloud Toast Pill (Expressive Tonal Capsule) ────────────────────── */
.lf-fluid-cloud {{
    background-color: {card_elevated_bg};
    border: 1px solid {outline_variant};
    border-radius: 999px;
    padding: 10px 18px;
    box-shadow: {popover_shadow};
    transition: opacity {dur_eff_def}ms {eff_def};
}}

.lf-cloud-dot {{
    min-width: 8px;
    min-height: 8px;
    border-radius: 999px;
    background-color: {primary};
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
    font-weight: 600;
    color: {text_primary};
}}

/* ── Tonal Flat Material 3 Expressive Icon Badges ────────────────────────── */
.v2-exp-icon-p {{
    background-color: {primary_container};
    border-radius: 999px;
    color: {on_primary_container};
}}

.v2-exp-icon-s {{
    background-color: {secondary_container};
    border-radius: 11px;
    color: {on_secondary_container};
}}

.v2-exp-icon-t {{
    background-color: {tertiary_container};
    border-radius: 999px;
    color: {on_tertiary_container};
}}

image.v2-exp-icon-glyph-p {{
    color: {on_primary_container};
}}

image.v2-exp-icon-glyph-s {{
    color: {on_secondary_container};
}}

image.v2-exp-icon-glyph-t {{
    color: {on_tertiary_container};
}}

/* ── PerformanceProfile::Legacy Complete Reduced-Motion & Opaque Gate ────── */
/* ── Circle to Search Inline Tutorial Video Card ─────────────────────────── */
.v2-tutorial-frame {{
    background-color: #09090b;
    border: 1px solid {outline_variant};
    border-radius: 16px;
    box-shadow: {subtle_shadow};
}}
.v2-tutorial-badge {{
    font-family: 'JetBrains Mono', 'Adwaita Mono', monospace;
    font-size: 9.5px;
    font-weight: 700;
    letter-spacing: 0.6px;
    color: #f5f5f5;
    background-color: rgba(12, 12, 16, 0.78);
    border: 1px solid rgba(255, 255, 255, 0.18);
    border-radius: 999px;
    padding: 3px 9px;
}}
button.v2-tutorial-ctrl-btn {{
    background-image: none;
    background-color: rgba(12, 12, 16, 0.76);
    border: 1px solid rgba(255, 255, 255, 0.22);
    border-radius: 999px;
    min-width: 28px;
    min-height: 28px;
    padding: 0;
    color: #f5f5f5;
}}
button.v2-tutorial-ctrl-btn:hover {{
    background-color: {primary};
    border-color: {primary};
    color: {on_primary};
}}
.v2-tutorial-caption {{
    font-size: 11px;
    color: {text_secondary};
}}
.v2-mp-toggle-box {{
    background-color: {recessed_bg};
    border-radius: 16px;
    padding: 10px 13px;
}}

window.v2-reduced-motion {{
    background-color: {win_opaque_bg};
    background-image: none;
}}

window.v2-reduced-motion .v2-rail {{
    background-color: {rail_opaque_bg};
}}

window.v2-reduced-motion *,
window.v2-reduced-motion *:hover,
window.v2-reduced-motion *:active,
window.v2-reduced-motion switch.v2-switch,
window.v2-reduced-motion switch.v2-switch > slider,
window.v2-reduced-motion switch.v2-switch:active > slider,
window.v2-reduced-motion scale.v2-scale trough slider,
window.v2-reduced-motion scale.v2-scale trough slider:hover,
window.v2-reduced-motion scale.v2-scale trough slider:active,
window.v2-reduced-motion button.v2-choice-card,
window.v2-reduced-motion button.v2-pack-card,
window.v2-reduced-motion button.v2-preview-tile,
window.v2-reduced-motion button.v2-variant-chip,
window.v2-reduced-motion .v2-bento-toggle,
window.v2-reduced-motion button.v2-rail-profile-btn,
window.v2-reduced-motion button.v2-row-btn,
window.v2-reduced-motion button.v2-nav-btn,
window.v2-reduced-motion button.v2-seg-btn,
window.v2-reduced-motion button.v2-seg-btn:active,
window.v2-reduced-motion button.v2-pill-btn,
window.v2-reduced-motion button.v2-pill-accent,
window.v2-reduced-motion button.v2-pill-primary,
window.v2-reduced-motion button.v2-pill-danger,
window.v2-reduced-motion button.v2-mode-col,
window.v2-reduced-motion .v2-bento-tile,
window.v2-reduced-motion button.v2-circle-btn,
window.v2-reduced-motion button.v2-win-btn,
window.v2-reduced-motion button.v2-filter-chip,
window.v2-reduced-motion button.v2-pop-item,
window.v2-reduced-motion .v2-search-pill,
window.v2-reduced-motion .lf-fluid-cloud,
window.v2-reduced-motion .v2-card > .v2-exp-row,
window.v2-reduced-motion .v2-card > button.v2-exp-row:active {{
    transition: none;
    animation: none;
    transform: none;
}}
"#,
        win_bg = win_bg,
        win_opaque_bg = win_opaque_bg,
        canvas_bg_img = canvas_bg_img,
        rail_bg = rail_bg,
        rail_opaque_bg = rail_opaque_bg,
        card_bg = card_bg,
        card_hover_bg = card_hover_bg,
        card_elevated_bg = card_elevated_bg,
        recessed_bg = recessed_bg,
        surface_high = surface_high,
        primary = primary,
        on_primary = on_primary,
        primary_container = primary_container,
        on_primary_container = on_primary_container,
        secondary_container = secondary_container,
        on_secondary_container = on_secondary_container,
        tertiary_container = tertiary_container,
        on_tertiary_container = on_tertiary_container,
        text_primary = text_primary,
        text_secondary = text_secondary,
        outline = outline,
        outline_variant = outline_variant,
        subtle_shadow = subtle_shadow,
        popover_shadow = popover_shadow,
        curtain_bg = curtain_bg,
        switch_thumb_off = switch_thumb_off,
        ok_fg = ok_fg,
        ok_bg = ok_bg,
        warn_fg = warn_fg,
        warn_bg = warn_bg,
        danger_fg = danger_fg,
        danger_bg = danger_bg,
        danger_hover_bg = danger_hover_bg,
        r_outer = r_outer,
        r_inner = r_inner,
        r_tile = r_tile,
        row_pad_v = row_pad_v,
        row_min_h = row_min_h,
        nav_pad_v = nav_pad_v,
        dur_eff_fast = dur_eff_fast,
        dur_eff_def = dur_eff_def,
        dur_sp_fast = dur_sp_fast,
        dur_sp_def = dur_sp_def,
        eff_fast = eff_fast,
        eff_def = eff_def,
        sp_fast = sp_fast,
        sp_def = sp_def,
        pr = pr,
        pg = pg,
        pb = pb,
    )
}
