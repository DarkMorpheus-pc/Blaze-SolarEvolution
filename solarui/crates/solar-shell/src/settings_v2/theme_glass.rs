// ==============================================================================
// SolarUI Settings v2 — Solar Glass (Part 2) Dedicated CSS Engine
// Calibrated directly against live Chrome inspection of:
// - Apple WWDC25 Session 219 "Meet Liquid Glass" (`wwdc25_liquid_glass_optics.jpg`,
//   `wwdc25_capsules_buttons.jpg`) & live macOS Tahoe 26 System Settings Light/Dark
//   (`tahoe_settings_light_vs_dark.jpg`, `tahoe_control_center_settings.jpg`):
//   * Neutral smoked obsidian-graphite Dark glass (`#111218` canvas / `#1d1e26` rail /
//     `#24252e` cards) & ultra-pure sunlit pearl Light glass (`#f4f5f8` / `#f8f9fc` / `#ffffff`)
//   * Floating detached rounded Liquid Glass navigation rail (`margin: 10px 0 10px 10px`)
//   * Vibrant macOS Tahoe 26 active sidebar selection pill with glossy top optical rim
//   * Unified floating Liquid Glass toolbar capsules (`v2-nav-capsule`, `v2-seg-track`)
//   * Double-bevel specular edge lighting (`inset 0 1px 0` + `inset 0 -1px 0`) & hover bloom
//   * Elongated horizontal capsule Liquid Glass switch (`30x20px` thumb in `64x26px` track)
//   * Wide glossy horizontal capsule slider thumb (`28x18px`) on smooth `6px` glass track
//   * Clear / Regular / Frosted material density selector (`BlazeGlassMaterial`)
// - Oppo ColorOS 16/17 Luminous Rendering Engine (`coloros16_luminous_engine.jpg`):
//   * Neutral charcoal glass with directional luminous contour rims & soft Light-Field glow
// - Vivo OriginOS 5/6 Light & Shadow Space:
//   * Serene content-layer card legibility (no blur-on-blur mud) + crisp breathing room
// - Complete PerformanceProfile::Legacy reduced-motion & opaque degradation gate
// ==============================================================================

use solar_common::{
    resolve_theme_tokens, BlazeAppearanceConfig, BlazeGlassMaterial, BlazeThemePreset,
    StudioDensityMode, StudioRadiusScale,
};

use super::theme::effective_pack_appearance;

