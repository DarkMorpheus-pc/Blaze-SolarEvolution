// ==============================================================================
// SolarUI Settings v2 — System & Tools Pages
// 1. Performance (ColorOS 17 3-Col Radio Selector + OriginOS 6 Concentric Rings)
// 2. Power & Battery (ColorOS 17 Battery Hero Bar + 4-Col Thermal + Charge Guard)
// 3. System Health (ColorOS 17 Security Shield Medallion + Freeze Guard + Reports)
// 4. Omnibar & Blaze AI (Search Engine, Companion, Provider & Privacy Controls)
// 5. Circle to Search / Magic Pointer (Shake Trigger, Sensitivity & Live Shortcut)
// 6. Shortcuts Center (Presets, Category Filter Pills, Keycaps & Click-to-Edit)
// 7. About (ColorOS 16/17 Luminous Solar Hero + Storage Bar + 2x3 Hardware Bento)
// ==============================================================================

use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, ContentFit, DrawingArea, Entry, Grid, Image, Label, MediaFile,
    Orientation, Overflow, Overlay, Picture, Popover, PositionType, ScrolledWindow, Switch,
};
use solar_common::hardware::{HardwareTuningProfile, PerformanceTier};
use solar_common::i18n::ui_lang;
use solar_common::{
    t, BlazeAiProvider, CompanionShape, HardwareDetector, PerformanceProfile, SolarConfig,
};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;

use crate::living_flow::FluidCloudTone;
use crate::power_manager::{
    apply_battery_extender, apply_charge_mode, apply_thermal_mode, clamp_charge_thresholds,
    BatteryChargeMode, PowerSnapshot, ThermalMode,
};
use crate::settings_design::{
    format_gb_tabular, read_blaze_os_base_label, read_blaze_os_version, read_load_stats,
    read_memory_stats, read_root_storage_stats,
};
use crate::settings_v2::components::{
    hollow_radio_ring, pack_mode_tile_icon, row_kv, row_picker, row_segmented, row_slider,
    row_switch, row_text_input, run_async, section_label, squircle_badge, tonal_icon_badge,
    wrap_hover_glow, GroupedCard, RowIcon,
};
use crate::settings_v2::dot_matrix::{
    dot_matrix_hardware_schematic, dot_matrix_led_bar, dot_matrix_led_ring,
    dot_matrix_shield_emblem, dot_matrix_wordmark, ember_status_dot, neutral_status_dot,
    upper_for_display,
};
use crate::settings_v2::expressive_art::{
    expressive_about_hero, expressive_battery_bar, expressive_legend_dot,
    expressive_shield_emblem, expressive_storage_bar, expressive_telemetry_rings,
};
use crate::settings_v2::glass_art::{
    glass_accent_legend_dot, glass_legend_dot, solar_glass_about_hero, solar_glass_battery_bar,
    solar_glass_shield_emblem, solar_glass_storage_bar, solar_glass_telemetry_rings,
};
use crate::settings_v2::pages::{page_canvas, set_status_pill, status_pill, PageCtx};
use crate::shortcuts_center::{
    apply_preset, apply_shortcut, current_combo_for, find_conflict_for, normalize_combo_for_spec,
    pretty_combo, KeyboardPreset, ShortcutCategory, SHORTCUT_CATALOG,
};

fn read_cpu_model_name() -> String {
    std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|txt| {
            txt.lines().find_map(|l| {
                let rest = l.strip_prefix("model name")?;
                let val = rest.split_once(':')?.1.trim();
                if val.is_empty() {
                    None
                } else {
                    Some(val.to_string())
                }
            })
        })
        .unwrap_or_else(|| "—".to_string())
}

fn read_kernel_version() -> String {
    std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|s| s.trim().to_string())
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "—".to_string())
}

fn read_hostname() -> String {
    std::fs::read_to_string("/etc/hostname")
        .map(|s| s.trim().to_string())
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "blazeos".to_string())
}

// ==============================================================================
// 1. PERFORMANCE (`performance`)
// ==============================================================================

pub fn build_performance_page(ctx: &PageCtx) -> ScrolledWindow {
    let (scroll, col) = page_canvas(
        ctx,
        t("Performans", "Performance"),
        t(
            "Donanım profili, animasyon/bulanıklık dengesi ve canlı bellek-işlemci telemetrisi",
            "Hardware profile, animation & blur balance, and live CPU/memory telemetry",
        ),
    );

    let cfg = SolarConfig::load();
    let hw = HardwareDetector::detect();
    let load_stats = read_load_stats();
    let mem_stats = read_memory_stats();
    let sto_stats = read_root_storage_stats();

    let is_glass = ctx.is_solar_glass();
    let is_expressive = ctx.is_living_expressive();

    // ── Telemetry Hero Card (Kinetic Dot-Matrix / SolarGlass 3-Arc / LivingExpressive Scalloped HCT)
    let hero = GtkBox::new(Orientation::Horizontal, 20);
    hero.add_css_class("v2-dot-grid-card");

    let metrics_col = GtkBox::new(Orientation::Vertical, 10);
    metrics_col.set_hexpand(true);
    metrics_col.set_valign(Align::Center);

    let tele_lbl = Label::new(Some(if is_glass {
        t("OPTİK TELEMETRİ", "OPTICAL TELEMETRY")
    } else if is_expressive {
        t("TONAL TELEMETRİ", "TONAL TELEMETRY")
    } else {
        "SYSTEM TELEMETRY"
    }));
    tele_lbl.add_css_class("v2-micro-label");
    tele_lbl.set_halign(Align::Start);
    metrics_col.append(&tele_lbl);

    let load_ratio = load_stats.map(|(_, r)| r).unwrap_or(0.05);
    let ram_ratio = mem_stats
        .map(|(u, tot)| u as f64 / tot.max(1) as f64)
        .unwrap_or(0.18);
    let disk_ratio = sto_stats
        .map(|(u, tot)| u as f64 / tot.max(1) as f64)
        .unwrap_or(0.35);

    let add_legend = |box_c: &GtkBox, idx: usize, tag: &str, val: String| {
        let r = GtkBox::new(Orientation::Horizontal, 10);
        if is_glass {
            if idx == 0 {
                r.append(&glass_accent_legend_dot(ctx.accent_rgb.clone(), 8));
            } else {
                let color = if idx == 1 {
                    (0.56, 0.38, 0.98)
                } else {
                    (0.09, 0.76, 0.52)
                };
                r.append(&glass_legend_dot(color, 8));
            }
        } else if is_expressive {
            r.append(&expressive_legend_dot(
                idx as u8,
                ctx.accent_rgb.clone(),
                ctx.is_light.clone(),
                ctx.expressive_scheme.clone(),
                8,
            ));
        } else if idx == 0 {
            r.append(&ember_status_dot(
                Rc::new(Cell::new(true)),
                ctx.accent_rgb.clone(),
                7,
            ));
        } else {
            r.append(&neutral_status_dot(ctx.is_light.clone(), 7));
        }

        let l = Label::new(Some(tag));
        l.add_css_class("v2-micro-label");
        l.set_halign(Align::Start);
        l.set_width_chars(9);
        l.set_xalign(0.0);
        r.append(&l);

        let v = Label::new(Some(&val));
        v.add_css_class("v2-row-val");
        v.add_css_class("v2-mono");
        v.set_halign(Align::Start);
        r.append(&v);
        box_c.append(&r);
    };

    add_legend(
        &metrics_col,
        0,
        t("İŞLEMCİ", "CPU LOAD"),
        match load_stats {
            Some((l1, r)) => format!(
                "{:.2} ({:.0}% · {} {})",
                l1,
                r * 100.0,
                hw.cpu_cores,
                t("çekirdek", "cores")
            ),
            None => "—".to_string(),
        },
    );
    add_legend(
        &metrics_col,
        1,
        t("BELLEK", "MEMORY"),
        match mem_stats {
            Some((u, tot)) => format!("{} / {}", format_gb_tabular(u), format_gb_tabular(tot)),
            None => format!("{} GiB", (hw.total_ram_mb as f64 / 1024.0).round() as u64),
        },
    );
    add_legend(
        &metrics_col,
        2,
        t("DEPOLAMA", "STORAGE"),
        match sto_stats {
            Some((u, tot)) => format!("{} / {}", format_gb_tabular(u), format_gb_tabular(tot)),
            None => "—".to_string(),
        },
    );

    let tier_label = match hw.recommended_tier {
        PerformanceTier::Legacy => t("Hafif (Legacy)", "Legacy Light"),
        PerformanceTier::Balanced => t("Dengeli", "Balanced"),
        PerformanceTier::Ultra => t("Yüksek Performans (Ultra)", "High Performance (Ultra)"),
    };
    let gpu_chip = Label::new(Some(&format!(
        "GPU: {} · {}: {}",
        hw.gpu_vendor,
        t("Önerilen", "Recommended"),
        tier_label
    )));
    gpu_chip.add_css_class("v2-chip");
    gpu_chip.set_halign(Align::Start);
    gpu_chip.set_margin_top(4);
    metrics_col.append(&gpu_chip);

    hero.append(&metrics_col);
    if is_glass {
        hero.append(&solar_glass_telemetry_rings(
            load_ratio,
            ram_ratio,
            disk_ratio,
            ctx.accent_rgb.clone(),
            ctx.is_light.clone(),
            124,
        ));
    } else if is_expressive {
        hero.append(&expressive_telemetry_rings(
            load_ratio,
            ram_ratio,
            disk_ratio,
            ctx.accent_rgb.clone(),
            ctx.is_light.clone(),
            ctx.expressive_scheme.clone(),
            124,
        ));
    } else {
        hero.append(&dot_matrix_led_ring(
            load_ratio,
            ctx.is_light.clone(),
            ctx.accent_rgb.clone(),
            122,
        ));
    }
    col.append(&hero);

    // ── ColorOS 17 3-Column Performance Profile Selector (Hollow Radio Rings) ─
    col.append(&section_label(t("Performans profili", "Performance profile")));

    let mode_card = GtkBox::new(Orientation::Horizontal, 8);
    mode_card.add_css_class("v2-card-padded");
    mode_card.set_homogeneous(true);

    let profiles = [
        (
            PerformanceProfile::Legacy,
            "battery-low-symbolic",
            "#10b981",
            "#047857",
            t("Hafif (Legacy)", "Legacy Light"),
            t("Animasyon & bulanıklık kapalı", "No blur or animations"),
        ),
        (
            PerformanceProfile::Balanced,
            "preferences-system-symbolic",
            "#38bdf8",
            "#1d6cf6",
            t("Dengeli", "Balanced"),
            t("Günlük akıcılık + verimlilik", "Fluid & efficient daily"),
        ),
        (
            PerformanceProfile::Ultra,
            "utilities-system-monitor-symbolic",
            "#f97316",
            "#e11d48",
            t("Ultra", "Ultra"),
            t("Tam GPU efektleri & yüksek hız", "Full GPU effects & speed"),
        ),
    ];

    // Pre-build effect switches so Performance Profile radio buttons keep them live-synced!
    let fx_sync_guard = Rc::new(Cell::new(false));
    let tuning_profile = HardwareTuningProfile::load();

    let (blur_row, blur_sw) = row_switch(
        None,
        t("Pencere arka plan bulanıklığı", "Compositor backdrop blur"),
        None,
        cfg.performance.blur,
        {
            let g = fx_sync_guard.clone();
            move |on| {
                if g.get() {
                    return;
                }
                let _ = SolarConfig::update(|c| c.performance.blur = on);
                let mut tp = HardwareTuningProfile::load();
                tp.blur_enabled = on;
                let _ = tp.save();
                let c = SolarConfig::load();
                crate::appearance_sync::sync_system_appearance(&c);
            }
        },
    );
    let (anim_row, anim_sw) = row_switch(
        None,
        t("Pencere ve geçiş animasyonları", "Window & transition animations"),
        None,
        cfg.performance.animations,
        {
            let g = fx_sync_guard.clone();
            move |on| {
                if g.get() {
                    return;
                }
                let _ = SolarConfig::update(|c| c.performance.animations = on);
                let mut tp = HardwareTuningProfile::load();
                tp.animation_duration_ms = if on { 180 } else { 0 };
                let _ = tp.save();
            }
        },
    );
    let (shad_row, shad_sw) = row_switch(
        None,
        t("Derinlik gölgeleri", "Depth drop shadows"),
        None,
        cfg.performance.shadows,
        {
            let g = fx_sync_guard.clone();
            move |on| {
                if g.get() {
                    return;
                }
                let _ = SolarConfig::update(|c| c.performance.shadows = on);
                let mut tp = HardwareTuningProfile::load();
                tp.shadows_enabled = on;
                let _ = tp.save();
            }
        },
    );

    let rings: Rc<RefCell<Vec<(PerformanceProfile, Rc<Cell<bool>>, gtk4::glib::WeakRef<DrawingArea>)>>> =
        Rc::new(RefCell::new(Vec::new()));

    for (prof, ic_name, c1, c2, title, sub) in profiles {
        let btn = Button::new();
        btn.add_css_class("v2-mode-col");
        let v = GtkBox::new(Orientation::Vertical, 6);
        v.set_halign(Align::Center);
        v.append(&pack_mode_tile_icon(ic_name, c1, c2, 36));

        let tl = Label::new(Some(title));
        tl.add_css_class("v2-row-title");
        v.append(&tl);

        let sl = Label::new(Some(sub));
        sl.add_css_class("v2-row-sub");
        sl.set_justify(gtk4::Justification::Center);
        sl.set_wrap(true);
        v.append(&sl);

        let is_act = Rc::new(Cell::new(prof == cfg.performance.profile));
        let ring = hollow_radio_ring(is_act.clone(), ctx.accent_rgb.clone(), ctx.is_light.clone());
        ring.set_margin_top(4);
        v.append(&ring);
        btn.set_child(Some(&v));

        rings.borrow_mut().push((prof, is_act, ring.downgrade()));

        let rings_c = rings.clone();
        let on_prof = ctx.on_profile_changed.clone();
        let cloud = ctx.fluid_cloud.clone();
        let g = fx_sync_guard.clone();
        let bw = blur_sw.downgrade();
        let aw = anim_sw.downgrade();
        let sw = shad_sw.downgrade();
        btn.connect_clicked(move |_| {
            for (p, cell, daw) in rings_c.borrow().iter() {
                cell.set(*p == prof);
                if let Some(da) = daw.upgrade() {
                    da.queue_draw();
                }
            }
            let (want_blur, want_anim, want_shad, tier) = match prof {
                PerformanceProfile::Legacy => (false, false, false, PerformanceTier::Legacy),
                PerformanceProfile::Balanced => (true, true, true, PerformanceTier::Balanced),
                PerformanceProfile::Ultra => (true, true, true, PerformanceTier::Ultra),
            };
            let _ = SolarConfig::update(|c| {
                c.performance.profile = prof;
                c.performance.blur = want_blur;
                c.performance.animations = want_anim;
                c.performance.shadows = want_shad;
            });
            let prev_oom = HardwareTuningProfile::load().oom_shield_enabled;
            let mut next_tp = HardwareTuningProfile::for_tier(tier);
            next_tp.oom_shield_enabled = prev_oom;
            let _ = next_tp.save();

            g.set(true);
            if let Some(s) = bw.upgrade() {
                s.set_active(want_blur);
            }
            if let Some(s) = aw.upgrade() {
                s.set_active(want_anim);
            }
            if let Some(s) = sw.upgrade() {
                s.set_active(want_shad);
            }
            g.set(false);

            let refreshed = SolarConfig::load();
            crate::appearance_sync::sync_system_appearance(&refreshed);
            on_prof(prof);
            cloud.widget().set_visible(true);
            cloud.pulse(
                &format!("{} {}", title, t("profili etkin", "profile active")),
                FluidCloudTone::Success,
                false,
            );
        });
        mode_card.append(&btn);
    }
    col.append(&mode_card);

    // ── Compositor Visual Effects & OOM Shield Card ───────────────────────────
    col.append(&section_label(t("Görsel efektler ve bellek koruması", "Effects & memory shield")));
    let mut fx_card = GroupedCard::new();
    fx_card.add_row(&blur_row, false);
    fx_card.add_row(&anim_row, false);
    fx_card.add_row(&shad_row, false);

    let (oom_row, _) = row_switch(
        Some(RowIcon {
            icon_name: "security-high-symbolic",
            top_hex: "#22c55e",
            bottom_hex: "#15803d",
        }),
        t("Akıllı Bellek Kalkanı (OOM Shield)", "Smart Memory Shield (OOM)"),
        Some(t(
            "RAM dolduğunda sistem donmasını önlemek için systemd-oomd korumasını etkinleştirir",
            "Enables proactive memory protection to prevent hard freezes under RAM pressure",
        )),
        tuning_profile.oom_shield_enabled,
        {
            let cloud = ctx.fluid_cloud.clone();
            move |on| {
                let mut tp = HardwareTuningProfile::load();
                tp.oom_shield_enabled = on;
                let _ = tp.save();
                crate::settings_gui::apply_oom_shield_live(on);
                cloud.widget().set_visible(true);
                cloud.pulse(
                    if on {
                        t("Bellek kalkanı etkin", "Memory shield enabled")
                    } else {
                        t("Bellek kalkanı durduruldu", "Memory shield paused")
                    },
                    FluidCloudTone::Info,
                    false,
                );
            }
        },
    );
    fx_card.add_row(&oom_row, true);

    col.append(&fx_card.into_widget());
    scroll
}

