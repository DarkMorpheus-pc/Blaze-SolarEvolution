// ==============================================================================
// Blaze Power Manager GUI — Inspired by Dell Optimizer Power & Battery &
// Dell Power Manager (Pure Rust + GTK4 + Cairo, Adaptive Light/Dark SolarUI)
// Embedded inside SolarUI Settings ("Güç ve Pil") AND standalone (`solar-shell power`)
// ==============================================================================

use crate::power_manager::{
    apply_battery_extender, apply_charge_mode, apply_dell_firmware_attr, apply_thermal_mode,
    clamp_charge_thresholds, BatteryChargeMode, BatteryHealthRating, PowerSnapshot, ThermalMode,
};
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CheckButton, CssProvider,
    DrawingArea, Expander, Grid, Label, Orientation, PolicyType, Scale, ScrolledWindow, Separator,
    SpinButton,
};
use solar_common::i18n::ui_lang;
use solar_common::{t, SolarConfig};
use std::cell::{Cell, RefCell};
use std::f64::consts::PI;
use std::rc::Rc;
use std::time::Duration;

fn power_manager_css_for(app_cfg: &solar_common::BlazeAppearanceConfig) -> String {
    let tk = solar_common::theme::resolve_theme_tokens(app_cfg);
    let is_light = tk.is_light;
    let (ar, ag, ab) = tk.accent_rgb;

    let hero_bg = if tk.is_glass {
        tk.surface_bg.clone()
    } else if is_light {
        "linear-gradient(135deg, rgba(255, 255, 255, 0.98), rgba(242, 246, 252, 0.96))".to_string()
    } else {
        "linear-gradient(135deg, rgba(25, 27, 34, 0.96), rgba(18, 20, 26, 0.96))".to_string()
    };
    let card_bg = tk.surface_bg.clone();
    let tile_bg = tk.raised_bg.clone();
    let tile_hover = tk.hover_bg.clone();
    let border = tk.border_subtle.clone();
    let fg = tk.text_primary.to_string();
    let muted = tk.text_secondary.to_string();
    let header_bg = tk.accent_hex.clone();
    let r_card = tk.radius_card;
    let r_ctrl = tk.radius_control;
    let win_bg = if tk.is_glass {
        "transparent".to_string()
    } else {
        tk.shell_bg.clone()
    };

    format!(
        r#"
window.blaze-power-window {{
    background: {win_bg};
    color: {fg};
    font-family: "DM Sans", sans-serif;
}}
.pm-topbar {{
    background: {header_bg};
    color: {accent_fg};
    padding: 12px 20px;
}}
.pm-topbar-title {{
    font-size: 16px;
    font-weight: 600;
    color: {accent_fg};
}}
.pm-topbar-sub {{
    font-size: 12px;
    color: {accent_fg};
    opacity: 0.85;
}}
.pm-hero {{
    background: {hero_bg};
    border: 1px solid {border};
    border-radius: {r_card}px;
    padding: 20px 22px;
    box-shadow: {shadow_card};
}}
.pm-big-pct {{
    font-size: 40px;
    font-weight: 700;
    color: {fg};
    font-feature-settings: "tnum";
}}
.pm-status-sub {{
    font-size: 13px;
    font-weight: 500;
    color: {muted};
}}
.pm-metric-k {{
    font-size: 10.5px;
    font-weight: 700;
    letter-spacing: 0.6px;
    color: {muted};
}}
.pm-metric-v {{
    font-size: 14px;
    font-weight: 700;
    color: {fg};
    font-feature-settings: "tnum";
}}
.pm-card {{
    background: {card_bg};
    border: 1px solid {border};
    border-radius: {r_card}px;
    padding: 16px 18px;
    box-shadow: {shadow_card};
}}
.pm-card-title {{
    font-size: 15px;
    font-weight: 700;
    color: {fg};
}}
.pm-card-sub {{
    font-size: 12px;
    color: {muted};
}}
.pm-tile {{
    background: {tile_bg};
    color: {fg};
    border: 1px solid {border};
    border-radius: {r_ctrl}px;
    padding: 14px 10px;
    min-height: 78px;
    transition: background-color 160ms cubic-bezier(0.22, 1, 0.36, 1),
                border-color 160ms cubic-bezier(0.22, 1, 0.36, 1);
}}
.pm-tile:hover {{
    background: {tile_hover};
    border-color: rgba({ar}, {ag}, {ab}, 0.55);
}}
.lf-reduced-motion .pm-tile {{
    transition: none;
}}
.pm-tile-active {{
    background: linear-gradient(135deg, {accent}, rgba({ar}, {ag}, {ab}, 0.86));
    color: {accent_fg};
    border: 1px solid {accent};
    box-shadow: 0 6px 20px rgba({ar}, {ag}, {ab}, 0.30);
}}
.pm-tile-active label {{
    color: {accent_fg};
}}
.pm-tile-title {{
    font-size: 13px;
    font-weight: 700;
}}
.pm-tile-desc {{
    font-size: 11px;
    opacity: 0.84;
}}
.pm-pill-badge {{
    background: rgba({ar}, {ag}, {ab}, 0.14);
    color: {accent};
    border: 1px solid rgba({ar}, {ag}, {ab}, 0.34);
    border-radius: 999px;
    padding: 3px 10px;
    font-size: 11.5px;
    font-weight: 600;
}}
.pm-detail-k {{
    font-size: 11.5px;
    color: {muted};
}}
.pm-detail-v {{
    font-size: 12px;
    font-weight: 600;
    color: {fg};
    font-feature-settings: "tnum";
}}
.pm-health-excellent {{ color: #16a34a; font-weight: 700; }}
.pm-health-good {{ color: #0284c7; font-weight: 700; }}
.pm-health-fair {{ color: #d97706; font-weight: 700; }}
.pm-health-poor {{ color: #dc2626; font-weight: 700; }}
"#,
        win_bg = win_bg,
        fg = fg,
        header_bg = header_bg,
        hero_bg = hero_bg,
        border = border,
        muted = muted,
        card_bg = card_bg,
        tile_bg = tile_bg,
        tile_hover = tile_hover,
        r_card = r_card,
        r_ctrl = r_ctrl,
        shadow_card = tk.shadow_card,
        accent = tk.accent_hex,
        accent_fg = tk.accent_fg,
        ar = ar,
        ag = ag,
        ab = ab,
    )
}

fn draw_rounded_rect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI * 0.5, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI * 0.5);
    cr.arc(x + r, y + h - r, r, PI * 0.5, PI);
    cr.arc(x + r, y + r, r, PI, PI * 1.5);
    cr.close_path();
}

/// Draws the clean vertical battery gauge modeled after Dell Optimizer Power & Battery.
fn draw_vertical_battery(cr: &cairo::Context, width: i32, height: i32, pct: u8, charging: bool) {
    let w = width as f64;
    let h = height as f64;
    let body_w = (w * 0.72).min(52.0);
    let body_h = h - 16.0;
    let bx = (w - body_w) * 0.5;
    let by = 11.0;

    // Top positive terminal cap
    let cap_w = body_w * 0.44;
    let cap_x = bx + (body_w - cap_w) * 0.5;
    draw_rounded_rect(cr, cap_x, 3.0, cap_w, 7.0, 3.0);
    cr.set_source_rgba(0.56, 0.72, 0.92, 0.65);
    let _ = cr.fill();

    // Outer translucent shell
    draw_rounded_rect(cr, bx, by, body_w, body_h, 10.0);
    cr.set_source_rgba(0.52, 0.72, 0.95, 0.16);
    let _ = cr.fill_preserve();
    cr.set_source_rgba(0.38, 0.64, 0.94, 0.55);
    cr.set_line_width(2.0);
    let _ = cr.stroke();

    // Fluid fill level
    let pad = 4.0;
    let inner_w = body_w - pad * 2.0;
    let inner_h = body_h - pad * 2.0;
    let fill_h = (inner_h * (pct as f64 / 100.0)).clamp(6.0, inner_h);
    let fy = by + pad + (inner_h - fill_h);

    draw_rounded_rect(cr, bx + pad, fy, inner_w, fill_h, 6.0);
    let grad = cairo::LinearGradient::new(bx, fy, bx + body_w, by + body_h);
    if pct <= 15 && !charging {
        grad.add_color_stop_rgba(0.0, 0.94, 0.27, 0.27, 0.96);
        grad.add_color_stop_rgba(1.0, 0.75, 0.16, 0.16, 0.96);
    } else if pct <= 35 && !charging {
        grad.add_color_stop_rgba(0.0, 0.96, 0.65, 0.14, 0.96);
        grad.add_color_stop_rgba(1.0, 0.85, 0.48, 0.08, 0.96);
    } else {
        grad.add_color_stop_rgba(0.0, 0.08, 0.56, 0.92, 0.96);
        grad.add_color_stop_rgba(1.0, 0.0, 0.40, 0.78, 0.98);
    }
    let _ = cr.set_source(&grad);
    let _ = cr.fill();

    // Subtle white bolt glyph when actively charging
    if charging {
        let cx = bx + body_w * 0.5;
        let cy = by + body_h * 0.5;
        cr.move_to(cx + 2.0, cy - 12.0);
        cr.line_to(cx - 7.0, cy + 1.0);
        cr.line_to(cx, cy + 1.0);
        cr.line_to(cx - 2.0, cy + 12.0);
        cr.line_to(cx + 7.0, cy - 1.0);
        cr.line_to(cx, cy - 1.0);
        cr.close_path();
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.94);
        let _ = cr.fill();
    }
}

fn format_health_label(rating: BatteryHealthRating, pct: Option<f64>) -> (String, &'static str) {
    let base = match rating {
        BatteryHealthRating::Excellent => t("Mükemmel", "Excellent"),
        BatteryHealthRating::Good => t("İyi", "Good"),
        BatteryHealthRating::Fair => t("Orta", "Fair"),
        BatteryHealthRating::Poor => t("Zayıf", "Poor"),
        BatteryHealthRating::Unknown => t("Bilinmiyor", "Unknown"),
    };
    let cls = match rating {
        BatteryHealthRating::Excellent => "pm-health-excellent",
        BatteryHealthRating::Good => "pm-health-good",
        BatteryHealthRating::Fair => "pm-health-fair",
        BatteryHealthRating::Poor => "pm-health-poor",
        BatteryHealthRating::Unknown => "pm-metric-v",
    };
    let text = if let Some(p) = pct {
        format!("{} ({:.0}%)", base, p)
    } else {
        base.to_string()
    };
    (text, cls)
}

fn format_duration_mins(mins: u32) -> String {
    let h = mins / 60;
    let m = mins % 60;
    if ui_lang().is_en() {
        if h > 0 {
            format!("{} hr {} min", h, m)
        } else {
            format!("{} min", m)
        }
    } else if h > 0 {
        format!("{} sa {} dk", h, m)
    } else {
        format!("{} dk", m)
    }
}

fn translate_battery_status(status: &str, ac_online: bool) -> String {
    match status {
        "Charging" => t("Şarj oluyor", "Charging").to_string(),
        "Discharging" => t("Pilde çalışıyor", "Discharging").to_string(),
        "Full" => t("Tam dolu · AC bağlı", "Full · AC connected").to_string(),
        "Not charging" => {
            if ac_online {
                t("AC bağlı (şarj sınırında)", "AC connected (charge limit held)").to_string()
            } else {
                t("Şarj olmuyor", "Not charging").to_string()
            }
        }
        _ => {
            if ac_online {
                t("AC Gücü", "AC Power").to_string()
            } else {
                status.to_string()
            }
        }
    }
}

/// Builds the complete Blaze Power Manager view (reused by both SolarUI Settings
/// "Güç ve Pil" tab and standalone `solar-shell power`).
pub fn build_power_manager_view(standalone: bool) -> GtkBox {
    thread_local! {
        static PM_CSS_INSTALLED: Cell<bool> = const { Cell::new(false) };
    }
    PM_CSS_INSTALLED.with(|installed| {
        if installed.get() {
            return;
        }
        if let Some(display) = gdk::Display::default() {
            installed.set(true);
            let provider = CssProvider::new();
            let init_app = SolarConfig::load().effective_appearance();
            provider.load_from_string(&power_manager_css_for(&init_app));
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_USER + 12,
            );
            let provider_live = provider;
            crate::appearance_sync::install_live_theme_watcher(move |next_app| {
                provider_live.load_from_string(&power_manager_css_for(next_app));
            });
        }
    });

    let root = GtkBox::new(Orientation::Vertical, 12);
    if !standalone {
        let hdr = GtkBox::new(Orientation::Horizontal, 10);
        hdr.set_valign(Align::Center);
        let title_col = crate::settings_design::build_page_hero_header(
            "power",
            t("Güç ve Pil", "Power & Battery"),
            t(
                "Pil sağlığı, şarj eşikleri, Serin/Sessiz/Ultra Performans termal fan profilleri ve pil uzatıcı",
                "Battery health, charge thresholds, Cool/Quiet/Ultra Performance thermal fan profiles, and battery extender",
            ),
        );
        title_col.set_hexpand(true);
        hdr.append(&title_col);

        let open_standalone_btn = Button::with_label(t("Ayrı pencerede aç", "Open standalone"));
        open_standalone_btn.add_css_class("secondary-btn");
        open_standalone_btn.set_valign(Align::Center);
        open_standalone_btn.connect_clicked(|_| {
            let _ = std::process::Command::new("solar-shell")
                .arg("power")
                .spawn();
        });
        hdr.append(&open_standalone_btn);
        root.append(&hdr);
    }

    let snap_rc: Rc<RefCell<PowerSnapshot>> = Rc::new(RefCell::new(PowerSnapshot::probe()));
    let status_banner = Label::new(None);
    status_banner.add_css_class("status-text");
    status_banner.set_halign(Align::Start);
    status_banner.set_wrap(true);
    status_banner.set_visible(false);

    // ── 1. TOP HERO BANNER (Dell Optimizer Power & Battery Style) ────────────
    let hero = GtkBox::new(Orientation::Vertical, 12);
    hero.add_css_class("pm-hero");

    let hero_top = GtkBox::new(Orientation::Horizontal, 18);
    hero_top.set_valign(Align::Center);

    let bat_canvas = DrawingArea::new();
    bat_canvas.set_content_width(64);
    bat_canvas.set_content_height(96);
    {
        let sn = snap_rc.clone();
        bat_canvas.set_draw_func(move |_, cr, w, h| {
            let s = sn.borrow();
            let (pct, charging) = s
                .battery
                .as_ref()
                .map(|b| (b.capacity_pct, b.status == "Charging"))
                .unwrap_or((100, s.ac_online));
            draw_vertical_battery(cr, w, h, pct, charging);
        });
    }
    hero_top.append(&bat_canvas);

    let pct_col = GtkBox::new(Orientation::Vertical, 2);
    pct_col.set_valign(Align::Center);
    let big_pct_lbl = Label::new(Some("100%"));
    big_pct_lbl.add_css_class("pm-big-pct");
    big_pct_lbl.set_halign(Align::Start);
    let status_sub_lbl = Label::new(None);
    status_sub_lbl.add_css_class("pm-status-sub");
    status_sub_lbl.set_halign(Align::Start);
    pct_col.append(&big_pct_lbl);
    pct_col.append(&status_sub_lbl);
    hero_top.append(&pct_col);

    // 3-metric inline telemetry strip (Health · Rate · Time)
    let metrics_row = GtkBox::new(Orientation::Horizontal, 22);
    metrics_row.set_hexpand(true);
    metrics_row.set_halign(Align::End);
    metrics_row.set_valign(Align::Center);

    let make_metric_col = |heading: &str| -> (GtkBox, Label) {
        let col = GtkBox::new(Orientation::Vertical, 2);
        let k = Label::new(Some(heading));
        k.add_css_class("pm-metric-k");
        k.set_halign(Align::Start);
        let v = Label::new(Some("—"));
        v.add_css_class("pm-metric-v");
        v.set_halign(Align::Start);
        col.append(&k);
        col.append(&v);
        (col, v)
    };
    let (m_health_box, m_health_val) = make_metric_col(t("PİL SAĞLIĞI", "BATTERY HEALTH"));
    let (m_rate_box, m_rate_val) = make_metric_col(t("GÜÇ AKIŞI", "POWER RATE"));
    let (m_time_box, m_time_val) = make_metric_col(t("KALAN SÜRE", "TIME REMAINING"));
    metrics_row.append(&m_health_box);
    metrics_row.append(&m_rate_box);
    metrics_row.append(&m_time_box);
    hero_top.append(&metrics_row);
    hero.append(&hero_top);

    // Expandable Battery & Hardware Details (Matches Image 5)
    let details_exp = Expander::new(Some(t("Pil ve donanım detayları", "Battery & hardware details")));
    let details_grid = Grid::new();
    details_grid.set_column_spacing(22);
    details_grid.set_row_spacing(6);
    details_grid.set_margin_top(8);
    let d_mfr = Label::new(Some("—"));
    let d_model = Label::new(Some("—"));
    let d_serial = Label::new(Some("—"));
    let d_tech = Label::new(Some("—"));
    let d_cap = Label::new(Some("—"));
    let d_volt = Label::new(Some("—"));
    let d_fans = Label::new(Some("—"));
    let d_temp = Label::new(Some("—"));
    for (idx, (k_txt, v_lbl)) in [
        (t("Üretici", "Manufacturer"), &d_mfr),
        (t("Model", "Model"), &d_model),
        (t("Seri No", "Serial"), &d_serial),
        (t("Teknoloji", "Technology"), &d_tech),
        (t("Kapasite (Güncel / Tasarım)", "Capacity (Full / Design)"), &d_cap),
        (t("Gerilim", "Voltage"), &d_volt),
        (t("Fan Hızları", "Fan Speeds"), &d_fans),
        (t("Sıcaklık", "Temperature"), &d_temp),
    ]
    .iter()
    .enumerate()
    {
        let row = (idx / 2) as i32;
        let col = ((idx % 2) * 2) as i32;
        let kl = Label::new(Some(k_txt));
        kl.add_css_class("pm-detail-k");
        kl.set_halign(Align::Start);
        v_lbl.add_css_class("pm-detail-v");
        v_lbl.set_halign(Align::Start);
        details_grid.attach(&kl, col, row, 1, 1);
        details_grid.attach(*v_lbl, col + 1, row, 1, 1);
    }
    details_exp.set_child(Some(&details_grid));
    hero.append(&details_exp);
    root.append(&hero);
    root.append(&status_banner);

    // ── 2. THERMAL MANAGEMENT CARD (4-Tile Dell Optimizer Grid) ──────────────
    let therm_card = GtkBox::new(Orientation::Vertical, 12);
    therm_card.add_css_class("pm-card");

    let therm_hdr = GtkBox::new(Orientation::Horizontal, 10);
    let therm_hdr_txt = GtkBox::new(Orientation::Vertical, 2);
    therm_hdr_txt.set_hexpand(true);
    let therm_title = Label::new(Some(t("Termal Yönetim", "Thermal Management")));
    therm_title.add_css_class("pm-card-title");
    therm_title.set_halign(Align::Start);
    let therm_sub = Label::new(Some(t(
        "Fan hızını ve işlemci ısı yönetimini yüzey sıcaklığı veya sessizlik ihtiyacınıza göre ayarlayın",
        "Adjust cooling fan speed and processor heat management for cooler surface temperature, silence, or performance",
    )));
    therm_sub.add_css_class("pm-card-sub");
    therm_sub.set_halign(Align::Start);
    therm_sub.set_wrap(true);
    therm_hdr_txt.append(&therm_title);
    therm_hdr_txt.append(&therm_sub);
    therm_hdr.append(&therm_hdr_txt);

    let therm_live_badge = Label::new(Some("—"));
    therm_live_badge.add_css_class("pm-pill-badge");
    therm_live_badge.set_valign(Align::Center);
    therm_hdr.append(&therm_live_badge);
    therm_card.append(&therm_hdr);

    let cfg_init = SolarConfig::load();
    let sync_os_chk = CheckButton::with_label(t(
        "Termal yönetim modunu işletim sistemi güç profiliyle (UPower / Tuned) eşitle",
        "Synchronize thermal management mode with OS power profile (UPower / Tuned)",
    ));
    sync_os_chk.set_active(cfg_init.power.sync_os_power_profile);
    sync_os_chk.connect_toggled(|chk| {
        let on = chk.is_active();
        let _ = SolarConfig::update(|c| {
            c.power.sync_os_power_profile = on;
        });
    });

    let tiles_row = GtkBox::new(Orientation::Horizontal, 10);
    tiles_row.set_homogeneous(true);

    let thermal_defs: [(ThermalMode, &str, &str, &str); 4] = [
        (
            ThermalMode::Optimized,
            "power-profile-balanced-symbolic",
            t("Optimize", "Optimized"),
            t("Dengeli fan ve performans", "Balanced cooling & speed"),
        ),
        (
            ThermalMode::Cool,
            "weather-snow-symbolic",
            t("Serin (Cool)", "Cool"),
            t("Yüzey sıcaklığını düşürür", "Lowers chassis temperature"),
        ),
        (
            ThermalMode::Quiet,
            "audio-volume-muted-symbolic",
            t("Sessiz", "Quiet"),
            t("Düşük fan sesi", "Minimizes fan noise"),
        ),
        (
            ThermalMode::UltraPerformance,
            "power-profile-performance-symbolic",
            t("Ultra Performans", "Ultra Performance"),
            t("Maksimum fan ve güç", "Max fan & processor power"),
        ),
    ];

    let thermal_buttons: Rc<RefCell<Vec<(ThermalMode, Button)>>> = Rc::new(RefCell::new(Vec::new()));
    let active_thermal_desc = Label::new(None);
    active_thermal_desc.add_css_class("pm-card-sub");
    active_thermal_desc.set_halign(Align::Start);
    active_thermal_desc.set_wrap(true);

    let update_thermal_selection_ui: Rc<dyn Fn(ThermalMode)> = {
        let btns = thermal_buttons.clone();
        let desc = active_thermal_desc.clone();
        Rc::new(move |active: ThermalMode| {
            for (m, b) in btns.borrow().iter() {
                if *m == active {
                    b.add_css_class("pm-tile-active");
                } else {
                    b.remove_css_class("pm-tile-active");
                }
            }
            desc.set_text(match active {
                ThermalMode::Optimized => t(
                    "Standart soğutma ve işlemci ısı yönetimi: performans, fan sesi ve sıcaklık arasında dengeli çalışma.",
                    "Standard cooling and heat management balancing performance, fan acoustics, and temperature.",
                ),
                ThermalMode::Cool => t(
                    "Soğutma fanlarını daha agresif çalıştırarak kasa/klavye yüzey sıcaklığını düşürür (hafif performans ve ses artışı olabilir).",
                    "Increases cooling fan speed and moderates processor thermals to keep laptop surface cooler.",
                ),
                ThermalMode::Quiet => t(
                    "Fan gürültüsünü azaltmak için işlemci gücü ve fan hızını kısar (yüzey sıcaklığı bir miktar artabilir).",
                    "Reduces fan noise with conservative processor thermal envelope.",
                ),
                ThermalMode::UltraPerformance => t(
                    "Yoğun iş yükleri için işlemci güç sınırını ve soğutma fan hızını en üst düzeye çıkarır.",
                    "Maximizes processor power and cooling fan speed for sustained heavy workloads.",
                ),
            });
        })
    };

    for (mode, icon_name, label_txt, sub_txt) in thermal_defs {
        let btn = Button::new();
        btn.add_css_class("pm-tile");
        let inner = GtkBox::new(Orientation::Vertical, 4);
        inner.set_halign(Align::Center);
        inner.set_valign(Align::Center);
        let ic = gtk4::Image::from_icon_name(icon_name);
        ic.set_pixel_size(22);
        let l1 = Label::new(Some(label_txt));
        l1.add_css_class("pm-tile-title");
        let l2 = Label::new(Some(sub_txt));
        l2.add_css_class("pm-tile-desc");
        l2.set_wrap(true);
        l2.set_justify(gtk4::Justification::Center);
        inner.append(&ic);
        inner.append(&l1);
        inner.append(&l2);
        btn.set_child(Some(&inner));
        tiles_row.append(&btn);
        thermal_buttons.borrow_mut().push((mode, btn.clone()));

        let sync_c = sync_os_chk.clone();
        let st_b = status_banner.clone();
        let upd_t = update_thermal_selection_ui.clone();
        let sn_c = snap_rc.clone();
        btn.connect_clicked(move |_| {
            let sync_flag = sync_c.is_active();
            for cls in ["status-text-ok", "status-text-warn", "status-text-danger"] {
                st_b.remove_css_class(cls);
            }
            st_b.set_text(t("Termal profil uygulanıyor...", "Applying thermal profile..."));
            st_b.set_visible(true);
            let (tx, rx) = async_channel::bounded::<Result<String, String>>(1);
            std::thread::spawn(move || {
                let res = apply_thermal_mode(mode, sync_flag).map_err(|e| e.to_string());
                let _ = tx.send_blocking(res);
            });
            let st_done = st_b.clone();
            let upd_done = upd_t.clone();
            let sn_done = sn_c.clone();
            glib::MainContext::default().spawn_local(async move {
                if let Ok(res) = rx.recv().await {
                    match res {
                        Ok(summary) => {
                            *sn_done.borrow_mut() = PowerSnapshot::probe();
                            upd_done(mode);
                            st_done.add_css_class("status-text-ok");
                            st_done.set_text(&format!(
                                "{}: {}",
                                t("Termal mod güncellendi", "Thermal mode updated"),
                                summary
                            ));
                        }
                        Err(err) => {
                            st_done.add_css_class("status-text-warn");
                            st_done.set_text(&format!(
                                "{}: {}",
                                t("Termal mod uygulanamadı", "Could not apply thermal mode"),
                                err
                            ));
                        }
                    }
                }
            });
        });
    }

    therm_card.append(&tiles_row);
    therm_card.append(&active_thermal_desc);
    therm_card.append(&sync_os_chk);
    root.append(&therm_card);

    // ── 3. BATTERY CHARGE MODE CARD (All 5 Authentic Dell Power Manager Modes) ─
    let charge_card = GtkBox::new(Orientation::Vertical, 12);
    charge_card.add_css_class("pm-card");

    let ch_title = Label::new(Some(t(
        "Pil Şarj Ayarları (AC ve Ömür Koruması)",
        "Battery Charge Settings (AC & Longevity)",
    )));
    ch_title.add_css_class("pm-card-title");
    ch_title.set_halign(Align::Start);
    let ch_sub = Label::new(Some(t(
        "Çoğunlukla prizde kullanıyorsanız Öncelikli AC veya Özel (%50–%80) seçerek pil ömrünü koruyun",
        "Extend battery lifespan with Primarily AC Use or Custom thresholds (50%–80%) when mostly plugged in",
    )));
    ch_sub.add_css_class("pm-card-sub");
    ch_sub.set_halign(Align::Start);
    ch_sub.set_wrap(true);
    charge_card.append(&ch_title);
    charge_card.append(&ch_sub);

    let charge_row = GtkBox::new(Orientation::Horizontal, 8);
    charge_row.set_homogeneous(true);

    let charge_defs: [(BatteryChargeMode, &str, &str); 5] = [
        (
            BatteryChargeMode::Adaptive,
            t("Uyarlanabilir", "Adaptive"),
            t("Otomatik kullanım profili", "Auto usage profile"),
        ),
        (
            BatteryChargeMode::PrimarilyAc,
            t("Öncelikli AC", "Primarily AC"),
            t("Prizde pil ömrünü korur", "Extends life on AC"),
        ),
        (
            BatteryChargeMode::Standard,
            t("Standart", "Standard"),
            t("Normal tam şarj (%100)", "Standard full charge"),
        ),
        (
            BatteryChargeMode::ExpressCharge,
            t("Hızlı Şarj", "ExpressCharge"),
            t("Daha hızlı dolum", "Rapid charging"),
        ),
        (
            BatteryChargeMode::Custom,
            t("Özel", "Custom"),
            t("Başlat / Durdur eşiği", "Start / Stop limits"),
        ),
    ];

    let custom_box = GtkBox::new(Orientation::Vertical, 8);
    custom_box.set_margin_top(6);

    let init_snap = snap_rc.borrow().clone();
    let init_start = init_snap
        .battery
        .as_ref()
        .and_then(|b| b.start_threshold)
        .unwrap_or(cfg_init.power.custom_charge_start);
    let init_stop = init_snap
        .battery
        .as_ref()
        .and_then(|b| b.end_threshold)
        .unwrap_or(cfg_init.power.custom_charge_stop);
    let (init_start, init_stop) = clamp_charge_thresholds(init_start, init_stop);

    let start_row = GtkBox::new(Orientation::Horizontal, 10);
    let start_lbl = Label::new(Some(&format!(
        "{}: {}%",
        t("Şarjı başlatma eşiği", "Start charging below"),
        init_start
    )));
    start_lbl.set_width_chars(24);
    start_lbl.set_halign(Align::Start);
    let start_scale = Scale::with_range(Orientation::Horizontal, 50.0, 95.0, 1.0);
    start_scale.set_value(init_start as f64);
    start_scale.set_hexpand(true);
    start_row.append(&start_lbl);
    start_row.append(&start_scale);

    let stop_row = GtkBox::new(Orientation::Horizontal, 10);
    let stop_lbl = Label::new(Some(&format!(
        "{}: {}%",
        t("Şarjı durdurma eşiği", "Stop charging at"),
        init_stop
    )));
    stop_lbl.set_width_chars(24);
    stop_lbl.set_halign(Align::Start);
    let stop_scale = Scale::with_range(Orientation::Horizontal, 55.0, 100.0, 1.0);
    stop_scale.set_value(init_stop as f64);
    stop_scale.set_hexpand(true);
    stop_row.append(&stop_lbl);
    stop_row.append(&stop_scale);

    {
        let sl = start_lbl.clone();
        let st_s = stop_scale.clone();
        start_scale.connect_value_changed(move |sc| {
            let v = sc.value().round() as u8;
            if st_s.value().round() as u8 <= v + 4 {
                st_s.set_value((v + 5).min(100) as f64);
            }
            sl.set_text(&format!(
                "{}: {}%",
                t("Şarjı başlatma eşiği", "Start charging below"),
                v
            ));
        });
    }
    {
        let el = stop_lbl.clone();
        let st_a = start_scale.clone();
        stop_scale.connect_value_changed(move |sc| {
            let v = sc.value().round() as u8;
            if st_a.value().round() as u8 >= v.saturating_sub(4) {
                st_a.set_value(v.saturating_sub(5).max(50) as f64);
            }
            el.set_text(&format!(
                "{}: {}%",
                t("Şarjı durdurma eşiği", "Stop charging at"),
                v
            ));
        });
    }

    let apply_custom_btn = Button::with_label(t("Özel şarj sınırlarını uygula", "Apply custom limits"));
    apply_custom_btn.add_css_class("action-btn");
    apply_custom_btn.set_halign(Align::End);

    custom_box.append(&start_row);
    custom_box.append(&stop_row);
    custom_box.append(&apply_custom_btn);

    let editing_custom_charge = Rc::new(Cell::new(false));
    let charge_buttons: Rc<RefCell<Vec<(BatteryChargeMode, Button)>>> =
        Rc::new(RefCell::new(Vec::new()));
    let update_charge_ui: Rc<dyn Fn(BatteryChargeMode)> = {
        let btns = charge_buttons.clone();
        let cbox = custom_box.clone();
        Rc::new(move |active: BatteryChargeMode| {
            for (m, b) in btns.borrow().iter() {
                if *m == active {
                    b.add_css_class("pm-tile-active");
                } else {
                    b.remove_css_class("pm-tile-active");
                }
            }
            cbox.set_visible(active == BatteryChargeMode::Custom);
        })
    };

    let trigger_charge_apply: Rc<dyn Fn(BatteryChargeMode)> = {
        let sn_c = snap_rc.clone();
        let st_b = status_banner.clone();
        let upd_c = update_charge_ui.clone();
        let edit_flag = editing_custom_charge.clone();
        let ss = start_scale.clone();
        let es = stop_scale.clone();
        Rc::new(move |mode: BatteryChargeMode| {
            let bat_name = sn_c
                .borrow()
                .battery
                .as_ref()
                .map(|b| b.name.clone())
                .unwrap_or_else(|| "BAT0".to_string());
            let s_val = ss.value().round() as u8;
            let e_val = es.value().round() as u8;
            for cls in ["status-text-ok", "status-text-warn", "status-text-danger"] {
                st_b.remove_css_class(cls);
            }
            st_b.set_text(t("Pil şarj modu uygulanıyor...", "Applying battery charge mode..."));
            st_b.set_visible(true);
            let (tx, rx) = async_channel::bounded::<Result<String, String>>(1);
            std::thread::spawn(move || {
                let res = apply_charge_mode(&bat_name, mode, s_val, e_val)
                    .map_err(|e| e.to_string());
                let _ = tx.send_blocking(res);
            });
            let st_done = st_b.clone();
            let upd_done = upd_c.clone();
            let sn_done = sn_c.clone();
            let edit_done = edit_flag.clone();
            glib::MainContext::default().spawn_local(async move {
                if let Ok(res) = rx.recv().await {
                    match res {
                        Ok(summary) => {
                            edit_done.set(false);
                            *sn_done.borrow_mut() = PowerSnapshot::probe();
                            upd_done(mode);
                            st_done.add_css_class("status-text-ok");
                            st_done.set_text(&format!(
                                "{}: {}",
                                t("Şarj modu uygulandı", "Charge mode applied"),
                                summary
                            ));
                        }
                        Err(err) => {
                            st_done.add_css_class("status-text-warn");
                            st_done.set_text(&format!(
                                "{}: {}",
                                t("Şarj modu uygulanamadı", "Could not apply charge mode"),
                                err
                            ));
                        }
                    }
                }
            });
        })
    };

    for (mode, title_txt, sub_txt) in charge_defs {
        let btn = Button::new();
        btn.add_css_class("pm-tile");
        let inner = GtkBox::new(Orientation::Vertical, 3);
        inner.set_halign(Align::Center);
        inner.set_valign(Align::Center);
        let l1 = Label::new(Some(title_txt));
        l1.add_css_class("pm-tile-title");
        let l2 = Label::new(Some(sub_txt));
        l2.add_css_class("pm-tile-desc");
        l2.set_wrap(true);
        l2.set_justify(gtk4::Justification::Center);
        inner.append(&l1);
        inner.append(&l2);
        btn.set_child(Some(&inner));

        let supported = init_snap
            .battery
            .as_ref()
            .map(|b| b.supports_charge_mode(mode))
            .unwrap_or(false);
        if !supported {
            btn.set_sensitive(false);
            btn.set_tooltip_text(Some(t(
                "Bu pil veya anakart donanımı bu şarj modunu desteklemiyor",
                "This battery/firmware does not expose this charge mode",
            )));
        }

        let trig = trigger_charge_apply.clone();
        let upd = update_charge_ui.clone();
        let edit_btn = editing_custom_charge.clone();
        btn.connect_clicked(move |_| {
            if mode == BatteryChargeMode::Custom {
                edit_btn.set(true);
                upd(BatteryChargeMode::Custom);
            } else {
                edit_btn.set(false);
                trig(mode);
            }
        });
        charge_row.append(&btn);
        charge_buttons.borrow_mut().push((mode, btn));
    }

    {
        let trig = trigger_charge_apply.clone();
        apply_custom_btn.connect_clicked(move |_| trig(BatteryChargeMode::Custom));
    }

    charge_card.append(&charge_row);
    charge_card.append(&custom_box);
    root.append(&charge_card);

    // ── 4. BATTERY EXTENDER & PEAK SHIFT / ADVANCED CHARGE ───────────────────
    let ext_card = GtkBox::new(Orientation::Vertical, 10);
    ext_card.add_css_class("pm-card");
    let ext_title = Label::new(Some(t(
        "Pil Uzatıcı & Gelişmiş Özellikler",
        "Battery Extender & Advanced Features",
    )));
    ext_title.add_css_class("pm-card-title");
    ext_title.set_halign(Align::Start);
    ext_card.append(&ext_title);

    let chk_turbo = CheckButton::with_label(t(
        "İşlemci turbo hızını sınırla (EPP: güç tasarrufu + düşük ısı)",
        "Cap CPU turbo boost (EPP: power saver + lower heat)",
    ));
    chk_turbo.set_active(cfg_init.power.extender_cap_turbo);
    let chk_bright = CheckButton::with_label(t(
        "Ekran parlaklığını %45 seviyesine çek",
        "Trim display brightness to 45%",
    ));
    chk_bright.set_active(cfg_init.power.extender_trim_brightness);

    let ext_btn_row = GtkBox::new(Orientation::Horizontal, 8);
    let ext_on_btn = Button::with_label(t("Pil Uzatıcıyı Etkinleştir", "Turn On Battery Extender"));
    ext_on_btn.add_css_class("action-btn");
    let ext_off_btn = Button::with_label(t("Normal Moda Dön", "Restore Normal Power"));
    ext_off_btn.add_css_class("secondary-btn");
    ext_btn_row.append(&ext_on_btn);
    ext_btn_row.append(&ext_off_btn);

    {
        let ct = chk_turbo.clone();
        let cb = chk_bright.clone();
        let sb = status_banner.clone();
        ext_on_btn.connect_clicked(move |_| {
            let cap_t = ct.is_active();
            let trim_b = cb.is_active();
            let (tx, rx) = async_channel::bounded::<Result<String, String>>(1);
            std::thread::spawn(move || {
                let _ = tx.send_blocking(
                    apply_battery_extender(true, trim_b, cap_t).map_err(|e| e.to_string()),
                );
            });
            let sb2 = sb.clone();
            glib::MainContext::default().spawn_local(async move {
                if let Ok(res) = rx.recv().await {
                    for cls in ["status-text-ok", "status-text-warn"] {
                        sb2.remove_css_class(cls);
                    }
                    match res {
                        Ok(_) => {
                            sb2.add_css_class("status-text-ok");
                            sb2.set_text(t(
                                "Pil Uzatıcı etkinleştirildi",
                                "Battery Extender enabled",
                            ));
                        }
                        Err(e) => {
                            sb2.add_css_class("status-text-warn");
                            sb2.set_text(&e);
                        }
                    }
                    sb2.set_visible(true);
                }
            });
        });
    }
    {
        let sb = status_banner.clone();
        ext_off_btn.connect_clicked(move |_| {
            let (tx, rx) = async_channel::bounded::<Result<String, String>>(1);
            std::thread::spawn(move || {
                let _ = tx.send_blocking(
                    apply_battery_extender(false, false, false).map_err(|e| e.to_string()),
                );
            });
            let sb2 = sb.clone();
            glib::MainContext::default().spawn_local(async move {
                if let Ok(res) = rx.recv().await {
                    for cls in ["status-text-ok", "status-text-warn"] {
                        sb2.remove_css_class(cls);
                    }
                    match res {
                        Ok(_) => {
                            sb2.add_css_class("status-text-ok");
                            sb2.set_text(t(
                                "Önceki güç ve parlaklık ayarları geri yüklendi",
                                "Previous power and brightness settings restored",
                            ));
                        }
                        Err(e) => {
                            sb2.add_css_class("status-text-warn");
                            sb2.set_text(&format!(
                                "{}: {}",
                                t("Ayarlar geri yüklenemedi", "Could not restore power settings"),
                                e
                            ));
                        }
                    }
                    sb2.set_visible(true);
                }
            });
        });
    }

    ext_card.append(&chk_turbo);
    ext_card.append(&chk_bright);
    ext_card.append(&ext_btn_row);

    // Low-battery alert threshold setting (persists directly to SolarConfig.power.low_battery_alert_pct)
    ext_card.append(&Separator::new(Orientation::Horizontal));
    let alert_row = GtkBox::new(Orientation::Horizontal, 10);
    let alert_lbl = Label::new(Some(t(
        "Düşük pil uyarı eşiği (%)",
        "Low battery alert threshold (%)",
    )));
    alert_lbl.add_css_class("pm-card-sub");
    alert_lbl.set_hexpand(true);
    alert_lbl.set_halign(Align::Start);
    let alert_spin = SpinButton::with_range(5.0, 50.0, 5.0);
    alert_spin.set_value(cfg_init.power.low_battery_alert_pct.clamp(5, 50) as f64);
    alert_spin.connect_value_changed(|sp| {
        let pct = (sp.value().round() as u8).clamp(5, 50);
        let _ = SolarConfig::update(|c| {
            c.power.low_battery_alert_pct = pct;
        });
    });
    alert_row.append(&alert_lbl);
    alert_row.append(&alert_spin);
    ext_card.append(&alert_row);

    // Optional Dell Firmware Advanced Charge / Peak Shift controls (per-attribute support check!)
    if init_snap.dell_attrs.available {
        ext_card.append(&Separator::new(Orientation::Horizontal));
        let dell_lbl = Label::new(Some(t(
            "Dell Firmware: Gelişmiş Şarj ve Peak Shift",
            "Dell Firmware: Advanced Charge & Peak Shift",
        )));
        dell_lbl.add_css_class("pm-card-title");
        dell_lbl.set_halign(Align::Start);
        ext_card.append(&dell_lbl);

        let has_adv = init_snap.dell_attrs.has_adv_charge;
        let has_peak = init_snap.dell_attrs.has_peak_shift;
        let has_thresh = init_snap.dell_attrs.has_peak_shift_threshold;

        let dell_row = GtkBox::new(Orientation::Horizontal, 10);
        let adv_chk = CheckButton::with_label(t("Gelişmiş Şarj (Advanced Charge)", "Advanced Charge"));
        adv_chk.set_active(
            init_snap
                .dell_attrs
                .adv_charge
                .as_deref()
                .map(|v| v.eq_ignore_ascii_case("Enabled"))
                .unwrap_or(false),
        );
        adv_chk.set_sensitive(has_adv);
        if !has_adv {
            adv_chk.set_tooltip_text(Some(t(
                "Bu cihazda desteklenmiyor",
                "Not exposed by this firmware",
            )));
        }
        let peak_chk = CheckButton::with_label(t("Yoğun Saat (Peak Shift)", "Peak Shift"));
        peak_chk.set_active(
            init_snap
                .dell_attrs
                .peak_shift
                .as_deref()
                .map(|v| v.eq_ignore_ascii_case("Enabled"))
                .unwrap_or(false),
        );
        peak_chk.set_sensitive(has_peak);
        let peak_spin = SpinButton::with_range(15.0, 100.0, 5.0);
        peak_spin.set_value(init_snap.dell_attrs.peak_shift_threshold.unwrap_or(20) as f64);
        peak_spin.set_sensitive(has_thresh);
        let dell_apply_btn = Button::with_label(t("Firmware'e uygula", "Apply to firmware"));
        dell_apply_btn.add_css_class("secondary-btn");

        let sb = status_banner.clone();
        let ac = adv_chk.clone();
        let pc = peak_chk.clone();
        let ps = peak_spin.clone();
        dell_apply_btn.connect_clicked(move |_| {
            let av = if ac.is_active() { "Enabled" } else { "Disabled" };
            let pv = if pc.is_active() { "Enabled" } else { "Disabled" };
            let pt = (ps.value().round() as u8).clamp(15, 100).to_string();
            let (tx, rx) = async_channel::bounded::<Result<(), String>>(1);
            std::thread::spawn(move || {
                let mut res: Result<(), String> = Ok(());
                if has_adv {
                    res = res.and_then(|_| {
                        apply_dell_firmware_attr("AdvBatteryChargeCfg", av).map_err(|e| e.to_string())
                    });
                }
                if has_peak {
                    res = res.and_then(|_| {
                        apply_dell_firmware_attr("PeakShiftCfg", pv).map_err(|e| e.to_string())
                    });
                }
                if has_thresh {
                    res = res.and_then(|_| {
                        apply_dell_firmware_attr("PeakShiftBatteryThreshold", &pt)
                            .map_err(|e| e.to_string())
                    });
                }
                let _ = tx.send_blocking(res);
            });
            let sb2 = sb.clone();
            glib::MainContext::default().spawn_local(async move {
                if let Ok(res) = rx.recv().await {
                    for cls in ["status-text-ok", "status-text-warn"] {
                        sb2.remove_css_class(cls);
                    }
                    match res {
                        Ok(()) => {
                            sb2.add_css_class("status-text-ok");
                            sb2.set_text(t(
                                "Dell firmware şarj/Peak Shift ayarları güncellendi",
                                "Dell firmware Advanced Charge & Peak Shift updated",
                            ));
                        }
                        Err(e) => {
                            sb2.add_css_class("status-text-warn");
                            sb2.set_text(&format!(
                                "{}: {}",
                                t(
                                    "BIOS/Firmware yazma engellendi (BIOS şifresi olabilir)",
                                    "BIOS/Firmware write rejected (check BIOS lock)"
                                ),
                                e
                            ));
                        }
                    }
                    sb2.set_visible(true);
                }
            });
        });

        dell_row.append(&adv_chk);
        dell_row.append(&peak_chk);
        dell_row.append(&peak_spin);
        dell_row.append(&dell_apply_btn);
        ext_card.append(&dell_row);
    }

    root.append(&ext_card);

    // ── LIVE TELEMETRY REFRESH CLOSURE (runs immediately + every 3s) ─────────
    let refresh_telemetry: Rc<dyn Fn()> = {
        let sn = snap_rc.clone();
        let canvas = bat_canvas.clone();
        let pct_l = big_pct_lbl.clone();
        let st_l = status_sub_lbl.clone();
        let h_v = m_health_val.clone();
        let r_v = m_rate_val.clone();
        let t_v = m_time_val.clone();
        let dm = d_mfr.clone();
        let dmo = d_model.clone();
        let ds = d_serial.clone();
        let dt = d_tech.clone();
        let dc = d_cap.clone();
        let dv = d_volt.clone();
        let df = d_fans.clone();
        let dte = d_temp.clone();
        let tb = therm_live_badge.clone();
        let upd_therm = update_thermal_selection_ui.clone();
        let upd_charge = update_charge_ui.clone();
        let edit_custom = editing_custom_charge.clone();

        Rc::new(move || {
            let s = PowerSnapshot::probe();
            let therm_mode = s.effective_thermal_mode();
            let saved_charge =
                BatteryChargeMode::from_config_str(&SolarConfig::load().power.charge_mode);
            let charge_mode = s
                .battery
                .as_ref()
                .and_then(|b| b.effective_charge_mode(Some(saved_charge)))
                .unwrap_or(saved_charge);

            if let Some(ref b) = s.battery {
                pct_l.set_text(&format!("{}%", b.capacity_pct));
                st_l.set_text(&translate_battery_status(&b.status, s.ac_online));

                for cls in [
                    "pm-health-excellent",
                    "pm-health-good",
                    "pm-health-fair",
                    "pm-health-poor",
                ] {
                    h_v.remove_css_class(cls);
                }
                let (h_txt, h_cls) = format_health_label(b.health_rating(), b.health_pct);
                let dots = b.health_rating().dots();
                let dot_bar = format!(
                    "{}{}  {}",
                    "●".repeat(dots as usize),
                    "○".repeat((4 - dots) as usize),
                    h_txt
                );
                h_v.add_css_class(h_cls);
                h_v.set_text(&dot_bar);

                if let Some(w) = b.power_watts {
                    if let Some(rph) = b.rate_pct_per_hour {
                        r_v.set_text(&format!(
                            "{:.1} W ({:.0}{})",
                            w,
                            rph,
                            t("%/sa", "%/hr")
                        ));
                    } else {
                        r_v.set_text(&format!("{:.1} W", w));
                    }
                } else {
                    r_v.set_text(t("AC dengede", "AC idle"));
                }

                if let Some(mins) = b.time_remaining_mins {
                    t_v.set_text(&format_duration_mins(mins));
                } else {
                    t_v.set_text(if b.status == "Full" {
                        t("Tam dolu", "Fully charged")
                    } else {
                        "—"
                    });
                }

                dm.set_text(if b.manufacturer.is_empty() { "—" } else { &b.manufacturer });
                dmo.set_text(if b.model_name.is_empty() { "—" } else { &b.model_name });
                ds.set_text(if b.serial_number.is_empty() { "—" } else { &b.serial_number });
                dt.set_text(if b.technology.is_empty() { "—" } else { &b.technology });
                dc.set_text(&match (b.full_wh, b.design_wh) {
                    (Some(f), Some(d)) => format!("{:.1} Wh / {:.1} Wh", f, d),
                    _ => "—".to_string(),
                });
                dv.set_text(&match b.voltage_v {
                    Some(v) => format!("{:.2} V", v),
                    None => "—".to_string(),
                });
            } else {
                pct_l.set_text("AC");
                st_l.set_text(t("Masaüstü / Pil yok", "Desktop / No battery"));
                h_v.set_text("—");
                r_v.set_text(t("Şebeke gücü", "AC Mains"));
                t_v.set_text("—");
            }

            let fan_txt = if s.fans.is_empty() {
                t("Fan sensörü yok", "No fan sensors").to_string()
            } else {
                s.fans
                    .iter()
                    .map(|f| format!("{}: {} RPM", f.label, f.rpm))
                    .collect::<Vec<_>>()
                    .join(" · ")
            };
            df.set_text(&fan_txt);

            let temp_txt = s
                .cpu_temp_c
                .map(|c| format!("{:.0}°C", c))
                .unwrap_or_else(|| "—".to_string());
            dte.set_text(&temp_txt);

            let badge_txt = if !s.fans.is_empty() {
                format!("{} · {}", fan_txt, temp_txt)
            } else {
                format!(
                    "{}: {}",
                    t("Sıcaklık", "Temp"),
                    temp_txt
                )
            };
            tb.set_text(&badge_txt);

            upd_therm(therm_mode);
            if !edit_custom.get() {
                upd_charge(charge_mode);
            }
            *sn.borrow_mut() = s;
            canvas.queue_draw();
        })
    };

    refresh_telemetry();
    {
        let root_w = root.downgrade();
        let ref_t = refresh_telemetry.clone();
        glib::timeout_add_local(Duration::from_secs(3), move || {
            if root_w.upgrade().is_none() {
                return glib::ControlFlow::Break;
            }
            ref_t();
            glib::ControlFlow::Continue
        });
    }

    root
}

/// Launches the standalone Blaze Power Manager application (`solar-shell power`).
pub fn launch_power_manager_window() {
    let app = Application::builder()
        .application_id("tr.com.blazeos.PowerManager")
        .flags(gtk4::gio::ApplicationFlags::NON_UNIQUE)
        .build();

    app.connect_activate(|app| {
        let win = ApplicationWindow::builder()
            .application(app)
            .title(t("Blaze Güç Yöneticisi", "Blaze Power Manager"))
            .default_width(880)
            .default_height(740)
            .build();
        win.add_css_class("blaze-power-window");

        let outer = GtkBox::new(Orientation::Vertical, 0);

        // Iconic Dell Power Manager / Optimizer blue header bar
        let topbar = GtkBox::new(Orientation::Horizontal, 10);
        topbar.add_css_class("pm-topbar");
        let ic = gtk4::Image::from_icon_name("battery-good-symbolic");
        ic.set_pixel_size(22);
        topbar.append(&ic);

        let snap_hdr = PowerSnapshot::probe();
        let model_hint = format!("{} {}", snap_hdr.vendor, snap_hdr.product_name)
            .trim()
            .to_string();
        let tb_col = GtkBox::new(Orientation::Vertical, 1);
        tb_col.set_hexpand(true);
        let tb_title = Label::new(Some(t("Blaze Güç Yöneticisi", "Blaze Power Manager")));
        tb_title.add_css_class("pm-topbar-title");
        tb_title.set_halign(Align::Start);
        tb_col.append(&tb_title);
        if !model_hint.is_empty() {
            let tb_sub = Label::new(Some(&model_hint));
            tb_sub.add_css_class("pm-topbar-sub");
            tb_sub.set_halign(Align::Start);
            tb_col.append(&tb_sub);
        }
        topbar.append(&tb_col);
        outer.append(&topbar);

        let scroll = ScrolledWindow::new();
        scroll.set_policy(PolicyType::Never, PolicyType::Automatic);
        scroll.set_vexpand(true);
        let content = build_power_manager_view(true);
        content.set_margin_top(16);
        content.set_margin_bottom(18);
        content.set_margin_start(20);
        content.set_margin_end(20);
        scroll.set_child(Some(&content));
        outer.append(&scroll);

        win.set_child(Some(&outer));
        win.present();
    });

    app.run_with_args::<&str>(&[]);
}