pub fn generate_glass_css(appearance: &BlazeAppearanceConfig) -> String {
    let eff = effective_pack_appearance(appearance);
    let tokens = resolve_theme_tokens(&eff);
    let (ar, ag, ab) = tokens.accent_rgb;
    let is_light = tokens.is_light;
    let is_glass_preset = tokens.is_glass;
    let compact = eff.density == StudioDensityMode::Compact;

    // Apple HIG Clear / Regular / Frosted material opacity & specular intensity tuning
    let (surface_boost, rim_boost, win_alpha_delta, sheen_alpha): (f64, f64, f64, f64) =
        match eff.glass_material {
            BlazeGlassMaterial::Clear => (-0.26, 1.48, -0.07, 0.135),
            BlazeGlassMaterial::Regular => (0.0, 1.0, 0.0, 0.072),
            BlazeGlassMaterial::Frosted => (0.14, 0.72, 0.05, 0.025),
        };

    let base_win_alpha = if is_light {
        (eff.clamped_opacity_pct() as f64 / 100.0 + win_alpha_delta).clamp(0.66, 0.96)
    } else {
        // Keep dark smoked glass rich enough that bright wallpapers never invert card depth
        let user_bias = (eff.clamped_opacity_pct() as f64 - 74.0) / 180.0;
        (0.92 + user_bias + win_alpha_delta).clamp(0.84, 0.98)
    };
    let glass_sheen = if is_light {
        format!(
            "linear-gradient(180deg, rgba(255, 255, 255, {:.3}), rgba(255, 255, 255, 0.0) 52%)",
            (sheen_alpha * 1.45).min(0.24)
        )
    } else {
        format!(
            "linear-gradient(180deg, rgba(255, 255, 255, {:.3}), rgba(255, 255, 255, 0.012) 48%, rgba(255, 255, 255, 0.0))",
            sheen_alpha
        )
    };

    let (
        win_bg,
        win_opaque_bg,
        canvas_bg_img,
        rail_bg,
        rail_opaque_bg,
        rail_border,
        rail_shadow,
        card_bg,
        card_opaque_bg,
        card_border,
        card_shadow,
        card_hover_bg,
        recessed_bg,
        recessed_border,
        recessed_hover_bg,
        nav_active_bg,
        nav_active_border,
        nav_active_shadow,
        nav_hover_bg,
        hairline_color,
        seg_track_bg,
        seg_active_bg,
        seg_active_border,
        seg_active_shadow,
        popover_bg,
        popover_border,
        popover_shadow,
        switch_off_bg,
        switch_off_border,
        switch_thumb_bg,
        switch_thumb_shadow,
        slider_track_bg,
        slider_thumb_bg,
        slider_thumb_border,
        pill_sec_bg,
        pill_sec_border,
        pill_sec_hover_bg,
        keycap_bg,
        keycap_shadow,
        capsule_bg,
        capsule_border,
        capsule_shadow,
        win_ctrl_hover,
        win_ctrl_fg,
        curtain_bg,
        hero_fg,
        hero_sub_fg,
        hero_pill_bg,
        hero_pill_border,
        text_primary,
        text_secondary,
        text_muted,
    ) = if is_light {
        let rail_a = (0.84 + surface_boost).clamp(0.68, 0.96);
        let card_a = (0.88 + surface_boost).clamp(0.74, 0.98);
        let cap_a = (0.82 + surface_boost).clamp(0.66, 0.95);
        let rim_a = (0.94 * rim_boost).clamp(0.72, 1.0);
        let rim_dark = (0.075 * rim_boost).clamp(0.05, 0.12);
        let win_rgb = if eff.preset == BlazeThemePreset::WarmPaperLight {
            (244, 241, 236)
        } else {
            (244, 245, 248) // crisp macOS Tahoe 26 sunlit pearl (`tahoe_settings_light_vs_dark.jpg`)
        };
        let win_bg = if is_glass_preset {
            format!(
                "rgba({}, {}, {}, {:.2})",
                win_rgb.0, win_rgb.1, win_rgb.2, base_win_alpha
            )
        } else {
            format!("#{:02x}{:02x}{:02x}", win_rgb.0, win_rgb.1, win_rgb.2)
        };
        let win_opaque = format!("#{:02x}{:02x}{:02x}", win_rgb.0, win_rgb.1, win_rgb.2);
        // Whisper-soft sunlit pearl ColorOS Light Field ambient dispersion
        let canvas_img = format!(
            "radial-gradient(ellipse 74% 42% at 62% 0%, rgba({}, {}, {}, 0.068), transparent 72%), radial-gradient(ellipse 52% 36% at 15% 100%, rgba(168, 85, 247, 0.032), transparent 70%)",
            ar, ag, ab
        );
        (
            win_bg,
            win_opaque,
            canvas_img,
            format!("rgba(248, 249, 252, {:.2})", rail_a),
            "#f8f9fc".to_string(),
            format!("rgba(255, 255, 255, {:.2})", rim_a),
            format!(
                "0 10px 30px rgba(15, 23, 42, 0.075), 0 0 0 1px rgba(15, 23, 42, {:.3}), inset 0 1px 0 rgba(255, 255, 255, {:.2}), inset 0 -1px 0 rgba(255, 255, 255, 0.45)",
                rim_dark, rim_a
            ),
            format!("rgba(255, 255, 255, {:.2})", (card_a + 0.03).min(0.98)),
            "#ffffff".to_string(),
            format!("rgba(255, 255, 255, {:.2})", rim_a),
            format!(
                "0 4px 18px rgba(15, 23, 42, 0.042), 0 0 0 1px rgba(15, 23, 42, {:.3}), inset 0 1px 0 rgba(255, 255, 255, {:.2}), inset 0 -1px 0 rgba(255, 255, 255, 0.35)",
                rim_dark * 0.78,
                rim_a
            ),
            "rgba(255, 255, 255, 0.98)".to_string(),
            "rgba(15, 23, 42, 0.052)".to_string(),
            "rgba(15, 23, 42, 0.072)".to_string(),
            "rgba(15, 23, 42, 0.092)".to_string(),
            tokens.accent_hex.clone(),
            format!("rgba({}, {}, {}, 0.92)", ar, ag, ab),
            format!(
                "0 4px 14px rgba({}, {}, {}, 0.28), inset 0 1px 0 rgba(255, 255, 255, 0.34), inset 0 -1px 0 rgba(0, 0, 0, 0.08)",
                ar, ag, ab
            ),
            "rgba(15, 23, 42, 0.048)".to_string(),
            "rgba(15, 23, 42, 0.058)".to_string(),
            "rgba(15, 23, 42, 0.058)".to_string(),
            "rgba(255, 255, 255, 0.98)".to_string(),
            "rgba(255, 255, 255, 1.0)".to_string(),
            "0 2px 9px rgba(15, 23, 42, 0.095), inset 0 1px 0 rgba(255, 255, 255, 1.0), inset 0 -1px 0 rgba(15, 23, 42, 0.04)".to_string(),
            "rgba(255, 255, 255, 0.96)".to_string(),
            "rgba(15, 23, 42, 0.09)".to_string(),
            "0 18px 44px rgba(15, 23, 42, 0.14), inset 0 1px 0 rgba(255, 255, 255, 1.0)".to_string(),
            "rgba(15, 23, 42, 0.16)".to_string(),
            "rgba(15, 23, 42, 0.07)".to_string(),
            "#ffffff".to_string(),
            "0 2px 7px rgba(15, 23, 42, 0.18), inset 0 1px 0 rgba(255, 255, 255, 1.0)".to_string(),
            "rgba(15, 23, 42, 0.13)".to_string(),
            "#ffffff".to_string(),
            "rgba(15, 23, 42, 0.11)".to_string(),
            "rgba(15, 23, 42, 0.055)".to_string(),
            "rgba(15, 23, 42, 0.075)".to_string(),
            "rgba(255, 255, 255, 0.98)".to_string(),
            "rgba(255, 255, 255, 0.94)".to_string(),
            "inset 0 -1px 0 rgba(15, 23, 42, 0.11), 0 1px 3px rgba(15, 23, 42, 0.05)".to_string(),
            format!("rgba(255, 255, 255, {:.2})", (cap_a + 0.04).min(0.96)),
            "rgba(255, 255, 255, 0.96)".to_string(),
            "0 4px 14px rgba(15, 23, 42, 0.075), 0 0 0 1px rgba(15, 23, 42, 0.058), inset 0 1px 0 rgba(255, 255, 255, 1.0), inset 0 -1px 0 rgba(255, 255, 255, 0.45)".to_string(),
            "rgba(15, 23, 42, 0.075)".to_string(),
            "#334155".to_string(),
            "rgba(244, 245, 248, 0.93)".to_string(),
            "#0f172a".to_string(),
            "rgba(15, 23, 42, 0.72)".to_string(),
            "rgba(255, 255, 255, 0.76)".to_string(),
            "rgba(255, 255, 255, 0.96)".to_string(),
            "#111318",
            "#525866",
            "#6b7280",
        )
    } else {
        // Calibrated directly from live macOS Tahoe 26 Dark (`#191a21`/`#22232b`),
        // WWDC25 Dark Liquid Glass (`675s`), and OPPO ColorOS 16 Luminous (`#1c1c1e`):
        // neutral smoked obsidian-graphite so G2 crystal icons & accent glow pop cleanly.
        let rail_a = (0.78 + surface_boost).clamp(0.48, 0.93);
        let card_a = (0.80 + surface_boost).clamp(0.50, 0.95);
        let cap_a = (0.78 + surface_boost).clamp(0.50, 0.93);
        let rim_top = (0.28 * rim_boost).clamp(0.16, 0.46);
        let rim_perim = (0.14 * rim_boost).clamp(0.08, 0.26);
        let (wr, wg, wb) = match eff.preset {
            BlazeThemePreset::PureOled => (8, 9, 12),
            BlazeThemePreset::WarmCarbon => (20, 19, 18),
            _ => (17, 18, 24), // neutral smoked obsidian (`tahoe_settings_light_vs_dark.jpg`)
        };
        let win_bg = if is_glass_preset {
            format!("rgba({}, {}, {}, {:.2})", wr, wg, wb, base_win_alpha)
        } else {
            format!("#{:02x}{:02x}{:02x}", wr, wg, wb)
        };
        let win_opaque = format!("#{:02x}{:02x}{:02x}", wr, wg, wb);
        let canvas_img = format!(
            "radial-gradient(ellipse 76% 44% at 64% 0%, rgba({}, {}, {}, 0.11), transparent 72%), radial-gradient(ellipse 52% 38% at 14% 100%, rgba(124, 92, 250, 0.055), transparent 70%)",
            ar, ag, ab
        );
        (
            win_bg,
            win_opaque,
            canvas_img,
            format!("rgba(29, 30, 38, {:.2})", rail_a),
            "#1d1e26".to_string(),
            format!("rgba(255, 255, 255, {:.2})", rim_perim),
            format!(
                "0 16px 38px rgba(0, 0, 0, 0.50), inset 0 1px 0 rgba(255, 255, 255, {:.2}), inset 0 -1px 0 rgba(255, 255, 255, 0.065)",
                rim_top
            ),
            format!("rgba(36, 37, 46, {:.2})", card_a),
            "#24252e".to_string(),
            format!("rgba(255, 255, 255, {:.2})", rim_perim * 0.90),
            format!(
                "0 8px 26px rgba(0, 0, 0, 0.36), inset 0 1px 0 rgba(255, 255, 255, {:.2}), inset 0 -1px 0 rgba(255, 255, 255, 0.055)",
                rim_top * 0.92
            ),
            format!("rgba(48, 50, 62, {:.2})", (card_a + 0.10).min(0.96)),
            "rgba(255, 255, 255, 0.075)".to_string(),
            "rgba(255, 255, 255, 0.12)".to_string(),
            "rgba(255, 255, 255, 0.14)".to_string(),
            format!("rgba({}, {}, {}, 0.24)", ar, ag, ab),
            format!("rgba({}, {}, {}, 0.58)", ar, ag, ab),
            format!(
                "0 4px 16px rgba({}, {}, {}, 0.24), inset 0 1px 0 rgba(255, 255, 255, {:.2}), inset 0 -1px 0 rgba(255, 255, 255, 0.08)",
                ar, ag, ab, (rim_top * 1.15).min(0.46)
            ),
            "rgba(255, 255, 255, 0.075)".to_string(),
            "rgba(255, 255, 255, 0.075)".to_string(),
            "rgba(14, 15, 20, 0.58)".to_string(),
            format!("rgba(56, 58, 72, {:.2})", (cap_a + 0.14).min(0.96)),
            format!("rgba(255, 255, 255, {:.2})", rim_top),
            format!(
                "0 2px 10px rgba(0, 0, 0, 0.38), inset 0 1px 0 rgba(255, 255, 255, {:.2}), inset 0 -1px 0 rgba(255, 255, 255, 0.06)",
                (rim_top * 1.15).min(0.50)
            ),
            "rgba(30, 31, 40, 0.96)".to_string(),
            format!("rgba(255, 255, 255, {:.2})", (rim_perim * 1.25).min(0.32)),
            format!(
                "0 20px 48px rgba(0, 0, 0, 0.64), inset 0 1px 0 rgba(255, 255, 255, {:.2})",
                rim_top
            ),
            "rgba(255, 255, 255, 0.18)".to_string(),
            "rgba(255, 255, 255, 0.15)".to_string(),
            "#ffffff".to_string(),
            "0 2px 8px rgba(0, 0, 0, 0.40), inset 0 1px 0 rgba(255, 255, 255, 1.0)".to_string(),
            "rgba(255, 255, 255, 0.20)".to_string(),
            "#ffffff".to_string(),
            "rgba(255, 255, 255, 0.90)".to_string(),
            "rgba(255, 255, 255, 0.095)".to_string(),
            format!("rgba(255, 255, 255, {:.2})", rim_perim),
            "rgba(255, 255, 255, 0.165)".to_string(),
            "rgba(255, 255, 255, 0.10)".to_string(),
            "inset 0 -1px 0 rgba(0, 0, 0, 0.46), inset 0 1px 0 rgba(255, 255, 255, 0.18)"
                .to_string(),
            format!("rgba(40, 41, 52, {:.2})", cap_a),
            format!("rgba(255, 255, 255, {:.2})", rim_perim),
            format!(
                "0 6px 20px rgba(0, 0, 0, 0.36), inset 0 1px 0 rgba(255, 255, 255, {:.2}), inset 0 -1px 0 rgba(255, 255, 255, 0.07)",
                rim_top
            ),
            "rgba(255, 255, 255, 0.13)".to_string(),
            "#d5d8e2".to_string(),
            "rgba(17, 18, 24, 0.93)".to_string(),
            "#ffffff".to_string(),
            "rgba(244, 245, 249, 0.86)".to_string(),
            "rgba(255, 255, 255, 0.20)".to_string(),
            "rgba(255, 255, 255, 0.38)".to_string(),
            "#f6f7fb",
            "#a4a8b8",
            "#8b90a4",
        )
    };

    // Concentric Apple macOS Tahoe 26 corner curvature ramp
    let (r_card, r_tile, r_nav, r_rail) = match eff.radius_scale {
        StudioRadiusScale::Sharp => (14, 12, 10, 14),
        StudioRadiusScale::Balanced => (22, 18, 13, 20),
        StudioRadiusScale::Soft => (26, 22, 15, 24),
    };

    let row_pad_v = if compact { 10 } else { 13 };
    let row_min_h = if compact { 46 } else { 54 };
    let nav_pad_v = if compact { 5 } else { 7 };

    let accent_hex = &tokens.accent_hex;
    let accent_fg = tokens.accent_fg;
    let nav_active_fg = if is_light { accent_fg } else { "#ffffff" };
    let nav_active_bg_img = if is_light {
        "linear-gradient(180deg, rgba(255, 255, 255, 0.16), rgba(255, 255, 255, 0.0) 42%)"
            .to_string()
    } else {
        format!(
            "linear-gradient(180deg, rgba({}, {}, {}, 0.34), rgba({}, {}, {}, 0.16))",
            ar, ag, ab, ar, ag, ab
        )
    };
    let pill_hover_shadow = if is_light {
        "0 3px 12px rgba(15, 23, 42, 0.09), inset 0 1px 0 rgba(255, 255, 255, 1.0)".to_string()
    } else {
        "0 4px 16px rgba(0, 0, 0, 0.32), inset 0 1px 0 rgba(255, 255, 255, 0.36)".to_string()
    };
    let accent_soft = format!(
        "rgba({}, {}, {}, {:.2})",
        ar,
        ag,
        ab,
        if is_light { 0.12 } else { 0.20 }
    );
    let accent_soft_hover = format!(
        "rgba({}, {}, {}, {:.2})",
        ar,
        ag,
        ab,
        if is_light { 0.19 } else { 0.28 }
    );

    let dur_fast = (145.0 / eff.animation_speed.clamp(0.5, 2.0)).round() as u32;
    let dur_med = (210.0 / eff.animation_speed.clamp(0.5, 2.0)).round() as u32;
    let spring = "cubic-bezier(0.22, 1, 0.36, 1)";

    format!(
        r#"
/* ==========================================================================
 * SolarUI Settings v2 — Solar Glass (Part 2: Liquid Glass + Living Flow)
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

/* Clean Geometric Sans Display Headers (Zero Serif, Zero Dot-Matrix on Solar Glass) */
window.v2-window label.v2-page-title,
window.v2-window label.v2-page-title-serif,
.v2-page-title {{
    font-family: 'Google Sans Flex', 'DM Sans', 'Adwaita Sans', sans-serif;
    font-size: 26px;
    font-weight: 600;
    letter-spacing: -0.48px;
    color: {text_primary};
}}

window.v2-window label.v2-rail-title,
window.v2-window label.v2-rail-title-serif,
.v2-rail-title {{
    font-family: 'Google Sans Flex', 'DM Sans', 'Adwaita Sans', sans-serif;
    font-size: 20px;
    font-weight: 600;
    letter-spacing: -0.40px;
    color: {text_primary};
}}

/* Tabular Numerals for Technical Readouts */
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
    font-weight: 600;
    letter-spacing: 0.65px;
    color: {text_muted};
}}