// ==============================================================================
// 2. POWER & BATTERY (`power`)
// ==============================================================================

pub fn build_power_page(ctx: &PageCtx) -> ScrolledWindow {
    let (scroll, col) = page_canvas(
        ctx,
        t("Güç ve Pil", "Power & Battery"),
        t(
            "Pil sağlığı, termal soğutma profili ve pil ömrü uzatma şarj eşikleri",
            "Battery health, thermal cooling mode, and longevity charge thresholds",
        ),
    );

    let cfg = SolarConfig::load();
    let snap = PowerSnapshot::probe();
    let st_lbl = status_pill("");

    // ── Blaze Kinetic Dot-Matrix Battery / AC Telemetry Hero Card ─────────────
    let hero_card = GtkBox::new(Orientation::Vertical, 12);
    hero_card.add_css_class("v2-dot-grid-card");

    let pwr_micro = Label::new(Some(t("GÜÇ TELEMETRİSİ", "POWER TELEMETRY")));
    pwr_micro.add_css_class("v2-micro-label");
    pwr_micro.set_halign(Align::Start);
    hero_card.append(&pwr_micro);

    if let Some(ref bat) = snap.battery {
        let top = GtkBox::new(Orientation::Horizontal, 12);
        let pct_lbl = Label::new(Some(&format!("{}%", bat.capacity_pct)));
        pct_lbl.add_css_class("v2-hero-num");
        pct_lbl.set_valign(Align::Baseline);
        top.append(&pct_lbl);

        let info_str = match bat.time_remaining_mins {
            Some(mins) if mins > 0 => format!(
                "{} · ~{} {} {} {}",
                bat.status,
                mins / 60,
                t("sa", "h"),
                mins % 60,
                t("dk", "min")
            ),
            _ => bat.status.clone(),
        };
        let info_lbl = Label::new(Some(&info_str));
        info_lbl.add_css_class("v2-row-sub");
        info_lbl.set_valign(Align::Center);
        info_lbl.set_hexpand(true);
        info_lbl.set_halign(Align::Start);
        top.append(&info_lbl);

        if let Some(health) = bat.health_pct {
            let hchip = Label::new(Some(&format!(
                "{}: {:.0}%",
                t("Sağlık", "Health"),
                health
            )));
            hchip.add_css_class("v2-chip-ok");
            hchip.set_valign(Align::Center);
            top.append(&hchip);
        }
        hero_card.append(&top);

        let ratio = (bat.capacity_pct as f64 / 100.0).clamp(0.0, 1.0);
        let is_charging = bat.status.eq_ignore_ascii_case("charging");
        let is_low = bat.capacity_pct <= 20 && !is_charging;
        if ctx.is_solar_glass() {
            hero_card.append(&solar_glass_battery_bar(
                bat.capacity_pct as f64,
                is_charging,
                ctx.is_light.clone(),
            ));
        } else if ctx.is_living_expressive() {
            hero_card.append(&expressive_battery_bar(
                bat.capacity_pct as f64,
                is_charging,
                ctx.is_light.clone(),
                ctx.accent_rgb.clone(),
                ctx.expressive_scheme.clone(),
            ));
        } else {
            hero_card.append(&dot_matrix_led_bar(
                3,
                ratio,
                if is_low { 0.0 } else { 0.78 },
                ctx.is_light.clone(),
                ctx.accent_rgb.clone(),
            ));
        }

        let meta_row = GtkBox::new(Orientation::Horizontal, 10);
        if let Some(w) = bat.power_watts {
            let w_chip = Label::new(Some(&format!("{:.1} W", w)));
            w_chip.add_css_class("v2-chip");
            w_chip.add_css_class("v2-tabular");
            meta_row.append(&w_chip);
        }
        if let Some(temp) = snap.cpu_temp_c {
            let t_chip = Label::new(Some(&format!("CPU {:.0}°C", temp)));
            t_chip.add_css_class("v2-chip");
            t_chip.add_css_class("v2-tabular");
            meta_row.append(&t_chip);
        }
        if let Some(cyc) = bat.cycle_count {
            let c_chip = Label::new(Some(&format!("{} {}", cyc, t("döngü", "cycles"))));
            c_chip.add_css_class("v2-chip");
            c_chip.add_css_class("v2-tabular");
            meta_row.append(&c_chip);
        }
        hero_card.append(&meta_row);
    } else {
        let top = GtkBox::new(Orientation::Horizontal, 14);
        top.append(&pack_mode_tile_icon(
            "ac-adapter-symbolic",
            "#38bdf8",
            "#0284c7",
            42,
        ));
        let v = GtkBox::new(Orientation::Vertical, 2);
        v.set_hexpand(true);
        let tl = Label::new(Some(t("Masaüstü AC Güç Kaynağı", "Desktop AC Power")));
        tl.add_css_class("v2-row-title");
        tl.set_halign(Align::Start);
        v.append(&tl);
        let sub = format!(
            "{} · {}",
            if snap.product_name.is_empty() {
                "BlazeOS"
            } else {
                snap.product_name.as_str()
            },
            match snap.cpu_temp_c {
                Some(c) => format!("CPU {:.0}°C", c),
                None => t("Pil aygıtı yok", "No battery present").to_string(),
            }
        );
        let sl = Label::new(Some(&sub));
        sl.add_css_class("v2-row-sub");
        sl.set_halign(Align::Start);
        v.append(&sl);
        top.append(&v);
        hero_card.append(&top);
    }
    col.append(&hero_card);

    // ── ColorOS 17 4-Column Thermal Mode Selector (Hollow Circular Radio Rings)
    col.append(&section_label(t("Termal ve soğutma modu", "Thermal & cooling mode")));

    let active_tm = snap
        .active_platform_profile
        .as_deref()
        .map(ThermalMode::from_platform_profile)
        .unwrap_or_else(|| ThermalMode::from_config_str(&cfg.power.thermal_mode));

    let tm_card = GtkBox::new(Orientation::Horizontal, 6);
    tm_card.add_css_class("v2-card-padded");
    tm_card.set_homogeneous(true);

    let tm_modes = [
        (
            ThermalMode::Optimized,
            "preferences-system-symbolic",
            "#38bdf8",
            "#1d6cf6",
            t("Optimize", "Optimized"),
        ),
        (
            ThermalMode::Cool,
            "weather-snow-symbolic",
            "#06b6d4",
            "#0e7490",
            t("Serin", "Cool"),
        ),
        (
            ThermalMode::Quiet,
            "audio-volume-muted-symbolic",
            "#10b981",
            "#047857",
            t("Sessiz", "Quiet"),
        ),
        (
            ThermalMode::UltraPerformance,
            "weather-storm-symbolic",
            "#f97316",
            "#e11d48",
            t("Ultra", "Ultra"),
        ),
    ];

    let tm_rings: Rc<RefCell<Vec<(ThermalMode, Rc<Cell<bool>>, gtk4::glib::WeakRef<DrawingArea>)>>> =
        Rc::new(RefCell::new(Vec::new()));

    for (mode, ic, c1, c2, title) in tm_modes {
        let btn = Button::new();
        btn.add_css_class("v2-mode-col");
        let v = GtkBox::new(Orientation::Vertical, 6);
        v.set_halign(Align::Center);
        v.append(&pack_mode_tile_icon(ic, c1, c2, 34));

        let tl = Label::new(Some(title));
        tl.add_css_class("v2-row-title");
        v.append(&tl);

        let is_act = Rc::new(Cell::new(mode == active_tm));
        let ring = hollow_radio_ring(is_act.clone(), ctx.accent_rgb.clone(), ctx.is_light.clone());
        ring.set_margin_top(2);
        v.append(&ring);
        btn.set_child(Some(&v));

        tm_rings.borrow_mut().push((mode, is_act, ring.downgrade()));

        let rings_c = tm_rings.clone();
        let st_c = st_lbl.clone();
        let cloud = ctx.fluid_cloud.clone();
        btn.connect_clicked(move |_| {
            for (m, cell, daw) in rings_c.borrow().iter() {
                cell.set(*m == mode);
                if let Some(da) = daw.upgrade() {
                    da.queue_draw();
                }
            }
            let sync_os = SolarConfig::load().power.sync_os_power_profile;
            let _ = SolarConfig::update(|c| {
                c.power.thermal_mode = mode.as_config_str().to_string();
            });
            let st_done = st_c.clone();
            let cl_done = cloud.clone();
            run_async(
                move || apply_thermal_mode(mode, sync_os).map_err(|e| e.to_string()),
                move |res| match res {
                    Ok(msg) => {
                        set_status_pill(&st_done, &msg, "ok");
                        cl_done.widget().set_visible(true);
                        cl_done.pulse(
                            &format!("{} {}", title, t("modu uygulandı", "mode applied")),
                            FluidCloudTone::Success,
                            false,
                        );
                    }
                    Err(e) => set_status_pill(&st_done, &e, "warn"),
                },
            );
        });
        tm_card.append(&btn);
    }
    col.append(&tm_card);

    // ── Battery Charge Guard & Extender Grouped Card ──────────────────────────
    col.append(&section_label(t("Şarj koruması ve pil ömrü", "Charge guard & battery life")));
    let mut card = GroupedCard::new();

    let (sync_os_row, _) = row_switch(
        None,
        t("OS güç profiliyle eşitle", "Sync with OS power profile"),
        Some(t(
            "Termal mod değiştiğinde UPower / Tuned profilini de günceller",
            "Updates UPower / Tuned profile whenever thermal mode changes",
        )),
        cfg.power.sync_os_power_profile,
        |on| {
            let _ = SolarConfig::update(|c| c.power.sync_os_power_profile = on);
        },
    );
    card.add_row(&sync_os_row, false);

    let (ext_row, _) = row_switch(
        Some(RowIcon {
            icon_name: "battery-good-symbolic",
            top_hex: "#22c55e",
            bottom_hex: "#15803d",
        }),
        t("Pil Uzatıcı (Battery Extender)", "Battery Extender"),
        Some(t(
            "Acil durumlarda parlaklığı kısar ve CPU turbo hızını sınırlar",
            "Reduces screen brightness and caps CPU turbo boost to extend runtime",
        )),
        cfg.power.battery_extender_active,
        {
            let st_c = st_lbl.clone();
            let cloud = ctx.fluid_cloud.clone();
            move |on| {
                let c = SolarConfig::load();
                let trim_b = c.power.extender_trim_brightness;
                let cap_t = c.power.extender_cap_turbo;
                let _ = SolarConfig::update(|cfg_u| cfg_u.power.battery_extender_active = on);
                let st_done = st_c.clone();
                let cl_done = cloud.clone();
                run_async(
                    move || apply_battery_extender(on, trim_b, cap_t).map_err(|e| e.to_string()),
                    move |res| match res {
                        Ok(msg) => {
                            set_status_pill(&st_done, &msg, "ok");
                            cl_done.widget().set_visible(true);
                            cl_done.pulse(
                                if on {
                                    t("Pil Uzatıcı etkin", "Battery Extender active")
                                } else {
                                    t("Pil Uzatıcı kapatıldı", "Battery Extender disabled")
                                },
                                FluidCloudTone::Success,
                                false,
                            );
                        }
                        Err(e) => set_status_pill(&st_done, &e, "warn"),
                    },
                );
            }
        },
    );
    card.add_row(&ext_row, true);

    let charge_modes = [
        BatteryChargeMode::Adaptive,
        BatteryChargeMode::PrimarilyAc,
        BatteryChargeMode::Standard,
        BatteryChargeMode::ExpressCharge,
        BatteryChargeMode::Custom,
    ];
    let charge_labels = vec![
        t("Uyarlanabilir (Adaptive)", "Adaptive").to_string(),
        t("Çoğunlukla Prizde (%80)", "Primarily AC (80%)").to_string(),
        t("Standart (%100)", "Standard (100%)").to_string(),
        t("Hızlı Şarj (Express)", "Express Charge").to_string(),
        t("Özel Eşik", "Custom Threshold").to_string(),
    ];
    let cur_cm = BatteryChargeMode::from_config_str(&cfg.power.charge_mode);
    let cur_cm_idx = charge_modes.iter().position(|m| *m == cur_cm).unwrap_or(0);
    let bat_name = snap
        .battery
        .as_ref()
        .map(|b| b.name.clone())
        .unwrap_or_else(|| "BAT0".to_string());

    let (cm_btn, _, _) = row_picker(
        None,
        t("Şarj koruma profili", "Charge protection profile"),
        Some(t(
            "Lityum-iyon pil yıpranmasını azaltmak için üst şarj sınırını yönetir",
            "Controls charge ceiling to preserve lithium-ion battery longevity",
        )),
        charge_labels,
        cur_cm_idx,
        ctx.accent_rgb.clone(),
        ctx.is_light.clone(),
        {
            let bn = bat_name.clone();
            let st_c = st_lbl.clone();
            let cloud = ctx.fluid_cloud.clone();
            move |idx, _| {
                if let Some(&mode) = charge_modes.get(idx) {
                    let c = SolarConfig::load();
                    let (st_p, sp_p) =
                        clamp_charge_thresholds(c.power.custom_charge_start, c.power.custom_charge_stop);
                    let _ = SolarConfig::update(|cu| {
                        cu.power.charge_mode = mode.as_config_str().to_string();
                    });
                    let bat_n = bn.clone();
                    let st_done = st_c.clone();
                    let cl_done = cloud.clone();
                    run_async(
                        move || {
                            apply_charge_mode(&bat_n, mode, st_p, sp_p).map_err(|e| e.to_string())
                        },
                        move |res| match res {
                            Ok(msg) => {
                                set_status_pill(&st_done, &msg, "ok");
                                cl_done.widget().set_visible(true);
                                cl_done.pulse(
                                    t("Şarj profili uygulandı", "Charge profile applied"),
                                    FluidCloudTone::Success,
                                    false,
                                );
                            }
                            Err(e) => set_status_pill(&st_done, &e, "warn"),
                        },
                    );
                }
            }
        },
    );
    card.add_row(&cm_btn, false);

    let (stop_row, _, _) = row_slider(
        None,
        t("Özel durdurma eşiği", "Custom stop threshold"),
        Some(t(
            "Özel modda pilin şarjı durduracağı üst yüzde",
            "Upper charge ceiling in Custom mode",
        )),
        55.0,
        100.0,
        5.0,
        cfg.power.custom_charge_stop as f64,
        |v| format!("{}%", v.round() as u8),
        |v| {
            let stop = (v.round() as u8).clamp(55, 100);
            let _ = SolarConfig::update(|c| {
                let (s, e) = clamp_charge_thresholds(c.power.custom_charge_start, stop);
                c.power.custom_charge_start = s;
                c.power.custom_charge_stop = e;
            });
        },
    );
    card.add_row(&stop_row, false);

    let (apply_thr_row, _) = crate::settings_v2::components::row_action(
        None,
        t("Özel şarj eşiğini donanıma uygula", "Apply custom threshold to battery"),
        Some(t(
            "Seçili üst şarj sınırını Özel (Custom) modda pil denetleyicisine yazar",
            "Writes the selected upper charge ceiling to the battery controller in Custom mode",
        )),
        t("Eşiği uygula", "Apply limit"),
        false,
        {
            let bn = bat_name.clone();
            let st_c = st_lbl.clone();
            let cloud = ctx.fluid_cloud.clone();
            move |_| {
                let c = SolarConfig::load();
                let (st_p, sp_p) = clamp_charge_thresholds(
                    c.power.custom_charge_start,
                    c.power.custom_charge_stop,
                );
                let _ = SolarConfig::update(|cu| {
                    cu.power.charge_mode = BatteryChargeMode::Custom.as_config_str().to_string();
                });
                let bat_n = bn.clone();
                let st_done = st_c.clone();
                let cl_done = cloud.clone();
                run_async(
                    move || {
                        apply_charge_mode(&bat_n, BatteryChargeMode::Custom, st_p, sp_p)
                            .map_err(|e| e.to_string())
                    },
                    move |res| match res {
                        Ok(msg) => {
                            set_status_pill(&st_done, &msg, "ok");
                            cl_done.widget().set_visible(true);
                            cl_done.pulse(
                                t("Özel şarj eşiği uygulandı", "Custom charge limit applied"),
                                FluidCloudTone::Success,
                                false,
                            );
                        }
                        Err(e) => set_status_pill(&st_done, &e, "warn"),
                    },
                );
            }
        },
    );
    card.add_row(&apply_thr_row, false);

    let (alert_row, _, _) = row_slider(
        None,
        t("Düşük pil uyarı eşiği", "Low battery alert level"),
        None,
        10.0,
        35.0,
        5.0,
        cfg.power.low_battery_alert_pct as f64,
        |v| format!("{}%", v.round() as u8),
        |v| {
            let pct = (v.round() as u8).clamp(10, 35);
            let _ = SolarConfig::update(|c| c.power.low_battery_alert_pct = pct);
        },
    );
    card.add_row(&alert_row, false);

    col.append(&card.into_widget());
    col.append(&st_lbl);
    scroll
}

