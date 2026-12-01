use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{CssProvider, DrawingArea};
use solar_common::{resolve_theme_tokens, BlazeAppearanceConfig, SolarConfig};
use std::cell::{Cell, RefCell};
use std::fs;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

thread_local! {
    static AKREP_APPEARANCE: RefCell<BlazeAppearanceConfig> =
        RefCell::new(SolarConfig::load().effective_appearance());
    static AKREP_REDRAW_TARGETS: RefCell<Vec<glib::WeakRef<DrawingArea>>> =
        const { RefCell::new(Vec::new()) };
}

pub fn current_akrep_appearance() -> BlazeAppearanceConfig {
    AKREP_APPEARANCE.with(|c| c.borrow().clone())
}

pub fn register_theme_redraw_widget(area: &DrawingArea) {
    let weak = area.downgrade();
    AKREP_REDRAW_TARGETS.with(|list| {
        let mut guard = list.borrow_mut();
        guard.retain(|w| w.upgrade().is_some());
        guard.push(weak);
    });
}

fn notify_redraw_targets() {
    AKREP_REDRAW_TARGETS.with(|list| {
        let mut guard = list.borrow_mut();
        guard.retain(|w| {
            if let Some(area) = w.upgrade() {
                area.queue_draw();
                true
            } else {
                false
            }
        });
    });
}