/* ── macOS Tahoe 26 Floating Detached Liquid Glass Navigation Sidebar ────── */
.v2-rail {{
    background-color: {rail_bg};
    background-image: {glass_sheen};
    border: 1px solid {rail_border};
    border-radius: {r_rail}px;
    box-shadow: {rail_shadow};
    margin: 10px 0 10px 10px;
}}

button.v2-rail-profile-btn {{
    background-image: none;
    background-color: {capsule_bg};
    border: 1px solid {capsule_border};
    border-radius: {r_tile}px;
    box-shadow: {capsule_shadow};
    padding: 10px 12px;
    color: {text_primary};
    transition: background-color {dur_fast}ms ease, box-shadow {dur_fast}ms ease;
}}

button.v2-rail-profile-btn:hover {{
    background-color: {card_hover_bg};
}}

.v2-rail-profile-title {{
    font-size: 13.5px;
    font-weight: 600;
    letter-spacing: -0.15px;
    color: {text_primary};
}}

.v2-rail-profile-sub {{
    font-size: 11.5px;
    font-weight: 400;
    color: {text_secondary};
}}

/* Floating Liquid Glass Search Pill */
.v2-search-pill {{
    background-color: {recessed_bg};
    border: 1px solid {recessed_border};
    border-radius: 999px;
    padding: 2px 12px;
    min-height: 36px;
    transition: background-color {dur_fast}ms ease, box-shadow {dur_fast}ms ease, border-color {dur_fast}ms ease;
}}