// ==============================================================================
// 3. SYSTEM HEALTH (`health`)
// ==============================================================================

pub fn build_health_page(ctx: &PageCtx) -> ScrolledWindow {
    let (scroll, col) = page_canvas(
        ctx,
        t("Sistem Sağlığı", "System Health"),
        t(
            "Canlı bileşen denetimi, Blaze Freeze Guard donma koruması ve teşhis raporları",
            "Live component diagnostics, Blaze Freeze Guard stall protection, and reports",
        ),
    );

    let comps = crate::settings_gui::probe_live_health_components();
    let total = comps.len();
    let healthy = comps
        .iter()
        .filter(|(_, _, s)| matches!(*s, "ok" | "status-dot-ok"))
        .count();

    // Pack-Native Security Shield Hero Card
    let hero = GtkBox::new(Orientation::Vertical, 6);
    hero.add_css_class("v2-dot-grid-card");
    hero.set_halign(Align::Fill);
    if ctx.is_solar_glass() {
        hero.append(&solar_glass_shield_emblem(
            healthy,
            total,
            ctx.is_light.clone(),
            ctx.accent_rgb.clone(),
        ));
    } else if ctx.is_living_expressive() {
        hero.append(&expressive_shield_emblem(
            total > 0 && healthy == total,
            ctx.is_light.clone(),
            ctx.accent_rgb.clone(),
            ctx.expressive_scheme.clone(),
        ));
    } else {
        hero.append(&dot_matrix_shield_emblem(
            healthy,
            total,
            ctx.is_light.clone(),
            ctx.accent_rgb.clone(),
        ));
    }

    let h_title = Label::new(Some(&if total > 0 && healthy == total {
        t("Tüm çekirdek servisler sağlıklı", "All core services are healthy").to_string()
    } else {
        format!(
            "{} / {} {}",
            healthy,
            total,
            t("bileşen çevrimiçi", "components healthy")
        )
    }));
    h_title.add_css_class("v2-row-title");
    h_title.set_halign(Align::Center);
    hero.append(&h_title);

    let h_sub = Label::new(Some(t(
        "Wayland, ses, ağ, portal ve güvenlik kalkanı canlı olarak doğrulandı",
        "Wayland, audio, network, portals, and protection daemons verified live",
    )));
    h_sub.add_css_class("v2-row-sub");
    h_sub.set_halign(Align::Center);
    hero.append(&h_sub);
    col.append(&hero);

    // Component Status Grouped Card
    col.append(&section_label(t("Bileşen durumu", "Component status")));
    let mut comp_card = GroupedCard::new();
    for (name, detail, sev) in comps {
        let row = GtkBox::new(Orientation::Horizontal, 12);
        row.add_css_class("v2-row");
        let tcol = GtkBox::new(Orientation::Vertical, 2);
        tcol.set_hexpand(true);
        let nl = Label::new(Some(name));
        nl.add_css_class("v2-row-title");
        nl.set_halign(Align::Start);
        tcol.append(&nl);
        let dl = Label::new(Some(&detail));
        dl.add_css_class("v2-row-sub");
        dl.set_halign(Align::Start);
        dl.set_wrap(true);
        dl.set_xalign(0.0);
        tcol.append(&dl);
        row.append(&tcol);

        let badge = Label::new(Some(match sev {
            "ok" | "status-dot-ok" => t("Sağlıklı", "Healthy"),
            "warn" | "status-dot-warn" => t("Uyarı", "Warning"),
            _ => t("Beklemede", "Standby"),
        }));
        badge.add_css_class(match sev {
            "ok" | "status-dot-ok" => "v2-chip-ok",
            "warn" | "status-dot-warn" => "v2-chip-warn",
            _ => "v2-chip",
        });
        badge.set_valign(Align::Center);
        row.append(&badge);
        comp_card.add_row(&row, false);
    }
    col.append(&comp_card.into_widget());

    // Blaze Freeze Guard Grouped Card
    col.append(&section_label("Blaze Freeze Guard"));
    let fg = SolarConfig::load().freeze_guard;
    let mut fg_card = GroupedCard::new();

    let (fg_master, _) = row_switch(
        Some(RowIcon {
            icon_name: "security-high-symbolic",
            top_hex: "#22c55e",
            bottom_hex: "#15803d",
        }),
        t("Otomatik kilitlenme kurtarıcı", "Automatic freeze recovery"),
        Some(t(
            "Oyun veya Niri dizgicisi kilitlendiğinde 2 aşamalı cerrahi kurtarma uygular",
            "Two-stage surgical recovery when games or Niri compositor stall",
        )),
        fg.enabled,
        |on| {
            let _ = SolarConfig::update(|c| c.freeze_guard.enabled = on);
            let act = if on { "start" } else { "stop" };
            let _ = Command::new("systemctl")
                .args(["--user", act, "blaze-freeze-guard.service"])
                .spawn();
        },
    );
    fg_card.add_row(&fg_master, true);

    let (s1_row, _) = row_switch(
        None,
        t("Aşama 1: Yanıt vermeyen oyunu kapat", "Stage 1: Terminate hung game"),
        Some(t(
            "Önce yalnızca donmuş Wine/Proton/Steam sürecini sonlandırır",
            "Terminates hung Wine/Proton/Steam process before touching compositor",
        )),
        fg.allow_game_kill,
        |on| {
            let _ = SolarConfig::update(|c| c.freeze_guard.allow_game_kill = on);
        },
    );
    fg_card.add_row(&s1_row, false);

    let (s2_row, _) = row_switch(
        None,
        t("Aşama 2: Niri dizgicisini oturum içi yenile", "Stage 2: In-session Niri revival"),
        Some(t(
            "Kilitlenme sürerse 10 dk'da en fazla 2 kez dizgiciyi kurtarır",
            "Safely revives Niri compositor in-session (storm-capped 2 / 10m)",
        )),
        fg.allow_compositor_restart,
        |on| {
            let _ = SolarConfig::update(|c| c.freeze_guard.allow_compositor_restart = on);
        },
    );
    fg_card.add_row(&s2_row, false);

    let cur_thr = match fg.effective_compositor_restart_secs() {
        0..=7 => 0,
        8..=10 => 1,
        11..=13 => 2,
        _ => 3,
    };
    let (thr_btn, _, _) = row_picker(
        None,
        t("Yeniden başlatma eşiği", "Compositor restart threshold"),
        None,
        vec![
            t("6 saniye (Agresif)", "6 seconds (Aggressive)").to_string(),
            t("9 saniye (Önerilen)", "9 seconds (Recommended)").to_string(),
            t("12 saniye (Dengeli)", "12 seconds (Balanced)").to_string(),
            t("15 saniye (Sabırlı)", "15 seconds (Patient)").to_string(),
        ],
        cur_thr,
        ctx.accent_rgb.clone(),
        ctx.is_light.clone(),
        |idx, _| {
            let (g, c_sec) = match idx {
                0 => (4, 6),
                1 => (5, 9),
                2 => (7, 12),
                _ => (9, 15),
            };
            let _ = SolarConfig::update(|c| {
                c.freeze_guard.game_kill_secs = g;
                c.freeze_guard.compositor_restart_secs = c_sec;
            });
        },
    );
    fg_card.add_row(&thr_btn, false);
    col.append(&fg_card.into_widget());

    // Recent Freeze Reports Card
    col.append(&section_label(t("Son kilitlenme raporları", "Recent freeze reports")));
    let mut rep_card = GroupedCard::new();
    let fg_paths = solar_common::freeze_guard::FreezeGuardPaths::from_env();
    let reports = solar_common::freeze_guard::list_recent_reports(&fg_paths, 5);
    if reports.is_empty() {
        let r = GtkBox::new(Orientation::Horizontal, 10);
        r.add_css_class("v2-row");
        let l = Label::new(Some(t(
            "Kayıtlı kilitlenme olayı yok — sistem kararlı.",
            "No freeze incidents recorded — system is stable.",
        )));
        l.add_css_class("v2-row-sub");
        r.append(&l);
        rep_card.add_row(&r, false);
    } else {
        for rep in reports {
            let (r, _) = row_kv(
                &format!("{} [{:?}]", rep.timestamp_utc, rep.stage),
                &format!(
                    "{} ({} MiB)",
                    rep.reason, rep.mem_available_mib
                ),
            );
            rep_card.add_row(&r, false);
        }
    }
    col.append(&rep_card.into_widget());

    // SolarUI Crash & OOM Watch + Day-0 Factory Snapshot & TPM2 Shield (5.16.0)
    col.append(&section_label(t(
        "Çökme, OOM ve Kurtarma Kalkanı",
        "Crash, OOM & Recovery Shield",
    )));
    let cw_cfg = SolarConfig::load().crash_watch;
    let mut cw_card = GroupedCard::new();

    let (cw_master, _) = row_switch(
        Some(RowIcon {
            icon_name: "dialog-warning-symbolic",
            top_hex: "#f59e0b",
            bottom_hex: "#b45309",
        }),
        t(
            "Proaktif çökme ve OOM gözcüsü",
            "Proactive crash & OOM guardian",
        ),
        Some(t(
            "Uygulama çökmelerini (coredump) ve bellek taşmalarını izleyip bildirim gönderir",
            "Watches coredumps and out-of-memory kills in real time and notifies desktop",
        )),
        cw_cfg.enabled,
        |on| {
            let _ = SolarConfig::update(|c| c.crash_watch.enabled = on);
            let act = if on { "start" } else { "stop" };
            let _ = Command::new("systemctl")
                .args(["--user", act, "solar-crash-watch.service"])
                .spawn();
        },
    );
    cw_card.add_row(&cw_master, true);

    let (cw_oom_row, _) = row_switch(
        None,
        t("Bellek taşması (OOM) uyarıları", "Out-of-memory (OOM) alerts"),
        None,
        cw_cfg.notify_oom,
        |on| {
            let _ = SolarConfig::update(|c| c.crash_watch.notify_oom = on);
        },
    );
    cw_card.add_row(&cw_oom_row, false);

    let cur_cad = if cw_cfg.update_cadence == "stable-weekly" {
        1
    } else {
        0
    };
    let (cad_row, _, _) = row_picker(
        None,
        t("Güncelleme stratejisi", "Update cadence policy"),
        Some(t(
            "Anlık görüntülü akıcı kanal veya güvenlik-öncelikli haftalık kararlı kanal",
            "Snapshot-guarded rolling channel or security-first weekly stable channel",
        )),
        vec![
            t("Anlık Görüntülü Akıcı (Varsayılan)", "Guarded Rolling (Default)").to_string(),
            t("Haftalık Kararlı Kalkan", "Weekly Stable Shield").to_string(),
        ],
        cur_cad,
        ctx.accent_rgb.clone(),
        ctx.is_light.clone(),
        |idx, _| {
            let val = if idx == 1 {
                "stable-weekly"
            } else {
                "guarded-rolling"
            };
            let _ = SolarConfig::update(|c| c.crash_watch.update_cadence = val.to_string());
        },
    );
    cw_card.add_row(&cad_row, false);

    let factory_present = std::path::Path::new("/var/lib/blaze/snapshot/factory.json").is_file()
        || std::path::Path::new("/.blaze-snapshots/factory").is_dir();
    let (fac_row, _) = row_kv(
        t("Gün-0 fabrika anlık görüntüsü", "Day-0 factory snapshot"),
        if factory_present {
            t(
                "Hazır (@factory — Çekirdek Sabitli & Korumalı)",
                "Ready (@factory — Kernel-Pinned & Protected)",
            )
        } else {
            t("İlk Btrfs açılışında oluşturulur", "Created on first Btrfs boot")
        },
    );
    cw_card.add_row(&fac_row, false);

    let tpm_present = std::path::Path::new("/dev/tpmrm0").exists()
        || std::path::Path::new("/dev/tpm0").exists();
    let (tpm_row, _) = row_kv(
        "Blaze TPM Shield (TPM 2.0)",
        if tpm_present {
            t("TPM 2.0 mevcut (blaze-tpm-shield hazır)", "TPM 2.0 detected (blaze-tpm-shield ready)")
        } else {
            t("Donanımda etkin TPM 2.0 yok (opsiyonel)", "No active TPM 2.0 device (optional)")
        },
    );
    cw_card.add_row(&tpm_row, false);
    col.append(&cw_card.into_widget());

    // Recent Crash & OOM Events Card
    let crash_events = crate::crash_watch::load_recent_crash_events(5);
    if !crash_events.is_empty() {
        col.append(&section_label(t(
            "Son çökme ve OOM olayları",
            "Recent crash & OOM incidents",
        )));
        let mut cr_card = GroupedCard::new();
        for ev in crash_events {
            let (r, _) = row_kv(
                &format!("{} [{}]", ev.timestamp_utc, ev.kind.to_uppercase()),
                &format!("{} (PID {} · {})", ev.process_name, ev.pid, ev.signal_or_reason),
            );
            cr_card.add_row(&r, false);
        }
        col.append(&cr_card.into_widget());
    }

    scroll
}

