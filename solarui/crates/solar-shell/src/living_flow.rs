// ==============================================================================
// SolarUI Graphite + Blaze Ember Theme Module (GTK4)
// Shared window chrome, status indicator, form controls, and token stylesheet
// for SolarUI desktop utilities on Blaze SolarEvolution.
// ==============================================================================

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Box as GtkBox, Button, CssProvider, IconTheme, Image, Label, Orientation, Window, WindowHandle,
};
use solar_common::{resolve_theme_tokens, t, BlazeAppearanceConfig, SolarConfig};
use std::cell::RefCell;
use std::process::Command;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FluidCloudTone {
    Info,
    Success,
    Warning,
    Danger,
}

#[derive(Clone)]
pub struct FluidCloud {
    pill_box: GtkBox,
    text_lbl: Label,
    generation: Rc<RefCell<u64>>,
}

impl FluidCloud {
    pub fn new(initial_text: &str) -> Self {
        let pill_box = GtkBox::new(Orientation::Horizontal, 8);
        pill_box.add_css_class("lf-fluid-cloud");
        pill_box.add_css_class("cloud-info");
        pill_box.set_valign(gtk4::Align::Center);

        let dot = GtkBox::new(Orientation::Horizontal, 0);
        dot.add_css_class("lf-cloud-dot");
        dot.set_size_request(8, 8);
        dot.set_halign(gtk4::Align::Center);
        dot.set_valign(gtk4::Align::Center);
        dot.set_hexpand(false);
        dot.set_vexpand(false);
        pill_box.append(&dot);

        let text_lbl = Label::new(Some(initial_text));
        text_lbl.add_css_class("lf-cloud-text");
        text_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        text_lbl.set_max_width_chars(38);
        pill_box.append(&text_lbl);

        Self {
            pill_box,
            text_lbl,
            generation: Rc::new(RefCell::new(0)),
        }
    }

    pub fn widget(&self) -> &GtkBox {
        &self.pill_box
    }

    /// Updates the topbar status indicator message and semantic tone,
    /// with a brief surface highlight and optional desktop notification.
    pub fn pulse(&self, message: &str, tone: FluidCloudTone, send_osd: bool) {
        let _ = crate::delight::play_acoustic_feedback("click");

        for cls in ["cloud-info", "cloud-ok", "cloud-warn", "cloud-danger", "cloud-pulse"] {
            self.pill_box.remove_css_class(cls);
        }

        let tone_cls = match tone {
            FluidCloudTone::Info => "cloud-info",
            FluidCloudTone::Success => "cloud-ok",
            FluidCloudTone::Warning => "cloud-warn",
            FluidCloudTone::Danger => "cloud-danger",
        };

        self.text_lbl.set_text(message);
        self.pill_box.add_css_class(tone_cls);
        self.pill_box.add_css_class("cloud-pulse");

        let next_gen = {
            let mut g = self.generation.borrow_mut();
            *g += 1;
            *g
        };

        let pill_ref = self.pill_box.clone();
        let gen_ref = self.generation.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(320), move || {
            if *gen_ref.borrow() == next_gen {
                pill_ref.remove_css_class("cloud-pulse");
            }
        });

        if send_osd {
            let msg_owned = message.to_string();
            std::thread::spawn(move || {
                let _ = Command::new("notify-send")
                    .args([
                        "-a",
                        "SolarUI",
                        "-i",
                        "solar-settings",
                        "SolarUI",
                        &msg_owned,
                    ])
                    .spawn();
            });
        }
    }
}