.v2-search-pill:focus-within {{
    background-color: {capsule_bg};
    border-color: rgba({ar}, {ag}, {ab}, 0.55);
    box-shadow: 0 0 0 3px rgba({ar}, {ag}, {ab}, 0.16);
}}

entry.v2-search-entry {{
    background-color: transparent;
    border: none;
    box-shadow: none;
    color: {text_primary};
    font-size: 13.5px;
    min-height: 30px;
    padding: 0 4px;
}}

entry.v2-search-entry text placeholder {{
    color: {text_muted};
}}

.v2-search-kbd {{
    font-size: 10px;
    font-weight: 600;
    color: {text_muted};
    background-color: {recessed_bg};
    border: 1px solid {recessed_border};
    border-radius: 7px;
    padding: 2px 6px;
}}

.v2-rail-cat {{
    font-size: 11.5px;
    font-weight: 600;
    letter-spacing: 0.15px;
    color: {text_muted};
    margin: 12px 10px 4px 10px;
}}

button.v2-nav-btn {{
    background-image: none;
    background-color: transparent;
    border: 1px solid transparent;
    box-shadow: none;
    border-radius: {r_nav}px;
    padding: {nav_pad_v}px 9px;
    margin: 1px 0;
    color: {text_secondary};
    transition: background-color {dur_fast}ms {spring}, border-color {dur_fast}ms {spring}, box-shadow {dur_fast}ms {spring}, color {dur_fast}ms {spring};
}}

button.v2-nav-btn:hover {{
    background-color: {nav_hover_bg};
    color: {text_primary};
}}

button.v2-nav-btn.v2-nav-active {{
    background-image: {nav_active_bg_img};
    background-color: {nav_active_bg};
    border: 1px solid {nav_active_border};
    box-shadow: {nav_active_shadow};
    color: {nav_active_fg};
}}

.v2-nav-label {{
    font-size: 13.5px;
    font-weight: 400;
}}

button.v2-nav-btn.v2-nav-active .v2-nav-label {{
    font-weight: 600;
    color: {nav_active_fg};
}}

/* Hide Kinetic red pip under Solar Glass (active state is the refractive glass capsule) */
.v2-nav-ember-dot {{
    min-width: 0;
    min-height: 0;
    opacity: 0;
}}

/* ── Right Calm Content Canvas + Floating Liquid Glass Toolbar Capsules ──── */
.v2-canvas-wrap {{
    background-color: transparent;
}}

.v2-topbar {{
    background-color: transparent;
    border: none;
    padding: 12px 24px 8px 24px;
}}

/* Unified Liquid Glass Back/Forward Capsule (`lg_design_04.jpg` & `hig_mat_01_light.jpg`) */
.v2-nav-capsule {{
    background-color: {capsule_bg};
    background-image: {glass_sheen};
    border: 1px solid {capsule_border};
    border-radius: 999px;
    box-shadow: {capsule_shadow};
    padding: 2px;
}}

.v2-nav-capsule button.v2-circle-btn {{
    background-color: transparent;
    border: none;
    box-shadow: none;
    min-width: 28px;
    min-height: 28px;
}}

.v2-nav-capsule button.v2-circle-btn:hover {{
    background-color: {nav_hover_bg};
}}

button.v2-circle-btn {{
    background-image: none;
    background-color: {capsule_bg};
    border: 1px solid {capsule_border};
    box-shadow: {capsule_shadow};
    border-radius: 999px;
    min-width: 32px;
    min-height: 32px;
    padding: 0;
    color: {text_primary};
    transition: background-color {dur_fast}ms ease;
}}