// ==============================================================================
// 4. OMNIBAR & BLAZE AI (`omnibar`)
// ==============================================================================

pub fn build_omnibar_page(ctx: &PageCtx) -> ScrolledWindow {
    let (scroll, col) = page_canvas(
        ctx,
        "Omnibar & Blaze AI",
        t(
            "Hızlı başlatıcı, web araması, Blaze AI Motion asistan sağlayıcısı ve sesli etkileşim",
            "Quick launcher, web search, Blaze AI Motion provider, and voice controls",
        ),
    );

    let cfg = SolarConfig::load();
    let om = cfg.omnibar.clone();

    col.append(&section_label(t("Omnibar başlatıcı", "Omnibar launcher")));
    let mut base_card = GroupedCard::new();

    let (en_row, _) = row_switch(
        Some(RowIcon {
            icon_name: "system-search-symbolic",
            top_hex: "#38bdf8",
            bottom_hex: "#2563eb",
        }),
        t("Solar Omnibar etkin", "Enable Solar Omnibar"),
        Some(t(
            "Uygulama, dosya, hesaplama ve yapay zeka komutlarını tek çubukta birleştirir",
            "Unifies apps, files, calculations, and AI commands in one bar",
        )),
        om.enabled,
        |on| {
            let _ = SolarConfig::update(|c| c.omnibar.enabled = on);
        },
    );
    base_card.add_row(&en_row, true);

    let (ovr_row, _) = row_switch(
        None,
        t("Kabuk başlatıcısının yerine kullan", "Override shell default launcher"),
        None,
        om.override_shell_launcher,
        |on| {
            let _ = SolarConfig::update(|c| c.omnibar.override_shell_launcher = on);
        },
    );
    base_card.add_row(&ovr_row, false);

    let (web_row, _) = row_switch(
        None,
        t("Web araması önerileri", "Web search integration"),
        None,
        om.enable_web_search,
        |on| {
            let _ = SolarConfig::update(|c| c.omnibar.enable_web_search = on);
        },
    );
    base_card.add_row(&web_row, false);

    let engines = ["duckduckgo", "google", "brave", "startpage"];
    let eng_labels = vec![
        "DuckDuckGo".to_string(),
        "Google".to_string(),
        "Brave Search".to_string(),
        "Startpage".to_string(),
    ];
    let cur_eng = engines
        .iter()
        .position(|e| e.eq_ignore_ascii_case(&om.search_engine))
        .unwrap_or(0);
    let (eng_btn, _, _) = row_picker(
        None,
        t("Varsayılan arama motoru", "Default search engine"),
        None,
        eng_labels,
        cur_eng,
        ctx.accent_rgb.clone(),
        ctx.is_light.clone(),
        move |idx, _| {
            if let Some(&e) = engines.get(idx) {
                let _ = SolarConfig::update(|c| c.omnibar.search_engine = e.to_string());
            }
        },
    );
    base_card.add_row(&eng_btn, false);
    col.append(&base_card.into_widget());

    // Blaze AI Motion Card
    col.append(&section_label("Blaze AI Motion"));
    let mut ai_card = GroupedCard::new();

    let prov_labels: Vec<String> = BlazeAiProvider::ALL
        .iter()
        .map(|p| p.display_name().to_string())
        .collect();
    let cur_prov = BlazeAiProvider::ALL
        .iter()
        .position(|p| *p == om.ai_provider)
        .unwrap_or(0);
    let (prov_btn, _, _) = row_picker(
        Some(RowIcon {
            icon_name: "starred-symbolic",
            top_hex: "#a855f7",
            bottom_hex: "#6d28d9",
        }),
        t("Yapay zeka sağlayıcısı", "AI provider"),
        None,
        prov_labels,
        cur_prov,
        ctx.accent_rgb.clone(),
        ctx.is_light.clone(),
        {
            let cloud = ctx.fluid_cloud.clone();
            move |idx, name| {
                if let Some(&p) = BlazeAiProvider::ALL.get(idx) {
                    let _ = SolarConfig::update(|c| c.omnibar.ai_provider = p);
                    cloud.widget().set_visible(true);
                    cloud.pulse(
                        &format!("{} {}", name, t("seçildi", "selected")),
                        FluidCloudTone::Success,
                        false,
                    );
                }
            }
        },
    );
    ai_card.add_row(&prov_btn, true);

    let (model_row, _) = row_text_input(
        t("Aktif model kimliği", "Active model ID"),
        Some(t(
            "Kullanılacak dil modeli adı",
            "Language model identifier to use",
        )),
        &om.ai_model,
        "gemini-2.5-flash",
        t("Kaydet", "Save"),
        {
            let cloud = ctx.fluid_cloud.clone();
            move |val| {
                let cleaned = val.trim().to_string();
                if !cleaned.is_empty() {
                    let _ = SolarConfig::update(|c| c.omnibar.ai_model = cleaned);
                    cloud.widget().set_visible(true);
                    cloud.pulse(
                        t("Model kimliği kaydedildi", "Model ID saved"),
                        FluidCloudTone::Success,
                        false,
                    );
                }
            }
        },
    );
    ai_card.add_row(&model_row, false);

    let shapes: Vec<String> = CompanionShape::ALL
        .iter()
        .map(|s| s.label_tr().to_string())
        .collect();
    let cur_shape = CompanionShape::ALL
        .iter()
        .position(|s| *s == om.companion_shape)
        .unwrap_or(1);
    let (shape_btn, _, _) = row_picker(
        None,
        t("Yoldaş avatar formu", "Companion avatar shape"),
        None,
        shapes,
        cur_shape,
        ctx.accent_rgb.clone(),
        ctx.is_light.clone(),
        |idx, _| {
            if let Some(&sh) = CompanionShape::ALL.get(idx) {
                let _ = SolarConfig::update(|c| c.omnibar.companion_shape = sh);
            }
        },
    );
    ai_card.add_row(&shape_btn, false);

    let (mem_row, _) = row_switch(
        None,
        t("Yerel sohbet ve bellek", "Local chat & memory"),
        Some(t(
            "Konuşma bağlamını yalnızca bu cihazda saklar",
            "Stores conversation context locally on this device",
        )),
        om.ai_local_memory_enabled,
        |on| {
            let _ = SolarConfig::update(|c| c.omnibar.ai_local_memory_enabled = on);
        },
    );
    ai_card.add_row(&mem_row, false);

    let (glow_row, _) = row_switch(
        None,
        t("Canlı kenar aurora animasyonu", "Live edge aurora glow"),
        None,
        om.ai_edge_glow_animation,
        |on| {
            let _ = SolarConfig::update(|c| c.omnibar.ai_edge_glow_animation = on);
        },
    );
    ai_card.add_row(&glow_row, false);

    let (voice_row, _) = row_switch(
        None,
        t("Sesli komut ve yanıt", "Voice input & speech"),
        None,
        om.ai_voice_enabled,
        |on| {
            let _ = SolarConfig::update(|c| c.omnibar.ai_voice_enabled = on);
        },
    );
    ai_card.add_row(&voice_row, false);

    col.append(&ai_card.into_widget());

    // Blaze Kinetic Privacy & KVKK Card
    col.append(&section_label(t("Gizlilik & KVKK", "Privacy & KVKK")));
    let priv_card = GtkBox::new(Orientation::Vertical, 12);
    priv_card.add_css_class("v2-card");
    priv_card.set_margin_bottom(4);
    let priv_inner = GtkBox::new(Orientation::Vertical, 10);
    priv_inner.set_margin_top(14);
    priv_inner.set_margin_bottom(14);
    priv_inner.set_margin_start(16);
    priv_inner.set_margin_end(16);

    let p_hdr = GtkBox::new(Orientation::Horizontal, 10);
    p_hdr.set_valign(Align::Center);
    let p_title = Label::new(Some(t(
        "Blaze AI Gizlilik ve KVKK Onayı",
        "Blaze AI Privacy & KVKK Consent",
    )));
    p_title.add_css_class("v2-row-title");
    p_title.set_hexpand(true);
    p_title.set_halign(Align::Start);
    let (p_badge_btn, p_badge_lbl) = crate::ai_privacy::build_route_badge_button(&om);
    p_hdr.append(&p_title);
    p_hdr.append(&p_badge_btn);
    priv_inner.append(&p_hdr);

    let p_status = Label::new(Some(&crate::ai_privacy::format_consent_status_line(&om)));
    p_status.add_css_class("v2-row-sub");
    p_status.set_halign(Align::Start);
    p_status.set_xalign(0.0);
    p_status.set_wrap(true);
    priv_inner.append(&p_status);

    let p_btns = GtkBox::new(Orientation::Horizontal, 8);
    let btn_manage_kvkk = Button::with_label(t(
        "KVKK Aydınlatmasını Gör / Yönet",
        "View / Manage KVKK Notice",
    ));
    btn_manage_kvkk.add_css_class("v2-pill-primary");
    let btn_revoke_kvkk = Button::with_label(t("Onayı Geri Çek", "Revoke Consent"));
    btn_revoke_kvkk.add_css_class("v2-pill-danger");
    let btn_wipe_kvkk = Button::with_label(t("Yerel Verileri Sil", "Erase Local Data"));
    btn_wipe_kvkk.add_css_class("v2-pill-btn");
    p_btns.append(&btn_manage_kvkk);
    p_btns.append(&btn_revoke_kvkk);
    p_btns.append(&btn_wipe_kvkk);
    priv_inner.append(&p_btns);
    priv_card.append(&priv_inner);
    col.append(&priv_card);

    let sync_v2_priv: Rc<dyn Fn()> = {
        let pb = p_badge_btn.clone();
        let pl = p_badge_lbl.clone();
        let ps = p_status.clone();
        let br = btn_revoke_kvkk.clone();
        Rc::new(move || {
            let latest = SolarConfig::load().omnibar;
            crate::ai_privacy::update_route_badge(&pb, &pl, &latest);
            ps.set_text(&crate::ai_privacy::format_consent_status_line(&latest));
            br.set_sensitive(latest.has_valid_ai_consent());
        })
    };
    sync_v2_priv();

    {
        let sp = sync_v2_priv.clone();
        let open_kvkk = Rc::new(move |parent: Option<gtk4::Window>| {
            let c = SolarConfig::load().omnibar;
            let mode = if !c.has_valid_ai_consent() {
                crate::ai_privacy::ConsentGateMode::FullCard
            } else {
                crate::ai_privacy::ConsentGateMode::ReadOnlyViewer
            };
            crate::ai_privacy::open_ai_privacy_notice_modal(parent.as_ref(), mode, Some(sp.clone()));
        });
        let o1 = open_kvkk.clone();
        btn_manage_kvkk.connect_clicked(move |b| {
            let parent = b.root().and_then(|r| r.downcast::<gtk4::Window>().ok());
            o1(parent);
        });
        p_badge_btn.connect_clicked(move |b| {
            let parent = b.root().and_then(|r| r.downcast::<gtk4::Window>().ok());
            open_kvkk(parent);
        });
    }
    {
        let sp = sync_v2_priv.clone();
        let cloud = ctx.fluid_cloud.clone();
        btn_revoke_kvkk.connect_clicked(move |_| {
            if crate::ai_privacy::revoke_ai_privacy_consent().is_ok() {
                sp();
                cloud.widget().set_visible(true);
                cloud.pulse(
                    t("Blaze AI gizlilik onayı geri çekildi", "Blaze AI consent revoked"),
                    FluidCloudTone::Warning,
                    false,
                );
            }
        });
    }
    {
        let sp = sync_v2_priv.clone();
        let cloud = ctx.fluid_cloud.clone();
        btn_wipe_kvkk.connect_clicked(move |_| {
            match crate::ai_privacy::purge_all_local_ai_data(None, false) {
                Ok(_) => {
                    sp();
                    cloud.widget().set_visible(true);
                    cloud.pulse(
                        t("Yerel AI verileri temizlendi", "Local AI data cleared"),
                        FluidCloudTone::Success,
                        false,
                    );
                }
                Err(err) => {
                    cloud.widget().set_visible(true);
                    cloud.pulse(&err, FluidCloudTone::Danger, false);
                }
            }
        });
    }

    scroll
}

