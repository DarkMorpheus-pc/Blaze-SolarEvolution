// ==============================================================================
// Blaze AI Motion — Native GTK4 Dynamic Dark Theme Engine & Real Usage Analytics
// - Exact dark palettes, accent swatches, geometry radii, border contrast & density
//   tokens matching the Blaze AI Motion Studio design language
// - Live CSS hot-swapping via a single display CssProvider (zero restart needed)
// - Native Cairo Blaze AI Motion geometric brand mark + 52-week real usage heatmap
// - Real local session/message/token computation from ~/.local/share/solarui/blazeai
// ==============================================================================

use crate::blazeai::{BlazeAiSecrets, ChatMessage, ChatRole, LocalMemoryStore};
use chrono::{DateTime, Datelike, Duration as ChronoDuration, Local, NaiveDate};
use gtk4::gdk;
use gtk4::prelude::*;
use gtk4::{CssProvider, DrawingArea};
use solar_common::{
    t, ui_lang, BlazeAiProvider, OmnibarConfig, StudioDensityMode, StudioRadiusScale,
    StudioThemeConfig, StudioThemePreset,
};
use std::collections::HashMap;
use std::fs;
use std::rc::Rc;

#[derive(Debug, Clone, Copy)]
pub struct StudioPalette {
    pub shell: &'static str,
    pub canvas: &'static str,
    pub elevated: &'static str,
    pub hover: &'static str,
    pub input: &'static str,
    pub text_primary: &'static str,
    pub text_secondary: &'static str,
    pub text_muted: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct StudioAccentSwatch {
    pub id: &'static str,
    pub name_tr: &'static str,
    pub name_en: &'static str,
    pub hex: &'static str,
}

impl StudioAccentSwatch {
    pub fn display_name(&self) -> &'static str {
        t(self.name_tr, self.name_en)
    }
}

pub const STUDIO_ACCENT_SWATCHES: &[StudioAccentSwatch] = &[
    StudioAccentSwatch {
        id: "ice-blue",
        name_tr: "Buz Mavi",
        name_en: "Ice Blue",
        hex: "#38bdf8",
    },
    StudioAccentSwatch {
        id: "silver-frost",
        name_tr: "Gümüş Beyaz",
        name_en: "Silver Frost",
        hex: "#e4e4e7",
    },
    StudioAccentSwatch {
        id: "amber-forge",
        name_tr: "Kehribar",
        name_en: "Amber Forge",
        hex: "#f59e0b",
    },
    StudioAccentSwatch {
        id: "emerald-pulse",
        name_tr: "Zümrüt",
        name_en: "Emerald Pulse",
        hex: "#10b981",
    },
    StudioAccentSwatch {
        id: "rust-ember",
        name_tr: "Rust Mercan",
        name_en: "Rust Ember",
        hex: "#f97316",
    },
    StudioAccentSwatch {
        id: "cobalt-iris",
        name_tr: "Kobalt",
        name_en: "Cobalt Iris",
        hex: "#6366f1",
    },
];

pub fn studio_preset_description(preset: StudioThemePreset) -> &'static str {
    match preset {
        StudioThemePreset::AntigravityObsidian => t(
            "Saf koyu tuval ve nötr grafit kenar çubuğu dengesi",
            "Pure dark canvas balanced with a neutral graphite sidebar",
        ),
        StudioThemePreset::GlassCodeGraphite => t(
            "İnce yarı saydam katmanlar ve yumuşak grafit kontrast",
            "Subtle translucent layers with soft graphite contrast",
        ),
        StudioThemePreset::MidnightSlate => t(
            "Soğuk arduvaz alt tonlu yüksek okunabilirlikli gece teması",
            "High-readability night palette with cool slate undertones",
        ),
        StudioThemePreset::PureOled => t(
            "AMOLED ekranlar için sıfır ışık sızıntılı derin siyah yüzey",
            "Zero-glow true black surfaces crafted for OLED displays",
        ),
        StudioThemePreset::WarmCarbon => t(
            "Göz yorgunluğunu azaltan sıcak antrasit ve kömür dokusu",
            "Warm anthracite and charcoal surfaces to reduce eye strain",
        ),
    }
}

pub fn studio_radius_label(scale: StudioRadiusScale) -> &'static str {
    match scale {
        StudioRadiusScale::Sharp => t("Keskin", "Sharp"),
        StudioRadiusScale::Balanced => t("Dengeli", "Balanced"),
        StudioRadiusScale::Soft => t("Yumuşak", "Soft"),
    }
}

pub fn studio_density_label(mode: StudioDensityMode) -> &'static str {
    match mode {
        StudioDensityMode::Comfortable => t("Rahat", "Comfortable"),
        StudioDensityMode::Compact => t("Kompakt", "Compact"),
    }
}

pub fn palette_for_preset(preset: StudioThemePreset) -> StudioPalette {
    match preset {
        StudioThemePreset::AntigravityObsidian => StudioPalette {
            shell: "#101012",
            canvas: "#08080a",
            elevated: "#141417",
            hover: "#1c1c21",
            input: "#111114",
            text_primary: "#f4f4f5",
            text_secondary: "#a1a1aa",
            text_muted: "#71717a",
        },
        StudioThemePreset::GlassCodeGraphite => StudioPalette {
            shell: "#141519",
            canvas: "#0d0e11",
            elevated: "#191b20",
            hover: "#22252c",
            input: "#15171c",
            text_primary: "#f1f3f7",
            text_secondary: "#9ea4b0",
            text_muted: "#6c7280",
        },
        StudioThemePreset::MidnightSlate => StudioPalette {
            shell: "#0d1117",
            canvas: "#070a0f",
            elevated: "#131923",
            hover: "#1b2432",
            input: "#10151e",
            text_primary: "#edf2f7",
            text_secondary: "#94a3b8",
            text_muted: "#64748b",
        },
        StudioThemePreset::PureOled => StudioPalette {
            shell: "#050506",
            canvas: "#000000",
            elevated: "#0c0c0e",
            hover: "#16161a",
            input: "#09090b",
            text_primary: "#fafafa",
            text_secondary: "#a1a1aa",
            text_muted: "#6b6b73",
        },
        StudioThemePreset::WarmCarbon => StudioPalette {
            shell: "#131211",
            canvas: "#0b0a09",
            elevated: "#191715",
            hover: "#23201d",
            input: "#151311",
            text_primary: "#f5f3ef",
            text_secondary: "#a8a29e",
            text_muted: "#78716c",
        },
    }
}