button.v2-circle-btn:hover {{
    background-color: {card_hover_bg};
}}

button.v2-circle-btn:disabled {{
    opacity: 0.36;
}}

.v2-breadcrumb-chip {{
    font-size: 12px;
    font-weight: 500;
    color: {text_secondary};
    background-color: {capsule_bg};
    border: 1px solid {capsule_border};
    box-shadow: {capsule_shadow};
    border-radius: 999px;
    padding: 5px 13px;
}}

.v2-win-capsule {{
    background-color: {capsule_bg};
    background-image: {glass_sheen};
    border: 1px solid {capsule_border};
    border-radius: 999px;
    box-shadow: {capsule_shadow};
    padding: 2px;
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
    color: {win_ctrl_fg};
    transition: background-color {dur_fast}ms ease, color {dur_fast}ms ease;
}}

button.v2-win-btn:hover {{
    background-color: {win_ctrl_hover};
    color: {text_primary};
}}

button.v2-win-btn.v2-win-close:hover {{
    background-color: rgba(239, 68, 68, 0.90);
    color: #ffffff;
}}

/* ── Page Headers & Calm Section Labels ──────────────────────────────────── */
.v2-page-subtitle {{
    font-size: 13px;
    font-weight: 400;
    color: {text_secondary};
}}

.v2-section-title {{
    font-size: 13px;
    font-weight: 600;
    letter-spacing: -0.05px;
    color: {text_primary};
    opacity: 0.90;
    margin: 12px 6px 4px 6px;
}}

/* ── Apple HIG Content Layer: Calm Luminous Frosted Glass Cards ──────────── */
.v2-card {{
    background-color: {card_bg};
    background-image: {glass_sheen};
    border: 1px solid {card_border};
    border-radius: {r_card}px;
    box-shadow: {card_shadow};
    padding: 4px 0;
}}

.v2-card-padded {{
    background-color: {card_bg};
    background-image: {glass_sheen};
    border: 1px solid {card_border};
    border-radius: {r_card}px;
    box-shadow: {card_shadow};
    padding: 18px 20px;
}}

/* Optical telemetry / hero container (NO dot-matrix backdrop on Solar Glass!) */
.v2-dot-grid-card {{
    background-color: {card_bg};
    background-image: {glass_sheen};
    border: 1px solid {card_border};
    border-radius: {r_card}px;
    box-shadow: {card_shadow};
    padding: 18px 20px;
}}

.v2-bento-tile,
.v2-bento-toggle {{
    background-color: {card_bg};
    background-image: {glass_sheen};
    border: 1px solid {card_border};
    border-radius: {r_tile}px;
    box-shadow: {card_shadow};
    padding: 16px 18px;
    transition: background-color {dur_fast}ms ease, box-shadow {dur_fast}ms ease;
}}

.v2-bento-toggle:hover,
.v2-bento-tile:hover {{
    background-color: {card_hover_bg};
}}

.v2-bento-icon {{
    color: {accent_hex};
}}

/* Modular Design Language Pack Selector Cards */
button.v2-pack-card {{
    background-image: {glass_sheen};
    background-color: {card_bg};
    border: 1px solid {card_border};
    border-radius: {r_tile}px;
    box-shadow: {card_shadow};
    padding: 16px;
    color: {text_primary};
    transition: background-color {dur_fast}ms ease, border-color {dur_fast}ms ease, box-shadow {dur_fast}ms ease;
}}

button.v2-pack-card:hover {{
    background-color: {card_hover_bg};
    border-color: rgba({ar}, {ag}, {ab}, 0.45);
}}

button.v2-pack-card.v2-pack-active {{
    background-color: {card_hover_bg};
    border: 1.5px solid {accent_hex};
    box-shadow: 0 0 0 1px rgba({ar}, {ag}, {ab}, 0.28), 0 8px 26px rgba({ar}, {ag}, {ab}, 0.16), {card_shadow};
}}

button.v2-pack-card:disabled {{
    opacity: 0.50;
}}

/* Solar Glass Part 2 — Luminous Liquid Glass Preview Stage & Tiles */
.v2-preview-hero-card {{
    background-image: {glass_sheen};
    background-color: {card_bg};
    border: 1px solid {card_border};
    border-radius: {r_card}px;
    box-shadow: 0 12px 34px rgba({ar}, {ag}, {ab}, 0.12), {card_shadow};
    padding: 18px;
}}

button.v2-preview-tile {{
    background-image: {glass_sheen};
    background-color: {card_bg};
    border: 1px solid {card_border};
    border-radius: {r_tile}px;
    box-shadow: {card_shadow};
    padding: 9px;
    color: {text_primary};
    transition: background-color {dur_fast}ms ease, border-color {dur_fast}ms ease, box-shadow {dur_fast}ms ease;
}}

button.v2-preview-tile:hover {{
    background-color: {card_hover_bg};
    border-color: rgba({ar}, {ag}, {ab}, 0.48);
}}

button.v2-preview-tile.v2-preview-tile-active {{
    background-color: {card_hover_bg};
    border: 1.5px solid {accent_hex};
    box-shadow: 0 0 0 1px rgba({ar}, {ag}, {ab}, 0.30), 0 8px 24px rgba({ar}, {ag}, {ab}, 0.18), {card_shadow};
}}

button.v2-variant-chip {{
    background-image: {glass_sheen};
    background-color: {recessed_bg};
    border: 1px solid {card_border};
    border-radius: 999px;
    padding: 5px 13px;
    color: {text_secondary};
    font-size: 11px;
    font-weight: 600;
    transition: background-color {dur_fast}ms ease, border-color {dur_fast}ms ease, color {dur_fast}ms ease;
}}

button.v2-variant-chip:hover {{
    background-color: {card_hover_bg};
    border-color: rgba({ar}, {ag}, {ab}, 0.45);
    color: {text_primary};
}}

button.v2-variant-chip.v2-variant-active {{
    background-color: {accent_soft};
    border-color: {accent_hex};
    color: {accent_hex};
}}

.v2-status-live-pill {{
    background-color: {accent_soft};
    border: 1px solid rgba({ar}, {ag}, {ab}, 0.34);
    border-radius: 999px;
    padding: 4px 10px;
}}

.v2-status-live-pill .v2-micro-label {{
    color: {accent_hex};
}}

/* ── Row Layout & Leading-Offset Optical Hairlines ───────────────────────── */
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
    font-size: 14px;
    font-weight: 500;
    color: {text_primary};
}}