// ==============================================================================
// 5. CIRCLE TO SEARCH / MAGIC POINTER (`magic_pointer`)
// ==============================================================================

pub const CIRCLE_TUTORIAL_VIDEO_PATH: &str =
    "/usr/share/solarui/tutorials/circle-to-search-shake.webm";
pub const CIRCLE_TUTORIAL_POSTER_PATH: &str =
    "/usr/share/solarui/tutorials/circle-to-search-shake.jpg";

/// Resolves the installed (or workspace dev fallback) Circle to Search shake tutorial asset.
pub fn resolve_circle_tutorial_paths() -> (Option<PathBuf>, Option<PathBuf>) {
    let find_first = |candidates: &[PathBuf]| -> Option<PathBuf> {
        candidates.iter().find(|p| p.is_file()).cloned()
    };
    let mut video_cands = vec![PathBuf::from(CIRCLE_TUTORIAL_VIDEO_PATH)];
    let mut poster_cands = vec![PathBuf::from(CIRCLE_TUTORIAL_POSTER_PATH)];
    if let Ok(exe) = std::env::current_exe() {
        for anc in exe.ancestors().take(5) {
            let base = anc.join("blazeos_custom_apps/usr/share/solarui/tutorials");
            video_cands.push(base.join("circle-to-search-shake.webm"));
            poster_cands.push(base.join("circle-to-search-shake.jpg"));
        }
    }
    (find_first(&video_cands), find_first(&poster_cands))
}