/// Generates the unified BlazeOS Living Flow GTK4 stylesheet from `BlazeAppearanceConfig`.
/// Adapts across Dark, Light (Better-UI 3-layer shadows), and Real Niri GPU Frosted Glass
/// themes with concentric border radii, 4px rhythm, tabular numerals, and DM Sans opsz pin.
pub fn generate_living_flow_css(cfg: &BlazeAppearanceConfig) -> String {
    let tk = resolve_theme_tokens(cfg);
    let win_bg = if tk.is_glass {
        "transparent".to_string()
    } else {
        tk.shell_bg.clone()
    };
    let shell_shadow = if tk.is_glass {
        tk.glass_top_highlight.clone()
    } else if tk.is_light {
        tk.shadow_card.clone()
    } else {
        "none".to_string()
    };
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
    let keycap_bottom = if tk.is_light {
        "rgba(9, 9, 11, 0.16)"
    } else {
        "rgba(0, 0, 0, 0.72)"
    };
    let keycap_top_hl = if tk.is_light {
        "rgba(255, 255, 255, 0.90)"
    } else {
        "rgba(255, 255, 255, 0.08)"
    };
    let scroll_thumb = if tk.is_light {
        "rgba(9, 9, 11, 0.18)"
    } else {
        "rgba(237, 237, 237, 0.16)"
    };
    let scroll_thumb_hover = if tk.is_light {
        "rgba(9, 9, 11, 0.30)"
    } else {
        "rgba(237, 237, 237, 0.28)"
    };
    let slider_knob = if tk.is_light { "#ffffff" } else { "#f4f4f5" };
    let slider_center = if tk.is_light {
        "#ffffff"
    } else if tk.accent_fg == "#09090b" || tk.accent_fg == "#171717" {
        "#18181b"
    } else {
        "#ffffff"
    };
    let r_win = tk.radius_window;
    let r_card = tk.radius_card;
    let r_ctrl = tk.radius_control;
    let r_inner = tk.radius_inner;
    let pad_card = tk.pad_card;
    let pad_v = tk.pad_control_v;
    let pad_h = tk.pad_control_h;
    let pad_icon = tk.pad_control_icon_side;
    let (ar, ag, ab) = tk.accent_rgb;
    let danger_border = if tk.is_light {
        "rgba(185, 28, 28, 0.32)"
    } else {
        "rgba(239, 68, 68, 0.35)"
    };
    let danger_hover_border = if tk.is_light {
        "rgba(185, 28, 28, 0.50)"
    } else {
        "rgba(239, 68, 68, 0.52)"
    };
    let pos_border = if tk.is_light {
        "rgba(21, 128, 61, 0.26)"
    } else {
        "rgba(74, 222, 128, 0.24)"
    };
    let warn_border = if tk.is_light {
        "rgba(180, 83, 9, 0.28)"
    } else {
        "rgba(245, 158, 11, 0.28)"
    };

    format!(
        r#"/* BlazeOS Living Flow Unified GTK4 Stylesheet ({preset}) */
    window,
    window.background,
    window.csd {{
        background-color: {win_bg};
        color: {tp};
        font-family: "DM Sans", "Adwaita Sans", "Noto Sans", sans-serif;
        font-variation-settings: "opsz" 14;
    }}

    window popover,
    window dropdown {{
        font-family: "DM Sans", "Adwaita Sans", "Noto Sans", sans-serif;
        font-variation-settings: "opsz" 14;
    }}

    button:focus-visible,
    row:focus-visible,
    checkbutton:focus-visible,
    radiobutton:focus-visible,
    switch:focus-visible,
    scale:focus-visible,
    modelbutton:focus-visible {{
        outline: 2px solid {accent_focus};
        outline-offset: 2px;
    }}

    entry > text:focus-visible,
    passwordentry > text:focus-visible,
    spinbutton > text:focus-visible {{
        outline: none;
    }}

    headerbar {{
        background-color: {shell_bg};
        background-image: none;
        color: {tp};
        border-bottom: 1px solid {border_subtle};
        box-shadow: none;
    }}

    headerbar title,
    headerbar .title {{
        color: {tp};
        font-size: 14px;
        font-weight: 500;
    }}

    /* Window Shell & Top Bar */
    .lf-window-shell {{
        background-color: {shell_bg};
        background-image: none;
        border: 1px solid {border_default};
        border-radius: {r_win}px;
        box-shadow: {shell_shadow};
    }}

    .lf-topbar {{
        background-color: transparent;
        background-image: none;
        border-bottom: 1px solid {border_subtle};
        border-top-left-radius: {r_win}px;
        border-top-right-radius: {r_win}px;
        padding: 12px 20px;
    }}

    .lf-topbar-icon {{
        color: {tm};
        -gtk-icon-size: 16px;
    }}

    .lf-topbar-title {{
        color: {tp};
        font-size: 14px;
        font-weight: 600;
        letter-spacing: -0.1px;
    }}

    .lf-topbar-subtitle {{
        color: {tm};
        font-size: 12px;
        font-weight: 400;
        letter-spacing: 0px;
    }}

    /* Quiet Status Indicator (8px Dot + Plain Label) */
    .lf-fluid-cloud {{
        background-color: {surface_bg};
        border: 1px solid {border_subtle};
        border-radius: {r_inner}px;
        padding: 4px 12px 4px {pad_icon}px;
        box-shadow: none;
        transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    opacity 150ms cubic-bezier(0.22, 1, 0.36, 1);
    }}

    .lf-fluid-cloud.cloud-pulse {{
        background-color: {hover_bg};
        border-color: {border_default};
    }}

    .lf-cloud-dot {{
        min-width: 8px;
        min-height: 8px;
        border-radius: 999px;
        background-color: {accent};
    }}

    .lf-fluid-cloud.cloud-info .lf-cloud-dot   {{ background-color: {accent}; }}
    .lf-fluid-cloud.cloud-ok .lf-cloud-dot     {{ background-color: {pos}; }}
    .lf-fluid-cloud.cloud-warn .lf-cloud-dot   {{ background-color: {warn}; }}
    .lf-fluid-cloud.cloud-danger .lf-cloud-dot {{ background-color: {danger}; }}

    .lf-cloud-text {{
        color: {ts};
        font-size: 12px;
        font-weight: 400;
        letter-spacing: 0px;
        font-feature-settings: "tnum";
    }}

    /* Window Controls (Symbolic Icons) */
    .lf-win-btn {{
        background-color: transparent;
        background-image: none;
        color: {tm};
        border: 1px solid transparent;
        border-radius: {r_ctrl}px;
        min-width: 32px;
        min-height: 32px;
        padding: 0px;
        font-size: 13px;
        font-weight: 400;
        box-shadow: none;
        transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    opacity 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    transform 150ms cubic-bezier(0.22, 1, 0.36, 1);
    }}

    .lf-win-btn image {{
        -gtk-icon-size: 16px;
    }}

    .lf-win-btn:hover {{
        background-color: {hover_bg};
        background-image: none;
        border-color: {border_subtle};
        color: {tp};
    }}

    .lf-win-btn:active {{
        transform: scale(0.98);
    }}

    .lf-win-close:hover {{
        background-color: {danger_soft};
        background-image: none;
        border-color: {danger_border};
        color: {danger};
    }}

    /* Surface Cards (ColorOS 17 Specular Glass Rim + OriginOS 6 Soft Ambient Shadow) */
    .lf-card,
    .section-box,
    .installer-card {{
        background-color: {surface_bg};
        background-image: none;
        border: 1px solid {card_border};
        border-radius: {r_card}px;
        padding: {pad_card}px 20px;
        margin-bottom: 14px;
        box-shadow: {shadow_card};
        transition: border-color 180ms cubic-bezier(0.22, 1, 0.36, 1),
                    background-color 180ms cubic-bezier(0.22, 1, 0.36, 1),
                    box-shadow 180ms cubic-bezier(0.22, 1, 0.36, 1);
    }}

    .lf-card:hover,
    .section-box:hover,
    .installer-card:hover {{
        border-color: {card_hover_border};
        box-shadow: {shadow_card_hover};
    }}

    /* Typography Hierarchy */
    .lf-section-title,
    .section-title,
    .section-heading {{
        color: {tp};
        font-size: 16px;
        font-weight: 600;
        margin-bottom: 4px;
        letter-spacing: -0.15px;
    }}

    .lf-label,
    .setting-label {{
        color: {tp};
        font-size: 14px;
        font-weight: 400;
        letter-spacing: 0px;
    }}

    .lf-subtext,
    .setting-subtext,
    .section-desc {{
        color: {ts};
        font-size: 13px;
        font-weight: 400;
        letter-spacing: 0px;
    }}

    /* Reusable Keycap Signature */
    .lf-keycap {{
        background-color: {raised_bg};
        color: {tp};
        border: 1px solid {border_default};
        border-bottom: 2px solid {keycap_bottom};
        border-radius: {r_inner}px;
        padding: 2px 8px;
        min-height: 20px;
        font-family: "JetBrains Mono", monospace;
        font-size: 12px;
        font-weight: 500;
        letter-spacing: 0px;
        font-feature-settings: "tnum";
        box-shadow: inset 0 1px 0 {keycap_top_hl};
    }}

    .lf-keycap-plus {{
        color: {tm};
        font-size: 12px;
        font-weight: 400;
        padding: 0px 2px;
    }}

    .lf-keycap-sep {{
        color: {tm};
        font-size: 12px;
        font-weight: 400;
        padding: 0px 4px;
    }}

    button {{
        background-image: none;
        text-shadow: none;
        -gtk-icon-shadow: none;
    }}

    button:disabled {{
        opacity: 0.45;
    }}

    /* Primary Buttons: Calibrated Accent Fill + WCAG AA Foreground */
    .lf-btn-primary,
    .action-btn,
    .start-btn,
    .lf-btn-flame,
    .primary-btn {{
        background-color: {accent};
        background-image: none;
        color: {accent_fg};
        border: 1px solid {accent};
        border-radius: {r_ctrl}px;
        padding: {pad_v}px {pad_h}px;
        min-height: 36px;
        font-size: 13.5px;
        font-weight: 600;
        letter-spacing: 0px;
        box-shadow: none;
        transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    opacity 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    transform 150ms cubic-bezier(0.22, 1, 0.36, 1);
    }}

    .lf-btn-primary:hover,
    .action-btn:hover,
    .start-btn:hover,
    .lf-btn-flame:hover,
    .primary-btn:hover {{
        background-color: {accent_hover};
        border-color: {accent_hover};
        color: {accent_fg};
    }}

    .lf-btn-primary:active,
    .action-btn:active,
    .start-btn:active,
    .lf-btn-flame:active,
    .primary-btn:active {{
        transform: scale(0.98);
    }}

    /* Secondary Buttons */
    .lf-btn-emerald,
    .install-btn,
    .lf-btn-glass,
    .secondary-btn {{
        background-color: {raised_bg};
        background-image: none;
        color: {tp};
        border: 1px solid {border_default};
        border-radius: {r_ctrl}px;
        padding: {pad_v}px {pad_h}px;
        min-height: 36px;
        font-size: 13.5px;
        font-weight: 500;
        letter-spacing: 0px;
        box-shadow: none;
        transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    opacity 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    transform 150ms cubic-bezier(0.22, 1, 0.36, 1);
    }}

    .lf-btn-emerald:hover,
    .install-btn:hover,
    .lf-btn-glass:hover,
    .secondary-btn:hover {{
        background-color: {hover_bg};
        background-image: none;
        color: {tp};
        border-color: {border_strong};
    }}

    .lf-btn-emerald:active,
    .install-btn:active,
    .lf-btn-glass:active,
    .secondary-btn:active {{
        transform: scale(0.98);
    }}

    /* Destructive Buttons */
    .lf-btn-danger,
    .danger-btn {{
        background-color: {raised_bg};
        background-image: none;
        color: {danger};
        border: 1px solid {danger_border};
        border-radius: {r_ctrl}px;
        padding: {pad_v}px {pad_h}px;
        min-height: 36px;
        font-size: 13.5px;
        font-weight: 500;
        letter-spacing: 0px;
        box-shadow: none;
        transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    opacity 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    transform 150ms cubic-bezier(0.22, 1, 0.36, 1);
    }}

    .lf-btn-danger:hover,
    .danger-btn:hover {{
        background-color: {danger_soft};
        border-color: {danger_hover_border};
        color: {danger};
    }}

    .lf-btn-danger:active,
    .danger-btn:active {{
        transform: scale(0.98);
    }}

    /* Sidebar & Floating Glass Navigation Pills (ColorOS 17 + OriginOS 6) */
    .lf-sidebar {{
        background-color: {canvas_bg};
        border-right: 1px solid {border_subtle};
        padding: 12px 10px;
    }}

    .lf-nav-pill {{
        background-color: transparent;
        background-image: none;
        color: {ts};
        border: 1px solid transparent;
        border-radius: {r_ctrl}px;
        min-height: 38px;
        padding: 6px 12px 6px {pad_icon}px;
        margin-bottom: 3px;
        font-size: 13.5px;
        font-weight: 400;
        letter-spacing: 0px;
        box-shadow: none;
        transition: background-color 180ms cubic-bezier(0.22, 1, 0.36, 1),
                    border-color 180ms cubic-bezier(0.22, 1, 0.36, 1),
                    color 180ms cubic-bezier(0.22, 1, 0.36, 1),
                    box-shadow 180ms cubic-bezier(0.22, 1, 0.36, 1),
                    transform 160ms cubic-bezier(0.22, 1, 0.36, 1);
    }}

    .lf-nav-pill:hover {{
        background-color: {hover_bg};
        color: {tp};
    }}

    .lf-nav-pill:active {{
        transform: scale(0.985);
    }}

    .lf-nav-pill.active {{
        background-color: {accent_soft};
        color: {tp};
        font-weight: 600;
        border: 1px solid {accent_border};
        box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.14), 0 4px 14px rgba({ar}, {ag}, {ab}, 0.14);
    }}

    .lf-step-pill {{
        background-color: transparent;
        background-image: none;
        color: {tm};
        border: 1px solid transparent;
        border-radius: {r_ctrl}px;
        padding: 8px 16px;
        min-height: 36px;
        font-size: 13px;
        font-weight: 400;
        letter-spacing: 0px;
        font-feature-settings: "tnum";
        box-shadow: none;
        transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    color 150ms cubic-bezier(0.22, 1, 0.36, 1);
    }}

    .lf-step-pill:hover {{
        background-color: {hover_bg};
        color: {tp};
    }}

    .lf-step-pill.active {{
        background-color: {raised_bg};
        color: {tp};
        font-weight: 600;
        border: 1px solid {border_default};
        border-bottom: 2px solid {accent};
        box-shadow: none;
    }}

    /* Quiet Status Badges */
    .status-badge-ok,
    .disk-badge-ok {{
        color: {pos};
        background-color: {pos_soft};
        border: 1px solid {pos_border};
        border-radius: {r_inner}px;
        padding: 6px 12px;
        font-size: 12px;
        font-weight: 500;
        letter-spacing: 0px;
        font-feature-settings: "tnum";
    }}

    .status-badge-info {{
        color: {ts};
        background-color: {raised_bg};
        border: 1px solid {border_subtle};
        border-radius: {r_inner}px;
        padding: 4px 8px;
        font-size: 12px;
        font-weight: 500;
        letter-spacing: 0px;
        font-feature-settings: "tnum";
    }}

    .disk-badge-warn {{
        color: {warn};
        background-color: {warn_soft};
        border: 1px solid {warn_border};
        border-radius: {r_inner}px;
        padding: 8px 12px;
        font-size: 13px;
        font-weight: 400;
        letter-spacing: 0px;
        font-feature-settings: "tnum";
    }}

    /* Form Controls */
    entry,
    passwordentry,
    spinbutton {{
        background-color: {input_bg};
        background-image: none;
        color: {tp};
        border: 1px solid {border_default};
        border-radius: {r_ctrl}px;
        padding: 8px 12px;
        min-height: 20px;
        caret-color: {tp};
        font-size: 14px;
        font-weight: 400;
        font-feature-settings: "tnum";
        transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    color 150ms cubic-bezier(0.22, 1, 0.36, 1);
    }}

    passwordentry > text {{
        background-color: transparent;
        background-image: none;
        border: none;
        padding: 0px;
        color: {tp};
        caret-color: {tp};
    }}

    entry:focus,
    entry:focus-within,
    passwordentry:focus-within,
    spinbutton:focus-within {{
        border-color: {accent_border};
        outline: 2px solid rgba({ar}, {ag}, {ab}, 0.25);
        outline-offset: 1px;
        background-color: {input_bg};
        box-shadow: none;
    }}

    dropdown > button,
    combobox > box > button {{
        background-color: {input_bg};
        background-image: none;
        color: {tp};
        border: 1px solid {border_default};
        border-radius: {r_ctrl}px;
        padding: 8px 12px;
        min-height: 36px;
        font-size: 13.5px;
        font-weight: 400;
        font-feature-settings: "tnum";
        transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    color 150ms cubic-bezier(0.22, 1, 0.36, 1);
    }}

    dropdown > button:hover,
    combobox > box > button:hover {{
        background-color: {hover_bg};
        border-color: {border_strong};
    }}

    popover,
    popover > contents {{
        background-color: {popover_bg};
        color: {tp};
        border: 1px solid {border_default};
        border-radius: {r_card}px;
        padding: 4px;
        box-shadow: {shadow_modal};
    }}

    popover listview,
    popover box {{
        background-color: transparent;
        color: {tp};
    }}

    popover row,
    popover modelbutton {{
        border-radius: {r_ctrl}px;
        padding: 8px 12px;
        color: {tp};
        font-size: 13.5px;
        font-weight: 400;
    }}

    popover row:selected,
    popover row:hover,
    popover modelbutton:hover {{
        background-color: {hover_bg};
        color: {tp};
    }}

    checkbutton {{
        color: {tp};
        font-size: 14px;
        font-weight: 400;
    }}

    checkbutton > label {{
        color: {tp};
    }}

    checkbutton > check {{
        background-color: {input_bg};
        background-image: none;
        border: 1.5px solid {border_strong};
        border-radius: 6px;
        min-width: 18px;
        min-height: 18px;
        margin-right: 8px;
        color: {accent_fg};
        transition: background-color 180ms cubic-bezier(0.22, 1, 0.36, 1),
                    border-color 180ms cubic-bezier(0.22, 1, 0.36, 1);
    }}

    checkbutton:checked > check {{
        background-color: {accent};
        border-color: {accent};
        color: {accent_fg};
    }}

    /* ColorOS 17 Chunky Pill Switch */
    switch {{
        background-color: {raised_bg};
        background-image: none;
        border: 1px solid {border_default};
        border-radius: 999px;
        min-width: 46px;
        min-height: 26px;
        box-shadow: inset 0 1px 2px rgba(0, 0, 0, 0.14);
        transition: background-color 200ms cubic-bezier(0.22, 1, 0.36, 1),
                    border-color 200ms cubic-bezier(0.22, 1, 0.36, 1),
                    box-shadow 200ms cubic-bezier(0.22, 1, 0.36, 1);
    }}

    switch:checked {{
        background-color: {accent};
        border-color: {accent};
        box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.24), 0 2px 10px rgba({ar}, {ag}, {ab}, 0.28);
    }}

    switch > slider {{
        background-color: {slider_knob};
        background-image: none;
        border-radius: 999px;
        min-width: 20px;
        min-height: 20px;
        margin: 2px;
        box-shadow: 0 2px 4px rgba(0, 0, 0, 0.24);
        transition: transform 200ms cubic-bezier(0.22, 1, 0.36, 1);
    }}

    /* OriginOS 6 Thin-Track Hollow-Ring Slider */
    scale trough {{
        background-color: {raised_bg};
        border: none;
        border-radius: 999px;
        min-height: 4px;
    }}

    scale highlight {{
        background-color: {accent};
        border-radius: 999px;
        min-height: 4px;
    }}

    scale slider {{
        background-color: {slider_center};
        border: 2.5px solid {accent};
        border-radius: 999px;
        min-width: 14px;
        min-height: 14px;
        margin: -6px;
        box-shadow: 0 2px 6px rgba(0, 0, 0, 0.26);
        transition: transform 150ms cubic-bezier(0.22, 1, 0.36, 1),
                    box-shadow 150ms cubic-bezier(0.22, 1, 0.36, 1);
    }}

    scale slider:hover {{
        transform: scale(1.12);
        box-shadow: 0 2px 10px rgba({ar}, {ag}, {ab}, 0.36);
    }}

    /* Legacy / Reduced-Motion Gate (AGENTS.md Rule 6) */
    .lf-reduced-motion,
    .lf-reduced-motion *,
    .lf-reduced-motion button,
    .lf-reduced-motion entry,
    .lf-reduced-motion switch,
    .lf-reduced-motion switch > slider,
    .lf-reduced-motion scale slider,
    .lf-reduced-motion checkbutton > check,
    .lf-reduced-motion scrollbar slider,
    .lf-reduced-motion .lf-card,
    .lf-reduced-motion .section-box,
    .lf-reduced-motion .sd-hero-card,
    .lf-reduced-motion .sd-search-pill,
    .lf-reduced-motion .wp-card,
    .lf-reduced-motion .monitor-card,
    .lf-reduced-motion .settings-nav-icon,
    .lf-reduced-motion .lf-nav-pill,
    .lf-reduced-motion .lf-fluid-cloud {{
        transition: none;
    }}

    .lf-reduced-motion scale slider:hover,
    .lf-reduced-motion .lf-win-btn:active,
    .lf-reduced-motion .lf-btn-primary:active,
    .lf-reduced-motion .lf-nav-pill:active {{
        transform: none;
    }}

    progressbar > text {{
        color: {ts};
        font-size: 12px;
        font-weight: 400;
        font-feature-settings: "tnum";
        margin-bottom: 4px;
    }}

    progressbar > trough {{
        background-color: {raised_bg};
        border: 1px solid {border_subtle};
        border-radius: 4px;
        min-height: 8px;
    }}

    progressbar > trough > progress {{
        background-color: {accent};
        background-image: none;
        border-radius: 4px;
        min-height: 8px;
    }}

    notebook,
    notebook > stack {{
        background-color: transparent;
    }}

    scrolledwindow,
    viewport {{
        background-color: transparent;
    }}

    scrollbar {{
        background-color: transparent;
    }}

    scrollbar slider {{
        background-color: {scroll_thumb};
        border-radius: 4px;
        min-width: 6px;
        min-height: 32px;
        transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1);
    }}

    scrollbar slider:hover {{
        background-color: {scroll_thumb_hover};
    }}

    separator {{
        background-color: {border_subtle};
        min-height: 1px;
    }}