.v2-row-sub {{
    font-size: 12.5px;
    font-weight: 400;
    color: {text_secondary};
}}

.v2-row-val {{
    font-size: 13.5px;
    font-weight: 500;
    color: {text_secondary};
}}

.v2-chevron {{
    color: {text_muted};
    opacity: 0.72;
}}

.v2-hairline {{
    background-color: {hairline_color};
    min-height: 1px;
    margin: 0 18px;
}}

.v2-hairline-inset {{
    background-color: {hairline_color};
    min-height: 1px;
    margin: 0 18px 0 60px;
}}

/* ── Apple WWDC25 HIG Elongated Capsule Liquid Glass Switch ──────────────── */
switch.v2-switch {{
    background-image: none;
    background-color: {switch_off_bg};
    border: 1px solid {switch_off_border};
    border-radius: 999px;
    min-width: 64px;
    min-height: 26px;
    padding: 2px;
    box-shadow: inset 0 1px 2px rgba(0, 0, 0, 0.16);
    transition: background-color {dur_fast}ms ease, border-color {dur_fast}ms ease, box-shadow {dur_fast}ms ease;
}}

switch.v2-switch > slider {{
    background-image: none;
    background-color: {switch_thumb_bg};
    border: 1px solid rgba(255, 255, 255, 0.92);
    border-radius: 999px;
    min-width: 30px;
    min-height: 20px;
    box-shadow: {switch_thumb_shadow};
    transition: background-color {dur_fast}ms ease, box-shadow {dur_fast}ms ease;
}}

switch.v2-switch:checked {{
    background-color: {accent_hex};
    border-color: rgba(255, 255, 255, 0.30);
    box-shadow: 0 2px 10px rgba({ar}, {ag}, {ab}, 0.34), inset 0 1px 0 rgba(255, 255, 255, 0.36);
}}

switch.v2-switch:checked > slider {{
    background-color: #ffffff;
}}

/* ── Apple WWDC25 HIG Wide Glossy Capsule Liquid Glass Slider ────────────── */
scale.v2-scale {{
    padding: 10px 4px;
}}

scale.v2-scale trough {{
    background-image: none;
    background-color: {slider_track_bg};
    border: none;
    border-radius: 999px;
    min-height: 6px;
}}

scale.v2-scale trough highlight {{
    background-image: none;
    background-color: {accent_hex};
    border-radius: 999px;
    min-height: 6px;
}}

scale.v2-scale trough slider {{
    background-image: none;
    background-color: {slider_thumb_bg};
    border: 1px solid {slider_thumb_border};
    border-radius: 999px;
    min-width: 28px;
    min-height: 18px;
    margin: -7px 0;
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.28), inset 0 1px 0 rgba(255, 255, 255, 1.0);
    transition: box-shadow {dur_fast}ms ease, transform {dur_fast}ms ease;
}}

scale.v2-scale trough slider:hover {{
    box-shadow: 0 3px 12px rgba({ar}, {ag}, {ab}, 0.40), 0 0 0 3px rgba({ar}, {ag}, {ab}, 0.16), inset 0 1px 0 rgba(255, 255, 255, 1.0);
}}

/* ── Floating Liquid Glass Segmented Pill Controls ───────────────────────── */
.v2-seg-track {{
    background-color: {seg_track_bg};
    border: 1px solid {capsule_border};
    border-radius: 999px;
    padding: 3px;
    box-shadow: inset 0 1px 2px rgba(0, 0, 0, 0.12);
}}

button.v2-seg-btn {{
    background-image: none;
    background-color: transparent;
    border: 1px solid transparent;
    box-shadow: none;
    border-radius: 999px;
    padding: 5px 14px;
    font-size: 12.5px;
    font-weight: 500;
    color: {text_secondary};
    transition: background-color {dur_fast}ms ease, border-color {dur_fast}ms ease, color {dur_fast}ms ease, box-shadow {dur_fast}ms ease;
}}

button.v2-seg-btn:hover {{
    color: {text_primary};
}}

button.v2-seg-btn.v2-seg-active {{
    background-image: none;
    background-color: {seg_active_bg};
    border: 1px solid {seg_active_border};
    color: {text_primary};
    font-weight: 600;
    box-shadow: {seg_active_shadow};
}}

/* ── Action Pill Buttons & Chips (Liquid Glass Specular Capsules) ────────── */
button.v2-pill-btn {{
    background-image: none;
    background-color: {pill_sec_bg};
    border: 1px solid {pill_sec_border};
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.24), inset 0 -1px 0 rgba(255, 255, 255, 0.06);
    border-radius: 999px;
    padding: 7px 16px;
    font-size: 13px;
    font-weight: 500;
    color: {text_primary};
    transition: background-color {dur_fast}ms {spring}, box-shadow {dur_fast}ms {spring};
}}

button.v2-pill-btn:hover {{
    background-color: {pill_sec_hover_bg};
    box-shadow: {pill_hover_shadow};
}}

button.v2-pill-accent {{
    background-image: none;
    background-color: {accent_soft};
    border: 1px solid rgba({ar}, {ag}, {ab}, 0.36);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.26);
    border-radius: 999px;
    padding: 7px 16px;
    font-size: 13px;
    font-weight: 600;
    color: {accent_hex};
    transition: background-color {dur_fast}ms {spring}, box-shadow {dur_fast}ms {spring};
}}

button.v2-pill-accent:hover {{
    background-color: {accent_soft_hover};
    box-shadow: 0 3px 12px rgba({ar}, {ag}, {ab}, 0.22), inset 0 1px 0 rgba(255, 255, 255, 0.34);
}}

button.v2-pill-primary {{
    background-image: linear-gradient(180deg, rgba(255, 255, 255, 0.15), rgba(255, 255, 255, 0.0) 42%);
    background-color: {accent_hex};
    border: 1px solid rgba(255, 255, 255, 0.28);
    border-radius: 999px;
    padding: 8px 18px;
    font-size: 13px;
    font-weight: 600;
    color: {accent_fg};
    box-shadow: 0 4px 16px rgba({ar}, {ag}, {ab}, 0.34), inset 0 1px 0 rgba(255, 255, 255, 0.38);
    transition: opacity {dur_fast}ms {spring}, box-shadow {dur_fast}ms {spring};
}}

button.v2-pill-primary:hover {{
    opacity: 0.94;
    box-shadow: 0 6px 20px rgba({ar}, {ag}, {ab}, 0.42), inset 0 1px 0 rgba(255, 255, 255, 0.42);
}}