/// Builds the native GTK4 looping shake-to-open tutorial video widget placed right beside the
/// Circle to Search enable toggle. Auto-pauses when off-screen (0% idle CPU) and falls back
/// gracefully to the bundled poster frame if GStreamer decoding is unavailable.
pub fn build_circle_to_search_tutorial_widget(width: i32, height: i32) -> GtkBox {
    let outer = GtkBox::new(Orientation::Vertical, 6);
    outer.set_halign(Align::Center);
    outer.set_valign(Align::Center);

    let frame = Overlay::new();
    frame.add_css_class("v2-tutorial-frame");
    frame.set_overflow(Overflow::Hidden);
    frame.set_size_request(width, height);
    frame.set_hexpand(false);
    frame.set_vexpand(false);

    let (video_path, poster_path) = resolve_circle_tutorial_paths();
    let reduced_motion = crate::settings_design::is_legacy_animations_disabled();

    let mut media_opt: Option<MediaFile> = None;
    let pic = if let Some(ref vp) = video_path {
        let mf = MediaFile::for_filename(vp);
        mf.set_muted(true);
        mf.set_loop(true);
        // Under reduced_motion (Legacy/Live ISO), show the crisp poster frame immediately instead
        // of an unprepared 0x0 MediaFile black box; clicking Play swaps cleanly to the video stream.
        let p = if reduced_motion {
            if let Some(ref pp) = poster_path {
                Picture::for_filename(pp)
            } else {
                Picture::for_paintable(&mf)
            }
        } else {
            Picture::for_paintable(&mf)
        };
        p.set_content_fit(ContentFit::Cover);
        p.set_can_shrink(true);
        p.set_size_request(width, height);
        media_opt = Some(mf);
        p
    } else if let Some(ref pp) = poster_path {
        let p = Picture::for_filename(pp);
        p.set_content_fit(ContentFit::Cover);
        p.set_can_shrink(true);
        p.set_size_request(width, height);
        p
    } else {
        let p = Picture::new();
        p.set_size_request(width, height);
        p
    };
    frame.set_child(Some(&pic));

    // Top-left Blaze Kinetic telemetry badge
    let badge = Label::new(Some(t("DEMO · FARE SALLA", "DEMO · SHAKE MOUSE")));
    badge.add_css_class("v2-tutorial-badge");
    badge.set_halign(Align::Start);
    badge.set_valign(Align::Start);
    badge.set_margin_top(8);
    badge.set_margin_start(8);
    frame.add_overlay(&badge);

    // Bottom-right Play / Pause tactile control button
    if let Some(mf) = media_opt {
        let playing = Rc::new(Cell::new(!reduced_motion));
        let bound_to_video = Rc::new(Cell::new(!reduced_motion));
        let ctrl_btn = Button::new();
        ctrl_btn.add_css_class("v2-tutorial-ctrl-btn");
        ctrl_btn.set_halign(Align::End);
        ctrl_btn.set_valign(Align::End);
        ctrl_btn.set_margin_bottom(8);
        ctrl_btn.set_margin_end(8);
        let ctrl_icon = Image::from_icon_name(if reduced_motion {
            "media-playback-start-symbolic"
        } else {
            "media-playback-pause-symbolic"
        });
        ctrl_icon.set_pixel_size(13);
        ctrl_btn.set_child(Some(&ctrl_icon));
        ctrl_btn.set_tooltip_text(Some(t("Eğitim videosunu oynat / duraklat", "Play / pause tutorial video")));

        // On codec/GStreamer error (async OR synchronous during MediaFile::for_filename),
        // swap to poster JPEG and hide the playback control cleanly.
        {
            let p_weak = pic.downgrade();
            let btn_weak = ctrl_btn.downgrade();
            let pl_err = playing.clone();
            let pp_opt = poster_path.clone();
            mf.connect_error_notify(move |m| {
                if m.error().is_some() {
                    pl_err.set(false);
                    if let (Some(pic_live), Some(ref pp)) = (p_weak.upgrade(), &pp_opt) {
                        pic_live.set_filename(Some(pp));
                    }
                    if let Some(btn_live) = btn_weak.upgrade() {
                        btn_live.set_visible(false);
                    }
                }
            });
            if mf.error().is_some() {
                playing.set(false);
                if let Some(ref pp) = poster_path {
                    pic.set_filename(Some(pp));
                }
                ctrl_btn.set_visible(false);
            }
        }

        {
            let mf_c = mf.clone();
            let p_weak = pic.downgrade();
            let pl = playing.clone();
            let bv = bound_to_video.clone();
            let ic = ctrl_icon.clone();
            ctrl_btn.connect_clicked(move |_| {
                let next = !pl.get();
                pl.set(next);
                if next {
                    if !bv.get() {
                        if let Some(pic_live) = p_weak.upgrade() {
                            pic_live.set_paintable(Some(&mf_c));
                            bv.set(true);
                        }
                    }
                    mf_c.play();
                    ic.set_icon_name(Some("media-playback-pause-symbolic"));
                } else {
                    mf_c.pause();
                    ic.set_icon_name(Some("media-playback-start-symbolic"));
                }
            });
        }
        frame.add_overlay(&ctrl_btn);

        // Auto-play on map and auto-pause on unmap for 0% background CPU on other settings pages
        {
            let mf_m = mf.clone();
            let pl_m = playing.clone();
            frame.connect_map(move |_| {
                if pl_m.get() && mf_m.error().is_none() {
                    mf_m.play();
                }
            });
        }
        {
            let mf_u = mf.clone();
            frame.connect_unmap(move |_| {
                mf_u.pause();
            });
        }
    }

    outer.append(&frame);

    let cap = Label::new(Some(t(
        "İmleci sağa-sola salla → Daire çizip sor",
        "Shake cursor left-right → Circle to ask",
    )));
    cap.add_css_class("v2-tutorial-caption");
    cap.set_halign(Align::Center);
    outer.append(&cap);
    outer
}

pub fn build_magic_pointer_page(ctx: &PageCtx) -> ScrolledWindow {
    let (scroll, col) = page_canvas(
        ctx,
        "Circle to Search",
        t(
            "Ekranın herhangi bir bölgesini daire içine alarak görsel arama, çeviri ve yapay zeka analizi",
            "Circle any area on screen for instant visual search, translation, and AI analysis",
        ),
    );

    let cfg = SolarConfig::load();
    let mp = cfg.magic_pointer.clone();
    let st_lbl = status_pill("");

    // Hero Split Card: Enable toggle on the left + live shake tutorial video right beside it
    let hero_card = GtkBox::new(Orientation::Vertical, 0);
    hero_card.add_css_class("v2-card");
    let hero_split = GtkBox::new(Orientation::Horizontal, 18);
    hero_split.set_margin_top(16);
    hero_split.set_margin_bottom(16);
    hero_split.set_margin_start(18);
    hero_split.set_margin_end(18);
    hero_split.set_valign(Align::Center);

    let left_col = GtkBox::new(Orientation::Vertical, 10);
    left_col.set_hexpand(true);
    left_col.set_valign(Align::Center);

    let hero_hdr = GtkBox::new(Orientation::Horizontal, 10);
    hero_hdr.set_valign(Align::Center);
    hero_hdr.append(&pack_mode_tile_icon(
        "find-location-symbolic",
        "#e02626",
        "#b91c1c",
        38,
    ));
    let hdr_txt = GtkBox::new(Orientation::Vertical, 2);
    hdr_txt.set_hexpand(true);
    let h_title = Label::new(Some("Circle to Search"));
    h_title.add_css_class("v2-row-title");
    h_title.set_halign(Align::Start);
    let mp_status_chip = Label::new(Some(if mp.enabled {
        t("ETKİN · SALLAMA HAZIR", "ACTIVE · SHAKE READY")
    } else {
        t("KAPALI · İSTEĞE BAĞLI", "OFF · OPT-IN")
    }));
    mp_status_chip.add_css_class(if mp.enabled { "v2-chip-ok" } else { "v2-chip" });
    mp_status_chip.set_halign(Align::Start);
    hdr_txt.append(&h_title);
    hdr_txt.append(&mp_status_chip);
    hero_hdr.append(&hdr_txt);
    left_col.append(&hero_hdr);

    let hero_desc = Label::new(Some(t(
        "İlk kurulumda yanlışlıkla açılmaması için stok olarak kapalı gelir. Buradan etkinleştirdiğinizde imleci hızlıca sağa-sola sallayarak veya kısayolla ekranı daire içine alabilirsiniz.",
        "Disabled by default so new users never trigger it accidentally. Enable it here, then quickly shake your cursor left-right or use the shortcut to circle anything on screen.",
    )));
    hero_desc.add_css_class("v2-row-sub");
    hero_desc.set_halign(Align::Start);
    hero_desc.set_xalign(0.0);
    hero_desc.set_wrap(true);
    hero_desc.set_max_width_chars(44);
    left_col.append(&hero_desc);

    // Master Enable Toggle box right beside the tutorial video
    let toggle_box = GtkBox::new(Orientation::Horizontal, 12);
    toggle_box.add_css_class("v2-mp-toggle-box");
    toggle_box.set_valign(Align::Center);
    let t_lbl = Label::new(Some(t("Circle to Search etkin", "Enable Circle to Search")));
    t_lbl.add_css_class("v2-row-title");
    t_lbl.set_hexpand(true);
    t_lbl.set_halign(Align::Start);
    let sw_master = Switch::new();
    sw_master.add_css_class("v2-switch");
    sw_master.add_css_class("v2-switch-ember");
    sw_master.set_valign(Align::Center);
    sw_master.set_active(mp.enabled);
    {
        let chip = mp_status_chip.clone();
        let cloud = ctx.fluid_cloud.clone();
        sw_master.connect_active_notify(move |s| {
            let on = s.is_active();
            let _ = SolarConfig::update(|c| c.magic_pointer.enabled = on);
            crate::magic_pointer_evdev::sync_magic_pointer_daemon_state();
            chip.remove_css_class("v2-chip-ok");
            chip.remove_css_class("v2-chip");
            if on {
                chip.set_text(t("ETKİN · SALLAMA HAZIR", "ACTIVE · SHAKE READY"));
                chip.add_css_class("v2-chip-ok");
            } else {
                chip.set_text(t("KAPALI · İSTEĞE BAĞLI", "OFF · OPT-IN"));
                chip.add_css_class("v2-chip");
            }
            cloud.widget().set_visible(true);
            cloud.pulse(
                if on {
                    t("Circle to Search etkinleştirildi", "Circle to Search enabled")
                } else {
                    t("Circle to Search kapatıldı", "Circle to Search disabled")
                },
                FluidCloudTone::Success,
                false,
            );
        });
    }
    toggle_box.append(&t_lbl);
    toggle_box.append(&sw_master);
    left_col.append(&toggle_box);

    let act_row = GtkBox::new(Orientation::Horizontal, 8);
    let try_btn = Button::with_label(t("Şimdi Dene", "Try Now"));
    try_btn.add_css_class("v2-pill-btn");
    try_btn.connect_clicked(|_| {
        let _ = Command::new("solar-shell")
            .args(["magic-pointer", "--force"])
            .spawn();
    });
    act_row.append(&try_btn);
    left_col.append(&act_row);

    hero_split.append(&left_col);
    hero_split.append(&build_circle_to_search_tutorial_widget(296, 185));
    hero_card.append(&hero_split);
    col.append(&hero_card);

    col.append(&section_label(t("Tetikleme ve oyun güvenliği", "Triggers & gaming safety")));
    let mut card = GroupedCard::new();

    let (shk_row, _) = row_switch(
        None,
        t("Fare sallama ile tetikle", "Shake mouse to trigger"),
        Some(t(
            "Hızlı yatay sallama hareketiyle imleç etrafında seçim katmanını açar",
            "Quick horizontal mouse shake opens selection overlay around cursor",
        )),
        mp.shake_trigger_enabled,
        |on| {
            let _ = SolarConfig::update(|c| c.magic_pointer.shake_trigger_enabled = on);
            crate::magic_pointer_evdev::sync_magic_pointer_daemon_state();
        },
    );
    card.add_row(&shk_row, true);

    let (sens_row, _, _) = row_slider(
        None,
        t("Sallama hassasiyeti", "Shake sensitivity"),
        Some(t(
            "1 (rahat) ile 5 (yüksek duyarlılık) arası",
            "Ranges from 1 (relaxed) to 5 (high sensitivity)",
        )),
        1.0,
        5.0,
        1.0,
        mp.shake_sensitivity.clamp(1, 5) as f64,
        |v| format!("{} / 5", v.round() as u8),
        |v| {
            let s = (v.round() as u8).clamp(1, 5);
            let _ = SolarConfig::update(|c| c.magic_pointer.shake_sensitivity = s);
        },
    );
    card.add_row(&sens_row, false);

    let (fs_row, _) = row_switch(
        None,
        t("Tam ekran oyunlarda otomatik duraklat", "Pause in fullscreen games"),
        None,
        mp.ignore_fullscreen,
        |on| {
            let _ = SolarConfig::update(|c| c.magic_pointer.ignore_fullscreen = on);
        },
    );
    card.add_row(&fs_row, false);

    let (gw_row, _) = row_switch(
        None,
        t("Pencereli oyunlarda da sallamayı durdur", "Also pause in windowed games"),
        None,
        mp.pause_in_game_windows,
        |on| {
            let _ = SolarConfig::update(|c| c.magic_pointer.pause_in_game_windows = on);
        },
    );
    card.add_row(&gw_row, false);

    let (gn_row, _) = row_switch(
        None,
        t("Oyuna girişte durum bildirimi göster", "Show status notice on game launch"),
        None,
        mp.notify_on_game_launch,
        |on| {
            let _ = SolarConfig::update(|c| c.magic_pointer.notify_on_game_launch = on);
            crate::magic_pointer_evdev::sync_magic_pointer_daemon_state();
        },
    );
    card.add_row(&gn_row, false);

    let (sc_row, _) = row_text_input(
        t("Klavye kısayolu", "Keyboard shortcut"),
        Some(&crate::magic_pointer_shortcut::display_shortcut_label(
            &mp.shortcut,
            !ui_lang().is_en(),
        )),
        &mp.shortcut,
        "Mod+Shift+M",
        t("Uygula", "Apply"),
        {
            let st = st_lbl.clone();
            let cloud = ctx.fluid_cloud.clone();
            move |raw| match crate::magic_pointer_shortcut::apply_magic_pointer_shortcut(&raw) {
                Ok(out) => {
                    set_status_pill(
                        &st,
                        &format!("{}: {}", t("Kısayol kaydedildi", "Shortcut saved"), out.canonical),
                        "ok",
                    );
                    cloud.widget().set_visible(true);
                    cloud.pulse(
                        t("Circle to Search kısayolu güncellendi", "Shortcut updated"),
                        FluidCloudTone::Success,
                        false,
                    );
                }
                Err((tr_msg, en_msg)) => {
                    set_status_pill(
                        &st,
                        if ui_lang().is_en() { &en_msg } else { &tr_msg },
                        "danger",
                    );
                }
            }
        },
    );
    card.add_row(&sc_row, false);

    col.append(&card.into_widget());
    col.append(&st_lbl);
    scroll
}

// ==============================================================================
// 6. SHORTCUTS CENTER (`shortcuts`)
// ==============================================================================