"#,
        preset = cfg.preset.id(),
        win_bg = win_bg,
        shell_bg = tk.shell_bg,
        canvas_bg = tk.canvas_bg,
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
        shell_shadow = shell_shadow,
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
        pos_soft = tk.positive_soft,
        pos_border = pos_border,
        warn = tk.warning,
        warn_soft = tk.warning_soft,
        warn_border = warn_border,
        danger = tk.danger,
        danger_soft = tk.danger_soft,
        danger_border = danger_border,
        danger_hover_border = danger_hover_border,
        keycap_bottom = keycap_bottom,
        keycap_top_hl = keycap_top_hl,
        scroll_thumb = scroll_thumb,
        scroll_thumb_hover = scroll_thumb_hover,
        slider_knob = slider_knob,
        slider_center = slider_center,
        r_win = r_win,
        r_card = r_card,
        r_ctrl = r_ctrl,
        r_inner = r_inner,
        pad_card = pad_card,
        pad_v = pad_v,
        pad_h = pad_h,
        pad_icon = pad_icon,
    )
}

#[derive(Clone)]
pub struct LiveLivingFlowTheme {
    provider: CssProvider,
    extra_fn: Rc<dyn Fn(&BlazeAppearanceConfig) -> String>,
}

impl LiveLivingFlowTheme {
    pub fn apply(&self, cfg: &BlazeAppearanceConfig) {
        let tk = resolve_theme_tokens(cfg);
        if let Some(settings) = gtk4::Settings::default() {
            settings.set_gtk_application_prefer_dark_theme(!tk.is_light);
        }
        let combined = format!(
            "{}\n{}",
            generate_living_flow_css(cfg),
            (self.extra_fn)(cfg)
        );
        self.provider.load_from_string(&combined);
    }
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

/// Attaches the unified BlazeOS Living Flow theme with a dynamic app-specific CSS builder
/// and installs the 600ms live `config.toml` watcher for zero-restart cross-app theme sync.
pub fn apply_living_flow_theme_dynamic<F>(extra_css_fn: F) -> LiveLivingFlowTheme
where
    F: Fn(&BlazeAppearanceConfig) -> String + 'static,
{
    let init_cfg = SolarConfig::load().effective_appearance();
    let init_tokens = resolve_theme_tokens(&init_cfg);

    if let Some(settings) = gtk4::Settings::default() {
        settings.set_gtk_application_prefer_dark_theme(!init_tokens.is_light);
        let cur_theme = settings
            .gtk_icon_theme_name()
            .map(|s| s.to_string())
            .unwrap_or_default();
        if !icon_theme_dir_exists(&cur_theme) {
            settings.set_gtk_icon_theme_name(Some("Adwaita"));
        }
    }

    let provider = CssProvider::new();
    let extra_rc: Rc<dyn Fn(&BlazeAppearanceConfig) -> String> = Rc::new(extra_css_fn);
    let handle = LiveLivingFlowTheme {
        provider: provider.clone(),
        extra_fn: extra_rc,
    };

    if let Some(display) = gdk::Display::default() {
        let icon_theme = IconTheme::for_display(&display);
        icon_theme.add_search_path("/usr/share/icons/hicolor");
        icon_theme.add_search_path("/usr/share/pixmaps");
        icon_theme.add_search_path("/usr/share/solarui/icons/living-flow");
        icon_theme.add_search_path("/usr/share/solarui/icons");

        handle.apply(&init_cfg);
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_USER + 10,
        );
    }