pub fn normalize_hex_color(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches('#');
    if trimmed.len() == 6 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return format!("#{}", trimmed.to_ascii_lowercase());
    }
    if trimmed.len() == 3 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        let mut out = String::from("#");
        for ch in trimmed.chars() {
            out.push(ch.to_ascii_lowercase());
            out.push(ch.to_ascii_lowercase());
        }
        return out;
    }
    "#38bdf8".to_string()
}

pub fn parse_hex_u8(hex: &str) -> (u8, u8, u8) {
    let norm = normalize_hex_color(hex);
    let r = u8::from_str_radix(&norm[1..3], 16).unwrap_or(56);
    let g = u8::from_str_radix(&norm[3..5], 16).unwrap_or(189);
    let b = u8::from_str_radix(&norm[5..7], 16).unwrap_or(248);
    (r, g, b)
}

pub fn contrasting_fg_for_hex(hex: &str) -> &'static str {
    let (r, g, b) = parse_hex_u8(hex);
    let lum = (0.299 * (r as f64) + 0.587 * (g as f64) + 0.114 * (b as f64)) / 255.0;
    if lum > 0.58 {
        "#09090b"
    } else {
        "#fafafa"
    }
}

/// Generates complete live GTK4 CSS for the Blaze AI Motion Full AI Studio shell, views,
/// double-shell composer deck, settings modal, and command palette.
pub fn generate_studio_gtk4_css(cfg: &StudioThemeConfig) -> String {
    let p = palette_for_preset(cfg.preset);
    let accent = normalize_hex_color(&cfg.accent_hex);
    let (ar, ag, ab) = parse_hex_u8(&accent);
    let accent_fg = contrasting_fg_for_hex(&accent);
    let (r_win, r_card, r_ctrl) = cfg.radius_scale.radii_px();
    let r_tray = r_card + 6;
    let r_inner = r_card + 2;

    let contrast = cfg.border_contrast.clamp(10, 100) as f64;
    let subtle_alpha = 0.04 + (contrast / 100.0) * 0.09;
    let strong_alpha = 0.09 + (contrast / 100.0) * 0.16;
    let border_subtle = format!("rgba(255, 255, 255, {:.3})", subtle_alpha);
    let border_strong = format!("rgba(255, 255, 255, {:.3})", strong_alpha);
    let accent_soft = format!("rgba({}, {}, {}, 0.14)", ar, ag, ab);
    let accent_border = format!("rgba({}, {}, {}, 0.38)", ar, ag, ab);

    let (pad_card, pad_inner, base_font) = match cfg.density {
        StudioDensityMode::Compact => ("12px 14px", "10px 12px", "13px"),
        StudioDensityMode::Comfortable => ("16px 18px", "12px 14px", "14px"),
    };

    format!(
        r#"/* Blaze AI Motion — Live GTK4 Dark Theme ({preset}) */
@define-color studio_shell {shell};
@define-color studio_canvas {canvas};
@define-color studio_elevated {elevated};
@define-color studio_hover {hover};
@define-color studio_input {input};
@define-color studio_accent {accent};
@define-color studio_accent_fg {accent_fg};
@define-color studio_text_primary {tp};
@define-color studio_text_secondary {ts};
@define-color studio_text_muted {tm};

.studio-shell-window {{
    background-color: {shell};
    background-image: none;
    color: {tp};
    border: 1px solid {border_subtle};
    border-radius: {r_win}px;
    padding: 0px;
    font-family: "DM Sans", "Adwaita Sans", "Noto Sans", sans-serif;
    font-variation-settings: "opsz" 14;
    font-size: {base_font};
    letter-spacing: 0.08px;
}}

.studio-shell-window popover,
.studio-shell-window dropdown,
.studio-modal-window popover,
.studio-modal-window dropdown {{
    font-family: "DM Sans", "Adwaita Sans", "Noto Sans", sans-serif;
    font-variation-settings: "opsz" 14;
}}

.studio-topbar {{
    background-color: {shell};
    background-image: none;
    padding: 8px 14px;
    min-height: 48px;
}}

.studio-brand-title {{
    color: {tp};
    font-family: "Plus Jakarta Sans", "DM Sans", "Adwaita Sans", sans-serif;
    font-size: 14px;
    font-weight: 600;
    letter-spacing: -0.25px;
}}

.studio-breadcrumb {{
    color: {tm};
    font-size: 13px;
    font-weight: 400;
}}

.studio-topbar-btn {{
    background-color: transparent;
    background-image: none;
    color: {ts};
    border: 1px solid transparent;
    border-radius: {r_ctrl}px;
    padding: 5px 7px;
    min-width: 28px;
    min-height: 28px;
    box-shadow: none;
    transition: background-color 160ms cubic-bezier(0.16, 1, 0.3, 1), color 160ms ease, border-color 160ms ease;
}}

.studio-topbar-btn:hover {{
    background-color: {hover};
    color: {tp};
}}

.studio-topbar-btn:disabled {{
    opacity: 0.35;
}}

.studio-persona-pill {{
    background-color: transparent;
    background-image: none;
    color: {ts};
    border: 1px solid transparent;
    border-radius: {r_ctrl}px;
    padding: 4px 10px;
    min-height: 30px;
    font-size: 12.5px;
    font-weight: 500;
    box-shadow: none;
    transition: background-color 160ms cubic-bezier(0.16, 1, 0.3, 1), border-color 160ms ease, color 160ms ease;
}}

.studio-persona-pill:hover {{
    background-color: {hover};
    border-color: {border_subtle};
    color: {tp};
}}

.studio-model-readout {{
    color: {ts};
    font-family: "JetBrains Mono", "CaskaydiaCove Nerd Font Mono", "Adwaita Mono", monospace;
    font-feature-settings: "tnum";
    font-size: 12px;
    padding: 0px 6px;
}}

.studio-motion-sidebar {{
    background-color: {shell};
    background-image: none;
    padding: 6px 12px 12px 12px;
    border-right: none;
}}

.studio-new-session-btn {{
    background-color: {elevated};
    background-image: none;
    color: {tp};
    border: 1px solid {border_subtle};
    border-radius: {r_ctrl}px;
    padding: 7px 12px;
    min-height: 36px;
    font-size: 13px;
    font-weight: 500;
    box-shadow: none;
    transition: background-color 160ms cubic-bezier(0.16, 1, 0.3, 1), border-color 160ms ease;
}}

.studio-new-session-btn:hover {{
    background-color: {hover};
    border-color: {border_strong};
}}

.studio-nav-item {{
    background-color: transparent;
    background-image: none;
    color: {ts};
    border: 1px solid transparent;
    border-radius: {r_ctrl}px;
    padding: 7px 11px;
    min-height: 34px;
    font-size: 13.5px;
    font-weight: 500;
    box-shadow: none;
    transition: background-color 160ms cubic-bezier(0.16, 1, 0.3, 1), color 160ms ease, border-color 160ms ease;
}}

.studio-nav-item:hover {{
    background-color: {hover};
    color: {tp};
}}

.studio-nav-item.studio-nav-item-active {{
    background-color: {hover};
    border-color: {border_subtle};
    color: {tp};
}}

.studio-nav-item.studio-nav-item-active image {{
    color: {accent};
}}

.studio-sidebar-heading {{
    color: {tm};
    font-size: 11.5px;
    font-weight: 600;
    padding: 0px 4px;
}}

.studio-sidebar-row-btn {{
    background-color: transparent;
    background-image: none;
    color: {ts};
    border: 1px solid transparent;
    border-radius: {r_ctrl}px;
    padding: 5px 8px;
    min-height: 28px;
    font-size: 12.5px;
    box-shadow: none;
    transition: background-color 150ms ease, border-color 150ms ease, color 150ms ease;
}}

.studio-sidebar-row-btn:hover {{
    background-color: {hover};
    color: {tp};
}}

.studio-sidebar-row-btn.studio-sidebar-row-active {{
    background-color: {hover};
    border-color: {accent_border};
    color: {tp};
}}

.studio-main-canvas {{
    background-color: {canvas};
    background-image: none;
    border: 1px solid {border_subtle};
    border-radius: {r_win}px;
    margin: 0px 10px 10px 0px;
    padding: 14px 20px 16px 20px;
}}

.studio-chat-scroll-clean {{
    background-color: transparent;
    background-image: none;
    border: none;
    border-radius: 0px;
    padding: 4px 2px;
}}

.studio-docked-avatar-panel {{
    padding: 6px 4px 0px 0px;
}}

.studio-docked-avatar-btn {{
    background-color: transparent;
    background-image: none;
    border: 1px solid transparent;
    border-radius: 9999px;
    padding: 4px;
    box-shadow: none;
    transition: background-color 160ms ease, border-color 160ms ease;
}}

.studio-docked-avatar-btn:hover {{
    background-color: {hover};
    border-color: {accent_border};
}}

.studio-docked-avatar-caption {{
    color: {tm};
    font-family: "Plus Jakarta Sans", "DM Sans", sans-serif;
    font-size: 11px;
    font-weight: 500;
}}

.studio-shell-window .blazeai-msg-user {{
    background-color: {elevated};
    background-image: none;
    border: 1px solid {border_subtle};
    border-radius: {r_card}px;
    padding: 12px 16px;
    margin-top: 6px;
    margin-bottom: 4px;
}}

.studio-shell-window .blazeai-msg-assistant {{
    background-color: transparent;
    background-image: none;
    border: none;
    border-radius: 0px;
    padding: 8px 4px 16px 4px;
    margin-bottom: 4px;
}}

.studio-shell-window .blazeai-msg-speaker {{
    font-family: "Plus Jakarta Sans", "DM Sans", sans-serif;
    font-size: 12.5px;
    font-weight: 600;
    color: {ts};
}}

.studio-shell-window .blazeai-msg-text {{
    font-family: "DM Sans", "Adwaita Sans", "Noto Sans", sans-serif;
    font-variation-settings: "opsz" 14;
    font-size: 14px;
    color: {tp};
}}

.studio-shell-window .blazeai-step-row,
.studio-shell-window .blazeai-proposal-card,
.studio-shell-window .blazeai-plan-card {{
    background-color: {elevated};
    border: 1px solid {border_subtle};
    border-radius: {r_ctrl}px;
    padding: 10px 12px;
}}

.studio-shell-window .blazeai-proposal-code {{
    font-family: "JetBrains Mono", "CaskaydiaCove Nerd Font Mono", "Adwaita Mono", monospace;
    font-size: 12px;
    background-color: {input};
    border: 1px solid {border_subtle};
    border-radius: {r_ctrl}px;
    padding: 8px 10px;
    color: {tp};
}}

.studio-shell-window .blazeai-web-link-btn {{
    background-color: {elevated};
    border: 1px solid {border_subtle};
    border-radius: {r_ctrl}px;
    color: {ts};
    padding: 6px 10px;
    transition: background-color 150ms ease, border-color 150ms ease, color 150ms ease;
}}

.studio-shell-window .blazeai-web-link-btn:hover {{
    background-color: {hover};
    border-color: {accent_border};
    color: {tp};
}}

.studio-hero-title-motion {{
    color: {tp};
    font-family: "Plus Jakarta Sans", "DM Sans", "Adwaita Sans", sans-serif;
    font-size: 28px;
    font-weight: 500;
    letter-spacing: -0.5px;
}}

.studio-hero-sub-motion {{
    color: {tm};
    font-size: 13px;
    font-weight: 400;
}}

.studio-starter-card {{
    background-color: transparent;
    background-image: none;
    color: {ts};
    border: 1px solid {border_subtle};
    border-radius: {r_ctrl}px;
    padding: 10px 14px;
    font-size: 13.5px;
    box-shadow: none;
    transition: background-color 160ms cubic-bezier(0.16, 1, 0.3, 1), border-color 160ms ease, color 160ms ease;
}}

.studio-starter-card:hover {{
    background-color: {hover};
    border-color: {accent_border};
    color: {tp};
}}

.studio-composer-tray {{
    background-color: {elevated};
    background-image: none;
    border: 1px solid {border_subtle};
    border-radius: {r_tray}px;
    padding: 6px;
    transition: border-color 160ms ease;
}}

.studio-composer-inner {{
    background-color: {input};
    background-image: none;
    border: 1px solid {border_strong};
    border-radius: {r_inner}px;
    padding: {pad_inner};
    transition: border-color 160ms ease;
}}

.studio-composer-inner:focus-within {{
    border-color: {accent_border};
}}

.studio-entry-clean-wrap {{
    background-color: transparent;
    background-image: none;
    border: none;
    border-radius: 0px;
    padding: 0px;
    box-shadow: none;
}}

.studio-shell-window entry.blazeai-entry {{
    background-color: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    padding: 4px 2px;
    min-height: 30px;
    color: {tp};
    font-family: "DM Sans", "Adwaita Sans", "Noto Sans", sans-serif;
    font-variation-settings: "opsz" 14;
    font-size: 14px;
}}

.studio-shell-window entry.blazeai-entry:focus {{
    border: none;
    box-shadow: none;
    outline: none;
}}

.studio-composer-pill {{
    background-color: transparent;
    background-image: none;
    color: {ts};
    border: 1px solid transparent;
    border-radius: {r_ctrl}px;
    padding: 3px 8px;
    min-height: 26px;
    font-size: 12px;
    font-weight: 500;
    box-shadow: none;
}}

.studio-composer-pill:hover {{
    background-color: {hover};
    color: {tp};
}}

.studio-shell-window .blazeai-chip-toggle {{
    background-color: transparent;
    color: {ts};
    border: 1px solid transparent;
    border-radius: {r_ctrl}px;
    padding: 3px 9px;
    min-height: 28px;
    font-size: 12px;
}}

.studio-shell-window .blazeai-chip-toggle:hover {{
    background-color: {hover};
    color: {tp};
}}

.studio-shell-window .blazeai-chip-toggle:checked,
.studio-shell-window .blazeai-mic-active {{
    background-color: {accent_soft};
    border-color: {accent_border};
    color: {accent};
}}

.studio-send-circle {{
    background-color: {accent};
    background-image: none;
    color: {accent_fg};
    border: 1px solid {accent};
    border-radius: 9999px;
    min-width: 34px;
    min-height: 34px;
    padding: 0px;
    box-shadow: none;
}}

.studio-send-circle:hover {{
    opacity: 0.92;
}}

.studio-send-circle image {{
    color: {accent_fg};
}}

.studio-view-title {{
    color: {tp};
    font-family: "Plus Jakarta Sans", "DM Sans", "Adwaita Sans", sans-serif;
    font-size: 21px;
    font-weight: 600;
    letter-spacing: -0.35px;
}}

.studio-view-sub {{
    color: {ts};
    font-size: 13px;
}}

.studio-card {{
    background-color: {elevated};
    background-image: none;
    border: 1px solid {border_subtle};
    border-radius: {r_card}px;
    padding: {pad_card};
}}

.studio-card-title {{
    color: {tp};
    font-family: "Plus Jakarta Sans", "DM Sans", "Adwaita Sans", sans-serif;
    font-size: 15px;
    font-weight: 600;
}}

.studio-card-selectable {{
    background-color: {input};
    background-image: none;
    color: {tp};
    border: 1px solid {border_subtle};
    border-radius: {r_ctrl}px;
    padding: 10px 12px;
    box-shadow: none;
}}

.studio-card-selectable:hover {{
    background-color: {hover};
    border-color: {border_strong};
}}

.studio-card-selectable.studio-card-active {{
    background-color: {accent_soft};
    border-color: {accent_border};
}}

.studio-accent-btn {{
    background-color: {accent};
    background-image: none;
    color: {accent_fg};
    border: 1px solid {accent};
    border-radius: {r_ctrl}px;
    padding: 7px 14px;
    min-height: 34px;
    font-size: 12.5px;
    font-weight: 600;
    box-shadow: none;
}}

.studio-accent-btn:hover {{
    opacity: 0.92;
}}

.studio-secondary-btn {{
    background-color: {input};
    background-image: none;
    color: {ts};
    border: 1px solid {border_subtle};
    border-radius: {r_ctrl}px;
    padding: 6px 12px;
    min-height: 30px;
    font-size: 12px;
    font-weight: 500;
    box-shadow: none;
}}

.studio-secondary-btn:hover {{
    background-color: {hover};
    border-color: {border_strong};
    color: {tp};
}}

.studio-secondary-btn.studio-pill-selected {{
    background-color: {accent_soft};
    border-color: {accent_border};
    color: {accent};
}}

.studio-kpi-value {{
    color: {tp};
    font-family: "Plus Jakarta Sans", "DM Sans", sans-serif;
    font-size: 26px;
    font-weight: 700;
    font-feature-settings: "tnum";
}}

.studio-kpi-accent {{
    color: {accent};
    font-family: "Plus Jakarta Sans", "DM Sans", sans-serif;
    font-size: 20px;
    font-weight: 700;
    font-feature-settings: "tnum";
}}

.studio-code-box {{
    background-color: {input};
    border: 1px solid {border_subtle};
    border-radius: {r_ctrl}px;
    padding: 10px 12px;
    font-family: "JetBrains Mono", "CaskaydiaCove Nerd Font Mono", "Adwaita Mono", monospace;
    font-feature-settings: "tnum";
    font-size: 11.5px;
    color: {ts};
}}

.studio-kbd-hint {{
    color: {tm};
    font-family: "JetBrains Mono", "CaskaydiaCove Nerd Font Mono", "Adwaita Mono", monospace;
    font-feature-settings: "tnum";
    font-size: 11px;
}}

.studio-modal-window {{
    background-color: {canvas};
    color: {tp};
    font-family: "DM Sans", "Adwaita Sans", "Noto Sans", sans-serif;
    font-variation-settings: "opsz" 14;
    border: 1px solid {border_strong};
    border-radius: {r_win}px;
}}

.studio-modal-rail {{
    background-color: {shell};
    border-right: 1px solid {border_subtle};
    padding: 12px;
}}

.studio-shell-window progressbar trough {{
    background-color: {input};
    border-radius: 999px;
    min-height: 8px;
}}

.studio-shell-window progressbar progress {{
    background-color: {accent};
    border-radius: 999px;
    min-height: 8px;
}}

.studio-shell-window .blazeai-msg-user {{
    background-color: {hover};
    border: 1px solid {border_subtle};
    border-radius: {r_card}px;
    padding: 10px 14px;
}}

.studio-shell-window .blazeai-msg-assistant {{
    background-color: {elevated};
    border: 1px solid {border_subtle};
    border-radius: {r_card}px;
    padding: 12px 14px;
}}

.studio-shell-window .blazeai-plan-card {{
    background-color: {elevated};
    border: 1px solid {accent_border};
    border-radius: {r_card}px;
}}
"#,
        preset = cfg.preset.name(),
        shell = p.shell,
        canvas = p.canvas,
        elevated = p.elevated,
        hover = p.hover,
        input = p.input,
        accent = accent,
        accent_fg = accent_fg,
        tp = p.text_primary,
        ts = p.text_secondary,
        tm = p.text_muted,
        border_subtle = border_subtle,
        border_strong = border_strong,
        accent_soft = accent_soft,
        accent_border = accent_border,
        r_win = r_win,
        r_card = r_card,
        r_ctrl = r_ctrl,
        r_tray = r_tray,
        r_inner = r_inner,
        pad_card = pad_card,
        pad_inner = pad_inner,
        base_font = base_font,
    )
}