pub fn build_shortcuts_page(ctx: &PageCtx) -> ScrolledWindow {
    let (scroll, col) = page_canvas(
        ctx,
        t("Kısayollar", "Shortcuts"),
        t(
            "Niri pencere yönetimi, kabuk komutları ve Blaze Motion klip kısayollarını özelleştirin",
            "Customize Niri window management, shell bindings, and Blaze Motion clip hotkeys",
        ),
    );

    let is_tr = !ui_lang().is_en();
    let st_lbl = status_pill("");

    // Preset Card + Category-filtered Shortcut List
    let list_holder = GtkBox::new(Orientation::Vertical, 12);
    let active_cat: Rc<Cell<Option<ShortcutCategory>>> = Rc::new(Cell::new(None));

    let populate_shortcuts: Rc<dyn Fn(Option<ShortcutCategory>)> = {
        let holder_w = list_holder.downgrade();
        let st_c = st_lbl.clone();
        let cloud = ctx.fluid_cloud.clone();

        Rc::new(move |filter_cat| {
            let Some(holder) = holder_w.upgrade() else {
                return;
            };
            while let Some(ch) = holder.first_child() {
                holder.remove(&ch);
            }

            let mut card = GroupedCard::new();
            for spec in SHORTCUT_CATALOG.iter().filter(|s| {
                filter_cat.is_none() || filter_cat == Some(s.category)
            }) {
                let combo = current_combo_for(spec);
                let pretty = pretty_combo(&combo, is_tr);

                let btn = Button::new();
                btn.add_css_class("v2-row-btn");
                let row = GtkBox::new(Orientation::Horizontal, 12);

                let tcol = GtkBox::new(Orientation::Vertical, 1);
                tcol.set_hexpand(true);
                let tl = Label::new(Some(if is_tr { spec.title_tr } else { spec.title_en }));
                tl.add_css_class("v2-row-title");
                tl.set_halign(Align::Start);
                tcol.append(&tl);

                let sl = Label::new(Some(spec.category.label(is_tr)));
                sl.add_css_class("v2-row-sub");
                sl.set_halign(Align::Start);
                tcol.append(&sl);
                row.append(&tcol);

                let keys_box = GtkBox::new(Orientation::Horizontal, 4);
                keys_box.set_valign(Align::Center);
                let cap_lbl = Label::new(Some(&pretty));
                cap_lbl.add_css_class("v2-keycap");
                keys_box.append(&cap_lbl);
                row.append(&keys_box);
                btn.set_child(Some(&row));

                // Click opens frosted edit popover with normalized live conflict validation
                let pop = Popover::new();
                pop.add_css_class("v2-popover");
                pop.set_has_arrow(false);
                pop.set_position(PositionType::Bottom);
                pop.set_parent(&btn);

                let pv = GtkBox::new(Orientation::Vertical, 8);
                pv.set_margin_top(6);
                pv.set_margin_bottom(6);
                pv.set_margin_start(6);
                pv.set_margin_end(6);
                pv.set_size_request(280, -1);

                let hint = Label::new(Some(t(
                    "Yeni kombinasyon (ör. Mod+Shift+Q):",
                    "New combo (e.g. Mod+Shift+Q):",
                )));
                hint.add_css_class("v2-row-sub");
                hint.set_halign(Align::Start);
                pv.append(&hint);

                let entry = Entry::new();
                entry.add_css_class("v2-input");
                entry.set_text(&combo);
                pv.append(&entry);

                let conflict_lbl = Label::new(Some(""));
                conflict_lbl.add_css_class("v2-row-sub");
                conflict_lbl.set_halign(Align::Start);
                conflict_lbl.set_visible(false);
                pv.append(&conflict_lbl);

                {
                    let cl = conflict_lbl.clone();
                    entry.connect_changed(move |e| {
                        let txt = e.text().to_string();
                        if let Ok(canonical) = normalize_combo_for_spec(spec, &txt) {
                            if let Some(conf) = find_conflict_for(spec, &canonical) {
                                cl.set_text(&format!("{}: {}", t("Çakışma", "Conflict"), conf));
                                cl.set_visible(true);
                                return;
                            }
                        }
                        cl.set_visible(false);
                    });
                }

                let save_btn = Button::with_label(t("Kısayolu uygula", "Apply shortcut"));
                save_btn.add_css_class("v2-pill-primary");
                {
                    let ent = entry.clone();
                    let cap_u = cap_lbl.clone();
                    let pop_w = pop.downgrade();
                    let st_u = st_c.clone();
                    let cl_u = cloud.clone();
                    save_btn.connect_clicked(move |_| {
                        match apply_shortcut(spec, ent.text().as_str()) {
                            Ok(norm) => {
                                cap_u.set_text(&pretty_combo(&norm, is_tr));
                                if let Some(p) = pop_w.upgrade() {
                                    p.popdown();
                                }
                                set_status_pill(
                                    &st_u,
                                    &format!("{}: {}", t("Kaydedildi", "Saved"), norm),
                                    "ok",
                                );
                                cl_u.widget().set_visible(true);
                                cl_u.pulse(
                                    t("Kısayol güncellendi", "Shortcut updated"),
                                    FluidCloudTone::Success,
                                    false,
                                );
                            }
                            Err((tr_m, en_m)) => {
                                set_status_pill(&st_u, if is_tr { &tr_m } else { &en_m }, "danger");
                            }
                        }
                    });
                }
                pv.append(&save_btn);
                pop.set_child(Some(&pv));

                {
                    let pop_w = pop.downgrade();
                    btn.connect_clicked(move |_| {
                        if let Some(p) = pop_w.upgrade() {
                            p.popup();
                        }
                    });
                }
                {
                    let pop_w = pop.downgrade();
                    btn.connect_destroy(move |_| {
                        if let Some(p) = pop_w.upgrade() {
                            p.unparent();
                        }
                    });
                }

                card.add_row(&btn, false);
            }
            holder.append(&card.into_widget());
        })
    };

    // Preset Card (Standard vs Compact 65%) — refreshes all visible keycaps immediately!
    let mut preset_card = GroupedCard::new();
    let (preset_row, _) = row_segmented(
        Some(RowIcon {
            icon_name: "input-keyboard-symbolic",
            top_hex: "#8b5cf6",
            bottom_hex: "#5b21b6",
        }),
        t("Klavye düzeni önayarı", "Keyboard layout preset"),
        Some(t(
            "65% / TKL kompakt klavyeler için F-tuşsuz alternatif atamalar uygular",
            "Applies F-row-free bindings optimized for 65% / compact keyboards",
        )),
        &[
            t("Standart (Tam)", "Standard"),
            t("Kompakt (%65)", "Compact 65%"),
        ],
        0,
        {
            let st = st_lbl.clone();
            let cloud = ctx.fluid_cloud.clone();
            let ac = active_cat.clone();
            let pop_fn = populate_shortcuts.clone();
            move |idx| {
                let p = if idx == 1 {
                    KeyboardPreset::Compact65
                } else {
                    KeyboardPreset::Standard
                };
                match apply_preset(p) {
                    Ok(()) => {
                        pop_fn(ac.get());
                        set_status_pill(
                            &st,
                            t("Kısayol önayarı Niri'ye uygulandı", "Shortcut preset applied to Niri"),
                            "ok",
                        );
                        cloud.widget().set_visible(true);
                        cloud.pulse(
                            t("Klavye önayarı uygulandı", "Keyboard preset applied"),
                            FluidCloudTone::Success,
                            false,
                        );
                    }
                    Err((tr_m, en_m)) => {
                        set_status_pill(&st, if is_tr { &tr_m } else { &en_m }, "danger");
                    }
                }
            }
        },
    );
    preset_card.add_row(&preset_row, true);
    col.append(&preset_card.into_widget());

    // Category filter pills (using WeakRef<Button> to prevent Rc cycles)
    let cats = [
        (None, t("Tümü", "All")),
        (Some(ShortcutCategory::Window), ShortcutCategory::Window.label(is_tr)),
        (Some(ShortcutCategory::Shell), ShortcutCategory::Shell.label(is_tr)),
        (Some(ShortcutCategory::Apps), ShortcutCategory::Apps.label(is_tr)),
        (Some(ShortcutCategory::BlazeMotion), ShortcutCategory::BlazeMotion.label(is_tr)),
    ];

    let cat_bar = GtkBox::new(Orientation::Horizontal, 6);
    let cat_btns: Rc<RefCell<Vec<gtk4::glib::WeakRef<Button>>>> =
        Rc::new(RefCell::new(Vec::new()));
    let mut strong_cat_btns: Vec<(usize, Option<ShortcutCategory>, Button)> = Vec::new();
    for (idx, (cat_opt, label)) in cats.iter().copied().enumerate() {
        let b = Button::with_label(label);
        b.add_css_class(if idx == 0 {
            "v2-pill-accent"
        } else {
            "v2-pill-btn"
        });
        cat_btns.borrow_mut().push(b.downgrade());
        strong_cat_btns.push((idx, cat_opt, b.clone()));
        cat_bar.append(&b);
    }
    for (idx, cat_opt, b) in strong_cat_btns {
        let all_b = cat_btns.clone();
        let ac = active_cat.clone();
        let pop_fn = populate_shortcuts.clone();
        b.connect_clicked(move |_| {
            ac.set(cat_opt);
            for (i, other_w) in all_b.borrow().iter().enumerate() {
                if let Some(other) = other_w.upgrade() {
                    if i == idx {
                        other.remove_css_class("v2-pill-btn");
                        other.add_css_class("v2-pill-accent");
                    } else {
                        other.remove_css_class("v2-pill-accent");
                        other.add_css_class("v2-pill-btn");
                    }
                }
            }
            pop_fn(cat_opt);
        });
    }

    col.append(&cat_bar);
    populate_shortcuts(None);
    col.append(&list_holder);
    col.append(&st_lbl);
    scroll
}

// ==============================================================================
// 7. ABOUT (`about`)
// ==============================================================================

