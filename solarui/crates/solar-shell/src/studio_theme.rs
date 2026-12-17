// ==============================================================================
// Blaze AI Motion — Unified GTK4 Dynamic Theme Engine & Real Usage Analytics
// - Powered by solar_common::theme (4 Dark, 2 Light, 2 Real Niri Frosted Glass)
// - Implements Unslop quiet chrome, Better-UI concentric radii & 3-layer Light
//   elevation shadows, 1px pure black/white image outlines, and DM Sans opsz pin
// - Live CSS hot-swapping + cross-app watcher (zero restart needed)
// - Native Cairo Blaze AI Motion geometric brand mark + 52-week real usage heatmap
// ==============================================================================

use crate::blazeai::{BlazeAiSecrets, ChatMessage, ChatRole, LocalMemoryStore};
use chrono::{DateTime, Datelike, Duration as ChronoDuration, Local, NaiveDate};
use gtk4::gdk;
use gtk4::prelude::*;
use gtk4::{CssProvider, DrawingArea};
use solar_common::{
    accent_fg_for_hex, hex_to_rgb, resolve_theme_tokens, t, ui_lang, BlazeAiProvider,
    BlazeAppearanceConfig, OmnibarConfig, StudioDensityMode, StudioRadiusScale,
};
use std::collections::HashMap;
use std::fs;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

static STUDIO_IS_LIGHT_FLAG: AtomicBool = AtomicBool::new(false);

pub fn studio_is_light_active() -> bool {
    STUDIO_IS_LIGHT_FLAG.load(Ordering::Relaxed)
}

pub fn set_studio_is_light_active(is_light: bool) {
    STUDIO_IS_LIGHT_FLAG.store(is_light, Ordering::Relaxed);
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

pub fn parse_hex_u8(hex: &str) -> (u8, u8, u8) {
    hex_to_rgb(hex)
}

pub fn contrasting_fg_for_hex(hex: &str) -> &'static str {
    accent_fg_for_hex(hex)
}