/// Generates a clean copyable Rust `ThemeTokens` struct preview for the Theme Studio export tab.
pub fn generate_rust_theme_struct(cfg: &StudioThemeConfig) -> String {
    let p = palette_for_preset(cfg.preset);
    let accent = normalize_hex_color(&cfg.accent_hex);
    let (r_win, r_card, r_ctrl) = cfg.radius_scale.radii_px();
    let header_comment = t(
        "Blaze AI Motion — Rust Tema Tokenları (GTK4)",
        "Blaze AI Motion — Rust Theme Tokens (GTK4)",
    );
    format!(
        r#"// {header_comment}
#[derive(Debug, Clone, Copy)]
pub struct ThemeTokens {{
    pub preset_name: &'static str,
    pub surface_shell: &'static str,
    pub surface_canvas: &'static str,
    pub surface_elevated: &'static str,
    pub surface_input: &'static str,
    pub accent_hex: &'static str,
    pub text_primary: &'static str,
    pub text_secondary: &'static str,
    pub radius_window: u16,
    pub radius_card: u16,
    pub radius_control: u16,
    pub border_contrast: u8,
}}

pub const ACTIVE_THEME: ThemeTokens = ThemeTokens {{
    preset_name: "{preset}",
    surface_shell: "{shell}",
    surface_canvas: "{canvas}",
    surface_elevated: "{elevated}",
    surface_input: "{input}",
    accent_hex: "{accent}",
    text_primary: "{tp}",
    text_secondary: "{ts}",
    radius_window: {r_win},
    radius_card: {r_card},
    radius_control: {r_ctrl},
    border_contrast: {bc},
}};"#,
        header_comment = header_comment,
        preset = cfg.preset.name(),
        shell = p.shell,
        canvas = p.canvas,
        elevated = p.elevated,
        input = p.input,
        accent = accent,
        tp = p.text_primary,
        ts = p.text_secondary,
        r_win = r_win,
        r_card = r_card,
        r_ctrl = r_ctrl,
        bc = cfg.border_contrast,
    )
}