    let watcher_handle = handle.clone();
    crate::appearance_sync::install_live_theme_watcher(move |next_cfg| {
        watcher_handle.apply(next_cfg);
    });

    handle
}

pub fn apply_living_flow_theme(extra_css: &str) {
    let extra_owned = extra_css.to_string();
    let _ = apply_living_flow_theme_dynamic(move |_| extra_owned.clone());
}

/// Decodes embedded PNG bytes directly via GTK4's native `gdk::Texture::from_bytes`
/// (never relies on external `gdk-pixbuf` loader plugins or `loaders.cache`).
pub fn load_png_emblem(png_bytes: &[u8], size: i32) -> Image {
    let bytes = glib::Bytes::from(png_bytes);
    if let Ok(texture) = gdk::Texture::from_bytes(&bytes) {
        let img = Image::from_paintable(Some(&texture));
        img.set_pixel_size(size);
        img.set_size_request(size, size);
        return img;
    }
    let fallback = Image::from_icon_name("blazeos");
    fallback.set_pixel_size(size);
    fallback
}

/// Decodes wide/non-square official brand logos with guaranteed `ContentFit::Contain`
/// aspect-ratio preservation (never stretches or squishes horizontal logos).
pub fn load_png_wide_logo(png_bytes: &[u8], width: i32, height: i32) -> gtk4::Picture {
    let pic = gtk4::Picture::new();
    pic.set_can_shrink(true);
    pic.set_content_fit(gtk4::ContentFit::Contain);
    pic.set_size_request(width, height);
    pic.set_halign(gtk4::Align::Center);
    pic.set_valign(gtk4::Align::Center);
    let bytes = glib::Bytes::from(png_bytes);
    if let Ok(texture) = gdk::Texture::from_bytes(&bytes) {
        pic.set_paintable(Some(&texture));
    }
    pic
}