/// Generates complete live GTK4 CSS for Blaze AI Motion Full AI Studio shell, views,
/// double-shell composer deck, Voice Chat Stage, settings modal, and command palette.
pub fn generate_studio_gtk4_css(cfg: &BlazeAppearanceConfig) -> String {
    let tk = resolve_theme_tokens(cfg);
    let r_win = tk.radius_window;
    let r_card = tk.radius_card;
    let r_ctrl = tk.radius_control;
    let r_inner = tk.radius_inner;
    let r_tray = r_card + 6;
    let r_composer_inner = r_card;

    let (pad_card, pad_inner, base_font) = match cfg.density {
        StudioDensityMode::Compact => ("12px 14px", "10px 12px", "13px"),
        StudioDensityMode::Comfortable => ("16px 18px", "12px 14px", "14px"),
    };

    let shell_shadow = if tk.is_glass {
        tk.glass_top_highlight.clone()
    } else if tk.is_light {
        tk.shadow_card.clone()
    } else {
        "none".to_string()
    };
    let chrome_bar_bg = if tk.is_glass {
        "transparent".to_string()
    } else {
        tk.shell_bg.clone()
    };
    let card_border = if tk.is_light && !tk.is_glass {
        "transparent".to_string()
    } else {
        tk.border_subtle.clone()
    };
    let card_hover_border = if tk.is_light && !tk.is_glass {
        "transparent".to_string()
    } else {
        tk.border_strong.clone()
    };
    let canvas_shadow = if tk.is_glass {
        tk.glass_top_highlight.clone()
    } else if tk.is_light {
        tk.shadow_card.clone()
    } else {
        "none".to_string()
    };
    let pad_icon = tk.pad_control_icon_side;
    let danger_border = if tk.is_light {
        "rgba(185, 28, 28, 0.34)"
    } else {
        "rgba(239, 68, 68, 0.38)"
    };
    let (
        cyber_crit_bg,
        cyber_crit_bd,
        cyber_crit_fg,
        cyber_high_bg,
        cyber_high_bd,
        cyber_high_fg,
        cyber_med_bg,
        cyber_med_bd,
        cyber_med_fg,
        cyber_low_bg,
        cyber_low_bd,
        cyber_low_fg,
        cyber_conf_bg,
        cyber_conf_bd,
        cyber_conf_fg,
        cyber_hyp_bg,
        cyber_hyp_bd,
        cyber_hyp_fg,
    ) = if tk.is_light {
        (
            "rgba(220, 38, 38, 0.12)",
            "#b91c1c",
            "#991b1b",
            "rgba(234, 88, 12, 0.12)",
            "#c2410c",
            "#9a3412",
            "rgba(202, 138, 4, 0.14)",
            "#a16207",
            "#854d0e",
            "rgba(37, 99, 235, 0.10)",
            "#2563eb",
            "#1e40af",
            "rgba(5, 150, 105, 0.12)",
            "#059669",
            "#065f46",
            "rgba(202, 138, 4, 0.14)",
            "#a16207",
            "#854d0e",
        )
    } else {
        (
            "rgba(220, 38, 38, 0.18)",
            "#dc2626",
            "#fca5a5",
            "rgba(234, 88, 12, 0.18)",
            "#ea580c",
            "#fdba74",
            "rgba(217, 119, 6, 0.16)",
            "#d97706",
            "#fcd34d",
            tk.accent_soft_bg.as_str(),
            tk.accent_border.as_str(),
            tk.accent_hex.as_str(),
            "rgba(16, 185, 129, 0.16)",
            "#10b981",
            "#6ee7b7",
            "rgba(245, 158, 11, 0.16)",
            "#f59e0b",
            "#fde68a",
        )
    };

    format!(
        r#"/* Blaze AI Motion — Live GTK4 Theme ({preset}) */
@define-color studio_shell {shell_hex};
@define-color studio_canvas {canvas_hex};
@define-color studio_elevated {surface_hex};
@define-color studio_hover {raised_hex};
@define-color studio_input {surface_hex};
@define-color studio_accent {accent};
@define-color studio_accent_fg {accent_fg};
@define-color studio_text_primary {tp};
@define-color studio_text_secondary {ts};
@define-color studio_text_muted {tm};

.studio-shell-window {{
    background-color: {shell_bg};
    background-image: none;
    color: {tp};
    border: 1px solid {border_default};
    border-radius: {r_win}px;
    box-shadow: {shell_shadow};
    padding: 0px;
    font-family: "DM Sans", "Adwaita Sans", "Noto Sans", sans-serif;
    font-variation-settings: "opsz" 14;
    font-size: {base_font};
    letter-spacing: 0.04px;
}}

.studio-shell-window.studio-fullscreen-active {{
    border: none;
    border-radius: 0px;
    box-shadow: none;
}}

.studio-topbar-scroll,
.studio-composer-toolbar-scroll {{
    background: transparent;
    border: none;
}}

.studio-shell-window popover,
.studio-shell-window dropdown,
.studio-modal-window popover,
.studio-modal-window dropdown {{
    font-family: "DM Sans", "Adwaita Sans", "Noto Sans", sans-serif;
    font-variation-settings: "opsz" 14;
}}

.studio-topbar {{
    background-color: {chrome_bar_bg};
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
    padding: 5px 8px;
    min-width: 28px;
    min-height: 28px;
    box-shadow: none;
    transition: background-color 160ms cubic-bezier(0.16, 1, 0.3, 1), color 160ms ease, border-color 160ms ease;
}}

.studio-topbar-btn:hover {{
    background-color: {hover_bg};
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
    padding: 4px 10px 4px {pad_icon}px;
    min-height: 30px;
    font-size: 12.5px;
    font-weight: 500;
    box-shadow: none;
    transition: background-color 160ms cubic-bezier(0.16, 1, 0.3, 1), border-color 160ms ease, color 160ms ease;
}}

.studio-persona-pill:hover {{
    background-color: {hover_bg};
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
    background-color: {chrome_bar_bg};
    background-image: none;
    padding: 6px 12px 12px 12px;
    border-right: none;
}}

.studio-new-session-btn {{
    background-color: {surface_bg};
    background-image: none;
    color: {tp};
    border: 1px solid {card_border};
    border-radius: {r_ctrl}px;
    padding: 7px 12px 7px {pad_icon}px;
    min-height: 36px;
    font-size: 13px;
    font-weight: 500;
    box-shadow: {shadow_card};
    transition: background-color 160ms cubic-bezier(0.16, 1, 0.3, 1), border-color 160ms ease, box-shadow 160ms ease;
}}

.studio-new-session-btn:hover {{
    background-color: {hover_bg};
    border-color: {card_hover_border};
    box-shadow: {shadow_card_hover};
}}

.studio-nav-item {{
    background-color: transparent;
    background-image: none;
    color: {ts};
    border: 1px solid transparent;
    border-radius: {r_ctrl}px;
    padding: 7px 11px 7px {pad_icon}px;
    min-height: 34px;
    font-size: 13.5px;
    font-weight: 500;
    box-shadow: none;
    transition: background-color 160ms cubic-bezier(0.16, 1, 0.3, 1), color 160ms ease, border-color 160ms ease;
}}

.studio-nav-item:hover {{
    background-color: {hover_bg};
    color: {tp};
}}

.studio-nav-item.studio-nav-item-active {{
    background-color: {accent_soft};
    border-color: {accent_border};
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
    background-color: {hover_bg};
    color: {tp};
}}

.studio-sidebar-row-btn.studio-sidebar-row-active {{
    background-color: {hover_bg};
    border-color: {accent_border};
    color: {tp};
}}

.studio-main-canvas {{
    background-color: {canvas_bg};
    background-image: none;
    border: 1px solid {border_subtle};
    border-radius: {r_win}px;
    box-shadow: {canvas_shadow};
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
    background-color: {hover_bg};
    border-color: {accent_border};
}}

.studio-docked-avatar-caption {{
    color: {tm};
    font-family: "Plus Jakarta Sans", "DM Sans", sans-serif;
    font-size: 11px;
    font-weight: 500;
}}

.studio-shell-window .blazeai-msg-user {{
    background-color: {raised_bg};
    background-image: none;
    border: 1px solid {border_subtle};
    border-radius: {r_card}px;
    padding: 10px 14px;
    margin-top: 6px;
    margin-bottom: 4px;
    box-shadow: none;
}}

.studio-shell-window .blazeai-msg-assistant {{
    background-color: {surface_bg};
    background-image: none;
    border: 1px solid {card_border};
    border-radius: {r_card}px;
    padding: 12px 14px;
    margin-bottom: 4px;
    box-shadow: {shadow_card};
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
    background-color: {surface_bg};
    border: 1px solid {border_subtle};
    border-radius: {r_ctrl}px;
    padding: 10px 12px;
    box-shadow: {shadow_card};
}}

.studio-shell-window .blazeai-plan-card {{
    border-color: {accent_border};
    border-radius: {r_card}px;
}}

.studio-shell-window .blazeai-proposal-code {{
    font-family: "JetBrains Mono", "CaskaydiaCove Nerd Font Mono", "Adwaita Mono", monospace;
    font-size: 12px;
    background-color: {input_bg};
    border: 1px solid {border_subtle};
    border-radius: {r_inner}px;
    padding: 8px 10px;
    color: {tp};
}}

.studio-shell-window .blazeai-live-card {{
    background-color: {surface_bg};
    border: 1px solid {accent_border};
    border-radius: {r_card}px;
    padding: 12px 14px;
    box-shadow: {shadow_card};
}}

.studio-shell-window .blazeai-live-dot {{
    background-color: {accent};
    border-radius: 999px;
}}

.studio-shell-window .blazeai-live-phase {{
    font-size: 12px;
    color: {ts};
    font-weight: 500;
}}

.studio-shell-window .blazeai-grill-card {{
    background-color: {surface_bg};
    border: 1px solid {accent_border};
    border-radius: {r_card}px;
    padding: 12px 14px;
    box-shadow: {shadow_card};
}}

.studio-shell-window .blazeai-grill-opt {{
    padding: 4px 6px;
    border-radius: {r_inner}px;
    color: {tp};
}}

.studio-shell-window .blazeai-grill-opt:hover {{
    background-color: {hover_bg};
}}

.studio-shell-window .blazeai-status-strip {{
    padding: 2px 4px;
}}

.studio-shell-window .blazeai-diff-pill,
.studio-shell-window .blazeai-bgtask-pill {{
    background-color: {surface_bg};
    border: 1px solid {border_subtle};
    border-radius: {r_ctrl}px;
    padding: 5px 11px;
    font-size: 12px;
    font-weight: 500;
    color: {tp};
    box-shadow: none;
    transition: background-color 150ms ease, border-color 150ms ease;
}}

.studio-shell-window .blazeai-diff-pill:hover,
.studio-shell-window .blazeai-bgtask-pill:hover,
.studio-shell-window .blazeai-bgtask-pill.running {{
    background-color: {hover_bg};
    border-color: {accent_border};
}}

.studio-shell-window .blazeai-drawer-panel {{
    background-color: {surface_bg};
    border: 1px solid {border_default};
    border-radius: {r_card}px;
    padding: 10px 12px;
    box-shadow: {shadow_card};
}}

.studio-shell-window .blazeai-diff-code-box {{
    background-color: {input_bg};
    border: 1px solid {border_subtle};
    border-radius: {r_inner}px;
    padding: 6px 8px;
}}

.studio-shell-window .blazeai-diff-line {{
    font-family: "JetBrains Mono", "CaskaydiaCove Nerd Font Mono", "Adwaita Mono", monospace;
    font-size: 11.5px;
    color: {ts};
    padding: 1px 4px;
}}

.studio-shell-window .blazeai-diff-add {{
    color: #34d399;
    background-color: rgba(52, 211, 153, 0.11);
}}

.studio-shell-window .blazeai-diff-del {{
    color: #f87171;
    background-color: rgba(248, 113, 113, 0.11);
}}

.studio-shell-window .blazeai-diff-hunk {{
    color: {accent};
    font-weight: 600;
}}

.studio-shell-window .blazeai-learn-badge {{
    background-color: {surface_bg};
    border: 1px solid {border_subtle};
    border-radius: {r_ctrl}px;
    padding: 5px 10px;
}}

.studio-shell-window .blazeai-learn-badge-text {{
    font-size: 12px;
    color: {ts};
}}

.studio-shell-window .blazeai-web-link-btn {{
    background-color: {surface_bg};
    border: 1px solid {border_subtle};
    border-radius: {r_ctrl}px;
    color: {ts};
    padding: 6px 10px;
    transition: background-color 150ms ease, border-color 150ms ease, color 150ms ease;
}}

.studio-shell-window .blazeai-web-link-btn:hover {{
    background-color: {hover_bg};
    border-color: {accent_border};
    color: {tp};
}}

/* Better-UI 1px pure black/white content image outline */
.studio-shell-window picture,
.studio-gen-image-frame {{
    border: 1px solid {image_outline};
    border-radius: {r_ctrl}px;
}}

.studio-hero-title-motion {{
    color: {tp};
    font-family: "Plus Jakarta Sans", "DM Sans", "Adwaita Sans", sans-serif;
    font-size: 28px;
    font-weight: 600;
    letter-spacing: -0.55px;
}}

.studio-hero-sub-motion {{
    color: {tm};
    font-size: 13px;
    font-weight: 400;
}}

.studio-starter-card {{
    background-color: {surface_bg};
    background-image: none;
    color: {ts};
    border: 1px solid {card_border};
    border-radius: {r_ctrl}px;
    padding: 10px 14px;
    font-size: 13.5px;
    box-shadow: {shadow_card};
    transition: background-color 160ms cubic-bezier(0.16, 1, 0.3, 1), border-color 160ms ease, color 160ms ease, box-shadow 160ms ease;
}}

.studio-starter-card:hover {{
    background-color: {hover_bg};
    border-color: {accent_border};
    color: {tp};
    box-shadow: {shadow_card_hover};
}}

.studio-composer-tray {{
    background-color: {surface_bg};
    background-image: none;
    border: 1px solid {card_border};
    border-radius: {r_tray}px;
    padding: 6px;
    box-shadow: {shadow_card};
    transition: border-color 160ms ease, box-shadow 160ms ease;
}}

.studio-composer-inner {{
    background-color: {input_bg};
    background-image: none;
    border: 1px solid {border_default};
    border-radius: {r_composer_inner}px;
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
    caret-color: {tp};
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
    background-color: {hover_bg};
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
    background-color: {hover_bg};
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
    background-color: {accent_hover};
    border-color: {accent_hover};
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
    background-color: {surface_bg};
    background-image: none;
    border: 1px solid {card_border};
    border-radius: {r_card}px;
    padding: {pad_card};
    box-shadow: {shadow_card};
}}

.studio-card-title {{
    color: {tp};
    font-family: "Plus Jakarta Sans", "DM Sans", "Adwaita Sans", sans-serif;
    font-size: 15px;
    font-weight: 600;
}}

.studio-card-selectable {{
    background-color: {input_bg};
    background-image: none;
    color: {tp};
    border: 1px solid {border_subtle};
    border-radius: {r_ctrl}px;
    padding: 10px 12px;
    box-shadow: none;
    transition: background-color 150ms ease, border-color 150ms ease;
}}

.studio-card-selectable:hover {{
    background-color: {hover_bg};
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
    background-color: {accent_hover};
    border-color: {accent_hover};
}}

.studio-secondary-btn {{
    background-color: {raised_bg};
    background-image: none;
    color: {ts};
    border: 1px solid {border_default};
    border-radius: {r_ctrl}px;
    padding: 6px 12px;
    min-height: 30px;
    font-size: 12px;
    font-weight: 500;
    box-shadow: none;
}}

.studio-secondary-btn:hover {{
    background-color: {hover_bg};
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
    background-color: {input_bg};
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
    background-color: {popover_bg};
    color: {tp};
    font-family: "DM Sans", "Adwaita Sans", "Noto Sans", sans-serif;
    font-variation-settings: "opsz" 14;
    border: 1px solid {border_strong};
    border-radius: {r_win}px;
    box-shadow: {shadow_modal};
}}

.studio-modal-rail {{
    background-color: {shell_bg};
    border-right: 1px solid {border_subtle};
    padding: 12px;
}}

.studio-shell-window progressbar trough {{
    background-color: {input_bg};
    border-radius: 999px;
    min-height: 8px;
}}

.studio-shell-window progressbar progress {{
    background-color: {accent};
    border-radius: 999px;
    min-height: 8px;
}}

.studio-participant-chip {{
    background-color: {surface_bg};
    border: 1px solid {border_subtle};
    border-radius: 999px;
    padding: 2px 6px 2px 6px;
    min-height: 26px;
}}

.studio-participant-chip.studio-participant-speaking {{
    background-color: {accent_soft};
    border-color: {accent_border};
}}

.studio-participant-name {{
    color: {tp};
    font-size: 12px;
    font-weight: 600;
}}

.studio-participant-model {{
    color: {tm};
    font-size: 11px;
    font-family: "JetBrains Mono", "Adwaita Mono", monospace;
}}

.studio-participant-remove-btn {{
    background: transparent;
    border: none;
    color: {tm};
    padding: 0 4px;
    min-width: 18px;
    min-height: 18px;
    border-radius: 999px;
}}

.studio-participant-remove-btn:hover {{
    background-color: {hover_bg};
    color: {tp};
}}

.studio-subagent-step {{
    background-color: {input_bg};
    border: 1px solid {border_subtle};
    border-left: 2px solid {accent};
    border-radius: {r_ctrl}px;
    padding: 6px 10px;
}}

.studio-subagent-badge {{
    background-color: {accent_soft};
    color: {accent};
    border: 1px solid {accent_border};
    border-radius: 999px;
    padding: 1px 8px;
    font-size: 11px;
    font-weight: 600;
}}

.studio-debate-btn {{
    background-color: {surface_bg};
    color: {tp};
    border: 1px solid {accent_border};
    border-radius: {r_ctrl}px;
    padding: 5px 12px;
    font-size: 12px;
    font-weight: 600;
}}

.studio-debate-btn:hover {{
    background-color: {accent_soft};
    color: {accent};
}}

/* Dedicated Voice Chat Stage (VoiceStage) */
.voice-stage-root {{
    background-color: transparent;
    padding: 8px 18px 12px 18px;
}}

.voice-stage-topbar {{
    padding: 2px 4px 8px 4px;
    border-bottom: 1px solid {border_subtle};
}}

.voice-status-badge {{
    background-color: {surface_bg};
    color: {ts};
    border: 1px solid {border_subtle};
    border-radius: 999px;
    padding: 4px 12px;
    font-size: 12px;
    font-weight: 500;
    font-feature-settings: "tnum";
}}

.voice-caption-card {{
    background-color: {surface_bg};
    border: 1px solid {card_border};
    border-radius: {r_card}px;
    padding: 10px 18px;
    box-shadow: {shadow_card};
}}

.voice-caption-user {{
    color: {tm};
    font-size: 13px;
    font-weight: 500;
}}

.voice-caption-assistant {{
    color: {tp};
    font-family: "DM Sans", "Adwaita Sans", "Noto Sans", sans-serif;
    font-variation-settings: "opsz" 14;
    font-size: 15px;
    font-weight: 400;
}}

.voice-handoff-pill {{
    background-color: {accent_soft};
    color: {accent};
    border: 1px solid {accent_border};
    border-radius: 999px;
    padding: 6px 14px;
    font-size: 12.5px;
    font-weight: 600;
    box-shadow: none;
}}

.voice-handoff-pill:hover {{
    background-color: {hover_bg};
    color: {tp};
}}

.voice-dock {{
    background-color: {surface_bg};
    border: 1px solid {card_border};
    border-radius: 999px;
    padding: 8px 14px;
    box-shadow: {shadow_card};
}}

.voice-primary-btn {{
    background-color: {accent};
    background-image: none;
    color: {accent_fg};
    border: 1px solid {accent};
    border-radius: 999px;
    min-width: 50px;
    min-height: 50px;
    padding: 0px 18px;
    font-size: 13.5px;
    font-weight: 600;
    box-shadow: none;
    transition: background-color 160ms ease, border-color 160ms ease, transform 150ms ease;
}}

.voice-primary-btn:hover {{
    background-color: {accent_hover};
    border-color: {accent_hover};
}}

.voice-primary-btn.voice-recording {{
    background-color: {danger_solid};
    border-color: {danger_border};
    color: #ffffff;
}}

.voice-primary-btn.voice-speaking {{
    background-color: {raised_bg};
    border-color: {accent_border};
    color: {tp};
}}

.voice-dock-btn {{
    background-color: transparent;
    background-image: none;
    color: {ts};
    border: 1px solid transparent;
    border-radius: 999px;
    min-height: 38px;
    padding: 6px 14px;
    font-size: 12.5px;
    font-weight: 500;
    box-shadow: none;
}}

.voice-dock-btn:hover {{
    background-color: {hover_bg};
    color: {tp};
}}

.voice-dock-btn.voice-dock-active {{
    background-color: {accent_soft};
    border-color: {accent_border};
    color: {accent};
}}

/* Blaze Cyber Security Mode — Warning Banner, 3-Character Lock & Audit Cards */
.studio-cyber-warning-banner {{
    background-color: rgba(217, 119, 6, 0.14);
    border: 1.5px solid #d97706;
    border-radius: {r_card}px;
    padding: 10px 14px;
    margin-bottom: 4px;
    box-shadow: {shadow_card};
}}

.studio-cyber-warning-title {{
    color: {tp};
    font-family: "Plus Jakarta Sans", "DM Sans", sans-serif;
    font-size: 13.5px;
    font-weight: 700;
}}

.studio-cyber-warning-sub {{
    color: {ts};
    font-size: 12px;
    font-weight: 400;
}}

.studio-cyber-chip {{
    background-color: {surface_bg};
    color: {tp};
    border: 1px solid {border_default};
    border-radius: 999px;
    padding: 2px 8px;
    font-size: 11px;
    font-weight: 600;
}}

.cyber-locked-character {{
    opacity: 0.36;
}}

.studio-shell-window .cyber-finding-card {{
    border-left: 3px solid {accent};
}}

.studio-shell-window .cyber-poc-card {{
    border: 1px solid #d97706;
    background-color: rgba(217, 119, 6, 0.08);
}}

.cyber-badge {{
    border-radius: 999px;
    padding: 2px 8px;
    font-size: 11px;
    font-weight: 700;
    border: 1px solid {border_subtle};
    background-color: {raised_bg};
    color: {tp};
}}

.cyber-sev-critical {{
    background-color: {cyber_crit_bg};
    border-color: {cyber_crit_bd};
    color: {cyber_crit_fg};
}}

.cyber-sev-high {{
    background-color: {cyber_high_bg};
    border-color: {cyber_high_bd};
    color: {cyber_high_fg};
}}

.cyber-sev-medium {{
    background-color: {cyber_med_bg};
    border-color: {cyber_med_bd};
    color: {cyber_med_fg};
}}

.cyber-sev-low,
.cyber-sev-info {{
    background-color: {cyber_low_bg};
    border-color: {cyber_low_bd};
    color: {cyber_low_fg};
}}

.cyber-status-confirmed {{
    background-color: {cyber_conf_bg};
    border-color: {cyber_conf_bd};
    color: {cyber_conf_fg};
}}

.cyber-status-hypothesis {{
    background-color: {cyber_hyp_bg};
    border-color: {cyber_hyp_bd};
    color: {cyber_hyp_fg};
}}

.cyber-status-false-positive {{
    background-color: {raised_bg};
    border-color: {border_default};
    color: {tm};
}}
"#,
        cyber_crit_bg = cyber_crit_bg,
        cyber_crit_bd = cyber_crit_bd,
        cyber_crit_fg = cyber_crit_fg,
        cyber_high_bg = cyber_high_bg,
        cyber_high_bd = cyber_high_bd,
        cyber_high_fg = cyber_high_fg,
        cyber_med_bg = cyber_med_bg,
        cyber_med_bd = cyber_med_bd,
        cyber_med_fg = cyber_med_fg,
        cyber_low_bg = cyber_low_bg,
        cyber_low_bd = cyber_low_bd,
        cyber_low_fg = cyber_low_fg,
        cyber_conf_bg = cyber_conf_bg,
        cyber_conf_bd = cyber_conf_bd,
        cyber_conf_fg = cyber_conf_fg,
        cyber_hyp_bg = cyber_hyp_bg,
        cyber_hyp_bd = cyber_hyp_bd,
        cyber_hyp_fg = cyber_hyp_fg,
        preset = cfg.preset.id(),
        shell_hex = tk.shell_hex,
        canvas_hex = tk.canvas_hex,
        surface_hex = tk.surface_hex,
        raised_hex = tk.raised_hex,
        shell_bg = tk.shell_bg,
        chrome_bar_bg = chrome_bar_bg,
        canvas_bg = tk.canvas_bg,
        surface_bg = tk.surface_bg,
        raised_bg = tk.raised_bg,
        hover_bg = tk.hover_bg,
        input_bg = tk.input_bg,
        popover_bg = tk.popover_bg,
        accent = tk.accent_hex,
        accent_hover = tk.accent_hover_hex,
        accent_fg = tk.accent_fg,
        tp = tk.text_primary,
        ts = tk.text_secondary,
        tm = tk.text_muted,
        border_subtle = tk.border_subtle,
        border_default = tk.border_default,
        border_strong = tk.border_strong,
        card_border = card_border,
        card_hover_border = card_hover_border,
        shell_shadow = shell_shadow,
        canvas_shadow = canvas_shadow,
        shadow_card = tk.shadow_card,
        shadow_card_hover = tk.shadow_card_hover,
        shadow_modal = tk.shadow_modal,
        accent_soft = tk.accent_soft_bg,
        accent_border = tk.accent_border,
        image_outline = tk.image_outline,
        danger_solid = tk.danger_solid,
        danger_border = danger_border,
        r_win = r_win,
        r_card = r_card,
        r_ctrl = r_ctrl,
        r_inner = r_inner,
        r_tray = r_tray,
        r_composer_inner = r_composer_inner,
        pad_card = pad_card,
        pad_inner = pad_inner,
        pad_icon = pad_icon,
        base_font = base_font,
    )
}