/// Manages a live GTK4 `CssProvider` on the default display so Studio theme edits apply immediately.
#[derive(Clone)]
pub struct LiveStudioCssManager {
    provider: CssProvider,
}

impl LiveStudioCssManager {
    pub fn attach(initial: &StudioThemeConfig) -> Self {
        let provider = CssProvider::new();
        provider.load_from_string(&generate_studio_gtk4_css(initial));
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_USER + 10,
            );
        }
        Self { provider }
    }

    pub fn apply(&self, cfg: &StudioThemeConfig) {
        self.provider.load_from_string(&generate_studio_gtk4_css(cfg));
    }
}

/// Draws the minimalist Blaze AI Motion geometric prism mark (matching BrandMark.tsx) using Cairo.
pub fn build_studio_brand_mark(size: i32) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(size);
    area.set_content_height(size);
    area.set_size_request(size, size);
    area.set_halign(gtk4::Align::Center);
    area.set_valign(gtk4::Align::Center);
    area.set_hexpand(false);
    area.set_vexpand(false);
    area.set_draw_func(move |_, cr, w, h| {
        let s = (w.min(h) as f64).max(1.0);
        let ox = ((w as f64) - s) * 0.5;
        let oy = ((h as f64) - s) * 0.5;
        cr.save().ok();
        cr.translate(ox, oy);
        cr.scale(s / 48.0, s / 48.0);

        let grad = cairo::LinearGradient::new(24.0, 6.0, 24.0, 42.0);
        grad.add_color_stop_rgba(0.0, 0.96, 0.96, 0.97, 0.95);
        grad.add_color_stop_rgba(0.58, 0.72, 0.74, 0.78, 0.88);
        grad.add_color_stop_rgba(1.0, 0.42, 0.44, 0.50, 0.55);

        // Exact BrandMark.tsx 48x48 centered arch path
        cr.move_to(24.0, 7.0);
        cr.curve_to(17.8, 7.0, 15.2, 21.8, 9.2, 38.2);
        cr.curve_to(8.6, 39.8, 10.3, 41.2, 11.8, 40.3);
        cr.curve_to(16.2, 37.5, 19.6, 33.4, 24.0, 33.4);
        cr.curve_to(28.4, 33.4, 31.8, 37.5, 36.2, 40.3);
        cr.curve_to(37.7, 41.2, 39.4, 39.8, 38.8, 38.2);
        cr.curve_to(32.8, 21.8, 30.2, 7.0, 24.0, 7.0);
        cr.close_path();

        let _ = cr.set_source(&grad);
        let _ = cr.fill();
        cr.restore().ok();
    });
    area
}