button.v2-pill-danger {{
    background-image: none;
    background-color: rgba(239, 68, 68, 0.16);
    border: 1px solid rgba(239, 68, 68, 0.34);
    box-shadow: none;
    border-radius: 999px;
    padding: 7px 16px;
    font-size: 13px;
    font-weight: 600;
    color: #ef4444;
    transition: background-color {dur_fast}ms ease;
}}

button.v2-pill-danger:hover {{
    background-color: rgba(239, 68, 68, 0.26);
}}

.v2-chip {{
    font-size: 11.5px;
    font-weight: 600;
    border-radius: 999px;
    padding: 4px 10px;
    background-color: {recessed_bg};
    border: 1px solid {recessed_border};
    color: {text_secondary};
}}

.v2-chip-accent {{
    font-size: 11.5px;
    font-weight: 600;
    border-radius: 999px;
    padding: 4px 10px;
    background-color: {accent_soft};
    border: 1px solid rgba({ar}, {ag}, {ab}, 0.30);
    color: {accent_hex};
}}

.v2-chip-ok {{
    font-size: 11.5px;
    font-weight: 600;
    border-radius: 999px;
    padding: 4px 10px;
    background-color: rgba(16, 185, 129, 0.16);
    border: 1px solid rgba(16, 185, 129, 0.30);
    color: #10b981;
}}

.v2-chip-warn {{
    font-size: 11.5px;
    font-weight: 600;
    border-radius: 999px;
    padding: 4px 10px;
    background-color: rgba(245, 158, 11, 0.16);
    border: 1px solid rgba(245, 158, 11, 0.30);
    color: #f59e0b;
}}

.v2-chip-danger {{
    font-size: 11.5px;
    font-weight: 600;
    border-radius: 999px;
    padding: 4px 10px;
    background-color: rgba(239, 68, 68, 0.16);
    border: 1px solid rgba(239, 68, 68, 0.30);
    color: #ef4444;
}}

/* ── Choice Tiles, Mode Cards & Swatches ─────────────────────────────────── */
button.v2-choice-card {{
    background-image: none;
    background-color: {card_bg};
    border: 1px solid {card_border};
    border-radius: {r_tile}px;
    box-shadow: {card_shadow};
    padding: 12px;
    color: {text_primary};
    transition: background-color {dur_fast}ms ease, border-color {dur_fast}ms ease, box-shadow {dur_fast}ms ease;
}}

button.v2-choice-card:hover {{
    background-color: {card_hover_bg};
    border-color: rgba({ar}, {ag}, {ab}, 0.42);
}}

button.v2-choice-card.v2-choice-active {{
    border: 1.5px solid {accent_hex};
    box-shadow: 0 0 0 1px rgba({ar}, {ag}, {ab}, 0.25), 0 6px 20px rgba({ar}, {ag}, {ab}, 0.16), {card_shadow};
}}

button.v2-mode-col {{
    background-image: none;
    background-color: transparent;
    border: 1px solid transparent;
    box-shadow: none;
    border-radius: {r_tile}px;
    padding: 14px 10px;
    color: {text_primary};
    transition: background-color {dur_fast}ms ease, border-color {dur_fast}ms ease;
}}