/// Generates a clean copyable Rust `ThemeTokens` struct preview for the Theme Studio export tab.
pub fn generate_rust_theme_struct(cfg: &BlazeAppearanceConfig) -> String {
    let tk = resolve_theme_tokens(cfg);
    let header_comment = t(
        "BlazeOS Birleşik Tema Tokenları (GTK4 + Niri GPU Blur)",
        "BlazeOS Unified Theme Tokens (GTK4 + Niri GPU Blur)",
    );
    format!(
        r#"// {header_comment}
#[derive(Debug, Clone, Copy)]
pub struct ThemeTokens {{
    pub preset_id: &'static str,
    pub is_light: bool,
    pub is_glass: bool,
    pub blur_passes: u8,
    pub glass_opacity_pct: u8,
    pub surface_shell: &'static str,
    pub surface_canvas: &'static str,
    pub surface_elevated: &'static str,
    pub accent_hex: &'static str,
    pub accent_fg: &'static str,
    pub text_primary: &'static str,
    pub text_secondary: &'static str,
    pub radius_window: u16,
    pub radius_card: u16,
    pub radius_control: u16,
    pub border_contrast: u8,
}}

pub const ACTIVE_THEME: ThemeTokens = ThemeTokens {{
    preset_id: "{preset}",
    is_light: {is_light},
    is_glass: {is_glass},
    blur_passes: {blur_passes},
    glass_opacity_pct: {opacity},
    surface_shell: "{shell}",
    surface_canvas: "{canvas}",
    surface_elevated: "{elevated}",
    accent_hex: "{accent}",
    accent_fg: "{accent_fg}",
    text_primary: "{tp}",
    text_secondary: "{ts}",
    radius_window: {r_win},
    radius_card: {r_card},
    radius_control: {r_ctrl},
    border_contrast: {bc},
}};"#,
        header_comment = header_comment,
        preset = cfg.preset.id(),
        is_light = tk.is_light,
        is_glass = tk.is_glass,
        blur_passes = tk.blur_passes,
        opacity = tk.glass_opacity_pct,
        shell = tk.shell_bg,
        canvas = tk.canvas_bg,
        elevated = tk.surface_bg,
        accent = tk.accent_hex,
        accent_fg = tk.accent_fg,
        tp = tk.text_primary,
        ts = tk.text_secondary,
        r_win = tk.radius_window,
        r_card = tk.radius_card,
        r_ctrl = tk.radius_control,
        bc = cfg.clamped_border_contrast(),
    )
}