// ==============================================================================
// Real Local Usage & 52-Week Activity Heatmap Analytics
// ==============================================================================

#[derive(Debug, Clone)]
pub struct HeatmapDayCell {
    pub date: NaiveDate,
    pub week: usize,
    pub day_of_week: usize, // 0 = Mon .. 6 = Sun
    pub messages: usize,
    pub est_tokens: u64,
    pub level: u8, // 0..=4
}

#[derive(Debug, Clone)]
pub struct LocalUsageSnapshot {
    pub project_count: usize,
    pub installed_local_models: usize,
    pub configured_providers: usize,
    pub total_sessions: usize,
    pub total_messages: usize,
    pub input_tokens_est: u64,
    pub output_tokens_est: u64,
    pub last_5h_messages: usize,
    pub last_7d_messages: usize,
    pub heatmap: Vec<HeatmapDayCell>,
}

pub fn format_compact_tokens(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        format!("{:.2}M", (tokens as f64) / 1_000_000.0)
    } else if tokens >= 1_000 {
        format!("{:.1}K", (tokens as f64) / 1_000.0)
    } else {
        tokens.to_string()
    }
}

/// Computes real usage metrics & a 52-week × 7-day daily activity heatmap directly from the
/// user's local BlazeAI archived conversations (`~/.local/share/solarui/blazeai/sessions/`).
pub fn compute_local_usage_snapshot(
    store: &LocalMemoryStore,
    cfg: &OmnibarConfig,
    secrets: &BlazeAiSecrets,
    installed_local_models: usize,
) -> LocalUsageSnapshot {
    let now = Local::now();
    let today = now.date_naive();
    let five_hours_ago = now - ChronoDuration::hours(5);
    let seven_days_ago = now - ChronoDuration::days(7);

    let mut daily_counts: HashMap<NaiveDate, (usize, u64)> = HashMap::new();
    let mut total_messages = 0usize;
    let mut input_tokens_est = 0u64;
    let mut output_tokens_est = 0u64;
    let mut last_5h_messages = 0usize;
    let mut last_7d_messages = 0usize;

    let mut seen_sessions = 0usize;
    let mut active_counted = false;

    let mut process_messages = |msgs: &[ChatMessage]| {
        if !msgs.is_empty() {
            seen_sessions += 1;
        }
        for m in msgs {
            if m.role == ChatRole::SystemNote {
                continue;
            }
            total_messages += 1;
            let tok = ((m.content.chars().count() as u64) / 4).max(1);
            match m.role {
                ChatRole::User => input_tokens_est += tok,
                ChatRole::Assistant => output_tokens_est += tok,
                ChatRole::SystemNote => {}
            }
            if let Ok(dt) = DateTime::parse_from_rfc3339(m.timestamp.trim()) {
                let local_dt = dt.with_timezone(&Local);
                if local_dt >= five_hours_ago {
                    last_5h_messages += 1;
                }
                if local_dt >= seven_days_ago {
                    last_7d_messages += 1;
                }
                let entry = daily_counts.entry(local_dt.date_naive()).or_insert((0, 0));
                entry.0 += 1;
                entry.1 += tok;
            } else {
                let entry = daily_counts.entry(today).or_insert((0, 0));
                entry.0 += 1;
                entry.1 += tok;
            }
        }
    };

    let sessions_dir = store.sessions_dir();
    for meta in &store.session_index.sessions {
        if meta.id == store.active_session_id {
            active_counted = true;
            process_messages(&store.messages);
            continue;
        }
        let path = sessions_dir.join(format!("{}.json", meta.id));
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(msgs) = serde_json::from_str::<Vec<ChatMessage>>(&raw) {
                process_messages(&msgs);
            }
        }
    }
    if !active_counted && !store.messages.is_empty() {
        process_messages(&store.messages);
    }

    // Build 52-week × 7-day grid ending on current week's Sunday
    let weekday_from_mon = today.weekday().num_days_from_monday() as i64;
    let current_week_monday = today - ChronoDuration::days(weekday_from_mon);
    let start_monday = current_week_monday - ChronoDuration::weeks(51);

    let max_day_msgs = daily_counts
        .values()
        .map(|(c, _)| *c)
        .max()
        .unwrap_or(1)
        .max(1);

    let mut heatmap = Vec::with_capacity(52 * 7);
    for week in 0..52 {
        for day in 0..7 {
            let date = start_monday + ChronoDuration::days((week * 7 + day) as i64);
            let (msgs, toks) = daily_counts.get(&date).copied().unwrap_or((0, 0));
            let level = if msgs == 0 {
                0
            } else {
                let ratio = (msgs as f64) / (max_day_msgs as f64);
                if ratio > 0.75 {
                    4
                } else if ratio > 0.45 {
                    3
                } else if ratio > 0.20 {
                    2
                } else {
                    1
                }
            };
            heatmap.push(HeatmapDayCell {
                date,
                week,
                day_of_week: day,
                messages: msgs,
                est_tokens: toks,
                level,
            });
        }
    }

    let mut configured_providers = 0usize;
    for prov in BlazeAiProvider::ALL {
        if prov == BlazeAiProvider::Ollama {
            if installed_local_models > 0 {
                configured_providers += 1;
            }
        } else if secrets.has_key_for(prov) {
            configured_providers += 1;
        }
    }

    LocalUsageSnapshot {
        project_count: cfg.ai_recent_projects.len(),
        installed_local_models,
        configured_providers,
        total_sessions: seen_sessions.max(store.session_index.sessions.len()),
        total_messages,
        input_tokens_est,
        output_tokens_est,
        last_5h_messages,
        last_7d_messages,
        heatmap,
    }
}