button.v2-mode-col:hover {{
    background-color: {nav_hover_bg};
    border-color: {capsule_border};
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

/* ── Floating Liquid Glass Popovers (`hig_mat_01_light.jpg` menu aesthetic) ─ */
popover.v2-popover > contents {{
    background-color: {popover_bg};
    border: 1px solid {popover_border};
    border-radius: 22px;
    box-shadow: {popover_shadow};
    color: {text_primary};
    padding: 8px;
}}

button.v2-pop-item {{
    background-image: none;
    background-color: transparent;
    border: none;
    box-shadow: none;
    border-radius: 12px;
    padding: 9px 12px;
    color: {text_primary};
    transition: background-color {dur_fast}ms ease;
}}

button.v2-pop-item:hover {{
    background-color: {nav_hover_bg};
}}

button.v2-pop-item.v2-pop-selected {{
    background-color: {accent_soft};
}}

/* ── Text Inputs & Keycaps ───────────────────────────────────────────────── */
entry.v2-input,
passwordentry.v2-input {{
    background-color: {recessed_bg};
    border: 1px solid {recessed_border};
    border-radius: 12px;
    padding: 7px 12px;
    color: {text_primary};
    font-size: 13.5px;
    box-shadow: none;
}}

entry.v2-input:focus-within,
passwordentry.v2-input:focus-within {{
    border-color: {accent_hex};
    box-shadow: 0 0 0 3px rgba({ar}, {ag}, {ab}, 0.16);
}}

.v2-keycap {{
    background-color: {keycap_bg};
    border: 1px solid {capsule_border};
    border-radius: 8px;
    padding: 4px 10px;
    font-size: 11.5px;
    font-weight: 600;
    color: {text_primary};
    box-shadow: {keycap_shadow};
}}

/* ── Solar Glass About Hero Typography & Floating Liquid Glass Pills ─────── */
.v2-glass-hero-brand {{
    font-size: 28px;
    font-weight: 700;
    letter-spacing: -0.6px;
    color: {hero_fg};
}}

.v2-glass-hero-ver {{
    font-size: 14px;
    font-weight: 500;
    color: {hero_sub_fg};
}}

.v2-glass-hero-pill {{
    font-size: 12px;
    font-weight: 600;
    color: {hero_fg};
    background-color: {hero_pill_bg};
    border: 1px solid {hero_pill_border};
    border-radius: 999px;
    padding: 5px 15px;
    box-shadow: 0 4px 14px rgba(0, 0, 0, 0.16), inset 0 1px 0 rgba(255, 255, 255, 0.44);
}}

.v2-hero-num {{
    font-size: 36px;
    font-weight: 700;
    letter-spacing: -1.1px;
    color: {text_primary};
}}

/* ── SystemUI Reload Curtain ─────────────────────────────────────────────── */
.v2-systemui-curtain {{
    background-color: {curtain_bg};
}}

/* ── Scrollbar Polish ────────────────────────────────────────────────────── */
scrollbar {{
    background-color: transparent;
}}

scrollbar slider {{
    background-color: {recessed_hover_bg};
    border-radius: 999px;
    min-width: 5px;
    min-height: 28px;
}}

/* ── FluidCloud Toast Pill (Liquid Glass Capsule) ────────────────────────── */
.lf-fluid-cloud {{
    background-color: {popover_bg};
    border: 1px solid {popover_border};
    border-radius: 999px;
    padding: 9px 18px;
    box-shadow: {popover_shadow};
    transition: opacity {dur_med}ms ease;
}}

.lf-cloud-dot {{
    min-width: 8px;
    min-height: 8px;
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

/* ── G2 Squircle Glass Icon & Disabled Preview Well Styling ──────────────── */
image.v2-badge-icon {{
    color: #ffffff;
    -gtk-icon-shadow: 0 1px 2px rgba(0, 0, 0, 0.24);
}}

.v2-icon-well {{
    background-color: {recessed_bg};
    border: 1px solid {recessed_border};
    border-radius: 12px;
    color: {text_secondary};
}}

image.v2-kinetic-icon-mono {{
    color: {text_secondary};
}}

/* ── PerformanceProfile::Legacy Complete Reduced-Motion & Opaque Gate ────── */
window.v2-reduced-motion {{
    background-color: {win_opaque_bg};
    background-image: none;
}}

window.v2-reduced-motion .v2-rail {{
    background-color: {rail_opaque_bg};
    background-image: none;
}}

window.v2-reduced-motion .v2-card,
window.v2-reduced-motion .v2-card-padded,
window.v2-reduced-motion .v2-dot-grid-card,
window.v2-reduced-motion .v2-preview-hero-card,
window.v2-reduced-motion .v2-bento-tile,
window.v2-reduced-motion .v2-bento-toggle,
window.v2-reduced-motion button.v2-pack-card,
window.v2-reduced-motion button.v2-preview-tile,
window.v2-reduced-motion button.v2-variant-chip:not(.v2-variant-active),
window.v2-reduced-motion button.v2-choice-card,
window.v2-reduced-motion button.v2-rail-profile-btn,
window.v2-reduced-motion .v2-breadcrumb-chip,
window.v2-reduced-motion button.v2-circle-btn,
window.v2-reduced-motion button.v2-pill-btn,
window.v2-reduced-motion .v2-nav-capsule,
window.v2-reduced-motion .v2-win-capsule {{
    background-color: {card_opaque_bg};
    background-image: none;
}}

/* ── Circle to Search Inline Tutorial Video Card ─────────────────────────── */
.v2-tutorial-frame {{
    background-color: #09090b;
    border: 1px solid {card_border};
    border-radius: 15px;
    box-shadow: 0 8px 22px rgba(0, 0, 0, 0.24);
}}
.v2-tutorial-badge {{
    font-family: 'JetBrains Mono', 'Adwaita Mono', monospace;
    font-size: 9.5px;
    font-weight: 700;
    letter-spacing: 0.6px;
    color: #f5f5f5;
    background-color: rgba(8, 8, 12, 0.76);
    border: 1px solid rgba(255, 255, 255, 0.20);
    border-radius: 999px;
    padding: 3px 9px;
}}
button.v2-tutorial-ctrl-btn {{
    background-image: none;
    background-color: rgba(8, 8, 12, 0.76);
    border: 1px solid rgba(255, 255, 255, 0.22);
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
    font-size: 11px;
    color: {text_secondary};
}}
.v2-mp-toggle-box {{
    background-color: {recessed_bg};
    border: 1px solid {recessed_border};
    border-radius: 14px;
    padding: 10px 13px;
}}

window.v2-reduced-motion button.v2-nav-btn.v2-nav-active,
window.v2-reduced-motion button.v2-pill-primary {{
    background-image: none;
}}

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
        win_opaque_bg = win_opaque_bg,
        canvas_bg_img = canvas_bg_img,
        glass_sheen = glass_sheen,
        rail_bg = rail_bg,
        rail_opaque_bg = rail_opaque_bg,
        rail_border = rail_border,
        rail_shadow = rail_shadow,
        card_bg = card_bg,
        card_opaque_bg = card_opaque_bg,
        card_border = card_border,
        card_shadow = card_shadow,
        card_hover_bg = card_hover_bg,
        recessed_bg = recessed_bg,
        recessed_border = recessed_border,
        recessed_hover_bg = recessed_hover_bg,
        nav_active_bg = nav_active_bg,
        nav_active_bg_img = nav_active_bg_img,
        nav_active_fg = nav_active_fg,
        nav_active_border = nav_active_border,
        nav_active_shadow = nav_active_shadow,
        nav_hover_bg = nav_hover_bg,
        pill_hover_shadow = pill_hover_shadow,
        spring = spring,
        hairline_color = hairline_color,
        seg_track_bg = seg_track_bg,
        seg_active_bg = seg_active_bg,
        seg_active_border = seg_active_border,
        seg_active_shadow = seg_active_shadow,
        popover_bg = popover_bg,
        popover_border = popover_border,
        popover_shadow = popover_shadow,
        switch_off_bg = switch_off_bg,
        switch_off_border = switch_off_border,
        switch_thumb_bg = switch_thumb_bg,
        switch_thumb_shadow = switch_thumb_shadow,
        slider_track_bg = slider_track_bg,
        slider_thumb_bg = slider_thumb_bg,
        slider_thumb_border = slider_thumb_border,
        pill_sec_bg = pill_sec_bg,
        pill_sec_border = pill_sec_border,
        pill_sec_hover_bg = pill_sec_hover_bg,
        keycap_bg = keycap_bg,
        keycap_shadow = keycap_shadow,
        capsule_bg = capsule_bg,
        capsule_border = capsule_border,
        capsule_shadow = capsule_shadow,
        win_ctrl_hover = win_ctrl_hover,
        win_ctrl_fg = win_ctrl_fg,
        curtain_bg = curtain_bg,
        hero_fg = hero_fg,
        hero_sub_fg = hero_sub_fg,
        hero_pill_bg = hero_pill_bg,
        hero_pill_border = hero_pill_border,
        text_primary = text_primary,
        text_secondary = text_secondary,
        text_muted = text_muted,
        r_card = r_card,
        r_tile = r_tile,
        r_nav = r_nav,
        r_rail = r_rail,
        row_pad_v = row_pad_v,
        row_min_h = row_min_h,
        nav_pad_v = nav_pad_v,
        accent_hex = accent_hex,
        accent_fg = accent_fg,
        accent_soft = accent_soft,
        accent_soft_hover = accent_soft_hover,
        ar = ar,
        ag = ag,
        ab = ab,
        dur_fast = dur_fast,
        dur_med = dur_med,
    )
}