/// Generates the unified BlazeOS GTK4 stylesheet for Akrep Security Center across all
/// 8 Dark, Light (Better-UI 3-layer shadows), and Real Niri GPU Frosted Glass themes.
pub fn generate_akrep_css(cfg: &BlazeAppearanceConfig) -> String {
    let tk = resolve_theme_tokens(cfg);
    let r_win = tk.radius_window;
    let r_card = tk.radius_card;
    let r_ctrl = tk.radius_control;
    let r_inner = tk.radius_inner;
    let card_border = if tk.is_light && !tk.is_glass {
        "transparent".to_string()
    } else {
        tk.border_subtle.clone()
    };
    let card_hover_border = if tk.is_light && !tk.is_glass {
        "transparent".to_string()
    } else {
        tk.border_default.clone()
    };
    let topbar_bg = if tk.is_glass {
        "transparent".to_string()
    } else {
        tk.shell_bg.clone()
    };
    let rail_bg = tk.canvas_bg.clone();
    let warn_border = if tk.is_light {
        "rgba(180, 83, 9, 0.34)"
    } else {
        "rgba(245, 158, 11, 0.35)"
    };
    let danger_border = if tk.is_light {
        "rgba(185, 28, 28, 0.36)"
    } else {
        "rgba(239, 68, 68, 0.40)"
    };
    let pos_border = if tk.is_light {
        "rgba(21, 128, 61, 0.32)"
    } else {
        "rgba(74, 222, 128, 0.34)"
    };
    let slider_knob = if tk.is_light { "#ffffff" } else { "#f4f4f5" };
    let pad_icon = tk.pad_control_icon_side;
    let (ar, ag, ab) = tk.accent_rgb;

    format!(
        r#"/* BlazeOS Akrep Security Center — Unified Theme ({preset}) */
window.akrep-window {{
    background-color: {shell_bg};
    color: {tp};
    font-family: "DM Sans", "Adwaita Sans", "Noto Sans", sans-serif;
    font-variation-settings: "opsz" 14;
    font-feature-settings: "tnum";
}}
window.akrep-modal {{
    background-color: {popover_bg};
    color: {tp};
    border: 1px solid {border_default};
    border-radius: {r_win}px;
    box-shadow: {shadow_modal};
    font-family: "DM Sans", "Adwaita Sans", "Noto Sans", sans-serif;
    font-variation-settings: "opsz" 14;
    font-feature-settings: "tnum";
}}
headerbar.akrep-headerbar {{
    background-color: {topbar_bg};
    background-image: none;
    border-bottom: 1px solid {border_subtle};
    color: {tp};
    min-height: 40px;
    box-shadow: none;
}}

/* Visible keyboard focus ring everywhere */
window.akrep-window button:focus-visible,
window.akrep-window entry:focus-visible,
window.akrep-window checkbutton:focus-visible,
window.akrep-window switch:focus-visible,
window.akrep-window expander title:focus-visible,
window.akrep-modal button:focus-visible,
window.akrep-modal entry:focus-visible,
window.akrep-modal checkbutton:focus-visible,
window.akrep-modal switch:focus-visible,
window.akrep-modal expander title:focus-visible {{
    outline: 2px solid {accent_focus};
    outline-offset: 2px;
}}

/* Sidebar navigation rail */
.akrep-rail {{
    background-color: {rail_bg};
    border-right: 1px solid {border_subtle};
    padding: 16px 12px;
}}
.akrep-brand-title {{
    font-size: 16px;
    font-weight: 600;
    color: {tp};
    letter-spacing: -0.15px;
}}
.akrep-brand-sub {{
    font-size: 12px;
    font-weight: 400;
    color: {tm};
}}
button.akrep-nav-btn {{
    background-color: transparent;
    background-image: none;
    color: {ts};
    border-radius: {r_ctrl}px;
    padding: 0 12px 0 {pad_icon}px;
    min-height: 36px;
    border: 1px solid transparent;
    font-size: 13.5px;
    font-weight: 400;
    box-shadow: none;
    transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                color 150ms cubic-bezier(0.22, 1, 0.36, 1);
}}
button.akrep-nav-btn image {{
    color: {tm};
}}
button.akrep-nav-btn:hover {{
    background-color: {hover_bg};
    color: {tp};
}}
button.akrep-nav-btn:hover image {{
    color: {ts};
}}
button.akrep-nav-btn-active {{
    background-color: {accent_soft};
    color: {tp};
    border-color: {accent_border};
    font-weight: 600;
}}
button.akrep-nav-btn-active:hover {{
    background-color: {accent_soft};
    color: {tp};
}}
button.akrep-nav-btn-active image {{
    color: {accent};
}}
.akrep-nav-indicator {{
    min-width: 3px;
    min-height: 16px;
    border-radius: 2px;
    background-color: transparent;
    transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1);
}}
button.akrep-nav-btn-active .akrep-nav-indicator {{
    background-color: {accent};
}}

/* Compact single-line top bar */
.akrep-topbar {{
    background-color: {topbar_bg};
    border-bottom: 1px solid {border_subtle};
    padding: 12px 24px;
    min-height: 52px;
}}
.akrep-topbar-notices {{
    padding: 12px 24px 0 24px;
}}

/* Overview overall status block (single Unslop visual focal point) */
.akrep-hero-card {{
    background-color: {surface_bg};
    border: 1px solid {card_border};
    border-radius: {r_card}px;
    padding: 20px 24px;
    box-shadow: {shadow_card};
}}
.akrep-hero-title {{
    font-size: 22px;
    font-weight: 600;
    color: {tp};
    letter-spacing: -0.3px;
}}

.akrep-defense-pill {{
    background-color: {raised_bg};
    border: 1px solid {border_subtle};
    border-radius: {r_inner}px;
    padding: 4px 10px;
}}
.akrep-defense-pill-label {{
    color: {ts};
    font-size: 12px;
    font-weight: 500;
}}

/* Cards & nested rows */
.akrep-detail-box {{
    background-color: {surface_bg};
    border: 1px solid {card_border};
    border-radius: {r_card}px;
    padding: 16px 20px;
    box-shadow: {shadow_card};
}}
.akrep-override-card {{
    background-color: {surface_bg};
    border: 1px solid {warn_border};
    border-radius: {r_card}px;
    padding: 16px 20px;
    box-shadow: {shadow_card};
}}
.akrep-diff-row {{
    background-color: {canvas_bg};
    border: 1px solid {border_subtle};
    border-radius: {r_ctrl}px;
    padding: 12px;
}}
button.akrep-card {{
    background-color: {surface_bg};
    background-image: none;
    border: 1px solid {card_border};
    border-radius: {r_card}px;
    padding: 16px 20px;
    color: {tp};
    box-shadow: {shadow_card};
    transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                box-shadow 150ms cubic-bezier(0.22, 1, 0.36, 1),
                transform 150ms cubic-bezier(0.22, 1, 0.36, 1);
}}
button.akrep-card:hover {{
    background-color: {hover_bg};
    border-color: {card_hover_border};
    box-shadow: {shadow_card_hover};
}}
button.akrep-card:active {{
    transform: scale(0.98);
}}

/* Quiet inline notices */
.akrep-offline-banner {{
    background-color: {surface_bg};
    border: 1px solid {warn_border};
    border-radius: {r_ctrl}px;
    padding: 12px 16px;
    color: {tp};
}}
.akrep-high-risk-banner {{
    background-color: {surface_bg};
    border: 1px solid {danger_border};
    border-radius: {r_ctrl}px;
    padding: 12px 16px;
    color: {tp};
}}
.akrep-toast-ok {{
    background-color: {surface_bg};
    border: 1px solid {pos_border};
    border-radius: {r_ctrl}px;
    padding: 12px 16px;
    color: {tp};
}}
.akrep-toast-err {{
    background-color: {surface_bg};
    border: 1px solid {danger_border};
    border-radius: {r_ctrl}px;
    padding: 12px 16px;
    color: {tp};
}}
.akrep-toast-info {{
    background-color: {surface_bg};
    border: 1px solid {border_default};
    border-radius: {r_ctrl}px;
    padding: 12px 16px;
    color: {tp};
}}

/* Compact header tags & icon buttons */
button.akrep-tag-btn {{
    background-color: {surface_bg};
    background-image: none;
    color: {ts};
    border: 1px solid {border_subtle};
    border-radius: {r_inner}px;
    padding: 4px 12px;
    min-height: 28px;
    font-size: 12px;
    font-weight: 500;
    box-shadow: none;
    transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                transform 150ms cubic-bezier(0.22, 1, 0.36, 1);
}}
button.akrep-tag-btn:hover {{
    background-color: {hover_bg};
    border-color: {border_strong};
    color: {tp};
}}
button.akrep-tag-btn:active {{
    transform: scale(0.98);
}}
button.akrep-icon-btn {{
    background-color: {surface_bg};
    background-image: none;
    color: {ts};
    border: 1px solid {border_subtle};
    border-radius: {r_inner}px;
    padding: 4px 8px;
    min-width: 28px;
    min-height: 28px;
    box-shadow: none;
    transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                transform 150ms cubic-bezier(0.22, 1, 0.36, 1);
}}
button.akrep-icon-btn:hover {{
    background-color: {hover_bg};
    border-color: {border_strong};
    color: {tp};
}}
button.akrep-icon-btn:active {{
    transform: scale(0.98);
}}

/* Primary, secondary, segmented and destructive buttons */
button.akrep-primary-btn {{
    background-color: {accent};
    background-image: none;
    color: {accent_fg};
    border: 1px solid {accent};
    border-radius: {r_ctrl}px;
    padding: 8px 16px;
    min-height: 36px;
    font-size: 13.5px;
    font-weight: 600;
    box-shadow: none;
    transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                transform 150ms cubic-bezier(0.22, 1, 0.36, 1);
}}
button.akrep-primary-btn:hover {{
    background-color: {accent_hover};
    border-color: {accent_hover};
    color: {accent_fg};
}}
button.akrep-primary-btn:active {{
    transform: scale(0.98);
}}
button.akrep-ghost-btn {{
    background-color: {raised_bg};
    background-image: none;
    color: {tp};
    border: 1px solid {border_default};
    border-radius: {r_ctrl}px;
    padding: 8px 12px;
    min-height: 36px;
    font-size: 13px;
    font-weight: 500;
    box-shadow: none;
    transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                transform 150ms cubic-bezier(0.22, 1, 0.36, 1);
}}
button.akrep-ghost-btn:hover {{
    background-color: {hover_bg};
    border-color: {border_strong};
    color: {tp};
}}
button.akrep-ghost-btn:active {{
    transform: scale(0.98);
}}
button.akrep-seg-btn {{
    background-color: {canvas_bg};
    background-image: none;
    color: {ts};
    border: 1px solid {border_subtle};
    border-radius: {r_ctrl}px;
    padding: 8px 12px;
    min-height: 36px;
    font-size: 13px;
    font-weight: 400;
    box-shadow: none;
    transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                transform 150ms cubic-bezier(0.22, 1, 0.36, 1);
}}
button.akrep-seg-btn:hover {{
    background-color: {hover_bg};
    border-color: {border_default};
    color: {tp};
}}
button.akrep-seg-btn:active {{
    transform: scale(0.98);
}}
button.akrep-seg-active {{
    background-color: {accent_soft};
    background-image: none;
    color: {tp};
    border: 1px solid {accent_border};
    border-radius: {r_ctrl}px;
    padding: 8px 12px;
    min-height: 36px;
    font-size: 13px;
    font-weight: 600;
    box-shadow: none;
    transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                transform 150ms cubic-bezier(0.22, 1, 0.36, 1);
}}
button.akrep-seg-active:hover {{
    background-color: {hover_bg};
}}
button.akrep-seg-active:active {{
    transform: scale(0.98);
}}
button.akrep-danger-btn {{
    background-color: {raised_bg};
    background-image: none;
    color: {danger};
    border: 1px solid {danger_border};
    border-radius: {r_ctrl}px;
    padding: 8px 12px;
    min-height: 36px;
    font-size: 13px;
    font-weight: 500;
    box-shadow: none;
    transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                transform 150ms cubic-bezier(0.22, 1, 0.36, 1);
}}
button.akrep-danger-btn:hover {{
    background-color: {danger_soft};
    border-color: {danger};
    color: {danger};
}}
button.akrep-danger-btn:active {{
    transform: scale(0.98);
}}
button.akrep-danger-solid-btn {{
    background-color: {danger_solid};
    background-image: none;
    color: #ffffff;
    border: 1px solid {danger_solid};
    border-radius: {r_ctrl}px;
    padding: 8px 16px;
    min-height: 36px;
    font-size: 13.5px;
    font-weight: 600;
    box-shadow: none;
    transition: opacity 150ms ease, transform 150ms cubic-bezier(0.22, 1, 0.36, 1);
}}
button.akrep-danger-solid-btn:hover {{
    opacity: 0.92;
}}
button.akrep-danger-solid-btn:active {{
    transform: scale(0.98);
}}

/* Type scale */
.akrep-title {{
    font-size: 20px;
    font-weight: 600;
    color: {tp};
    letter-spacing: -0.25px;
}}
.akrep-section-hdr {{
    font-size: 16px;
    font-weight: 600;
    color: {tp};
    letter-spacing: -0.15px;
}}
.akrep-card-title {{
    font-size: 14px;
    font-weight: 600;
    color: {tp};
}}
.akrep-subtitle {{
    font-size: 13px;
    font-weight: 400;
    color: {ts};
}}
.akrep-meta {{
    font-size: 12px;
    font-weight: 400;
    color: {tm};
    font-feature-settings: "tnum";
}}
.akrep-mono {{
    font-family: "JetBrains Mono", monospace;
    font-size: 12px;
    font-weight: 400;
    color: {ts};
    font-feature-settings: "tnum";
}}
.akrep-metric-key {{
    color: {tm};
    font-size: 13px;
    font-weight: 400;
}}
.akrep-metric-val {{
    color: {tp};
    font-size: 13px;
    font-weight: 500;
    font-feature-settings: "tnum";
}}
.akrep-tag {{
    background-color: {raised_bg};
    color: {ts};
    border: 1px solid {border_subtle};
    border-radius: {r_inner}px;
    padding: 2px 8px;
    font-size: 12px;
    font-weight: 500;
}}

/* Quiet status dots (8px) + plain text labels */
.akrep-dot {{
    min-width: 8px;
    min-height: 8px;
    border-radius: 999px;
}}
.akrep-dot.akrep-sev-protected,
.akrep-dot.akrep-sev-normal {{
    background-color: {pos};
}}
.akrep-dot.akrep-sev-attention,
.akrep-dot.akrep-sev-warning {{
    background-color: {warn};
}}
.akrep-dot.akrep-sev-critical {{
    background-color: {danger};
}}
.akrep-dot.akrep-sev-unavailable {{
    min-width: 5px;
    min-height: 5px;
    background-color: transparent;
    border: 1.5px solid {tm};
}}
.akrep-dot.akrep-sev-unknown {{
    min-width: 5px;
    min-height: 5px;
    background-color: transparent;
    border: 1.5px dashed {tm};
}}

/* Risk dot states */
.akrep-dot.akrep-risk-low {{
    background-color: {pos};
}}
.akrep-dot.akrep-risk-medium {{
    background-color: {warn};
}}
.akrep-dot.akrep-risk-high {{
    background-color: {accent};
}}
.akrep-dot.akrep-risk-critical {{
    background-color: {danger};
}}

/* Transaction dot states */
.akrep-dot.akrep-tx-committed {{
    background-color: {pos};
}}
.akrep-dot.akrep-tx-rolledback {{
    min-width: 5px;
    min-height: 5px;
    background-color: transparent;
    border: 1.5px solid {ts};
}}
.akrep-dot.akrep-tx-failed {{
    background-color: {danger};
}}
.akrep-dot.akrep-tx-interrupted {{
    background-color: {warn};
}}

.akrep-status-text {{
    font-size: 12px;
    font-weight: 500;
    color: {tp};
}}
.akrep-status-text-muted {{
    font-size: 12px;
    font-weight: 400;
    color: {tm};
}}
.akrep-icon-muted {{
    color: {tm};
}}
.akrep-icon-secondary {{
    color: {ts};
}}

/* Form controls */
entry.akrep-entry {{
    background-color: {input_bg};
    background-image: none;
    color: {tp};
    border: 1px solid {border_default};
    border-radius: {r_ctrl}px;
    padding: 4px 12px;
    min-height: 36px;
    font-size: 13px;
    box-shadow: none;
    transition: border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                background-color 150ms cubic-bezier(0.22, 1, 0.36, 1);
}}
entry.akrep-entry:focus-within {{
    border-color: {accent_border};
    outline: 2px solid rgba({ar}, {ag}, {ab}, 0.25);
    outline-offset: 1px;
}}
checkbutton {{
    color: {ts};
    font-size: 13px;
}}
checkbutton check {{
    background-color: {input_bg};
    background-image: none;
    border: 1px solid {border_strong};
    border-radius: 4px;
    box-shadow: none;
}}
checkbutton check:checked {{
    background-color: {accent};
    border-color: {accent};
    color: {accent_fg};
}}
switch {{
    background-color: {raised_bg};
    border: 1px solid {border_default};
    border-radius: 999px;
}}
switch:checked {{
    background-color: {accent};
    border-color: {accent};
}}
switch > slider {{
    background-color: {slider_knob};
    border-radius: 999px;
}}
progressbar trough {{
    background-color: {raised_bg};
    border-radius: 6px;
    min-height: 8px;
}}
progressbar progress {{
    background-color: {accent};
    background-image: none;
    border-radius: 6px;
}}
progressbar text {{
    color: {ts};
    font-size: 12px;
    font-feature-settings: "tnum";
}}
expander title {{
    color: {ts};
    font-size: 13px;
    padding: 4px 0;
}}
expander title:hover {{
    color: {tp};
}}
"#,
        preset = cfg.preset.id(),
        shell_bg = tk.shell_bg,
        canvas_bg = tk.canvas_bg,
        rail_bg = rail_bg,
        topbar_bg = topbar_bg,
        surface_bg = tk.surface_bg,
        raised_bg = tk.raised_bg,
        hover_bg = tk.hover_bg,
        input_bg = tk.input_bg,
        popover_bg = tk.popover_bg,
        tp = tk.text_primary,
        ts = tk.text_secondary,
        tm = tk.text_muted,
        border_subtle = tk.border_subtle,
        border_default = tk.border_default,
        border_strong = tk.border_strong,
        card_border = card_border,
        card_hover_border = card_hover_border,
        shadow_card = tk.shadow_card,
        shadow_card_hover = tk.shadow_card_hover,
        shadow_modal = tk.shadow_modal,
        accent = tk.accent_hex,
        accent_hover = tk.accent_hover_hex,
        accent_fg = tk.accent_fg,
        accent_soft = tk.accent_soft_bg,
        accent_border = tk.accent_border,
        accent_focus = tk.accent_focus_ring,
        ar = ar,
        ag = ag,
        ab = ab,
        pos = tk.positive,
        pos_border = pos_border,
        warn = tk.warning,
        warn_border = warn_border,
        danger = tk.danger,
        danger_soft = tk.danger_soft,
        danger_solid = tk.danger_solid,
        danger_border = danger_border,
        slider_knob = slider_knob,
        r_win = r_win,
        r_card = r_card,
        r_ctrl = r_ctrl,
        r_inner = r_inner,
        pad_icon = pad_icon,
    )
}