/// Builds a draggable SolarUI top bar with optional emblem, title, subtitle,
/// status indicator, and symbolic minimize/maximize/close controls.
pub fn build_living_flow_topbar(
    window: &Window,
    emblem: Option<Image>,
    title_text: &str,
    subtitle_text: &str,
    fluid_cloud: Option<&FluidCloud>,
    on_close: Option<Box<dyn Fn()>>,
) -> WindowHandle {
    let handle = WindowHandle::new();
    let bar = GtkBox::new(Orientation::Horizontal, 12);
    bar.add_css_class("lf-topbar");

    if let Some(img) = emblem {
        img.set_valign(gtk4::Align::Center);
        bar.append(&img);
    }

    let titles = GtkBox::new(Orientation::Vertical, 2);
    titles.set_valign(gtk4::Align::Center);
    titles.set_hexpand(true);

    let t_lbl = Label::new(Some(title_text));
    t_lbl.add_css_class("lf-topbar-title");
    t_lbl.set_halign(gtk4::Align::Start);
    t_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    titles.append(&t_lbl);

    if !subtitle_text.trim().is_empty() {
        let s_lbl = Label::new(Some(subtitle_text));
        s_lbl.add_css_class("lf-topbar-subtitle");
        s_lbl.set_halign(gtk4::Align::Start);
        s_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        titles.append(&s_lbl);
    }

    bar.append(&titles);
    if let Some(fc) = fluid_cloud {
        bar.append(fc.widget());
    }

    let controls = GtkBox::new(Orientation::Horizontal, 4);
    controls.set_valign(gtk4::Align::Center);

    let icon_theme = gdk::Display::default().map(|d| IconTheme::for_display(&d));
    let has_icon = |name: &str| {
        icon_theme
            .as_ref()
            .map(|theme| theme.has_icon(name))
            .unwrap_or(false)
    };

    let min_btn = if has_icon("window-minimize-symbolic") {
        Button::from_icon_name("window-minimize-symbolic")
    } else {
        Button::with_label("—")
    };
    min_btn.add_css_class("lf-win-btn");
    min_btn.set_tooltip_text(Some(t("Küçült", "Minimize")));
    let win_min = window.downgrade();
    min_btn.connect_clicked(move |_| {
        if let Some(w) = win_min.upgrade() {
            w.minimize();
        }
        let _ = Command::new("solar-shell").arg("minimize").spawn();
    });
    controls.append(&min_btn);

    let max_btn = if has_icon("window-maximize-symbolic") {
        Button::from_icon_name("window-maximize-symbolic")
    } else {
        Button::with_label("□")
    };
    max_btn.add_css_class("lf-win-btn");
    max_btn.set_tooltip_text(Some(t("Ekranı kapla", "Maximize")));
    let win_max = window.downgrade();
    max_btn.connect_clicked(move |_| {
        if let Some(w) = win_max.upgrade() {
            if w.is_maximized() {
                w.unmaximize();
            } else {
                w.maximize();
            }
        }
    });
    controls.append(&max_btn);

    let close_btn = if has_icon("window-close-symbolic") {
        Button::from_icon_name("window-close-symbolic")
    } else {
        Button::with_label("✕")
    };
    close_btn.add_css_class("lf-win-btn");
    close_btn.add_css_class("lf-win-close");
    close_btn.set_tooltip_text(Some(t("Kapat", "Close")));
    let win_close = window.downgrade();
    let on_close_rc = on_close.map(Rc::new);
    close_btn.connect_clicked(move |_| {
        if let Some(cb) = &on_close_rc {
            cb();
        }
        if let Some(w) = win_close.upgrade() {
            w.close();
        }
    });
    controls.append(&close_btn);

    bar.append(&controls);
    handle.set_child(Some(&bar));
    handle
}