pub fn build_about_page(ctx: &PageCtx) -> ScrolledWindow {
    let is_glass = ctx.is_solar_glass();
    let is_expressive = ctx.is_living_expressive();
    let (scroll, col) = page_canvas(
        ctx,
        t("Hakkında", "About"),
        if is_glass {
            t(
                "Blaze SolarEvolution işletim sistemi sürümü, optik depolama ve donanım özeti",
                "Blaze SolarEvolution OS version, optical storage bar, and hardware overview",
            )
        } else if is_expressive {
            t(
                "Blaze SolarEvolution işletim sistemi sürümü, dinamik HCT depolama ve donanım özeti",
                "Blaze SolarEvolution OS version, dynamic HCT storage, and hardware overview",
            )
        } else {
            t(
                "Blaze SolarEvolution işletim sistemi sürümü, nokta-matris depolama ve donanım özeti",
                "Blaze SolarEvolution OS version, dot-matrix storage bar, and hardware overview",
            )
        },
    );

    let os_ver = read_blaze_os_version();
    let base_lbl = read_blaze_os_base_label();
    let hw = HardwareDetector::detect();
    let cpu_name = read_cpu_model_name();
    let kernel_ver = read_kernel_version();
    let hostname = read_hostname();
    let mem = read_memory_stats();
    let sto = read_root_storage_stats();

    let clean_base = if base_lbl.to_ascii_lowercase().contains("blaze")
        || base_lbl.trim().is_empty()
    {
        "Fedora 45".to_string()
    } else {
        base_lbl.clone()
    };

    let (sto_text, sto_ratio) = match sto {
        Some((u, tot)) => (
            format!("{} / {}", format_gb_tabular(u), format_gb_tabular(tot)),
            u as f64 / tot.max(1) as f64,
        ),
        None => ("—".to_string(), 0.0),
    };

    if is_glass {
        // 1. Solar Glass Flagship ColorOS 17 + Apple Liquid Glass Solar Horizon Hero
        let hero = solar_glass_about_hero(
            os_ver.clone(),
            clean_base.clone(),
            ctx.is_light.clone(),
            ctx.accent_rgb.clone(),
        );
        col.append(&hero);

        // 2. Device Name + Multi-Segment Refractive Liquid Glass Storage Card
        let mut dev_card = GroupedCard::new();
        let (host_row, _) = row_kv(t("Cihaz adı", "Device name"), &hostname);
        dev_card.add_row(&host_row, false);

        let sto_row = GtkBox::new(Orientation::Vertical, 10);
        sto_row.add_css_class("v2-row");
        let sto_top = GtkBox::new(Orientation::Horizontal, 12);
        let sl = Label::new(Some(t("Depolama", "Storage")));
        sl.add_css_class("v2-row-title");
        sl.set_hexpand(true);
        sl.set_halign(Align::Start);
        sl.set_valign(Align::Center);
        sto_top.append(&sl);

        let sv = Label::new(Some(&sto_text));
        sv.add_css_class("v2-row-val");
        sv.add_css_class("v2-tabular");
        sto_top.append(&sv);
        sto_row.append(&sto_top);

        sto_row.append(&solar_glass_storage_bar(
            sto_ratio,
            ctx.accent_rgb.clone(),
            ctx.is_light.clone(),
        ));

        let sto_legend = GtkBox::new(Orientation::Horizontal, 16);
        {
            let item = GtkBox::new(Orientation::Horizontal, 6);
            item.append(&glass_accent_legend_dot(ctx.accent_rgb.clone(), 7));
            let tl = Label::new(Some(t("Sistem", "System")));
            tl.add_css_class("v2-row-sub");
            item.append(&tl);
            sto_legend.append(&item);
        }
        for (rgb, lbl) in [
            ((0.55, 0.36, 0.96), t("Uygulamalar", "Apps")),
            ((0.98, 0.62, 0.16), t("Medya", "Media")),
            ((0.14, 0.78, 0.54), t("Önbellek", "Cache")),
        ] {
            let item = GtkBox::new(Orientation::Horizontal, 6);
            item.append(&glass_legend_dot(rgb, 7));
            let tl = Label::new(Some(lbl));
            tl.add_css_class("v2-row-sub");
            item.append(&tl);
            sto_legend.append(&item);
        }
        sto_row.append(&sto_legend);
        dev_card.add_row(&sto_row, false);
        col.append(&dev_card.into_widget());
    } else if is_expressive {
        // 1. Living Expressive Flagship Material 3 Expressive Organic HCT Hero
        let hero = expressive_about_hero(
            os_ver.clone(),
            clean_base.clone(),
            ctx.is_light.clone(),
            ctx.accent_rgb.clone(),
            ctx.expressive_scheme.clone(),
        );
        col.append(&hero);

        // 2. Segmented Tonal Device Name + Chunky Pill HCT Storage Card
        let mut dev_card = GroupedCard::new();
        let (host_row, _) = row_kv(t("Cihaz adı", "Device name"), &hostname);
        dev_card.add_row(&host_row, false);

        let sto_row = GtkBox::new(Orientation::Vertical, 10);
        sto_row.add_css_class("v2-row");
        let sto_top = GtkBox::new(Orientation::Horizontal, 12);
        let sl = Label::new(Some(t("Depolama", "Storage")));
        sl.add_css_class("v2-row-title");
        sl.set_hexpand(true);
        sl.set_halign(Align::Start);
        sl.set_valign(Align::Center);
        sto_top.append(&sl);

        let sv = Label::new(Some(&sto_text));
        sv.add_css_class("v2-row-val");
        sv.add_css_class("v2-tabular");
        sto_top.append(&sv);
        sto_row.append(&sto_top);

        sto_row.append(&expressive_storage_bar(
            sto_ratio,
            ctx.accent_rgb.clone(),
            ctx.is_light.clone(),
            ctx.expressive_scheme.clone(),
        ));

        let sto_legend = GtkBox::new(Orientation::Horizontal, 16);
        for (role_idx, lbl) in [
            (0u8, t("Sistem", "System")),
            (1u8, t("Uygulamalar", "Apps")),
            (2u8, t("Medya", "Media")),
            (3u8, t("Önbellek", "Cache")),
        ] {
            let item = GtkBox::new(Orientation::Horizontal, 6);
            item.append(&expressive_legend_dot(
                role_idx,
                ctx.accent_rgb.clone(),
                ctx.is_light.clone(),
                ctx.expressive_scheme.clone(),
                7,
            ));
            let tl = Label::new(Some(lbl));
            tl.add_css_class("v2-row-sub");
            item.append(&tl);
            sto_legend.append(&item);
        }
        sto_row.append(&sto_legend);
        dev_card.add_row(&sto_row, false);
        col.append(&dev_card.into_widget());
    } else {
        // 1. Asymmetrical Nothing OS 5.0 Hardware Showcase (`nos5_bb_about.jpg` spirit)
        let showcase = GtkBox::new(Orientation::Horizontal, 12);
        showcase.set_hexpand(true);

        let left_col = GtkBox::new(Orientation::Vertical, 12);
        left_col.set_hexpand(true);

        let brand_card = GtkBox::new(Orientation::Vertical, 8);
        brand_card.add_css_class("v2-card-padded");
        brand_card.set_hexpand(true);

        let wm_stack = GtkBox::new(Orientation::Vertical, 6);
        wm_stack.append(&dot_matrix_wordmark(
            "BLAZE",
            3.1,
            ctx.is_light.clone(),
            ctx.accent_rgb.clone(),
            false,
        ));
        wm_stack.append(&dot_matrix_wordmark(
            "SOLAREVOLUTION",
            2.35,
            ctx.is_light.clone(),
            ctx.accent_rgb.clone(),
            true,
        ));
        brand_card.append(&wm_stack);

        let ver_line = Label::new(Some(&format!(
            "{} · {} · Niri Wayland",
            os_ver, clean_base
        )));
        ver_line.add_css_class("v2-row-sub");
        ver_line.add_css_class("v2-mono");
        ver_line.set_halign(Align::Start);
        ver_line.set_margin_top(2);
        brand_card.append(&ver_line);

        let status_row = GtkBox::new(Orientation::Horizontal, 8);
        status_row.set_margin_top(4);

        let live_pill = GtkBox::new(Orientation::Horizontal, 6);
        live_pill.add_css_class("v2-status-live-pill");
        live_pill.append(&ember_status_dot(
            Rc::new(Cell::new(true)),
            ctx.accent_rgb.clone(),
            7,
        ));
        let live_lbl = Label::new(Some(t("SİSTEM GÜNCEL", "SYSTEM UP TO DATE")));
        live_lbl.add_css_class("v2-micro-label");
        live_pill.append(&live_lbl);
        status_row.append(&live_pill);

        let pack_chip = Label::new(Some("BLAZE KINETIC · PART 1"));
        pack_chip.add_css_class("v2-chip");
        status_row.append(&pack_chip);

        brand_card.append(&status_row);
        left_col.append(&brand_card);

        let device_card = GtkBox::new(Orientation::Vertical, 4);
        device_card.add_css_class("v2-card-padded");
        device_card.set_hexpand(true);
        device_card.set_vexpand(true);
        device_card.set_valign(Align::Fill);

        let dev_tag = Label::new(Some(t("CİHAZ & YIĞIN", "DEVICE & STACK")));
        dev_tag.add_css_class("v2-micro-label");
        dev_tag.set_halign(Align::Start);
        device_card.append(&dev_tag);

        let host_lbl = Label::new(Some(&hostname));
        host_lbl.add_css_class("v2-row-title");
        host_lbl.add_css_class("v2-mono");
        host_lbl.set_halign(Align::Start);
        host_lbl.set_selectable(true);
        host_lbl.set_margin_top(2);
        device_card.append(&host_lbl);

        let stack_sub = Label::new(Some(&format!(
            "{} · Niri Wayland · Quickshell · GTK4",
            clean_base
        )));
        stack_sub.add_css_class("v2-row-sub");
        stack_sub.set_halign(Align::Start);
        stack_sub.set_xalign(0.0);
        stack_sub.set_wrap(true);
        device_card.append(&stack_sub);
        left_col.append(&device_card);

        showcase.append(&left_col);

        let plate_card = GtkBox::new(Orientation::Vertical, 0);
        plate_card.add_css_class("v2-dot-grid-card");
        plate_card.set_size_request(252, -1);
        plate_card.set_hexpand(false);
        plate_card.set_vexpand(true);
        plate_card.set_valign(Align::Fill);
        plate_card.append(&dot_matrix_hardware_schematic(
            os_ver.clone(),
            ctx.is_light.clone(),
            ctx.accent_rgb.clone(),
        ));
        showcase.append(&plate_card);
        col.append(&showcase);

        // 2. Clean Borderless 3-Row Dot-Matrix LED Storage Card
        let sto_card = GtkBox::new(Orientation::Vertical, 10);
        sto_card.add_css_class("v2-card-padded");

        let sto_top = GtkBox::new(Orientation::Horizontal, 12);
        let sl = Label::new(Some(&upper_for_display(t("Depolama", "Storage"))));
        sl.add_css_class("v2-micro-label");
        sl.set_hexpand(true);
        sl.set_halign(Align::Start);
        sl.set_valign(Align::Center);
        sto_top.append(&sl);

        let sv = Label::new(Some(&sto_text));
        sv.add_css_class("v2-row-val");
        sv.add_css_class("v2-mono");
        sto_top.append(&sv);
        sto_card.append(&sto_top);

        sto_card.append(&dot_matrix_led_bar(
            3,
            sto_ratio,
            0.58,
            ctx.is_light.clone(),
            ctx.accent_rgb.clone(),
        ));

        let sto_legend = GtkBox::new(Orientation::Horizontal, 16);
        for (is_ember, lbl) in [
            (false, t("Sistem", "System")),
            (true, t("Uygulamalar & Veri", "Apps & Data")),
        ] {
            let item = GtkBox::new(Orientation::Horizontal, 6);
            if is_ember {
                item.append(&ember_status_dot(
                    Rc::new(Cell::new(true)),
                    ctx.accent_rgb.clone(),
                    6,
                ));
            } else {
                item.append(&neutral_status_dot(ctx.is_light.clone(), 6));
            }
            let tl = Label::new(Some(lbl));
            tl.add_css_class("v2-row-sub");
            item.append(&tl);
            sto_legend.append(&item);
        }
        sto_card.append(&sto_legend);
        col.append(&sto_card);
    }

    // 3. 2x3 Hardware Spec Bento Grid (Pack-Native Icons + Crisp Spec Values)
    col.append(&section_label(t(
        "Donanım ve yazılım bileşenleri",
        "Hardware & platform specs",
    )));

    let bento = Grid::new();
    bento.set_row_spacing(12);
    bento.set_column_spacing(12);
    bento.set_column_homogeneous(true);

    let ram_val = match mem {
        Some((u, tot)) => format!(
            "{} ({}: {})",
            format_gb_tabular(tot),
            t("Kullanılan", "Used"),
            format_gb_tabular(u)
        ),
        None => format!("{} GiB", (hw.total_ram_mb as f64 / 1024.0).round() as u64),
    };
    let gpu_val = if !hw.gpu_vendor.trim().is_empty() {
        hw.gpu_vendor.clone()
    } else {
        hw.gpu_devices
            .first()
            .cloned()
            .unwrap_or_else(|| "—".to_string())
    };

    let specs = [
        ("cpu-symbolic", "#38bdf8", "#1d6cf6", t("İşlemci", "Processor"), cpu_name),
        (
            "drive-harddisk-symbolic",
            "#a855f7",
            "#6d28d9",
            t("Bellek (RAM)", "Memory (RAM)"),
            ram_val,
        ),
        (
            "video-display-symbolic",
            "#f59e0b",
            "#d97706",
            t("Grafik (GPU)", "Graphics (GPU)"),
            gpu_val,
        ),
        (
            "applications-system-symbolic",
            "#10b981",
            "#047857",
            t("Linux Çekirdeği", "Linux Kernel"),
            kernel_ver,
        ),
        (
            "user-desktop-symbolic",
            "#818cf8",
            "#4f46e5",
            t("Masaüstü Yığını", "Desktop Stack"),
            "Niri · Quickshell · GTK4".to_string(),
        ),
        (
            "emblem-system-symbolic",
            "#fb7185",
            "#e11d48",
            t("Sürüm & Taban", "Release & Base"),
            format!("BlazeOS {} ({})", os_ver, clean_base),
        ),
    ];

    for (idx, (ic, c1, c2, title, val)) in specs.into_iter().enumerate() {
        let tile = GtkBox::new(Orientation::Vertical, 8);
        tile.add_css_class("v2-bento-tile");

        let top = GtkBox::new(Orientation::Horizontal, 9);
        if is_glass {
            top.append(&squircle_badge(ic, c1, c2, 26));
        } else if is_expressive {
            top.append(&tonal_icon_badge(ic, idx % 3, 28));
        } else {
            let img = Image::from_icon_name(ic);
            img.set_pixel_size(17);
            img.add_css_class("v2-bento-icon");
            img.set_halign(Align::Start);
            img.set_valign(Align::Center);
            top.append(&img);
        }

        let tl = Label::new(Some(title));
        tl.add_css_class("v2-row-sub");
        tl.set_halign(Align::Start);
        tl.set_valign(Align::Center);
        tl.set_hexpand(true);
        top.append(&tl);
        tile.append(&top);

        let vl = Label::new(Some(&val));
        vl.add_css_class("v2-row-title");
        if is_glass || is_expressive {
            vl.add_css_class("v2-tabular");
        } else {
            vl.add_css_class("v2-mono");
        }
        vl.set_halign(Align::Start);
        vl.set_xalign(0.0);
        vl.set_wrap(true);
        vl.set_selectable(true);
        tile.append(&vl);

        let wrapped = wrap_hover_glow(
            &tile,
            ctx.accent_rgb.clone(),
            ctx.reduced_motion.clone(),
            18.0,
        );
        bento.attach(&wrapped, (idx % 2) as i32, (idx / 2) as i32, 1, 1);
    }

    col.append(&bento);
    scroll
}