/// Renders a crisp 52-week × 7-day Cairo activity heatmap matching the UsageView aesthetic.
pub fn build_usage_heatmap_canvas(
    cells: Rc<Vec<HeatmapDayCell>>,
    accent_hex: String,
    hover_label: gtk4::Label,
) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(720);
    area.set_content_height(126);
    area.set_hexpand(true);

    let (ar, ag, ab) = parse_hex_u8(&accent_hex);
    let r_f = ar as f64 / 255.0;
    let g_f = ag as f64 / 255.0;
    let b_f = ab as f64 / 255.0;

    let cells_draw = cells.clone();
    area.set_draw_func(move |_, cr, w, h| {
        let left_margin = 34.0;
        let top_margin = 18.0;
        let avail_w = (w as f64 - left_margin - 8.0).max(260.0);
        let avail_h = (h as f64 - top_margin - 6.0).max(70.0);
        let pitch_x = avail_w / 52.0;
        let pitch_y = avail_h / 7.0;
        let cell_sz = (pitch_x.min(pitch_y) - 2.4).clamp(5.0, 12.0);

        // Day axis labels (Pzt / Per / Paz or Mon / Thu / Sun)
        cr.set_source_rgba(0.55, 0.56, 0.62, 0.9);
        cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
        cr.set_font_size(9.5);
        for (row, label) in [
            (0, t("Pzt", "Mon")),
            (3, t("Per", "Thu")),
            (6, t("Paz", "Sun")),
        ] {
            cr.move_to(2.0, top_margin + (row as f64) * pitch_y + cell_sz * 0.85);
            let _ = cr.show_text(label);
        }

        // Month headers across the 52 weeks
        let months = if ui_lang().is_tr() {
            [
                "", "Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki", "Kas",
                "Ara",
            ]
        } else {
            [
                "", "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov",
                "Dec",
            ]
        };
        let mut last_month = 0u32;
        for w_idx in 0..52 {
            if let Some(first_day) = cells_draw.get(w_idx * 7) {
                let m = first_day.date.month();
                if m != last_month {
                    last_month = m;
                    if let Some(&m_lbl) = months.get(m as usize) {
                        cr.move_to(left_margin + (w_idx as f64) * pitch_x, 11.0);
                        let _ = cr.show_text(m_lbl);
                    }
                }
            }
        }

        // 52x7 cells
        for cell in cells_draw.iter() {
            let x = left_margin + (cell.week as f64) * pitch_x;
            let y = top_margin + (cell.day_of_week as f64) * pitch_y;
            match cell.level {
                0 => cr.set_source_rgba(1.0, 1.0, 1.0, 0.065),
                1 => cr.set_source_rgba(r_f, g_f, b_f, 0.30),
                2 => cr.set_source_rgba(r_f, g_f, b_f, 0.52),
                3 => cr.set_source_rgba(r_f, g_f, b_f, 0.76),
                _ => cr.set_source_rgba(r_f, g_f, b_f, 0.98),
            }
            let rad = 2.2;
            cr.new_sub_path();
            cr.arc(x + cell_sz - rad, y + rad, rad, -std::f64::consts::FRAC_PI_2, 0.0);
            cr.arc(x + cell_sz - rad, y + cell_sz - rad, rad, 0.0, std::f64::consts::FRAC_PI_2);
            cr.arc(x + rad, y + cell_sz - rad, rad, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
            cr.arc(x + rad, y + rad, rad, std::f64::consts::PI, 3.0 * std::f64::consts::FRAC_PI_2);
            cr.close_path();
            let _ = cr.fill();
        }
    });

    // Live hover tooltip readout
    let motion = gtk4::EventControllerMotion::new();
    let area_weak = area.downgrade();
    let cells_hover = cells;
    let lbl_hover = hover_label;
    motion.connect_motion(move |_, x, y| {
        let Some(a) = area_weak.upgrade() else {
            return;
        };
        let w = a.width() as f64;
        let h = a.height() as f64;
        let left_margin = 34.0;
        let top_margin = 18.0;
        if x < left_margin || y < top_margin {
            return;
        }
        let pitch_x = (w - left_margin - 8.0).max(260.0) / 52.0;
        let pitch_y = (h - top_margin - 6.0).max(70.0) / 7.0;
        let wk = ((x - left_margin) / pitch_x) as usize;
        let dy = ((y - top_margin) / pitch_y) as usize;
        if wk < 52 && dy < 7 {
            if let Some(cell) = cells_hover.get(wk * 7 + dy) {
                let msg_unit = if ui_lang().is_tr() {
                    "mesaj"
                } else if cell.messages == 1 {
                    "message"
                } else {
                    "messages"
                };
                let tok_unit = if ui_lang().is_tr() {
                    "token"
                } else if cell.est_tokens == 1 {
                    "token"
                } else {
                    "tokens"
                };
                lbl_hover.set_text(&format!(
                    "{} · {} {} · ~{} {}",
                    cell.date.format(t("%d.%m.%Y", "%Y-%m-%d")),
                    cell.messages,
                    msg_unit,
                    format_compact_tokens(cell.est_tokens),
                    tok_unit
                ));
            }
        }
    });
    area.add_controller(motion);
    area
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studio_theme_css_and_rust_export_generate_valid_tokens() {
        let mut cfg = StudioThemeConfig::default();
        let css = generate_studio_gtk4_css(&cfg);
        assert!(css.contains("#101012"));
        assert!(css.contains("#08080a"));
        assert!(css.contains("#38bdf8"));
        assert!(css.contains(".studio-composer-tray"));
        assert!(css.contains(".studio-composer-inner"));
        assert!(css.contains("font-variation-settings: \"opsz\" 14;"));

        cfg.preset = StudioThemePreset::PureOled;
        cfg.accent_hex = "#f97316".to_string();
        cfg.radius_scale = StudioRadiusScale::Soft;
        let css2 = generate_studio_gtk4_css(&cfg);
        assert!(css2.contains("#000000"));
        assert!(css2.contains("#f97316"));
        assert!(css2.contains("22px"));
        assert!(css2.contains("font-variation-settings: \"opsz\" 14;"));

        let rust_code = generate_rust_theme_struct(&cfg);
        assert!(rust_code.contains("Pure OLED Pitch"));
        assert!(rust_code.contains("#f97316"));
        assert_eq!(contrasting_fg_for_hex("#e4e4e7"), "#09090b");
        assert_eq!(contrasting_fg_for_hex("#6366f1"), "#fafafa");
        assert_eq!(normalize_hex_color("f97"), "#ff9977");
        assert_eq!(normalize_hex_color("invalid"), "#38bdf8");
        assert!(!studio_preset_description(StudioThemePreset::AntigravityObsidian).is_empty());
        assert!(!studio_radius_label(StudioRadiusScale::Balanced).is_empty());
        assert!(!studio_density_label(StudioDensityMode::Comfortable).is_empty());
        assert!(!STUDIO_ACCENT_SWATCHES[0].display_name().is_empty());
    }

    #[test]
    fn local_usage_snapshot_aggregates_real_sessions_and_builds_364_day_heatmap() {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = LocalMemoryStore::open_in_dir(tmp.path().join("blazeai"), true);
        let now_iso = Local::now().to_rfc3339();
        store
            .append_message(
                ChatMessage {
                    role: ChatRole::User,
                    content: "Merhaba Rust GTK4 mimarisini analiz edelim lütfen.".to_string(),
                    timestamp: now_iso.clone(),
                    speaker_name: "Sen".to_string(),
                    suggested_actions: Vec::new(),
                    thinking_text: String::new(),
                    file_proposals: Vec::new(),
                    web_links: Vec::new(),
                    command_proposals: Vec::new(),
                    tool_steps: Vec::new(),
                    plan_cards: Vec::new(),
                    attached_image_count: 0,
                },
                true,
            )
            .unwrap();
        store
            .append_message(
                ChatMessage {
                    role: ChatRole::Assistant,
                    content: "Elbette, Cargo workspace yapısını adım adım inceleyelim.".to_string(),
                    timestamp: now_iso,
                    speaker_name: "Stolas".to_string(),
                    suggested_actions: Vec::new(),
                    thinking_text: String::new(),
                    file_proposals: Vec::new(),
                    web_links: Vec::new(),
                    command_proposals: Vec::new(),
                    tool_steps: Vec::new(),
                    plan_cards: Vec::new(),
                    attached_image_count: 0,
                },
                true,
            )
            .unwrap();

        let cfg = OmnibarConfig::default();
        let mut secrets = BlazeAiSecrets::default();
        secrets.set_key_for(BlazeAiProvider::Gemini, "test-key");
        let snap = compute_local_usage_snapshot(&store, &cfg, &secrets, 2);
        assert_eq!(snap.total_messages, 2);
        assert_eq!(snap.last_5h_messages, 2);
        assert_eq!(snap.last_7d_messages, 2);
        assert_eq!(snap.installed_local_models, 2);
        assert_eq!(snap.configured_providers, 2); // Gemini + Ollama (installed > 0)
        assert_eq!(snap.heatmap.len(), 52 * 7);
        assert!(snap.heatmap.iter().any(|c| c.messages == 2 && c.level == 4));
        assert_eq!(format_compact_tokens(1_250_000), "1.25M");
        assert_eq!(format_compact_tokens(4_500), "4.5K");
    }
}