#[cfg(test)]
mod tests {
    use super::*;
    use solar_common::BlazeThemePreset;

    #[test]
    fn living_flow_css_adapts_across_dark_light_and_frosted_glass() {
        let mut cfg = BlazeAppearanceConfig::default();
        let dark = generate_living_flow_css(&cfg);
        assert!(dark.contains("font-variation-settings: \"opsz\" 14;"));
        assert!(dark.contains("#f4f4f5"));

        cfg.preset = BlazeThemePreset::PorcelainLight;
        let light = generate_living_flow_css(&cfg);
        assert!(light.contains("border: 1px solid transparent;"));
        assert!(light.contains("#09090b"));

        cfg.preset = BlazeThemePreset::FrostedDark;
        cfg.glass_opacity_pct = 74;
        let glass_dark = generate_living_flow_css(&cfg);
        assert!(glass_dark.contains("background-color: transparent;"));
        assert!(glass_dark.contains("rgba(16, 18, 24, 0.780)"));
        assert!(!glass_dark.contains("inset 0 1px 0 inset"));

        cfg.preset = BlazeThemePreset::FrostedLight;
        let glass_light = generate_living_flow_css(&cfg);
        assert!(glass_light.contains("background-color: transparent;"));
        assert!(glass_light.contains("#14171f"));
        assert!(!glass_light.contains("inset 0 1px 0 inset"));
        assert!(glass_light.contains(".lf-reduced-motion"));
        assert!(glass_light.contains("transform: none;"));
    }
}