/// Manages a live GTK4 `CssProvider` on the default display so Studio theme edits
/// (and external SolarUI Settings theme changes) apply immediately with zero restart.
#[derive(Clone)]
pub struct LiveStudioCssManager {
    provider: CssProvider,
}

impl LiveStudioCssManager {
    pub fn attach(initial: &BlazeAppearanceConfig) -> Self {
        let provider = CssProvider::new();
        set_studio_is_light_active(initial.preset.is_light());
        if let Some(settings) = gtk4::Settings::default() {
            settings.set_gtk_application_prefer_dark_theme(!initial.preset.is_light());
        }
        provider.load_from_string(&generate_studio_gtk4_css(initial));
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_USER + 10,
            );
        }
        let mgr = Self { provider };
        let mgr_watch = mgr.clone();
        crate::appearance_sync::install_live_theme_watcher(move |next_cfg| {
            mgr_watch.apply(next_cfg);
        });
        mgr
    }

    pub fn apply(&self, cfg: &BlazeAppearanceConfig) {
        set_studio_is_light_active(cfg.preset.is_light());
        if let Some(settings) = gtk4::Settings::default() {
            settings.set_gtk_application_prefer_dark_theme(!cfg.preset.is_light());
        }
        self.provider.load_from_string(&generate_studio_gtk4_css(cfg));
    }
}