fn icon_theme_dir_exists(theme_name: &str) -> bool {
    let clean = theme_name.trim();
    if clean.is_empty() {
        return false;
    }
    let mut dirs = vec![
        std::path::PathBuf::from("/usr/share/icons"),
        std::path::PathBuf::from("/usr/local/share/icons"),
    ];
    if let Ok(home) = std::env::var("HOME") {
        let hp = std::path::PathBuf::from(home);
        dirs.push(hp.join(".local/share/icons"));
        dirs.push(hp.join(".icons"));
    }
    dirs.into_iter()
        .any(|base| base.join(clean).join("index.theme").is_file())
}

fn config_toml_mtime() -> Option<SystemTime> {
    fs::metadata(SolarConfig::config_path())
        .ok()
        .and_then(|m| m.modified().ok())
}

pub fn apply_solarui_theme() {
    let init_cfg = SolarConfig::load().effective_appearance();
    AKREP_APPEARANCE.with(|c| *c.borrow_mut() = init_cfg.clone());

    if let Some(settings) = gtk4::Settings::default() {
        settings.set_gtk_application_prefer_dark_theme(!init_cfg.preset.is_light());
        let cur_theme = settings
            .gtk_icon_theme_name()
            .map(|s| s.to_string())
            .unwrap_or_default();
        if !icon_theme_dir_exists(&cur_theme) {
            settings.set_gtk_icon_theme_name(Some("Adwaita"));
        }
    }
    let Some(display) = gdk4::Display::default() else {
        return;
    };
    let provider = CssProvider::new();
    provider.load_from_string(&generate_akrep_css(&init_cfg));
    gtk4::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk4::STYLE_PROVIDER_PRIORITY_USER + 10,
    );

    // Live 600ms mtime watcher so theme changes in SolarUI Settings or Blaze AI Motion
    // immediately update Akrep's CSS, GTK dark/light flag, and Cairo Posture Ring.
    let last_mtime: Rc<Cell<Option<SystemTime>>> = Rc::new(Cell::new(config_toml_mtime()));
    let last_app: Rc<RefCell<BlazeAppearanceConfig>> = Rc::new(RefCell::new(init_cfg));
    glib::timeout_add_local(Duration::from_millis(600), move || {
        let cur_mtime = config_toml_mtime();
        if cur_mtime != last_mtime.get() {
            last_mtime.set(cur_mtime);
            let next_app = SolarConfig::load().effective_appearance();
            if *last_app.borrow() != next_app {
                if let Some(settings) = gtk4::Settings::default() {
                    settings.set_gtk_application_prefer_dark_theme(!next_app.preset.is_light());
                }
                provider.load_from_string(&generate_akrep_css(&next_app));
                AKREP_APPEARANCE.with(|c| *c.borrow_mut() = next_app.clone());
                *last_app.borrow_mut() = next_app;
                notify_redraw_targets();
            }
        }
        glib::ControlFlow::Continue
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use solar_common::BlazeThemePreset;

    #[test]
    fn akrep_css_supports_dark_light_frosted_dark_and_frosted_light() {
        let mut cfg = BlazeAppearanceConfig::default();
        let dark = generate_akrep_css(&cfg);
        assert!(dark.contains(".akrep-hero-card"));
        assert!(dark.contains(".akrep-sev-protected"));
        assert!(dark.contains("font-variation-settings: \"opsz\" 14;"));

        cfg.preset = BlazeThemePreset::PorcelainLight;
        let light = generate_akrep_css(&cfg);
        assert!(light.contains("border: 1px solid transparent;"));
        assert!(light.contains("#09090b"));

        cfg.preset = BlazeThemePreset::FrostedDark;
        cfg.glass_opacity_pct = 74;
        let glass_dark = generate_akrep_css(&cfg);
        assert!(glass_dark.contains("rgba(16, 18, 24, 0.780)"));

        cfg.preset = BlazeThemePreset::FrostedLight;
        let glass_light = generate_akrep_css(&cfg);
        assert!(glass_light.contains("#14171f"));
        assert!(glass_light.contains("rgba(233, 237, 245,"));
    }
}
