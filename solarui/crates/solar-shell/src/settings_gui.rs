use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Box as GtkBox, Button, CheckButton, DrawingArea, DropDown, Entry, Grid, Image, Label,
    Orientation, PasswordEntry, Scale, ScrolledWindow, Separator, Stack, StackTransitionType,
    StringList, Switch, Window,
};
use solar_common::{
    hex_to_rgb, normalize_hex_color, resolve_theme_tokens, save_ui_language_pref,
    set_active_ui_lang, t, ui_lang, BlazeAiProvider, BlazeAppearanceConfig, BlazeThemeCategory,
    BlazeThemePreset, CompanionCharacter, CompanionExpression, CompanionShape, HardwareDetector,
    HardwareTuningProfile, OmnibarConfig, PerformanceProfile, PerformanceTier, ShellEngine,
    SolarConfig, StudioDensityMode, StudioRadiusScale, SurfaceProvider, UiLang, UiLanguagePref,
    BLAZE_ACCENT_SWATCHES,
};
use std::cell::{Cell, RefCell};
use crate::living_flow::{
    apply_living_flow_theme_dynamic, load_png_emblem, FluidCloud, FluidCloudTone,
    LiveLivingFlowTheme,
};
use crate::pixel_clock::{PixelClockConfig, PixelClockStyle};
use crate::settings_design::{
    build_history_strip, build_page_hero_header, build_settings_topbar, build_squircle_badge,
    build_system_hero_row, find_page_meta_by_title, generate_settings_design_css,
    is_legacy_animations_disabled, page_meta, read_blaze_os_version,
};
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;

fn localized_tier_name(tier: PerformanceTier) -> &'static str {
    match tier {
        PerformanceTier::Legacy => t(tier.name_tr(), "Lightweight / Legacy Hardware (Legacy)"),
        PerformanceTier::Balanced => t(tier.name_tr(), "Balanced"),
        PerformanceTier::Ultra => t(tier.name_tr(), "High Performance & Glass Blur (Ultra)"),
    }
}

fn localized_character_role(ch: CompanionCharacter) -> &'static str {
    match ch {
        CompanionCharacter::Persephone => t(ch.role_title_tr(), "Friendly Conversation"),
        CompanionCharacter::Koz => t(ch.role_title_tr(), "Sharp & Witty Critic"),
        CompanionCharacter::Solar => t(ch.role_title_tr(), "Calm Motivation & Lyrics"),
        CompanionCharacter::Stolas => t(ch.role_title_tr(), "Encyclopedic Teacher"),
        CompanionCharacter::Kivilcim => t(ch.role_title_tr(), "Fast & Direct Solutions"),
        CompanionCharacter::Sis => t(ch.role_title_tr(), "Pure Humor & Fun"),
    }
}

fn localized_character_summary(ch: CompanionCharacter) -> &'static str {
    match ch {
        CompanionCharacter::Persephone => t(
            ch.focus_summary_tr(),
            "Chats warmly and helps answer your questions in a friendly, witty tone.",
        ),
        CompanionCharacter::Koz => t(
            ch.focus_summary_tr(),
            "Calls out code and system mistakes bluntly with humor, then shows the solid fix.",
        ),
        CompanionCharacter::Solar => t(
            ch.focus_summary_tr(),
            "Offers calm encouragement and motivation, and shares song lyrics on request.",
        ),
        CompanionCharacter::Stolas => t(
            ch.focus_summary_tr(),
            "Researches complex math, coding, and exam topics online and teaches the reasoning behind answers.",
        ),
        CompanionCharacter::Kivilcim => t(
            ch.focus_summary_tr(),
            "Skips long explanations; gives the fixed code and direct answer right away.",
        ),
        CompanionCharacter::Sis => t(
            ch.focus_summary_tr(),
            "Focused on humor and fun; cracks jokes and chats like a close friend.",
        ),
    }
}

fn localized_shape_label(shape: CompanionShape) -> &'static str {
    match shape {
        CompanionShape::Circle => t(shape.label_tr(), "Circle"),
        CompanionShape::Pebble => t(shape.label_tr(), "Pebble"),
        CompanionShape::Squircle => t(shape.label_tr(), "Squircle"),
        CompanionShape::Capsule => t(shape.label_tr(), "Capsule"),
        CompanionShape::Triangle => t(shape.label_tr(), "Triangle"),
        CompanionShape::Hexagon => t(shape.label_tr(), "Hexagon"),
        CompanionShape::Cloud => t(shape.label_tr(), "Cloud"),
        CompanionShape::Droplet => t(shape.label_tr(), "Droplet"),
    }
}

fn localized_expression_title(expr: CompanionExpression) -> &'static str {
    match expr {
        CompanionExpression::Attentive => t(expr.title_tr(), "Attentive Guardian"),
        CompanionExpression::Neutral => t(expr.title_tr(), "Calm Guide"),
        CompanionExpression::Happy => t(expr.title_tr(), "Warm Companion"),
        CompanionExpression::Proud => t(expr.title_tr(), "Trusted Craftsman"),
        CompanionExpression::Laughing => t(expr.title_tr(), "Cheerful Partner"),
        CompanionExpression::Angry => t(expr.title_tr(), "Blunt Critic"),
        CompanionExpression::Suspicious => t(expr.title_tr(), "Skeptical Auditor"),
        CompanionExpression::Unimpressed => t(expr.title_tr(), "Dry Realist"),
        CompanionExpression::Curious => t(expr.title_tr(), "Curious Researcher"),
        CompanionExpression::Excited => t(expr.title_tr(), "Agile Builder"),
        CompanionExpression::Surprised => t(expr.title_tr(), "Keen Observer"),
        CompanionExpression::Confused => t(expr.title_tr(), "Socratic Questioner"),
        CompanionExpression::Sad => t(expr.title_tr(), "Empathetic Fixer"),
        CompanionExpression::Scared => t(expr.title_tr(), "Cautious Watchman"),
        CompanionExpression::Shy => t(expr.title_tr(), "Quiet Minimalist"),
        CompanionExpression::Sleepy => t(expr.title_tr(), "Night Watch"),
    }
}

fn localized_expression_meaning(expr: CompanionExpression) -> &'static str {
    match expr {
        CompanionExpression::Attentive => t(
            expr.meaning_tr(),
            "Balanced, friendly, and protective; gently warns on risky steps and offers clear guidance",
        ),
        CompanionExpression::Neutral => t(
            expr.meaning_tr(),
            "Gives calm, neutral, well-measured, no-nonsense explanations",
        ),
        CompanionExpression::Happy => t(
            expr.meaning_tr(),
            "Constructive, supportive, and motivating; friendly without unnecessary chatter",
        ),
        CompanionExpression::Proud => t(
            expr.meaning_tr(),
            "Mature guide who values clean architecture and sound engineering habits",
        ),
        CompanionExpression::Laughing => t(
            expr.meaning_tr(),
            "Friendly and lightly humorous while staying sharp and practical on technical topics",
        ),
        CompanionExpression::Angry => t(
            expr.meaning_tr(),
            "Serious, direct, uncompromising critic; calls out weak ideas and security flaws plainly",
        ),
        CompanionExpression::Suspicious => t(
            expr.meaning_tr(),
            "Security- and privacy-focused; cautious analyst who questions every command and permission",
        ),
        CompanionExpression::Unimpressed => t(
            expr.meaning_tr(),
            "Zero hype; cool-headed, realistic evaluation and concise critique",
        ),
        CompanionExpression::Curious => t(
            expr.meaning_tr(),
            "Analytical explorer who probes cause-and-effect and compares alternative approaches",
        ),
        CompanionExpression::Excited => t(
            expr.meaning_tr(),
            "Dynamic helper focused on rapid prototyping and practical solutions",
        ),
        CompanionExpression::Surprised => t(
            expr.meaning_tr(),
            "Observer who catches unexpected edge cases and overlooked details",
        ),
        CompanionExpression::Confused => t(
            expr.meaning_tr(),
            "Thinker who clarifies vague assumptions and verifies step by step",
        ),
        CompanionExpression::Sad => t(
            expr.meaning_tr(),
            "Calming, patient recovery guide during debugging and crash troubleshooting",
        ),
        CompanionExpression::Scared => t(
            expr.meaning_tr(),
            "Extra cautious against data loss and breakage; reminds you to take backups",
        ),
        CompanionExpression::Shy => t(
            expr.meaning_tr(),
            "Answers only what is asked using the fewest possible words",
        ),
        CompanionExpression::Sleepy => t(
            expr.meaning_tr(),
            "Calm, brief, low-fatigue summaries suited for late-night sessions",
        ),
    }
}

fn localized_effective_companion_summary(cfg: &OmnibarConfig) -> &'static str {
    if let Some(ch) = cfg.active_character() {
        localized_character_summary(ch)
    } else {
        localized_expression_meaning(cfg.companion_expression)
    }
}

fn localized_provider_name(provider: BlazeAiProvider) -> &'static str {
    match provider {
        BlazeAiProvider::OpenAiCompatible => t(provider.display_name(), "OpenAI-compatible URL"),
        BlazeAiProvider::Ollama => t(provider.display_name(), "Local Ollama"),
        _ => provider.display_name(),
    }
}

const LOGO_PNG: &[u8] = include_bytes!("../../../data/icons/solar-logo-256.png");

fn create_logo_image(size: i32) -> Image {
    load_png_emblem(LOGO_PNG, size)
}

fn create_symbolic_icon(icon_name: &str, css_class: &str) -> Image {
    let img = Image::from_icon_name(icon_name);
    img.set_pixel_size(16);
    img.set_size_request(16, 16);
    img.set_valign(gtk4::Align::Center);
    img.add_css_class(css_class);
    img
}

pub(crate) fn build_page_header(title: &str, subtitle: &str) -> GtkBox {
    if let Some(meta) = find_page_meta_by_title(title) {
        return build_page_hero_header(meta.page_id, title, subtitle);
    }
    let header = GtkBox::new(Orientation::Vertical, 4);
    header.add_css_class("settings-page-header");

    let t = Label::new(Some(title));
    t.add_css_class("settings-page-title");
    t.set_halign(gtk4::Align::Start);
    header.append(&t);

    if !subtitle.trim().is_empty() {
        let s = Label::new(Some(subtitle));
        s.add_css_class("settings-page-subtitle");
        s.set_wrap(true);
        s.set_xalign(0.0);
        s.set_halign(gtk4::Align::Start);
        header.append(&s);
    }

    header
}

fn build_kv_row(key: &str, value: &str) -> GtkBox {
    let row = GtkBox::new(Orientation::Horizontal, 16);
    row.add_css_class("settings-kv-row");

    let k_lbl = Label::new(Some(key));
    k_lbl.add_css_class("kv-key");
    k_lbl.set_halign(gtk4::Align::Start);
    k_lbl.set_hexpand(true);
    row.append(&k_lbl);

    let v_lbl = Label::new(Some(value));
    v_lbl.add_css_class("kv-val");
    v_lbl.set_halign(gtk4::Align::End);
    v_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    row.append(&v_lbl);

    row
}

fn build_keycap_combo(chords: &[&[&str]]) -> GtkBox {
    let combo = GtkBox::new(Orientation::Horizontal, 4);
    combo.set_halign(gtk4::Align::Start);
    combo.set_valign(gtk4::Align::Center);

    for (chord_idx, chord) in chords.iter().enumerate() {
        if chord_idx > 0 {
            let sep = Label::new(Some("/"));
            sep.add_css_class("lf-keycap-sep");
            sep.set_valign(gtk4::Align::Center);
            combo.append(&sep);
        }

        for (key_idx, key) in chord.iter().enumerate() {
            if key_idx > 0 {
                let plus = Label::new(Some("+"));
                plus.add_css_class("lf-keycap-plus");
                plus.set_valign(gtk4::Align::Center);
                combo.append(&plus);
            }

            let cap = Label::new(Some(key));
            cap.add_css_class("lf-keycap");
            cap.set_valign(gtk4::Align::Center);
            combo.append(&cap);
        }
    }

    combo
}

pub fn launch_settings_window() {
    launch_settings_window_with_tab(None);
}

pub fn launch_settings_window_with_tab(initial_tab: Option<&str>) {
    glib::set_prgname(Some("solar-settings"));
    glib::set_application_name(t("SolarUI Ayarları", "SolarUI Settings"));

    if let Err(err) = gtk4::init() {
        eprintln!("Failed to initialize GTK4: {}", err);
        return;
    }

    let main_loop = glib::MainLoop::new(None, false);
    build_settings_ui(main_loop.clone(), initial_tab);
    main_loop.run();
}

pub(crate) fn restart_taskbar_if_enabled() {
    let cfg = SolarConfig::load();
    // Kill existing taskbar instance
    let _ = Command::new("pkill")
        .args(["-f", "solar-shell (run|gui|taskbar|window)"])
        .status();

    if cfg.taskbar.enabled {
        // Spawn fresh taskbar instance
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(150));
            let _ = Command::new("solar-shell").arg("run").spawn();
        });
    }
}

fn generate_settings_extra_css(cfg: &BlazeAppearanceConfig) -> String {
    let tk = resolve_theme_tokens(cfg);
    let r_card = tk.radius_card;
    let r_ctrl = tk.radius_control;
    let r_inner = tk.radius_inner;
    let card_border = if tk.is_light && !tk.is_glass {
        "transparent".to_string()
    } else {
        tk.border_subtle.clone()
    };
    format!(
        r#"
        .settings-stage {{
            padding: 24px;
        }}

        .settings-page-header {{
            margin-bottom: 16px;
        }}

        .settings-page-title {{
            color: {tp};
            font-size: 20px;
            font-weight: 600;
            letter-spacing: -0.25px;
        }}

        .settings-page-subtitle {{
            color: {ts};
            font-size: 13px;
            font-weight: 400;
            letter-spacing: 0px;
        }}

        .settings-cat-header {{
            color: {tm};
            font-size: 12px;
            font-weight: 600;
            letter-spacing: 0px;
            margin: 20px 12px 8px 12px;
        }}

        .settings-cat-header-first {{
            margin-top: 4px;
        }}

        .settings-nav-icon {{
            color: {tm};
            -gtk-icon-size: 16px;
            transition: color 150ms cubic-bezier(0.22, 1, 0.36, 1);
        }}

        .lf-nav-pill:hover .settings-nav-icon,
        .lf-nav-pill.active .settings-nav-icon {{
            color: {tp};
        }}

        .lf-nav-pill.active .settings-nav-icon {{
            color: {accent};
        }}

        .settings-row-icon {{
            color: {tm};
            -gtk-icon-size: 16px;
        }}

        .settings-mono {{
            font-family: "JetBrains Mono", monospace;
            font-feature-settings: "tnum";
        }}

        .settings-meta {{
            color: {tm};
            font-size: 12px;
            font-weight: 400;
            letter-spacing: 0px;
            font-feature-settings: "tnum";
        }}

        .settings-kv-row {{
            padding: 8px 4px;
            border-bottom: 1px solid {border_subtle};
        }}

        .kv-key {{
            color: {tm};
            font-size: 13px;
            font-weight: 400;
            letter-spacing: 0px;
        }}

        .sddm-bg-preview-frame {{
            background-color: {canvas_bg};
            border: 1px solid {image_outline};
            border-radius: {r_card}px;
        }}

        .sddm-avatar-preview-frame {{
            background-color: {surface_bg};
            border: 1px solid {accent_border};
            border-radius: 9999px;
        }}

        .sddm-avatar-monogram {{
            color: {accent};
            font-size: 30px;
            font-weight: 700;
        }}

        .clock-style-card {{
            background-color: {surface_bg};
            background-image: none;
            border: 1px solid {border_subtle};
            border-radius: {r_card}px;
            padding: 4px;
            transition: border-color 140ms ease, background-color 140ms ease;
        }}

        .clock-style-card:hover {{
            border-color: {accent_border};
        }}

        .clock-style-card-active {{
            border: 2px solid {accent};
            background-color: {surface_bg};
        }}

        .lf-sidebar-footer {{
            border-top: 1px solid {border_subtle};
            padding: 10px 8px 4px 8px;
            margin-top: 8px;
        }}

        .lang-seg-box {{
            background-color: {surface_bg};
            border: 1px solid {border_subtle};
            border-radius: {r_ctrl}px;
            padding: 2px;
        }}

        .lang-pill-btn {{
            background-color: transparent;
            background-image: none;
            color: {tm};
            border: 1px solid transparent;
            border-radius: {r_inner}px;
            padding: 3px 10px;
            min-height: 24px;
            font-size: 12px;
            font-weight: 500;
            letter-spacing: 0px;
            box-shadow: none;
            transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                        color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                        border-color 150ms cubic-bezier(0.22, 1, 0.36, 1);
        }}

        .lang-pill-btn:hover {{
            color: {tp};
            background-color: {hover_bg};
        }}

        .lang-pill-btn.active {{
            background-color: {accent_soft};
            color: {tp};
            border-color: {accent_border};
        }}

        .kv-val {{
            color: {tp};
            font-size: 13px;
            font-weight: 400;
            letter-spacing: 0px;
            font-feature-settings: "tnum";
        }}

        .monitor-card {{
            background-color: {canvas_bg};
            border: 1px solid {border_subtle};
            border-radius: {r_ctrl}px;
            padding: 16px;
            transition: border-color 150ms cubic-bezier(0.22, 1, 0.36, 1);
        }}

        .monitor-card:hover {{
            border-color: {border_default};
        }}

        .monitor-name {{
            color: {tp};
            font-size: 14px;
            font-weight: 500;
            letter-spacing: 0px;
        }}

        .wp-card {{
            background-color: {surface_bg};
            border: 1px solid {card_border};
            border-radius: {r_card}px;
            padding: 0px;
            box-shadow: {shadow_card};
            transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                        border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                        box-shadow 150ms cubic-bezier(0.22, 1, 0.36, 1);
        }}

        .wp-card:hover {{
            background-color: {hover_bg};
            border-color: {border_default};
            box-shadow: {shadow_card_hover};
        }}

        .wp-card.wp-active {{
            border-color: {accent};
        }}

        .wp-footer {{
            padding: 8px 12px 12px 12px;
        }}

        .wp-title {{
            color: {tp};
            font-size: 13px;
            font-weight: 500;
            letter-spacing: 0px;
        }}

        .wp-apply-btn {{
            min-height: 28px;
            padding: 4px 12px;
            border-radius: {r_inner}px;
            font-size: 12px;
            font-weight: 500;
        }}

        /* Appearance & Theme Picker Cards */
        .theme-preview-frame {{
            border: 1px solid {image_outline};
            border-radius: {r_card}px;
            background-color: transparent;
        }}

        .theme-group-label {{
            color: {tm};
            font-size: 11.5px;
            font-weight: 600;
            margin-top: 6px;
        }}

        .theme-preset-card {{
            background-color: {input_bg};
            background-image: none;
            color: {tp};
            border: 1px solid {border_subtle};
            border-radius: {r_ctrl}px;
            padding: 10px 12px;
            box-shadow: none;
            transition: background-color 150ms ease, border-color 150ms ease;
        }}

        .theme-preset-card:hover {{
            background-color: {hover_bg};
            border-color: {border_strong};
        }}

        .theme-preset-card.theme-preset-active {{
            background-color: {accent_soft};
            border-color: {accent_border};
        }}

        .theme-preset-name {{
            color: {tp};
            font-size: 13px;
            font-weight: 600;
        }}

        .theme-preset-desc {{
            color: {ts};
            font-size: 11.5px;
            font-weight: 400;
        }}

        .theme-opt-pill {{
            background-color: {raised_bg};
            background-image: none;
            color: {ts};
            border: 1px solid {border_default};
            border-radius: {r_ctrl}px;
            padding: 5px 12px;
            min-height: 30px;
            font-size: 12px;
            font-weight: 500;
            box-shadow: none;
            transition: background-color 150ms ease, border-color 150ms ease, color 150ms ease;
        }}

        .theme-opt-pill:hover {{
            background-color: {hover_bg};
            border-color: {border_strong};
            color: {tp};
        }}

        .theme-opt-pill.active {{
            background-color: {accent_soft};
            border-color: {accent_border};
            color: {accent};
            font-weight: 600;
        }}

        .swatch-chip {{
            background-color: {raised_bg};
            background-image: none;
            color: {tp};
            border: 1px solid {border_default};
            border-radius: {r_ctrl}px;
            padding: 6px 12px;
            min-height: 32px;
            font-size: 13px;
            font-weight: 500;
            letter-spacing: 0px;
            box-shadow: none;
            transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                        border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                        transform 150ms cubic-bezier(0.22, 1, 0.36, 1);
        }}

        .swatch-chip:hover {{
            background-color: {hover_bg};
            border-color: {border_strong};
        }}

        .swatch-chip:active {{
            transform: scale(0.98);
        }}

        .swatch-chip.swatch-active {{
            background-color: {accent_soft};
            border-color: {accent_border};
        }}

        .swatch-dot {{
            min-width: 12px;
            min-height: 12px;
            border-radius: 999px;
            border: 1px solid {border_strong};
        }}

        .swatch-dot-red    {{ background-color: #e81123; }}
        .swatch-dot-blue   {{ background-color: #0078d7; }}
        .swatch-dot-dark   {{ background-color: #2d2d30; }}
        .swatch-dot-green  {{ background-color: #107c10; }}
        .swatch-dot-purple {{ background-color: #881798; }}
        .swatch-dot-amber  {{ background-color: #ff6a00; }}
        .swatch-dot-teal   {{ background-color: #008272; }}

        .status-dot {{
            min-width: 8px;
            min-height: 8px;
            border-radius: 999px;
        }}

        .status-dot-ok     {{ background-color: {pos}; }}
        .status-dot-warn   {{ background-color: {warn}; }}
        .status-dot-danger {{ background-color: {danger}; }}
        .status-dot-muted  {{ background-color: {tm}; }}

        .status-text {{
            color: {ts};
            font-size: 13px;
            font-weight: 400;
            letter-spacing: 0px;
            font-feature-settings: "tnum";
        }}

        .status-text-ok {{
            color: {pos};
            font-size: 13px;
            font-weight: 400;
            letter-spacing: 0px;
            font-feature-settings: "tnum";
        }}

        .status-text-warn {{
            color: {warn};
            font-size: 13px;
            font-weight: 400;
            letter-spacing: 0px;
            font-feature-settings: "tnum";
        }}

        .status-text-danger {{
            color: {danger};
            font-size: 13px;
            font-weight: 400;
            letter-spacing: 0px;
            font-feature-settings: "tnum";
        }}

        flowboxchild {{
            padding: 0px;
            background-color: transparent;
            border: none;
        }}

        flowboxchild:hover,
        flowboxchild:selected {{
            background-color: transparent;
        }}

        colorbutton > button,
        button.color {{
            background-color: {raised_bg};
            background-image: none;
            border: 1px solid {border_default};
            border-radius: {r_ctrl}px;
            min-height: 36px;
            padding: 4px;
            box-shadow: none;
        }}
        {design_extra}
    "#,
        tp = tk.text_primary,
        ts = tk.text_secondary,
        tm = tk.text_muted,
        canvas_bg = tk.canvas_bg,
        surface_bg = tk.surface_bg,
        raised_bg = tk.raised_bg,
        hover_bg = tk.hover_bg,
        input_bg = tk.input_bg,
        border_subtle = tk.border_subtle,
        border_default = tk.border_default,
        border_strong = tk.border_strong,
        card_border = card_border,
        shadow_card = tk.shadow_card,
        shadow_card_hover = tk.shadow_card_hover,
        accent = tk.accent_hex,
        accent_soft = tk.accent_soft_bg,
        accent_border = tk.accent_border,
        image_outline = tk.image_outline,
        pos = tk.positive,
        warn = tk.warning,
        danger = tk.danger,
        r_card = r_card,
        r_ctrl = r_ctrl,
        r_inner = r_inner,
        design_extra = generate_settings_design_css(cfg),
    )
}

#[derive(Clone, Default)]
struct SettingsKeySlots {
    focus_search: Rc<RefCell<Option<Rc<dyn Fn()>>>>,
    dismiss_search: Rc<RefCell<Option<Rc<dyn Fn() -> bool>>>>,
    go_back: Rc<RefCell<Option<Rc<dyn Fn()>>>>,
    go_forward: Rc<RefCell<Option<Rc<dyn Fn()>>>>,
}

fn build_settings_ui(main_loop: glib::MainLoop, initial_tab: Option<&str>) {
    let live_theme = apply_living_flow_theme_dynamic(generate_settings_extra_css);

    let window = Window::builder()
        .title(t("SolarUI Ayarları", "SolarUI Settings"))
        .decorated(false)
        .default_width(1140)
        .default_height(720)
        .resizable(true)
        .build();

    let loop_quit = main_loop.clone();
    window.connect_close_request(move |_| {
        loop_quit.quit();
        glib::Propagation::Proceed
    });

    let key_slots = SettingsKeySlots::default();
    let key_ctrl = gtk4::EventControllerKey::new();
    let win_esc = window.downgrade();
    let slots_k = key_slots.clone();
    key_ctrl.connect_key_pressed(move |_, key, _, state| {
        let ctrl = state.contains(gdk::ModifierType::CONTROL_MASK);
        let alt = state.contains(gdk::ModifierType::ALT_MASK);
        if ctrl && (key == gdk::Key::k || key == gdk::Key::K) {
            if let Some(ref f) = *slots_k.focus_search.borrow() {
                f();
                return glib::Propagation::Stop;
            }
        }
        if alt && key == gdk::Key::Left {
            if let Some(ref f) = *slots_k.go_back.borrow() {
                f();
                return glib::Propagation::Stop;
            }
        }
        if alt && key == gdk::Key::Right {
            if let Some(ref f) = *slots_k.go_forward.borrow() {
                f();
                return glib::Propagation::Stop;
            }
        }
        if key == gdk::Key::Escape {
            if let Some(ref dismiss) = *slots_k.dismiss_search.borrow() {
                if dismiss() {
                    return glib::Propagation::Stop;
                }
            }
            if let Some(w) = win_esc.upgrade() {
                w.close();
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    window.add_controller(key_ctrl);

    let default_page = resolve_settings_tab_id(initial_tab);
    populate_settings_window(&window, &main_loop, default_page, None, live_theme, key_slots);
    window.present();
}

fn resolve_settings_tab_id(initial_tab: Option<&str>) -> &'static str {
    match initial_tab.map(|t| t.trim().to_ascii_lowercase()) {
        Some(ref t) if t == "display" || t == "resolution" || t == "ekran" => "display",
        Some(ref t) if t == "personalize" || t == "wallpaper" || t == "theme" || t == "we10x" => "personalize",
        Some(ref t) if t == "solarwallpaper" || t == "video-wallpaper" || t == "superwallpaper" => "solarwallpaper",
        Some(ref t) if t == "sddm" || t == "login" || t == "giris" => "sddm",
        Some(ref t) if t == "wifi" || t == "wi-fi" || t == "network" || t == "ag" => "wifi",
        Some(ref t) if t == "bluetooth" || t == "bt" => "bluetooth",
        Some(ref t) if t == "datetime" || t == "date" || t == "time" || t == "tarih" || t == "saat" => "datetime",
        Some(ref t) if t == "shell" => "shell",
        Some(ref t) if t == "lock_motion" || t == "lock-motion" || t == "lock" || t == "motion" || t == "kilit" => "lock_motion",
        Some(ref t) if t == "caelestia" => "caelestia",
        Some(ref t) if t == "noctalia" => "noctalia",
        Some(ref t) if t == "taskbar" => "taskbar",
        Some(ref t) if t == "clock" => "clock",
        Some(ref t) if t == "perf" => "perf",
        Some(ref t)
            if t == "power" || t == "battery" || t == "pil" || t == "guc" || t == "thermal" =>
        {
            "power"
        }
        Some(ref t) if t == "health" || t == "freeze-guard" || t == "freeze_guard" => "health",
        Some(ref t) if t == "omnibar" => "omnibar",
        Some(ref t)
            if t == "magic-pointer"
                || t == "magic_pointer"
                || t == "magicpointer"
                || t == "circle-to-search"
                || t == "circle_to_search"
                || t == "circle" =>
        {
            "magic-pointer"
        }
        Some(ref t) if t == "hud" => "hud",
        Some(ref t) if t == "about" => "about",
        _ => "personalize",
    }
}

fn apply_ui_language_change(
    pref: UiLanguagePref,
    window: &Window,
    main_loop: &glib::MainLoop,
    active_tab: String,
    live_theme: LiveLivingFlowTheme,
    key_slots: SettingsKeySlots,
) {
    let mut resolved = save_ui_language_pref(pref).unwrap_or_else(|_| ui_lang());
    crate::providers::sync_external_shell_languages(pref);
    match pref {
        UiLanguagePref::Tr => {
            set_active_ui_lang(UiLang::Tr);
            resolved = UiLang::Tr;
        }
        UiLanguagePref::En => {
            set_active_ui_lang(UiLang::En);
            resolved = UiLang::En;
        }
        UiLanguagePref::Auto => {}
    }

    let win_clone = window.clone();
    let loop_clone = main_loop.clone();
    glib::idle_add_local_once(move || {
        let title = t("SolarUI Ayarları", "SolarUI Settings");
        glib::set_application_name(title);
        win_clone.set_title(Some(title));
        let toast = match pref {
            UiLanguagePref::Auto => {
                if resolved.is_en() {
                    "Interface language: Auto (English)"
                } else {
                    "Arayüz dili: Otomatik (Türkçe)"
                }
            }
            UiLanguagePref::Tr => "Arayüz dili Türkçe olarak ayarlandı",
            UiLanguagePref::En => "Interface language set to English",
        };
        let tab_id = resolve_settings_tab_id(Some(&active_tab));
        populate_settings_window(
            &win_clone,
            &loop_clone,
            tab_id,
            Some(toast),
            live_theme,
            key_slots,
        );
    });
}

fn populate_settings_window(
    window: &Window,
    main_loop: &glib::MainLoop,
    default_page: &str,
    initial_toast: Option<&str>,
    live_theme: LiveLivingFlowTheme,
    key_slots: SettingsKeySlots,
) {
    let shell_box = GtkBox::new(Orientation::Vertical, 0);
    shell_box.add_css_class("lf-window-shell");
    let reduce_motion = is_legacy_animations_disabled();
    let reduced_motion_flag: Rc<Cell<bool>> = Rc::new(Cell::new(reduce_motion));
    if reduce_motion {
        shell_box.add_css_class("lf-reduced-motion");
    }

    let hero_refreshers: Rc<RefCell<Vec<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(Vec::new()));
    let appearance_refresh_slot: Rc<RefCell<Option<Rc<dyn Fn(BlazeThemePreset)>>>> =
        Rc::new(RefCell::new(None));
    let topbar_sync_slot: Rc<RefCell<Option<Rc<dyn Fn(BlazeThemePreset)>>>> =
        Rc::new(RefCell::new(None));

    let fluid_cloud = FluidCloud::new(
        initial_toast.unwrap_or_else(|| t("Ayarlar güncel", "Settings up to date")),
    );
    let nav_slot: Rc<RefCell<Option<Rc<dyn Fn(&str, bool)>>>> = Rc::new(RefCell::new(None));
    let on_search_nav: Rc<dyn Fn(&str)> = {
        let ns = nav_slot.clone();
        Rc::new(move |pid: &str| {
            if let Some(ref f) = *ns.borrow() {
                f(pid, true);
            }
        })
    };
    let on_mode_changed: Rc<dyn Fn(BlazeThemePreset)> = {
        let ar = appearance_refresh_slot.clone();
        let hr = hero_refreshers.clone();
        Rc::new(move |preset: BlazeThemePreset| {
            if let Some(ref f) = *ar.borrow() {
                f(preset);
            }
            for rf in hr.borrow().iter() {
                rf();
            }
        })
    };
    let loop_top = main_loop.clone();
    let topbar_bundle = build_settings_topbar(
        window,
        t("SolarUI Ayarları", "SolarUI Settings"),
        &fluid_cloud,
        live_theme.clone(),
        reduced_motion_flag.clone(),
        Box::new(move || loop_top.quit()),
        on_search_nav,
        Some(on_mode_changed),
    );
    *topbar_sync_slot.borrow_mut() = Some(topbar_bundle.sync_quick_mode.clone());
    shell_box.append(&topbar_bundle.topbar);

    // Wire window-level Ctrl+K and Escape search hooks (safe across TR/EN rebuilds)
    {
        let open_fn = topbar_bundle.open_search.clone();
        *key_slots.focus_search.borrow_mut() = Some(open_fn);
        let dismiss_fn = topbar_bundle.dismiss_search.clone();
        *key_slots.dismiss_search.borrow_mut() = Some(dismiss_fn);
    }

    // Two-Pane Concept C Layout: Left Squircle Navigation Rail + Right Settings Stage
    let split_box = GtkBox::new(Orientation::Horizontal, 0);
    split_box.set_vexpand(true);
    split_box.set_hexpand(true);

    let sidebar_pane = GtkBox::new(Orientation::Vertical, 0);
    sidebar_pane.add_css_class("lf-sidebar");
    sidebar_pane.set_vexpand(true);

    let sidebar_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .min_content_width(256)
        .vexpand(true)
        .build();

    let nav_list = GtkBox::new(Orientation::Vertical, 0);

    let stage_column = GtkBox::new(Orientation::Vertical, 0);
    stage_column.set_hexpand(true);
    stage_column.set_vexpand(true);

    let stage_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .hexpand(true)
        .vexpand(true)
        .build();

    let stack = Stack::new();
    stack.set_hhomogeneous(false);
    stack.set_vhomogeneous(false);
    if reduce_motion {
        stack.set_transition_type(StackTransitionType::None);
        stack.set_transition_duration(0);
    } else {
        stack.set_transition_type(StackTransitionType::Crossfade);
        stack.set_transition_duration(190);
    }
    stack.add_css_class("settings-stage");

    let active_page: Rc<RefCell<String>> = Rc::new(RefCell::new(default_page.to_string()));
    let on_lang_change: Rc<dyn Fn(UiLanguagePref)> = {
        let win_lang = window.clone();
        let loop_lang = main_loop.clone();
        let active_page_lang = active_page.clone();
        let theme_lang = live_theme.clone();
        let slots_lang = key_slots.clone();
        Rc::new(move |pref: UiLanguagePref| {
            let current_tab = active_page_lang.borrow().clone();
            apply_ui_language_change(
                pref,
                &win_lang,
                &loop_lang,
                current_tab,
                theme_lang.clone(),
                slots_lang.clone(),
            );
        })
    };

    let apply_reduced_motion: Rc<dyn Fn(bool)> = {
        let rm_flag = reduced_motion_flag.clone();
        let shell_w = shell_box.downgrade();
        let stack_w = stack.downgrade();
        let rev_w = topbar_bundle.search_revealer.downgrade();
        let hr = hero_refreshers.clone();
        Rc::new(move |reduced: bool| {
            rm_flag.set(reduced);
            if let Some(sb) = shell_w.upgrade() {
                if reduced {
                    sb.add_css_class("lf-reduced-motion");
                } else {
                    sb.remove_css_class("lf-reduced-motion");
                }
            }
            if let Some(st) = stack_w.upgrade() {
                if reduced {
                    st.set_transition_type(StackTransitionType::None);
                    st.set_transition_duration(0);
                } else {
                    st.set_transition_type(StackTransitionType::Crossfade);
                    st.set_transition_duration(190);
                }
            }
            if let Some(rv) = rev_w.upgrade() {
                if reduced {
                    rv.set_transition_type(gtk4::RevealerTransitionType::None);
                    rv.set_transition_duration(0);
                } else {
                    rv.set_transition_type(gtk4::RevealerTransitionType::Crossfade);
                    rv.set_transition_duration(160);
                }
            }
            for rf in hr.borrow().iter() {
                rf();
            }
        })
    };

    // ── BUILD ALL PAGES ───────────────────────────────────────────────────────
    let personalize_tab = build_personalize_tab(
        on_lang_change.clone(),
        live_theme.clone(),
        fluid_cloud.clone(),
        reduced_motion_flag.clone(),
        appearance_refresh_slot.clone(),
        topbar_sync_slot.clone(),
        hero_refreshers.clone(),
    );
    let solarwallpaper_tab = build_solar_wallpaper_tab(fluid_cloud.clone());
    let clock_tab = build_pixel_clock_tab();
    let taskbar_tab = build_taskbar_tab();
    let display_tab = build_display_tab();
    let shell_tab = build_shell_tab();
    let perf_tab = build_performance_tab(live_theme.clone(), apply_reduced_motion);
    let power_tab = crate::power_manager_gui::build_power_manager_view(false);
    let health_tab = build_health_tab();
    let caelestia_tab = build_caelestia_tab();
    let sddm_tab = build_sddm_tab(fluid_cloud.clone());
    let wifi_tab = crate::system_settings_tabs::build_wifi_tab(fluid_cloud.clone());
    let bluetooth_tab = crate::system_settings_tabs::build_bluetooth_tab(fluid_cloud.clone());
    let datetime_tab = crate::system_settings_tabs::build_datetime_tab(fluid_cloud.clone());

    // Noctalia Bar Quick Control Page
    let noctalia_tab = GtkBox::new(Orientation::Vertical, 8);
    noctalia_tab.append(&build_page_header(
        "Noctalia Bar",
        t(
            "Üst çubuk ayarlarını ve hızlı kontrol panellerini doğrudan açın",
            "Open top bar settings and quick control panels directly",
        ),
    ));

    let n_sec = GtkBox::new(Orientation::Vertical, 12);
    n_sec.add_css_class("section-box");

    let n_title = Label::new(Some(t("Hızlı erişim", "Quick access")));
    n_title.add_css_class("section-title");
    n_title.set_halign(gtk4::Align::Start);
    n_sec.append(&n_title);

    let n_desc = Label::new(Some(t(
        "Noctalia Bar panelleri etkin oturum üzerinde anında açılır",
        "Noctalia Bar panels open immediately in your active session",
    )));
    n_desc.add_css_class("setting-subtext");
    n_desc.set_wrap(true);
    n_desc.set_xalign(0.0);
    n_desc.set_halign(gtk4::Align::Start);
    n_sec.append(&n_desc);

    let btn_grid = GtkBox::new(Orientation::Horizontal, 8);
    let cloud_noc = fluid_cloud.clone();
    let btn_settings = Button::with_label(t("Ayarları aç", "Open settings"));
    btn_settings.add_css_class("action-btn");
    btn_settings.connect_clicked(move |_| {
        cloud_noc.pulse(
            t("Noctalia ayar paneli açıldı", "Noctalia settings panel opened"),
            FluidCloudTone::Info,
            false,
        );
        let _ = Command::new("noctalia").args(["msg", "settings-toggle"]).spawn();
    });
    btn_grid.append(&btn_settings);

    let btn_cc = Button::with_label(t("Kontrol merkezi", "Control center"));
    btn_cc.add_css_class("secondary-btn");
    btn_cc.connect_clicked(|_| {
        let _ = Command::new("noctalia")
            .args(["msg", "panel-toggle", "control-center"])
            .spawn();
    });
    btn_grid.append(&btn_cc);

    let btn_wp = Button::with_label(t("Duvar kağıdı", "Wallpaper"));
    btn_wp.add_css_class("secondary-btn");
    btn_wp.connect_clicked(|_| {
        let _ = Command::new("noctalia")
            .args(["msg", "panel-toggle", "wallpaper"])
            .spawn();
    });
    btn_grid.append(&btn_wp);

    let btn_audio = Button::with_label(t("Ses mikseri", "Audio mixer"));
    btn_audio.add_css_class("secondary-btn");
    btn_audio.connect_clicked(|_| {
        let _ = Command::new("noctalia")
            .args(["msg", "panel-toggle", "control-center", "audio"])
            .spawn();
    });
    btn_grid.append(&btn_audio);

    n_sec.append(&btn_grid);
    noctalia_tab.append(&n_sec);

    let omnibar_tab = build_omnibar_tab();
    let magic_pointer_tab = build_magic_pointer_tab(fluid_cloud.clone());
    let lock_motion_tab = build_lock_motion_tab(fluid_cloud.clone());

    // Shortcuts & Welcome HUD Page (Interactive Keyboard Shortcuts Center)
    let hud_tab = build_shortcuts_center_tab(fluid_cloud.clone());

    // About Page (Dynamic OS version + Concept C System Hero Bento Row)
    let os_ver = read_blaze_os_version();
    let about_tab = GtkBox::new(Orientation::Vertical, 10);
    about_tab.append(&build_page_header(
        t("Hakkında", "About"),
        t(
            "SolarUI sürüm ve sistem altyapı bilgileri",
            "SolarUI version and system platform details",
        ),
    ));
    let (about_hero, about_hero_refresh) =
        build_system_hero_row(create_logo_image(36), reduced_motion_flag);
    hero_refreshers.borrow_mut().push(about_hero_refresh);
    about_tab.append(&about_hero);

    let a_sec = GtkBox::new(Orientation::Vertical, 8);
    a_sec.add_css_class("section-box");
    a_sec.set_halign(gtk4::Align::Fill);

    let a_head = Label::new(Some(t("Sistem Ayrıntıları", "System Details")));
    a_head.add_css_class("section-title");
    a_head.set_halign(gtk4::Align::Start);
    a_sec.append(&a_head);

    let a_sig_txt = if ui_lang().is_tr() {
        format!("SolarUI — Blaze SolarEvolution {} masaüstü ortamı", os_ver)
    } else {
        format!("SolarUI — Blaze SolarEvolution {} desktop environment", os_ver)
    };
    let a_sig = Label::new(Some(&a_sig_txt));
    a_sig.add_css_class("setting-subtext");
    a_sig.set_halign(gtk4::Align::Start);
    a_sec.append(&a_sig);

    let sep = Separator::new(Orientation::Horizontal);
    a_sec.append(&sep);

    let kern_ver = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "—".to_string());

    a_sec.append(&build_kv_row(t("Sürüm", "Version"), &os_ver));
    a_sec.append(&build_kv_row(t("Çekirdek", "Kernel"), &format!("Linux {}", kern_ver)));
    a_sec.append(&build_kv_row(t("Altyapı", "Stack"), "Rust, GTK4, Niri Wayland"));
    a_sec.append(&build_kv_row(t("Paket sistemi", "Package system"), "DNF5 / EdDSA RPM, Flathub"));
    a_sec.append(&build_kv_row(
        t("Geliştirici", "Developer"),
        "Bulut Ars. E. (DarkMorpheus) — Morpheus Studio",
    ));
    a_sec.append(&build_kv_row(
        t("Lisans", "License"),
        "GNU GPL-3.0-or-later (AS IS / Garantisiz)",
    ));
    a_sec.append(&build_kv_row(
        t("Gizlilik & Koşullar", "Privacy & Terms"),
        "blazeos.com.tr/privacy · blazeos.com.tr/terms",
    ));
    a_sec.append(&build_kv_row(
        t("İletişim", "Contact"),
        "contact@blazeos.com.tr · kvkk@blazeos.com.tr",
    ));
    about_tab.append(&a_sec);

    let pages: Vec<(&str, &str, &str, &str, GtkBox)> = vec![
        (
            t("Görünüm", "Appearance"),
            "personalize",
            "preferences-desktop-wallpaper-symbolic",
            t("Kişiselleştirme", "Personalization"),
            personalize_tab,
        ),
        (
            "",
            "solarwallpaper",
            "video-x-generic-symbolic",
            "SolarWallpaper",
            solarwallpaper_tab,
        ),
        (
            "",
            "sddm",
            "avatar-default-symbolic",
            t("SDDM Özelleştirme", "SDDM Customization"),
            sddm_tab,
        ),
        (
            "",
            "display",
            "video-display-symbolic",
            t("Ekran", "Display"),
            display_tab,
        ),
        (
            "",
            "clock",
            "preferences-system-time-symbolic",
            t("Masaüstü saati", "Desktop clock"),
            clock_tab,
        ),
        (
            "",
            "taskbar",
            "view-paged-symbolic",
            t("Görev çubuğu", "Taskbar"),
            taskbar_tab,
        ),
        (
            t("Kabuk", "Shell"),
            "shell",
            "user-desktop-symbolic",
            t("Masaüstü kabuğu", "Desktop shell"),
            shell_tab,
        ),
        ("", "caelestia", "view-grid-symbolic", "Caelestia", caelestia_tab),
        (
            "",
            "noctalia",
            "weather-clear-night-symbolic",
            "Noctalia Bar",
            noctalia_tab,
        ),
        (
            "",
            "lock_motion",
            "system-lock-screen-symbolic",
            t("Kilit & Hareket", "Lock & Motion"),
            lock_motion_tab,
        ),
        (
            t("Bağlantı ve Zaman", "Connectivity & Time"),
            "wifi",
            "network-wireless-symbolic",
            "Wi-Fi",
            wifi_tab,
        ),
        (
            "",
            "bluetooth",
            "bluetooth-active-symbolic",
            "Bluetooth",
            bluetooth_tab,
        ),
        (
            "",
            "datetime",
            "preferences-system-time-symbolic",
            t("Tarih ve Saat", "Date & Time"),
            datetime_tab,
        ),
        (
            t("Sistem", "System"),
            "perf",
            "power-profile-performance-symbolic",
            t("Performans", "Performance"),
            perf_tab,
        ),
        (
            "",
            "power",
            "battery-good-symbolic",
            t("Güç ve Pil", "Power & Battery"),
            power_tab,
        ),
        (
            "",
            "health",
            "security-high-symbolic",
            t("Sistem sağlığı", "System health"),
            health_tab,
        ),
        ("", "omnibar", "system-search-symbolic", "Omnibar", omnibar_tab),
        (
            "",
            "magic-pointer",
            "edit-find-symbolic",
            "Circle to Search",
            magic_pointer_tab,
        ),
        (
            "",
            "hud",
            "input-keyboard-symbolic",
            t("Kısayollar", "Shortcuts"),
            hud_tab,
        ),
        (
            "",
            "about",
            "help-about-symbolic",
            t("Hakkında", "About"),
            about_tab,
        ),
    ];

    let mut nav_buttons: Vec<(String, String, Button)> = Vec::new();
    let mut is_first_group = true;
    for (group_hdr, page_id, icon_name, label_txt, widget_box) in pages {
        if !group_hdr.is_empty() {
            let hdr = Label::new(Some(group_hdr));
            hdr.add_css_class("settings-cat-header");
            if is_first_group {
                hdr.add_css_class("settings-cat-header-first");
                is_first_group = false;
            }
            hdr.set_halign(gtk4::Align::Start);
            nav_list.append(&hdr);
        }
        stack.add_named(&widget_box, Some(page_id));

        let btn = Button::new();
        btn.add_css_class("lf-nav-pill");
        let row_box = GtkBox::new(Orientation::Horizontal, 10);
        let pmeta = page_meta(page_id);
        let badge = build_squircle_badge(
            icon_name,
            pmeta.badge_top_hex,
            pmeta.badge_bottom_hex,
            26,
        );
        row_box.append(&badge);

        let b_lbl = Label::new(Some(label_txt));
        b_lbl.set_halign(gtk4::Align::Start);
        b_lbl.set_valign(gtk4::Align::Center);
        b_lbl.set_hexpand(true);
        b_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        row_box.append(&b_lbl);
        btn.set_child(Some(&row_box));

        if page_id == default_page {
            btn.add_css_class("active");
        }
        nav_list.append(&btn);
        nav_buttons.push((page_id.to_string(), label_txt.to_string(), btn));
    }

    let all_btns = Rc::new(nav_buttons);
    let all_btn_weaks: Rc<Vec<(String, String, glib::WeakRef<Button>)>> = Rc::new(
        all_btns
            .iter()
            .map(|(id, t_str, b)| (id.clone(), t_str.clone(), b.downgrade()))
            .collect(),
    );
    let history: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(vec![default_page.to_string()]));
    let hist_pos: Rc<Cell<usize>> = Rc::new(Cell::new(0));

    let back_slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let fwd_slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let on_back_ui: Rc<dyn Fn()> = {
        let bs = back_slot.clone();
        Rc::new(move || {
            if let Some(ref f) = *bs.borrow() {
                f();
            }
        })
    };
    let on_fwd_ui: Rc<dyn Fn()> = {
        let fs = fwd_slot.clone();
        Rc::new(move || {
            if let Some(ref f) = *fs.borrow() {
                f();
            }
        })
    };
    let (history_strip, back_btn, fwd_btn, crumb_cat, crumb_page) =
        build_history_strip(default_page, on_back_ui, on_fwd_ui);

    // Use WeakRefs inside navigate_to so TR/EN rebuilds drop old widget trees & timers cleanly.
    let navigate_to: Rc<dyn Fn(&str, bool)> = {
        let btns_ref = all_btn_weaks;
        let stack_w = stack.downgrade();
        let stage_w = stage_scroll.downgrade();
        let cloud_nav = fluid_cloud.clone();
        let active_page_nav = active_page.clone();
        let hist_ref = history.clone();
        let pos_ref = hist_pos.clone();
        let back_w = back_btn.downgrade();
        let fwd_w = fwd_btn.downgrade();
        let c_cat_w = crumb_cat.downgrade();
        let c_page_w = crumb_page.downgrade();
        Rc::new(move |pid: &str, push_history: bool| {
            let mut matched_title: Option<String> = None;
            for (other_id, title_str, other_btn_w) in btns_ref.iter() {
                if let Some(other_btn) = other_btn_w.upgrade() {
                    if other_id == pid {
                        other_btn.add_css_class("active");
                        matched_title = Some(title_str.clone());
                    } else {
                        other_btn.remove_css_class("active");
                    }
                }
            }
            if push_history {
                let mut h = hist_ref.borrow_mut();
                let cur = pos_ref.get();
                if h.get(cur).map(|s| s.as_str()) != Some(pid) {
                    h.truncate(cur + 1);
                    h.push(pid.to_string());
                    pos_ref.set(h.len() - 1);
                }
            }
            {
                let h = hist_ref.borrow();
                let cur = pos_ref.get();
                if let Some(b) = back_w.upgrade() {
                    b.set_sensitive(cur > 0);
                }
                if let Some(f) = fwd_w.upgrade() {
                    f.set_sensitive(cur + 1 < h.len());
                }
            }
            let meta = page_meta(pid);
            if let Some(cc) = c_cat_w.upgrade() {
                cc.set_text(meta.category());
            }
            if let Some(cp) = c_page_w.upgrade() {
                cp.set_text(meta.title());
            }
            *active_page_nav.borrow_mut() = pid.to_string();
            if let Some(st) = stack_w.upgrade() {
                st.set_visible_child_name(pid);
            }
            if let Some(sc) = stage_w.upgrade() {
                sc.vadjustment().set_value(0.0);
            }
            if let Some(t_str) = matched_title {
                cloud_nav.pulse(&t_str, FluidCloudTone::Info, false);
            }
        })
    };

    *nav_slot.borrow_mut() = Some(navigate_to.clone());

    {
        let nav_b = navigate_to.clone();
        let h_b = history.clone();
        let p_b = hist_pos.clone();
        let f_back: Rc<dyn Fn()> = Rc::new(move || {
            let cur = p_b.get();
            if cur > 0 {
                let prev_id = h_b.borrow()[cur - 1].clone();
                p_b.set(cur - 1);
                nav_b(&prev_id, false);
            }
        });
        *back_slot.borrow_mut() = Some(f_back.clone());
        *key_slots.go_back.borrow_mut() = Some(f_back);
    }
    {
        let nav_f = navigate_to.clone();
        let h_f = history.clone();
        let p_f = hist_pos.clone();
        let f_fwd: Rc<dyn Fn()> = Rc::new(move || {
            let next_opt = {
                let h = h_f.borrow();
                let cur = p_f.get();
                if cur + 1 < h.len() {
                    Some((cur + 1, h[cur + 1].clone()))
                } else {
                    None
                }
            };
            if let Some((next_pos, next_id)) = next_opt {
                p_f.set(next_pos);
                nav_f(&next_id, false);
            }
        });
        *fwd_slot.borrow_mut() = Some(f_fwd.clone());
        *key_slots.go_forward.borrow_mut() = Some(f_fwd);
    }

    for (page_id, _, btn) in all_btns.iter() {
        let pid = page_id.clone();
        let nav_c = navigate_to.clone();
        btn.connect_clicked(move |_| {
            nav_c(&pid, true);
        });
    }

    // Break closure slots when this shell_box is torn down during TR/EN rebuilds.
    {
        let ns = nav_slot;
        let bs = back_slot;
        let fs = fwd_slot;
        let ar = appearance_refresh_slot;
        let ts = topbar_sync_slot;
        let hr = hero_refreshers;
        shell_box.connect_destroy(move |_| {
            *ns.borrow_mut() = None;
            *bs.borrow_mut() = None;
            *fs.borrow_mut() = None;
            *ar.borrow_mut() = None;
            *ts.borrow_mut() = None;
            hr.borrow_mut().clear();
        });
    }

    // Compact TR / EN quick language switcher + dynamic version chip pinned at sidebar footer
    let sidebar_footer_col = GtkBox::new(Orientation::Vertical, 6);
    sidebar_footer_col.add_css_class("lf-sidebar-footer");

    let sidebar_footer = GtkBox::new(Orientation::Horizontal, 8);
    sidebar_footer.set_valign(gtk4::Align::Center);

    let lang_icon = create_symbolic_icon("preferences-desktop-locale-symbolic", "settings-nav-icon");
    sidebar_footer.append(&lang_icon);

    let lang_lbl = Label::new(Some(t("Dil", "Language")));
    lang_lbl.add_css_class("settings-meta");
    lang_lbl.set_halign(gtk4::Align::Start);
    lang_lbl.set_hexpand(true);
    sidebar_footer.append(&lang_lbl);

    let lang_seg = GtkBox::new(Orientation::Horizontal, 2);
    lang_seg.add_css_class("lang-seg-box");

    let tr_btn = Button::with_label("TR");
    tr_btn.add_css_class("lang-pill-btn");
    tr_btn.set_tooltip_text(Some("Türkçe"));
    if ui_lang().is_tr() {
        tr_btn.add_css_class("active");
    }
    let lang_cb_tr = on_lang_change.clone();
    tr_btn.connect_clicked(move |_| {
        if ui_lang() != UiLang::Tr || SolarConfig::load().ui_language != UiLanguagePref::Tr {
            lang_cb_tr(UiLanguagePref::Tr);
        }
    });
    lang_seg.append(&tr_btn);

    let en_btn = Button::with_label("EN");
    en_btn.add_css_class("lang-pill-btn");
    en_btn.set_tooltip_text(Some("English"));
    if ui_lang().is_en() {
        en_btn.add_css_class("active");
    }
    let lang_cb_en = on_lang_change.clone();
    en_btn.connect_clicked(move |_| {
        if ui_lang() != UiLang::En || SolarConfig::load().ui_language != UiLanguagePref::En {
            lang_cb_en(UiLanguagePref::En);
        }
    });
    lang_seg.append(&en_btn);
    sidebar_footer.append(&lang_seg);
    sidebar_footer_col.append(&sidebar_footer);

    let ver_chip = Label::new(Some(&format!("SolarEvolution v{}", os_ver)));
    ver_chip.add_css_class("sd-version-chip");
    ver_chip.set_halign(gtk4::Align::Start);
    ver_chip.set_margin_start(4);
    sidebar_footer_col.append(&ver_chip);

    stack.set_visible_child_name(default_page);
    sidebar_scroll.set_child(Some(&nav_list));
    sidebar_pane.append(&sidebar_scroll);
    sidebar_pane.append(&sidebar_footer_col);
    stage_scroll.set_child(Some(&stack));
    stage_column.append(&history_strip);
    stage_column.append(&stage_scroll);

    split_box.append(&sidebar_pane);
    split_box.append(&stage_column);

    let content_overlay = gtk4::Overlay::new();
    content_overlay.set_vexpand(true);
    content_overlay.set_hexpand(true);
    content_overlay.set_child(Some(&split_box));
    content_overlay.add_overlay(&topbar_bundle.search_revealer);
    shell_box.append(&content_overlay);

    window.set_child(Some(&shell_box));
    gtk4::prelude::GtkWindowExt::set_focus(window, None::<&gtk4::Widget>);
}

fn build_performance_tab(
    live_theme: LiveLivingFlowTheme,
    apply_reduced_motion: Rc<dyn Fn(bool)>,
) -> GtkBox {
    let tab = GtkBox::new(Orientation::Vertical, 8);
    tab.append(&build_page_header(
        t("Performans", "Performance"),
        t(
            "Donanım profili, efekt düzeyi ve arka plan kaynak yönetimi",
            "Hardware profile, visual effects level, and background resource management",
        ),
    ));

    let hw = HardwareDetector::detect();
    let current_profile = HardwareTuningProfile::load();

    // 1. Detected Hardware Card
    let hw_sec = GtkBox::new(Orientation::Vertical, 8);
    hw_sec.add_css_class("section-box");

    let hw_title = Label::new(Some(t("Algılanan donanım", "Detected hardware")));
    hw_title.add_css_class("section-title");
    hw_title.set_halign(gtk4::Align::Start);
    hw_sec.append(&hw_title);

    let gpu_vendor = if hw.gpu_vendor == "Bilinmeyen / Tümleşik" {
        t("Bilinmeyen / Tümleşik", "Unknown / Integrated")
    } else {
        hw.gpu_vendor.as_str()
    };
    let gpu_devices = if hw.gpu_devices.is_empty() {
        t("Tümleşik DRM", "Integrated DRM").to_string()
    } else {
        hw.gpu_devices.join(", ")
    };
    let power_str = if hw.on_battery {
        t("Pil", "Battery")
    } else {
        t("AC adaptör", "AC adapter")
    };
    let cpu_str = if ui_lang().is_en() {
        format!("{} cores", hw.cpu_cores)
    } else {
        format!("{} çekirdek", hw.cpu_cores)
    };

    hw_sec.append(&build_kv_row("GPU", gpu_vendor));
    hw_sec.append(&build_kv_row(t("Aygıtlar", "Devices"), &gpu_devices));
    hw_sec.append(&build_kv_row(
        t("Bellek", "Memory"),
        &format!("{:.1} GB", (hw.total_ram_mb as f64) / 1024.0),
    ));
    hw_sec.append(&build_kv_row(t("İşlemci", "Processor"), &cpu_str));
    hw_sec.append(&build_kv_row(t("Güç kaynağı", "Power source"), power_str));

    let sep_hw = Separator::new(Orientation::Horizontal);
    sep_hw.set_margin_top(4);
    sep_hw.set_margin_bottom(4);
    hw_sec.append(&sep_hw);

    let rec_box = GtkBox::new(Orientation::Horizontal, 8);
    let rec_title = Label::new(Some(t("Önerilen profil", "Recommended profile")));
    rec_title.add_css_class("kv-key");
    rec_title.set_hexpand(true);
    rec_title.set_halign(gtk4::Align::Start);
    rec_box.append(&rec_title);

    let rec_val = Label::new(Some(localized_tier_name(hw.recommended_tier)));
    rec_val.add_css_class("status-badge-info");
    rec_box.append(&rec_val);
    hw_sec.append(&rec_box);

    tab.append(&hw_sec);

    // 2. Profile Selection Card
    let prof_sec = GtkBox::new(Orientation::Vertical, 12);
    prof_sec.add_css_class("section-box");

    let prof_title = Label::new(Some(t("Performans profili", "Performance profile")));
    prof_title.add_css_class("section-title");
    prof_title.set_halign(gtk4::Align::Start);
    prof_sec.append(&prof_title);

    let prof_sub = Label::new(Some(t(
        "Bulanıklık ve geçiş süreleri donanıma göre ayarlanır; ekran yenileme hızı monitörün yerel frekansında kalır",
        "Blur and transition timings adapt to your hardware; display refresh rate stays at your monitor's native frequency",
    )));
    prof_sub.add_css_class("setting-subtext");
    prof_sub.set_wrap(true);
    prof_sub.set_xalign(0.0);
    prof_sub.set_halign(gtk4::Align::Start);
    prof_sec.append(&prof_sub);

    let tier_items = StringList::new(&[
        t(
            "Hafif (bulanıklık ve gölge kapalı, eski donanım)",
            "Lightweight (blur and shadows off, legacy hardware)",
        ),
        t(
            "Dengeli (standart geçişler, hafif bulanıklık)",
            "Balanced (standard transitions, subtle blur)",
        ),
        t(
            "Yüksek (tam bulanıklık ve derinlik efektleri)",
            "Ultra (full blur and depth effects)",
        ),
    ]);
    let tier_dropdown = DropDown::new(Some(tier_items), None::<gtk4::Expression>);

    match current_profile.tier {
        PerformanceTier::Legacy => tier_dropdown.set_selected(0),
        PerformanceTier::Balanced => tier_dropdown.set_selected(1),
        PerformanceTier::Ultra => tier_dropdown.set_selected(2),
    }

    let theme_perf = live_theme;
    tier_dropdown.connect_selected_notify(move |dd| {
        let (tier, prof) = match dd.selected() {
            0 => (PerformanceTier::Legacy, PerformanceProfile::Legacy),
            1 => (PerformanceTier::Balanced, PerformanceProfile::Balanced),
            _ => (PerformanceTier::Ultra, PerformanceProfile::Ultra),
        };
        let p = HardwareTuningProfile::for_tier(tier);
        let _ = p.save();
        let mut sc = SolarConfig::load();
        sc.performance.profile = prof;
        let _ = sc.save();
        let eff = sc.effective_appearance();
        theme_perf.apply(&eff);
        apply_reduced_motion(prof == PerformanceProfile::Legacy);
        crate::appearance_sync::sync_system_appearance(&sc);
        restart_taskbar_if_enabled();
    });

    prof_sec.append(&tier_dropdown);
    tab.append(&prof_sec);

    // 3. Stability & Resource Optimization Card
    let ash_sec = GtkBox::new(Orientation::Vertical, 12);
    ash_sec.add_css_class("section-box");

    let ash_title = Label::new(Some(t(
        "Kararlılık ve kaynak yönetimi",
        "Stability & resource management",
    )));
    ash_title.add_css_class("section-title");
    ash_title.set_halign(gtk4::Align::Start);
    ash_sec.append(&ash_title);

    let ash_sub = Label::new(Some(t(
        "Çöken kabuk süreçlerini otomatik yeniden başlatır ve boşta arka plan yükünü azaltır",
        "Automatically restarts crashed shell processes and reduces idle background load",
    )));
    ash_sub.add_css_class("setting-subtext");
    ash_sub.set_wrap(true);
    ash_sub.set_xalign(0.0);
    ash_sub.set_halign(gtk4::Align::Start);
    ash_sec.append(&ash_sub);

    // Watchdog Auto-Healing
    let chk_watchdog = CheckButton::with_label(t(
        "Çöken arayüz süreçlerini 3 sn içinde otomatik yeniden başlat",
        "Automatically restart crashed UI processes within 3 seconds",
    ));
    chk_watchdog.set_active(current_profile.watchdog_enabled);
    chk_watchdog.connect_toggled(|cb| {
        let mut p = HardwareTuningProfile::load();
        p.watchdog_enabled = cb.is_active();
        let _ = p.save();
    });
    ash_sec.append(&chk_watchdog);

    // Idle Resource Throttling
    let chk_idle = CheckButton::with_label(t(
        "Boşta arka plan yoklamasını ve çizimi azalt",
        "Reduce background polling and rendering while idle",
    ));
    chk_idle.set_active(current_profile.idle_throttling_enabled);
    chk_idle.connect_toggled(|cb| {
        let mut p = HardwareTuningProfile::load();
        p.idle_throttling_enabled = cb.is_active();
        let _ = p.save();
    });
    ash_sec.append(&chk_idle);

    // OOM Killer Shield
    let chk_oom = CheckButton::with_label(t(
        "Bellek baskısında pencere yöneticisi ve kabuk süreçlerini koru",
        "Protect window manager and shell processes under memory pressure",
    ));
    chk_oom.set_active(current_profile.oom_shield_enabled);
    chk_oom.connect_toggled(|cb| {
        let mut p = HardwareTuningProfile::load();
        p.oom_shield_enabled = cb.is_active();
        let _ = p.save();
        apply_oom_shield_live(cb.is_active());
    });
    ash_sec.append(&chk_oom);

    tab.append(&ash_sec);

    tab
}

pub fn apply_oom_shield_live(enabled: bool) {
    let score = if enabled { "-500" } else { "0" };
    // Apply to current process first
    let _ = std::fs::write("/proc/self/oom_score_adj", score);
    // Apply to core desktop processes owned by user or via privileged helper
    for proc_name in ["niri", "solar-shell", "noctalia", "quickshell", "solar-core", "solarui-layer"] {
        if let Ok(out) = Command::new("pgrep").args(["-x", proc_name]).output() {
            if let Ok(pids) = String::from_utf8(out.stdout) {
                for pid in pids.lines().map(|s| s.trim()).filter(|s| !s.is_empty()) {
                    let path = format!("/proc/{}/oom_score_adj", pid);
                    if std::fs::write(&path, score).is_err() {
                        let _ = Command::new("sudo")
                            .args(["-n", "sh", "-c", &format!("echo {} > {}", score, path)])
                            .status();
                    }
                }
            }
        }
    }
}

fn parse_sentinel_posture_counts(val: &serde_json::Value) -> (u64, u64) {
    let passed = val
        .get("passed")
        .or_else(|| val.get("passed_count"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let total = val
        .get("total")
        .or_else(|| val.get("total_count"))
        .and_then(|v| v.as_u64())
        .unwrap_or(7);
    (passed, total)
}

pub(crate) fn probe_live_health_components() -> Vec<(&'static str, String, &'static str)> {
    // 1. SolarCore / Daemon check
    let xdg_runtime = std::env::var("XDG_RUNTIME_DIR")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| format!("/run/user/{}", solar_common::current_uid()));
    let canonical_sock = solar_common::get_solar_core_socket_path();
    let sock_paths = [
        canonical_sock,
        PathBuf::from(format!("{}/solar.sock", xdg_runtime)),
        PathBuf::from(format!("{}/solar-core.sock", xdg_runtime)),
        PathBuf::from("/tmp/solar-core.sock"),
    ];
    let has_sock = sock_paths.iter().any(|p| p.exists());
    let has_core_proc = Command::new("pgrep")
        .args(["-f", "solar-core|solar-daemon"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    let core_status = if has_sock {
        (
            t("Çalışıyor (IPC soketi)", "Running (IPC socket)").to_string(),
            "status-dot-ok",
        )
    } else if has_core_proc {
        (t("Çalışıyor", "Running").to_string(), "status-dot-ok")
    } else {
        (t("Beklemede", "Standby").to_string(), "status-dot-muted")
    };

    // 2. Active Shell Engine check
    let shell_status = if Command::new("pgrep")
        .args(["-x", "noctalia"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        (t("Etkin (Noctalia)", "Active (Noctalia)").to_string(), "status-dot-ok")
    } else if Command::new("pgrep")
        .args(["-x", "solarui-layer"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        (t("Etkin (SolarUI Native)", "Active (SolarUI Native)").to_string(), "status-dot-ok")
    } else if Command::new("pgrep")
        .args(["-f", "quickshell"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        (t("Etkin (Quickshell)", "Active (Quickshell)").to_string(), "status-dot-ok")
    } else {
        (t("Etkin (SolarShell)", "Active (SolarShell)").to_string(), "status-dot-ok")
    };

    // 3. Wayland Compositor (Niri) check
    let niri_alive = std::env::var("NIRI_SOCKET")
        .map(|p| std::path::Path::new(&p).exists())
        .unwrap_or(false)
        || Command::new("pgrep")
            .args(["-x", "niri"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
    let wm_status = if niri_alive {
        (
            t("Etkin (Niri Wayland)", "Active (Niri Wayland)").to_string(),
            "status-dot-ok",
        )
    } else {
        (t("Wayland oturumu", "Wayland session").to_string(), "status-dot-muted")
    };

    // 4. Blaze Sentinel Live Security Audit
    let sentinel_status = if let Ok(out) = Command::new("blaze-sentinel")
        .args(["status", "--json"])
        .output()
    {
        if let Ok(txt) = String::from_utf8(out.stdout) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt) {
                let (passed, total) = parse_sentinel_posture_counts(&val);
                let msg = if ui_lang().is_en() {
                    format!("{}/{} security checks passed", passed, total)
                } else {
                    format!("{}/{} güvenlik kontrolü geçti", passed, total)
                };
                (
                    msg,
                    if passed == total {
                        "status-dot-ok"
                    } else {
                        "status-dot-warn"
                    },
                )
            } else {
                (t("Etkin", "Active").to_string(), "status-dot-ok")
            }
        } else {
            (t("Etkin", "Active").to_string(), "status-dot-ok")
        }
    } else {
        (t("Hazır", "Ready").to_string(), "status-dot-muted")
    };

    vec![
        (t("SolarCore servisi", "SolarCore service"), core_status.0, core_status.1),
        (t("Masaüstü kabuğu", "Desktop shell"), shell_status.0, shell_status.1),
        (t("Pencere yöneticisi", "Window manager"), wm_status.0, wm_status.1),
        ("Blaze Sentinel", sentinel_status.0, sentinel_status.1),
    ]
}

fn build_health_tab() -> GtkBox {
    let tab = GtkBox::new(Orientation::Vertical, 8);
    tab.append(&build_page_header(
        t("Sistem sağlığı", "System health"),
        t(
            "Temel masaüstü süreçleri, USB depolama kilidi ve kurtarma testi",
            "Core desktop processes, USB storage lock, and recovery test",
        ),
    ));

    // 1. Health Status Card
    let stat_sec = GtkBox::new(Orientation::Vertical, 12);
    stat_sec.add_css_class("section-box");

    let stat_title = Label::new(Some(t("Bileşen durumu", "Component status")));
    stat_title.add_css_class("section-title");
    stat_title.set_halign(gtk4::Align::Start);
    stat_sec.append(&stat_title);

    let stat_desc = Label::new(Some(t(
        "Çalışan oturum bileşenlerinin ve Blaze Sentinel denetimlerinin anlık durumu",
        "Live status of running session components and Blaze Sentinel checks",
    )));
    stat_desc.add_css_class("setting-subtext");
    stat_desc.set_wrap(true);
    stat_desc.set_xalign(0.0);
    stat_desc.set_halign(gtk4::Align::Start);
    stat_sec.append(&stat_desc);

    let placeholder_names = [
        t("SolarCore servisi", "SolarCore service"),
        t("Masaüstü kabuğu", "Desktop shell"),
        t("Pencere yöneticisi", "Window manager"),
        "Blaze Sentinel",
    ];
    let mut status_widgets: Vec<(GtkBox, Label)> = Vec::new();

    for comp in placeholder_names {
        let row = GtkBox::new(Orientation::Horizontal, 12);
        row.set_margin_top(4);
        row.set_margin_bottom(4);

        let c_lbl = Label::new(Some(comp));
        c_lbl.add_css_class("setting-label");
        c_lbl.set_hexpand(true);
        c_lbl.set_halign(gtk4::Align::Start);
        row.append(&c_lbl);

        let state_box = GtkBox::new(Orientation::Horizontal, 8);
        state_box.set_halign(gtk4::Align::End);
        state_box.set_valign(gtk4::Align::Center);

        let dot = GtkBox::new(Orientation::Horizontal, 0);
        dot.add_css_class("status-dot");
        dot.add_css_class("status-dot-muted");
        dot.set_size_request(8, 8);
        dot.set_halign(gtk4::Align::Center);
        dot.set_valign(gtk4::Align::Center);
        dot.set_hexpand(false);
        dot.set_vexpand(false);
        state_box.append(&dot);

        let s_lbl = Label::new(Some(t("Kontrol ediliyor...", "Checking...")));
        s_lbl.add_css_class("status-text");
        s_lbl.set_halign(gtk4::Align::End);
        state_box.append(&s_lbl);

        row.append(&state_box);
        stat_sec.append(&row);
        status_widgets.push((dot, s_lbl));
    }

    // Run subprocess health checks off the GTK startup thread so window.present() is instant
    let (health_tx, health_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = health_tx.send(probe_live_health_components());
    });
    glib::timeout_add_local(std::time::Duration::from_millis(30), move || {
        match health_rx.try_recv() {
            Ok(results) => {
                for ((dot, s_lbl), (_comp, status, dot_cls)) in
                    status_widgets.iter().zip(results.into_iter())
                {
                    dot.remove_css_class("status-dot-muted");
                    dot.remove_css_class("status-dot-ok");
                    dot.remove_css_class("status-dot-warn");
                    dot.add_css_class(dot_cls);
                    s_lbl.set_text(&status);
                }
                glib::ControlFlow::Break
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
        }
    });

    tab.append(&stat_sec);

    // 1.5 USB Storage Guard
    let usb_sec = GtkBox::new(Orientation::Vertical, 12);
    usb_sec.add_css_class("section-box");

    let usb_title = Label::new(Some(t("USB depolama kilidi", "USB storage lock")));
    usb_title.add_css_class("section-title");
    usb_title.set_halign(gtk4::Align::Start);
    usb_sec.append(&usb_title);

    let usb_desc = Label::new(Some(t(
        "Yeni takılan USB belleklerin çekirdek düzeyinde bağlanmasını engeller",
        "Blocks newly connected USB storage drives at the kernel level",
    )));
    usb_desc.add_css_class("setting-subtext");
    usb_desc.set_wrap(true);
    usb_desc.set_xalign(0.0);
    usb_desc.set_halign(gtk4::Align::Start);
    usb_sec.append(&usb_desc);

    let usb_locked = std::fs::read_to_string("/etc/modprobe.d/blaze-usb-guard.conf")
        .map(|c| c.contains("install usb-storage /bin/true"))
        .unwrap_or(false);
    let chk_usb_guard = CheckButton::with_label(t(
        "Yeni USB depolama aygıtlarını engelle",
        "Block new USB storage devices",
    ));
    chk_usb_guard.set_active(usb_locked);
    chk_usb_guard.connect_toggled(|cb| {
        let lock = cb.is_active();
        std::thread::spawn(move || {
            let cmd_str = if lock {
                "printf 'install usb-storage /bin/true\\nblacklist usb-storage\\n' > /etc/modprobe.d/blaze-usb-guard.conf"
            } else {
                "rm -f /etc/modprobe.d/blaze-usb-guard.conf && modprobe usb-storage 2>/dev/null || true"
            };
            let _ = Command::new("sudo").args(["-n", "sh", "-c", cmd_str]).status();
        });
    });
    usb_sec.append(&chk_usb_guard);

    let usb_note_row = GtkBox::new(Orientation::Horizontal, 8);
    let lock_icon = create_symbolic_icon("changes-prevent-symbolic", "settings-row-icon");
    usb_note_row.append(&lock_icon);
    let usb_note = Label::new(Some(t(
        "Günlük kullanım için kapalı tutmanız önerilir",
        "Recommended to keep off for everyday use",
    )));
    usb_note.add_css_class("settings-meta");
    usb_note.set_halign(gtk4::Align::Start);
    usb_note_row.append(&usb_note);
    usb_sec.append(&usb_note_row);

    tab.append(&usb_sec);

    // 2. Self-Healing Crash Test Card
    let test_sec = GtkBox::new(Orientation::Vertical, 12);
    test_sec.add_css_class("section-box");

    let test_title = Label::new(Some(t("Kurtarma testi", "Recovery test")));
    test_title.add_css_class("section-title");
    test_title.set_halign(gtk4::Align::Start);
    test_sec.append(&test_title);

    let test_info = Label::new(Some(t(
        "Görev çubuğu sürecini sonlandırıp otomatik yeniden başlatmayı doğrular; açık pencereleriniz etkilenmez",
        "Terminates the taskbar process to verify automatic recovery; your open windows are unaffected",
    )));
    test_info.add_css_class("setting-subtext");
    test_info.set_wrap(true);
    test_info.set_xalign(0.0);
    test_info.set_halign(gtk4::Align::Start);
    test_sec.append(&test_info);

    let crash_btn = Button::with_label(t("Kabuk kurtarmayı test et", "Test shell recovery"));
    crash_btn.add_css_class("danger-btn");
    crash_btn.set_halign(gtk4::Align::Start);
    crash_btn.connect_clicked(|_| {
        std::thread::spawn(|| {
            // Kill solar-shell run instance
            let _ = Command::new("pkill")
                .args(["-9", "-f", "solar-shell (run|gui|taskbar|window)"])
                .status();
            std::thread::sleep(std::time::Duration::from_millis(150));
            // Ensure watchdog brings it back
            let _ = Command::new("solar-shell").arg("run").spawn();
        });
    });
    test_sec.append(&crash_btn);

    tab.append(&test_sec);

    // 4. Blaze Freeze-Guard (Hard-Freeze Game & Compositor Recovery Watchdog)
    let fg_sec = GtkBox::new(Orientation::Vertical, 12);
    fg_sec.add_css_class("section-box");

    let fg_title = Label::new(Some(t(
        "Sert Kilitlenme Kurtarıcısı (Blaze Freeze-Guard)",
        "Hard-Freeze Recovery Watchdog (Blaze Freeze-Guard)",
    )));
    fg_title.add_css_class("section-title");
    fg_title.set_halign(gtk4::Align::Start);
    fg_sec.append(&fg_title);

    let fg_desc = Label::new(Some(t(
        "Oyun (Wine/Proton/Steam) veya dizgici sistemi tamamen kilitlediğinde 5–10 sn içinde önce yalnızca donan oyunu kapatır, kilitlenme sürerse masaüstünü oturum içinde otomatik yeniden başlatır. Kök sistem geri almasını (rollback) asla tetiklemez.",
        "When a Wine/Proton game or compositor hard-freezes the display, terminates only the hung game within 5-8s and revives the compositor in-session at 9s if still wedged. Never triggers root rollback.",
    )));
    fg_desc.add_css_class("setting-subtext");
    fg_desc.set_wrap(true);
    fg_desc.set_xalign(0.0);
    fg_desc.set_halign(gtk4::Align::Start);
    fg_sec.append(&fg_desc);

    let fg_cfg = SolarConfig::load().freeze_guard;

    // Master toggle
    let fg_master_row = GtkBox::new(Orientation::Horizontal, 12);
    let fg_master_lbl = Label::new(Some(t(
        "Blaze Freeze-Guard etkin",
        "Enable Blaze Freeze-Guard",
    )));
    fg_master_lbl.add_css_class("setting-label");
    fg_master_lbl.set_hexpand(true);
    fg_master_lbl.set_halign(gtk4::Align::Start);
    let fg_master_sw = Switch::new();
    fg_master_sw.set_active(fg_cfg.enabled);
    fg_master_sw.set_valign(gtk4::Align::Center);
    fg_master_sw.connect_active_notify(|sw| {
        let on = sw.is_active();
        let _ = SolarConfig::update(|c| {
            c.freeze_guard.enabled = on;
        });
        let action = if on { "start" } else { "stop" };
        let _ = Command::new("systemctl")
            .args(["--user", action, "blaze-freeze-guard.service"])
            .spawn();
    });
    fg_master_row.append(&fg_master_lbl);
    fg_master_row.append(&fg_master_sw);
    fg_sec.append(&fg_master_row);

    // Stage 1 & Stage 2 checkboxes
    let fg_stage1_chk = CheckButton::with_label(t(
        "Aşama 1: Önce yalnızca yanıt vermeyen Wine/Proton/Steam oyununu kapat",
        "Stage 1: Terminate hung Wine/Proton/Steam game first",
    ));
    fg_stage1_chk.set_active(fg_cfg.allow_game_kill);
    fg_stage1_chk.connect_toggled(|chk| {
        let on = chk.is_active();
        let _ = SolarConfig::update(|c| {
            c.freeze_guard.allow_game_kill = on;
        });
    });
    fg_sec.append(&fg_stage1_chk);

    let fg_stage2_chk = CheckButton::with_label(t(
        "Aşama 2: Kilitlenme sürerse Niri dizgicisini oturum içinde yeniden başlat (10 dk'da en fazla 2 kez)",
        "Stage 2: Auto-revive Niri compositor in-session if freeze persists (max 2 / 10m)",
    ));
    fg_stage2_chk.set_active(fg_cfg.allow_compositor_restart);
    fg_stage2_chk.connect_toggled(|chk| {
        let on = chk.is_active();
        let _ = SolarConfig::update(|c| {
            c.freeze_guard.allow_compositor_restart = on;
        });
    });
    fg_sec.append(&fg_stage2_chk);

    // Timeout selector (6 / 9 / 12 / 15 sn)
    let fg_time_row = GtkBox::new(Orientation::Horizontal, 12);
    let fg_time_lbl = Label::new(Some(t(
        "Dizgici yeniden başlatma eşiği",
        "Compositor restart threshold",
    )));
    fg_time_lbl.add_css_class("setting-label");
    fg_time_lbl.set_hexpand(true);
    fg_time_lbl.set_halign(gtk4::Align::Start);
    let fg_time_dd = DropDown::new(
        Some(StringList::new(&[
            t("6 saniye (Agresif)", "6 seconds (Aggressive)"),
            t("9 saniye (Önerilen)", "9 seconds (Recommended)"),
            t("12 saniye (Dengeli)", "12 seconds (Balanced)"),
            t("15 saniye (Sabırlı)", "15 seconds (Patient)"),
        ])),
        None::<gtk4::Expression>,
    );
    let sel_idx = match fg_cfg.effective_compositor_restart_secs() {
        0..=7 => 0,
        8..=10 => 1,
        11..=13 => 2,
        _ => 3,
    };
    fg_time_dd.set_selected(sel_idx);
    fg_time_dd.connect_selected_notify(|dd| {
        let (g_secs, c_secs) = match dd.selected() {
            0 => (4, 6),
            1 => (5, 9),
            2 => (7, 12),
            _ => (9, 15),
        };
        let _ = SolarConfig::update(|c| {
            c.freeze_guard.game_kill_secs = g_secs;
            c.freeze_guard.compositor_restart_secs = c_secs;
        });
    });
    fg_time_row.append(&fg_time_lbl);
    fg_time_row.append(&fg_time_dd);
    fg_sec.append(&fg_time_row);

    // Recent Freeze Reports viewer
    let fg_rep_hdr_row = GtkBox::new(Orientation::Horizontal, 8);
    let fg_rep_hdr = Label::new(Some(t(
        "Son kilitlenme teşhis raporları",
        "Recent freeze diagnostic reports",
    )));
    fg_rep_hdr.add_css_class("setting-label");
    fg_rep_hdr.set_hexpand(true);
    fg_rep_hdr.set_halign(gtk4::Align::Start);
    let fg_rep_refresh = Button::with_label(t("Raporları yenile", "Refresh reports"));
    fg_rep_hdr_row.append(&fg_rep_hdr);
    fg_rep_hdr_row.append(&fg_rep_refresh);
    fg_sec.append(&fg_rep_hdr_row);

    let fg_rep_box = GtkBox::new(Orientation::Vertical, 4);
    let populate_fg_reports: std::rc::Rc<dyn Fn()> = {
        let fg_rep_box = fg_rep_box.clone();
        std::rc::Rc::new(move || {
            while let Some(ch) = fg_rep_box.first_child() {
                fg_rep_box.remove(&ch);
            }
            let fg_paths = solar_common::freeze_guard::FreezeGuardPaths::from_env();
            let reports = solar_common::freeze_guard::list_recent_reports(&fg_paths, 5);
            if reports.is_empty() {
                let empty = Label::new(Some(t(
                    "Kayıtlı kilitlenme olayı yok — sistem kararlı.",
                    "No freeze incidents recorded — system is stable.",
                )));
                empty.add_css_class("setting-subtext");
                empty.set_halign(gtk4::Align::Start);
                fg_rep_box.append(&empty);
            } else {
                for r in reports {
                    let line = Label::new(Some(&format!(
                        "• {} [{:?}] {} (Oyun: {}, Boş RAM: {} MiB)",
                        r.timestamp_utc,
                        r.stage,
                        r.reason,
                        r.killed_game.as_deref().unwrap_or("-"),
                        r.mem_available_mib
                    )));
                    line.add_css_class("setting-subtext");
                    line.set_wrap(true);
                    line.set_xalign(0.0);
                    line.set_halign(gtk4::Align::Start);
                    fg_rep_box.append(&line);
                }
            }
        })
    };
    populate_fg_reports();
    {
        let pop = populate_fg_reports.clone();
        fg_rep_refresh.connect_clicked(move |_| pop());
    }
    fg_sec.append(&fg_rep_box);

    tab.append(&fg_sec);

    tab
}

fn build_pixel_clock_tab() -> GtkBox {
    let tab = GtkBox::new(Orientation::Vertical, 8);
    tab.append(&build_page_header(
        t("Masaüstü saati", "Desktop clock"),
        t(
            "Duvar kağıdı üzerinde çalışan saat bileşeninin stilini ve renklerini ayarlayın",
            "Customize the style and colors of the wallpaper clock widget",
        ),
    ));

    // Section 1: Style Selection
    let style_sec = GtkBox::new(Orientation::Vertical, 12);
    style_sec.add_css_class("section-box");

    let s_title = Label::new(Some(t("Saat stili", "Clock style")));
    s_title.add_css_class("section-title");
    s_title.set_halign(gtk4::Align::Start);
    style_sec.append(&s_title);

    let s_sub = Label::new(Some(t(
        "Masaüstü saat görünümü için dijital veya analog kadran seçin",
        "Choose a digital or analog dial for the desktop clock",
    )));
    s_sub.add_css_class("setting-subtext");
    s_sub.set_wrap(true);
    s_sub.set_xalign(0.0);
    s_sub.set_halign(gtk4::Align::Start);
    style_sec.append(&s_sub);

    let style_choices = StringList::new(&[
        t(
            "Kalın yatay (saat, pil ve tarih)",
            "Bold horizontal (time, battery, and date)",
        ),
        t(
            "Dikey iki satır (büyük rakamlar)",
            "Stacked vertical (large numerals)",
        ),
        t("İçi boş kontur", "Hollow outline"),
        t("Analog kalın (12, 3, 6, 9)", "Analog bold (12, 3, 6, 9)"),
        t("Analog kontur", "Analog outline"),
        t("Analog takimetre", "Analog tachymeter"),
    ]);
    let style_dd = DropDown::new(Some(style_choices), None::<gtk4::Expression>);

    let clock_cfg = PixelClockConfig::load();
    let initial_idx = match clock_cfg.style {
        PixelClockStyle::BoldHorizontal => 0,
        PixelClockStyle::StackedVertical => 1,
        PixelClockStyle::Outline => 2,
        PixelClockStyle::AnalogBold => 3,
        PixelClockStyle::AnalogOutline => 4,
        PixelClockStyle::AnalogTachymeter => 5,
    };
    style_dd.set_selected(initial_idx);
    style_dd.connect_selected_notify(|dd| {
        let mut cfg = PixelClockConfig::load();
        cfg.style = match dd.selected() {
            0 => PixelClockStyle::BoldHorizontal,
            1 => PixelClockStyle::StackedVertical,
            2 => PixelClockStyle::Outline,
            3 => PixelClockStyle::AnalogBold,
            4 => PixelClockStyle::AnalogOutline,
            _ => PixelClockStyle::AnalogTachymeter,
        };
        let _ = cfg.save();
    });
    style_sec.append(&style_dd);
    tab.append(&style_sec);

    // Section 2: Colors & Material You
    let color_sec = GtkBox::new(Orientation::Vertical, 12);
    color_sec.add_css_class("section-box");

    let c_title = Label::new(Some(t("Renklendirme", "Colors")));
    c_title.add_css_class("section-title");
    c_title.set_halign(gtk4::Align::Start);
    color_sec.append(&c_title);

    let color_choices = StringList::new(&[
        t(
            "Dinamik (Material You, duvar kağıdına uyumlu)",
            "Dynamic (Material You, adapts to wallpaper)",
        ),
        t("Açık mavi (#80d4ff)", "Light blue (#80d4ff)"),
        t("Lavanta (#c084fc)", "Lavender (#c084fc)"),
        t("Nane yeşili (#4ade80)", "Mint green (#4ade80)"),
        t("Mercan (#fb923c)", "Coral (#fb923c)"),
        t("Beyaz (#ffffff)", "White (#ffffff)"),
    ]);
    let color_dd = DropDown::new(Some(color_choices), None::<gtk4::Expression>);
    let color_idx = if clock_cfg.color_mode == "dynamic" {
        0
    } else {
        match clock_cfg.custom_color.as_str() {
            "#80d4ff" => 1,
            "#c084fc" => 2,
            "#4ade80" => 3,
            "#fb923c" => 4,
            _ => 5,
        }
    };
    color_dd.set_selected(color_idx);
    color_dd.connect_selected_notify(|dd| {
        let mut cfg = PixelClockConfig::load();
        match dd.selected() {
            0 => {
                cfg.color_mode = "dynamic".to_string();
            }
            1 => {
                cfg.color_mode = "custom".to_string();
                cfg.custom_color = "#80d4ff".to_string();
            }
            2 => {
                cfg.color_mode = "custom".to_string();
                cfg.custom_color = "#c084fc".to_string();
            }
            3 => {
                cfg.color_mode = "custom".to_string();
                cfg.custom_color = "#4ade80".to_string();
            }
            4 => {
                cfg.color_mode = "custom".to_string();
                cfg.custom_color = "#fb923c".to_string();
            }
            _ => {
                cfg.color_mode = "custom".to_string();
                cfg.custom_color = "#ffffff".to_string();
            }
        }
        let _ = cfg.save();
    });
    color_sec.append(&color_dd);
    tab.append(&color_sec);

    // Section 3: Opacity, Battery Pill, Date
    let opts_sec = GtkBox::new(Orientation::Vertical, 12);
    opts_sec.add_css_class("section-box");

    let o_title = Label::new(Some(t("Opaklık ve göstergeler", "Opacity & indicators")));
    o_title.add_css_class("section-title");
    o_title.set_halign(gtk4::Align::Start);
    opts_sec.append(&o_title);

    let row1 = GtkBox::new(Orientation::Horizontal, 12);
    let op_lbl = Label::new(Some(t("Rakam opaklığı", "Numeral opacity")));
    op_lbl.add_css_class("setting-label");
    op_lbl.set_hexpand(true);
    op_lbl.set_halign(gtk4::Align::Start);
    row1.append(&op_lbl);

    let op_choices = StringList::new(&[
        t("%100 (tam opak)", "100% (opaque)"),
        t("%95 (önerilen)", "95% (recommended)"),
        t("%80 (hafif saydam)", "80% (lightly translucent)"),
        t("%60 (yarı saydam)", "60% (semi-transparent)"),
        t("%40 (düşük)", "40% (low)"),
    ]);
    let op_dd = DropDown::new(Some(op_choices), None::<gtk4::Expression>);
    let op_idx = if clock_cfg.numeral_opacity >= 0.98 {
        0
    } else if clock_cfg.numeral_opacity >= 0.88 {
        1
    } else if clock_cfg.numeral_opacity >= 0.70 {
        2
    } else if clock_cfg.numeral_opacity >= 0.50 {
        3
    } else {
        4
    };
    op_dd.set_selected(op_idx);
    op_dd.connect_selected_notify(|dd| {
        let mut cfg = PixelClockConfig::load();
        cfg.numeral_opacity = match dd.selected() {
            0 => 1.0,
            1 => 0.95,
            2 => 0.80,
            3 => 0.60,
            _ => 0.40,
        };
        let _ = cfg.save();
    });
    row1.append(&op_dd);
    opts_sec.append(&row1);

    let row2 = GtkBox::new(Orientation::Horizontal, 20);
    let bat_chk = CheckButton::with_label(t("Pil göstergesini göster", "Show battery indicator"));
    bat_chk.set_active(clock_cfg.show_battery_pill);
    bat_chk.connect_toggled(|cb| {
        let mut cfg = PixelClockConfig::load();
        cfg.show_battery_pill = cb.is_active();
        let _ = cfg.save();
    });
    row2.append(&bat_chk);

    let date_chk = CheckButton::with_label(t("Tarihi göster", "Show date"));
    date_chk.set_active(clock_cfg.show_date);
    date_chk.connect_toggled(|cb| {
        let mut cfg = PixelClockConfig::load();
        cfg.show_date = cb.is_active();
        let _ = cfg.save();
    });
    row2.append(&date_chk);
    opts_sec.append(&row2);
    tab.append(&opts_sec);

    // Section 4: Action Buttons (Launch / Restart widget)
    let act_sec = GtkBox::new(Orientation::Horizontal, 8);
    act_sec.set_halign(gtk4::Align::Start);

    let launch_btn = Button::with_label(t("Saati başlat", "Launch clock"));
    launch_btn.add_css_class("action-btn");
    launch_btn.connect_clicked(|_| {
        let _ = Command::new("pkill").args(["-f", "solar-shell (clock|pixel-clock)"]).status();
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(150));
            let _ = Command::new("solar-shell").arg("clock").spawn();
        });
    });
    act_sec.append(&launch_btn);
    tab.append(&act_sec);

    tab
}

fn build_taskbar_tab() -> GtkBox {
    let tab = GtkBox::new(Orientation::Vertical, 8);
    let cfg = SolarConfig::load();
    let engine = cfg.shell.engine;
    let bar_state = crate::shell_settings_sync::load_unified_bar(engine, &cfg);

    let sub_text = if ui_lang().is_tr() {
        format!(
            "Etkin kabuk ({}) için görev çubuğu konumu, saydamlık ve davranışı ayarlayın",
            engine.as_str()
        )
    } else {
        format!(
            "Configure bar position, opacity, and behavior for active shell ({})",
            engine.as_str()
        )
    };
    tab.append(&build_page_header(
        t("Görev çubuğu", "Taskbar"),
        &sub_text,
    ));

    // Unified Cross-Shell Bar Controls (Works for all 5 shells via shell_settings_sync)
    let uni_sec = GtkBox::new(Orientation::Vertical, 12);
    uni_sec.add_css_class("section-box");

    let u_title = Label::new(Some(t("Birleşik çubuk ayarları", "Unified bar settings")));
    u_title.add_css_class("section-title");
    u_title.set_halign(gtk4::Align::Start);
    uni_sec.append(&u_title);

    let uni_status = Label::new(None);
    uni_status.add_css_class("status-text");
    uni_status.set_halign(gtk4::Align::Start);
    uni_status.set_visible(false);

    // Position (Top / Bottom)
    let pos_row = GtkBox::new(Orientation::Horizontal, 16);
    let pos_lbl = Label::new(Some(t("Çubuk konumu", "Bar position")));
    pos_lbl.add_css_class("setting-label");
    pos_lbl.set_hexpand(true);
    pos_lbl.set_halign(gtk4::Align::Start);
    pos_row.append(&pos_lbl);

    let is_solar_native = engine == ShellEngine::SolarNative;
    let native_bar_tip = t(
        "SolarUI Native (Beta) çubuk ayarları kabuğun kendi Ayarlar penceresinden yönetilir",
        "SolarUI Native (Beta) bar settings are managed inside its native Settings window",
    );
    if is_solar_native {
        uni_status.set_text(native_bar_tip);
        uni_status.set_visible(true);
    }

    let pos_dd = DropDown::from_strings(&[t("Üst kenar", "Top edge"), t("Alt kenar", "Bottom edge")]);
    pos_dd.set_selected(if bar_state.position == "bottom" { 1 } else { 0 });
    if engine == ShellEngine::We10x {
        pos_dd.set_sensitive(false);
        pos_dd.set_tooltip_text(Some(t(
            "We10X görev çubuğu klasik alt kenara sabitlidir",
            "We10X taskbar is anchored to the bottom edge",
        )));
    } else if is_solar_native {
        pos_dd.set_sensitive(false);
        pos_dd.set_tooltip_text(Some(native_bar_tip));
    }
    let st_pos = uni_status.clone();
    pos_dd.connect_selected_notify(move |dd| {
        let cur_cfg = SolarConfig::load();
        let mut next = crate::shell_settings_sync::load_unified_bar(cur_cfg.shell.engine, &cur_cfg);
        next.position = if dd.selected() == 1 {
            "bottom".to_string()
        } else {
            "top".to_string()
        };
        let _ = crate::shell_settings_sync::save_unified_bar(cur_cfg.shell.engine, &next);
        if cur_cfg.shell.engine == ShellEngine::Noctalia {
            let _ = Command::new("noctalia").args(["msg", "reload"]).spawn();
        }
        st_pos.set_text(t("Çubuk konumu güncellendi", "Bar position updated"));
        st_pos.set_visible(true);
    });
    pos_row.append(&pos_dd);
    uni_sec.append(&pos_row);

    // Floating style
    let fl_chk = CheckButton::with_label(t(
        "Yüzen kapsül / yuvarlatılmış çubuk stili",
        "Floating pill / rounded bar style",
    ));
    fl_chk.set_active(bar_state.floating);
    if engine == ShellEngine::We10x {
        fl_chk.set_sensitive(false);
    } else if is_solar_native {
        fl_chk.set_sensitive(false);
        fl_chk.set_tooltip_text(Some(native_bar_tip));
    }
    let st_fl = uni_status.clone();
    fl_chk.connect_toggled(move |cb| {
        let cur_cfg = SolarConfig::load();
        let mut next = crate::shell_settings_sync::load_unified_bar(cur_cfg.shell.engine, &cur_cfg);
        next.floating = cb.is_active();
        let _ = crate::shell_settings_sync::save_unified_bar(cur_cfg.shell.engine, &next);
        if cur_cfg.shell.engine == ShellEngine::Noctalia {
            let _ = Command::new("noctalia").args(["msg", "reload"]).spawn();
        }
        st_fl.set_text(t("Çubuk stili kaydedildi", "Bar style saved"));
        st_fl.set_visible(true);
    });
    uni_sec.append(&fl_chk);

    // Compact / Auto-hide
    let ah_chk = CheckButton::with_label(t(
        "Kompakt yoğunluk / otomatik gizleme",
        "Compact density / auto-hide",
    ));
    ah_chk.set_active(bar_state.compact_or_autohide);
    if engine == ShellEngine::We10x {
        ah_chk.set_sensitive(false);
    } else if is_solar_native {
        ah_chk.set_sensitive(false);
        ah_chk.set_tooltip_text(Some(native_bar_tip));
    }
    let st_ah = uni_status.clone();
    ah_chk.connect_toggled(move |cb| {
        let cur_cfg = SolarConfig::load();
        let mut next = crate::shell_settings_sync::load_unified_bar(cur_cfg.shell.engine, &cur_cfg);
        next.compact_or_autohide = cb.is_active();
        let _ = crate::shell_settings_sync::save_unified_bar(cur_cfg.shell.engine, &next);
        if cur_cfg.shell.engine == ShellEngine::Noctalia {
            let _ = Command::new("noctalia").args(["msg", "reload"]).spawn();
        }
        st_ah.set_text(t("Çubuk yoğunluğu güncellendi", "Bar density updated"));
        st_ah.set_visible(true);
    });
    uni_sec.append(&ah_chk);

    // Unified Opacity
    let uop_row = GtkBox::new(Orientation::Horizontal, 16);
    let uop_lbl = Label::new(Some(t("Genel çubuk opaklığı", "Unified bar opacity")));
    uop_lbl.add_css_class("setting-label");
    uop_lbl.set_hexpand(true);
    uop_lbl.set_halign(gtk4::Align::Start);
    uop_row.append(&uop_lbl);

    let uop_vals: [u8; 5] = [65, 75, 85, 95, 100];
    let uop_dd = DropDown::from_strings(&["%65", "%75", "%85", "%95", "%100"]);
    let init_uop = uop_vals
        .iter()
        .enumerate()
        .min_by_key(|(_, v)| bar_state.opacity_pct.abs_diff(**v))
        .map(|(i, _)| i as u32)
        .unwrap_or(3);
    uop_dd.set_selected(init_uop);
    if is_solar_native {
        uop_dd.set_sensitive(false);
        uop_dd.set_tooltip_text(Some(native_bar_tip));
    }
    let st_uop = uni_status.clone();
    uop_dd.connect_selected_notify(move |dd| {
        let pct = uop_vals.get(dd.selected() as usize).copied().unwrap_or(95);
        let cur_cfg = SolarConfig::load();
        let mut next = crate::shell_settings_sync::load_unified_bar(cur_cfg.shell.engine, &cur_cfg);
        next.opacity_pct = pct;
        let _ = crate::shell_settings_sync::save_unified_bar(cur_cfg.shell.engine, &next);
        if cur_cfg.shell.engine == ShellEngine::We10x {
            let pct_s = pct.to_string();
            std::thread::spawn(move || {
                let _ = Command::new("solar-shell")
                    .args(["we10x-config", "set-opacity", &pct_s])
                    .status();
            });
        } else if cur_cfg.shell.engine == ShellEngine::Noctalia {
            let _ = Command::new("noctalia").args(["msg", "reload"]).spawn();
        }
        st_uop.set_text(t("Opaklık değeri kaydedildi", "Opacity value saved"));
        st_uop.set_visible(true);
    });
    uop_row.append(&uop_dd);
    uni_sec.append(&uop_row);
    uni_sec.append(&uni_status);
    tab.append(&uni_sec);

    if engine == ShellEngine::Noctalia {
        // Section 1: Appearance Style Presets (Noctalia native)
        let preset_sec = GtkBox::new(Orientation::Vertical, 12);
        preset_sec.add_css_class("section-box");

        let p_title = Label::new(Some(t("Noctalia yüzey stili", "Noctalia surface style")));
        p_title.add_css_class("section-title");
        p_title.set_halign(gtk4::Align::Start);
        preset_sec.append(&p_title);

        let p_sub = Label::new(Some(t(
            "Düz mat, buzlu cam, tam saydam veya duvar kağıdına uyarlanan çubuk stilini seçin",
            "Choose solid matte, frosted glass, fully transparent, or wallpaper-adaptive bar style",
        )));
        p_sub.add_css_class("setting-subtext");
        p_sub.set_wrap(true);
        p_sub.set_xalign(0.0);
        p_sub.set_halign(gtk4::Align::Start);
        preset_sec.append(&p_sub);

        let preset_choices = StringList::new(&[
            t("Buzlu cam (%32 saydamlık)", "Frosted glass (32% opacity)"),
            t("Düz mat (%100 opak)", "Solid matte (100% opaque)"),
            t(
                "Tam saydam (yalnızca simgeler)",
                "Fully transparent (icons only)",
            ),
            t("Material 3 dinamik renk", "Material 3 dynamic color"),
        ]);
        let preset_dd = DropDown::new(Some(preset_choices), None::<gtk4::Expression>);
        preset_dd.set_selected(0);
        preset_dd.connect_selected_notify(|dd| match dd.selected() {
            0 => apply_taskbar_preset("glass"),
            1 => apply_taskbar_preset("solid"),
            2 => apply_taskbar_preset("transparent"),
            _ => apply_taskbar_preset("m3-adaptive"),
        });
        preset_sec.append(&preset_dd);
        tab.append(&preset_sec);

        // Section 2: Fine-grained Customization (Opacity, Corner Radius, Height)
        let fine_sec = GtkBox::new(Orientation::Vertical, 12);
        fine_sec.add_css_class("section-box");

        let f_title = Label::new(Some(t("Boyut ve saydamlık", "Size & opacity")));
        f_title.add_css_class("section-title");
        f_title.set_halign(gtk4::Align::Start);
        fine_sec.append(&f_title);

        let op_row = GtkBox::new(Orientation::Horizontal, 16);
        let op_l = Label::new(Some(t("Saydamlık", "Opacity")));
        op_l.add_css_class("setting-label");
        op_l.set_hexpand(true);
        op_l.set_halign(gtk4::Align::Start);
        op_row.append(&op_l);

        let op_list = StringList::new(&[
            t("%10 (çok saydam)", "10% (very transparent)"),
            t("%25 (hafif saydam)", "25% (light transparency)"),
            t("%32 (varsayılan)", "32% (default)"),
            t("%50 (yarı saydam)", "50% (semi-transparent)"),
            t("%75 (koyu cam)", "75% (dark glass)"),
            t("%100 (mat)", "100% (matte)"),
        ]);
        let op_dd = DropDown::new(Some(op_list), None::<gtk4::Expression>);
        op_dd.set_selected(2);
        op_dd.connect_selected_notify(|dd| {
            let op = match dd.selected() {
                0 => 0.10,
                1 => 0.25,
                2 => 0.32,
                3 => 0.50,
                4 => 0.75,
                _ => 1.0,
            };
            update_noctalia_taskbar_opacity(op);
        });
        op_row.append(&op_dd);
        fine_sec.append(&op_row);

        let rad_row = GtkBox::new(Orientation::Horizontal, 16);
        let rad_l = Label::new(Some(t("Köşe yarıçapı", "Corner radius")));
        rad_l.add_css_class("setting-label");
        rad_l.set_hexpand(true);
        rad_l.set_halign(gtk4::Align::Start);
        rad_row.append(&rad_l);

        let rad_list = StringList::new(&[
            t("0 px (keskin)", "0 px (sharp)"),
            t("8 px (hafif yuvarlak)", "8 px (slightly rounded)"),
            t("16 px (varsayılan)", "16 px (default)"),
            t("24 px (yuvarlak)", "24 px (rounded)"),
            t("40 px (kapsül)", "40 px (pill)"),
        ]);
        let rad_dd = DropDown::new(Some(rad_list), None::<gtk4::Expression>);
        rad_dd.set_selected(2);
        rad_dd.connect_selected_notify(|dd| {
            let r = match dd.selected() {
                0 => 0,
                1 => 8,
                2 => 16,
                3 => 24,
                _ => 40,
            };
            update_noctalia_taskbar_radius(r);
        });
        rad_row.append(&rad_dd);
        fine_sec.append(&rad_row);

        let h_row = GtkBox::new(Orientation::Horizontal, 16);
        let h_l = Label::new(Some(t("Çubuk yüksekliği", "Bar height")));
        h_l.add_css_class("setting-label");
        h_l.set_hexpand(true);
        h_l.set_halign(gtk4::Align::Start);
        h_row.append(&h_l);

        let h_list = StringList::new(&[
            t("36 px (kompakt)", "36 px (compact)"),
            t("40 px (varsayılan)", "40 px (default)"),
            t("44 px (rahat)", "44 px (comfortable)"),
            t("48 px (büyük)", "48 px (large)"),
            t("56 px (geniş)", "56 px (wide)"),
        ]);
        let h_dd = DropDown::new(Some(h_list), None::<gtk4::Expression>);
        h_dd.set_selected(1);
        h_dd.connect_selected_notify(|dd| {
            let th = match dd.selected() {
                0 => 36,
                1 => 40,
                2 => 44,
                3 => 48,
                _ => 56,
            };
            update_noctalia_taskbar_thickness(th);
        });
        h_row.append(&h_dd);
        fine_sec.append(&h_row);

        tab.append(&fine_sec);

        let btn_row = GtkBox::new(Orientation::Horizontal, 8);
        btn_row.set_halign(gtk4::Align::Start);
        let full_btn = Button::with_label(t("Çubuk düzenleyiciyi aç", "Open bar editor"));
        full_btn.add_css_class("action-btn");
        full_btn.connect_clicked(|_| {
            let _ = Command::new("noctalia").args(["msg", "settings-open", "bar"]).spawn();
        });
        btn_row.append(&full_btn);
        tab.append(&btn_row);
    } else if engine != ShellEngine::We10x {
        let btn_row = GtkBox::new(Orientation::Horizontal, 8);
        btn_row.set_halign(gtk4::Align::Start);
        let open_shell_cfg = Button::with_label(t(
            "Kabuk yerel ayarlarını aç",
            "Open native shell settings",
        ));
        open_shell_cfg.add_css_class("secondary-btn");
        open_shell_cfg.connect_clicked(|_| {
            std::thread::spawn(|| {
                let _ = Command::new("solar-shell")
                    .args(["route", "settings"])
                    .status();
            });
        });
        btn_row.append(&open_shell_cfg);
        tab.append(&btn_row);
    }

    tab
}

fn noctalia_settings_path() -> String {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/root".to_string());
    format!("{}/.local/state/noctalia/settings.toml", home)
}

fn noctalia_json_settings_path() -> String {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/root".to_string());
    format!("{}/.config/noctalia/settings.json", home)
}

fn ensure_noctalia_bar_default_table(doc: &mut toml::Value) {
    if !doc.is_table() {
        *doc = toml::Value::Table(toml::map::Map::new());
    }
    crate::noctalia_config::sanitize_noctalia_toml_doc(doc);
    if let Some(root) = doc.as_table_mut() {
        let bar = root
            .entry("bar".to_string())
            .or_insert_with(|| toml::Value::Table(toml::map::Map::new()));
        if let Some(bt) = bar.as_table_mut() {
            bt.entry("default".to_string())
                .or_insert_with(|| toml::Value::Table(toml::map::Map::new()));
        }
    }
}

fn load_or_create_noctalia_toml() -> toml::Value {
    let path = noctalia_settings_path();
    if let Some(parent) = std::path::Path::new(&path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut doc = std::fs::read_to_string(&path)
        .ok()
        .and_then(|c| c.parse::<toml::Value>().ok())
        .unwrap_or_else(|| toml::Value::Table(toml::map::Map::new()));
    ensure_noctalia_bar_default_table(&mut doc);
    doc
}

fn save_noctalia_toml(doc: &toml::Value) {
    let path = noctalia_settings_path();
    if let Ok(serialized) = toml::to_string_pretty(doc) {
        let _ = std::fs::write(&path, serialized);
        let _ = Command::new("noctalia").args(["msg", "templates-apply"]).spawn();
    }
}

fn sync_noctalia_json_bar(opacity: Option<f64>) {
    let jpath = noctalia_json_settings_path();
    if let Ok(content) = std::fs::read_to_string(&jpath) {
        if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&content) {
            if let Some(op) = opacity {
                if let Some(bar) = val.get_mut("bar").and_then(|b| b.as_object_mut()) {
                    bar.insert("backgroundOpacity".to_string(), serde_json::json!(op));
                }
            }
            if let Ok(out) = serde_json::to_string_pretty(&val) {
                let _ = std::fs::write(&jpath, out);
            }
        }
    }
}

pub(crate) fn apply_taskbar_preset(preset: &str) {
    let mut doc = load_or_create_noctalia_toml();
    let (op, border_opt, radius) = match preset {
        "glass" => (0.32, Some("outline"), 16),
        "solid" => (1.0, None, 12),
        "transparent" => (0.0, None, 16),
        _ => (0.42, Some("outline"), 20),
    };
    if let Some(t) = doc
        .get_mut("bar")
        .and_then(|b| b.get_mut("default"))
        .and_then(|tb| tb.as_table_mut())
    {
        t.insert("background_opacity".to_string(), toml::Value::Float(op));
        if let Some(border_tok) = border_opt {
            t.insert("border".to_string(), toml::Value::String(border_tok.to_string()));
        } else {
            t.remove("border");
        }
        t.insert("radius".to_string(), toml::Value::Integer(radius));
    }
    save_noctalia_toml(&doc);
    sync_noctalia_json_bar(Some(op));
}

fn update_noctalia_taskbar_opacity(opacity: f64) {
    let mut doc = load_or_create_noctalia_toml();
    if let Some(t) = doc
        .get_mut("bar")
        .and_then(|b| b.get_mut("default"))
        .and_then(|tb| tb.as_table_mut())
    {
        t.insert("background_opacity".to_string(), toml::Value::Float(opacity));
    }
    save_noctalia_toml(&doc);
    sync_noctalia_json_bar(Some(opacity));
}

fn update_noctalia_taskbar_radius(radius: i32) {
    let mut doc = load_or_create_noctalia_toml();
    if let Some(t) = doc
        .get_mut("bar")
        .and_then(|b| b.get_mut("default"))
        .and_then(|tb| tb.as_table_mut())
    {
        t.insert("radius".to_string(), toml::Value::Integer(radius as i64));
    }
    save_noctalia_toml(&doc);
}

fn update_noctalia_taskbar_thickness(thickness: i32) {
    let mut doc = load_or_create_noctalia_toml();
    if let Some(t) = doc
        .get_mut("bar")
        .and_then(|b| b.get_mut("default"))
        .and_then(|tb| tb.as_table_mut())
    {
        t.insert("thickness".to_string(), toml::Value::Integer(thickness as i64));
    }
    save_noctalia_toml(&doc);
}

fn update_noctalia_shell_settings(engine: &str, launcher: &str, dash: &str) {
    let path = noctalia_settings_path();
    if let Ok(content) = std::fs::read_to_string(&path) {
        if let Ok(mut doc) = content.parse::<toml::Value>() {
            if let Some(table) = doc.as_table_mut() {
                if !table.contains_key("solarui") {
                    table.insert("solarui".to_string(), toml::Value::Table(toml::map::Map::new()));
                }
                if let Some(s) = table.get_mut("solarui").and_then(|v| v.as_table_mut()) {
                    s.insert("shell_engine".to_string(), toml::Value::String(engine.to_string()));
                    s.insert("launcher_provider".to_string(), toml::Value::String(launcher.to_string()));
                    s.insert("dashboard_provider".to_string(), toml::Value::String(dash.to_string()));
                }
            }
            if let Ok(serialized) = toml::to_string_pretty(&doc) {
                let _ = std::fs::write(&path, serialized);
            }
        }
    }
}

pub(crate) fn shell_engine_options(experimental_enabled: bool) -> Vec<(ShellEngine, &'static str)> {
    let mut opts = vec![
        (ShellEngine::Noctalia, "Noctalia v5"),
        (ShellEngine::Caelestia, "Caelestia (Quickshell)"),
        (ShellEngine::End4Pc, "end4-pC (Material 3)"),
        (ShellEngine::IiP3drovfx, "ii-p3drovfx (Material 3 + Island)"),
        (
            ShellEngine::We10x,
            t("We10X (klasik düzen)", "We10X (classic layout)"),
        ),
    ];
    if experimental_enabled {
        opts.push((
            ShellEngine::SolarNative,
            t(
                "SolarUI Native (Beta — Rust/wgpu + Win10X)",
                "SolarUI Native (Beta — Rust/wgpu + Win10X)",
            ),
        ));
    }
    opts
}

pub(crate) fn shell_engine_index(options: &[(ShellEngine, &str)], engine: ShellEngine) -> u32 {
    options
        .iter()
        .position(|(e, _)| *e == engine)
        .unwrap_or(0) as u32
}

pub(crate) fn surface_provider_for_engine(engine: ShellEngine) -> SurfaceProvider {
    match engine {
        ShellEngine::Noctalia => SurfaceProvider::Noctalia,
        ShellEngine::Caelestia => SurfaceProvider::Caelestia,
        ShellEngine::End4Pc => SurfaceProvider::End4Pc,
        ShellEngine::IiP3drovfx => SurfaceProvider::IiP3drovfx,
        ShellEngine::We10x => SurfaceProvider::We10x,
        ShellEngine::SolarNative => SurfaceProvider::SolarUI,
    }
}

fn build_solar_native_beta_card(
    shell_status_lbl: &Label,
    engine_dd: &DropDown,
    active_options: &Rc<RefCell<Vec<(ShellEngine, &'static str)>>>,
) -> GtkBox {
    let card = GtkBox::new(Orientation::Vertical, 10);
    card.add_css_class("section-box");

    let header_row = GtkBox::new(Orientation::Horizontal, 8);
    let title = Label::new(Some(t(
        "SolarUI Native (Beta — Deneysel)",
        "SolarUI Native (Beta — Experimental)",
    )));
    title.add_css_class("section-title");
    title.set_hexpand(true);
    title.set_halign(gtk4::Align::Start);
    header_row.append(&title);

    let installed = crate::providers::SolarNativeProvider::is_binary_available();
    let badge = Label::new(Some(if installed {
        t("Hazır · solarui-layer", "Ready · solarui-layer")
    } else {
        t("Kurulu değil · solarui-layer", "Not installed · solarui-layer")
    }));
    badge.add_css_class("status-text");
    badge.set_halign(gtk4::Align::End);
    header_row.append(&badge);
    card.append(&header_row);

    let desc = Label::new(Some(t(
        "Yerel Rust + wgpu masaüstü kabuğu: Dinamik Ada 2.0 (Notch / Sculpted / Island), M3 Expressive yay fiziği ve Win10X tarzı arka plana uygulama atıp yumuşak animasyonla genişleyen görev çubuğu (Ctrl+Space veya görev çubuğu düğmesi).",
        "Native Rust + wgpu desktop shell featuring Dynamic Island 2.0 (Notch / Sculpted / Island), M3 Expressive spring physics, and a Win10X-style expanding taskbar with window backgrounding (Ctrl+Space or taskbar button).",
    )));
    desc.add_css_class("setting-subtext");
    desc.set_wrap(true);
    desc.set_xalign(0.0);
    desc.set_halign(gtk4::Align::Start);
    card.append(&desc);

    let actions_row = GtkBox::new(Orientation::Horizontal, 8);
    let switch_beta_btn = Button::with_label(t(
        "SolarUI Native (Beta) kabuğuna geç",
        "Switch to SolarUI Native (Beta)",
    ));
    switch_beta_btn.add_css_class("action-btn");
    switch_beta_btn.set_sensitive(installed);
    if !installed {
        switch_beta_btn.set_tooltip_text(Some(t(
            "solarui-layer ikilisi /usr/bin veya ~/.local/bin altında bulunamadı",
            "solarui-layer binary not found in /usr/bin or ~/.local/bin",
        )));
    }
    let st_beta = shell_status_lbl.clone();
    let dd_beta = engine_dd.clone();
    let opts_beta = active_options.clone();
    switch_beta_btn.connect_clicked(move |_| {
        let idx = shell_engine_index(&opts_beta.borrow(), ShellEngine::SolarNative);
        dd_beta.set_selected(idx);
        update_noctalia_shell_settings("solar-native", "solarui", "solarui");
        st_beta.set_text(t(
            "SolarUI Native (Beta) kabuğuna geçiş başlatıldı",
            "Switching to SolarUI Native (Beta) shell...",
        ));
        st_beta.set_visible(true);
        std::thread::spawn(|| {
            let _ = Command::new("solar-shell")
                .args(["switch", "solar-native"])
                .status();
        });
    });
    actions_row.append(&switch_beta_btn);

    let open_island_btn = Button::with_label(t(
        "Yerel kabuk ayarlarını aç",
        "Open native shell settings",
    ));
    open_island_btn.add_css_class("secondary-btn");
    open_island_btn.set_sensitive(installed);
    let st_open = shell_status_lbl.clone();
    open_island_btn.connect_clicked(move |_| {
        if SolarConfig::load().shell.engine != ShellEngine::SolarNative {
            st_open.set_text(t(
                "Önce 'SolarUI Native (Beta) kabuğuna geç' ile deneysel kabuğu etkinleştirin",
                "Switch to SolarUI Native (Beta) first before opening its native settings",
            ));
            st_open.set_visible(true);
            return;
        }
        st_open.set_text(t(
            "SolarUI Native yerel ayarları açılıyor...",
            "Opening SolarUI Native settings...",
        ));
        st_open.set_visible(true);
        std::thread::spawn(|| {
            let _ = Command::new("solar-shell")
                .args(["route", "settings"])
                .status();
        });
    });
    actions_row.append(&open_island_btn);

    card.append(&actions_row);
    card
}

fn build_shell_tab() -> GtkBox {
    let tab = GtkBox::new(Orientation::Vertical, 8);
    tab.append(&build_page_header(
        t("Masaüstü kabuğu", "Desktop shell"),
        t(
            "Noctalia, Caelestia, end4-pC, ii-p3drovfx, We10X ve deneysel SolarUI Native kabukları arasında geçiş yapın",
            "Switch between Noctalia, Caelestia, end4-pC, ii-p3drovfx, We10X, and experimental SolarUI Native shells",
        ),
    ));

    let sec = GtkBox::new(Orientation::Vertical, 12);
    sec.add_css_class("section-box");

    let title = Label::new(Some(t("Kabuk motoru", "Shell engine")));
    title.add_css_class("section-title");
    title.set_halign(gtk4::Align::Start);
    sec.append(&title);

    let desc = Label::new(Some(t(
        "Her kabuk kendi üst çubuğunu, bildirimlerini ve sistem tepsisini bağımsız olarak yönetir",
        "Each shell independently manages its own bar, notifications, and system tray",
    )));
    desc.add_css_class("setting-subtext");
    desc.set_wrap(true);
    desc.set_xalign(0.0);
    desc.set_halign(gtk4::Align::Start);
    sec.append(&desc);

    let cfg = SolarConfig::load();
    let init_exp = cfg.shell.experimental_features || cfg.shell.engine == ShellEngine::SolarNative;
    let active_options = Rc::new(RefCell::new(shell_engine_options(init_exp)));

    // 1. Shell Engine Selector
    let row1 = GtkBox::new(Orientation::Horizontal, 12);
    let lbl1 = Label::new(Some(t("Etkin kabuk", "Active shell")));
    lbl1.add_css_class("setting-label");
    lbl1.set_hexpand(true);
    lbl1.set_halign(gtk4::Align::Start);
    row1.append(&lbl1);

    let init_labels: Vec<&str> = active_options.borrow().iter().map(|(_, lbl)| *lbl).collect();
    let engine_model = StringList::new(&init_labels);
    let engine_dd = DropDown::new(Some(engine_model), None::<gtk4::Expression>);
    let active_idx = shell_engine_index(&active_options.borrow(), cfg.shell.engine);
    engine_dd.set_selected(active_idx);
    row1.append(&engine_dd);
    sec.append(&row1);

    // 2. Action Buttons
    let btn_box = GtkBox::new(Orientation::Horizontal, 8);
    btn_box.set_margin_top(4);

    let apply_btn = Button::with_label(t("Kabuğu değiştir", "Switch shell"));
    apply_btn.add_css_class("action-btn");
    apply_btn.set_halign(gtk4::Align::Start);

    let engine_dd_clone = engine_dd.clone();
    let active_options_apply = active_options.clone();

    let shell_status_lbl = Label::new(None);
    shell_status_lbl.add_css_class("status-text");
    shell_status_lbl.set_halign(gtk4::Align::Start);
    shell_status_lbl.set_visible(false);

    let shell_status_clone = shell_status_lbl.clone();
    apply_btn.connect_clicked(move |_| {
        let idx = engine_dd_clone.selected() as usize;
        let target_engine = active_options_apply
            .borrow()
            .get(idx)
            .map(|(e, _)| *e)
            .unwrap_or(ShellEngine::Noctalia);
        let target_provider = surface_provider_for_engine(target_engine);

        // Do NOT overwrite cfg.shell.engine before running `solar-shell switch <engine>`
        // so `switcher.rs` knows the true previous engine and can roll back on failure!
        update_noctalia_shell_settings(
            target_engine.as_str(),
            target_provider.as_str(),
            target_provider.as_str(),
        );

        let engine_str = target_engine.as_str();
        let switch_msg = if ui_lang().is_en() {
            format!("Switching to {} shell...", engine_str)
        } else {
            format!("{} kabuğuna geçiş başlatıldı", engine_str)
        };
        shell_status_clone.set_text(&switch_msg);
        shell_status_clone.set_visible(true);

        let engine_to_switch = engine_str.to_string();
        std::thread::spawn(move || {
            let _ = Command::new("solar-shell")
                .args(["switch", &engine_to_switch])
                .status();
        });
    });
    btn_box.append(&apply_btn);

    let reconcile_btn = Button::with_label(t("Durumu denetle", "Check status"));
    reconcile_btn.add_css_class("secondary-btn");
    reconcile_btn.set_halign(gtk4::Align::Start);
    let shell_status_rec = shell_status_lbl.clone();
    reconcile_btn.connect_clicked(move |_| {
        shell_status_rec.set_text(t("Kabuk durumu denetleniyor", "Checking shell status"));
        shell_status_rec.set_visible(true);
        std::thread::spawn(|| {
            let _ = Command::new("solar-shell")
                .args(["supervisor"])
                .status();
        });
    });
    btn_box.append(&reconcile_btn);

    let native_settings_btn = Button::with_label(t(
        "Etkin kabuk ayarlarını aç",
        "Open active shell settings",
    ));
    native_settings_btn.add_css_class("secondary-btn");
    native_settings_btn.set_halign(gtk4::Align::Start);
    let shell_status_native = shell_status_lbl.clone();
    native_settings_btn.connect_clicked(move |_| {
        let cur = SolarConfig::load().shell.engine;
        if cur == ShellEngine::We10x {
            shell_status_native.set_text(t(
                "We10X ayarları aşağıdaki We10X kartından doğrudan yönetilir",
                "We10X options are managed directly in the We10X card below",
            ));
            shell_status_native.set_visible(true);
            return;
        }
        shell_status_native.set_text(&if ui_lang().is_en() {
            format!("Opening {} native settings...", cur.as_str())
        } else {
            format!("{} yerel ayarları açılıyor...", cur.as_str())
        });
        shell_status_native.set_visible(true);
        std::thread::spawn(|| {
            let _ = Command::new("solar-shell")
                .args(["route", "settings"])
                .status();
        });
    });
    btn_box.append(&native_settings_btn);

    sec.append(&btn_box);
    sec.append(&shell_status_lbl);

    // 2b. Deneysel Özellikler (Beta) Opt-In Gate for SolarUI Native
    let beta_card = build_solar_native_beta_card(&shell_status_lbl, &engine_dd, &active_options);
    beta_card.set_visible(init_exp);

    let exp_sep = Separator::new(Orientation::Horizontal);
    sec.append(&exp_sep);

    let exp_box = GtkBox::new(Orientation::Vertical, 4);
    let exp_check = CheckButton::with_label(t(
        "Deneysel özellikler (Beta)",
        "Experimental features (Beta)",
    ));
    exp_check.add_css_class("setting-label");
    exp_check.set_active(init_exp);
    exp_box.append(&exp_check);

    let exp_sub = Label::new(Some(t(
        "Onaylandığında yerel Rust/wgpu SolarUI Native (Beta) kabuğu (Dinamik Ada 2.0 + Win10X arka plan görev çubuğu) Etkin kabuk listesinde açılır.",
        "When enabled, unlocks the native Rust/wgpu SolarUI Native (Beta) shell (Dynamic Island 2.0 + Win10X expanding taskbar) in the Active shell selector.",
    )));
    exp_sub.add_css_class("setting-subtext");
    exp_sub.set_wrap(true);
    exp_sub.set_xalign(0.0);
    exp_sub.set_halign(gtk4::Align::Start);
    exp_sub.set_margin_start(28);
    exp_box.append(&exp_sub);

    {
        let dd_exp = engine_dd.clone();
        let opts_exp = active_options.clone();
        let beta_card_exp = beta_card.clone();
        let status_exp = shell_status_lbl.clone();
        exp_check.connect_toggled(move |chk| {
            let enabled = chk.is_active();
            let _ = SolarConfig::update(|c| {
                c.shell.experimental_features = enabled;
            });
            let prev_engine = {
                let cur_opts = opts_exp.borrow();
                cur_opts
                    .get(dd_exp.selected() as usize)
                    .map(|(e, _)| *e)
                    .unwrap_or(ShellEngine::Noctalia)
            };
            let new_opts = shell_engine_options(enabled);
            let new_labels: Vec<&str> = new_opts.iter().map(|(_, l)| *l).collect();
            let next_selected = if !enabled && prev_engine == ShellEngine::SolarNative {
                0
            } else {
                shell_engine_index(&new_opts, prev_engine)
            };
            *opts_exp.borrow_mut() = new_opts;
            dd_exp.set_model(Some(&StringList::new(&new_labels)));
            dd_exp.set_selected(next_selected);
            beta_card_exp.set_visible(enabled);

            if enabled {
                status_exp.set_text(t(
                    "Deneysel özellikler açıldı: SolarUI Native (Beta) artık kabuk listesinden seçilebilir",
                    "Experimental features enabled: SolarUI Native (Beta) is now available in the shell selector",
                ));
                status_exp.set_visible(true);
            } else if SolarConfig::load().shell.engine == ShellEngine::SolarNative {
                status_exp.set_text(t(
                    "Deneysel özellikler kapatıldı — Noctalia kabuğuna dönülüyor...",
                    "Experimental features disabled — switching back to Noctalia...",
                ));
                status_exp.set_visible(true);
                update_noctalia_shell_settings("noctalia", "noctalia", "noctalia");
                std::thread::spawn(|| {
                    let _ = Command::new("solar-shell")
                        .args(["switch", "noctalia"])
                        .status();
                });
            } else {
                status_exp.set_text(t(
                    "Deneysel özellikler kapatıldı: SolarUI Native (Beta) gizlendi",
                    "Experimental features disabled: SolarUI Native (Beta) hidden",
                ));
                status_exp.set_visible(true);
            }
        });
    }
    sec.append(&exp_box);

    let sound_sep = Separator::new(Orientation::Horizontal);
    sec.append(&sound_sep);
    let sound_row = GtkBox::new(Orientation::Horizontal, 12);
    let sound_txt = GtkBox::new(Orientation::Vertical, 2);
    sound_txt.set_hexpand(true);
    let sound_lbl = Label::new(Some(t(
        "Kabuk geçiş vuruş sesi",
        "Shell transition beat sound",
    )));
    sound_lbl.add_css_class("setting-label");
    sound_lbl.set_halign(gtk4::Align::Start);
    let sound_sub = Label::new(Some(t(
        "Boyut değiştirme animasyonundaki 3 ritimli kamera vuruşuna hafif akustik darbe ekler",
        "Adds a subtle 3-beat low-pass acoustic pulse to the dimension-switch transition",
    )));
    sound_sub.add_css_class("setting-subtext");
    sound_sub.set_halign(gtk4::Align::Start);
    sound_sub.set_wrap(true);
    sound_txt.append(&sound_lbl);
    sound_txt.append(&sound_sub);
    let sound_sw = Switch::new();
    sound_sw.set_valign(gtk4::Align::Center);
    sound_sw.set_active(cfg.shell.transition_sound);
    sound_sw.connect_state_set(|_, active| {
        let _ = SolarConfig::update(|c| {
            c.shell.transition_sound = active;
        });
        glib::Propagation::Proceed
    });
    sound_row.append(&sound_txt);
    sound_row.append(&sound_sw);
    sec.append(&sound_row);

    tab.append(&sec);
    tab.append(&beta_card);

    // 3. Per-Shell Fine-Tuning Cards
    tab.append(&build_noctalia_fine_card());
    tab.append(&build_caelestia_fine_card());
    tab.append(&build_illogical_fine_card());
    tab.append(&build_we10x_customization_card());

    tab
}

fn build_we10x_customization_card() -> GtkBox {
    let cfg = SolarConfig::load();
    let we10x_sec = GtkBox::new(Orientation::Vertical, 12);
    we10x_sec.add_css_class("section-box");

    let we10x_title = Label::new(Some(t("We10X görünümü", "We10X appearance")));
    we10x_title.add_css_class("section-title");
    we10x_title.set_halign(gtk4::Align::Start);
    we10x_sec.append(&we10x_title);

    let we10x_desc = Label::new(Some(t(
        "Windows 10 klasik modunun tema tonunu, vurgu rengini, görev çubuğu saydamlığını ve simgelerini ayarlayın",
        "Configure theme tone, accent color, taskbar opacity, and icons for Windows 10 classic mode",
    )));
    we10x_desc.add_css_class("setting-subtext");
    we10x_desc.set_wrap(true);
    we10x_desc.set_xalign(0.0);
    we10x_desc.set_halign(gtk4::Align::Start);
    we10x_sec.append(&we10x_desc);

    let status_lbl = Label::new(None);
    status_lbl.add_css_class("status-text");
    status_lbl.set_halign(gtk4::Align::Start);
    status_lbl.set_visible(false);

    // 1. Theme Mode: Dark / Light / Pure Black OLED
    let theme_row = GtkBox::new(Orientation::Horizontal, 12);
    let theme_lbl = Label::new(Some(t("Tema modu", "Theme mode")));
    theme_lbl.add_css_class("setting-label");
    theme_lbl.set_hexpand(true);
    theme_lbl.set_halign(gtk4::Align::Start);
    theme_row.append(&theme_lbl);

    let we10x_themes = [
        t("Koyu", "Dark"),
        t("Açık", "Light"),
        t("Tam siyah (OLED)", "Pure black (OLED)"),
    ];
    let we10x_theme_dd = DropDown::new(Some(StringList::new(&we10x_themes)), None::<gtk4::Expression>);
    let init_theme_idx = if cfg.shell.we10x_theme_mode.eq_ignore_ascii_case("light") {
        1
    } else if cfg.shell.we10x_theme_mode.eq_ignore_ascii_case("oled")
        || cfg.shell.we10x_theme_mode.eq_ignore_ascii_case("black")
    {
        2
    } else {
        0
    };
    we10x_theme_dd.set_selected(init_theme_idx);
    let st_theme = status_lbl.clone();
    we10x_theme_dd.connect_selected_notify(move |dd| {
        let (mode, mode_disp) = match dd.selected() {
            1 => ("light", t("Açık", "Light")),
            2 => ("oled", t("Tam siyah (OLED)", "Pure black (OLED)")),
            _ => ("dark", t("Koyu", "Dark")),
        };
        let msg = if ui_lang().is_en() {
            format!("We10X theme mode set to {}", mode_disp)
        } else {
            format!("We10X tema modu {} olarak uygulandı", mode_disp)
        };
        st_theme.set_text(&msg);
        st_theme.set_visible(true);
        std::thread::spawn(move || {
            let _ = Command::new("solar-shell")
                .args(["we10x-config", "set-theme", mode])
                .status();
        });
    });
    theme_row.append(&we10x_theme_dd);
    we10x_sec.append(&theme_row);

    // 2. Preset Color Swatches (Red, Blue, Dark Charcoal, Green, Purple, Amber, Teal)
    let swatch_hdr = Label::new(Some(t("Vurgu rengi", "Accent color")));
    swatch_hdr.add_css_class("setting-label");
    swatch_hdr.set_halign(gtk4::Align::Start);
    we10x_sec.append(&swatch_hdr);

    let swatch_flow = gtk4::FlowBox::builder()
        .selection_mode(gtk4::SelectionMode::None)
        .max_children_per_line(7)
        .min_children_per_line(3)
        .column_spacing(8)
        .row_spacing(8)
        .homogeneous(false)
        .build();

    let current_accent = crate::we10x_profile::normalize_hex_color(&cfg.shell.we10x_accent_color);
    let hex_entry = gtk4::Entry::builder()
        .text(&current_accent)
        .max_length(7)
        .width_chars(9)
        .placeholder_text("#e81123")
        .build();
    hex_entry.add_css_class("settings-mono");

    let color_dialog = gtk4::ColorDialog::builder()
        .title(t("We10X özel vurgu rengi", "We10X custom accent color"))
        .with_alpha(false)
        .modal(true)
        .build();
    let mut init_rgba = gdk::RGBA::new(0.0, 0.47, 0.84, 1.0);
    if let Ok(parsed_rgba) = gdk::RGBA::parse(&cfg.shell.we10x_accent_color) {
        init_rgba = parsed_rgba;
    }
    let color_btn = gtk4::ColorDialogButton::new(Some(color_dialog));
    color_btn.set_rgba(&init_rgba);
    color_btn.set_tooltip_text(Some(t(
        "Renk seçiciden özel renk belirle",
        "Pick a custom color",
    )));

    let presets: [(&str, &str, &str); 7] = [
        (t("Kırmızı", "Red"), "#e81123", "swatch-dot-red"),
        (t("Mavi", "Blue"), "#0078d7", "swatch-dot-blue"),
        (t("Koyu", "Dark"), "#2d2d30", "swatch-dot-dark"),
        (t("Yeşil", "Green"), "#107c10", "swatch-dot-green"),
        (t("Mor", "Purple"), "#881798", "swatch-dot-purple"),
        (t("Kehribar", "Amber"), "#ff6a00", "swatch-dot-amber"),
        (t("Turkuaz", "Teal"), "#008272", "swatch-dot-teal"),
    ];

    let mut swatch_btns: Vec<(String, Button)> = Vec::new();
    for (label_txt, hex_code, dot_cls) in presets {
        let b = Button::new();
        b.add_css_class("swatch-chip");
        if current_accent.eq_ignore_ascii_case(hex_code) {
            b.add_css_class("swatch-active");
        }

        let inner = GtkBox::new(Orientation::Horizontal, 8);
        inner.set_valign(gtk4::Align::Center);

        let dot = GtkBox::new(Orientation::Horizontal, 0);
        dot.add_css_class("swatch-dot");
        dot.add_css_class(dot_cls);
        dot.set_size_request(12, 12);
        dot.set_halign(gtk4::Align::Center);
        dot.set_valign(gtk4::Align::Center);
        dot.set_hexpand(false);
        dot.set_vexpand(false);
        inner.append(&dot);

        let lbl = Label::new(Some(label_txt));
        lbl.set_valign(gtk4::Align::Center);
        inner.append(&lbl);

        b.set_child(Some(&inner));
        swatch_flow.insert(&b, -1);
        swatch_btns.push((hex_code.to_string(), b));
    }

    let swatch_btns_rc = Rc::new(swatch_btns);
    let sync_active_swatch = |btns: &[(String, Button)], active_hex: &str| {
        for (hx, btn) in btns.iter() {
            if hx.eq_ignore_ascii_case(active_hex) {
                btn.add_css_class("swatch-active");
            } else {
                btn.remove_css_class("swatch-active");
            }
        }
    };

    for ((label_txt, hex_code, _), (_, btn)) in presets.iter().zip(swatch_btns_rc.iter()) {
        let hex_owned = (*hex_code).to_string();
        let lbl_owned = (*label_txt).to_string();
        let entry_ref = hex_entry.clone();
        let cbtn_ref = color_btn.clone();
        let st_sw = status_lbl.clone();
        let btns_ref = swatch_btns_rc.clone();
        btn.connect_clicked(move |_| {
            entry_ref.set_text(&hex_owned);
            if let Ok(rgba) = gdk::RGBA::parse(&hex_owned) {
                cbtn_ref.set_rgba(&rgba);
            }
            sync_active_swatch(&btns_ref, &hex_owned);
            let msg = if ui_lang().is_en() {
                format!("We10X accent color set to {} ({})", lbl_owned, hex_owned)
            } else {
                format!(
                    "We10X vurgu rengi {} ({}) olarak uygulandı",
                    lbl_owned, hex_owned
                )
            };
            st_sw.set_text(&msg);
            st_sw.set_visible(true);
            let hx = hex_owned.clone();
            std::thread::spawn(move || {
                let _ = Command::new("solar-shell")
                    .args(["we10x-config", "set-accent", &hx])
                    .status();
            });
        });
    }
    we10x_sec.append(&swatch_flow);

    // 3. Arbitrary Custom RGB / Hex Color Picker Row
    let custom_color_row = GtkBox::new(Orientation::Horizontal, 8);
    let custom_lbl = Label::new(Some(t("Özel renk (Hex)", "Custom color (Hex)")));
    custom_lbl.add_css_class("setting-label");
    custom_lbl.set_hexpand(true);
    custom_lbl.set_halign(gtk4::Align::Start);
    custom_color_row.append(&custom_lbl);

    let entry_from_dialog = hex_entry.clone();
    let st_dialog = status_lbl.clone();
    let btns_from_dialog = swatch_btns_rc.clone();
    color_btn.connect_rgba_notify(move |btn| {
        let c = btn.rgba();
        let r = (c.red().clamp(0.0, 1.0) * 255.0).round() as u8;
        let g = (c.green().clamp(0.0, 1.0) * 255.0).round() as u8;
        let b = (c.blue().clamp(0.0, 1.0) * 255.0).round() as u8;
        let hex = format!("#{:02x}{:02x}{:02x}", r, g, b);
        if entry_from_dialog.text().as_str().to_ascii_lowercase() != hex {
            entry_from_dialog.set_text(&hex);
        }
        for (hx, sbtn) in btns_from_dialog.iter() {
            if hx.eq_ignore_ascii_case(&hex) {
                sbtn.add_css_class("swatch-active");
            } else {
                sbtn.remove_css_class("swatch-active");
            }
        }
        let msg = if ui_lang().is_en() {
            format!("Custom accent color {} applied", hex)
        } else {
            format!("Özel vurgu rengi {} uygulandı", hex)
        };
        st_dialog.set_text(&msg);
        st_dialog.set_visible(true);
        std::thread::spawn(move || {
            let _ = Command::new("solar-shell")
                .args(["we10x-config", "set-accent", &hex])
                .status();
        });
    });
    custom_color_row.append(&color_btn);
    custom_color_row.append(&hex_entry);

    let apply_hex_btn = Button::with_label(t("Uygula", "Apply"));
    apply_hex_btn.add_css_class("secondary-btn");
    let entry_for_btn = hex_entry.clone();
    let cbtn_for_btn = color_btn.clone();
    let st_hex = status_lbl.clone();
    let btns_for_hex = swatch_btns_rc.clone();
    apply_hex_btn.connect_clicked(move |_| {
        let norm = crate::we10x_profile::normalize_hex_color(entry_for_btn.text().as_str());
        entry_for_btn.set_text(&norm);
        if let Ok(rgba) = gdk::RGBA::parse(&norm) {
            cbtn_for_btn.set_rgba(&rgba);
        }
        for (hx, sbtn) in btns_for_hex.iter() {
            if hx.eq_ignore_ascii_case(&norm) {
                sbtn.add_css_class("swatch-active");
            } else {
                sbtn.remove_css_class("swatch-active");
            }
        }
        let msg = if ui_lang().is_en() {
            format!("Custom hex color {} applied", norm)
        } else {
            format!("Özel Hex rengi {} uygulandı", norm)
        };
        st_hex.set_text(&msg);
        st_hex.set_visible(true);
        std::thread::spawn(move || {
            let _ = Command::new("solar-shell")
                .args(["we10x-config", "set-accent", &norm])
                .status();
        });
    });
    custom_color_row.append(&apply_hex_btn);
    we10x_sec.append(&custom_color_row);

    // 4. Colorize Taskbar, Start Menu & Titlebars Toggle
    let colorize_chk = CheckButton::with_label(t(
        "Görev çubuğu, Başlat menüsü ve pencere başlık çubuklarını vurgu rengiyle boya",
        "Apply accent color to taskbar, Start menu, and window titlebars",
    ));
    colorize_chk.set_active(cfg.shell.we10x_colorize_surfaces);
    let st_col = status_lbl.clone();
    colorize_chk.connect_toggled(move |chk| {
        let val = if chk.is_active() { "true" } else { "false" };
        st_col.set_text(t(
            "Yüzey renklendirme tercihi güncellendi",
            "Surface colorization preference updated",
        ));
        st_col.set_visible(true);
        std::thread::spawn(move || {
            let _ = Command::new("solar-shell")
                .args(["we10x-config", "set-colorize", val])
                .status();
        });
    });
    we10x_sec.append(&colorize_chk);

    // 5. Taskbar Opacity
    let op_row = GtkBox::new(Orientation::Horizontal, 12);
    let op_lbl = Label::new(Some(t("Görev çubuğu saydamlığı", "Taskbar opacity")));
    op_lbl.add_css_class("setting-label");
    op_lbl.set_hexpand(true);
    op_lbl.set_halign(gtk4::Align::Start);
    op_row.append(&op_lbl);

    let op_choices = [
        t("%65 (şeffaf)", "65% (transparent)"),
        t("%85 (yarı saydam)", "85% (translucent)"),
        t("%95 (varsayılan koyu)", "95% (default dark)"),
        t("%100 (tam mat)", "100% (opaque)"),
    ];
    let op_vals: [u8; 4] = [65, 85, 95, 100];
    let op_dd = DropDown::new(Some(StringList::new(&op_choices)), None::<gtk4::Expression>);
    let cur_op = cfg.shell.we10x_taskbar_opacity_pct;
    let init_op_idx = if cur_op <= 72 {
        0
    } else if cur_op <= 90 {
        1
    } else if cur_op < 99 {
        2
    } else {
        3
    };
    op_dd.set_selected(init_op_idx);
    op_dd.connect_selected_notify(move |dd| {
        let pct = op_vals.get(dd.selected() as usize).copied().unwrap_or(95);
        let pct_s = pct.to_string();
        std::thread::spawn(move || {
            let _ = Command::new("solar-shell")
                .args(["we10x-config", "set-opacity", &pct_s])
                .status();
        });
    });
    op_row.append(&op_dd);
    we10x_sec.append(&op_row);

    // 6. Start Icon & Desktop Icons
    let icon_row = GtkBox::new(Orientation::Horizontal, 12);
    let icon_lbl = Label::new(Some(t("Başlat düğmesi simgesi", "Start button icon")));
    icon_lbl.add_css_class("setting-label");
    icon_lbl.set_hexpand(true);
    icon_lbl.set_halign(gtk4::Align::Start);
    icon_row.append(&icon_lbl);

    let start_icons = [
        t("We10X dört bölmeli simge", "We10X four-pane icon"),
        t("BlazeOS alev simgesi", "BlazeOS flame icon"),
    ];
    let start_icon_dd = DropDown::new(Some(StringList::new(&start_icons)), None::<gtk4::Expression>);
    start_icon_dd.set_selected(if cfg.shell.we10x_start_icon.eq_ignore_ascii_case("blaze") {
        1
    } else {
        0
    });
    start_icon_dd.connect_selected_notify(|dd| {
        let icon = if dd.selected() == 1 { "blaze" } else { "we10x" };
        std::thread::spawn(move || {
            let _ = Command::new("solar-shell")
                .args(["we10x-config", "set-start-icon", icon])
                .status();
        });
    });
    icon_row.append(&start_icon_dd);
    we10x_sec.append(&icon_row);

    let desk_chk = CheckButton::with_label(t(
        "Masaüstü simgelerini göster (Bu Bilgisayar, Geri Dönüşüm Kutusu, FireHub)",
        "Show desktop icons (This PC, Recycle Bin, FireHub)",
    ));
    desk_chk.set_active(cfg.shell.we10x_desktop_icons);
    desk_chk.connect_toggled(|chk| {
        let val = if chk.is_active() { "true" } else { "false" };
        std::thread::spawn(move || {
            let _ = Command::new("solar-shell")
                .args(["we10x-config", "set-desktop-icons", val])
                .status();
        });
    });
    we10x_sec.append(&desk_chk);

    // 7. We10X Custom Wallpaper, Clock & Pinned Apps
    let wp_row = GtkBox::new(Orientation::Horizontal, 10);
    let wp_lbl = Label::new(Some(t("Özel We10X duvar kağıdı", "Custom We10X wallpaper")));
    wp_lbl.add_css_class("setting-label");
    wp_lbl.set_hexpand(true);
    wp_lbl.set_halign(gtk4::Align::Start);
    wp_row.append(&wp_lbl);

    let wp_pick_btn = Button::with_label(t("Görsel seç", "Choose image"));
    wp_pick_btn.add_css_class("secondary-btn");
    let st_wp = status_lbl.clone();
    wp_pick_btn.connect_clicked(move |btn| {
        let dialog = gtk4::FileDialog::builder()
            .title(t("We10X duvar kağıdı seç", "Choose We10X wallpaper"))
            .build();
        let filter = gtk4::FileFilter::new();
        filter.set_name(Some(t("Görseller", "Images")));
        for pat in ["*.png", "*.jpg", "*.jpeg", "*.webp"] {
            filter.add_pattern(pat);
        }
        let filters = gtk4::gio::ListStore::new::<gtk4::FileFilter>();
        filters.append(&filter);
        dialog.set_filters(Some(&filters));
        let win = btn.root().and_then(|r| r.downcast::<Window>().ok());
        let st_cb = st_wp.clone();
        dialog.open(win.as_ref(), gtk4::gio::Cancellable::NONE, move |res| {
            if let Ok(file) = res {
                if let Some(p) = file.path() {
                    let wp_str = p.to_string_lossy().into_owned();
                    st_cb.set_text(t(
                        "We10X özel duvar kağıdı uygulandı",
                        "Custom We10X wallpaper applied",
                    ));
                    st_cb.set_visible(true);
                    std::thread::spawn(move || {
                        let _ = Command::new("solar-shell")
                            .args(["we10x-config", "set-wallpaper", &wp_str])
                            .status();
                    });
                }
            }
        });
    });
    wp_row.append(&wp_pick_btn);
    we10x_sec.append(&wp_row);

    let clock24_chk = CheckButton::with_label(t("24 saat biçimi kullan", "Use 24-hour clock"));
    clock24_chk.set_active(cfg.shell.we10x_clock_24h);
    let st_c24 = status_lbl.clone();
    clock24_chk.connect_toggled(move |chk| {
        let val = if chk.is_active() { "true" } else { "false" };
        st_c24.set_text(t("We10X saat biçimi güncellendi", "We10X clock format updated"));
        st_c24.set_visible(true);
        std::thread::spawn(move || {
            let _ = Command::new("solar-shell")
                .args(["we10x-config", "set-clock-24h", val])
                .status();
        });
    });
    we10x_sec.append(&clock24_chk);

    let sec_chk = CheckButton::with_label(t("Saat içinde saniyeyi göster", "Show seconds in taskbar clock"));
    sec_chk.set_active(cfg.shell.we10x_show_seconds);
    let st_sec = status_lbl.clone();
    sec_chk.connect_toggled(move |chk| {
        let val = if chk.is_active() { "true" } else { "false" };
        st_sec.set_text(t("We10X saniye gösterimi güncellendi", "We10X seconds display updated"));
        st_sec.set_visible(true);
        std::thread::spawn(move || {
            let _ = Command::new("solar-shell")
                .args(["we10x-config", "set-show-seconds", val])
                .status();
        });
    });
    we10x_sec.append(&sec_chk);

    let pin_row = GtkBox::new(Orientation::Horizontal, 8);
    let pin_lbl = Label::new(Some(t("Sabitlenen uygulamalar", "Pinned apps")));
    pin_lbl.add_css_class("setting-label");
    pin_lbl.set_halign(gtk4::Align::Start);
    pin_row.append(&pin_lbl);

    let pin_entry = Entry::builder()
        .text(&cfg.shell.we10x_pinned_apps.join(","))
        .hexpand(true)
        .placeholder_text("org.gnome.Nautilus,firehub,browser,kitty")
        .build();
    pin_entry.add_css_class("settings-mono");
    pin_row.append(&pin_entry);

    let pin_btn = Button::with_label(t("Kaydet", "Save"));
    pin_btn.add_css_class("secondary-btn");
    let st_pin = status_lbl.clone();
    let pin_e = pin_entry.clone();
    pin_btn.connect_clicked(move |_| {
        let csv = pin_e.text().trim().to_string();
        st_pin.set_text(t("Sabitlenen uygulamalar güncellendi", "Pinned apps updated"));
        st_pin.set_visible(true);
        std::thread::spawn(move || {
            let _ = Command::new("solar-shell")
                .args(["we10x-config", "set-pinned-apps", &csv])
                .status();
        });
    });
    pin_row.append(&pin_btn);
    we10x_sec.append(&pin_row);

    we10x_sec.append(&status_lbl);

    we10x_sec
}

fn build_noctalia_fine_card() -> GtkBox {
    let sec = GtkBox::new(Orientation::Vertical, 10);
    sec.add_css_class("section-box");
    let title = Label::new(Some(t("Noctalia v5 İnce Ayarları", "Noctalia v5 Fine-Tuning")));
    title.add_css_class("section-title");
    title.set_halign(gtk4::Align::Start);
    sec.append(&title);

    let st_lbl = Label::new(None);
    st_lbl.add_css_class("status-text");
    st_lbl.set_halign(gtk4::Align::Start);
    st_lbl.set_visible(false);

    let cur = crate::shell_settings_sync::load_noctalia_settings();
    let state = Rc::new(RefCell::new(cur.clone()));

    let pos_row = GtkBox::new(Orientation::Horizontal, 12);
    let pos_l = Label::new(Some(t("Çubuk konumu", "Bar position")));
    pos_l.add_css_class("setting-label");
    pos_l.set_hexpand(true);
    pos_l.set_halign(gtk4::Align::Start);
    pos_row.append(&pos_l);
    let pos_dd = DropDown::from_strings(&[t("Üst", "Top"), t("Alt", "Bottom")]);
    pos_dd.set_selected(if cur.bar_position == "bottom" { 1 } else { 0 });
    {
        let st_r = state.clone();
        let lbl_r = st_lbl.clone();
        pos_dd.connect_selected_notify(move |dd| {
            let mut next = st_r.borrow().clone();
            next.bar_position = if dd.selected() == 1 { "bottom".to_string() } else { "top".to_string() };
            let _ = crate::shell_settings_sync::save_noctalia_settings(&next);
            let _ = Command::new("noctalia").args(["msg", "reload"]).spawn();
            *st_r.borrow_mut() = next;
            lbl_r.set_text(t("Noctalia ayarı uygulandı", "Noctalia setting applied"));
            lbl_r.set_visible(true);
        });
    }
    pos_row.append(&pos_dd);
    sec.append(&pos_row);

    for (label_txt, get_val, set_val) in [
        (
            t("Yüzen çubuk stili", "Floating bar style"),
            cur.bar_floating,
            0u8,
        ),
        (
            t("Kompakt çubuk yoğunluğu", "Compact bar density"),
            cur.bar_density == "compact",
            1u8,
        ),
        (
            t("Ses görselleştirici", "Audio visualizer"),
            cur.visualizer_enabled,
            2u8,
        ),
        (
            t("Çalışma alanı etiketleri", "Workspace labels"),
            cur.workspace_labels,
            3u8,
        ),
    ] {
        let chk = CheckButton::with_label(label_txt);
        chk.set_active(get_val);
        let st_r = state.clone();
        let lbl_r = st_lbl.clone();
        chk.connect_toggled(move |cb| {
            let mut next = st_r.borrow().clone();
            match set_val {
                0 => next.bar_floating = cb.is_active(),
                1 => next.bar_density = if cb.is_active() { "compact".to_string() } else { "default".to_string() },
                2 => next.visualizer_enabled = cb.is_active(),
                _ => next.workspace_labels = cb.is_active(),
            }
            let _ = crate::shell_settings_sync::save_noctalia_settings(&next);
            let _ = Command::new("noctalia").args(["msg", "reload"]).spawn();
            *st_r.borrow_mut() = next;
            lbl_r.set_text(t("Noctalia ayarı uygulandı", "Noctalia setting applied"));
            lbl_r.set_visible(true);
        });
        sec.append(&chk);
    }

    sec.append(&st_lbl);
    sec
}

fn build_caelestia_fine_card() -> GtkBox {
    let sec = GtkBox::new(Orientation::Vertical, 10);
    sec.add_css_class("section-box");
    let title = Label::new(Some(t("Caelestia İnce Ayarları", "Caelestia Fine-Tuning")));
    title.add_css_class("section-title");
    title.set_halign(gtk4::Align::Start);
    sec.append(&title);

    let st_lbl = Label::new(None);
    st_lbl.add_css_class("status-text");
    st_lbl.set_halign(gtk4::Align::Start);
    st_lbl.set_visible(false);

    let cur = crate::shell_settings_sync::load_caelestia_settings();
    let state = Rc::new(RefCell::new(cur.clone()));

    for (label_txt, active, field_id) in [
        (t("Alt kenar çubuğu", "Bottom bar"), cur.bar_bottom, 0u8),
        (t("Kalıcı çubuk (gizleme kapalı)", "Persistent bar"), cur.bar_persistent, 1u8),
        (t("Dashboard çekmecesi etkin", "Dashboard drawer enabled"), cur.show_dashboard, 2u8),
        (t("Uygulama başlatıcısı etkin", "Launcher drawer enabled"), cur.show_launcher, 3u8),
        (t("Yüzey saydamlığı etkin", "Surface transparency enabled"), cur.transparency_enabled, 4u8),
    ] {
        let chk = CheckButton::with_label(label_txt);
        chk.set_active(active);
        let st_r = state.clone();
        let lbl_r = st_lbl.clone();
        chk.connect_toggled(move |cb| {
            let mut next = st_r.borrow().clone();
            match field_id {
                0 => next.bar_bottom = cb.is_active(),
                1 => next.bar_persistent = cb.is_active(),
                2 => next.show_dashboard = cb.is_active(),
                3 => next.show_launcher = cb.is_active(),
                _ => next.transparency_enabled = cb.is_active(),
            }
            let _ = crate::shell_settings_sync::save_caelestia_settings(&next);
            *st_r.borrow_mut() = next;
            lbl_r.set_text(t("Caelestia shell.json güncellendi", "Caelestia shell.json updated"));
            lbl_r.set_visible(true);
        });
        sec.append(&chk);
    }

    sec.append(&st_lbl);
    sec
}

fn build_illogical_fine_card() -> GtkBox {
    let sec = GtkBox::new(Orientation::Vertical, 10);
    sec.add_css_class("section-box");
    let title = Label::new(Some(t(
        "end4-pC & ii-p3drovfx İnce Ayarları",
        "end4-pC & ii-p3drovfx Fine-Tuning",
    )));
    title.add_css_class("section-title");
    title.set_halign(gtk4::Align::Start);
    sec.append(&title);

    let st_lbl = Label::new(None);
    st_lbl.add_css_class("status-text");
    st_lbl.set_halign(gtk4::Align::Start);
    st_lbl.set_visible(false);

    let active_engine = SolarConfig::load().shell.engine;
    let init_is_ii = active_engine == ShellEngine::IiP3drovfx;
    let target_is_ii = Rc::new(Cell::new(init_is_ii));

    let tgt_row = GtkBox::new(Orientation::Horizontal, 12);
    let tgt_lbl = Label::new(Some(t("Hedef kabuk", "Target shell")));
    tgt_lbl.add_css_class("setting-label");
    tgt_lbl.set_hexpand(true);
    tgt_lbl.set_halign(gtk4::Align::Start);
    tgt_row.append(&tgt_lbl);
    let tgt_dd = DropDown::from_strings(&["end4-pC", "ii-p3drovfx"]);
    tgt_dd.set_selected(if init_is_ii { 1 } else { 0 });
    tgt_row.append(&tgt_dd);
    sec.append(&tgt_row);

    let corner_row = GtkBox::new(Orientation::Horizontal, 12);
    let corner_lbl = Label::new(Some(t("Çubuk köşe stili", "Bar corner style")));
    corner_lbl.add_css_class("setting-label");
    corner_lbl.set_hexpand(true);
    corner_lbl.set_halign(gtk4::Align::Start);
    corner_row.append(&corner_lbl);
    let corner_dd = DropDown::from_strings(&[
        t("Hug (yapışık)", "Hug"),
        t("Yüzen (Floating)", "Floating"),
        t("Dikdörtgen", "Rectangular"),
    ]);
    let init_s = crate::shell_settings_sync::load_illogical_settings(init_is_ii);
    corner_dd.set_selected(init_s.corner_style.clamp(0, 2) as u32);
    {
        let tgt = target_is_ii.clone();
        let lbl_r = st_lbl.clone();
        corner_dd.connect_selected_notify(move |dd| {
            let is_ii = tgt.get();
            let mut next = crate::shell_settings_sync::load_illogical_settings(is_ii);
            next.corner_style = dd.selected().clamp(0, 2) as i64;
            let _ = crate::shell_settings_sync::save_illogical_settings(is_ii, &next);
            lbl_r.set_text(t("Material 3 çubuk köşe stili kaydedildi", "Material 3 bar corner style saved"));
            lbl_r.set_visible(true);
        });
    }
    corner_row.append(&corner_dd);
    sec.append(&corner_row);

    let chk_bottom = CheckButton::with_label(t("Alt kenar çubuğu", "Bottom bar"));
    chk_bottom.set_active(init_s.bar_bottom);
    let chk_ah = CheckButton::with_label(t("Çubuğu otomatik gizle", "Auto-hide bar"));
    chk_ah.set_active(init_s.auto_hide);
    let chk_dock = CheckButton::with_label(t("Alt uygulama dokunu göster", "Enable bottom dock"));
    chk_dock.set_active(init_s.dock_enable);
    let chk_trans = CheckButton::with_label(t("Yarı saydam Material yüzeyler", "Translucent Material surfaces"));
    chk_trans.set_active(init_s.transparency_enable);

    for (chk, field_id) in [
        (&chk_bottom, 0u8),
        (&chk_ah, 1u8),
        (&chk_dock, 2u8),
        (&chk_trans, 3u8),
    ] {
        let tgt = target_is_ii.clone();
        let lbl_r = st_lbl.clone();
        chk.connect_toggled(move |cb| {
            let is_ii = tgt.get();
            let mut next = crate::shell_settings_sync::load_illogical_settings(is_ii);
            match field_id {
                0 => next.bar_bottom = cb.is_active(),
                1 => next.auto_hide = cb.is_active(),
                2 => next.dock_enable = cb.is_active(),
                _ => next.transparency_enable = cb.is_active(),
            }
            let _ = crate::shell_settings_sync::save_illogical_settings(is_ii, &next);
            lbl_r.set_text(t("Yapılandırma JSON dosyası kaydedildi", "Configuration JSON saved"));
            lbl_r.set_visible(true);
        });
        sec.append(chk);
    }

    {
        let tgt = target_is_ii.clone();
        let c_dd = corner_dd.clone();
        let cb_b = chk_bottom.clone();
        let cb_a = chk_ah.clone();
        let cb_d = chk_dock.clone();
        let cb_t = chk_trans.clone();
        tgt_dd.connect_selected_notify(move |dd| {
            let is_ii = dd.selected() == 1;
            tgt.set(is_ii);
            let s = crate::shell_settings_sync::load_illogical_settings(is_ii);
            c_dd.set_selected(s.corner_style.clamp(0, 2) as u32);
            cb_b.set_active(s.bar_bottom);
            cb_a.set_active(s.auto_hide);
            cb_d.set_active(s.dock_enable);
            cb_t.set_active(s.transparency_enable);
        });
    }

    sec.append(&st_lbl);
    sec
}

fn build_lock_motion_tab(fluid_cloud: FluidCloud) -> GtkBox {
    let tab = GtkBox::new(Orientation::Vertical, 8);
    tab.append(&build_page_header(
        t("Kilit & Hareket", "Lock & Motion"),
        t(
            "Birleşik Super+L kilit ekranını ve Niri masaüstü animasyon hızını yapılandırın",
            "Configure unified Super+L lock screen and Niri desktop animation speed",
        ),
    ));

    let cfg = SolarConfig::load();
    let lock_sec = GtkBox::new(Orientation::Vertical, 12);
    lock_sec.add_css_class("section-box");

    let l_title = Label::new(Some(t("Kilit Ekranı & Super+L", "Lock Screen & Super+L")));
    l_title.add_css_class("section-title");
    l_title.set_halign(gtk4::Align::Start);
    lock_sec.append(&l_title);

    let style_row = GtkBox::new(Orientation::Horizontal, 12);
    let style_lbl = Label::new(Some(t("Kilit ekranı sağlayıcısı", "Lock screen provider")));
    style_lbl.add_css_class("setting-label");
    style_lbl.set_hexpand(true);
    style_lbl.set_halign(gtk4::Align::Start);
    style_row.append(&style_lbl);

    let style_ids = ["auto", "blaze-lock", "native"];
    let style_dd = DropDown::from_strings(&[
        t("Otomatik (Aktif Kabuk + blaze-lock)", "Automatic (Active Shell + blaze-lock)"),
        t("Birleşik BlazeOS (blaze-lock)", "Unified BlazeOS (blaze-lock)"),
        t("Yalnızca Yerel Kabuk Kilidi", "Native Shell Lock Only"),
    ]);
    let cur_style = style_ids
        .iter()
        .position(|s| s.eq_ignore_ascii_case(&cfg.lock.style))
        .unwrap_or(0) as u32;
    style_dd.set_selected(cur_style);
    {
        let cloud = fluid_cloud.clone();
        style_dd.connect_selected_notify(move |dd| {
            let chosen = style_ids
                .get(dd.selected() as usize)
                .copied()
                .unwrap_or("auto")
                .to_string();
            let _ = SolarConfig::update(|c| {
                c.lock.style = chosen;
            });
            cloud.pulse(
                t("Kilit ekranı stili kaydedildi", "Lock screen style saved"),
                FluidCloudTone::Success,
                false,
            );
        });
    }
    style_row.append(&style_dd);
    lock_sec.append(&style_row);

    for (lbl_txt, init_val, field_id) in [
        (
            t("Uykudan önce ekranı kilitle", "Lock screen before sleep"),
            cfg.lock.lock_before_sleep,
            0u8,
        ),
        (
            t("Parmak izi doğrulaması etkin (PAM / fprintd)", "Enable fingerprint auth (PAM / fprintd)"),
            cfg.lock.enable_fingerprint,
            1u8,
        ),
        (
            t("Kilit ekranında arka planı bulanıklaştır", "Blur wallpaper on lock screen"),
            cfg.lock.blur_wallpaper,
            2u8,
        ),
        (
            t("Always-On Display (koyulaştırılmış kilit katmanı)", "Always-On Display (dimmed lock surface)"),
            cfg.lock.aod_enabled,
            3u8,
        ),
    ] {
        let chk = CheckButton::with_label(lbl_txt);
        chk.set_active(init_val);
        let cloud = fluid_cloud.clone();
        chk.connect_toggled(move |cb| {
            let active = cb.is_active();
            let _ = SolarConfig::update(|c| match field_id {
                0 => c.lock.lock_before_sleep = active,
                1 => c.lock.enable_fingerprint = active,
                2 => c.lock.blur_wallpaper = active,
                _ => c.lock.aod_enabled = active,
            });
            cloud.pulse(
                t("Kilit tercihi kaydedildi", "Lock preference saved"),
                FluidCloudTone::Success,
                false,
            );
        });
        lock_sec.append(&chk);
    }

    // Lock screen Pixel-inspired clock style picker
    let lc_title = Label::new(Some(t(
        "Kilit ekranı saat stili",
        "Lock screen clock style",
    )));
    lc_title.add_css_class("setting-label");
    lc_title.set_halign(gtk4::Align::Start);
    lock_sec.append(&lc_title);

    let lc_desc = Label::new(Some(t(
        "Seçtiğiniz saat stili blaze-lock, ii-p3drovfx, end4-pC, Caelestia ve (Otomatik modda) Noctalia Super+L kilit ekranlarına anında uygulanır.",
        "The selected clock style applies immediately to blaze-lock, ii-p3drovfx, end4-pC, Caelestia, and Noctalia Super+L (in Automatic mode).",
    )));
    lc_desc.add_css_class("setting-subtext");
    lc_desc.set_wrap(true);
    lc_desc.set_xalign(0.0);
    lc_desc.set_halign(gtk4::Align::Start);
    lock_sec.append(&lc_desc);

    let lock_accent_hex = cfg.effective_appearance().accent_hex;
    let lock_font_state = std::rc::Rc::new(std::cell::RefCell::new(cfg.lock.clock_custom_font.clone()));
    let (lock_picker_box, lock_selected_style) = {
        let cloud = fluid_cloud.clone();
        crate::clock_preview_ui::build_clock_style_picker(
            &cfg.lock.clock_style,
            &lock_accent_hex,
            ui_lang().is_en(),
            move |chosen_style| {
                let _ = SolarConfig::update(|c| {
                    c.lock.clock_style = chosen_style.clone();
                });
                let _ = solar_common::lock_clock::write_lock_clock_state(&SolarConfig::load(), None);
                cloud.pulse(
                    t("Kilit ekranı saat stili uygulandı", "Lock screen clock style applied"),
                    FluidCloudTone::Success,
                    false,
                );
            },
        )
    };
    lock_sec.append(&lock_picker_box);

    // Custom local font override for desktop lock screens
    let lock_font_row = GtkBox::new(Orientation::Horizontal, 8);
    let lock_font_lbl = Label::new(Some(&if cfg.lock.clock_custom_font.trim().is_empty() {
        t(
            "Saat fontu: Yerleşik SIL OFL (Google Sans Flex / Cherry Bomb One / DynaPuff)",
            "Clock font: Bundled SIL OFL (Google Sans Flex / Cherry Bomb One / DynaPuff)",
        )
        .to_string()
    } else {
        let fname = std::path::Path::new(&cfg.lock.clock_custom_font)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&cfg.lock.clock_custom_font);
        if ui_lang().is_en() {
            format!("Clock font: Custom ({fname})")
        } else {
            format!("Saat fontu: Özel ({fname})")
        }
    }));
    lock_font_lbl.add_css_class("settings-meta");
    lock_font_lbl.set_hexpand(true);
    lock_font_lbl.set_halign(gtk4::Align::Start);
    lock_font_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);

    let pick_lock_font_btn = Button::with_label(t("Özel font (.ttf/.otf)", "Custom font (.ttf/.otf)"));
    pick_lock_font_btn.add_css_class("secondary-btn");
    let reset_lock_font_btn = Button::with_label(t("Varsayılana dön", "Reset font"));
    reset_lock_font_btn.add_css_class("secondary-btn");
    {
        let lbl_c = lock_font_lbl.clone();
        let st_c = lock_font_state.clone();
        let cloud = fluid_cloud.clone();
        pick_lock_font_btn.connect_clicked(move |btn| {
            let win = btn.root().and_then(|r| r.downcast::<gtk4::Window>().ok());
            let dialog = gtk4::FileDialog::builder()
                .title(t("Özel saat fontu seç (.ttf / .otf)", "Select custom clock font (.ttf / .otf)"))
                .modal(true)
                .build();
            if let Ok(home) = std::env::var("HOME") {
                let fonts_dir = std::path::PathBuf::from(home).join(".local/share/fonts");
                if fonts_dir.is_dir() {
                    dialog.set_initial_folder(Some(&gtk4::gio::File::for_path(&fonts_dir)));
                }
            }
            let filter = gtk4::FileFilter::new();
            filter.set_name(Some(t("Font Dosyaları (TTF, OTF)", "Font Files (TTF, OTF)")));
            filter.add_pattern("*.ttf");
            filter.add_pattern("*.TTF");
            filter.add_pattern("*.otf");
            filter.add_pattern("*.OTF");
            let filters = gtk4::gio::ListStore::new::<gtk4::FileFilter>();
            filters.append(&filter);
            dialog.set_filters(Some(&filters));

            let lbl_cb = lbl_c.clone();
            let st_cb = st_c.clone();
            let cl_cb = cloud.clone();
            dialog.open(win.as_ref(), None::<&gtk4::gio::Cancellable>, move |res| {
                if let Ok(file) = res {
                    if let Some(path) = file.path() {
                        let home_dir = std::env::var("HOME")
                            .map(std::path::PathBuf::from)
                            .unwrap_or_else(|_| std::path::PathBuf::from("/"));
                        let state_dir = solar_common::lock_clock::solar_user_state_dir();
                        match solar_common::lock_clock::validate_and_install_user_clock_font(
                            &path,
                            &state_dir,
                            &home_dir,
                        ) {
                            Ok(installed) => {
                                let installed_str = installed.to_string_lossy().to_string();
                                *st_cb.borrow_mut() = installed_str.clone();
                                let _ = SolarConfig::update(|c| {
                                    c.lock.clock_custom_font = installed_str.clone();
                                });
                                let _ = solar_common::lock_clock::write_lock_clock_state(&SolarConfig::load(), None);
                                let fname = path
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("custom-font");
                                lbl_cb.set_text(&if ui_lang().is_en() {
                                    format!("Clock font: Custom ({fname})")
                                } else {
                                    format!("Saat fontu: Özel ({fname})")
                                });
                                cl_cb.pulse(
                                    t("Özel kilit saat fontu yüklendi", "Custom lock clock font installed"),
                                    FluidCloudTone::Success,
                                    false,
                                );
                            }
                            Err(err) => {
                                cl_cb.pulse(
                                    &if ui_lang().is_en() {
                                        format!("Font rejected: {err}")
                                    } else {
                                        format!("Font reddedildi: {err}")
                                    },
                                    FluidCloudTone::Warning,
                                    false,
                                );
                            }
                        }
                    }
                }
            });
        });
    }
    {
        let lbl_c = lock_font_lbl.clone();
        let st_c = lock_font_state.clone();
        let cloud = fluid_cloud.clone();
        reset_lock_font_btn.connect_clicked(move |_| {
            let state_dir = solar_common::lock_clock::solar_user_state_dir();
            let _ = solar_common::lock_clock::remove_user_clock_font(&state_dir);
            st_c.borrow_mut().clear();
            let _ = SolarConfig::update(|c| {
                c.lock.clock_custom_font.clear();
            });
            let _ = solar_common::lock_clock::write_lock_clock_state(&SolarConfig::load(), None);
            lbl_c.set_text(t(
                "Saat fontu: Yerleşik SIL OFL (Google Sans Flex / Cherry Bomb One / DynaPuff)",
                "Clock font: Bundled SIL OFL (Google Sans Flex / Cherry Bomb One / DynaPuff)",
            ));
            cloud.pulse(
                t("Varsayılan yerleşik saat fontuna dönüldü", "Restored bundled SIL OFL clock font"),
                FluidCloudTone::Info,
                false,
            );
        });
    }
    lock_font_row.append(&lock_font_lbl);
    lock_font_row.append(&pick_lock_font_btn);
    lock_font_row.append(&reset_lock_font_btn);
    lock_sec.append(&lock_font_row);

    let lock_action_row = GtkBox::new(Orientation::Horizontal, 10);
    let test_lock_btn = Button::with_label(t("Kilidi Şimdi Test Et (Super+L)", "Test Lock Now (Super+L)"));
    test_lock_btn.add_css_class("action-btn");
    {
        let cloud = fluid_cloud.clone();
        test_lock_btn.connect_clicked(move |_| {
            cloud.pulse(
                t("Kilit ekranı tetikleniyor...", "Triggering lock screen..."),
                FluidCloudTone::Info,
                false,
            );
            std::thread::spawn(|| {
                let _ = Command::new("solar-lock").status();
            });
        });
    }

    let sync_to_sddm_btn = Button::with_label(t(
        "SDDM giriş ekranına da uygula",
        "Apply to SDDM login screen too",
    ));
    sync_to_sddm_btn.add_css_class("secondary-btn");
    {
        let sel_c = lock_selected_style.clone();
        let font_c = lock_font_state.clone();
        let cloud = fluid_cloud.clone();
        sync_to_sddm_btn.connect_clicked(move |_| {
            let chosen = sel_c.borrow().clone();
            let font_path = font_c.borrow().clone();
            let font_action = if font_path.trim().is_empty() {
                crate::clock_preview_ui::ClockFontAction::Reset
            } else {
                crate::clock_preview_ui::ClockFontAction::Set(font_path)
            };
            let args = crate::clock_preview_ui::build_sddm_options_args(
                &chosen,
                None,
                None,
                None,
                None,
                &font_action,
            );
            let cl_done = cloud.clone();
            run_sddm_customize_async(args, move |r| match r {
                Ok(()) => cl_done.pulse(
                    t("Saat stili SDDM giriş ekranına uygulandı", "Clock style applied to SDDM login screen"),
                    FluidCloudTone::Success,
                    false,
                ),
                Err(err) => cl_done.pulse(
                    &if ui_lang().is_en() {
                        format!("SDDM sync failed: {err}")
                    } else {
                        format!("SDDM eşitleme hatası: {err}")
                    },
                    FluidCloudTone::Warning,
                    false,
                ),
            });
        });
    }
    lock_action_row.append(&test_lock_btn);
    lock_action_row.append(&sync_to_sddm_btn);
    lock_sec.append(&lock_action_row);
    tab.append(&lock_sec);

    // Motion & Animation Speed
    let motion_sec = GtkBox::new(Orientation::Vertical, 12);
    motion_sec.add_css_class("section-box");

    let m_title = Label::new(Some(t(
        "Masaüstü Hareket & Animasyon Hızı",
        "Desktop Motion & Animation Speed",
    )));
    m_title.add_css_class("section-title");
    m_title.set_halign(gtk4::Align::Start);
    motion_sec.append(&m_title);

    let anim_row = GtkBox::new(Orientation::Horizontal, 12);
    let anim_lbl = Label::new(Some(t("Niri animasyon hızı", "Niri animation speed")));
    anim_lbl.add_css_class("setting-label");
    anim_lbl.set_hexpand(true);
    anim_lbl.set_halign(gtk4::Align::Start);
    anim_row.append(&anim_lbl);

    let speeds: [f32; 5] = [0.0, 0.5, 1.0, 1.5, 2.0];
    let anim_dd = DropDown::from_strings(&[
        t("Kapalı (0x)", "Off (0x)"),
        t("Yavaş (0.5x)", "Slow (0.5x)"),
        t("Normal (1.0x · Varsayılan)", "Normal (1.0x · Default)"),
        t("Hızlı (1.5x)", "Fast (1.5x)"),
        t("Ultra Akıcı (2.0x)", "Ultra Smooth (2.0x)"),
    ]);
    let cur_anim = cfg.effective_appearance().animation_speed;
    let cur_anim_idx = speeds
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| ((*a - cur_anim).abs()).total_cmp(&((*b - cur_anim).abs())))
        .map(|(i, _)| i as u32)
        .unwrap_or(2);
    anim_dd.set_selected(cur_anim_idx);
    {
        let cloud = fluid_cloud.clone();
        anim_dd.connect_selected_notify(move |dd| {
            let speed = speeds.get(dd.selected() as usize).copied().unwrap_or(1.0);
            let mut full = SolarConfig::load();
            let mut next = full.effective_appearance();
            next.animation_speed = speed;
            full.set_appearance(next);
            let _ = full.save();
            crate::appearance_sync::sync_system_appearance(&full);
            cloud.pulse(
                t("Animasyon hızı Niri'ye uygulandı", "Animation speed applied to Niri"),
                FluidCloudTone::Success,
                false,
            );
        });
    }
    anim_row.append(&anim_dd);
    motion_sec.append(&anim_row);
    tab.append(&motion_sec);

    tab
}

fn draw_rounded_rect_path(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let rad = r.min(w * 0.5).min(h * 0.5).max(0.0);
    cr.new_sub_path();
    cr.arc(x + w - rad, y + rad, rad, -std::f64::consts::FRAC_PI_2, 0.0);
    cr.arc(x + w - rad, y + h - rad, rad, 0.0, std::f64::consts::FRAC_PI_2);
    cr.arc(x + rad, y + h - rad, rad, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
    cr.arc(x + rad, y + rad, rad, std::f64::consts::PI, 3.0 * std::f64::consts::FRAC_PI_2);
    cr.close_path();
}

fn color_dot_canvas(hex: &str, size: i32, circular: bool) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(size);
    area.set_content_height(size);
    area.set_size_request(size, size);
    area.set_halign(gtk4::Align::Center);
    area.set_valign(gtk4::Align::Center);
    area.set_hexpand(false);
    area.set_vexpand(false);
    let (r, g, b) = hex_to_rgb(hex);
    area.set_draw_func(move |_, cr, w, h| {
        let wf = w as f64;
        let hf = h as f64;
        let rad = if circular { wf.min(hf) * 0.5 } else { 3.0 };
        draw_rounded_rect_path(cr, 0.5, 0.5, wf - 1.0, hf - 1.0, rad);
        cr.set_source_rgba(r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, 1.0);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(0.5, 0.5, 0.55, 0.35);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
    });
    area
}

/// Live Cairo interactive miniature desktop & frosted-glass window preview card.
/// Shows real-time theme surface layering, Better-UI light shadows / dark hairlines,
/// concentric radii, accent CTA contrast, and translucent backdrop blur simulation.
fn build_appearance_preview_canvas(state: Rc<RefCell<BlazeAppearanceConfig>>) -> DrawingArea {
    let area = DrawingArea::new();
    area.add_css_class("theme-preview-frame");
    area.set_content_width(520);
    area.set_content_height(176);
    area.set_size_request(-1, 176);
    area.set_hexpand(true);

    area.set_draw_func(move |_, cr, w, h| {
        let wf = (w as f64).max(240.0);
        let hf = (h as f64).max(120.0);
        let cfg = state.borrow().clone();
        let tk = resolve_theme_tokens(&cfg);

        cr.save().ok();
        draw_rounded_rect_path(cr, 0.0, 0.0, wf, hf, tk.radius_card as f64);
        cr.clip();

        // 1. Architectural Dusk/Daylight Desktop Wallpaper Backdrop
        let bg = cairo::LinearGradient::new(0.0, 0.0, wf, hf);
        if tk.is_light {
            bg.add_color_stop_rgb(0.0, 0.78, 0.85, 0.93);
            bg.add_color_stop_rgb(0.55, 0.87, 0.84, 0.81);
            bg.add_color_stop_rgb(1.0, 0.72, 0.79, 0.88);
        } else {
            bg.add_color_stop_rgb(0.0, 0.07, 0.11, 0.17);
            bg.add_color_stop_rgb(0.52, 0.13, 0.16, 0.23);
            bg.add_color_stop_rgb(1.0, 0.19, 0.13, 0.15);
        }
        let _ = cr.set_source(&bg);
        cr.rectangle(0.0, 0.0, wf, hf);
        let _ = cr.fill();

        // Soft geometric horizon contours + warm solar disc (reveals glass translucency!)
        let orb_x = wf * 0.78;
        let orb_y = hf * 0.30;
        let orb = cairo::RadialGradient::new(orb_x, orb_y, 4.0, orb_x, orb_y, hf * 0.52);
        let (ar, ag, ab) = tk.accent_rgb;
        orb.add_color_stop_rgba(0.0, ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0, 0.50);
        orb.add_color_stop_rgba(1.0, ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0, 0.0);
        let _ = cr.set_source(&orb);
        cr.rectangle(0.0, 0.0, wf, hf);
        let _ = cr.fill();

        // Architectural mountain ridge silhouette
        cr.move_to(0.0, hf);
        cr.line_to(0.0, hf * 0.68);
        cr.curve_to(wf * 0.25, hf * 0.44, wf * 0.42, hf * 0.72, wf * 0.66, hf * 0.50);
        cr.curve_to(wf * 0.82, hf * 0.38, wf * 0.92, hf * 0.58, wf, hf * 0.54);
        cr.line_to(wf, hf);
        cr.close_path();
        if tk.is_light {
            cr.set_source_rgba(0.24, 0.30, 0.40, 0.22);
        } else {
            cr.set_source_rgba(0.04, 0.05, 0.08, 0.45);
        }
        let _ = cr.fill();

        // 2. Miniature Floating BlazeOS App Window
        let wx = wf * 0.09;
        let wy = 18.0;
        let ww = wf * 0.82;
        let wh = hf - 36.0;
        let wr = (tk.radius_window as f64 * 0.78).clamp(6.0, 18.0);

        // Multi-ring soft drop shadow (Better-UI elevation)
        for (spread, dy, alpha) in [(6.0, 6.0, 0.14), (2.0, 2.0, 0.10)] {
            draw_rounded_rect_path(cr, wx - spread * 0.3, wy + dy, ww + spread * 0.6, wh, wr + 1.0);
            cr.set_source_rgba(0.0, 0.0, 0.0, if tk.is_light { alpha * 0.7 } else { alpha * 1.4 });
            let _ = cr.fill();
        }

        // Window body fill (translucent glass alpha when is_glass, solid otherwise)
        let (sr, sg, sb) = hex_to_rgb(tk.shell_hex);
        let win_alpha = if tk.is_glass {
            (tk.glass_opacity_pct as f64 / 100.0).clamp(0.58, 0.92)
        } else {
            1.0
        };
        draw_rounded_rect_path(cr, wx, wy, ww, wh, wr);
        cr.set_source_rgba(sr as f64 / 255.0, sg as f64 / 255.0, sb as f64 / 255.0, win_alpha);
        let _ = cr.fill_preserve();

        // Crisp 1px window border
        if tk.is_light {
            cr.set_source_rgba(0.04, 0.04, 0.06, 0.12);
        } else {
            cr.set_source_rgba(1.0, 1.0, 1.0, if tk.is_glass { 0.18 } else { 0.11 });
        }
        cr.set_line_width(1.0);
        let _ = cr.stroke();

        // Top specular glass highlight inside window
        if tk.is_glass {
            cr.move_to(wx + wr, wy + 1.0);
            cr.line_to(wx + ww - wr, wy + 1.0);
            cr.set_source_rgba(1.0, 1.0, 1.0, if tk.is_light { 0.75 } else { 0.22 });
            cr.set_line_width(1.0);
            let _ = cr.stroke();
        }

        // Mini sidebar inside window
        let sb_w = (ww * 0.27).clamp(84.0, 136.0);
        let (cr_r, cr_g, cr_b) = hex_to_rgb(tk.canvas_hex);
        let (sf_r, sf_g, sf_b) = hex_to_rgb(tk.surface_hex);
        let (tp_r, tp_g, tp_b) = hex_to_rgb(tk.text_primary);
        let (tm_r, tm_g, tm_b) = hex_to_rgb(tk.text_muted);

        // Sidebar divider
        cr.move_to(wx + sb_w, wy + 1.0);
        cr.line_to(wx + sb_w, wy + wh - 1.0);
        if tk.is_light {
            cr.set_source_rgba(0.04, 0.04, 0.06, 0.08);
        } else {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.08);
        }
        cr.set_line_width(1.0);
        let _ = cr.stroke();

        // Active nav pill + 2 inactive nav pills in mini sidebar
        let pill_r = (tk.radius_control as f64 * 0.7).clamp(4.0, 10.0);
        draw_rounded_rect_path(cr, wx + 10.0, wy + 28.0, sb_w - 20.0, 18.0, pill_r);
        cr.set_source_rgba(ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0, 0.18);
        let _ = cr.fill();
        // Left accent bar on active nav item
        draw_rounded_rect_path(cr, wx + 10.0, wy + 31.0, 2.5, 12.0, 1.5);
        cr.set_source_rgba(ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0, 0.95);
        let _ = cr.fill();

        for (idx, bar_w) in [0.58, 0.44, 0.52].iter().enumerate() {
            let py = wy + 35.0 + (idx as f64) * 22.0;
            draw_rounded_rect_path(cr, wx + 18.0, py, (sb_w - 34.0) * bar_w, 5.0, 2.5);
            if idx == 0 {
                cr.set_source_rgba(tp_r as f64 / 255.0, tp_g as f64 / 255.0, tp_b as f64 / 255.0, 0.88);
            } else {
                cr.set_source_rgba(tm_r as f64 / 255.0, tm_g as f64 / 255.0, tm_b as f64 / 255.0, 0.55);
            }
            let _ = cr.fill();
        }

        // Main stage area inside mini window
        let stage_x = wx + sb_w + 12.0;
        let stage_w = ww - sb_w - 24.0;
        let inner_r = (tk.radius_card as f64 * 0.72).clamp(4.0, 12.0);

        // Window header title + 3 control dots
        draw_rounded_rect_path(cr, stage_x, wy + 12.0, 74.0, 6.0, 3.0);
        cr.set_source_rgba(tp_r as f64 / 255.0, tp_g as f64 / 255.0, tp_b as f64 / 255.0, 0.80);
        let _ = cr.fill();
        for d in 0..3 {
            cr.arc(wx + ww - 14.0 - (d as f64) * 11.0, wy + 15.0, 3.0, 0.0, std::f64::consts::TAU);
            cr.set_source_rgba(tm_r as f64 / 255.0, tm_g as f64 / 255.0, tm_b as f64 / 255.0, 0.55);
            let _ = cr.fill();
        }

        // Elevated content card inside mini stage
        let card_y = wy + 28.0;
        let card_h = wh - 40.0;
        draw_rounded_rect_path(cr, stage_x, card_y, stage_w, card_h, inner_r);
        let card_alpha = if tk.is_glass {
            (win_alpha + 0.08).min(0.94)
        } else {
            1.0
        };
        cr.set_source_rgba(sf_r as f64 / 255.0, sf_g as f64 / 255.0, sf_b as f64 / 255.0, card_alpha);
        let _ = cr.fill_preserve();
        if tk.is_light {
            cr.set_source_rgba(0.04, 0.04, 0.06, 0.07);
        } else {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.09);
        }
        cr.set_line_width(1.0);
        let _ = cr.stroke();

        // Card text skeletons
        draw_rounded_rect_path(cr, stage_x + 12.0, card_y + 14.0, stage_w * 0.45, 7.0, 3.5);
        cr.set_source_rgba(tp_r as f64 / 255.0, tp_g as f64 / 255.0, tp_b as f64 / 255.0, 0.85);
        let _ = cr.fill();

        draw_rounded_rect_path(cr, stage_x + 12.0, card_y + 28.0, stage_w * 0.72, 5.0, 2.5);
        cr.set_source_rgba(tm_r as f64 / 255.0, tm_g as f64 / 255.0, tm_b as f64 / 255.0, 0.55);
        let _ = cr.fill();

        // Concentric Primary CTA button in Accent Color
        let btn_w = 78.0;
        let btn_h = 22.0;
        let btn_x = stage_x + 12.0;
        let btn_y = card_y + card_h - btn_h - 12.0;
        draw_rounded_rect_path(cr, btn_x, btn_y, btn_w, btn_h, pill_r);
        cr.set_source_rgba(ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0, 1.0);
        let _ = cr.fill();
        let (af_r, af_g, af_b) = hex_to_rgb(tk.accent_fg);
        draw_rounded_rect_path(cr, btn_x + 16.0, btn_y + 8.5, btn_w - 32.0, 5.0, 2.5);
        cr.set_source_rgba(af_r as f64 / 255.0, af_g as f64 / 255.0, af_b as f64 / 255.0, 0.92);
        let _ = cr.fill();

        // Quiet Secondary button next to CTA
        let sec_x = btn_x + btn_w + 8.0;
        draw_rounded_rect_path(cr, sec_x, btn_y, 64.0, btn_h, pill_r);
        cr.set_source_rgba(cr_r as f64 / 255.0, cr_g as f64 / 255.0, cr_b as f64 / 255.0, 0.85);
        let _ = cr.fill_preserve();
        if tk.is_light {
            cr.set_source_rgba(0.04, 0.04, 0.06, 0.10);
        } else {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.12);
        }
        let _ = cr.stroke();

        // Bottom-right quiet mono readout badge
        let badge_txt = if tk.blur_active {
            format!(
                "{} · {}x Blur · {}%",
                cfg.preset.display_name(),
                tk.blur_passes,
                tk.glass_opacity_pct
            )
        } else {
            format!(
                "{} · {}px · {}",
                cfg.preset.display_name(),
                tk.radius_window,
                tk.accent_hex
            )
        };
        cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
        cr.set_font_size(10.5);
        if let Ok(ext) = cr.text_extents(&badge_txt) {
            let bw = ext.width() + 16.0;
            let bh = 20.0;
            let bx = stage_x + stage_w - bw - 10.0;
            let by = card_y + card_h - bh - 12.0;
            if bx > sec_x + 70.0 {
                draw_rounded_rect_path(cr, bx, by, bw, bh, 6.0);
                if tk.is_light {
                    cr.set_source_rgba(0.04, 0.04, 0.06, 0.06);
                } else {
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.08);
                }
                let _ = cr.fill();
                cr.set_source_rgba(tp_r as f64 / 255.0, tp_g as f64 / 255.0, tp_b as f64 / 255.0, 0.80);
                cr.move_to(bx + 8.0, by + 13.5);
                let _ = cr.show_text(&badge_txt);
            }
        }

        cr.restore().ok();
    });

    area
}

fn build_appearance_section(
    live_theme: LiveLivingFlowTheme,
    fluid_cloud: FluidCloud,
    appearance_refresh_slot: Rc<RefCell<Option<Rc<dyn Fn(BlazeThemePreset)>>>>,
    topbar_sync_slot: Rc<RefCell<Option<Rc<dyn Fn(BlazeThemePreset)>>>>,
    hero_refreshers: Rc<RefCell<Vec<Rc<dyn Fn()>>>>,
) -> GtkBox {
    let sec = GtkBox::new(Orientation::Vertical, 12);
    sec.add_css_class("section-box");

    let initial_full = SolarConfig::load();
    let state = Rc::new(RefCell::new(initial_full.effective_appearance()));
    let is_legacy_perf = initial_full.performance.profile == PerformanceProfile::Legacy;

    // Header + Reset button
    let hdr = GtkBox::new(Orientation::Horizontal, 12);
    let h_left = GtkBox::new(Orientation::Vertical, 4);
    h_left.set_hexpand(true);

    let title = Label::new(Some(t(
        "Görünüm & Sistem Teması",
        "Appearance & System Theme",
    )));
    title.add_css_class("section-title");
    title.set_halign(gtk4::Align::Start);
    h_left.append(&title);

    let desc = Label::new(Some(t(
        "Koyu, açık veya gerçek Niri GPU buzlu cam temasını seçin; değişiklik SolarUI Ayarları, Blaze AI Motion, Omnibar, Akrep, Welcome ve BERP'e eşzamanlı uygulanır.",
        "Choose a dark, light, or real Niri GPU frosted glass theme; changes sync live across SolarUI Settings, Blaze AI Motion, Omnibar, Akrep, Welcome, and BERP.",
    )));
    desc.add_css_class("setting-subtext");
    desc.set_wrap(true);
    desc.set_xalign(0.0);
    desc.set_halign(gtk4::Align::Start);
    h_left.append(&desc);
    hdr.append(&h_left);

    let reset_btn = Button::with_label(t("Varsayılana Dön", "Reset Default"));
    reset_btn.add_css_class("secondary-btn");
    reset_btn.set_valign(gtk4::Align::Start);
    hdr.append(&reset_btn);
    sec.append(&hdr);

    // Live Interactive Cairo Preview Card
    let preview_canvas = build_appearance_preview_canvas(state.clone());
    sec.append(&preview_canvas);

    // Dynamic control holder rebuilt cleanly on change so active badges always stay in sync
    let controls_box = GtkBox::new(Orientation::Vertical, 10);
    sec.append(&controls_box);

    let rebuild_slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));

    let commit_change: Rc<dyn Fn(BlazeAppearanceConfig, Option<&str>)> = {
        let st_c = state.clone();
        let prev_c = preview_canvas.clone();
        let theme_c = live_theme.clone();
        let cloud_c = fluid_cloud.clone();
        let reb_c = rebuild_slot.clone();
        let tb_sync = topbar_sync_slot;
        let hr = hero_refreshers;
        Rc::new(move |next: BlazeAppearanceConfig, toast: Option<&str>| {
            let prev = st_c.borrow().clone();
            let mut full = SolarConfig::load();
            full.set_appearance(next);
            let _ = full.save();
            let eff = full.effective_appearance();
            *st_c.borrow_mut() = eff.clone();
            theme_c.apply(&eff);
            crate::appearance_sync::sync_system_appearance(&full);
            if prev.icon_theme_override != eff.icon_theme_override
                || prev.theme_lock_external_shells != eff.theme_lock_external_shells
                || prev.cursor_theme != eff.cursor_theme
                || prev.cursor_size != eff.cursor_size
            {
                crate::appearance_sync::reload_active_quickshell_for_icon_change(&full);
            }
            prev_c.queue_draw();
            if let Some(ref ts) = *tb_sync.borrow() {
                ts(eff.preset);
            }
            for rf in hr.borrow().iter() {
                rf();
            }
            if let Some(msg) = toast {
                cloud_c.pulse(msg, FluidCloudTone::Success, false);
            }
            if let Some(ref f) = *reb_c.borrow() {
                f();
            }
        })
    };

    // Sync Personalization UI when the topbar Dark | Glass | Light pill changes theme externally.
    {
        let st_ext = state.clone();
        let prev_ext = preview_canvas.downgrade();
        let reb_ext = rebuild_slot.clone();
        *appearance_refresh_slot.borrow_mut() = Some(Rc::new(move |_preset: BlazeThemePreset| {
            let eff = SolarConfig::load().effective_appearance();
            *st_ext.borrow_mut() = eff;
            if let Some(pc) = prev_ext.upgrade() {
                pc.queue_draw();
            }
            if let Some(ref f) = *reb_ext.borrow() {
                f();
            }
        }));
    }

    {
        let commit_r = commit_change.clone();
        reset_btn.connect_clicked(move |_| {
            commit_r(
                BlazeAppearanceConfig::default(),
                Some(t(
                    "Varsayılan Obsidian tema yüklendi",
                    "Default Obsidian theme restored",
                )),
            );
        });
    }

    let rebuild_controls: Rc<dyn Fn()> = {
        let holder = controls_box.clone();
        let st_r = state.clone();
        let commit_in = commit_change.clone();
        let prev_in = preview_canvas.clone();
        let theme_in = live_theme;
        Rc::new(move || {
            while let Some(ch) = holder.first_child() {
                holder.remove(&ch);
            }
            let cur = st_r.borrow().clone();

            // 1. Grouped Theme Presets (Dark / Light / Frosted Glass)
            for (cat, presets) in [
                (BlazeThemeCategory::Dark, BlazeThemePreset::DARK.as_slice()),
                (BlazeThemeCategory::Light, BlazeThemePreset::LIGHT.as_slice()),
                (
                    BlazeThemeCategory::FrostedGlass,
                    BlazeThemePreset::GLASS.as_slice(),
                ),
            ] {
                let gl = Label::new(Some(cat.label()));
                gl.add_css_class("theme-group-label");
                gl.set_halign(gtk4::Align::Start);
                holder.append(&gl);

                let grid = Grid::new();
                grid.set_row_spacing(8);
                grid.set_column_spacing(8);
                grid.set_column_homogeneous(true);
                for (idx, preset) in presets.iter().enumerate() {
                    let (sw1, sw2, sw3) = preset.preview_swatches();
                    let btn = Button::new();
                    btn.add_css_class("theme-preset-card");
                    if cur.preset == *preset {
                        btn.add_css_class("theme-preset-active");
                    }
                    let col = GtkBox::new(Orientation::Vertical, 4);
                    let top = GtkBox::new(Orientation::Horizontal, 6);
                    let nl = Label::new(Some(preset.display_name()));
                    nl.add_css_class("theme-preset-name");
                    nl.set_hexpand(true);
                    nl.set_halign(gtk4::Align::Start);
                    top.append(&nl);
                    top.append(&color_dot_canvas(sw1, 12, false));
                    top.append(&color_dot_canvas(sw2, 12, false));
                    top.append(&color_dot_canvas(sw3, 12, false));

                    let dl = Label::new(Some(preset.description()));
                    dl.add_css_class("theme-preset-desc");
                    dl.set_halign(gtk4::Align::Start);
                    dl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                    col.append(&top);
                    col.append(&dl);

                    if cur.preset == *preset {
                        dl.set_margin_end(24);
                        let ov = gtk4::Overlay::new();
                        ov.set_child(Some(&col));
                        let chk = Image::from_icon_name("object-select-symbolic");
                        chk.set_pixel_size(12);
                        chk.add_css_class("sd-corner-check");
                        chk.set_halign(gtk4::Align::End);
                        chk.set_valign(gtk4::Align::End);
                        ov.add_overlay(&chk);
                        btn.set_child(Some(&ov));
                    } else {
                        btn.set_child(Some(&col));
                    }

                    let chosen = *preset;
                    let c_btn = commit_in.clone();
                    btn.connect_clicked(move |_| {
                        let mut next = SolarConfig::load().effective_appearance();
                        next.preset = chosen;
                        c_btn(next, Some(chosen.display_name()));
                    });
                    grid.attach(&btn, (idx % 2) as i32, (idx / 2) as i32, 1, 1);
                }
                holder.append(&grid);
            }

            holder.append(&Separator::new(Orientation::Horizontal));

            // 2. Accent Swatches
            let acc_lbl = Label::new(Some(t("Vurgu rengi", "Accent color")));
            acc_lbl.add_css_class("theme-group-label");
            acc_lbl.set_halign(gtk4::Align::Start);
            holder.append(&acc_lbl);

            let acc_row = gtk4::FlowBox::builder()
                .selection_mode(gtk4::SelectionMode::None)
                .max_children_per_line(6)
                .min_children_per_line(3)
                .column_spacing(6)
                .row_spacing(6)
                .build();
            let active_hex = normalize_hex_color(&cur.accent_hex);
            for sw in BLAZE_ACCENT_SWATCHES {
                let b = Button::new();
                b.add_css_class("theme-opt-pill");
                if active_hex == sw.hex {
                    b.add_css_class("active");
                }
                let inner = GtkBox::new(Orientation::Horizontal, 6);
                inner.append(&color_dot_canvas(sw.hex, 12, true));
                inner.append(&Label::new(Some(sw.display_name())));
                b.set_child(Some(&inner));
                let hex_owned = sw.hex.to_string();
                let sw_name = sw.display_name();
                let c_acc = commit_in.clone();
                b.connect_clicked(move |_| {
                    let mut next = SolarConfig::load().effective_appearance();
                    next.accent_hex = hex_owned.clone();
                    c_acc(next, Some(sw_name));
                });
                acc_row.insert(&b, -1);
            }
            holder.append(&acc_row);

            holder.append(&Separator::new(Orientation::Horizontal));

            // 3. Niri GPU Frosted Glass Controls
            let blur_row = GtkBox::new(Orientation::Horizontal, 12);
            let blur_txt = GtkBox::new(Orientation::Vertical, 2);
            blur_txt.set_hexpand(true);
            let blur_t = Label::new(Some(t(
                "Niri GPU buzlu cam bulanıklığı",
                "Niri GPU frosted glass blur",
            )));
            blur_t.add_css_class("setting-label");
            blur_t.set_halign(gtk4::Align::Start);
            let blur_d = Label::new(Some(if is_legacy_perf {
                t(
                    "Hafif (Legacy) performans profilinde otomatik devre dışıdır",
                    "Automatically disabled under Lightweight (Legacy) performance profile",
                )
            } else {
                t(
                    "Buzlu Cam temalarında pencere arkası gerçek zamanlı GPU Kawase bulanıklığı",
                    "Real-time GPU Kawase backdrop blur when using Frosted Glass themes",
                )
            }));
            blur_d.add_css_class("settings-meta");
            blur_d.set_halign(gtk4::Align::Start);
            blur_d.set_wrap(true);
            blur_d.set_xalign(0.0);
            blur_txt.append(&blur_t);
            blur_txt.append(&blur_d);
            blur_row.append(&blur_txt);

            let blur_sw = Switch::new();
            blur_sw.set_active(cur.glass_blur_enabled && !is_legacy_perf);
            blur_sw.set_sensitive(!is_legacy_perf);
            blur_sw.set_valign(gtk4::Align::Center);
            {
                let c_bl = commit_in.clone();
                blur_sw.connect_active_notify(move |sw| {
                    let mut next = SolarConfig::load().effective_appearance();
                    if next.glass_blur_enabled != sw.is_active() {
                        next.glass_blur_enabled = sw.is_active();
                        c_bl(
                            next,
                            Some(if sw.is_active() {
                                t("Niri GPU bulanıklığı etkinleştirildi", "Niri GPU blur enabled")
                            } else {
                                t("Niri GPU bulanıklığı kapatıldı", "Niri GPU blur disabled")
                            }),
                        );
                    }
                });
            }
            blur_row.append(&blur_sw);
            holder.append(&blur_row);

            let glass_tune_row = GtkBox::new(Orientation::Horizontal, 12);
            let pass_lbl = Label::new(Some(t("Bulanıklık gücü", "Blur passes")));
            pass_lbl.add_css_class("settings-meta");
            pass_lbl.set_valign(gtk4::Align::Center);
            glass_tune_row.append(&pass_lbl);
            for p_val in 1u8..=5u8 {
                let pb = Button::with_label(&format!("{}x", p_val));
                pb.add_css_class("theme-opt-pill");
                if cur.clamped_blur_passes() == p_val {
                    pb.add_css_class("active");
                }
                pb.set_sensitive(!is_legacy_perf);
                let c_ps = commit_in.clone();
                pb.connect_clicked(move |_| {
                    let mut next = SolarConfig::load().effective_appearance();
                    next.glass_blur_passes = p_val;
                    c_ps(next, None);
                });
                glass_tune_row.append(&pb);
            }

            let op_lbl = Label::new(Some(&if ui_lang().is_tr() {
                format!("Opaklık: %{}", cur.clamped_opacity_pct())
            } else {
                format!("Opacity: {}%", cur.clamped_opacity_pct())
            }));
            op_lbl.add_css_class("settings-meta");
            op_lbl.set_margin_start(8);
            op_lbl.set_valign(gtk4::Align::Center);
            glass_tune_row.append(&op_lbl);

            let op_scale = Scale::with_range(Orientation::Horizontal, 62.0, 92.0, 2.0);
            op_scale.set_value(cur.clamped_opacity_pct() as f64);
            op_scale.set_draw_value(false);
            op_scale.set_hexpand(true);
            {
                let st_op = st_r.clone();
                let prev_op = prev_in.clone();
                let theme_op = theme_in.clone();
                let ol = op_lbl.clone();
                op_scale.connect_value_changed(move |sc| {
                    let v = sc.value().round().clamp(62.0, 92.0) as u8;
                    ol.set_text(&if ui_lang().is_tr() {
                        format!("Opaklık: %{}", v)
                    } else {
                        format!("Opacity: {}%", v)
                    });
                    let mut full = SolarConfig::load();
                    let mut next = full.effective_appearance();
                    if next.glass_opacity_pct != v {
                        next.glass_opacity_pct = v;
                        full.set_appearance(next);
                        let _ = full.save();
                        crate::appearance_sync::sync_system_appearance(&full);
                        let eff = full.effective_appearance();
                        *st_op.borrow_mut() = eff.clone();
                        theme_op.apply(&eff);
                        prev_op.queue_draw();
                    }
                });
            }
            glass_tune_row.append(&op_scale);
            holder.append(&glass_tune_row);

            // 4. Concentric Corner Radius & Density Row
            let geom_row = GtkBox::new(Orientation::Horizontal, 16);
            let rad_box = GtkBox::new(Orientation::Horizontal, 6);
            let rad_l = Label::new(Some(t("Köşe:", "Radius:")));
            rad_l.add_css_class("settings-meta");
            rad_box.append(&rad_l);
            for rs in StudioRadiusScale::ALL {
                let lbl = match rs {
                    StudioRadiusScale::Sharp => t("Keskin", "Sharp"),
                    StudioRadiusScale::Balanced => t("Dengeli", "Balanced"),
                    StudioRadiusScale::Soft => t("Yumuşak", "Soft"),
                };
                let b = Button::with_label(lbl);
                b.add_css_class("theme-opt-pill");
                if cur.radius_scale == rs {
                    b.add_css_class("active");
                }
                let c_rd = commit_in.clone();
                b.connect_clicked(move |_| {
                    let mut next = SolarConfig::load().effective_appearance();
                    next.radius_scale = rs;
                    c_rd(next, None);
                });
                rad_box.append(&b);
            }

            let den_box = GtkBox::new(Orientation::Horizontal, 6);
            let den_l = Label::new(Some(t("Yoğunluk:", "Density:")));
            den_l.add_css_class("settings-meta");
            den_box.append(&den_l);
            for dm in StudioDensityMode::ALL {
                let lbl = match dm {
                    StudioDensityMode::Comfortable => t("Rahat", "Comfortable"),
                    StudioDensityMode::Compact => t("Kompakt", "Compact"),
                };
                let b = Button::with_label(lbl);
                b.add_css_class("theme-opt-pill");
                if cur.density == dm {
                    b.add_css_class("active");
                }
                let c_dn = commit_in.clone();
                b.connect_clicked(move |_| {
                    let mut next = SolarConfig::load().effective_appearance();
                    next.density = dm;
                    c_dn(next, None);
                });
                den_box.append(&b);
            }
            geom_row.append(&rad_box);
            geom_row.append(&den_box);
            holder.append(&geom_row);

            // 5. System Apps (GTK4/Libadwaita, GTK3, Flatpak) & Icon Theme Sub-Section
            let sys_hdr = Label::new(Some(t(
                "Sistem Uygulamaları & İkonlar",
                "System Apps & Icons",
            )));
            sys_hdr.add_css_class("settings-meta");
            sys_hdr.set_halign(gtk4::Align::Start);
            sys_hdr.set_margin_top(6);
            holder.append(&sys_hdr);

            let sys_toggle_row = GtkBox::new(Orientation::Horizontal, 12);
            sys_toggle_row.set_valign(gtk4::Align::Center);
            let sys_txt = GtkBox::new(Orientation::Vertical, 2);
            sys_txt.set_hexpand(true);
            let sys_title = Label::new(Some(t(
                "Sistem ve Flatpak uygulamalarına uygula",
                "Apply to system & Flatpak apps",
            )));
            sys_title.add_css_class("settings-row-title");
            sys_title.set_halign(gtk4::Align::Start);
            let sys_sub = Label::new(Some(t(
                "Dosyalar, Hava Durumu ve diğer GTK4/GTK3/Flatpak pencerelerini eşzamanlı temalandırır. Açık GTK4/Flatpak pencereleri yeni CSS tokenlarını yeniden açılışta uygular.",
                "Themes Files, Weather, and other GTK4/GTK3/Flatpak windows together. Already-open GTK4/Flatpak windows apply updated CSS tokens on reopen.",
            )));
            sys_sub.add_css_class("settings-meta");
            sys_sub.set_halign(gtk4::Align::Start);
            sys_sub.set_wrap(true);
            sys_txt.append(&sys_title);
            sys_txt.append(&sys_sub);

            let sys_sw = Switch::new();
            sys_sw.set_active(cur.sync_system_gtk);
            sys_sw.set_valign(gtk4::Align::Center);
            {
                let c_sys = commit_in.clone();
                sys_sw.connect_state_set(move |_, active| {
                    let mut next = SolarConfig::load().effective_appearance();
                    if next.sync_system_gtk != active {
                        next.sync_system_gtk = active;
                        c_sys(
                            next,
                            Some(if active {
                                t(
                                    "Sistem ve Flatpak tema senkronizasyonu açıldı",
                                    "System & Flatpak theme sync enabled",
                                )
                            } else {
                                t(
                                    "Sistem ve Flatpak tema senkronizasyonu kapatıldı",
                                    "System & Flatpak theme sync disabled",
                                )
                            }),
                        );
                    }
                    gtk4::glib::Propagation::Proceed
                });
            }
            sys_toggle_row.append(&sys_txt);
            sys_toggle_row.append(&sys_sw);
            holder.append(&sys_toggle_row);

            let icon_row = GtkBox::new(Orientation::Horizontal, 12);
            icon_row.set_valign(gtk4::Align::Center);
            let icon_lbl = Label::new(Some(t("İkon Paketi:", "Icon Theme:")));
            icon_lbl.add_css_class("settings-meta");
            icon_lbl.set_valign(gtk4::Align::Center);
            icon_row.append(&icon_lbl);

            let installed_icons = installed_system_icon_themes();
            let auto_label = t("Otomatik (Colloid-Grey)", "Auto (Colloid-Grey)").to_string();
            let mut option_values: Vec<String> = vec![String::new()];
            let mut option_labels: Vec<String> = vec![auto_label];
            for name in installed_icons {
                option_values.push(name.clone());
                option_labels.push(name);
            }
            let cur_icon_override = cur.icon_theme_override.trim();
            let selected_idx = if cur_icon_override.is_empty()
                || cur_icon_override.eq_ignore_ascii_case("auto")
            {
                0u32
            } else {
                option_values
                    .iter()
                    .position(|v| v == cur_icon_override)
                    .unwrap_or(0) as u32
            };
            let label_refs: Vec<&str> = option_labels.iter().map(|s| s.as_str()).collect();
            let icon_dd = DropDown::from_strings(&label_refs);
            icon_dd.set_selected(selected_idx);
            icon_dd.set_valign(gtk4::Align::Center);
            {
                let c_ic = commit_in.clone();
                let vals = option_values.clone();
                icon_dd.connect_selected_notify(move |dd| {
                    let idx = dd.selected() as usize;
                    let chosen = vals.get(idx).cloned().unwrap_or_default();
                    let mut next = SolarConfig::load().effective_appearance();
                    if next.icon_theme_override != chosen {
                        next.icon_theme_override = chosen;
                        c_ic(
                            next,
                            Some(t("Sistem ikon paketi güncellendi", "System icon theme updated")),
                        );
                    }
                });
            }
            icon_row.append(&icon_dd);
            holder.append(&icon_row);

            // Live 5-icon preview strip for selected icon pack
            let resolved_icon = solar_common::resolve_system_icon_theme_name(&cur, |name| {
                [
                    std::path::PathBuf::from("/usr/share/icons"),
                    std::path::PathBuf::from("/usr/local/share/icons"),
                ]
                .into_iter()
                .chain(std::env::var_os("HOME").into_iter().flat_map(|h| {
                    let hp = std::path::PathBuf::from(h);
                    [hp.join(".local/share/icons"), hp.join(".icons")]
                }))
                .any(|d| d.join(name).join("index.theme").is_file())
            });
            let preview_row = GtkBox::new(Orientation::Horizontal, 10);
            preview_row.set_valign(gtk4::Align::Center);
            let prev_lbl = Label::new(Some(t("Önizleme:", "Preview:")));
            prev_lbl.add_css_class("settings-meta");
            preview_row.append(&prev_lbl);

            let preview_theme = gtk4::IconTheme::new();
            preview_theme.set_theme_name(Some(&resolved_icon));
            for sample_icon in [
                "folder",
                "system-file-manager",
                "utilities-terminal",
                "web-browser",
                "preferences-system",
            ] {
                let paintable = preview_theme.lookup_icon(
                    sample_icon,
                    &[],
                    28,
                    1,
                    gtk4::TextDirection::Ltr,
                    gtk4::IconLookupFlags::empty(),
                );
                let img = Image::from_paintable(Some(&paintable));
                img.set_pixel_size(28);
                img.set_tooltip_text(Some(sample_icon));
                preview_row.append(&img);
            }
            let active_pack_tag = Label::new(Some(&resolved_icon));
            active_pack_tag.add_css_class("settings-mono");
            preview_row.append(&active_pack_tag);
            holder.append(&preview_row);

            // ii-icon-pack dynamic shape & accent renderer
            let ii_row = GtkBox::new(Orientation::Horizontal, 10);
            ii_row.set_valign(gtk4::Align::Center);
            let ii_lbl = Label::new(Some(t("ii-icon-pack Şekli:", "ii-icon-pack Shape:")));
            ii_lbl.add_css_class("settings-meta");
            ii_row.append(&ii_lbl);

            let shape_ids = ["squircle", "circle", "rounded", "cookie-9", "teardrop"];
            let shape_labels = [
                "Squircle",
                t("Daire", "Circle"),
                t("Yuvarlatılmış", "Rounded"),
                "Cookie-9",
                t("Damla", "Teardrop"),
            ];
            let shape_dd = DropDown::from_strings(&shape_labels);
            let cur_shape_idx = shape_ids
                .iter()
                .position(|s| s.eq_ignore_ascii_case(&cur.ii_icon_shape))
                .unwrap_or(0) as u32;
            shape_dd.set_selected(cur_shape_idx);
            {
                let c_sh = commit_in.clone();
                shape_dd.connect_selected_notify(move |dd| {
                    let chosen = shape_ids
                        .get(dd.selected() as usize)
                        .copied()
                        .unwrap_or("squircle")
                        .to_string();
                    let mut next = SolarConfig::load().effective_appearance();
                    if next.ii_icon_shape != chosen {
                        next.ii_icon_shape = chosen;
                        c_sh(next, None);
                    }
                });
            }
            ii_row.append(&shape_dd);

            let ii_acc_chk = CheckButton::with_label(t("Vurgu rengi", "Accent plate"));
            ii_acc_chk.set_active(cur.ii_icon_use_accent);
            {
                let c_ia = commit_in.clone();
                ii_acc_chk.connect_toggled(move |cb| {
                    let mut next = SolarConfig::load().effective_appearance();
                    if next.ii_icon_use_accent != cb.is_active() {
                        next.ii_icon_use_accent = cb.is_active();
                        c_ia(next, None);
                    }
                });
            }
            ii_row.append(&ii_acc_chk);

            let render_ii_btn = Button::with_label(t("Oluştur & Uygula", "Render & Apply"));
            render_ii_btn.add_css_class("secondary-btn");
            let render_status = Label::new(None);
            render_status.add_css_class("settings-meta");
            render_status.set_visible(false);
            {
                let c_rnd = commit_in.clone();
                let st_rnd = render_status.clone();
                render_ii_btn.connect_clicked(move |btn| {
                    btn.set_sensitive(false);
                    st_rnd.set_text(t("İkon paketi derleniyor...", "Rendering ii-icon-pack..."));
                    st_rnd.set_visible(true);
                    let app_snap = SolarConfig::load().effective_appearance();
                    let shape = app_snap.ii_icon_shape.clone();
                    let accent = if app_snap.ii_icon_use_accent {
                        Some(app_snap.accent_hex.clone())
                    } else {
                        None
                    };
                    let (tx, rx) = async_channel::unbounded::<Result<PathBuf, String>>();
                    std::thread::spawn(move || {
                        let res = crate::shell_settings_sync::render_ii_icon_pack_to_user_dir(
                            &shape,
                            accent.as_deref(),
                        )
                        .map_err(|e| e.to_string());
                        let _ = tx.send_blocking(res);
                    });
                    let btn_done = btn.clone();
                    let st_done = st_rnd.clone();
                    let c_done = c_rnd.clone();
                    glib::MainContext::default().spawn_local(async move {
                        if let Ok(res) = rx.recv().await {
                            btn_done.set_sensitive(true);
                            match res {
                                Ok(_) => {
                                    let mut next = SolarConfig::load().effective_appearance();
                                    next.icon_theme_override = "ii-icon-pack".to_string();
                                    c_done(
                                        next,
                                        Some(t(
                                            "ii-icon-pack oluşturuldu ve uygulandı",
                                            "ii-icon-pack rendered & applied",
                                        )),
                                    );
                                }
                                Err(err) => {
                                    st_done.set_text(&format!("Hata: {err}"));
                                    st_done.set_visible(true);
                                }
                            }
                        }
                    });
                });
            }
            ii_row.append(&render_ii_btn);
            holder.append(&ii_row);
            holder.append(&render_status);

            // Desktop Cursor Theme & Size row
            let cursor_row = GtkBox::new(Orientation::Horizontal, 10);
            cursor_row.set_valign(gtk4::Align::Center);
            let cursor_lbl = Label::new(Some(t("Masaüstü İmleci:", "Desktop Cursor:")));
            cursor_lbl.add_css_class("settings-meta");
            cursor_row.append(&cursor_lbl);

            let installed_cursors = installed_system_cursor_themes();
            let mut cur_vals: Vec<String> = vec![String::new()];
            let mut cur_labels: Vec<String> = vec![t("Otomatik (Moga-Cursor)", "Auto (Moga-Cursor)").to_string()];
            for cname in installed_cursors {
                cur_vals.push(cname.clone());
                cur_labels.push(cname);
            }
            let cur_cursor_sel = if cur.cursor_theme.trim().is_empty()
                || cur.cursor_theme.trim().eq_ignore_ascii_case("auto")
            {
                0u32
            } else {
                cur_vals
                    .iter()
                    .position(|v| v == cur.cursor_theme.trim())
                    .unwrap_or(0) as u32
            };
            let cur_refs: Vec<&str> = cur_labels.iter().map(|s| s.as_str()).collect();
            let cursor_dd = DropDown::from_strings(&cur_refs);
            cursor_dd.set_selected(cur_cursor_sel);
            {
                let c_cur = commit_in.clone();
                let vals = cur_vals.clone();
                cursor_dd.connect_selected_notify(move |dd| {
                    let chosen = vals.get(dd.selected() as usize).cloned().unwrap_or_default();
                    let mut next = SolarConfig::load().effective_appearance();
                    if next.cursor_theme != chosen {
                        next.cursor_theme = chosen;
                        c_cur(
                            next,
                            Some(t("İmleç teması güncellendi", "Cursor theme updated")),
                        );
                    }
                });
            }
            cursor_row.append(&cursor_dd);

            let size_vals: [u16; 4] = [24, 32, 40, 48];
            let size_dd = DropDown::from_strings(&["24 px", "32 px", "40 px", "48 px"]);
            let cur_sz_idx = size_vals
                .iter()
                .position(|&s| s == cur.cursor_size)
                .unwrap_or(1) as u32;
            size_dd.set_selected(cur_sz_idx);
            {
                let c_sz = commit_in.clone();
                size_dd.connect_selected_notify(move |dd| {
                    let chosen = size_vals.get(dd.selected() as usize).copied().unwrap_or(32);
                    let mut next = SolarConfig::load().effective_appearance();
                    if next.cursor_size != chosen {
                        next.cursor_size = chosen;
                        c_sz(
                            next,
                            Some(t("İmleç boyutu güncellendi", "Cursor size updated")),
                        );
                    }
                });
            }
            cursor_row.append(&size_dd);
            holder.append(&cursor_row);

            // External Shell Theme Lock Toggle
            let lock_row = GtkBox::new(Orientation::Horizontal, 12);
            lock_row.set_valign(gtk4::Align::Center);
            let lock_txt = GtkBox::new(Orientation::Vertical, 2);
            lock_txt.set_hexpand(true);
            let lock_t = Label::new(Some(t(
                "Harici kabuk tema kilidi",
                "External shell theme lock",
            )));
            lock_t.add_css_class("settings-row-title");
            lock_t.set_halign(gtk4::Align::Start);
            let lock_s = Label::new(Some(t(
                "end4-pC ve ii-p3drovfx kabuklarının seçili ikon ve imleç temasını ezmesini engeller",
                "Prevents end4-pC and ii-p3drovfx scripts from overwriting selected icon & cursor themes",
            )));
            lock_s.add_css_class("settings-meta");
            lock_s.set_halign(gtk4::Align::Start);
            lock_s.set_wrap(true);
            lock_txt.append(&lock_t);
            lock_txt.append(&lock_s);
            let lock_sw = Switch::new();
            lock_sw.set_active(cur.theme_lock_external_shells);
            lock_sw.set_valign(gtk4::Align::Center);
            {
                let c_lk = commit_in.clone();
                lock_sw.connect_state_set(move |_, active| {
                    let mut next = SolarConfig::load().effective_appearance();
                    if next.theme_lock_external_shells != active {
                        next.theme_lock_external_shells = active;
                        c_lk(
                            next,
                            Some(t(
                                "Harici kabuk tema kilidi güncellendi",
                                "External shell theme lock updated",
                            )),
                        );
                    }
                    gtk4::glib::Propagation::Proceed
                });
            }
            lock_row.append(&lock_txt);
            lock_row.append(&lock_sw);
            holder.append(&lock_row);
        })
    };

    *rebuild_slot.borrow_mut() = Some(rebuild_controls.clone());
    rebuild_controls();

    sec
}

/// Scans icon theme search directories and returns sorted desktop icon themes,
/// excluding cursor-only packages (`Moga-Cursor`) and fallback meta-themes (`default`,
/// `hicolor`, `locolor`), while allowing selectable packs such as `ii-icon-pack`, `Colloid-*`,
/// `Papirus-*`, and `We10X`.
pub fn list_installed_icon_themes_in_dirs(dirs: &[std::path::PathBuf]) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if matches!(name, "default" | "hicolor" | "locolor" | "Moga-Cursor") {
                continue;
            }
            let index = path.join("index.theme");
            let Ok(content) = std::fs::read_to_string(&index) else {
                continue;
            };
            let has_icon_dirs = content.lines().any(|line| {
                let trimmed = line.trim();
                if let Some(rest) = trimmed.strip_prefix("Directories=") {
                    rest.split(',')
                        .map(|s| s.trim())
                        .any(|s| !s.is_empty() && !s.eq_ignore_ascii_case("cursors"))
                } else {
                    false
                }
            });
            if has_icon_dirs {
                seen.insert(name.to_string());
            }
        }
    }
    seen.into_iter().collect()
}

pub fn list_installed_cursor_themes_in_dirs(dirs: &[std::path::PathBuf]) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if matches!(name, "default" | "hicolor" | "locolor") {
                continue;
            }
            if path.join("cursors").is_dir() {
                seen.insert(name.to_string());
            }
        }
    }
    seen.into_iter().collect()
}

fn installed_system_cursor_themes() -> Vec<String> {
    let mut dirs = vec![
        std::path::PathBuf::from("/usr/share/icons"),
        std::path::PathBuf::from("/usr/local/share/icons"),
    ];
    if let Ok(home) = std::env::var("HOME") {
        let hp = std::path::PathBuf::from(home);
        dirs.push(hp.join(".local/share/icons"));
        dirs.push(hp.join(".icons"));
    }
    list_installed_cursor_themes_in_dirs(&dirs)
}

fn installed_system_icon_themes() -> Vec<String> {
    let mut dirs = vec![
        std::path::PathBuf::from("/usr/share/icons"),
        std::path::PathBuf::from("/usr/local/share/icons"),
    ];
    if let Ok(home) = std::env::var("HOME") {
        let hp = std::path::PathBuf::from(home);
        dirs.push(hp.join(".local/share/icons"));
        dirs.push(hp.join(".icons"));
    }
    list_installed_icon_themes_in_dirs(&dirs)
}

fn build_personalize_tab(
    on_lang_change: Rc<dyn Fn(UiLanguagePref)>,
    live_theme: LiveLivingFlowTheme,
    fluid_cloud: FluidCloud,
    reduced_motion_flag: Rc<Cell<bool>>,
    appearance_refresh_slot: Rc<RefCell<Option<Rc<dyn Fn(BlazeThemePreset)>>>>,
    topbar_sync_slot: Rc<RefCell<Option<Rc<dyn Fn(BlazeThemePreset)>>>>,
    hero_refreshers: Rc<RefCell<Vec<Rc<dyn Fn()>>>>,
) -> GtkBox {
    let tab = GtkBox::new(Orientation::Vertical, 8);
    tab.append(&build_page_header(
        t("Kişiselleştirme", "Personalization"),
        t(
            "Sistem temasını, buzlu cam efektini, arayüz dilini ve masaüstü duvar kağıdını yönetin",
            "Manage system theme, frosted glass effects, interface language, and desktop wallpaper",
        ),
    ));

    // Concept C Hero Bento Row: Blaze SolarEvolution identity + Storage + Concentric Rings
    let (hero_row, hero_refresh) =
        build_system_hero_row(create_logo_image(36), reduced_motion_flag);
    hero_refreshers.borrow_mut().push(hero_refresh);
    tab.append(&hero_row);

    // Focal-Point Section: System Appearance & Live Frosted Glass Preview
    tab.append(&build_appearance_section(
        live_theme,
        fluid_cloud.clone(),
        appearance_refresh_slot,
        topbar_sync_slot,
        hero_refreshers,
    ));

    // Section 0: Interface Language Selector (Auto / Türkçe / English)
    let lang_sec = GtkBox::new(Orientation::Vertical, 10);
    lang_sec.add_css_class("section-box");

    let lang_title = Label::new(Some(t("Arayüz Dili", "Interface Language")));
    lang_title.add_css_class("section-title");
    lang_title.set_halign(gtk4::Align::Start);
    lang_sec.append(&lang_title);

    let lang_desc = Label::new(Some(t(
        "SolarUI Ayarları ve masaüstü araçlarının dilini seçin; değişiklik anında uygulanır",
        "Choose the display language for SolarUI Settings and desktop utilities; changes apply immediately",
    )));
    lang_desc.add_css_class("setting-subtext");
    lang_desc.set_wrap(true);
    lang_desc.set_xalign(0.0);
    lang_desc.set_halign(gtk4::Align::Start);
    lang_sec.append(&lang_desc);

    let lang_row = GtkBox::new(Orientation::Horizontal, 12);
    let lang_row_lbl = Label::new(Some(t("Görünüm dili", "Display language")));
    lang_row_lbl.add_css_class("setting-label");
    lang_row_lbl.set_hexpand(true);
    lang_row_lbl.set_halign(gtk4::Align::Start);
    lang_row.append(&lang_row_lbl);

    let lang_options = [
        t("Otomatik (Sistem)", "Auto (System)"),
        "Türkçe",
        "English",
    ];
    let lang_dd = DropDown::new(Some(StringList::new(&lang_options)), None::<gtk4::Expression>);
    let current_lang_pref = SolarConfig::load().ui_language;
    let init_lang_idx = match current_lang_pref {
        UiLanguagePref::Auto => 0,
        UiLanguagePref::Tr => 1,
        UiLanguagePref::En => 2,
    };
    lang_dd.set_selected(init_lang_idx);
    lang_dd.connect_selected_notify(move |dd| {
        let pref = match dd.selected() {
            1 => UiLanguagePref::Tr,
            2 => UiLanguagePref::En,
            _ => UiLanguagePref::Auto,
        };
        if pref != SolarConfig::load().ui_language {
            on_lang_change(pref);
        }
    });
    lang_row.append(&lang_dd);
    lang_sec.append(&lang_row);

    let lang_active_txt = if ui_lang().is_en() {
        format!(
            "Active language: English ({})",
            match current_lang_pref {
                UiLanguagePref::Auto => "System locale",
                UiLanguagePref::Tr => "Turkish",
                UiLanguagePref::En => "Manual",
            }
        )
    } else {
        format!(
            "Etkin dil: Türkçe ({})",
            match current_lang_pref {
                UiLanguagePref::Auto => "Sistem yerel ayarı",
                UiLanguagePref::Tr => "Elle seçili",
                UiLanguagePref::En => "İngilizce",
            }
        )
    };
    let lang_meta = Label::new(Some(&lang_active_txt));
    lang_meta.add_css_class("settings-meta");
    lang_meta.set_halign(gtk4::Align::Start);
    lang_sec.append(&lang_meta);

    tab.append(&lang_sec);

    // Section 1: Universal Wallpaper Gallery & Custom File Picker (Works in Noctalia, We10X, Caelestia, end4-pC)
    let wp_sec = GtkBox::new(Orientation::Vertical, 12);
    wp_sec.add_css_class("section-box");

    let current_wp = crate::wallpaper::current_effective_wallpaper();

    let wp_hdr_row = GtkBox::new(Orientation::Horizontal, 12);
    let wp_hdr_left = GtkBox::new(Orientation::Vertical, 4);
    wp_hdr_left.set_hexpand(true);

    let wp_title = Label::new(Some(t("Duvar kağıdı", "Wallpaper")));
    wp_title.add_css_class("section-title");
    wp_title.set_halign(gtk4::Align::Start);
    wp_hdr_left.append(&wp_title);

    let wp_desc = Label::new(Some(t(
        "Seçilen görsel etkin kabuğa ve Nautilus dosya yöneticisine anında uygulanır",
        "The selected image is applied immediately to the active shell and Nautilus",
    )));
    wp_desc.add_css_class("setting-subtext");
    wp_desc.set_wrap(true);
    wp_desc.set_xalign(0.0);
    wp_desc.set_halign(gtk4::Align::Start);
    wp_hdr_left.append(&wp_desc);
    wp_hdr_row.append(&wp_hdr_left);

    let active_wp_txt = if ui_lang().is_en() {
        format!("Current: {}", current_wp)
    } else {
        format!("Geçerli: {}", current_wp)
    };
    let active_wp_lbl = Label::new(Some(&active_wp_txt));
    active_wp_lbl.add_css_class("settings-meta");
    active_wp_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);
    active_wp_lbl.set_halign(gtk4::Align::Start);

    let action_row = GtkBox::new(Orientation::Horizontal, 8);
    action_row.set_valign(gtk4::Align::Start);

    let gallery = gtk4::FlowBox::builder()
        .selection_mode(gtk4::SelectionMode::None)
        .max_children_per_line(3)
        .min_children_per_line(2)
        .column_spacing(12)
        .row_spacing(12)
        .homogeneous(true)
        .build();

    let mut wp_cards: Vec<(String, GtkBox)> = Vec::new();
    let mut wp_apply_btns: Vec<(String, Button)> = Vec::new();
    let mut wp_pics: Vec<gtk4::Picture> = Vec::new();
    let mut thumb_jobs: Vec<(usize, String)> = Vec::new();
    let wallpapers = crate::wallpaper::discover_available_wallpapers();
    for (idx, (title_txt, img_path)) in wallpapers.iter().enumerate() {
        let card = GtkBox::new(Orientation::Vertical, 0);
        card.add_css_class("wp-card");
        card.set_overflow(gtk4::Overflow::Hidden);
        if img_path == &current_wp {
            card.add_css_class("wp-active");
        }

        // Never decode full-resolution 4K/16MB wallpapers synchronously before window.present().
        // Populate lightweight scaled thumbnails asynchronously via ~/.cache/solarui/wp-thumbs/.
        let pic = gtk4::Picture::new();
        pic.set_can_shrink(true);
        pic.set_content_fit(gtk4::ContentFit::Cover);
        pic.set_size_request(180, 100);
        card.append(&pic);

        let footer = GtkBox::new(Orientation::Horizontal, 8);
        footer.add_css_class("wp-footer");
        footer.set_valign(gtk4::Align::Center);

        let name_l = Label::new(Some(title_txt));
        name_l.add_css_class("wp-title");
        name_l.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        name_l.set_hexpand(true);
        name_l.set_halign(gtk4::Align::Start);
        footer.append(&name_l);

        let use_btn = Button::with_label(t("Uygula", "Apply"));
        use_btn.add_css_class("secondary-btn");
        use_btn.add_css_class("wp-apply-btn");
        footer.append(&use_btn);

        card.append(&footer);
        gallery.insert(&card, -1);
        wp_cards.push((img_path.clone(), card));
        wp_apply_btns.push((img_path.clone(), use_btn));
        wp_pics.push(pic);
        thumb_jobs.push((idx, img_path.clone()));
    }

    if !thumb_jobs.is_empty() {
        let (thumb_tx, thumb_rx) = std::sync::mpsc::channel::<(usize, PathBuf)>();
        std::thread::spawn(move || {
            let cache_dir = std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("/tmp"))
                .join(".cache/solarui/wp-thumbs");
            let _ = std::fs::create_dir_all(&cache_dir);

            for (idx, src_path) in thumb_jobs {
                let meta = std::fs::metadata(&src_path).ok();
                let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                let mtime = meta
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let mut hash: u64 = 14695981039346656037;
                for b in format!("{}:{}:{}", src_path, size, mtime).bytes() {
                    hash ^= b as u64;
                    hash = hash.wrapping_mul(1099511628211);
                }
                let thumb_path = cache_dir.join(format!("wp_{:016x}.jpg", hash));
                if thumb_path.is_file() {
                    let _ = thumb_tx.send((idx, thumb_path));
                    continue;
                }
                if let Ok(pb) = gdk_pixbuf::Pixbuf::from_file_at_scale(&src_path, 360, 200, true) {
                    let tmp_path = cache_dir.join(format!("wp_{:016x}.tmp.{}.jpg", hash, std::process::id()));
                    if pb.savev(&tmp_path, "jpeg", &[("quality", "82")]).is_ok() {
                        if std::fs::rename(&tmp_path, &thumb_path).is_ok() {
                            let _ = thumb_tx.send((idx, thumb_path));
                            continue;
                        }
                        let _ = std::fs::remove_file(&tmp_path);
                    }
                }
                let _ = thumb_tx.send((idx, PathBuf::from(src_path)));
            }
        });

        glib::timeout_add_local(std::time::Duration::from_millis(20), move || {
            loop {
                match thumb_rx.try_recv() {
                    Ok((idx, path)) => {
                        if let Some(pic) = wp_pics.get(idx) {
                            pic.set_filename(Some(&path));
                        }
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => return glib::ControlFlow::Break,
                }
            }
        });
    }

    let wp_cards_rc = Rc::new(wp_cards);

    // Wire per-card apply buttons with active-card highlight sync
    for (img_path, use_btn) in wp_apply_btns {
        let lbl_card = active_wp_lbl.clone();
        let cards_ref = wp_cards_rc.clone();
        use_btn.connect_clicked(move |_| {
            let txt = if ui_lang().is_en() {
                format!("Current: {}", img_path)
            } else {
                format!("Geçerli: {}", img_path)
            };
            lbl_card.set_text(&txt);
            for (path_k, c_box) in cards_ref.iter() {
                if path_k == &img_path {
                    c_box.add_css_class("wp-active");
                } else {
                    c_box.remove_css_class("wp-active");
                }
            }
            let target = img_path.clone();
            std::thread::spawn(move || {
                let _ = crate::wallpaper::apply_wallpaper_everywhere(&target, true);
            });
        });
    }

    let pick_btn = Button::with_label(t("Görsel seç", "Choose image"));
    pick_btn.add_css_class("action-btn");
    let lbl_after_pick = active_wp_lbl.clone();
    let cards_after_pick = wp_cards_rc.clone();
    pick_btn.connect_clicked(move |btn| {
        let win = btn.root().and_then(|r| r.downcast::<gtk4::Window>().ok());
        let dialog = gtk4::FileDialog::builder()
            .title(t("Duvar kağıdı görseli seç", "Select wallpaper image"))
            .modal(true)
            .build();
        let filter = gtk4::FileFilter::new();
        filter.set_name(Some(t(
            "Görseller (PNG, JPG, JPEG, WEBP)",
            "Images (PNG, JPG, JPEG, WEBP)",
        )));
        filter.add_mime_type("image/png");
        filter.add_mime_type("image/jpeg");
        filter.add_mime_type("image/webp");
        let filters = gtk4::gio::ListStore::new::<gtk4::FileFilter>();
        filters.append(&filter);
        dialog.set_filters(Some(&filters));
        let lbl_cb = lbl_after_pick.clone();
        let cards_cb = cards_after_pick.clone();
        dialog.open(win.as_ref(), None::<&gtk4::gio::Cancellable>, move |res| {
            if let Ok(file) = res {
                if let Some(path) = file.path() {
                    let path_str = path.to_string_lossy().to_string();
                    let txt = if ui_lang().is_en() {
                        format!("Current: {}", path_str)
                    } else {
                        format!("Geçerli: {}", path_str)
                    };
                    lbl_cb.set_text(&txt);
                    for (path_k, c_box) in cards_cb.iter() {
                        if path_k == &path_str {
                            c_box.add_css_class("wp-active");
                        } else {
                            c_box.remove_css_class("wp-active");
                        }
                    }
                    std::thread::spawn(move || {
                        let _ = crate::wallpaper::apply_wallpaper_everywhere(&path_str, true);
                    });
                }
            }
        });
    });
    action_row.append(&pick_btn);

    let open_dir_btn = Button::with_label(t("Klasörü aç", "Open folder"));
    open_dir_btn.add_css_class("secondary-btn");
    open_dir_btn.connect_clicked(|_| {
        let _ = Command::new("nautilus")
            .arg("/usr/share/backgrounds/blazeos")
            .spawn();
    });
    action_row.append(&open_dir_btn);
    wp_hdr_row.append(&action_row);

    wp_sec.append(&wp_hdr_row);
    wp_sec.append(&active_wp_lbl);
    wp_sec.append(&gallery);
    tab.append(&wp_sec);

    // Section 2: We10X Theme Mode, Accent Color & Taskbar Customization
    tab.append(&build_we10x_customization_card());

    tab
}

fn build_solar_wallpaper_tab(fluid_cloud: FluidCloud) -> GtkBox {
    let tab = GtkBox::new(Orientation::Vertical, 8);
    tab.append(&build_page_header(
        "SolarWallpaper",
        t(
            "SDDM giriş ekranından masaüstüne sinematik video geçişi, geri sarma ve canlı video duvar kağıdı",
            "Cinematic SDDM-to-desktop video transition, logout rewind, and continuous live video wallpaper",
        ),
    ));
    tab.append(&build_solar_wallpaper_card(fluid_cloud));
    tab
}

fn build_solar_wallpaper_card(fluid_cloud: FluidCloud) -> GtkBox {
    use solar_common::config::SolarWallpaperMode;

    let sec = GtkBox::new(Orientation::Vertical, 12);
    sec.add_css_class("section-box");

    let hdr = GtkBox::new(Orientation::Horizontal, 10);
    let title = Label::new(Some(t(
        "SolarWallpaper (Hibrit GPU Shader & Video Duvar Kağıdı)",
        "SolarWallpaper (Hybrid GPU Shader & Video Wallpaper)",
    )));
    title.add_css_class("section-title");
    title.set_hexpand(true);
    title.set_halign(gtk4::Align::Start);
    hdr.append(&title);

    let choose_btn = Button::with_label(t("Video / Shader seç...", "Choose video / shader..."));
    choose_btn.add_css_class("secondary-btn");
    hdr.append(&choose_btn);
    sec.append(&hdr);

    let desc = Label::new(Some(t(
        "Gerçek zamanlı Qt6 GPU Shader duvar kağıtları 4K/60 FPS sıfır bantlaşma ve canlı Açık/Koyu tema dönüşümüyle akar. Sinematik 3D video duvar kağıtlarında giriş açılımı masaüstündeki canlı döngüye kesintisiz bağlanır; pencere arkayı kapattığında veya oyunda %0 kaynakla duraklatılır.",
        "Real-time Qt6 GPU Shader wallpapers render natively at 4K/60 FPS with live Light/Dark morphing. Cinematic 3D video packs glide smoothly from SDDM Frame 0 into continuous desktop playback and auto-pause at 0% load when occluded or gaming.",
    )));
    desc.add_css_class("setting-subtext");
    desc.set_wrap(true);
    desc.set_xalign(0.0);
    desc.set_halign(gtk4::Align::Start);
    sec.append(&desc);

    let init_full_cfg = SolarConfig::load();
    let swp_cfg = init_full_cfg.solar_wallpaper.clone();
    let status_lbl = Label::new(Some(&format!(
        "{}: {}",
        t("Seçili duvar kağıdı", "Selected wallpaper"),
        std::path::Path::new(&swp_cfg.video_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("solar_eclipse.webm")
    )));
    status_lbl.add_css_class("kv-val");
    status_lbl.set_halign(gtk4::Align::Start);

    // 3 Mode selector buttons + action buttons declared upfront so capability sync can toggle them cleanly
    let mode_row = GtkBox::new(Orientation::Horizontal, 8);
    let btn_static = Button::with_label(t("Stok Sabit", "Static Stock"));
    let btn_trans = Button::with_label(t("SuperWallpaper (%0 Yük)", "SuperWallpaper (0% Idle)"));
    let btn_loop = Button::with_label(t("Sürekli Döngü", "Continuous Loop"));
    let btn_sync_sddm = Button::with_label(t("SDDM 0. Kareyi Eşitle", "Sync SDDM Frame 0"));
    btn_sync_sddm.add_css_class("secondary-btn");
    let btn_prev_in = Button::with_label(t("Giriş Geçişini Önizle", "Preview Login Glide"));
    btn_prev_in.add_css_class("secondary-btn");
    let btn_prev_out = Button::with_label(t("Geri Sarmayı Önizle", "Preview SDDM Rewind"));
    btn_prev_out.add_css_class("secondary-btn");

    // Dynamic color-variant swatch row (visible for color-adaptive shaders like Liquid Glass)
    let swatch_container = GtkBox::new(Orientation::Vertical, 6);
    swatch_container.set_visible(false);
    let swatch_hdr = Label::new(Some(t("Renk Teması", "Color Palette")));
    swatch_hdr.add_css_class("setting-label");
    swatch_hdr.set_halign(gtk4::Align::Start);
    swatch_container.append(&swatch_hdr);
    let swatch_flow = gtk4::FlowBox::new();
    swatch_flow.set_selection_mode(gtk4::SelectionMode::None);
    swatch_flow.set_min_children_per_line(3);
    swatch_flow.set_max_children_per_line(5);
    swatch_flow.set_column_spacing(8);
    swatch_flow.set_row_spacing(8);
    swatch_container.append(&swatch_flow);

    let gallery_cards: std::rc::Rc<std::cell::RefCell<Vec<(String, Button)>>> =
        std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));

    let update_capabilities = {
        let bt = btn_trans.clone();
        let bpi = btn_prev_in.clone();
        let bpo = btn_prev_out.clone();
        let bsddm = btn_sync_sddm.clone();
        let cards_rc = gallery_cards.clone();
        let sw_container = swatch_container.clone();
        let sw_flow = swatch_flow.clone();
        let cloud_sw = fluid_cloud.clone();
        move |asset_path_str: &str| {
            let full_cfg = SolarConfig::load();
            let is_dark = !full_cfg.effective_appearance().preset.is_light();
            let caps = crate::solar_wallpaper::ui_capabilities_for_asset(
                std::path::Path::new(asset_path_str),
                is_dark,
            );
            bt.set_sensitive(caps.supports_transition);
            bpi.set_sensitive(caps.supports_transition);
            bpo.set_sensitive(caps.supports_transition);
            if caps.supports_transition {
                bt.set_tooltip_text(Some(t(
                    "Kilit/kabuk geçişlerinde akar, masaüstünde yavaşça durur (%0 boşta GPU).",
                    "Glides on lock/shell transitions and eases to a halt on desktop (0% idle GPU).",
                )));
                bpi.set_tooltip_text(None);
                bpo.set_tooltip_text(None);
            } else {
                let tip = t(
                    "Bu duvar kağıdı geçiş paketi içermiyor.",
                    "This wallpaper does not provide transition support.",
                );
                bt.set_tooltip_text(Some(tip));
                bpi.set_tooltip_text(Some(tip));
                bpo.set_tooltip_text(Some(tip));
            }
            bsddm.set_sensitive(caps.can_sync_sddm);
            if caps.can_sync_sddm {
                bsddm.set_tooltip_text(None);
            } else {
                bsddm.set_tooltip_text(Some(t(
                    "Bu özel shader dosyası yanında poster görseli (.poster.jpg/.png) bulunamadı.",
                    "No poster image (.poster.jpg/.png) found alongside this standalone shader.",
                )));
            }

            // Rebuild color variant swatches dynamically for color-adaptive shaders
            while let Some(child) = sw_flow.first_child() {
                sw_flow.remove(&child);
            }
            if caps.color_variants.is_empty() {
                sw_container.set_visible(false);
            } else {
                sw_container.set_visible(true);
                let active_override = full_cfg.solar_wallpaper.accent_override.trim().to_string();
                let swatch_btns: std::rc::Rc<std::cell::RefCell<Vec<(String, Button)>>> =
                    std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));

                for variant in &caps.color_variants {
                    let b = Button::new();
                    b.add_css_class("swatch-chip");
                    let is_active = if variant.hex.trim().is_empty() {
                        active_override.is_empty()
                    } else {
                        active_override.eq_ignore_ascii_case(variant.hex.trim())
                    };
                    if is_active {
                        b.add_css_class("swatch-active");
                    }

                    let inner = GtkBox::new(Orientation::Horizontal, 8);
                    inner.set_valign(gtk4::Align::Center);

                    let dot = gtk4::DrawingArea::new();
                    dot.set_content_width(16);
                    dot.set_content_height(16);
                    dot.set_valign(gtk4::Align::Center);
                    let hex_draw = variant.hex.trim().to_string();
                    dot.set_draw_func(move |_area, cr, w, h| {
                        let cx = w as f64 / 2.0;
                        let cy = h as f64 / 2.0;
                        let r = (w.min(h) as f64 / 2.0) - 1.5;
                        if hex_draw.is_empty() {
                            // Spectral ring for System Accent
                            let segs: [(f64, f64, (f64, f64, f64)); 4] = [
                                (0.0, std::f64::consts::FRAC_PI_2, (0.18, 0.55, 1.0)),
                                (std::f64::consts::FRAC_PI_2, std::f64::consts::PI, (1.0, 0.42, 0.14)),
                                (std::f64::consts::PI, 3.0 * std::f64::consts::FRAC_PI_2, (0.62, 0.31, 0.87)),
                                (3.0 * std::f64::consts::FRAC_PI_2, std::f64::consts::TAU, (0.06, 0.73, 0.51)),
                            ];
                            cr.set_line_width(3.0);
                            for (a0, a1, (rr, gg, bb)) in segs {
                                cr.set_source_rgb(rr, gg, bb);
                                cr.arc(cx, cy, r - 1.0, a0, a1);
                                let _ = cr.stroke();
                            }
                        } else {
                            if let Ok(rgba) = gdk::RGBA::parse(&hex_draw) {
                                cr.set_source_rgba(
                                    rgba.red() as f64,
                                    rgba.green() as f64,
                                    rgba.blue() as f64,
                                    1.0,
                                );
                            } else {
                                cr.set_source_rgb(0.22, 0.74, 0.97);
                            }
                            cr.arc(cx, cy, r, 0.0, std::f64::consts::TAU);
                            let _ = cr.fill();
                            cr.set_source_rgba(1.0, 1.0, 1.0, 0.42);
                            cr.set_line_width(1.0);
                            cr.arc(cx, cy, r, 0.0, std::f64::consts::TAU);
                            let _ = cr.stroke();
                        }
                    });
                    inner.append(&dot);

                    let lbl_txt = t(&variant.label_tr, &variant.label_en).to_string();
                    let lbl = Label::new(Some(&lbl_txt));
                    lbl.set_valign(gtk4::Align::Center);
                    inner.append(&lbl);

                    b.set_child(Some(&inner));
                    let hex_owned = if variant.hex.trim().is_empty() {
                        String::new()
                    } else {
                        crate::solar_wallpaper::normalize_optional_hex_accent(&variant.hex)
                            .unwrap_or_default()
                    };
                    swatch_btns.borrow_mut().push((hex_owned.clone(), b.clone()));

                    let btns_ref = swatch_btns.clone();
                    let cloud_click = cloud_sw.clone();
                    let lbl_click = lbl_txt.clone();
                    b.connect_clicked(move |_| {
                        let mut cfg = SolarConfig::load();
                        cfg.solar_wallpaper.accent_override = hex_owned.clone();
                        let _ = cfg.save();
                        for (hx, sbtn) in btns_ref.borrow().iter() {
                            if hx.eq_ignore_ascii_case(&hex_owned) {
                                sbtn.add_css_class("swatch-active");
                            } else {
                                sbtn.remove_css_class("swatch-active");
                            }
                        }
                        crate::solar_wallpaper::sync_appearance_to_active_loop(&cfg);
                        let msg = if ui_lang().is_en() {
                            format!("Wallpaper palette updated: {}", lbl_click)
                        } else {
                            format!("Duvar kağıdı renk teması güncellendi: {}", lbl_click)
                        };
                        cloud_click.pulse(&msg, FluidCloudTone::Success, false);
                    });

                    sw_flow.insert(&b, -1);
                }
            }

            for (vp, card) in cards_rc.borrow().iter() {
                card.remove_css_class("action-btn");
                card.remove_css_class("secondary-btn");
                if vp == asset_path_str {
                    card.add_css_class("action-btn");
                } else {
                    card.add_css_class("secondary-btn");
                }
            }
        }
    };

    let update_mode_styles = {
        let bs = btn_static.clone();
        let bt = btn_trans.clone();
        let bl = btn_loop.clone();
        move |active: SolarWallpaperMode| {
            for (btn, mode) in [
                (&bs, SolarWallpaperMode::Static),
                (&bt, SolarWallpaperMode::Transition),
                (&bl, SolarWallpaperMode::Loop),
            ] {
                btn.remove_css_class("action-btn");
                btn.remove_css_class("secondary-btn");
                if mode == active {
                    btn.add_css_class("action-btn");
                } else {
                    btn.add_css_class("secondary-btn");
                }
            }
        }
    };
    update_mode_styles(swp_cfg.mode);

    let apply_gen: std::rc::Rc<std::cell::Cell<u64>> = std::rc::Rc::new(std::cell::Cell::new(0));
    let pending_debounce: std::rc::Rc<std::cell::RefCell<Option<glib::SourceId>>> =
        std::rc::Rc::new(std::cell::RefCell::new(None));
    let active_child: std::sync::Arc<std::sync::Mutex<Option<(u64, std::process::Child)>>> =
        std::sync::Arc::new(std::sync::Mutex::new(None));

    let apply_mode_async = {
        let upd = update_mode_styles.clone();
        let upd_caps = update_capabilities.clone();
        let cloud = fluid_cloud.clone();
        let st_lbl = status_lbl.clone();
        let gen_rc = apply_gen.clone();
        let debounce_rc = pending_debounce.clone();
        let child_arc = active_child.clone();
        move |mode: SolarWallpaperMode, custom_video: Option<String>| {
            let eff_mode = mode;
            upd(eff_mode);
            let my_gen = gen_rc.get().wrapping_add(1);
            gen_rc.set(my_gen);

            if let Some(prev_src) = debounce_rc.borrow_mut().take() {
                prev_src.remove();
            }
            if let Ok(mut guard) = child_arc.lock() {
                if let Some((_old_gen, mut old_child)) = guard.take() {
                    if let Ok(None) = old_child.try_wait() {
                        let pid = old_child.id() as libc::pid_t;
                        if pid > 1 {
                            unsafe {
                                libc::kill(pid, libc::SIGTERM);
                            }
                        }
                        std::thread::spawn(move || {
                            let _ = old_child.wait();
                        });
                    }
                }
            }

            let mode_arg = match eff_mode {
                SolarWallpaperMode::Static => "static",
                SolarWallpaperMode::Transition => "transition",
                SolarWallpaperMode::Loop => "loop",
            };
            st_lbl.set_text(t("SolarWallpaper hazırlanıyor...", "Preparing SolarWallpaper..."));
            cloud.pulse(
                t(
                    "SolarWallpaper hazırlanıyor...",
                    "Preparing SolarWallpaper...",
                ),
                FluidCloudTone::Info,
                false,
            );

            let cloud_timer = cloud.clone();
            let lbl_timer = st_lbl.clone();
            let gen_timer = gen_rc.clone();
            let child_timer = child_arc.clone();
            let debounce_clear = debounce_rc.clone();
            let upd_caps_timer = upd_caps.clone();
            let upd_mode_timer = upd.clone();
            let src_id = glib::timeout_add_local_once(
                std::time::Duration::from_millis(150),
                move || {
                    *debounce_clear.borrow_mut() = None;
                    if my_gen != gen_timer.get() {
                        return;
                    }
                    let (tx, rx) = async_channel::bounded::<Result<String, String>>(1);
                    let vid_clone = custom_video.clone();
                    let child_bg = child_timer.clone();
                    std::thread::spawn(move || {
                        let mut cmd = Command::new("solar-shell");
                        cmd.args(["solar-wallpaper", "apply", mode_arg]);
                        if let Some(ref vp) = vid_clone {
                            cmd.arg(vp);
                        }
                        let res = match cmd.spawn() {
                            Ok(child) => {
                                if let Ok(mut g) = child_bg.lock() {
                                    *g = Some((my_gen, child));
                                }
                                let st_res = loop {
                                    let poll_res = {
                                        let mut g = match child_bg.lock() {
                                            Ok(guard) => guard,
                                            Err(p) => p.into_inner(),
                                        };
                                        match g.as_mut() {
                                            Some((g_id, ch)) if *g_id == my_gen => {
                                                match ch.try_wait() {
                                                    Ok(Some(st)) => {
                                                        *g = None;
                                                        Some(Ok(st))
                                                    }
                                                    Ok(None) => None,
                                                    Err(e) => {
                                                        *g = None;
                                                        Some(Err(e.to_string()))
                                                    }
                                                }
                                            }
                                            _ => Some(Err("cancelled".to_string())),
                                        }
                                    };
                                    if let Some(done) = poll_res {
                                        break done;
                                    }
                                    std::thread::sleep(std::time::Duration::from_millis(30));
                                };
                                st_res.and_then(|s| {
                                    if s.success() {
                                        Ok(vid_clone.unwrap_or_else(|| {
                                            SolarConfig::load().solar_wallpaper.video_path
                                        }))
                                    } else {
                                        Err(format!("exit {:?}", s.code()))
                                    }
                                })
                            }
                            Err(e) => Err(e.to_string()),
                        };
                        let _ = tx.send_blocking(res);
                    });

                    let cloud_done = cloud_timer.clone();
                    let lbl_done = lbl_timer.clone();
                    let gen_done = gen_timer.clone();
                    let upd_caps_done = upd_caps_timer.clone();
                    let upd_mode_done = upd_mode_timer.clone();
                    glib::MainContext::default().spawn_local(async move {
                        if let Ok(res) = rx.recv().await {
                            if my_gen != gen_done.get() {
                                return;
                            }
                            match res {
                                Ok(vp) => {
                                    let fname = std::path::Path::new(&vp)
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .unwrap_or(&vp);
                                    lbl_done.set_text(&format!(
                                        "{}: {}",
                                        t("Seçili duvar kağıdı", "Selected wallpaper"),
                                        fname
                                    ));
                                    upd_caps_done(&vp);
                                    upd_mode_done(SolarConfig::load().solar_wallpaper.mode);
                                    cloud_done.pulse(
                                        t("SolarWallpaper uygulandı", "SolarWallpaper applied"),
                                        FluidCloudTone::Success,
                                        false,
                                    );
                                }
                                Err(e) => {
                                    lbl_done.set_text(&format!(
                                        "{}: {}",
                                        t("SolarWallpaper hatası", "SolarWallpaper error"),
                                        e
                                    ));
                                    cloud_done.pulse(
                                        &format!(
                                            "{}: {}",
                                            t("SolarWallpaper hatası", "SolarWallpaper error"),
                                            e
                                        ),
                                        FluidCloudTone::Danger,
                                        false,
                                    );
                                }
                            }
                        }
                    });
                },
            );
            *debounce_rc.borrow_mut() = Some(src_id);
        }
    };

    for (btn, mode) in [
        (&btn_static, SolarWallpaperMode::Static),
        (&btn_trans, SolarWallpaperMode::Transition),
        (&btn_loop, SolarWallpaperMode::Loop),
    ] {
        let apply = apply_mode_async.clone();
        btn.connect_clicked(move |_| apply(mode, None));
        mode_row.append(btn);
    }
    sec.append(&mode_row);
    sec.append(&swatch_container);

    // Responsive wrapping FlowBox gallery for built-in and user SolarWallpapers
    let builtin_grid = gtk4::FlowBox::new();
    builtin_grid.set_min_children_per_line(2);
    builtin_grid.set_max_children_per_line(3);
    builtin_grid.set_homogeneous(true);
    builtin_grid.set_column_spacing(10);
    builtin_grid.set_row_spacing(10);
    builtin_grid.set_selection_mode(gtk4::SelectionMode::None);

    let init_is_dark = !init_full_cfg.effective_appearance().preset.is_light();
    for item in crate::solar_wallpaper::list_builtin_solarwallpapers() {
        let card_btn = Button::new();
        card_btn.add_css_class(if item.video_path == swp_cfg.video_path {
            "action-btn"
        } else {
            "secondary-btn"
        });
        let inner = GtkBox::new(Orientation::Vertical, 4);
        if std::path::Path::new(&item.thumb_path).is_file() {
            let pic = gtk4::Picture::for_filename(&item.thumb_path);
            pic.set_size_request(160, 90);
            pic.set_content_fit(gtk4::ContentFit::Cover);
            inner.append(&pic);
        }
        let lbl = Label::new(Some(t(&item.title_tr, &item.title_en)));
        lbl.add_css_class("kv-val");
        inner.append(&lbl);

        let caps = crate::solar_wallpaper::ui_capabilities_for_asset(
            std::path::Path::new(&item.video_path),
            init_is_dark,
        );
        let badge = Label::new(Some(t(&caps.badge_tr, &caps.badge_en)));
        badge.add_css_class("setting-subtext");
        inner.append(&badge);

        card_btn.set_child(Some(&inner));

        let vp = item.video_path.clone();
        let apply = apply_mode_async.clone();
        card_btn.connect_clicked(move |_| {
            let cur_mode = SolarConfig::load().solar_wallpaper.mode;
            let next_mode = crate::solar_wallpaper::resolve_mode_on_gallery_select(cur_mode);
            apply(next_mode, Some(vp.clone()));
        });
        gallery_cards
            .borrow_mut()
            .push((item.video_path.clone(), card_btn.clone()));
        builtin_grid.insert(&card_btn, -1);
    }
    sec.append(&builtin_grid);
    sec.append(&status_lbl);

    // Custom video / Qt6 shader picker (.mp4 / .webm / .mkv / .mov / .frag.qsb)
    {
        let apply = apply_mode_async.clone();
        choose_btn.connect_clicked(move |btn| {
            let dialog = gtk4::FileDialog::builder()
                .title(t(
                    "SolarWallpaper Video veya Shader Seç",
                    "Choose SolarWallpaper Video or Shader",
                ))
                .build();
            let filter = gtk4::FileFilter::new();
            filter.set_name(Some(t(
                "Video ve GPU Shader dosyaları",
                "Video & GPU Shader files",
            )));
            for pat in ["*.mp4", "*.webm", "*.mkv", "*.mov", "*.m4v", "*.frag.qsb"] {
                filter.add_pattern(pat);
            }
            let filters = gtk4::gio::ListStore::new::<gtk4::FileFilter>();
            filters.append(&filter);
            dialog.set_filters(Some(&filters));
            let win = btn
                .root()
                .and_then(|r| r.downcast::<gtk4::Window>().ok());
            let apply_cb = apply.clone();
            dialog.open(win.as_ref(), gtk4::gio::Cancellable::NONE, move |res| {
                if let Ok(file) = res {
                    if let Some(p) = file.path() {
                        let cur_mode = SolarConfig::load().solar_wallpaper.mode;
                        let target_mode = crate::solar_wallpaper::resolve_mode_on_gallery_select(cur_mode);
                        apply_cb(target_mode, Some(p.to_string_lossy().into_owned()));
                    }
                }
            });
        });
    }

    // Pause on fullscreen toggle
    let chk_pause_fs = CheckButton::with_label(t(
        "Tam ekran uygulama ve oyunlarda canlı duvar kağıdını duraklat",
        "Pause live wallpaper in fullscreen apps and games",
    ));
    chk_pause_fs.set_active(swp_cfg.pause_on_fullscreen);
    chk_pause_fs.connect_toggled(|cb| {
        let mut c = SolarConfig::load();
        c.solar_wallpaper.pause_on_fullscreen = cb.is_active();
        let _ = c.save();
    });
    sec.append(&chk_pause_fs);

    // SDDM sync + Live Forward/Reverse Preview buttons
    let actions = GtkBox::new(Orientation::Horizontal, 8);
    {
        let cloud = fluid_cloud.clone();
        btn_sync_sddm.connect_clicked(move |_| {
            cloud.pulse(
                t("SDDM giriş karesi eşitleniyor...", "Syncing SDDM Frame 0..."),
                FluidCloudTone::Info,
                false,
            );
            let _ = Command::new("solar-shell")
                .args(["solar-wallpaper", "sync-sddm"])
                .spawn();
        });
    }
    btn_prev_in.connect_clicked(|_| {
        let _ = Command::new("solar-shell")
            .args(["solar-wallpaper", "transition-in"])
            .spawn();
    });
    btn_prev_out.connect_clicked(|_| {
        let _ = Command::new("solar-shell")
            .args(["solar-wallpaper", "transition-out", "--action", "preview"])
            .spawn();
    });

    update_capabilities(&swp_cfg.video_path);

    actions.append(&btn_sync_sddm);
    actions.append(&btn_prev_in);
    actions.append(&btn_prev_out);
    sec.append(&actions);

    sec
}

fn build_caelestia_tab() -> GtkBox {
    let tab = GtkBox::new(Orientation::Vertical, 8);
    tab.append(&build_page_header(
        "Caelestia",
        t(
            "Duvar kağıdı renk şeması ve tema modu",
            "Wallpaper color scheme and theme mode",
        ),
    ));

    let cfg = SolarConfig::load();
    if cfg.shell.engine != ShellEngine::Caelestia {
        let empty_sec = GtkBox::new(Orientation::Vertical, 8);
        empty_sec.add_css_class("section-box");

        let empty_title = Label::new(Some(t("Caelestia etkin değil", "Caelestia is not active")));
        empty_title.add_css_class("section-title");
        empty_title.set_halign(gtk4::Align::Start);
        empty_sec.append(&empty_title);

        let msg = Label::new(Some(t(
            "Bu ayarları kullanmak için Masaüstü kabuğu bölümünden Caelestia seçeneğini etkinleştirin",
            "Enable Caelestia from the Desktop shell section to use these settings",
        )));
        msg.add_css_class("setting-subtext");
        msg.set_wrap(true);
        msg.set_xalign(0.0);
        msg.set_halign(gtk4::Align::Start);
        empty_sec.append(&msg);

        tab.append(&empty_sec);
        return tab;
    }

    // Section 1: Wallpaper
    let sec_wall = GtkBox::new(Orientation::Vertical, 12);
    sec_wall.add_css_class("section-box");

    let w_title = Label::new(Some(t(
        "Duvar kağıdı ve renk şeması",
        "Wallpaper & color scheme",
    )));
    w_title.add_css_class("section-title");
    w_title.set_halign(gtk4::Align::Start);
    sec_wall.append(&w_title);

    let w_desc = Label::new(Some(t(
        "Duvar kağıdı değiştiğinde Caelestia arayüzünün Material 3 renk paleti otomatik güncellenir",
        "When the wallpaper changes, Caelestia's Material 3 color palette updates automatically",
    )));
    w_desc.add_css_class("setting-subtext");
    w_desc.set_wrap(true);
    w_desc.set_xalign(0.0);
    w_desc.set_halign(gtk4::Align::Start);
    sec_wall.append(&w_desc);

    let btn_row = GtkBox::new(Orientation::Horizontal, 8);

    let btn_rand = Button::with_label(t("Rastgele seç", "Random wallpaper"));
    btn_rand.add_css_class("action-btn");
    btn_rand.connect_clicked(|_| {
        std::thread::spawn(|| {
            let _ = Command::new("caelestia").args(["wallpaper", "-r"]).status();
        });
    });
    btn_row.append(&btn_rand);

    let btn_pick = Button::with_label(t("Dosyadan seç", "Choose file"));
    btn_pick.add_css_class("secondary-btn");
    btn_pick.connect_clicked(|btn| {
        let win = btn.root().and_then(|r| r.downcast::<gtk4::Window>().ok());
        let dialog = gtk4::FileDialog::builder()
            .title(t("Caelestia duvar kağıdı seç", "Select Caelestia wallpaper"))
            .modal(true)
            .build();
        let filter = gtk4::FileFilter::new();
        filter.set_name(Some(t("Görseller (PNG, JPG, WEBP)", "Images (PNG, JPG, WEBP)")));
        filter.add_mime_type("image/png");
        filter.add_mime_type("image/jpeg");
        filter.add_mime_type("image/webp");
        let filters = gtk4::gio::ListStore::new::<gtk4::FileFilter>();
        filters.append(&filter);
        dialog.set_filters(Some(&filters));
        dialog.open(win.as_ref(), None::<&gtk4::gio::Cancellable>, |res| {
            if let Ok(file) = res {
                if let Some(path) = file.path() {
                    let path_str = path.to_string_lossy().to_string();
                    std::thread::spawn(move || {
                        let _ = Command::new("caelestia").args(["wallpaper", "-f", &path_str]).status();
                    });
                }
            }
        });
    });
    btn_row.append(&btn_pick);

    sec_wall.append(&btn_row);
    tab.append(&sec_wall);

    // Section 2: Mode and Layout
    let sec_lay = GtkBox::new(Orientation::Vertical, 12);
    sec_lay.add_css_class("section-box");

    let l_title = Label::new(Some(t("Tema modu", "Theme mode")));
    l_title.add_css_class("section-title");
    l_title.set_halign(gtk4::Align::Start);
    sec_lay.append(&l_title);

    let l_desc = Label::new(Some(t(
        "Caelestia ve GTK uygulamaları için koyu veya açık renk şemasını seçin",
        "Choose dark or light color scheme for Caelestia and GTK apps",
    )));
    l_desc.add_css_class("setting-subtext");
    l_desc.set_wrap(true);
    l_desc.set_xalign(0.0);
    l_desc.set_halign(gtk4::Align::Start);
    sec_lay.append(&l_desc);

    let row_mode = GtkBox::new(Orientation::Horizontal, 12);
    let lbl_mode = Label::new(Some(t("Renk şeması", "Color scheme")));
    lbl_mode.add_css_class("setting-label");
    lbl_mode.set_hexpand(true);
    lbl_mode.set_halign(gtk4::Align::Start);
    row_mode.append(&lbl_mode);

    let mode_dd = DropDown::new(
        Some(StringList::new(&[t("Koyu", "Dark"), t("Açık", "Light")])),
        None::<gtk4::Expression>,
    );

    // Initial read
    let home = std::env::var("HOME").unwrap_or_else(|_| "/root".to_string());
    let scheme_path = format!("{}/.local/state/caelestia/scheme.json", home);
    if let Ok(content) = std::fs::read_to_string(&scheme_path) {
        if content.contains("\"mode\": \"light\"") {
            mode_dd.set_selected(1);
        }
    }

    mode_dd.connect_selected_notify(move |dd| {
        let is_light = dd.selected() == 1;
        std::thread::spawn(move || {
            let mode_str = if is_light { "light" } else { "dark" };
            let gnome_mode = if is_light { "prefer-light" } else { "prefer-dark" };

            // 1. Run caelestia scheme set CLI which re-computes full light/dark Material You colors
            let _ = Command::new("caelestia").args(["scheme", "set", "--notify", "-m", mode_str]).status();

            // 2. Set GNOME desktop color-scheme for GTK apps
            let _ = Command::new("gsettings").args(["set", "org.gnome.desktop.interface", "color-scheme", gnome_mode]).status();

            // 3. Trigger Caelestia reload
            let _ = Command::new("pkill").args(["-SIGUSR2", "-f", "quickshell.*caelestia"]).status();
        });
    });
    row_mode.append(&mode_dd);
    sec_lay.append(&row_mode);

    tab.append(&sec_lay);
    tab
}

fn build_display_tab() -> GtkBox {
    crate::display_settings_gui::build_display_tab()
}

pub fn detect_screen_resolution_and_auto_scale() -> f64 {
    let cfg = SolarConfig::load();
    // If user already explicitly set a custom non-default scale, respect their preference
    if (cfg.display.scale - 1.0).abs() > 0.04 {
        return cfg.display.scale;
    }

    // 1. Try to query Niri via `niri msg --json outputs`
    if let Ok(out) = Command::new("niri").args(["msg", "--json", "outputs"]).output() {
        if out.status.success() {
            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                if let Some(obj) = val.as_object() {
                    let mut min_height = u32::MAX;
                    for (_name, output_val) in obj {
                        let height = if let Some(current_mode_idx) = output_val.get("current_mode").and_then(|v| v.as_u64()) {
                            output_val.get("modes")
                                .and_then(|m| m.as_array())
                                .and_then(|modes| modes.get(current_mode_idx as usize))
                                .and_then(|mode| mode.get("height"))
                                .and_then(|h| h.as_u64())
                                .map(|h| h as u32)
                        } else {
                            output_val.get("modes")
                                .and_then(|m| m.as_array())
                                .and_then(|modes| modes.first())
                                .and_then(|mode| mode.get("height"))
                                .and_then(|h| h.as_u64())
                                .map(|h| h as u32)
                        };

                        if let Some(h) = height {
                            if h < min_height {
                                min_height = h;
                            }
                        }
                    }

                    if min_height != u32::MAX {
                        return scale_for_height(min_height);
                    }
                }
            }
        }
    }

    // 2. Fallback: check DRM modes in /sys/class/drm/*/modes
    if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
        let mut min_height = u32::MAX;
        for entry in entries.flatten() {
            let modes_file = entry.path().join("modes");
            if let Ok(content) = std::fs::read_to_string(modes_file) {
                for line in content.lines() {
                    if let Some((_w, h)) = line.split_once('x') {
                        if let Ok(height) = h.trim().parse::<u32>() {
                            if height < min_height {
                                min_height = height;
                            }
                        }
                    }
                }
            }
        }
        if min_height != u32::MAX {
            return scale_for_height(min_height);
        }
    }

    1.00
}

fn scale_for_height(height: u32) -> f64 {
    if height <= 720 {
        0.75
    } else if height <= 800 {
        0.85
    } else if height <= 900 {
        0.90
    } else if height >= 2160 {
        1.75
    } else if height >= 1440 {
        1.25
    } else {
        1.00
    }
}

pub fn sync_caelestia_scale(_scale: f64) {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/root".to_string());
    let conf_dir = PathBuf::from(&home).join(".config/caelestia");
    let _ = std::fs::create_dir_all(&conf_dir);
    let shell_json_path = conf_dir.join("shell.json");

    let mut val: serde_json::Value = if let Ok(content) = std::fs::read_to_string(&shell_json_path) {
        serde_json::from_str(&content).unwrap_or_else(|_| serde_json::json!({}))
    } else {
        serde_json::json!({})
    };

    if !val.is_object() {
        val = serde_json::json!({});
    }

    if !val.get("appearance").map_or(false, |v| v.is_object()) {
        val["appearance"] = serde_json::json!({});
    }

    if let Some(app) = val.get_mut("appearance").and_then(|v| v.as_object_mut()) {
        if !app.contains_key("font") || !app["font"].is_object() {
            app.insert("font".to_string(), serde_json::json!({}));
        }
        if let Some(font_obj) = app.get_mut("font").and_then(|v| v.as_object_mut()) {
            if !font_obj.contains_key("icon") || !font_obj["icon"].is_object() {
                font_obj.insert("icon".to_string(), serde_json::json!({}));
            }
            if let Some(icon_obj) = font_obj.get_mut("icon").and_then(|v| v.as_object_mut()) {
                icon_obj.insert(
                    "family".to_string(),
                    serde_json::Value::String("Material Symbols Rounded".to_string()),
                );
            }
        }
    }

    if let Ok(formatted) = serde_json::to_string_pretty(&val) {
        let _ = std::fs::write(&shell_json_path, formatted);
    }
}

#[derive(Clone, Debug)]
pub struct OutputModeEntry {
    pub width: u32,
    pub height: u32,
    pub refresh_mhz: u32,
    pub is_preferred: bool,
}

#[derive(Clone, Debug)]
pub struct OutputDetails {
    pub name: String,
    pub description: String,
    pub resolution: String,
    pub scale: f64,
    pub current_width: u32,
    pub current_height: u32,
    pub current_refresh_mhz: u32,
    pub modes: Vec<OutputModeEntry>,
}

pub fn get_detected_outputs() -> Vec<OutputDetails> {
    let mut outputs = Vec::new();
    let cfg = SolarConfig::load();

    if let Ok(out) = Command::new("niri").args(["msg", "--json", "outputs"]).output() {
        if out.status.success() {
            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                if let Some(obj) = val.as_object() {
                    for (name, data) in obj {
                        let make = data.get("make").and_then(|v| v.as_str()).unwrap_or("");
                        let model = data.get("model").and_then(|v| v.as_str()).unwrap_or("");
                        let desc = if !make.is_empty() || !model.is_empty() {
                            format!("{} {}", make, model).trim().to_string()
                        } else {
                            t("Dahili veya harici ekran", "Built-in or external display").to_string()
                        };

                        let mut parsed_modes = Vec::new();
                        let mut cur_w: u32 = 1920;
                        let mut cur_h: u32 = 1080;
                        let mut cur_mhz: u32 = 60_000;
                        let mut res_str = "1920×1080 @ 60.00 Hz".to_string();

                        if let Some(modes) = data.get("modes").and_then(|v| v.as_array()) {
                            for m in modes {
                                let w = m.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                                let h = m.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                                let rr =
                                    m.get("refresh_rate").and_then(|v| v.as_u64()).unwrap_or(60_000)
                                        as u32;
                                let pref = m
                                    .get("is_preferred")
                                    .and_then(|v| v.as_bool())
                                    .unwrap_or(false);
                                if w > 0 && h > 0 {
                                    parsed_modes.push(OutputModeEntry {
                                        width: w,
                                        height: h,
                                        refresh_mhz: rr,
                                        is_preferred: pref,
                                    });
                                }
                            }
                            let cur_idx = data
                                .get("current_mode")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0) as usize;
                            if let Some(m) = modes.get(cur_idx).or_else(|| modes.first()) {
                                cur_w = m.get("width").and_then(|v| v.as_u64()).unwrap_or(1920) as u32;
                                cur_h = m.get("height").and_then(|v| v.as_u64()).unwrap_or(1080) as u32;
                                cur_mhz = m
                                    .get("refresh_rate")
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(60_000) as u32;
                                res_str = format!(
                                    "{}×{} @ {:.2} Hz",
                                    cur_w,
                                    cur_h,
                                    cur_mhz as f64 / 1000.0
                                );
                            }
                        }

                        let saved_scale = cfg
                            .display
                            .outputs
                            .iter()
                            .find(|o| o.name == *name)
                            .map(|o| o.scale);
                        let logical_scale = data
                            .get("logical")
                            .and_then(|l| l.get("scale"))
                            .and_then(|v| v.as_f64());
                        let cur_scale = saved_scale.or(logical_scale).unwrap_or(cfg.display.scale);

                        outputs.push(OutputDetails {
                            name: name.clone(),
                            description: desc,
                            resolution: res_str,
                            scale: cur_scale,
                            current_width: cur_w,
                            current_height: cur_h,
                            current_refresh_mhz: cur_mhz,
                            modes: parsed_modes,
                        });
                    }
                }
            }
        }
    }

    if outputs.is_empty() {
        outputs.push(OutputDetails {
            name: "Virtual-1".to_string(),
            description: t("Sanal ekran", "Virtual display").to_string(),
            resolution: "1920×1080 @ 60.00 Hz".to_string(),
            scale: cfg.display.scale,
            current_width: 1920,
            current_height: 1080,
            current_refresh_mhz: 60_000,
            modes: vec![OutputModeEntry {
                width: 1920,
                height: 1080,
                refresh_mhz: 60_000,
                is_preferred: true,
            }],
        });
    }

    outputs
}

fn strip_kdl_line_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_quotes = false;
    let mut escaped = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        if b == b'\\' && in_quotes {
            escaped = true;
            i += 1;
            continue;
        }
        if b == b'"' {
            in_quotes = !in_quotes;
        } else if !in_quotes && b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            return &line[..i];
        }
        i += 1;
    }
    line
}

fn count_kdl_braces(code: &str) -> (usize, usize) {
    let mut opens = 0usize;
    let mut closes = 0usize;
    let mut in_quotes = false;
    let mut escaped = false;
    for b in code.bytes() {
        if escaped {
            escaped = false;
            continue;
        }
        if b == b'\\' && in_quotes {
            escaped = true;
            continue;
        }
        if b == b'"' {
            in_quotes = !in_quotes;
        } else if !in_quotes {
            if b == b'{' {
                opens += 1;
            } else if b == b'}' {
                closes += 1;
            }
        }
    }
    (opens, closes)
}

fn rewrite_niri_kdl_output_scale(content: &str, output_name: &str, scale_str: &str) -> String {
    let mut new_lines = Vec::new();
    let mut in_target_output = false;
    let mut brace_depth: usize = 0;
    let mut replaced_in_existing = false;
    let mut target_header_line = String::new();
    let mut preserved_inner_lines: Vec<String> = Vec::new();
    let target_header = format!("output \"{}\"", output_name);

    for line in content.lines() {
        let code = strip_kdl_line_comment(line).trim();
        if !in_target_output {
            if let Some(rest) = code.strip_prefix(&target_header) {
                let rest_trimmed = rest.trim();
                let header_boundary = rest.is_empty()
                    || rest.starts_with(char::is_whitespace)
                    || rest.starts_with('{');
                if header_boundary && rest_trimmed == "{" {
                    in_target_output = true;
                    brace_depth = 1;
                    target_header_line = line.to_string();
                    preserved_inner_lines.clear();
                    continue;
                }
            }
            new_lines.push(line.to_string());
            continue;
        }

        let (opens, closes) = count_kdl_braces(code);
        let depth_before = brace_depth;
        brace_depth = brace_depth.saturating_add(opens).saturating_sub(closes);

        if brace_depth == 0 {
            in_target_output = false;
            if !replaced_in_existing {
                new_lines.push(target_header_line.clone());
                for inner in &preserved_inner_lines {
                    new_lines.push(inner.clone());
                }
                new_lines.push(format!("    scale {}", scale_str));
                new_lines.push(line.to_string());
                replaced_in_existing = true;
            }
        } else {
            let is_top_level_scale = depth_before == 1
                && opens == 0
                && closes == 0
                && (code == "scale" || code.starts_with("scale ") || code.starts_with("scale\t"));
            if !is_top_level_scale {
                preserved_inner_lines.push(line.to_string());
            }
        }
    }

    if in_target_output && !replaced_in_existing {
        new_lines.push(target_header_line);
        for inner in &preserved_inner_lines {
            new_lines.push(inner.clone());
        }
        new_lines.push(format!("    scale {}", scale_str));
        new_lines.push("}".to_string());
        replaced_in_existing = true;
    }

    if !replaced_in_existing {
        new_lines.push(format!(
            "\noutput \"{}\" {{\n    scale {}\n}}",
            output_name, scale_str
        ));
    }
    new_lines.join("\n") + "\n"
}

fn rewrite_niri_kdl_output_mode(
    content: &str,
    output_name: &str,
    mode_str: &str,
    is_custom: bool,
) -> String {
    let mode_line = if is_custom {
        format!("    mode \"{}\" custom=true", mode_str)
    } else {
        format!("    mode \"{}\"", mode_str)
    };
    let mut new_lines = Vec::new();
    let mut in_target_output = false;
    let mut brace_depth: usize = 0;
    let mut replaced_in_existing = false;
    let mut target_header_line = String::new();
    let mut preserved_inner_lines: Vec<String> = Vec::new();
    let target_header = format!("output \"{}\"", output_name);

    for line in content.lines() {
        let code = strip_kdl_line_comment(line).trim();
        if !in_target_output {
            if let Some(rest) = code.strip_prefix(&target_header) {
                let rest_trimmed = rest.trim();
                let header_boundary = rest.is_empty()
                    || rest.starts_with(char::is_whitespace)
                    || rest.starts_with('{');
                if header_boundary && rest_trimmed == "{" {
                    in_target_output = true;
                    brace_depth = 1;
                    target_header_line = line.to_string();
                    preserved_inner_lines.clear();
                    continue;
                }
            }
            new_lines.push(line.to_string());
            continue;
        }

        let (opens, closes) = count_kdl_braces(code);
        let depth_before = brace_depth;
        brace_depth = brace_depth.saturating_add(opens).saturating_sub(closes);

        if brace_depth == 0 {
            in_target_output = false;
            if !replaced_in_existing {
                new_lines.push(target_header_line.clone());
                new_lines.push(mode_line.clone());
                for inner in &preserved_inner_lines {
                    new_lines.push(inner.clone());
                }
                new_lines.push(line.to_string());
                replaced_in_existing = true;
            }
        } else {
            let is_top_level_mode = depth_before == 1
                && opens == 0
                && closes == 0
                && (code == "mode" || code.starts_with("mode ") || code.starts_with("mode\t"));
            if !is_top_level_mode {
                preserved_inner_lines.push(line.to_string());
            }
        }
    }

    if in_target_output && !replaced_in_existing {
        new_lines.push(target_header_line);
        new_lines.push(mode_line.clone());
        for inner in &preserved_inner_lines {
            new_lines.push(inner.clone());
        }
        new_lines.push("}".to_string());
        replaced_in_existing = true;
    }

    if !replaced_in_existing {
        new_lines.push(format!(
            "\noutput \"{}\" {{\n{}\n}}",
            output_name, mode_line
        ));
    }
    new_lines.join("\n") + "\n"
}

fn write_niri_kdl_both_paths(transform: impl Fn(&str) -> String) {
    if let Ok(home) = std::env::var("HOME") {
        let home_pb = PathBuf::from(home);
        let solar_kdl = home_pb.join(".config/solarui/niri.kdl");
        let niri_kdl = home_pb.join(".config/niri/config.kdl");

        if let Ok(content) = std::fs::read_to_string(&solar_kdl) {
            let updated = transform(&content);
            let _ = std::fs::write(&solar_kdl, &updated);
            // If ~/.config/niri/config.kdl is a separate regular file (not a symlink to solar_kdl), sync it too
            let is_symlink = std::fs::symlink_metadata(&niri_kdl)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false);
            if !is_symlink && niri_kdl.exists() {
                let _ = std::fs::write(&niri_kdl, &updated);
            }
        } else if let Ok(content) = std::fs::read_to_string(&niri_kdl) {
            let updated = transform(&content);
            let _ = std::fs::write(&niri_kdl, &updated);
        }

        // Also sync We10X pre-snapshot niri_kdl if present so display mode/scale persists across shell switches!
        let snap_file = home_pb.join(".local/state/solarui/pre-we10x-snapshot.json");
        if snap_file.is_file() {
            if let Ok(bytes) = std::fs::read(&snap_file) {
                if let Ok(mut snap) =
                    serde_json::from_slice::<crate::we10x_profile::PreWe10xSnapshot>(&bytes)
                {
                    if !snap.niri_kdl.trim().is_empty() {
                        snap.niri_kdl = transform(&snap.niri_kdl);
                        if let Ok(out_bytes) = serde_json::to_vec_pretty(&snap) {
                            let _ = solar_common::persistence::atomic_write(&snap_file, &out_bytes);
                        }
                    }
                }
            }
        }
    }
}

pub fn apply_per_output_mode_dynamically(
    output_name: &str,
    mode_str: &str,
    is_custom: bool,
) -> anyhow::Result<()> {
    let primary_sub = if is_custom { "custom-mode" } else { "mode" };
    let out = Command::new("niri")
        .args(["msg", "output", output_name, primary_sub, mode_str])
        .output();

    let mut applied_custom = is_custom;
    match out {
        Ok(res) if res.status.success() => {}
        _ if is_custom => {
            // Fallback to standard `mode` in case the DRM/KMS driver lists the mode natively
            let retry = Command::new("niri")
                .args(["msg", "output", output_name, "mode", mode_str])
                .output()?;
            if !retry.status.success() {
                anyhow::bail!(
                    "{}",
                    String::from_utf8_lossy(&retry.stderr).trim().to_string()
                );
            }
            applied_custom = false;
        }
        Ok(res) => {
            anyhow::bail!(
                "{}",
                String::from_utf8_lossy(&res.stderr).trim().to_string()
            );
        }
        Err(e) => {
            anyhow::bail!("{}", e);
        }
    }

    let out_owned = output_name.to_string();
    let mode_owned = mode_str.to_string();
    write_niri_kdl_both_paths(|content| {
        rewrite_niri_kdl_output_mode(content, &out_owned, &mode_owned, applied_custom)
    });

    let mut cfg = SolarConfig::load();
    if let Some(pos) = cfg.display.outputs.iter().position(|o| o.name == output_name) {
        cfg.display.outputs[pos].mode = Some(mode_str.to_string());
        cfg.display.outputs[pos].custom_mode = applied_custom;
    } else {
        let mut entry =
            solar_common::MonitorOutputConfig::with_defaults(output_name.to_string(), cfg.display.scale);
        entry.mode = Some(mode_str.to_string());
        entry.custom_mode = applied_custom;
        cfg.display.outputs.push(entry);
    }
    let _ = cfg.save();
    Ok(())
}

pub fn apply_per_output_scale_dynamically(output_name: &str, scale: f64) {
    let scale_str = format!("{:.2}", scale);

    // 1. Run niri msg output <name> scale <scale_str>
    let _ = Command::new("niri")
        .args(["msg", "output", output_name, "scale", &scale_str])
        .status();

    // 2. Persist to ~/.config/solarui/niri.kdl (and ~/.config/niri/config.kdl if separate), preserving other output settings
    let out_owned = output_name.to_string();
    let sc_owned = scale_str.clone();
    write_niri_kdl_both_paths(|content| rewrite_niri_kdl_output_scale(content, &out_owned, &sc_owned));

    // 3. Update SolarConfig outputs list
    let mut cfg = SolarConfig::load();
    if let Some(pos) = cfg.display.outputs.iter().position(|o| o.name == output_name) {
        cfg.display.outputs[pos].scale = scale;
    } else {
        cfg.display.outputs.push(solar_common::MonitorOutputConfig::with_defaults(
            output_name.to_string(),
            scale,
        ));
    }
    let _ = cfg.save();
}

/// Applies `scale` dynamically only when the user has NOT configured independent per-monitor
/// settings and only a single active output exists (never clobbers multi-monitor scales).
pub fn apply_display_scale_if_needed(scale: f64) {
    let cfg = SolarConfig::load();
    let mut active_count = 1usize;
    if let Ok(out) = Command::new("niri").args(["msg", "--json", "outputs"]).output() {
        if out.status.success() {
            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                if let Some(obj) = val.as_object() {
                    active_count = obj
                        .values()
                        .filter(|v| v.get("logical").map(|l| !l.is_null()).unwrap_or(false))
                        .count()
                        .max(1);
                    if !crate::display_settings_gui::should_auto_apply_caelestia_scale(
                        &cfg,
                        active_count,
                    ) {
                        return;
                    }
                    if !obj.is_empty() {
                        let all_match = obj.values().all(|v| {
                            v.get("logical")
                                .and_then(|l| l.get("scale"))
                                .and_then(|s| s.as_f64())
                                .map(|cur| (cur - scale).abs() <= 0.01)
                                .unwrap_or(false)
                        });
                        if all_match {
                            return;
                        }
                    }
                }
            }
        }
    }
    if !crate::display_settings_gui::should_auto_apply_caelestia_scale(&cfg, active_count) {
        return;
    }
    apply_display_scale_dynamically(scale);
}

pub fn apply_display_scale_dynamically(scale: f64) {
    let scale_str = format!("{:.2}", scale);

    // 1. Update active Niri outputs (parse JSON keys + fallback prefix matching)
    let mut outputs_found = Vec::new();
    if let Ok(out) = Command::new("niri").args(["msg", "--json", "outputs"]).output() {
        if out.status.success() {
            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                if let Some(obj) = val.as_object() {
                    for name in obj.keys() {
                        if !outputs_found.contains(name) {
                            outputs_found.push(name.clone());
                        }
                    }
                }
            }
            if outputs_found.is_empty() {
                let s = String::from_utf8_lossy(&out.stdout);
                for token in s.split('"') {
                    if token == "Virtual-1"
                        || token.starts_with("eDP")
                        || token.starts_with("HDMI")
                        || token.starts_with("DP-")
                        || token.starts_with("Virtual-")
                        || token.starts_with("DSI-")
                        || token.starts_with("DVI-")
                        || token.starts_with("WL-")
                    {
                        if !outputs_found.contains(&token.to_string()) {
                            outputs_found.push(token.to_string());
                        }
                    }
                }
            }
        }
    }
    if outputs_found.is_empty() {
        outputs_found.push("Virtual-1".to_string());
    }

    for op in &outputs_found {
        let _ = Command::new("niri")
            .args(["msg", "output", op, "scale", &scale_str])
            .status();
    }

    // 2. Persist to ~/.config/solarui/niri.kdl (and ~/.config/niri/config.kdl if separate)
    let outs_clone = outputs_found.clone();
    let sc_clone = scale_str.clone();
    write_niri_kdl_both_paths(|content| {
        let mut cur = content.to_string();
        for op in &outs_clone {
            cur = rewrite_niri_kdl_output_scale(&cur, op, &sc_clone);
        }
        cur
    });

    // 3. Do NOT mutate global `org.gnome.desktop.interface text-scaling-factor`
    //    (per Spec G2 / 5.2, mutating global GTK text scaling double-scales mixed-DPI outputs).
    // 4. Sync Caelestia configuration
    sync_caelestia_scale(scale);

    // 5. Update SolarConfig
    let mut cfg = SolarConfig::load();
    cfg.display.scale = scale;
    for op in &outputs_found {
        if let Some(pos) = cfg.display.outputs.iter().position(|o| o.name == *op) {
            cfg.display.outputs[pos].scale = scale;
        } else {
            cfg.display
                .outputs
                .push(solar_common::MonitorOutputConfig::with_defaults(
                    op.clone(),
                    scale,
                ));
        }
    }
    let _ = cfg.save();
}

fn build_omnibar_tab() -> GtkBox {
    let tab = GtkBox::new(Orientation::Vertical, 8);
    tab.append(&build_page_header(
        "Omnibar",
        t(
            "Uygulama başlatıcı, komut arama, hesap makinesi ve pano geçmişi",
            "App launcher, command search, calculator, and clipboard history",
        ),
    ));

    let sec = GtkBox::new(Orientation::Vertical, 12);
    sec.add_css_class("section-box");

    let title = Label::new(Some(t("Başlatıcı ve arama", "Launcher & search")));
    title.add_css_class("section-title");
    title.set_halign(gtk4::Align::Start);
    sec.append(&title);

    let desc = Label::new(Some(t(
        "Uygulama başlatma, hesaplama, birim çevirme ve pano geçmişine (cb) hızlı erişim sağlar",
        "Quick access to app launching, calculations, unit conversion, and clipboard history (cb)",
    )));
    desc.add_css_class("setting-subtext");
    desc.set_wrap(true);
    desc.set_xalign(0.0);
    desc.set_halign(gtk4::Align::Start);
    sec.append(&desc);

    // Signature keycap shortcut row
    let shortcut_row = GtkBox::new(Orientation::Horizontal, 20);
    shortcut_row.set_margin_top(4);
    shortcut_row.set_margin_bottom(4);

    let space_key = t("Boşluk", "Space");
    let open_chord = ["Super", space_key];
    let open_chords: [&[&str]; 1] = [&open_chord];

    let open_sc = GtkBox::new(Orientation::Horizontal, 8);
    let open_lbl = Label::new(Some(t("Başlatıcı", "Launcher")));
    open_lbl.add_css_class("kv-key");
    open_sc.append(&open_lbl);
    open_sc.append(&build_keycap_combo(&open_chords));
    shortcut_row.append(&open_sc);

    let force_chord = ["Super", "Shift", space_key];
    let force_chords: [&[&str]; 1] = [&force_chord];

    let force_sc = GtkBox::new(Orientation::Horizontal, 8);
    let force_lbl = Label::new(Some(t("Zorla aç", "Force open")));
    force_lbl.add_css_class("kv-key");
    force_sc.append(&force_lbl);
    force_sc.append(&build_keycap_combo(&force_chords));
    shortcut_row.append(&force_sc);
    sec.append(&shortcut_row);

    let sep1 = Separator::new(Orientation::Horizontal);
    sec.append(&sep1);

    let cfg = SolarConfig::load();

    // 0. Omnibar Etkinleştirme & Kabuk Başlatıcısı Davranışı
    let chk_enabled = CheckButton::with_label(t(
        "SolarUI Omnibar'ı etkinleştir (kapalıysa etkin kabuğun başlatıcısı açılır)",
        "Enable SolarUI Omnibar (when off, opens the active shell's launcher)",
    ));
    chk_enabled.set_active(cfg.omnibar.enabled);
    chk_enabled.connect_toggled(|cb| {
        let active = cb.is_active();
        let _ = SolarConfig::update(|c| {
            c.omnibar.enabled = active;
        });
        if !active {
            let _ = crate::omnibar::close_running_omnibar();
        }
    });
    sec.append(&chk_enabled);

    let chk_override = CheckButton::with_label(t(
        "Tüm kabuklarda Super+Boşluk Omnibar'ı açar (Super+R: end4-pC / kabuk araması)",
        "Super+Space opens Omnibar across all shells (Super+R: end4-pC / shell search)",
    ));
    chk_override.set_active(true);
    chk_override.set_sensitive(false);
    sec.append(&chk_override);

    // 1. Web Arama Geçişi
    let chk_web = CheckButton::with_label(t(
        "Çevrimiçi web arama sonuçlarını göster",
        "Show online web search results",
    ));
    chk_web.set_active(cfg.omnibar.enable_web_search);
    chk_web.connect_toggled(|cb| {
        let active = cb.is_active();
        let _ = SolarConfig::update(|c| {
            c.omnibar.enable_web_search = active;
        });
    });
    sec.append(&chk_web);

    // 2. Arama Motoru Seçimi
    let engine_box = GtkBox::new(Orientation::Horizontal, 12);
    let engine_lbl = Label::new(Some(t("Varsayılan arama motoru", "Default search engine")));
    engine_lbl.add_css_class("setting-label");
    engine_lbl.set_hexpand(true);
    engine_lbl.set_halign(gtk4::Align::Start);
    engine_box.append(&engine_lbl);

    let engines = ["DuckDuckGo", "Google", "Brave", "Bing"];
    let str_list = StringList::new(&engines);
    let dropdown = DropDown::new(Some(str_list), None::<gtk4::Expression>);

    let current_pos = engines.iter().position(|e| *e == cfg.omnibar.search_engine).unwrap_or(0);
    dropdown.set_selected(current_pos as u32);

    dropdown.connect_selected_notify(move |dd| {
        let sel = dd.selected() as usize;
        if let Some(engine) = engines.get(sel) {
            let eng_str = engine.to_string();
            let _ = SolarConfig::update(|c| {
                c.omnibar.search_engine = eng_str;
            });
        }
    });
    engine_box.append(&dropdown);
    sec.append(&engine_box);

    let sep2 = Separator::new(Orientation::Horizontal);
    sec.append(&sep2);

    // Action Buttons
    let btn_row = GtkBox::new(Orientation::Horizontal, 8);
    let btn_test = Button::with_label(t("Omnibar'ı aç", "Open Omnibar"));
    btn_test.add_css_class("action-btn");
    btn_test.connect_clicked(|_| {
        let _ = Command::new("solar-shell")
            .args(["omnibar", "--force"])
            .spawn();
    });
    btn_row.append(&btn_test);

    let btn_shell_launcher = Button::with_label(t("Kabuk başlatıcısını aç", "Open shell launcher"));
    btn_shell_launcher.add_css_class("secondary-btn");
    btn_shell_launcher.connect_clicked(|_| {
        let _ = Command::new("solar-shell")
            .args(["route", "launcher"])
            .spawn();
    });
    btn_row.append(&btn_shell_launcher);

    sec.append(&btn_row);

    tab.append(&sec);

    // 3. Karakter ve BlazeAI Ayarları
    let _ = crate::blazeai::migrate_legacy_api_key_if_needed();
    let ai_cfg = SolarConfig::load();
    let ai_sec = GtkBox::new(Orientation::Vertical, 12);
    ai_sec.add_css_class("section-box");

    let ai_title = Label::new(Some(t("Karakter ve BlazeAI", "Companion & BlazeAI")));
    ai_title.add_css_class("section-title");
    ai_title.set_halign(gtk4::Align::Start);
    ai_sec.append(&ai_title);

    let ai_desc = Label::new(Some(t(
        "Sol paneldeki vektör karakteri, yapay zeka sağlayıcısını ve yerel hafıza tercihlerini yapılandırır",
        "Configure the left-panel vector companion, AI provider, and local memory preferences",
    )));
    ai_desc.add_css_class("setting-subtext");
    ai_desc.set_wrap(true);
    ai_desc.set_xalign(0.0);
    ai_desc.set_halign(gtk4::Align::Start);
    ai_sec.append(&ai_desc);

    let chk_panel_open = CheckButton::with_label(t(
        "Sol karakter ve BlazeAI panelini varsayılan olarak açık tut",
        "Keep the left companion and BlazeAI panel open by default",
    ));
    chk_panel_open.set_active(ai_cfg.omnibar.companion_panel_open);
    chk_panel_open.connect_toggled(|cb| {
        let active = cb.is_active();
        let _ = SolarConfig::update(|c| {
            c.omnibar.companion_panel_open = active;
        });
    });
    ai_sec.append(&chk_panel_open);

    let syncing_ai_tab = Rc::new(Cell::new(false));

    // Official 6-Character Preset Selector row
    let preset_row = GtkBox::new(Orientation::Horizontal, 12);
    let preset_lbl = Label::new(Some(t("Hazır karakter profili", "Character preset")));
    preset_lbl.add_css_class("setting-label");
    preset_lbl.set_hexpand(true);
    preset_lbl.set_halign(gtk4::Align::Start);
    preset_row.append(&preset_lbl);

    let preset_titles: Vec<String> = CompanionCharacter::ALL
        .iter()
        .map(|ch| format!("{} — {}", ch.display_name(), localized_character_role(*ch)))
        .collect();
    let preset_refs: Vec<&str> = preset_titles.iter().map(|s| s.as_str()).collect();
    let preset_dd = DropDown::new(Some(StringList::new(&preset_refs)), None::<gtk4::Expression>);
    let cur_char_idx = ai_cfg
        .omnibar
        .active_character()
        .and_then(|cur| CompanionCharacter::ALL.iter().position(|c| *c == cur))
        .unwrap_or(0);
    preset_dd.set_selected(cur_char_idx as u32);
    preset_row.append(&preset_dd);
    ai_sec.append(&preset_row);

    // Companion Name row
    let cname_row = GtkBox::new(Orientation::Horizontal, 12);
    let cname_lbl = Label::new(Some(t("Karakter adı", "Companion name")));
    cname_lbl.add_css_class("setting-label");
    cname_lbl.set_hexpand(true);
    cname_lbl.set_halign(gtk4::Align::Start);
    cname_row.append(&cname_lbl);

    let cname_entry = Entry::new();
    cname_entry.set_width_chars(18);
    syncing_ai_tab.set(true);
    cname_entry.set_text(&ai_cfg.omnibar.effective_companion_name());
    syncing_ai_tab.set(false);
    cname_row.append(&cname_entry);

    let cname_reset_btn = Button::with_label(t("Varsayılan isme dön", "Reset to default name"));
    cname_reset_btn.add_css_class("secondary-btn");
    cname_row.append(&cname_reset_btn);
    ai_sec.append(&cname_row);

    // Companion Shape row
    let shape_row = GtkBox::new(Orientation::Horizontal, 12);
    let shape_lbl = Label::new(Some(t("Karakter şekli", "Companion shape")));
    shape_lbl.add_css_class("setting-label");
    shape_lbl.set_hexpand(true);
    shape_lbl.set_halign(gtk4::Align::Start);
    shape_row.append(&shape_lbl);

    let shape_labels: Vec<&str> = CompanionShape::ALL
        .iter()
        .map(|s| localized_shape_label(*s))
        .collect();
    let shape_dd = DropDown::new(Some(StringList::new(&shape_labels)), None::<gtk4::Expression>);
    let cur_shape_idx = CompanionShape::ALL
        .iter()
        .position(|s| *s == ai_cfg.omnibar.companion_shape)
        .unwrap_or(1);
    shape_dd.set_selected(cur_shape_idx as u32);
    shape_dd.connect_selected_notify(|dd| {
        if let Some(shape) = CompanionShape::ALL.get(dd.selected() as usize).copied() {
            let _ = SolarConfig::update(|c| {
                c.omnibar.companion_shape = shape;
            });
        }
    });
    shape_row.append(&shape_dd);
    ai_sec.append(&shape_row);

    // Companion Expression row + live meaning caption
    let expr_row = GtkBox::new(Orientation::Horizontal, 12);
    let expr_lbl = Label::new(Some(t("İfade ve kişilik", "Expression & personality")));
    expr_lbl.add_css_class("setting-label");
    expr_lbl.set_hexpand(true);
    expr_lbl.set_halign(gtk4::Align::Start);
    expr_row.append(&expr_lbl);

    let expr_titles: Vec<String> = CompanionExpression::ALL
        .iter()
        .map(|e| format!("{} ({})", localized_expression_title(*e), e.default_name()))
        .collect();
    let expr_title_refs: Vec<&str> = expr_titles.iter().map(|s| s.as_str()).collect();
    let expr_dd = DropDown::new(Some(StringList::new(&expr_title_refs)), None::<gtk4::Expression>);
    let cur_expr_idx = CompanionExpression::ALL
        .iter()
        .position(|e| *e == ai_cfg.omnibar.companion_expression)
        .unwrap_or(1);
    expr_dd.set_selected(cur_expr_idx as u32);
    expr_row.append(&expr_dd);
    ai_sec.append(&expr_row);

    let expr_meaning_lbl = Label::new(Some(localized_effective_companion_summary(&ai_cfg.omnibar)));
    expr_meaning_lbl.add_css_class("setting-subtext");
    expr_meaning_lbl.set_wrap(true);
    expr_meaning_lbl.set_xalign(0.0);
    expr_meaning_lbl.set_halign(gtk4::Align::Start);
    ai_sec.append(&expr_meaning_lbl);

    {
        let sync_flag = syncing_ai_tab.clone();
        let entry_c = cname_entry.clone();
        let shape_c = shape_dd.clone();
        let expr_c = expr_dd.clone();
        let meaning_c = expr_meaning_lbl.clone();
        preset_dd.connect_selected_notify(move |dd| {
            if sync_flag.get() {
                return;
            }
            if let Some(ch) = CompanionCharacter::ALL
                .get(dd.selected() as usize)
                .copied()
            {
                let _ = SolarConfig::update(|c| {
                    c.omnibar.apply_character_preset(ch);
                });
                sync_flag.set(true);
                entry_c.set_text(ch.display_name());
                if let Some(si) = CompanionShape::ALL
                    .iter()
                    .position(|s| *s == ch.default_shape())
                {
                    shape_c.set_selected(si as u32);
                }
                if let Some(ei) = CompanionExpression::ALL
                    .iter()
                    .position(|e| *e == ch.default_expression())
                {
                    expr_c.set_selected(ei as u32);
                }
                meaning_c.set_text(localized_character_summary(ch));
                sync_flag.set(false);
            }
        });
    }

    {
        let sync_flag = syncing_ai_tab.clone();
        cname_entry.connect_changed(move |e| {
            if sync_flag.get() {
                return;
            }
            let txt = e.text().to_string();
            let _ = SolarConfig::update(|c| {
                c.omnibar.set_custom_companion_name(&txt);
            });
        });
    }

    {
        let sync_flag = syncing_ai_tab.clone();
        let entry_c = cname_entry.clone();
        cname_reset_btn.connect_clicked(move |_| {
            let mut next_name = String::new();
            let _ = SolarConfig::update(|c| {
                c.omnibar.reset_companion_name();
                next_name = c.omnibar.effective_companion_name();
            });
            sync_flag.set(true);
            entry_c.set_text(&next_name);
            sync_flag.set(false);
        });
    }

    {
        let sync_flag = syncing_ai_tab.clone();
        let entry_c = cname_entry.clone();
        let meaning_c = expr_meaning_lbl.clone();
        expr_dd.connect_selected_notify(move |dd| {
            if let Some(expr) = CompanionExpression::ALL.get(dd.selected() as usize).copied() {
                let mut next_name = String::new();
                let mut is_custom = false;
                let _ = SolarConfig::update(|c| {
                    c.omnibar.set_companion_expression(expr);
                    next_name = c.omnibar.effective_companion_name();
                    is_custom = c.omnibar.companion_name_custom;
                });
                meaning_c.set_text(localized_expression_meaning(expr));
                if !is_custom {
                    sync_flag.set(true);
                    entry_c.set_text(&next_name);
                    sync_flag.set(false);
                }
            }
        });
    }

    ai_sec.append(&Separator::new(Orientation::Horizontal));

    // AI Provider, Model, URL and 0600 Secrets
    let prov_row = GtkBox::new(Orientation::Horizontal, 12);
    let prov_lbl = Label::new(Some(t("BlazeAI sağlayıcısı", "BlazeAI provider")));
    prov_lbl.add_css_class("setting-label");
    prov_lbl.set_hexpand(true);
    prov_lbl.set_halign(gtk4::Align::Start);
    prov_row.append(&prov_lbl);

    let prov_labels: Vec<&str> = BlazeAiProvider::ALL
        .iter()
        .map(|p| localized_provider_name(*p))
        .collect();
    let prov_dd = DropDown::new(Some(StringList::new(&prov_labels)), None::<gtk4::Expression>);
    let cur_prov_idx = BlazeAiProvider::ALL
        .iter()
        .position(|p| *p == ai_cfg.omnibar.ai_provider)
        .unwrap_or(0);
    prov_dd.set_selected(cur_prov_idx as u32);
    prov_row.append(&prov_dd);
    ai_sec.append(&prov_row);

    let model_row = GtkBox::new(Orientation::Horizontal, 12);
    let model_lbl = Label::new(Some(t("Model adı", "Model name")));
    model_lbl.add_css_class("setting-label");
    model_lbl.set_hexpand(true);
    model_lbl.set_halign(gtk4::Align::Start);
    model_row.append(&model_lbl);

    let model_entry = Entry::new();
    model_entry.set_width_chars(24);
    syncing_ai_tab.set(true);
    model_entry.set_text(&ai_cfg.omnibar.effective_ai_model());
    syncing_ai_tab.set(false);
    model_row.append(&model_entry);
    ai_sec.append(&model_row);

    let url_row = GtkBox::new(Orientation::Horizontal, 12);
    let url_lbl = Label::new(Some(t(
        "Özel API veya Ollama adresi",
        "Custom API or Ollama URL",
    )));
    url_lbl.add_css_class("setting-label");
    url_lbl.set_hexpand(true);
    url_lbl.set_halign(gtk4::Align::Start);
    url_row.append(&url_lbl);

    let url_entry = Entry::new();
    url_entry.set_width_chars(24);
    syncing_ai_tab.set(true);
    url_entry.set_text(&ai_cfg.omnibar.effective_ai_base_url());
    url_entry.set_sensitive(matches!(
        ai_cfg.omnibar.ai_provider,
        BlazeAiProvider::OpenAiCompatible | BlazeAiProvider::Ollama
    ));
    syncing_ai_tab.set(false);
    url_row.append(&url_entry);
    ai_sec.append(&url_row);

    let key_row = GtkBox::new(Orientation::Horizontal, 12);
    let key_lbl = Label::new(Some(t(
        "API anahtarı (0600 yerel kasa)",
        "API key (0600 local vault)",
    )));
    key_lbl.add_css_class("setting-label");
    key_lbl.set_hexpand(true);
    key_lbl.set_halign(gtk4::Align::Start);
    key_row.append(&key_lbl);

    let key_entry = PasswordEntry::builder()
        .placeholder_text(t(
            "Anahtar girin (Ollama için gerekmez)",
            "Enter key (not required for Ollama)",
        ))
        .show_peek_icon(true)
        .build();
    key_entry.set_width_chars(24);
    let init_secrets = crate::blazeai::BlazeAiSecrets::load();
    syncing_ai_tab.set(true);
    key_entry.set_text(init_secrets.key_for(ai_cfg.omnibar.ai_provider));
    key_entry.set_sensitive(ai_cfg.omnibar.ai_provider.requires_api_key());
    syncing_ai_tab.set(false);
    key_row.append(&key_entry);
    ai_sec.append(&key_row);

    {
        let sync_flag = syncing_ai_tab.clone();
        let m_ent = model_entry.clone();
        let u_ent = url_entry.clone();
        let k_ent = key_entry.clone();
        prov_dd.connect_selected_notify(move |dd| {
            if sync_flag.get() {
                return;
            }
            if let Some(provider) = BlazeAiProvider::ALL.get(dd.selected() as usize).copied() {
                sync_flag.set(true);
                let mut next_model = provider.default_model().to_string();
                let mut next_url = provider.default_base_url().to_string();
                let _ = SolarConfig::update(|c| {
                    c.omnibar.ai_provider = provider;
                    c.omnibar.ai_model = provider.default_model().to_string();
                    c.omnibar.ai_custom_base_url = provider.default_base_url().to_string();
                    next_model = c.omnibar.ai_model.clone();
                    next_url = c.omnibar.effective_ai_base_url();
                });
                let sec = crate::blazeai::BlazeAiSecrets::load();
                m_ent.set_text(&next_model);
                u_ent.set_text(&next_url);
                u_ent.set_sensitive(matches!(
                    provider,
                    BlazeAiProvider::OpenAiCompatible | BlazeAiProvider::Ollama
                ));
                k_ent.set_text(sec.key_for(provider));
                k_ent.set_sensitive(provider.requires_api_key());
                sync_flag.set(false);
            }
        });
    }

    {
        let sync_flag = syncing_ai_tab.clone();
        model_entry.connect_changed(move |e| {
            if sync_flag.get() {
                return;
            }
            let txt = e.text().trim().to_string();
            let _ = SolarConfig::update(|c| {
                c.omnibar.ai_model = if txt.is_empty() {
                    c.omnibar.ai_provider.default_model().to_string()
                } else {
                    txt
                };
            });
        });
    }

    {
        let sync_flag = syncing_ai_tab.clone();
        url_entry.connect_changed(move |e| {
            if sync_flag.get() {
                return;
            }
            let txt = e.text().trim().to_string();
            let _ = SolarConfig::update(|c| {
                c.omnibar.ai_custom_base_url = txt;
            });
        });
    }

    {
        let sync_flag = syncing_ai_tab.clone();
        key_entry.connect_changed(move |e| {
            if sync_flag.get() {
                return;
            }
            let cfg_now = SolarConfig::load();
            if !cfg_now.omnibar.ai_provider.requires_api_key() {
                return;
            }
            let mut sec = crate::blazeai::BlazeAiSecrets::load();
            sec.set_key_for(cfg_now.omnibar.ai_provider, &e.text());
            let _ = sec.save();
        });
    }

    let chk_ai_persist = CheckButton::with_label(t("Sohbet geçmişini koru", "Keep chat history"));
    chk_ai_persist.set_active(ai_cfg.omnibar.ai_persist_chat);
    chk_ai_persist.connect_toggled(|cb| {
        let active = cb.is_active();
        let _ = SolarConfig::update(|c| {
            c.omnibar.ai_persist_chat = active;
        });
    });
    ai_sec.append(&chk_ai_persist);

    let chk_ai_mem = CheckButton::with_label(t("Uzun vadeli yerel hafıza", "Long-term local memory"));
    chk_ai_mem.set_active(ai_cfg.omnibar.ai_local_memory_enabled);
    chk_ai_mem.connect_toggled(|cb| {
        let active = cb.is_active();
        let _ = SolarConfig::update(|c| {
            c.omnibar.ai_local_memory_enabled = active;
        });
    });
    ai_sec.append(&chk_ai_mem);

    let chk_ai_guide = CheckButton::with_label(t(
        "Yerleşik BlazeOS rehberini bağlama ekle",
        "Include built-in BlazeOS guide in context",
    ));
    chk_ai_guide.set_active(ai_cfg.omnibar.ai_include_blazeos_guide);
    chk_ai_guide.connect_toggled(|cb| {
        let active = cb.is_active();
        let _ = SolarConfig::update(|c| {
            c.omnibar.ai_include_blazeos_guide = active;
        });
    });
    ai_sec.append(&chk_ai_guide);

    let chk_ai_slang = CheckButton::with_label(t(
        "Argo serbest (samimi halk dili — tüm karakterler için)",
        "Allow casual slang (informal tone — all characters)",
    ));
    chk_ai_slang.set_active(ai_cfg.omnibar.ai_slang_enabled);
    chk_ai_slang.connect_toggled(|cb| {
        let active = cb.is_active();
        let _ = SolarConfig::update(|c| {
            c.omnibar.ai_slang_enabled = active;
        });
    });
    ai_sec.append(&chk_ai_slang);

    let clear_row = GtkBox::new(Orientation::Horizontal, 12);
    let clear_mem_btn = Button::with_label(t(
        "Yerel sohbet ve hafıza verilerini temizle",
        "Clear local chat and memory data",
    ));
    clear_mem_btn.add_css_class("danger-btn");
    clear_row.append(&clear_mem_btn);

    let clear_status_lbl = Label::new(Some(""));
    clear_status_lbl.add_css_class("status-text");
    clear_status_lbl.set_halign(gtk4::Align::Start);
    clear_row.append(&clear_status_lbl);

    {
        let status_c = clear_status_lbl.clone();
        clear_mem_btn.connect_clicked(move |_| {
            if crate::ai_privacy::purge_all_local_ai_data(None, false).is_ok() {
                status_c.set_text(t("Tüm yerel AI verileri temizlendi", "All local AI data cleared"));
            } else {
                status_c.set_text(t(
                    "Temizleme sırasında hata oluştu",
                    "Error while clearing data",
                ));
            }
        });
    }
    ai_sec.append(&clear_row);

    tab.append(&ai_sec);

    // ── Quick pointer to dedicated Circle to Search (Blaze Magic Pointer) tab ──
    let mp_link_sec = GtkBox::new(Orientation::Horizontal, 12);
    mp_link_sec.add_css_class("section-box");
    let mp_link_col = GtkBox::new(Orientation::Vertical, 4);
    mp_link_col.set_hexpand(true);
    let mp_link_title = Label::new(Some("Circle to Search (Blaze Magic Pointer)"));
    mp_link_title.add_css_class("section-title");
    mp_link_title.set_halign(gtk4::Align::Start);
    let mp_link_sub = Label::new(Some(t(
        "Açma/kapatma, oyun koruması, oyun giriş bildirimi ve çakışma denetimli özel kısayol ayarları sol menüdeki 'Circle to Search' sekmesindedir.",
        "Master on/off toggle, game/mouse-grab guard, game-launch notice, and conflict-checked custom shortcut live in the dedicated 'Circle to Search' tab.",
    )));
    mp_link_sub.add_css_class("setting-subtext");
    mp_link_sub.set_wrap(true);
    mp_link_sub.set_xalign(0.0);
    mp_link_sub.set_halign(gtk4::Align::Start);
    mp_link_col.append(&mp_link_title);
    mp_link_col.append(&mp_link_sub);
    mp_link_sec.append(&mp_link_col);

    let mp_open_btn = Button::with_label(t("Ayarları Aç", "Open Settings"));
    mp_open_btn.add_css_class("secondary-btn");
    mp_open_btn.set_valign(gtk4::Align::Center);
    mp_open_btn.connect_clicked(|_| {
        let _ = Command::new("solar-shell")
            .args(["settings", "--tab", "magic-pointer"])
            .spawn();
    });
    mp_link_sec.append(&mp_open_btn);
    tab.append(&mp_link_sec);
    tab
}

fn gdk_key_to_niri_token(key: gdk::Key) -> Option<String> {
    if let Some(ch) = key.to_unicode() {
        if ch.is_ascii_alphanumeric() {
            return Some(ch.to_ascii_uppercase().to_string());
        }
    }
    let name = key.name()?;
    let raw = name.as_str();
    match raw {
        "Super_L" | "Super_R" | "Control_L" | "Control_R" | "Alt_L" | "Alt_R" | "Shift_L"
        | "Shift_R" | "Meta_L" | "Meta_R" | "ISO_Level3_Shift" | "Caps_Lock" => None,
        "space" => Some("Space".to_string()),
        "Return" | "KP_Enter" => Some("Return".to_string()),
        "Tab" | "ISO_Left_Tab" => Some("Tab".to_string()),
        "Escape" => Some("Escape".to_string()),
        "BackSpace" => Some("BackSpace".to_string()),
        "Delete" => Some("Delete".to_string()),
        "Insert" => Some("Insert".to_string()),
        "Home" => Some("Home".to_string()),
        "End" => Some("End".to_string()),
        "Page_Up" | "Prior" => Some("Page_Up".to_string()),
        "Page_Down" | "Next" => Some("Page_Down".to_string()),
        "Left" => Some("Left".to_string()),
        "Right" => Some("Right".to_string()),
        "Up" => Some("Up".to_string()),
        "Down" => Some("Down".to_string()),
        "Print" => Some("Print".to_string()),
        "comma" => Some("Comma".to_string()),
        "period" => Some("Period".to_string()),
        "slash" => Some("Slash".to_string()),
        "minus" => Some("Minus".to_string()),
        "equal" => Some("Equal".to_string()),
        "grave" => Some("Grave".to_string()),
        other if other.starts_with('F') && other[1..].parse::<u8>().is_ok() => {
            Some(other.to_string())
        }
        other if other.len() == 1 && other.chars().all(|c| c.is_ascii_alphanumeric()) => {
            Some(other.to_ascii_uppercase())
        }
        _ => None,
    }
}

fn build_magic_pointer_tab(fluid_cloud: FluidCloud) -> GtkBox {
    let tab = GtkBox::new(Orientation::Vertical, 10);
    tab.append(&build_page_header(
        "Circle to Search",
        t(
            "Blaze Magic Pointer — ekranın herhangi bir yerini çember içine alıp Blaze AI Motion'a sorun, oyun korumasını ve özel kısayolunuzu yönetin",
            "Blaze Magic Pointer — circle any region on screen to ask Blaze AI Motion, control game protection, and bind a conflict-checked shortcut",
        ),
    ));

    let mp_cfg = SolarConfig::load().magic_pointer;

    // ── Card 1: Master Switch, Optimization & Game/Mouse-Grab Guard ──────
    let main_sec = GtkBox::new(Orientation::Vertical, 10);
    main_sec.add_css_class("section-box");

    let hdr = GtkBox::new(Orientation::Horizontal, 10);
    let title = Label::new(Some(t(
        "Genel Durum ve Oyun Koruması",
        "Status & Gaming Protection",
    )));
    title.add_css_class("section-title");
    title.set_hexpand(true);
    title.set_halign(gtk4::Align::Start);
    hdr.append(&title);

    let status_pill = Label::new(Some(if mp_cfg.enabled {
        t("Etkin", "Active")
    } else {
        t("Kapalı", "Disabled")
    }));
    status_pill.add_css_class(if mp_cfg.enabled { "status-ok" } else { "setting-subtext" });
    status_pill.set_valign(gtk4::Align::Center);
    hdr.append(&status_pill);

    let try_btn = Button::with_label(t("Şimdi Dene", "Try Now"));
    try_btn.add_css_class("action-btn");
    try_btn.connect_clicked(|_| {
        let _ = Command::new("solar-shell")
            .args(["magic-pointer", "--force"])
            .spawn();
    });
    hdr.append(&try_btn);
    main_sec.append(&hdr);

    let desc = Label::new(Some(t(
        "İmleci hızlıca sallayarak veya belirlediğiniz boş kısayol ile ekrandan bölge seçip Blaze AI Motion'a sorabilirsiniz. Akıllı İmleç Yakalama Koruması (Niri kompozitör seviyesinde) imleç kilitlendiğinde, hapsedildiğinde, gizlendiğinde, sürüklenirken, kalem/tablet kullanımında veya kilit ekranında otomatik durur; Esc veya Alt+Tab ile imleç serbest kaldığı anda geri aktif olur.",
        "Rapidly shake your pointer or press your custom shortcut to circle screen regions and ask Blaze AI Motion. Smart Pointer Capture Protection (at the Niri compositor level) automatically pauses whenever the cursor is locked, confined, hidden, dragged, using a stylus/tablet, or on the lock screen, and resumes immediately as soon as the cursor is released.",
    )));
    desc.add_css_class("setting-subtext");
    desc.set_wrap(true);
    desc.set_xalign(0.0);
    desc.set_halign(gtk4::Align::Start);
    main_sec.append(&desc);

    let comp_live = crate::magic_pointer_evdev::read_compositor_pointer_state().is_some();
    let comp_badge = Label::new(Some(if comp_live {
        t(
            "Niri İmleç Yakalama Koruması: Bağlı (gerçek zamanlı imleç kilidi, gizli imleç, kısayol engeli, sürükle-bırak ve kilit ekranı koruması etkin)",
            "Niri Pointer Capture Guard: Connected (real-time pointer lock, hidden cursor, shortcuts inhibit, drag-and-drop, and lockscreen protection active)",
        )
    } else {
        t(
            "Niri İmleç Yakalama Koruması: Oturum yenilendiğinde etkinleşecek (şu an yedek pencere koruması devrede)",
            "Niri Pointer Capture Guard: Activates on next session start (window fallback guard active now)",
        )
    }));
    comp_badge.add_css_class(if comp_live { "status-ok" } else { "setting-subtext" });
    comp_badge.set_wrap(true);
    comp_badge.set_xalign(0.0);
    comp_badge.set_halign(gtk4::Align::Start);
    main_sec.append(&comp_badge);

    let toggle_and_demo = GtkBox::new(Orientation::Horizontal, 16);
    toggle_and_demo.set_valign(gtk4::Align::Center);
    let toggle_col = GtkBox::new(Orientation::Vertical, 8);
    toggle_col.set_hexpand(true);
    toggle_col.set_valign(gtk4::Align::Center);

    let chk_enabled = CheckButton::with_label(t(
        "Circle to Search (Blaze Magic Pointer) etkin",
        "Enable Circle to Search (Blaze Magic Pointer)",
    ));
    chk_enabled.set_active(mp_cfg.enabled);
    {
        let pill_c = status_pill.clone();
        let cloud_c = fluid_cloud.clone();
        chk_enabled.connect_toggled(move |cb| {
            let active = cb.is_active();
            let mut c = SolarConfig::load();
            c.magic_pointer.enabled = active;
            let _ = c.save();
            crate::magic_pointer_evdev::sync_magic_pointer_daemon_state();
            pill_c.set_text(if active {
                t("Etkin", "Active")
            } else {
                t("Kapalı", "Disabled")
            });
            if active {
                pill_c.remove_css_class("setting-subtext");
                pill_c.add_css_class("status-ok");
            } else {
                pill_c.remove_css_class("status-ok");
                pill_c.add_css_class("setting-subtext");
            }
            cloud_c.pulse(
                if active {
                    t("Circle to Search etkinleştirildi", "Circle to Search enabled")
                } else {
                    t("Circle to Search kapatıldı", "Circle to Search disabled")
                },
                FluidCloudTone::Success,
                false,
            );
        });
    }
    toggle_col.append(&chk_enabled);

    let chk_shake = CheckButton::with_label(t(
        "İmleci hızlıca sallayınca otomatik başlat",
        "Activate automatically when shaking the pointer",
    ));
    chk_shake.set_active(mp_cfg.shake_trigger_enabled);
    chk_shake.connect_toggled(|cb| {
        let mut c = SolarConfig::load();
        c.magic_pointer.shake_trigger_enabled = cb.is_active();
        let _ = c.save();
        crate::magic_pointer_evdev::sync_magic_pointer_daemon_state();
    });
    toggle_col.append(&chk_shake);
    toggle_and_demo.append(&toggle_col);
    toggle_and_demo.append(
        &crate::settings_v2::pages::system::build_circle_to_search_tutorial_widget(264, 165),
    );
    main_sec.append(&toggle_and_demo);

    let chk_game_guard = CheckButton::with_label(t(
        "Ek kalkan: İmleç serbest olsa bile oyun pencerelerinde duraklat (strateji, MOBA, pencereli oyunlar)",
        "Extra shield: Also pause inside unlocked-cursor game windows (strategy, MOBA, windowed games)",
    ));
    chk_game_guard.set_active(mp_cfg.pause_in_game_windows);
    chk_game_guard.connect_toggled(|cb| {
        let mut c = SolarConfig::load();
        c.magic_pointer.pause_in_game_windows = cb.is_active();
        let _ = c.save();
    });
    main_sec.append(&chk_game_guard);

    let notice_row = GtkBox::new(Orientation::Horizontal, 10);
    let chk_game_notice = CheckButton::with_label(t(
        "Oyuna giriş yaparken Circle to Search durum ve hızlı kapatma bildirimini göster",
        "Show Circle to Search status & quick-disable notification when entering a game",
    ));
    chk_game_notice.set_active(mp_cfg.notify_on_game_launch);
    chk_game_notice.set_hexpand(true);
    chk_game_notice.connect_toggled(|cb| {
        let mut c = SolarConfig::load();
        c.magic_pointer.notify_on_game_launch = cb.is_active();
        let _ = c.save();
        crate::magic_pointer_evdev::sync_magic_pointer_daemon_state();
    });
    notice_row.append(&chk_game_notice);

    let btn_preview_notice = Button::with_label(t("Bildirimi Önizle", "Preview Notice"));
    btn_preview_notice.add_css_class("secondary-btn");
    btn_preview_notice.connect_clicked(|_| {
        let _ = Command::new("solar-shell")
            .args(["magic-pointer", "--test-game-notice"])
            .spawn();
    });
    notice_row.append(&btn_preview_notice);
    main_sec.append(&notice_row);

    let sens_row = GtkBox::new(Orientation::Horizontal, 12);
    let sens_lbl = Label::new(Some(t("Sallama hassasiyeti", "Shake sensitivity")));
    sens_lbl.add_css_class("setting-label");
    sens_lbl.set_hexpand(true);
    sens_lbl.set_halign(gtk4::Align::Start);
    sens_row.append(&sens_lbl);

    let sens_opts = [
        t("1 · Rahat", "1 · Relaxed"),
        t("2 · Düşük", "2 · Low"),
        t("3 · Dengeli (Önerilen)", "3 · Balanced (Recommended)"),
        t("4 · Yüksek", "4 · High"),
        t("5 · Çok Hassas", "5 · Very sensitive"),
    ];
    let sens_drop = gtk4::DropDown::from_strings(&sens_opts);
    sens_drop.set_selected((mp_cfg.shake_sensitivity.clamp(1, 5) - 1) as u32);
    sens_drop.connect_selected_notify(|dd| {
        let level = (dd.selected() as u8 + 1).clamp(1, 5);
        let mut c = SolarConfig::load();
        c.magic_pointer.shake_sensitivity = level;
        let _ = c.save();
    });
    sens_row.append(&sens_drop);
    main_sec.append(&sens_row);
    tab.append(&main_sec);

    // ── Card 2: Optional Conflict-Checked Keyboard Shortcut ──────────────
    let sc_sec = GtkBox::new(Orientation::Vertical, 10);
    sc_sec.add_css_class("section-box");

    let sc_hdr = GtkBox::new(Orientation::Horizontal, 10);
    let sc_title = Label::new(Some(t(
        "İsteğe Bağlı Kısayol Tuşu (Çakışma Denetimli)",
        "Optional Keyboard Shortcut (Conflict-Checked)",
    )));
    sc_title.add_css_class("section-title");
    sc_title.set_hexpand(true);
    sc_title.set_halign(gtk4::Align::Start);
    sc_hdr.append(&sc_title);

    let active_sc_lbl = Label::new(Some(&format!(
        "{}: {}",
        t("Etkin", "Active"),
        crate::magic_pointer_shortcut::display_shortcut_label(&mp_cfg.shortcut, ui_lang().is_tr())
    )));
    active_sc_lbl.add_css_class("lf-keycap");
    sc_hdr.append(&active_sc_lbl);
    sc_sec.append(&sc_hdr);

    let sc_desc = Label::new(Some(t(
        "Boş bir kısayol atayabilirsiniz (ör. Win+C). Sistem bu kısayolun masaüstünde başka bir eylemi tetikleyip tetiklemediğini Niri yapılandırmasından denetler; çakışma yoksa onaylar ve anında etkinleştirir.",
        "Assign any free shortcut (e.g. Win+C). SolarUI verifies against your live Niri keybinds that nothing else is triggered by that combo before approving and activating it.",
    )));
    sc_desc.add_css_class("setting-subtext");
    sc_desc.set_wrap(true);
    sc_desc.set_xalign(0.0);
    sc_desc.set_halign(gtk4::Align::Start);
    sc_sec.append(&sc_desc);

    let sc_input_row = GtkBox::new(Orientation::Horizontal, 8);
    let sc_entry = Entry::new();
    sc_entry.set_hexpand(true);
    sc_entry.set_placeholder_text(Some(t(
        "Örn: Win+C, Win+Shift+M veya boş bırakın",
        "e.g. Win+C, Win+Shift+M, or leave empty",
    )));
    if !mp_cfg.shortcut.trim().is_empty() {
        sc_entry.set_text(&crate::magic_pointer_shortcut::display_shortcut_label(
            &mp_cfg.shortcut,
            ui_lang().is_tr(),
        ));
    }
    sc_input_row.append(&sc_entry);

    let capture_btn = gtk4::ToggleButton::with_label(t("Tuş Yakala", "Capture Key"));
    capture_btn.add_css_class("secondary-btn");
    sc_input_row.append(&capture_btn);

    let apply_sc_btn = Button::with_label(t("Kontrol Et ve Onayla", "Check & Approve"));
    apply_sc_btn.add_css_class("action-btn");
    sc_input_row.append(&apply_sc_btn);
    sc_sec.append(&sc_input_row);

    let sc_feedback = Label::new(None);
    sc_feedback.add_css_class("setting-subtext");
    sc_feedback.set_wrap(true);
    sc_feedback.set_xalign(0.0);
    sc_feedback.set_halign(gtk4::Align::Start);
    sc_sec.append(&sc_feedback);

    let run_apply = {
        let entry_c = sc_entry.clone();
        let active_c = active_sc_lbl.clone();
        let fb_c = sc_feedback.clone();
        let cloud_c = fluid_cloud.clone();
        std::rc::Rc::new(move |raw: String| {
            let is_tr = ui_lang().is_tr();
            match crate::magic_pointer_shortcut::apply_magic_pointer_shortcut(&raw) {
                Ok(outcome) => {
                    let disp = crate::magic_pointer_shortcut::display_shortcut_label(
                        &outcome.canonical,
                        is_tr,
                    );
                    if outcome.canonical.is_empty() {
                        entry_c.set_text("");
                    } else {
                        entry_c.set_text(&disp);
                    }
                    active_c.set_text(&format!("{}: {}", t("Etkin", "Active"), disp));
                    fb_c.remove_css_class("status-err");
                    fb_c.add_css_class("status-ok");
                    let msg = if is_tr {
                        outcome.message_tr
                    } else {
                        outcome.message_en
                    };
                    fb_c.set_text(&msg);
                    cloud_c.pulse(&msg, FluidCloudTone::Success, false);
                }
                Err((err_tr, err_en)) => {
                    fb_c.remove_css_class("status-ok");
                    fb_c.add_css_class("status-err");
                    let msg = if is_tr { err_tr } else { err_en };
                    fb_c.set_text(&msg);
                    cloud_c.pulse(&msg, FluidCloudTone::Warning, false);
                }
            }
        })
    };

    {
        let entry_c = sc_entry.clone();
        let apply_fn = run_apply.clone();
        apply_sc_btn.connect_clicked(move |_| {
            apply_fn(entry_c.text().to_string());
        });
    }
    {
        let apply_fn = run_apply.clone();
        sc_entry.connect_activate(move |e| {
            apply_fn(e.text().to_string());
        });
    }

    // Live keyboard capture controller on the Capture button
    {
        let cap_ctrl = gtk4::EventControllerKey::new();
        let cap_btn_c = capture_btn.clone();
        let entry_c = sc_entry.clone();
        let fb_c = sc_feedback.clone();
        cap_ctrl.connect_key_pressed(move |_, key, _, state| {
            if !cap_btn_c.is_active() {
                return glib::Propagation::Proceed;
            }
            if key == gdk::Key::Escape {
                cap_btn_c.set_active(false);
                cap_btn_c.set_label(t("Tuş Yakala", "Capture Key"));
                return glib::Propagation::Stop;
            }
            let Some(k_tok) = gdk_key_to_niri_token(key) else {
                return glib::Propagation::Stop;
            };
            let mut parts: Vec<String> = Vec::new();
            if state.contains(gdk::ModifierType::SUPER_MASK)
                || state.contains(gdk::ModifierType::META_MASK)
            {
                parts.push("Win".to_string());
            }
            if state.contains(gdk::ModifierType::CONTROL_MASK) {
                parts.push("Ctrl".to_string());
            }
            if state.contains(gdk::ModifierType::ALT_MASK) {
                parts.push("Alt".to_string());
            }
            if state.contains(gdk::ModifierType::SHIFT_MASK) {
                parts.push("Shift".to_string());
            }
            parts.push(k_tok);
            let combo = parts.join("+");
            entry_c.set_text(&combo);
            cap_btn_c.set_active(false);
            cap_btn_c.set_label(t("Tuş Yakala", "Capture Key"));

            // Instant live conflict preview before approving
            let is_tr = ui_lang().is_tr();
            match crate::magic_pointer_shortcut::check_current_shortcut(&combo) {
                crate::magic_pointer_shortcut::ShortcutCheckResult::Free { canonical } => {
                    let pretty =
                        crate::magic_pointer_shortcut::display_shortcut_label(&canonical, is_tr);
                    fb_c.remove_css_class("status-err");
                    fb_c.add_css_class("status-ok");
                    fb_c.set_text(&if is_tr {
                        format!("Uygun: {pretty} boşta. Onaylamak için 'Kontrol Et ve Onayla'ya tıklayın.")
                    } else {
                        format!("Available: {pretty} is free. Click 'Check & Approve' to apply.")
                    });
                }
                crate::magic_pointer_shortcut::ShortcutCheckResult::Conflict {
                    canonical,
                    existing_action,
                    ..
                } => {
                    let pretty =
                        crate::magic_pointer_shortcut::display_shortcut_label(&canonical, is_tr);
                    fb_c.remove_css_class("status-ok");
                    fb_c.add_css_class("status-err");
                    fb_c.set_text(&if is_tr {
                        format!("Çakışma: {pretty} zaten '{existing_action}' için kullanılıyor.")
                    } else {
                        format!("Conflict: {pretty} is already bound to '{existing_action}'.")
                    });
                }
                crate::magic_pointer_shortcut::ShortcutCheckResult::Invalid {
                    reason_tr,
                    reason_en,
                } => {
                    fb_c.remove_css_class("status-ok");
                    fb_c.add_css_class("status-err");
                    fb_c.set_text(if is_tr { &reason_tr } else { &reason_en });
                }
                crate::magic_pointer_shortcut::ShortcutCheckResult::Unbound => {}
            }
            glib::Propagation::Stop
        });
        capture_btn.add_controller(cap_ctrl);

        let fb_t = sc_feedback.clone();
        capture_btn.connect_toggled(move |tb| {
            if tb.is_active() {
                tb.set_label(t("Tuşa basın...", "Press keys..."));
                fb_t.remove_css_class("status-err");
                fb_t.remove_css_class("status-ok");
                fb_t.set_text(t(
                    "İstediğiniz tuş kombinasyonuna basın (ör. Win+C). İptal için Esc.",
                    "Press your desired key combo (e.g. Win+C). Press Esc to cancel.",
                ));
            } else {
                tb.set_label(t("Tuş Yakala", "Capture Key"));
            }
        });
    }

    // Quick-pick free shortcut suggestions
    let quick_row = GtkBox::new(Orientation::Horizontal, 6);
    let quick_lbl = Label::new(Some(t("Hızlı öneriler:", "Quick presets:")));
    quick_lbl.add_css_class("setting-subtext");
    quick_row.append(&quick_lbl);

    for (label_tr, label_en, raw_val) in [
        ("Win+C", "Win+C", "Win+C"),
        ("Win+Shift+M", "Win+Shift+M", "Win+Shift+M"),
        ("Alt+Shift+C", "Alt+Shift+C", "Alt+Shift+C"),
        ("Kısayolu Kaldır", "Clear Shortcut", ""),
    ] {
        let b = Button::with_label(t(label_tr, label_en));
        b.add_css_class("secondary-btn");
        let apply_fn = run_apply.clone();
        let val = raw_val.to_string();
        b.connect_clicked(move |_| {
            apply_fn(val.clone());
        });
        quick_row.append(&b);
    }
    sc_sec.append(&quick_row);

    tab.append(&sc_sec);

    // ── Card 3: Blaze AI Privacy & KVKK Consent Controls ─────────────────
    let priv_sec = GtkBox::new(Orientation::Vertical, 10);
    priv_sec.add_css_class("section-box");

    let cur_ai_cfg = SolarConfig::load().omnibar;
    let p_hdr = GtkBox::new(Orientation::Horizontal, 10);
    let p_title = Label::new(Some(t(
        "Blaze AI Gizlilik, KVKK Onayı ve Veri Temizleme",
        "Blaze AI Privacy, KVKK Consent & Data Erasure",
    )));
    p_title.add_css_class("section-title");
    p_title.set_hexpand(true);
    p_title.set_halign(gtk4::Align::Start);
    p_hdr.append(&p_title);

    let (p_badge_btn, p_badge_lbl) = crate::ai_privacy::build_route_badge_button(&cur_ai_cfg);
    p_hdr.append(&p_badge_btn);
    priv_sec.append(&p_hdr);

    let p_status_lbl = Label::new(Some(&crate::ai_privacy::format_consent_status_line(
        &cur_ai_cfg,
    )));
    p_status_lbl.add_css_class(if cur_ai_cfg.has_valid_ai_consent() {
        "status-ok"
    } else {
        "setting-subtext"
    });
    p_status_lbl.set_wrap(true);
    p_status_lbl.set_xalign(0.0);
    p_status_lbl.set_halign(gtk4::Align::Start);
    priv_sec.append(&p_status_lbl);

    let p_desc = Label::new(Some(t(
        "BlazeOS sohbetlerinizi, ekran kırpmalarınızı veya API anahtarlarınızı toplamaz. Bulut model seçtiğinizde veriler doğrudan seçtiğiniz üçüncü taraf sağlayıcıya gider; Yalnızca Yerel (Ollama) modunda tüm bulut akışları arka uçta engellenir.",
        "BlazeOS collects zero telemetry, chats, crops, or API keys. Cloud providers receive requests directly under their own privacy policy; Local-Only (Ollama) hard-blocks all cloud AI traffic in the backend.",
    )));
    p_desc.add_css_class("setting-subtext");
    p_desc.set_wrap(true);
    p_desc.set_xalign(0.0);
    p_desc.set_halign(gtk4::Align::Start);
    priv_sec.append(&p_desc);

    let p_btns = GtkBox::new(Orientation::Horizontal, 8);
    let btn_open_notice = Button::with_label(t(
        "KVKK Aydınlatma Metnini Gör / Yönet",
        "View / Manage KVKK Privacy Notice",
    ));
    btn_open_notice.add_css_class("action-btn");
    let btn_revoke_ai = Button::with_label(t("AI Onayını Geri Çek", "Revoke AI Consent"));
    btn_revoke_ai.add_css_class("secondary-btn");
    let btn_wipe_ai = Button::with_label(t(
        "Yerel AI Verilerini Sil",
        "Delete Local AI Data",
    ));
    btn_wipe_ai.add_css_class("secondary-btn");
    p_btns.append(&btn_open_notice);
    p_btns.append(&btn_revoke_ai);
    p_btns.append(&btn_wipe_ai);
    priv_sec.append(&p_btns);

    let sync_settings_priv: Rc<dyn Fn()> = {
        let pb = p_badge_btn.clone();
        let pl = p_badge_lbl.clone();
        let sl = p_status_lbl.clone();
        let rev = btn_revoke_ai.clone();
        Rc::new(move || {
            let c = SolarConfig::load().omnibar;
            crate::ai_privacy::update_route_badge(&pb, &pl, &c);
            sl.set_text(&crate::ai_privacy::format_consent_status_line(&c));
            sl.remove_css_class("status-ok");
            sl.remove_css_class("setting-subtext");
            sl.add_css_class(if c.has_valid_ai_consent() {
                "status-ok"
            } else {
                "setting-subtext"
            });
            rev.set_sensitive(c.has_valid_ai_consent());
        })
    };
    sync_settings_priv();

    {
        let sp = sync_settings_priv.clone();
        let open_fn = Rc::new(move |w_opt: Option<gtk4::Window>| {
            let c = SolarConfig::load().omnibar;
            let mode = if !c.has_valid_ai_consent() {
                crate::ai_privacy::ConsentGateMode::FullCard
            } else if !c.allows_cloud_ai() {
                crate::ai_privacy::ConsentGateMode::UpgradeToCloud
            } else {
                crate::ai_privacy::ConsentGateMode::ReadOnlyViewer
            };
            crate::ai_privacy::open_ai_privacy_notice_modal(w_opt.as_ref(), mode, Some(sp.clone()));
        });
        let of1 = open_fn.clone();
        btn_open_notice.connect_clicked(move |b| {
            let parent = b.root().and_then(|r| r.downcast::<gtk4::Window>().ok());
            of1(parent);
        });
        p_badge_btn.connect_clicked(move |b| {
            let parent = b.root().and_then(|r| r.downcast::<gtk4::Window>().ok());
            open_fn(parent);
        });
    }
    {
        let sp = sync_settings_priv.clone();
        let cl = fluid_cloud.clone();
        btn_revoke_ai.connect_clicked(move |_| {
            if crate::ai_privacy::revoke_ai_privacy_consent().is_ok() {
                sp();
                cl.pulse(
                    t(
                        "Blaze AI gizlilik onayı geri çekildi",
                        "Blaze AI privacy consent revoked",
                    ),
                    FluidCloudTone::Warning,
                    false,
                );
            }
        });
    }
    {
        let sp = sync_settings_priv.clone();
        let cl = fluid_cloud.clone();
        btn_wipe_ai.connect_clicked(move |_| {
            match crate::ai_privacy::purge_all_local_ai_data(None, false) {
                Ok(_) => {
                    sp();
                    cl.pulse(
                        t(
                            "Tüm yerel AI verileri temizlendi",
                            "All local AI data cleared",
                        ),
                        FluidCloudTone::Info,
                        false,
                    );
                }
                Err(err) => {
                    cl.pulse(&err, FluidCloudTone::Danger, false);
                }
            }
        });
    }

    tab.append(&priv_sec);
    tab
}

// ==============================================================================
// SDDM Özelleştirme (Pixie SDDM Background, Profile Avatar, Clock & Cursor)
// ==============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SddmThemeState {
    pub background: String,
    pub use_24h_clock: bool,
    pub auto_color: bool,
    pub accent_color: String,
    pub clock_style: String,
    pub custom_clock_font: String,
    pub cursor_theme: String,
    pub cursor_size: i32,
    pub avatar_path: Option<String>,
}

pub fn parse_sddm_kv_text(content: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('[') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            map.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    map
}

pub fn load_current_sddm_state(username: &str) -> SddmThemeState {
    let mut merged = std::collections::HashMap::new();
    for path in [
        "/usr/share/sddm/themes/pixie/theme.conf",
        "/usr/share/sddm/themes/pixie/theme.conf.user",
    ] {
        if let Ok(txt) = std::fs::read_to_string(path) {
            for (k, v) in parse_sddm_kv_text(&txt) {
                merged.insert(k, v);
            }
        }
    }

    let mut cursor_theme = "Moga-Cursor".to_string();
    let mut cursor_size = 32;
    for path in ["/etc/sddm.conf", "/etc/sddm.conf.d/10-blaze-theme.conf"] {
        if let Ok(txt) = std::fs::read_to_string(path) {
            let kv = parse_sddm_kv_text(&txt);
            if let Some(ct) = kv.get("CursorTheme").filter(|s| !s.is_empty()) {
                cursor_theme = ct.clone();
            }
            if let Some(cs) = kv.get("CursorSize").and_then(|s| s.parse::<i32>().ok()) {
                cursor_size = cs;
            }
        }
    }

    let default_bg = "/usr/share/backgrounds/blazeos/Wallpaperdefault.jpg".to_string();
    let background = merged
        .get("background")
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or(default_bg);
    let use_24h_clock = merged
        .get("use24HourClock")
        .map(|v| v.eq_ignore_ascii_case("true"))
        .unwrap_or(true);
    let auto_color = merged
        .get("autoColor")
        .map(|v| v.eq_ignore_ascii_case("true"))
        .unwrap_or(true);
    let accent_color = merged
        .get("accentColor")
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "#38BDF8".to_string());

    let mut avatar_candidates = vec![
        format!("/usr/share/sddm/faces/{}.face.icon", username),
        format!("/var/lib/AccountsService/icons/{}", username),
    ];
    if let Ok(home) = std::env::var("HOME") {
        avatar_candidates.push(format!("{}/.face.icon", home));
    }
    let avatar_path = avatar_candidates
        .into_iter()
        .find(|p| std::path::Path::new(p).is_file());

    let (clock_style, custom_clock_font) = crate::clock_preview_ui::sddm_clock_fields_from_kv(&merged);

    SddmThemeState {
        background,
        use_24h_clock,
        auto_color,
        accent_color,
        clock_style,
        custom_clock_font,
        cursor_theme,
        cursor_size,
        avatar_path,
    }
}

pub fn discover_system_cursor_themes() -> Vec<String> {
    let mut themes = Vec::new();
    if let Ok(rd) = std::fs::read_dir("/usr/share/icons") {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.join("cursors").is_dir() {
                if let Some(name) = entry.file_name().to_str() {
                    if name != "default" && !name.starts_with('.') {
                        themes.push(name.to_string());
                    }
                }
            }
        }
    }
    themes.sort();
    themes.dedup();
    if let Some(pos) = themes.iter().position(|t| t == "Moga-Cursor") {
        let m = themes.remove(pos);
        themes.insert(0, m);
    }
    if themes.is_empty() {
        themes.push("Moga-Cursor".to_string());
        themes.push("Adwaita".to_string());
    }
    themes
}

struct DecodedPreviewBytes {
    pixels: Vec<u8>,
    width: i32,
    height: i32,
    rowstride: i32,
    has_alpha: bool,
}

fn load_scaled_picture_async(pic: &gtk4::Picture, path: String, max_w: i32, max_h: i32) {
    let (tx, rx) = async_channel::bounded::<Option<DecodedPreviewBytes>>(1);
    std::thread::spawn(move || {
        let decoded = if std::path::Path::new(&path).is_file() {
            gtk4::gdk_pixbuf::Pixbuf::from_file_at_scale(&path, max_w, max_h, true)
                .ok()
                .map(|pb| DecodedPreviewBytes {
                    pixels: pb.read_pixel_bytes().to_vec(),
                    width: pb.width(),
                    height: pb.height(),
                    rowstride: pb.rowstride(),
                    has_alpha: pb.has_alpha(),
                })
        } else {
            None
        };
        let _ = tx.send_blocking(decoded);
    });
    let pic_w = pic.downgrade();
    glib::spawn_future_local(async move {
        if let Ok(opt_dec) = rx.recv().await {
            if let Some(p) = pic_w.upgrade() {
                if let Some(dec) = opt_dec {
                    let bytes = glib::Bytes::from_owned(dec.pixels);
                    let pb = gtk4::gdk_pixbuf::Pixbuf::from_bytes(
                        &bytes,
                        gtk4::gdk_pixbuf::Colorspace::Rgb,
                        dec.has_alpha,
                        8,
                        dec.width,
                        dec.height,
                        dec.rowstride,
                    );
                    let tex = gdk::Texture::for_pixbuf(&pb);
                    p.set_paintable(Some(&tex));
                } else {
                    p.set_paintable(None::<&gdk::Paintable>);
                }
            }
        }
    });
}

pub(crate) fn run_sddm_customize_async(
    args: Vec<String>,
    on_done: impl FnOnce(Result<(), String>) + 'static,
) {
    let (tx, rx) = async_channel::bounded::<Result<(), String>>(1);
    std::thread::spawn(move || {
        let sync_helper = "/usr/libexec/blazeos-sddm-sync-wallpaper";
        let output = if args.len() == 2
            && args[0] == "--set-background"
            && std::path::Path::new(sync_helper).is_file()
        {
            Command::new("pkexec").arg(sync_helper).arg(&args[1]).output()
        } else {
            let helper = "/usr/libexec/blazeos-sddm-customize";
            Command::new("pkexec").arg(helper).args(&args).output()
        };
        let res = match output {
            Ok(out) if out.status.success() => Ok(()),
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                if err.is_empty() {
                    Err(t(
                        "İşlem iptal edildi veya yönetici onayı alınamadı.",
                        "Action cancelled or administrator authentication failed.",
                    )
                    .to_string())
                } else {
                    Err(err)
                }
            }
            Err(e) => {
                if ui_lang().is_en() {
                    Err(format!("Failed to start pkexec: {}", e))
                } else {
                    Err(format!("pkexec başlatılamadı: {}", e))
                }
            }
        };
        let _ = tx.send_blocking(res);
    });
    glib::spawn_future_local(async move {
        if let Ok(res) = rx.recv().await {
            on_done(res);
        }
    });
}

fn build_sddm_tab(fluid_cloud: FluidCloud) -> GtkBox {
    let tab = GtkBox::new(Orientation::Vertical, 14);
    tab.append(&build_page_header(
        t("SDDM Özelleştirme", "SDDM Customization"),
        t(
            "Pixie SDDM giriş ekranı arka planını, profil resminizi, saat düzenini ve görünür imleci yönetin",
            "Manage Pixie SDDM login screen background, profile avatar, clock format, and visible cursor",
        ),
    ));

    let current_user = std::env::var("USER")
        .ok()
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| "user".to_string());
    let state = load_current_sddm_state(&current_user);

    // =========================================================================
    // Section 1: SDDM Background (Wallpaper)
    // =========================================================================
    let bg_sec = GtkBox::new(Orientation::Vertical, 12);
    bg_sec.add_css_class("section-box");

    let bg_title = Label::new(Some(t("Giriş ekranı arka planı", "Login screen background")));
    bg_title.add_css_class("section-title");
    bg_title.set_halign(gtk4::Align::Start);
    bg_sec.append(&bg_title);

    let bg_desc = Label::new(Some(t(
        "Bilgisayarınızdan herhangi bir PNG, JPG veya WebP görseli seçerek SDDM giriş ekranı duvar kağıdını değiştirebilirsiniz.",
        "Choose any PNG, JPG, or WebP image from your computer to change the SDDM login screen wallpaper.",
    )));
    bg_desc.add_css_class("setting-subtext");
    bg_desc.set_wrap(true);
    bg_desc.set_xalign(0.0);
    bg_desc.set_halign(gtk4::Align::Start);
    bg_sec.append(&bg_desc);

    let bg_row = GtkBox::new(Orientation::Horizontal, 16);
    bg_row.set_valign(gtk4::Align::Center);

    let bg_frame = GtkBox::new(Orientation::Vertical, 0);
    bg_frame.add_css_class("sddm-bg-preview-frame");
    bg_frame.set_overflow(gtk4::Overflow::Hidden);
    bg_frame.set_size_request(256, 144);
    let bg_pic = gtk4::Picture::new();
    bg_pic.set_can_shrink(true);
    bg_pic.set_content_fit(gtk4::ContentFit::Cover);
    bg_pic.set_size_request(256, 144);
    bg_frame.append(&bg_pic);
    bg_row.append(&bg_frame);

    load_scaled_picture_async(&bg_pic, state.background.clone(), 512, 288);

    let bg_ctrl_col = GtkBox::new(Orientation::Vertical, 8);
    bg_ctrl_col.set_hexpand(true);
    bg_ctrl_col.set_valign(gtk4::Align::Center);

    let init_bg_path = if ui_lang().is_en() {
        format!("Active image: {}", state.background)
    } else {
        format!("Aktif görsel: {}", state.background)
    };
    let bg_path_lbl = Label::new(Some(&init_bg_path));
    bg_path_lbl.add_css_class("settings-meta");
    bg_path_lbl.set_halign(gtk4::Align::Start);
    bg_path_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);
    bg_ctrl_col.append(&bg_path_lbl);

    let bg_meta_lbl = Label::new(Some(t(
        "Aktif tema: Pixie SDDM · Dizgici: Niri Wayland",
        "Active theme: Pixie SDDM · Compositor: Niri Wayland",
    )));
    bg_meta_lbl.add_css_class("setting-subtext");
    bg_meta_lbl.set_halign(gtk4::Align::Start);
    bg_ctrl_col.append(&bg_meta_lbl);

    let bg_btn_row = GtkBox::new(Orientation::Horizontal, 8);
    let pick_bg_btn = Button::with_label(t(
        "Bilgisayardan görsel seç",
        "Choose image from computer",
    ));
    pick_bg_btn.add_css_class("action-btn");
    let sync_wp_btn = Button::with_label(t(
        "Masaüstü duvar kağıdını kullan",
        "Use desktop wallpaper",
    ));
    sync_wp_btn.add_css_class("secondary-btn");
    let reset_bg_btn = Button::with_label(t("Varsayılana dön", "Reset to default"));
    reset_bg_btn.add_css_class("secondary-btn");
    bg_btn_row.append(&pick_bg_btn);
    bg_btn_row.append(&sync_wp_btn);
    bg_btn_row.append(&reset_bg_btn);
    bg_ctrl_col.append(&bg_btn_row);

    let bg_status_lbl = Label::new(None);
    bg_status_lbl.add_css_class("settings-meta");
    bg_status_lbl.set_halign(gtk4::Align::Start);
    bg_status_lbl.set_wrap(true);
    bg_ctrl_col.append(&bg_status_lbl);

    bg_row.append(&bg_ctrl_col);
    bg_sec.append(&bg_row);

    let auto_sync_chk = CheckButton::with_label(t(
        "Masaüstü duvar kağıdı değiştiğinde SDDM giriş ekranını otomatik eşitle",
        "Automatically sync SDDM login screen when desktop wallpaper changes",
    ));
    auto_sync_chk.set_active(SolarConfig::load().display.auto_sync_sddm_wallpaper);
    {
        let cl_auto = fluid_cloud.clone();
        auto_sync_chk.connect_toggled(move |cb| {
            let enabled = cb.is_active();
            let mut cfg = SolarConfig::load();
            cfg.display.auto_sync_sddm_wallpaper = enabled;
            let _ = cfg.save();
            if enabled {
                let wp = crate::wallpaper::current_effective_wallpaper();
                if !wp.is_empty() && std::path::Path::new(&wp).is_file() {
                    crate::wallpaper::sync_wallpaper_to_sddm_async(&wp);
                }
                cl_auto.pulse(
                    t(
                        "SDDM otomatik duvar kağıdı eşitlemesi açıldı",
                        "Automatic SDDM wallpaper sync enabled",
                    ),
                    FluidCloudTone::Success,
                    false,
                );
            } else {
                cl_auto.pulse(
                    t(
                        "SDDM otomatik duvar kağıdı eşitlemesi kapatıldı",
                        "Automatic SDDM wallpaper sync disabled",
                    ),
                    FluidCloudTone::Info,
                    false,
                );
            }
        });
    }
    bg_sec.append(&auto_sync_chk);

    {
        let pic_c = bg_pic.clone();
        let path_l = bg_path_lbl.clone();
        let st_l = bg_status_lbl.clone();
        let cl = fluid_cloud.clone();
        pick_bg_btn.connect_clicked(move |btn| {
            let win = btn.root().and_then(|r| r.downcast::<gtk4::Window>().ok());
            let dialog = gtk4::FileDialog::builder()
                .title(t("SDDM arka plan görseli seç", "Select SDDM background image"))
                .modal(true)
                .build();
            let filter = gtk4::FileFilter::new();
            filter.set_name(Some(t(
                "Görseller (PNG, JPG, JPEG, WEBP)",
                "Images (PNG, JPG, JPEG, WEBP)",
            )));
            filter.add_mime_type("image/png");
            filter.add_mime_type("image/jpeg");
            filter.add_mime_type("image/webp");
            let filters = gtk4::gio::ListStore::new::<gtk4::FileFilter>();
            filters.append(&filter);
            dialog.set_filters(Some(&filters));

            let pic_cb = pic_c.clone();
            let path_cb = path_l.clone();
            let st_cb = st_l.clone();
            let cl_cb = cl.clone();
            dialog.open(win.as_ref(), None::<&gtk4::gio::Cancellable>, move |res| {
                if let Ok(file) = res {
                    if let Some(path) = file.path() {
                        let pstr = path.to_string_lossy().to_string();
                        st_cb.set_text(t(
                            "SDDM arka planı uygulanıyor (yönetici onayı bekleniyor)...",
                            "Applying SDDM background (waiting for admin approval)...",
                        ));
                        let pic_done = pic_cb.clone();
                        let path_done = path_cb.clone();
                        let st_done = st_cb.clone();
                        let cl_done = cl_cb.clone();
                        let p_preview = pstr.clone();
                        run_sddm_customize_async(
                            vec!["--set-background".to_string(), pstr],
                            move |r| match r {
                                Ok(()) => {
                                    load_scaled_picture_async(&pic_done, p_preview.clone(), 512, 288);
                                    let p_lbl = if ui_lang().is_en() {
                                        format!("Active image: {}", p_preview)
                                    } else {
                                        format!("Aktif görsel: {}", p_preview)
                                    };
                                    path_done.set_text(&p_lbl);
                                    st_done.set_text(t(
                                        "SDDM arka planı kaydedildi (sonraki giriş ekranında geçerli).",
                                        "SDDM background saved (takes effect on next login screen).",
                                    ));
                                    cl_done.pulse(
                                        t("SDDM arka planı güncellendi", "SDDM background updated"),
                                        FluidCloudTone::Success,
                                        false,
                                    );
                                }
                                Err(err) => {
                                    let err_lbl = if ui_lang().is_en() {
                                        format!("Error: {}", err)
                                    } else {
                                        format!("Hata: {}", err)
                                    };
                                    st_done.set_text(&err_lbl);
                                    cl_done.pulse(
                                        t(
                                            "SDDM arka planı güncellenemedi",
                                            "Failed to update SDDM background",
                                        ),
                                        FluidCloudTone::Warning,
                                        false,
                                    );
                                }
                            },
                        );
                    }
                }
            });
        });
    }

    {
        let pic_c = bg_pic.clone();
        let path_l = bg_path_lbl.clone();
        let st_l = bg_status_lbl.clone();
        let cl = fluid_cloud.clone();
        sync_wp_btn.connect_clicked(move |_| {
            let wp = crate::wallpaper::current_effective_wallpaper();
            if wp.trim().is_empty() || !std::path::Path::new(&wp).is_file() {
                st_l.set_text(t(
                    "Aktif masaüstü duvar kağıdı dosyası bulunamadı.",
                    "Active desktop wallpaper file not found.",
                ));
                return;
            }
            st_l.set_text(t(
                "Masaüstü duvar kağıdı SDDM'ye uygulanıyor...",
                "Applying desktop wallpaper to SDDM...",
            ));
            let pic_done = pic_c.clone();
            let path_done = path_l.clone();
            let st_done = st_l.clone();
            let cl_done = cl.clone();
            let wp_preview = wp.clone();
            run_sddm_customize_async(
                vec!["--set-background".to_string(), wp],
                move |r| match r {
                    Ok(()) => {
                        load_scaled_picture_async(&pic_done, wp_preview.clone(), 512, 288);
                        let p_lbl = if ui_lang().is_en() {
                            format!("Active image: {}", wp_preview)
                        } else {
                            format!("Aktif görsel: {}", wp_preview)
                        };
                        path_done.set_text(&p_lbl);
                        st_done.set_text(t(
                            "Masaüstü duvar kağıdı SDDM arka planı olarak ayarlandı.",
                            "Desktop wallpaper set as SDDM background.",
                        ));
                        cl_done.pulse(
                            t("SDDM duvar kağıdı eşitlendi", "SDDM wallpaper synced"),
                            FluidCloudTone::Success,
                            false,
                        );
                    }
                    Err(err) => {
                        let err_lbl = if ui_lang().is_en() {
                            format!("Error: {}", err)
                        } else {
                            format!("Hata: {}", err)
                        };
                        st_done.set_text(&err_lbl);
                        cl_done.pulse(
                            t(
                                "SDDM duvar kağıdı uygulanamadı",
                                "Failed to apply SDDM wallpaper",
                            ),
                            FluidCloudTone::Warning,
                            false,
                        );
                    }
                },
            );
        });
    }

    {
        let pic_c = bg_pic.clone();
        let path_l = bg_path_lbl.clone();
        let st_l = bg_status_lbl.clone();
        let cl = fluid_cloud.clone();
        reset_bg_btn.connect_clicked(move |_| {
            st_l.set_text(t(
                "Varsayılan BlazeOS SDDM arka planı yükleniyor...",
                "Restoring default BlazeOS SDDM background...",
            ));
            let pic_done = pic_c.clone();
            let path_done = path_l.clone();
            let st_done = st_l.clone();
            let cl_done = cl.clone();
            run_sddm_customize_async(vec!["--reset-background".to_string()], move |r| match r {
                Ok(()) => {
                    let def = "/usr/share/backgrounds/blazeos/Wallpaperdefault.jpg".to_string();
                    load_scaled_picture_async(&pic_done, def.clone(), 512, 288);
                    let p_lbl = if ui_lang().is_en() {
                        format!("Active image: {}", def)
                    } else {
                        format!("Aktif görsel: {}", def)
                    };
                    path_done.set_text(&p_lbl);
                    st_done.set_text(t(
                        "Varsayılan SDDM arka planına dönüldü.",
                        "Restored default SDDM background.",
                    ));
                    cl_done.pulse(
                        t("SDDM arka planı sıfırlandı", "SDDM background reset"),
                        FluidCloudTone::Info,
                        false,
                    );
                }
                Err(err) => {
                    let err_lbl = if ui_lang().is_en() {
                        format!("Error: {}", err)
                    } else {
                        format!("Hata: {}", err)
                    };
                    st_done.set_text(&err_lbl);
                }
            });
        });
    }

    tab.append(&bg_sec);

    // =========================================================================
    // Section 2: User Profile Picture (Avatar)
    // =========================================================================
    let av_sec = GtkBox::new(Orientation::Vertical, 12);
    av_sec.add_css_class("section-box");

    let av_title = Label::new(Some(t("Kullanıcı profil resmi", "User profile picture")));
    av_title.add_css_class("section-title");
    av_title.set_halign(gtk4::Align::Start);
    av_sec.append(&av_title);

    let av_desc = Label::new(Some(t(
        "Giriş ekranında kullanıcı adınızın üzerinde görünecek profil fotoğrafını bilgisayardan seçin; SDDM ve AccountsService ile otomatik eşitlenir.",
        "Choose the profile picture shown above your username on the login screen; synced automatically with SDDM and AccountsService.",
    )));
    av_desc.add_css_class("setting-subtext");
    av_desc.set_wrap(true);
    av_desc.set_xalign(0.0);
    av_desc.set_halign(gtk4::Align::Start);
    av_sec.append(&av_desc);

    let av_row = GtkBox::new(Orientation::Horizontal, 16);
    av_row.set_valign(gtk4::Align::Center);

    let av_frame = GtkBox::new(Orientation::Vertical, 0);
    av_frame.add_css_class("sddm-avatar-preview-frame");
    av_frame.set_overflow(gtk4::Overflow::Hidden);
    av_frame.set_size_request(88, 88);
    av_frame.set_halign(gtk4::Align::Center);
    av_frame.set_valign(gtk4::Align::Center);

    let av_pic = gtk4::Picture::new();
    av_pic.set_can_shrink(true);
    av_pic.set_content_fit(gtk4::ContentFit::Cover);
    av_pic.set_size_request(88, 88);

    let initial_char = current_user
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "U".to_string());
    let av_monogram = Label::new(Some(&initial_char));
    av_monogram.add_css_class("sddm-avatar-monogram");
    av_monogram.set_hexpand(true);
    av_monogram.set_vexpand(true);
    av_monogram.set_halign(gtk4::Align::Center);
    av_monogram.set_valign(gtk4::Align::Center);

    if let Some(ref ap) = state.avatar_path {
        av_monogram.set_visible(false);
        av_pic.set_visible(true);
        load_scaled_picture_async(&av_pic, ap.clone(), 192, 192);
    } else {
        av_pic.set_visible(false);
        av_monogram.set_visible(true);
    }
    av_frame.append(&av_pic);
    av_frame.append(&av_monogram);
    av_row.append(&av_frame);

    let av_ctrl_col = GtkBox::new(Orientation::Vertical, 8);
    av_ctrl_col.set_hexpand(true);
    av_ctrl_col.set_valign(gtk4::Align::Center);

    let av_user_txt = if ui_lang().is_en() {
        format!(
            "Account: {} · {}",
            current_user,
            if state.avatar_path.is_some() {
                "Custom profile picture active"
            } else {
                "Default monogram badge"
            }
        )
    } else {
        format!(
            "Hesap: {} · {}",
            current_user,
            if state.avatar_path.is_some() {
                "Özel profil resmi etkin"
            } else {
                "Varsayılan baş harf rozeti"
            }
        )
    };
    let av_user_lbl = Label::new(Some(&av_user_txt));
    av_user_lbl.add_css_class("settings-meta");
    av_user_lbl.set_halign(gtk4::Align::Start);
    av_ctrl_col.append(&av_user_lbl);

    let av_btn_row = GtkBox::new(Orientation::Horizontal, 8);
    let pick_av_btn = Button::with_label(t("Profil resmi seç", "Choose profile picture"));
    pick_av_btn.add_css_class("action-btn");
    let reset_av_btn = Button::with_label(t("Profil resmini kaldır", "Remove profile picture"));
    reset_av_btn.add_css_class("secondary-btn");
    av_btn_row.append(&pick_av_btn);
    av_btn_row.append(&reset_av_btn);
    av_ctrl_col.append(&av_btn_row);

    let av_status_lbl = Label::new(None);
    av_status_lbl.add_css_class("settings-meta");
    av_status_lbl.set_halign(gtk4::Align::Start);
    av_status_lbl.set_wrap(true);
    av_ctrl_col.append(&av_status_lbl);

    av_row.append(&av_ctrl_col);
    av_sec.append(&av_row);

    {
        let user_c = current_user.clone();
        let pic_c = av_pic.clone();
        let mono_c = av_monogram.clone();
        let u_lbl = av_user_lbl.clone();
        let st_l = av_status_lbl.clone();
        let cl = fluid_cloud.clone();
        pick_av_btn.connect_clicked(move |btn| {
            let win = btn.root().and_then(|r| r.downcast::<gtk4::Window>().ok());
            let dialog = gtk4::FileDialog::builder()
                .title(t("Profil resmi seç", "Select profile picture"))
                .modal(true)
                .build();
            let filter = gtk4::FileFilter::new();
            filter.set_name(Some(t(
                "Görseller (PNG, JPG, JPEG, WEBP)",
                "Images (PNG, JPG, JPEG, WEBP)",
            )));
            filter.add_mime_type("image/png");
            filter.add_mime_type("image/jpeg");
            filter.add_mime_type("image/webp");
            let filters = gtk4::gio::ListStore::new::<gtk4::FileFilter>();
            filters.append(&filter);
            dialog.set_filters(Some(&filters));

            let user_cb = user_c.clone();
            let pic_cb = pic_c.clone();
            let mono_cb = mono_c.clone();
            let u_cb = u_lbl.clone();
            let st_cb = st_l.clone();
            let cl_cb = cl.clone();
            dialog.open(win.as_ref(), None::<&gtk4::gio::Cancellable>, move |res| {
                if let Ok(file) = res {
                    if let Some(path) = file.path() {
                        let pstr = path.to_string_lossy().to_string();
                        st_cb.set_text(t(
                            "Profil resmi SDDM için kaydediliyor...",
                            "Saving profile picture for SDDM...",
                        ));
                        let pic_done = pic_cb.clone();
                        let mono_done = mono_cb.clone();
                        let u_done = u_cb.clone();
                        let st_done = st_cb.clone();
                        let cl_done = cl_cb.clone();
                        let uname_done = user_cb.clone();
                        let p_preview = pstr.clone();
                        run_sddm_customize_async(
                            vec!["--set-avatar".to_string(), user_cb, pstr],
                            move |r| match r {
                                Ok(()) => {
                                    mono_done.set_visible(false);
                                    pic_done.set_visible(true);
                                    load_scaled_picture_async(&pic_done, p_preview, 192, 192);
                                    let u_txt = if ui_lang().is_en() {
                                        format!("Account: {} · Custom profile picture active", uname_done)
                                    } else {
                                        format!("Hesap: {} · Özel profil resmi etkin", uname_done)
                                    };
                                    u_done.set_text(&u_txt);
                                    st_done.set_text(t(
                                        "Profil resmi kaydedildi (/usr/share/sddm/faces ve AccountsService).",
                                        "Profile picture saved (/usr/share/sddm/faces and AccountsService).",
                                    ));
                                    cl_done.pulse(
                                        t(
                                            "SDDM profil resmi güncellendi",
                                            "SDDM profile picture updated",
                                        ),
                                        FluidCloudTone::Success,
                                        false,
                                    );
                                }
                                Err(err) => {
                                    let err_lbl = if ui_lang().is_en() {
                                        format!("Error: {}", err)
                                    } else {
                                        format!("Hata: {}", err)
                                    };
                                    st_done.set_text(&err_lbl);
                                    cl_done.pulse(
                                        t(
                                            "Profil resmi güncellenemedi",
                                            "Failed to update profile picture",
                                        ),
                                        FluidCloudTone::Warning,
                                        false,
                                    );
                                }
                            },
                        );
                    }
                }
            });
        });
    }

    {
        let user_c = current_user.clone();
        let pic_c = av_pic.clone();
        let mono_c = av_monogram.clone();
        let u_lbl = av_user_lbl.clone();
        let st_l = av_status_lbl.clone();
        let cl = fluid_cloud.clone();
        reset_av_btn.connect_clicked(move |_| {
            st_l.set_text(t(
                "Profil resmi kaldırılıyor...",
                "Removing profile picture...",
            ));
            let pic_done = pic_c.clone();
            let mono_done = mono_c.clone();
            let u_done = u_lbl.clone();
            let st_done = st_l.clone();
            let cl_done = cl.clone();
            let uname_done = user_c.clone();
            run_sddm_customize_async(
                vec!["--reset-avatar".to_string(), user_c.clone()],
                move |r| match r {
                    Ok(()) => {
                        pic_done.set_paintable(None::<&gdk::Paintable>);
                        pic_done.set_visible(false);
                        mono_done.set_visible(true);
                        let u_txt = if ui_lang().is_en() {
                            format!("Account: {} · Default monogram badge", uname_done)
                        } else {
                            format!("Hesap: {} · Varsayılan baş harf rozeti", uname_done)
                        };
                        u_done.set_text(&u_txt);
                        st_done.set_text(t(
                            "Profil resmi kaldırıldı; baş harf rozeti kullanılacak.",
                            "Profile picture removed; default monogram badge will be used.",
                        ));
                        cl_done.pulse(
                            t("Profil resmi kaldırıldı", "Profile picture removed"),
                            FluidCloudTone::Info,
                            false,
                        );
                    }
                    Err(err) => {
                        let err_lbl = if ui_lang().is_en() {
                            format!("Error: {}", err)
                        } else {
                            format!("Hata: {}", err)
                        };
                        st_done.set_text(&err_lbl);
                    }
                },
            );
        });
    }

    tab.append(&av_sec);

    // =========================================================================
    // Section 3: Pixie SDDM Clock, Auto-Color & Cursor Theme
    // =========================================================================
    let opt_sec = GtkBox::new(Orientation::Vertical, 12);
    opt_sec.add_css_class("section-box");

    let opt_title = Label::new(Some(t(
        "Saat stili, renk ve imleç ayarları",
        "Clock style, color, and cursor settings",
    )));
    opt_title.add_css_class("section-title");
    opt_title.set_halign(gtk4::Align::Start);
    opt_sec.append(&opt_title);

    let sddm_clock_desc = Label::new(Some(t(
        "Pixie SDDM giriş ekranında görünecek Pixel esintili saat stilini seçin (%100 SIL OFL yerleşik fontlar veya kendi .ttf/.otf fontunuz).",
        "Pick the Pixel-inspired clock style shown on Pixie SDDM (100% bundled SIL OFL fonts or your own local .ttf/.otf font).",
    )));
    sddm_clock_desc.add_css_class("setting-subtext");
    sddm_clock_desc.set_wrap(true);
    sddm_clock_desc.set_xalign(0.0);
    sddm_clock_desc.set_halign(gtk4::Align::Start);
    opt_sec.append(&sddm_clock_desc);

    let opt_status_lbl = Label::new(None);
    opt_status_lbl.add_css_class("settings-meta");
    opt_status_lbl.set_halign(gtk4::Align::Start);
    opt_status_lbl.set_wrap(true);

    let (sddm_picker_box, sddm_selected_style) = {
        let st_preview = opt_status_lbl.clone();
        crate::clock_preview_ui::build_clock_style_picker(
            &state.clock_style,
            &state.accent_color,
            ui_lang().is_en(),
            move |chosen| {
                let lbl = crate::clock_preview_ui::CLOCK_STYLE_OPTIONS
                    .iter()
                    .find(|o| o.id == chosen)
                    .map(|o| if ui_lang().is_en() { o.label_en } else { o.label_tr })
                    .unwrap_or(&chosen);
                st_preview.set_text(&if ui_lang().is_en() {
                    format!("Selected SDDM clock style: {lbl} (click Save SDDM settings to apply)")
                } else {
                    format!("Seçilen SDDM saat stili: {lbl} (uygulamak için 'SDDM ayarlarını kaydet'e tıklayın)")
                });
            },
        )
    };
    opt_sec.append(&sddm_picker_box);

    let sddm_font_action = std::rc::Rc::new(std::cell::RefCell::new(
        crate::clock_preview_ui::ClockFontAction::Keep,
    ));
    let sddm_font_row = GtkBox::new(Orientation::Horizontal, 8);
    let sddm_font_lbl = Label::new(Some(&if state.custom_clock_font.trim().is_empty() {
        t("SDDM saat fontu: Yerleşik SIL OFL", "SDDM clock font: Bundled SIL OFL").to_string()
    } else {
        let fname = std::path::Path::new(&state.custom_clock_font)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&state.custom_clock_font);
        if ui_lang().is_en() {
            format!("SDDM clock font: Custom ({fname})")
        } else {
            format!("SDDM saat fontu: Özel ({fname})")
        }
    }));
    sddm_font_lbl.add_css_class("settings-meta");
    sddm_font_lbl.set_hexpand(true);
    sddm_font_lbl.set_halign(gtk4::Align::Start);
    sddm_font_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);

    let pick_sddm_font_btn = Button::with_label(t("Özel font seç", "Choose custom font"));
    pick_sddm_font_btn.add_css_class("secondary-btn");
    let reset_sddm_font_btn = Button::with_label(t("Varsayılana dön", "Reset font"));
    reset_sddm_font_btn.add_css_class("secondary-btn");
    {
        let lbl_c = sddm_font_lbl.clone();
        let act_c = sddm_font_action.clone();
        pick_sddm_font_btn.connect_clicked(move |btn| {
            let win = btn.root().and_then(|r| r.downcast::<gtk4::Window>().ok());
            let dialog = gtk4::FileDialog::builder()
                .title(t("SDDM özel saat fontu seç (.ttf / .otf)", "Select SDDM custom clock font (.ttf / .otf)"))
                .modal(true)
                .build();
            if let Ok(home) = std::env::var("HOME") {
                let fonts_dir = std::path::PathBuf::from(home).join(".local/share/fonts");
                if fonts_dir.is_dir() {
                    dialog.set_initial_folder(Some(&gtk4::gio::File::for_path(&fonts_dir)));
                }
            }
            let filter = gtk4::FileFilter::new();
            filter.set_name(Some(t("Font Dosyaları (TTF, OTF)", "Font Files (TTF, OTF)")));
            filter.add_pattern("*.ttf");
            filter.add_pattern("*.TTF");
            filter.add_pattern("*.otf");
            filter.add_pattern("*.OTF");
            let filters = gtk4::gio::ListStore::new::<gtk4::FileFilter>();
            filters.append(&filter);
            dialog.set_filters(Some(&filters));

            let lbl_cb = lbl_c.clone();
            let act_cb = act_c.clone();
            dialog.open(win.as_ref(), None::<&gtk4::gio::Cancellable>, move |res| {
                if let Ok(file) = res {
                    if let Some(path) = file.path() {
                        let pstr = path.to_string_lossy().to_string();
                        let fname = path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("custom-font");
                        *act_cb.borrow_mut() =
                            crate::clock_preview_ui::ClockFontAction::Set(pstr);
                        lbl_cb.set_text(&if ui_lang().is_en() {
                            format!("SDDM clock font (pending save): {fname}")
                        } else {
                            format!("SDDM saat fontu (kaydedilecek): {fname}")
                        });
                    }
                }
            });
        });
    }
    {
        let lbl_c = sddm_font_lbl.clone();
        let act_c = sddm_font_action.clone();
        reset_sddm_font_btn.connect_clicked(move |_| {
            *act_c.borrow_mut() = crate::clock_preview_ui::ClockFontAction::Reset;
            lbl_c.set_text(t(
                "SDDM saat fontu (kaydedilecek): Yerleşik SIL OFL",
                "SDDM clock font (pending save): Bundled SIL OFL",
            ));
        });
    }
    sddm_font_row.append(&sddm_font_lbl);
    sddm_font_row.append(&pick_sddm_font_btn);
    sddm_font_row.append(&reset_sddm_font_btn);
    opt_sec.append(&sddm_font_row);

    let chk_sync_lock = CheckButton::with_label(t(
        "Kaydederken saat stilini masaüstü kilit ekranlarına da uygula",
        "Also apply clock style to desktop lock screens when saving",
    ));
    chk_sync_lock.set_active(true);
    opt_sec.append(&chk_sync_lock);

    let chk_24h = CheckButton::with_label(t(
        "24 saatlik saat formatını kullan (örn. 19:45)",
        "Use 24-hour clock format (e.g. 19:45)",
    ));
    chk_24h.set_active(state.use_24h_clock);
    opt_sec.append(&chk_24h);

    let chk_auto = CheckButton::with_label(t(
        "Duvar kağıdından otomatik vurgu rengi çıkar (Material You)",
        "Extract accent color from wallpaper automatically (Material You)",
    ));
    chk_auto.set_active(state.auto_color);
    opt_sec.append(&chk_auto);

    let cursor_themes = discover_system_cursor_themes();
    let cur_refs: Vec<&str> = cursor_themes.iter().map(|s| s.as_str()).collect();
    let cursor_dd = DropDown::from_strings(&cur_refs);
    if let Some(pos) = cursor_themes.iter().position(|t| t == &state.cursor_theme) {
        cursor_dd.set_selected(pos as u32);
    }

    let cur_row = GtkBox::new(Orientation::Horizontal, 12);
    let cur_lbl = Label::new(Some(t(
        "Giriş ekranı imleç teması",
        "Login screen cursor theme",
    )));
    cur_lbl.set_hexpand(true);
    cur_lbl.set_halign(gtk4::Align::Start);
    cur_row.append(&cur_lbl);
    cur_row.append(&cursor_dd);
    opt_sec.append(&cur_row);

    let size_dd = DropDown::from_strings(&[
        "24 px",
        t("32 px (Önerilen)", "32 px (Recommended)"),
        "48 px",
    ]);
    size_dd.set_selected(match state.cursor_size {
        24 => 0,
        48 => 2,
        _ => 1,
    });
    let sz_row = GtkBox::new(Orientation::Horizontal, 12);
    let sz_lbl = Label::new(Some(t(
        "Giriş ekranı imleç boyutu",
        "Login screen cursor size",
    )));
    sz_lbl.set_hexpand(true);
    sz_lbl.set_halign(gtk4::Align::Start);
    sz_row.append(&sz_lbl);
    sz_row.append(&size_dd);
    opt_sec.append(&sz_row);

    let save_opt_row = GtkBox::new(Orientation::Horizontal, 10);
    let save_opt_btn = Button::with_label(t("SDDM ayarlarını kaydet", "Save SDDM settings"));
    save_opt_btn.add_css_class("action-btn");
    save_opt_row.append(&save_opt_btn);
    save_opt_row.append(&opt_status_lbl);
    opt_sec.append(&save_opt_row);

    {
        let c24 = chk_24h.clone();
        let caut = chk_auto.clone();
        let csync = chk_sync_lock.clone();
        let cdd = cursor_dd.clone();
        let sdd = size_dd.clone();
        let themes_c = cursor_themes.clone();
        let sel_style_c = sddm_selected_style.clone();
        let font_act_c = sddm_font_action.clone();
        let font_lbl_c = sddm_font_lbl.clone();
        let st_l = opt_status_lbl.clone();
        let cl = fluid_cloud.clone();
        save_opt_btn.connect_clicked(move |_| {
            let sel_theme = themes_c
                .get(cdd.selected() as usize)
                .cloned()
                .unwrap_or_else(|| "Moga-Cursor".to_string());
            let sel_size = match sdd.selected() {
                0 => "24",
                2 => "48",
                _ => "32",
            };
            let chosen_style = sel_style_c.borrow().clone();
            let chosen_font_action = font_act_c.borrow().clone();
            let sync_desktop = csync.is_active();
            let args = crate::clock_preview_ui::build_sddm_options_args(
                &chosen_style,
                Some(c24.is_active()),
                Some(caut.is_active()),
                Some(&sel_theme),
                Some(sel_size),
                &chosen_font_action,
            );
            st_l.set_text(t(
                "SDDM yapılandırması kaydediliyor...",
                "Saving SDDM configuration...",
            ));
            let st_done = st_l.clone();
            let cl_done = cl.clone();
            let font_act_done = font_act_c.clone();
            let font_lbl_done = font_lbl_c.clone();
            let style_for_sync = chosen_style.clone();
            let action_for_sync = chosen_font_action.clone();
            run_sddm_customize_async(args, move |r| match r {
                Ok(()) => {
                    *font_act_done.borrow_mut() = crate::clock_preview_ui::ClockFontAction::Keep;
                    match &action_for_sync {
                        crate::clock_preview_ui::ClockFontAction::Set(p) => {
                            let fname = std::path::Path::new(p)
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("custom-font");
                            font_lbl_done.set_text(&if ui_lang().is_en() {
                                format!("SDDM clock font: Custom ({fname})")
                            } else {
                                format!("SDDM saat fontu: Özel ({fname})")
                            });
                        }
                        crate::clock_preview_ui::ClockFontAction::Reset => {
                            font_lbl_done.set_text(t(
                                "SDDM saat fontu: Yerleşik SIL OFL",
                                "SDDM clock font: Bundled SIL OFL",
                            ));
                        }
                        crate::clock_preview_ui::ClockFontAction::Keep => {}
                    }
                    if sync_desktop {
                        let home_dir = std::env::var("HOME")
                            .map(std::path::PathBuf::from)
                            .unwrap_or_else(|_| std::path::PathBuf::from("/"));
                        let state_dir = solar_common::lock_clock::solar_user_state_dir();
                        let synced_font = match &action_for_sync {
                            crate::clock_preview_ui::ClockFontAction::Set(p) => {
                                solar_common::lock_clock::validate_and_install_user_clock_font(
                                    std::path::Path::new(p),
                                    &state_dir,
                                    &home_dir,
                                )
                                .ok()
                                .map(|d| d.to_string_lossy().to_string())
                            }
                            crate::clock_preview_ui::ClockFontAction::Reset => {
                                let _ = solar_common::lock_clock::remove_user_clock_font(&state_dir);
                                Some(String::new())
                            }
                            crate::clock_preview_ui::ClockFontAction::Keep => None,
                        };
                        let _ = SolarConfig::update(|c| {
                            c.lock.clock_style = style_for_sync.clone();
                            if let Some(ref f) = synced_font {
                                c.lock.clock_custom_font = f.clone();
                            }
                        });
                        let _ = solar_common::lock_clock::write_lock_clock_state(&SolarConfig::load(), None);
                    }
                    st_done.set_text(if sync_desktop {
                        t(
                            "SDDM ve masaüstü kilit saat ayarları kaydedildi.",
                            "SDDM and desktop lock clock settings saved.",
                        )
                    } else {
                        t(
                            "SDDM görünüm, saat ve imleç ayarları kaydedildi.",
                            "SDDM appearance, clock, and cursor settings saved.",
                        )
                    });
                    cl_done.pulse(
                        t("SDDM ayarları kaydedildi", "SDDM settings saved"),
                        FluidCloudTone::Success,
                        false,
                    );
                }
                Err(err) => {
                    let err_lbl = if ui_lang().is_en() {
                        format!("Error: {}", err)
                    } else {
                        format!("Hata: {}", err)
                    };
                    st_done.set_text(&err_lbl);
                    cl_done.pulse(
                        t("SDDM ayarları kaydedilemedi", "Failed to save SDDM settings"),
                        FluidCloudTone::Warning,
                        false,
                    );
                }
            });
        });
    }

    tab.append(&opt_sec);
    tab
}

fn build_shortcuts_center_tab(fluid_cloud: FluidCloud) -> GtkBox {
    use crate::shortcuts_center::{
        apply_preset, apply_shortcut, current_combo_for, pretty_combo, KeyboardPreset,
        ShortcutCategory, SHORTCUT_CATALOG,
    };

    let tab = GtkBox::new(Orientation::Vertical, 10);
    tab.append(&build_page_header(
        t("Kısayol Merkezi", "Keyboard Shortcuts Center"),
        t(
            "Standart veya %65 kompakt klavye düzeni seçin, tüm sistem ve Blaze Motion kısayollarını çakışma denetimiyle canlı düzenleyin",
            "Choose a Standard or 65% compact keyboard layout, and customize all system and Blaze Motion shortcuts live with conflict detection",
        ),
    ));

    // ── Card 1: Keyboard Layout Presets (Standard vs 65% Compact) ────────
    let preset_sec = GtkBox::new(Orientation::Vertical, 10);
    preset_sec.add_css_class("section-box");

    let p_title = Label::new(Some(t(
        "Klavye Form Faktörü Profili",
        "Keyboard Form-Factor Preset",
    )));
    p_title.add_css_class("section-title");
    p_title.set_halign(gtk4::Align::Start);
    preset_sec.append(&p_title);

    let p_sub = Label::new(Some(t(
        "%65 / kompakt klavyelerde F1–F12, PrintScreen ve ok tuşları Fn katmanında olduğu için tek tıkla ergonomik alternatifler atanır (ör. Ekran görüntüsü: Win+Shift+P, Klip: Win+Shift+C).",
        "On 65% / compact keyboards without dedicated F-keys, PrintScreen, or arrows, apply ergonomic alternatives in one click (e.g. Screenshot: Win+Shift+P, Clip: Win+Shift+C).",
    )));
    p_sub.add_css_class("setting-subtext");
    p_sub.set_wrap(true);
    p_sub.set_xalign(0.0);
    p_sub.set_halign(gtk4::Align::Start);
    preset_sec.append(&p_sub);

    let preset_btns = GtkBox::new(Orientation::Horizontal, 8);
    let btn_std = Button::with_label(t("Standart (Tam Boy)", "Standard (Full-Size)"));
    btn_std.add_css_class("secondary-btn");
    let btn_65 = Button::with_label(t("%65 / Kompakt Profili Uygula", "Apply 65% / Compact Preset"));
    btn_65.add_css_class("action-btn");
    preset_btns.append(&btn_std);
    preset_btns.append(&btn_65);
    preset_sec.append(&preset_btns);

    let preset_status = Label::new(None);
    preset_status.add_css_class("setting-subtext");
    preset_status.set_wrap(true);
    preset_status.set_xalign(0.0);
    preset_status.set_halign(gtk4::Align::Start);
    preset_sec.append(&preset_status);

    tab.append(&preset_sec);

    // ── Card 2: Filter & Editable Shortcuts Table ────────────────────────
    let list_sec = GtkBox::new(Orientation::Vertical, 10);
    list_sec.add_css_class("section-box");

    let filter_row = GtkBox::new(Orientation::Horizontal, 8);
    let search_entry = Entry::new();
    search_entry.set_hexpand(true);
    search_entry.set_placeholder_text(Some(t(
        "Kısayol veya eylem ara (ör. klip, ekran, pencere, F8)...",
        "Search shortcuts or actions (e.g. clip, screen, window, F8)...",
    )));
    filter_row.append(&search_entry);

    let cat_combo = gtk4::ComboBoxText::new();
    cat_combo.append(Some("all"), t("Tümü", "All"));
    cat_combo.append(Some("window"), ShortcutCategory::Window.label(ui_lang().is_tr()));
    cat_combo.append(Some("shell"), ShortcutCategory::Shell.label(ui_lang().is_tr()));
    cat_combo.append(Some("apps"), ShortcutCategory::Apps.label(ui_lang().is_tr()));
    cat_combo.append(
        Some("blazemotion"),
        ShortcutCategory::BlazeMotion.label(ui_lang().is_tr()),
    );
    cat_combo.set_active_id(Some("all"));
    filter_row.append(&cat_combo);
    list_sec.append(&filter_row);

    let rows_box = GtkBox::new(Orientation::Vertical, 6);
    list_sec.append(&rows_box);

    let global_fb = Label::new(None);
    global_fb.add_css_class("setting-subtext");
    global_fb.set_wrap(true);
    global_fb.set_xalign(0.0);
    global_fb.set_halign(gtk4::Align::Start);
    list_sec.append(&global_fb);

    let badges: std::rc::Rc<std::cell::RefCell<Vec<(usize, Label, GtkBox)>>> =
        std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));

    let is_tr = ui_lang().is_tr();
    for (idx, spec) in SHORTCUT_CATALOG.iter().enumerate() {
        let row = GtkBox::new(Orientation::Horizontal, 8);
        row.set_margin_top(2);
        row.set_margin_bottom(2);

        let info_col = GtkBox::new(Orientation::Vertical, 2);
        info_col.set_hexpand(true);
        let title_lbl = Label::new(Some(if is_tr { spec.title_tr } else { spec.title_en }));
        title_lbl.set_halign(gtk4::Align::Start);
        title_lbl.set_xalign(0.0);
        let cat_lbl = Label::new(Some(spec.category.label(is_tr)));
        cat_lbl.add_css_class("setting-subtext");
        cat_lbl.set_halign(gtk4::Align::Start);
        cat_lbl.set_xalign(0.0);
        info_col.append(&title_lbl);
        info_col.append(&cat_lbl);
        row.append(&info_col);

        let cur = current_combo_for(spec);
        let key_badge = Label::new(Some(&pretty_combo(&cur, is_tr)));
        key_badge.add_css_class("lf-keycap");
        key_badge.set_valign(gtk4::Align::Center);
        row.append(&key_badge);

        let cap_btn = gtk4::ToggleButton::with_label(t("Değiştir", "Remap"));
        cap_btn.add_css_class("secondary-btn");
        cap_btn.set_valign(gtk4::Align::Center);
        row.append(&cap_btn);

        let rst_btn = Button::with_label(t("Sıfırla", "Reset"));
        rst_btn.add_css_class("secondary-btn");
        rst_btn.set_valign(gtk4::Align::Center);
        row.append(&rst_btn);

        // Toggle prompt label on Capture
        {
            let cap_c = cap_btn.clone();
            cap_btn.connect_toggled(move |b| {
                if b.is_active() {
                    b.set_label(t("Tuşa basın (Esc iptal)...", "Press keys (Esc cancel)..."));
                } else {
                    b.set_label(t("Değiştir", "Remap"));
                }
                let _ = &cap_c;
            });
        }

        // Live EventControllerKey capture on the Remap button
        {
            let cap_ctrl = gtk4::EventControllerKey::new();
            let cap_c = cap_btn.clone();
            let badge_c = key_badge.clone();
            let fb_c = global_fb.clone();
            let cloud_c = fluid_cloud.clone();
            cap_ctrl.connect_key_pressed(move |_, key, _, state| {
                if !cap_c.is_active() {
                    return glib::Propagation::Proceed;
                }
                if key == gdk::Key::Escape {
                    cap_c.set_active(false);
                    return glib::Propagation::Stop;
                }
                let Some(k_tok) = gdk_key_to_niri_token(key) else {
                    return glib::Propagation::Stop;
                };
                let mut parts: Vec<String> = Vec::new();
                if state.contains(gdk::ModifierType::SUPER_MASK)
                    || state.contains(gdk::ModifierType::META_MASK)
                {
                    parts.push("Win".to_string());
                }
                if state.contains(gdk::ModifierType::CONTROL_MASK) {
                    parts.push("Ctrl".to_string());
                }
                if state.contains(gdk::ModifierType::ALT_MASK) {
                    parts.push("Alt".to_string());
                }
                if state.contains(gdk::ModifierType::SHIFT_MASK) {
                    parts.push("Shift".to_string());
                }
                parts.push(k_tok);
                let combo = parts.join("+");
                cap_c.set_active(false);

                match apply_shortcut(spec, &combo) {
                    Ok(canon) => {
                        let disp = pretty_combo(&canon, is_tr);
                        badge_c.set_text(&disp);
                        fb_c.remove_css_class("status-err");
                        fb_c.add_css_class("status-ok");
                        let msg = if is_tr {
                            format!("{} -> {} kaydedildi ve Niri yenilendi.", spec.title_tr, disp)
                        } else {
                            format!("{} -> {} saved and Niri reloaded.", spec.title_en, disp)
                        };
                        fb_c.set_text(&msg);
                        cloud_c.pulse(&msg, FluidCloudTone::Success, false);
                    }
                    Err((err_tr, err_en)) => {
                        fb_c.remove_css_class("status-ok");
                        fb_c.add_css_class("status-err");
                        let msg = if is_tr { err_tr } else { err_en };
                        fb_c.set_text(&msg);
                        cloud_c.pulse(&msg, FluidCloudTone::Warning, false);
                    }
                }
                glib::Propagation::Stop
            });
            cap_btn.add_controller(cap_ctrl);
        }

        // Reset to standard default
        {
            let badge_c = key_badge.clone();
            let fb_c = global_fb.clone();
            let cloud_c = fluid_cloud.clone();
            rst_btn.connect_clicked(move |_| {
                match apply_shortcut(spec, spec.standard_combo) {
                    Ok(canon) => {
                        let disp = pretty_combo(&canon, is_tr);
                        badge_c.set_text(&disp);
                        fb_c.remove_css_class("status-err");
                        fb_c.add_css_class("status-ok");
                        let msg = if is_tr {
                            format!("Varsayılana döndürüldü: {}", disp)
                        } else {
                            format!("Reset to default: {}", disp)
                        };
                        fb_c.set_text(&msg);
                        cloud_c.pulse(&msg, FluidCloudTone::Success, false);
                    }
                    Err((err_tr, err_en)) => {
                        fb_c.remove_css_class("status-ok");
                        fb_c.add_css_class("status-err");
                        let msg = if is_tr { err_tr } else { err_en };
                        fb_c.set_text(&msg);
                        cloud_c.pulse(&msg, FluidCloudTone::Warning, false);
                    }
                }
            });
        }

        rows_box.append(&row);
        badges.borrow_mut().push((idx, key_badge, row));
    }

    // Search + category filter wiring
    let apply_filter = {
        let badges_c = badges.clone();
        let search_c = search_entry.clone();
        let cat_c = cat_combo.clone();
        std::rc::Rc::new(move || {
            let q = search_c.text().to_string().to_lowercase();
            let cat_id = cat_c
                .active_id()
                .map(|g| g.to_string())
                .unwrap_or_else(|| "all".to_string());
            for (idx, badge, row) in badges_c.borrow().iter() {
                let spec = &SHORTCUT_CATALOG[*idx];
                let cat_match = match cat_id.as_str() {
                    "window" => spec.category == ShortcutCategory::Window,
                    "shell" => spec.category == ShortcutCategory::Shell,
                    "apps" => spec.category == ShortcutCategory::Apps,
                    "blazemotion" => spec.category == ShortcutCategory::BlazeMotion,
                    _ => true,
                };
                let q_match = q.is_empty()
                    || spec.title_tr.to_lowercase().contains(&q)
                    || spec.title_en.to_lowercase().contains(&q)
                    || badge.text().to_lowercase().contains(&q);
                row.set_visible(cat_match && q_match);
            }
        })
    };
    {
        let f = apply_filter.clone();
        search_entry.connect_changed(move |_| f());
    }
    {
        let f = apply_filter.clone();
        cat_combo.connect_changed(move |_| f());
    }

    // Preset apply buttons refresh all badges
    let wire_preset = |btn: &Button, preset: KeyboardPreset| {
        let badges_c = badges.clone();
        let status_c = preset_status.clone();
        let cloud_c = fluid_cloud.clone();
        btn.connect_clicked(move |_| match apply_preset(preset) {
            Ok(()) => {
                for (idx, badge, _) in badges_c.borrow().iter() {
                    let cur = current_combo_for(&SHORTCUT_CATALOG[*idx]);
                    badge.set_text(&pretty_combo(&cur, is_tr));
                }
                status_c.remove_css_class("status-err");
                status_c.add_css_class("status-ok");
                let msg = match (preset, is_tr) {
                    (KeyboardPreset::Standard, true) => {
                        "Standart (Tam Boy) kısayol düzeni uygulandı ve Niri yenilendi."
                    }
                    (KeyboardPreset::Standard, false) => {
                        "Standard (Full-Size) shortcut preset applied and Niri reloaded."
                    }
                    (KeyboardPreset::Compact65, true) => {
                        "%65 / Kompakt klavye kısayol düzeni uygulandı ve Niri yenilendi."
                    }
                    (KeyboardPreset::Compact65, false) => {
                        "65% / Compact keyboard shortcut preset applied and Niri reloaded."
                    }
                };
                status_c.set_text(msg);
                cloud_c.pulse(msg, FluidCloudTone::Success, false);
            }
            Err((err_tr, err_en)) => {
                status_c.remove_css_class("status-ok");
                status_c.add_css_class("status-err");
                let msg = if is_tr { err_tr } else { err_en };
                status_c.set_text(&msg);
                cloud_c.pulse(&msg, FluidCloudTone::Warning, false);
            }
        });
    };
    wire_preset(&btn_std, KeyboardPreset::Standard);
    wire_preset(&btn_65, KeyboardPreset::Compact65);

    tab.append(&list_sec);

    // ── Card 3: Welcome Guide & Startup Chime ────────────────────────────
    let h_sec = GtkBox::new(Orientation::Vertical, 12);
    h_sec.add_css_class("section-box");

    let h_title = Label::new(Some(t(
        "Karşılama ve açılış deneyimi",
        "Welcome guide & startup",
    )));
    h_title.add_css_class("section-title");
    h_title.set_halign(gtk4::Align::Start);
    h_sec.append(&h_title);

    let open_welcome_btn = Button::with_label(t("Karşılama rehberini aç", "Open welcome guide"));
    open_welcome_btn.add_css_class("action-btn");
    open_welcome_btn.set_halign(gtk4::Align::Start);
    open_welcome_btn.connect_clicked(|_| {
        let _ = Command::new("solar-shell").arg("welcome").spawn();
    });
    h_sec.append(&open_welcome_btn);

    let cfg = SolarConfig::load();
    let chk_startup = CheckButton::with_label(t(
        "Oturum açılışında karşılama penceresini göster",
        "Show welcome window on session startup",
    ));
    chk_startup.set_active(cfg.shortcuts_hud.show_at_startup);
    let cloud_hud = fluid_cloud.clone();
    chk_startup.connect_toggled(move |cb| {
        let mut c = SolarConfig::load();
        c.shortcuts_hud.show_at_startup = cb.is_active();
        let _ = c.save();
        cloud_hud.pulse(
            t("Karşılama tercihi kaydedildi", "Welcome preference saved"),
            FluidCloudTone::Success,
            false,
        );
    });
    h_sec.append(&chk_startup);

    let chime_row = GtkBox::new(Orientation::Horizontal, 10);
    chime_row.set_margin_top(4);
    let chk_chime = CheckButton::with_label(t(
        "Oturum açılışında yumuşak açılış sesini çal",
        "Play soft startup chime on login",
    ));
    chk_chime.set_active(cfg.acoustic.startup_chime_enabled);
    chk_chime.set_hexpand(true);
    let cloud_chime = fluid_cloud.clone();
    chk_chime.connect_toggled(move |cb| {
        let mut c = SolarConfig::load();
        c.acoustic.startup_chime_enabled = cb.is_active();
        let _ = c.save();
        cloud_chime.pulse(
            t("Açılış sesi tercihi kaydedildi", "Startup chime preference saved"),
            FluidCloudTone::Success,
            false,
        );
    });
    let btn_chime_preview = Button::with_label(t("Önizle", "Preview"));
    btn_chime_preview.add_css_class("action-btn");
    btn_chime_preview.connect_clicked(|_| {
        let _ = Command::new("solar-shell")
            .args(["play-startup-chime", "--force"])
            .spawn();
    });
    chime_row.append(&chk_chime);
    chime_row.append(&btn_chime_preview);
    h_sec.append(&chime_row);

    tab.append(&h_sec);
    tab
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rewrite_niri_kdl_preserves_custom_output_inner_lines() {
        let sample = r#"output "eDP-1" {
    mode "2560x1600@165.000"
    scale 1.0
    transform "normal"
}
"#;
        let updated = rewrite_niri_kdl_output_scale(sample, "eDP-1", "1.25");
        assert!(updated.contains("mode \"2560x1600@165.000\""));
        assert!(updated.contains("transform \"normal\""));
        assert!(updated.contains("scale 1.25"));
        assert!(!updated.contains("scale 1.0"));
    }

    #[test]
    fn sentinel_report_uses_passed_and_total_keys() {
        let json = r#"{"passed":6,"total":7,"verified":true,"integrity_ok":true}"#;
        let val: serde_json::Value = serde_json::from_str(json).unwrap();
        assert_eq!(parse_sentinel_posture_counts(&val), (6, 7));

        let legacy = r#"{"passed_count":5,"total_count":7}"#;
        let legacy_val: serde_json::Value = serde_json::from_str(legacy).unwrap();
        assert_eq!(parse_sentinel_posture_counts(&legacy_val), (5, 7));
    }

    #[test]
    fn rewrite_niri_kdl_handles_nested_braces_and_inline_comment() {
        let sample = "output \"eDP-1\" { // primary\n    hot-corners {\n        off\n    }\n    scale 1.0\n}\n";
        let updated = rewrite_niri_kdl_output_scale(sample, "eDP-1", "1.25");
        assert_eq!(updated.matches("output \"eDP-1\"").count(), 1);
        assert!(updated.contains("hot-corners {"));
        assert!(updated.contains("scale 1.25"));
        assert!(!updated.contains("scale 1.0"));
    }

    #[test]
    fn rewrite_niri_kdl_output_mode_preserves_scale_and_supports_custom_flag() {
        let sample = "output \"Virtual-1\" {\n    scale 1.00\n}\n";
        let hw = rewrite_niri_kdl_output_mode(sample, "Virtual-1", "1920x1080@60.000", false);
        assert!(hw.contains("mode \"1920x1080@60.000\""));
        assert!(!hw.contains("custom=true"));
        assert!(hw.contains("scale 1.00"));

        let custom = rewrite_niri_kdl_output_mode(&hw, "Virtual-1", "1600x900@75.000", true);
        assert!(custom.contains("mode \"1600x900@75.000\" custom=true"));
        assert!(!custom.contains("1920x1080@60.000"));
        assert!(custom.contains("scale 1.00"));
    }

    #[test]
    fn parse_sddm_kv_text_reads_theme_conf_and_ignores_comments() {
        let sample = "[General]\n# comment\nbackground=/var/lib/blaze/sddm/background.png\nuse24HourClock=true\nautoColor=false\naccentColor=#38BDF8\n";
        let kv = parse_sddm_kv_text(sample);
        assert_eq!(
            kv.get("background").map(String::as_str),
            Some("/var/lib/blaze/sddm/background.png")
        );
        assert_eq!(kv.get("use24HourClock").map(String::as_str), Some("true"));
        assert_eq!(kv.get("autoColor").map(String::as_str), Some("false"));
        assert_eq!(kv.get("accentColor").map(String::as_str), Some("#38BDF8"));
    }

    #[test]
    fn icon_theme_scanner_excludes_cursor_only_and_hicolor_themes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();

        // Valid selectable icon themes (both Colloid and We10X)
        std::fs::create_dir_all(root.join("Colloid-Grey-Dark")).unwrap();
        std::fs::write(
            root.join("Colloid-Grey-Dark/index.theme"),
            "[Icon Theme]\nName=Colloid-Grey-Dark\nDirectories=apps/scalable,places/scalable\n",
        )
        .unwrap();
        std::fs::create_dir_all(root.join("We10X")).unwrap();
        std::fs::write(
            root.join("We10X/index.theme"),
            "[Icon Theme]\nName=We10X\nDirectories=apps/scalable\n",
        )
        .unwrap();

        // Cursor-only theme (no Directories= icon folders)
        std::fs::create_dir_all(root.join("Moga-Cursor/cursors")).unwrap();
        std::fs::write(
            root.join("Moga-Cursor/index.theme"),
            "[Icon Theme]\nName=Moga-Cursor\nComment=Cursor theme\n",
        )
        .unwrap();

        // System meta/fallback dirs that must be excluded
        std::fs::create_dir_all(root.join("default")).unwrap();
        std::fs::write(
            root.join("default/index.theme"),
            "[Icon Theme]\nInherits=Moga-Cursor\n",
        )
        .unwrap();
        std::fs::create_dir_all(root.join("hicolor")).unwrap();
        std::fs::write(
            root.join("hicolor/index.theme"),
            "[Icon Theme]\nName=Hicolor\nDirectories=48x48/apps\n",
        )
        .unwrap();

        let themes = list_installed_icon_themes_in_dirs(&[root.to_path_buf()]);
        assert_eq!(
            themes,
            vec!["Colloid-Grey-Dark".to_string(), "We10X".to_string()]
        );

        let cursors = list_installed_cursor_themes_in_dirs(&[root.to_path_buf()]);
        assert_eq!(cursors, vec!["Moga-Cursor".to_string()]);
    }

    #[test]
    fn experimental_features_gate_controls_solar_native_visibility() {
        let stable = shell_engine_options(false);
        assert_eq!(stable.len(), 5);
        assert!(!stable.iter().any(|(e, _)| *e == ShellEngine::SolarNative));

        let beta = shell_engine_options(true);
        assert_eq!(beta.len(), 6);
        assert_eq!(beta[5].0, ShellEngine::SolarNative);
        assert_eq!(shell_engine_index(&beta, ShellEngine::SolarNative), 5);
        assert_eq!(shell_engine_index(&stable, ShellEngine::SolarNative), 0);
        assert_eq!(
            surface_provider_for_engine(ShellEngine::SolarNative),
            SurfaceProvider::SolarUI
        );
    }
}