/// Draws the minimalist Blaze AI Motion geometric prism mark using Cairo,
/// automatically adapting contrast between Dark and Light themes.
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
        if studio_is_light_active() {
            grad.add_color_stop_rgba(0.0, 0.08, 0.09, 0.11, 0.96);
            grad.add_color_stop_rgba(0.58, 0.24, 0.26, 0.30, 0.90);
            grad.add_color_stop_rgba(1.0, 0.42, 0.44, 0.50, 0.65);
        } else {
            grad.add_color_stop_rgba(0.0, 0.96, 0.96, 0.97, 0.95);
            grad.add_color_stop_rgba(0.58, 0.72, 0.74, 0.78, 0.88);
            grad.add_color_stop_rgba(1.0, 0.42, 0.44, 0.50, 0.55);
        }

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
    pub today_tokens_est: u64,
    pub daily_budget_tokens: u64,
    pub estimated_saved_tokens: u64,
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
    let mut subagent_steps_count = 0u64;
    let mut cached_followup_turns = 0u64;

    let mut process_messages = |msgs: &[ChatMessage]| {
        if !msgs.is_empty() {
            seen_sessions += 1;
        }
        let mut user_turns_in_session = 0u64;
        for m in msgs {
            if m.role == ChatRole::SystemNote {
                continue;
            }
            total_messages += 1;
            subagent_steps_count += m.subagent_steps.len() as u64;
            let tok = ((m.content.chars().count() as u64) / 4).max(1);
            match m.role {
                ChatRole::User => {
                    input_tokens_est += tok;
                    if user_turns_in_session > 0 {
                        cached_followup_turns += 1;
                    }
                    user_turns_in_session += 1;
                }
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

    let today_tokens_est = daily_counts.get(&today).map(|(_, t)| *t).unwrap_or(0);
    let daily_budget_tokens = 250_000_u64;
    let estimated_saved_tokens = cached_followup_turns * 620 + subagent_steps_count * 240;

    LocalUsageSnapshot {
        project_count: cfg.ai_recent_projects.len(),
        installed_local_models,
        configured_providers,
        total_sessions: seen_sessions.max(store.session_index.sessions.len()),
        total_messages,
        input_tokens_est,
        output_tokens_est,
        today_tokens_est,
        daily_budget_tokens,
        estimated_saved_tokens,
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
        let is_light = studio_is_light_active();
        if is_light {
            cr.set_source_rgba(0.32, 0.34, 0.40, 0.90);
        } else {
            cr.set_source_rgba(0.55, 0.56, 0.62, 0.90);
        }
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
                0 => {
                    if is_light {
                        cr.set_source_rgba(0.04, 0.04, 0.06, 0.075);
                    } else {
                        cr.set_source_rgba(1.0, 1.0, 1.0, 0.065);
                    }
                }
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
    use solar_common::{normalize_hex_color, BlazeThemePreset, BLAZE_ACCENT_SWATCHES};

    #[test]
    fn studio_theme_css_and_rust_export_generate_valid_tokens() {
        let mut cfg = BlazeAppearanceConfig::default();
        let css = generate_studio_gtk4_css(&cfg);
        assert!(css.contains("#0f0f11"));
        assert!(css.contains("#38bdf8"));
        assert!(css.contains(".studio-composer-tray"));
        assert!(css.contains(".studio-composer-inner"));
        assert!(css.contains(".voice-stage-root"));
        assert!(css.contains("font-variation-settings: \"opsz\" 14;"));

        cfg.preset = BlazeThemePreset::PorcelainLight;
        let css_light = generate_studio_gtk4_css(&cfg);
        assert!(css_light.contains("#09090b"));
        assert!(css_light.contains("border: 1px solid transparent;"));
        assert!(css_light.contains("#991b1b"));
        assert!(css_light.contains("#9a3412"));
        assert!(css_light.contains("#854d0e"));
        assert!(css_light.contains("#065f46"));
        assert!(css_light.contains("#1e40af"));
        assert!(!css_light.contains("#fca5a5"));
        assert!(!css_light.contains("#6ee7b7"));

        cfg.preset = BlazeThemePreset::FrostedDark;
        cfg.glass_opacity_pct = 74;
        let css_glass = generate_studio_gtk4_css(&cfg);
        assert!(css_glass.contains("rgba(16, 18, 24, 0.780)"));
        assert!(css_glass.contains("inset 0 1px 0 rgba("));
        assert!(!css_glass.contains("inset 0 1px 0 inset"));

        cfg.preset = BlazeThemePreset::FrostedLight;
        let css_glass_light = generate_studio_gtk4_css(&cfg);
        assert!(css_glass_light.contains("inset 0 1px 0 rgba("));
        assert!(!css_glass_light.contains("inset 0 1px 0 inset"));

        cfg.preset = BlazeThemePreset::PureOled;
        cfg.accent_hex = "#e0573c".to_string();
        cfg.radius_scale = StudioRadiusScale::Soft;
        let css2 = generate_studio_gtk4_css(&cfg);
        assert!(css2.contains("#000000"));
        assert!(css2.contains("#e0573c"));
        assert!(css2.contains("20px"));
        assert!(css2.contains("font-variation-settings: \"opsz\" 14;"));

        let rust_code = generate_rust_theme_struct(&cfg);
        assert!(rust_code.contains("pure-oled"));
        assert!(rust_code.contains("#e0573c"));
        assert_eq!(contrasting_fg_for_hex("#e4e4e7"), "#09090b");
        assert_eq!(contrasting_fg_for_hex("#2563eb"), "#ffffff");
        assert_eq!(normalize_hex_color("f97"), "#ff9977");
        assert_eq!(normalize_hex_color("invalid"), "#38bdf8");
        assert!(!BlazeThemePreset::AntigravityObsidian.description().is_empty());
        assert!(!studio_radius_label(StudioRadiusScale::Balanced).is_empty());
        assert!(!studio_density_label(StudioDensityMode::Comfortable).is_empty());
        assert!(!BLAZE_ACCENT_SWATCHES[0].display_name().is_empty());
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
                    character_id: None,
                    model_tag: String::new(),
                    suggested_actions: Vec::new(),
                    thinking_text: String::new(),
                    file_proposals: Vec::new(),
                    web_links: Vec::new(),
                    command_proposals: Vec::new(),
                    tool_steps: Vec::new(),
                    plan_cards: Vec::new(),
                    subagent_steps: Vec::new(),
                    generated_images: Vec::new(),
                    attached_image_count: 0,
                    changed_files: Vec::new(),
                    grill_cards: Vec::new(),
                    character_learnings: Vec::new(),
                    duration_secs: 0,
                    cyber_findings: Vec::new(),
                    cyber_audit_summary: String::new(),
                    cyber_evidence_count: 0,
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
                    character_id: Some(solar_common::CompanionCharacter::Stolas),
                    model_tag: String::new(),
                    suggested_actions: Vec::new(),
                    thinking_text: String::new(),
                    file_proposals: Vec::new(),
                    web_links: Vec::new(),
                    command_proposals: Vec::new(),
                    tool_steps: Vec::new(),
                    plan_cards: Vec::new(),
                    subagent_steps: Vec::new(),
                    generated_images: Vec::new(),
                    attached_image_count: 0,
                    changed_files: Vec::new(),
                    grill_cards: Vec::new(),
                    character_learnings: Vec::new(),
                    duration_secs: 0,
                    cyber_findings: Vec::new(),
                    cyber_audit_summary: String::new(),
                    cyber_evidence_count: 0,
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
