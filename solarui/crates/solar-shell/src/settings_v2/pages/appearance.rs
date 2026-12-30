// ==============================================================================
// SolarUI Settings v2 — Appearance Pages
// 1. Personalization (Theme Gallery + Swatches + Niri Blur + Icons + Wallpapers)
// 2. SolarWallpaper (Static / Transition / Live Loop & Built-in Catalog)
// 3. SDDM Customization (Pixie Login Theme, Clock, Cursor, Wallpaper Sync)
// ==============================================================================

use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, DrawingArea, Grid, Image, Label, Orientation, Overlay,
    ScrolledWindow,
};
use solar_common::i18n::{ui_lang, UiLanguagePref};
use solar_common::{
    hex_to_rgb, t, BlazeDesignLanguage, BlazeExpressiveScheme, BlazeGlassMaterial,
    BlazeThemePreset, BlazeTitleStyle, HardwareDetector, SolarConfig, SolarWallpaperMode,
    StudioDensityMode, StudioRadiusScale, BLAZE_ACCENT_SWATCHES,
};
use std::cell::{Cell, RefCell};
use std::f64::consts::PI;
use std::path::PathBuf;
use std::rc::Rc;

use crate::living_flow::FluidCloudTone;
use crate::settings_design::{
    format_gb_tabular, read_load_stats, read_memory_stats, read_root_storage_stats,
};
use crate::settings_v2::components::{
    bento_toggle_card, corner_check_badge, hollow_radio_ring, pack_mode_tile_icon, row_action,
    row_picker, row_segmented, row_slider, row_switch, run_async, section_label, segmented_pill,
    theme_mini_preview, wrap_hover_glow, GroupedCard, RowIcon,
};
use crate::settings_v2::dot_matrix::{
    dot_matrix_led_ring, dot_matrix_pack_art, dot_matrix_wordmark, ember_status_dot,
};
use crate::settings_v2::expressive_art::{
    draw_expressive_pie_swatch, expressive_legend_dot, expressive_pack_art,
    expressive_telemetry_rings,
};
use crate::settings_v2::glass_art::{
    glass_accent_legend_dot, glass_legend_dot, solar_glass_pack_art, solar_glass_telemetry_rings,
};
use crate::settings_v2::pages::{page_canvas, set_status_pill, status_pill, PageCtx};
use crate::settings_v2::theme::effective_pack_appearance;

fn collect_icon_theme_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![
        PathBuf::from("/usr/share/icons"),
        PathBuf::from("/usr/local/share/icons"),
    ];
    if let Ok(home) = std::env::var("HOME") {
        dirs.push(PathBuf::from(&home).join(".local/share/icons"));
        dirs.push(PathBuf::from(home).join(".icons"));
    }
    dirs
}

// ==============================================================================
// 1. PERSONALIZATION (`personalize`)
// ==============================================================================

pub fn build_personalize_page(ctx: &PageCtx) -> ScrolledWindow {
    let is_glass = ctx.is_solar_glass();
    let is_expressive = ctx.is_living_expressive();
    let (scroll, col) = page_canvas(
        ctx,
        t("Kişiselleştirme", "Personalization"),
        if is_glass {
            t(
                "Tasarım dili paketi, optik Liquid Glass malzemesi, G2 kavis ve duvar kağıdı",
                "Design language pack, optical Liquid Glass material, G2 curvature, and wallpaper",
            )
        } else if is_expressive {
            t(
                "Tasarım dili paketi, Google HCT dinamik renk uyumu, organik şekiller ve duvar kağıdı",
                "Design language pack, Google HCT dynamic color harmony, organic shapes, and wallpaper",
            )
        } else {
            t(
                "Tasarım dili paketi, saf monokrom palet, üç sesli tipografi ve duvar kağıdı",
                "Design language pack, pure monochrome palette, three-voice typography, and wallpaper",
            )
        },
    );

    let cfg = SolarConfig::load();
    let app = cfg.effective_appearance();
    let eff_app = effective_pack_appearance(&app);

    // ── 0. Modular BlazeOS Design Language Pack Selector (Part 1 / 2 / 3) ─────
    col.append(&section_label(t(
        "Tasarım Dili Paketi",
        "Design Language Pack",
    )));

    let effective_pack = crate::settings_v2::systemui::normalize_implemented_pack(
        app.design_language,
    );

    let pack_grid = Grid::new();
    pack_grid.set_column_spacing(12);
    pack_grid.set_row_spacing(12);
    pack_grid.set_column_homogeneous(true);
    pack_grid.set_hexpand(true);

    for (idx, lang) in BlazeDesignLanguage::ALL.iter().copied().enumerate() {
        let is_active = lang == effective_pack && lang.is_implemented();
        let btn = Button::new();
        btn.add_css_class("v2-pack-card");
        if is_active {
            btn.add_css_class("v2-pack-active");
        }
        if !lang.is_implemented() {
            btn.set_sensitive(false);
            btn.set_tooltip_text(Some(&format!(
                "{} — {}",
                lang.part_badge(),
                t(
                    "Sonraki aşamada hazırlanıyor (uygulanmadı)",
                    "Not implemented yet — coming in next part"
                )
            )));
        } else if is_active {
            let ctx_c = ctx.clone();
            btn.connect_clicked(move |_| {
                ctx_c.toast(
                    &format!(
                        "{} {}",
                        lang.display_name(),
                        t(
                            "zaten etkin — yenilemek için aşağıdaki düğmeyi kullanın",
                            "is already active — use the reload button below"
                        )
                    ),
                    FluidCloudTone::Info,
                );
            });
        } else {
            let reload = ctx.on_systemui_reload.clone();
            btn.connect_clicked(move |_| reload(lang));
        }

        let vbox = GtkBox::new(Orientation::Vertical, 8);
        vbox.set_hexpand(true);

        // Top artwork + status badge row
        let top = GtkBox::new(Orientation::Horizontal, 8);
        match lang {
            BlazeDesignLanguage::BlazeKinetic => {
                top.append(&dot_matrix_pack_art(
                    ctx.is_light.clone(),
                    ctx.accent_rgb.clone(),
                ));
            }
            BlazeDesignLanguage::SolarGlass => {
                top.append(&solar_glass_pack_art(
                    ctx.is_light.clone(),
                    ctx.accent_rgb.clone(),
                ));
            }
            BlazeDesignLanguage::LivingExpressive => {
                top.append(&expressive_pack_art(
                    ctx.is_light.clone(),
                    ctx.accent_rgb.clone(),
                    ctx.expressive_scheme.clone(),
                ));
            }
        }

        let sp = GtkBox::new(Orientation::Horizontal, 0);
        sp.set_hexpand(true);
        top.append(&sp);

        if is_active {
            let pill = GtkBox::new(Orientation::Horizontal, 5);
            pill.add_css_class("v2-status-live-pill");
            pill.set_valign(Align::Start);
            if is_expressive {
                pill.append(&expressive_legend_dot(
                    0,
                    ctx.accent_rgb.clone(),
                    ctx.is_light.clone(),
                    ctx.expressive_scheme.clone(),
                    7,
                ));
            } else {
                pill.append(&ember_status_dot(
                    Rc::new(Cell::new(true)),
                    ctx.accent_rgb.clone(),
                    7,
                ));
            }
            let badge = Label::new(Some(t("AKTİF", "ACTIVE")));
            badge.add_css_class("v2-micro-label");
            pill.append(&badge);
            top.append(&pill);
        } else {
            let badge = Label::new(Some(lang.part_badge()));
            badge.add_css_class("v2-chip");
            badge.set_valign(Align::Start);
            top.append(&badge);
        }
        vbox.append(&top);

        // Pack Title (5x7 dot-matrix for Blaze Kinetic, crisp sans for future packs)
        if lang == BlazeDesignLanguage::BlazeKinetic {
            vbox.append(&dot_matrix_wordmark(
                "BLAZE KINETIC",
                2.05,
                ctx.is_light.clone(),
                ctx.accent_rgb.clone(),
                true,
            ));
        } else {
            let title_lbl = Label::new(Some(lang.display_name()));
            title_lbl.add_css_class("v2-row-title");
            title_lbl.set_halign(Align::Start);
            vbox.append(&title_lbl);
        }

        let sub_text = if lang.is_implemented() {
            lang.subtitle().to_string()
        } else {
            format!("{} · {}", lang.subtitle(), t("Hazırlanıyor", "Not implemented"))
        };
        let sub_lbl = Label::new(Some(&sub_text));
        sub_lbl.add_css_class("v2-row-sub");
        sub_lbl.set_halign(Align::Start);
        sub_lbl.set_xalign(0.0);
        sub_lbl.set_wrap(true);
        vbox.append(&sub_lbl);

        btn.set_child(Some(&vbox));
        pack_grid.attach(&btn, idx as i32, 0, 1, 1);
    }
    col.append(&pack_grid);

    // Non-destructive Android-style SystemUI Reload Action Strip
    let mut sysui_card = GroupedCard::new();
    let (reload_row, _) = row_action(
        Some(RowIcon {
            icon_name: "view-refresh-symbolic",
            top_hex: if is_glass {
                "#38bdf8"
            } else if is_expressive {
                "#6750a4"
            } else {
                "#e02626"
            },
            bottom_hex: if is_glass {
                "#1d6cf6"
            } else if is_expressive {
                "#4f378b"
            } else {
                "#991b1b"
            },
        }),
        t("SystemUI katmanını yeniden başlat", "Reload SystemUI layer"),
        Some(t(
            "İkon seti, Niri kuralları, GTK4/Flatpak ve kabuk arayüzünü açık pencereleri kapatmadan yeniler",
            "Refreshes icons, Niri rules, GTK4/Flatpak, and desktop shell without closing open apps",
        )),
        t("SystemUI'yi yenile", "Reload SystemUI"),
        false,
        {
            let reload = ctx.on_systemui_reload.clone();
            move |_| reload(effective_pack)
        },
    );
    sysui_card.add_row(&reload_row, true);
    col.append(&sysui_card.into_widget());

    // ── 0.5. Asymmetrical Telemetry + Quick Pack Control Bento Row ────────────
    let bento_row = GtkBox::new(Orientation::Horizontal, 12);
    bento_row.set_hexpand(true);
    bento_row.set_homogeneous(true);

    // Left Bento: Live System Telemetry Card (/proc + statvfs)
    let hw = HardwareDetector::detect();
    let load_stats = read_load_stats();
    let mem_stats = read_memory_stats();
    let sto_stats = read_root_storage_stats();
    let load_ratio = load_stats.map(|(_, r)| r).unwrap_or(0.08);
    let ram_ratio = mem_stats
        .map(|(u, tot)| if tot > 0 { u as f64 / tot as f64 } else { 0.25 })
        .unwrap_or(0.25);
    let disk_ratio = sto_stats
        .map(|(u, tot)| if tot > 0 { u as f64 / tot as f64 } else { 0.35 })
        .unwrap_or(0.35);

    let tele_card = GtkBox::new(Orientation::Vertical, 12);
    tele_card.add_css_class("v2-dot-grid-card");
    tele_card.set_hexpand(true);

    let tele_hdr = GtkBox::new(Orientation::Horizontal, 8);
    let tele_lbl = Label::new(Some(if is_glass {
        t("OPTİK TELEMETRİ", "OPTICAL TELEMETRY")
    } else if is_expressive {
        t("TONAL TELEMETRİ", "TONAL TELEMETRY")
    } else {
        "SYSTEM TELEMETRY"
    }));
    tele_lbl.add_css_class("v2-micro-label");
    tele_lbl.set_halign(Align::Start);
    tele_lbl.set_hexpand(true);
    tele_hdr.append(&tele_lbl);

    let live_pill = GtkBox::new(Orientation::Horizontal, 5);
    live_pill.add_css_class("v2-status-live-pill");
    if is_expressive {
        live_pill.append(&expressive_legend_dot(
            0,
            ctx.accent_rgb.clone(),
            ctx.is_light.clone(),
            ctx.expressive_scheme.clone(),
            6,
        ));
    } else {
        live_pill.append(&ember_status_dot(
            Rc::new(Cell::new(true)),
            ctx.accent_rgb.clone(),
            6,
        ));
    }
    let live_t = Label::new(Some(t("CANLI", "LIVE")));
    live_t.add_css_class("v2-micro-label");
    live_pill.append(&live_t);
    tele_hdr.append(&live_pill);
    tele_card.append(&tele_hdr);

    let tele_body = GtkBox::new(Orientation::Horizontal, 16);
    tele_body.set_vexpand(true);
    tele_body.set_valign(Align::Center);
    if is_glass {
        tele_body.append(&solar_glass_telemetry_rings(
            load_ratio,
            ram_ratio,
            disk_ratio,
            ctx.accent_rgb.clone(),
            ctx.is_light.clone(),
            98,
        ));
    } else if is_expressive {
        tele_body.append(&expressive_telemetry_rings(
            load_ratio,
            ram_ratio,
            disk_ratio,
            ctx.accent_rgb.clone(),
            ctx.is_light.clone(),
            ctx.expressive_scheme.clone(),
            100,
        ));
    } else {
        tele_body.append(&dot_matrix_led_ring(
            load_ratio,
            ctx.is_light.clone(),
            ctx.accent_rgb.clone(),
            96,
        ));
    }

    let tele_metrics = GtkBox::new(Orientation::Vertical, 7);
    tele_metrics.set_hexpand(true);
    tele_metrics.set_valign(Align::Center);

    let add_tele_line =
        |box_c: &GtkBox, dot_widget: Option<DrawingArea>, tag: &str, val: String| {
            let r = GtkBox::new(Orientation::Horizontal, 8);
            if let Some(dot) = dot_widget {
                r.append(&dot);
            }
            let k = Label::new(Some(tag));
            k.add_css_class("v2-micro-label");
            k.set_halign(Align::Start);
            k.set_width_chars(5);
            k.set_xalign(0.0);
            r.append(&k);
            let v = Label::new(Some(&val));
            v.add_css_class("v2-row-val");
            v.add_css_class("v2-mono");
            v.set_halign(Align::Start);
            v.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            r.append(&v);
            box_c.append(&r);
        };

    add_tele_line(
        &tele_metrics,
        if is_glass {
            Some(glass_accent_legend_dot(ctx.accent_rgb.clone(), 8))
        } else if is_expressive {
            Some(expressive_legend_dot(
                0,
                ctx.accent_rgb.clone(),
                ctx.is_light.clone(),
                ctx.expressive_scheme.clone(),
                8,
            ))
        } else {
            None
        },
        "CPU",
        match load_stats {
            Some((_, r)) => format!("{:.0}% · {}c", r * 100.0, hw.cpu_cores),
            None => format!("{}c", hw.cpu_cores),
        },
    );
    add_tele_line(
        &tele_metrics,
        if is_glass {
            Some(glass_legend_dot((0.56, 0.38, 0.98), 8))
        } else if is_expressive {
            Some(expressive_legend_dot(
                1,
                ctx.accent_rgb.clone(),
                ctx.is_light.clone(),
                ctx.expressive_scheme.clone(),
                8,
            ))
        } else {
            None
        },
        "RAM",
        match mem_stats {
            Some((u, tot)) => format!("{} / {}", format_gb_tabular(u), format_gb_tabular(tot)),
            None => format!("{} GiB", (hw.total_ram_mb as f64 / 1024.0).round() as u64),
        },
    );
    add_tele_line(
        &tele_metrics,
        if is_glass {
            Some(glass_legend_dot((0.09, 0.76, 0.52), 8))
        } else if is_expressive {
            Some(expressive_legend_dot(
                2,
                ctx.accent_rgb.clone(),
                ctx.is_light.clone(),
                ctx.expressive_scheme.clone(),
                8,
            ))
        } else {
            None
        },
        "DISK",
        match sto_stats {
            Some((u, tot)) => format!("{} / {}", format_gb_tabular(u), format_gb_tabular(tot)),
            None => "—".to_string(),
        },
    );
    tele_body.append(&tele_metrics);
    tele_card.append(&tele_body);

    let tele_footer = GtkBox::new(Orientation::Horizontal, 8);
    let gpu_micro = Label::new(Some(&format!("GPU · {}", hw.gpu_vendor)));
    gpu_micro.add_css_class("v2-micro-label");
    gpu_micro.set_halign(Align::Start);
    gpu_micro.set_hexpand(true);
    gpu_micro.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    tele_footer.append(&gpu_micro);

    let open_perf = Button::with_label(t("Performans ›", "Performance ›"));
    open_perf.add_css_class("v2-pill-btn");
    {
        let nav = ctx.on_navigate.clone();
        open_perf.connect_clicked(move |_| nav("perf"));
    }
    tele_footer.append(&open_perf);
    tele_card.append(&tele_footer);
    bento_row.append(&tele_card);

    // Right Bento Stack: Pack-Specific Primary Bento + Niri GPU Blur Bento Cards
    let right_bento = GtkBox::new(Orientation::Vertical, 12);
    right_bento.set_hexpand(true);

    let primary_bento = GtkBox::new(Orientation::Vertical, 10);
    primary_bento.add_css_class("v2-bento-tile");
    primary_bento.set_hexpand(true);

    let mat_pill_btns: Rc<RefCell<Vec<gtk4::glib::WeakRef<Button>>>> =
        Rc::new(RefCell::new(Vec::new()));
    let exp_pill_btns: Rc<RefCell<Vec<gtk4::glib::WeakRef<Button>>>> =
        Rc::new(RefCell::new(Vec::new()));

    if is_glass {
        let mat_top = GtkBox::new(Orientation::Horizontal, 8);
        let mat_ic = Image::from_icon_name("applications-graphics-symbolic");
        mat_ic.set_pixel_size(17);
        mat_ic.add_css_class("v2-bento-icon");
        mat_ic.set_valign(Align::Center);
        mat_top.append(&mat_ic);

        let mat_tag = Label::new(Some(t("CAM MALZEMESİ", "GLASS MATERIAL")));
        mat_tag.add_css_class("v2-micro-label");
        mat_tag.set_halign(Align::Start);
        mat_tag.set_valign(Align::Center);
        mat_tag.set_hexpand(true);
        mat_top.append(&mat_tag);
        primary_bento.append(&mat_top);

        let mat_sub = Label::new(Some(t(
            "Normal, Berrak veya Mat Liquid Glass optik kırılma yoğunluğu",
            "Regular, Clear, or Frosted Liquid Glass optical density",
        )));
        mat_sub.add_css_class("v2-row-sub");
        mat_sub.set_halign(Align::Start);
        mat_sub.set_xalign(0.0);
        mat_sub.set_wrap(true);
        primary_bento.append(&mat_sub);

        let active_mat_idx = ctx.glass_material.get().to_index();
        let (mat_pill, btns) = segmented_pill(
            &[
                t("Normal", "Regular"),
                t("Berrak", "Clear"),
                t("Mat", "Frosted"),
            ],
            active_mat_idx,
            {
                let cb = ctx.on_glass_material_changed.clone();
                move |idx| cb(BlazeGlassMaterial::from_index(idx))
            },
        );
        *mat_pill_btns.borrow_mut() = btns.iter().map(|b| b.downgrade()).collect();
        mat_pill.set_halign(Align::Start);
        primary_bento.append(&mat_pill);
    } else if is_expressive {
        let exp_top = GtkBox::new(Orientation::Horizontal, 8);
        let exp_ic = Image::from_icon_name("applications-graphics-symbolic");
        exp_ic.set_pixel_size(17);
        exp_ic.add_css_class("v2-bento-icon");
        exp_ic.set_valign(Align::Center);
        exp_top.append(&exp_ic);

        let exp_tag = Label::new(Some(t("RENK UYUMU", "COLOR HARMONY")));
        exp_tag.add_css_class("v2-micro-label");
        exp_tag.set_halign(Align::Start);
        exp_tag.set_valign(Align::Center);
        exp_tag.set_hexpand(true);
        exp_top.append(&exp_tag);
        primary_bento.append(&exp_top);

        let exp_sub = Label::new(Some(t(
            "Tonal, Canlı veya Artistik Google HCT dinamik renk uyumu",
            "Tonal, Vibrant, or Playful Google HCT dynamic color harmony",
        )));
        exp_sub.add_css_class("v2-row-sub");
        exp_sub.set_halign(Align::Start);
        exp_sub.set_xalign(0.0);
        exp_sub.set_wrap(true);
        primary_bento.append(&exp_sub);

        let active_exp_idx = ctx.expressive_scheme.get().to_index();
        let (exp_pill, btns) = segmented_pill(
            &[
                t("Tonal", "Tonal"),
                t("Canlı", "Vibrant"),
                t("Artistik", "Playful"),
            ],
            active_exp_idx,
            {
                let cb = ctx.on_expressive_scheme_changed.clone();
                move |idx| cb(BlazeExpressiveScheme::from_index(idx))
            },
        );
        *exp_pill_btns.borrow_mut() = btns.iter().map(|b| b.downgrade()).collect();
        exp_pill.set_halign(Align::Start);
        primary_bento.append(&exp_pill);
    } else {
        let type_top = GtkBox::new(Orientation::Horizontal, 8);
        let type_ic = Image::from_icon_name("font-x-generic-symbolic");
        type_ic.set_pixel_size(17);
        type_ic.add_css_class("v2-bento-icon");
        type_ic.set_valign(Align::Center);
        type_top.append(&type_ic);

        let type_tag = Label::new(Some(t("BAŞLIK TİPOGRAFİSİ", "HEADER TYPOGRAPHY")));
        type_tag.add_css_class("v2-micro-label");
        type_tag.set_halign(Align::Start);
        type_tag.set_valign(Align::Center);
        type_tag.set_hexpand(true);
        type_top.append(&type_tag);
        primary_bento.append(&type_top);

        let type_sub = Label::new(Some(t(
            "Editöryel Serif, 5×7 LED nokta-matris veya temiz Sans başlıklar",
            "Editorial Serif, 5x7 circular dot-matrix, or clean Sans headers",
        )));
        type_sub.add_css_class("v2-row-sub");
        type_sub.set_halign(Align::Start);
        type_sub.set_xalign(0.0);
        type_sub.set_wrap(true);
        primary_bento.append(&type_sub);

        let active_ts_idx = app.effective_title_style().to_index();
        let (ts_pill, _) = segmented_pill(
            &["Serif", t("Nokta", "Dot"), "Sans"],
            active_ts_idx,
            {
                let cb = ctx.on_title_style_changed.clone();
                move |idx| cb(BlazeTitleStyle::from_index(idx))
            },
        );
        ts_pill.set_halign(Align::Start);
        primary_bento.append(&ts_pill);
    }
    right_bento.append(&primary_bento);

    let (blur_bento, _) = bento_toggle_card(
        "weather-fog-symbolic",
        t("Niri GPU Kawase bulanıklığı", "Niri GPU Kawase blur"),
        t(
            "Buzlu cam temalarda ve terminallerde donanım cam bulanıklığı",
            "Hardware backdrop blur on frosted presets and terminals",
        ),
        app.glass_blur_enabled,
        false,
        {
            let ctx_c = ctx.clone();
            move |on| {
                ctx_c.apply_appearance_live(|c| {
                    c.appearance.glass_blur_enabled = on;
                });
            }
        },
    );
    right_bento.append(&blur_bento);
    bento_row.append(&right_bento);
    col.append(&bento_row);

    // ── 1. Visual Theme Gallery (4x2 Mini-Desktop Grid) ───────────────────────
    col.append(&section_label(t(
        "Görünüm ve tema galerisi",
        "Appearance & theme gallery",
    )));

    let theme_grid = Grid::new();
    theme_grid.set_row_spacing(12);
    theme_grid.set_column_spacing(12);
    theme_grid.set_column_homogeneous(true);
    theme_grid.set_hexpand(true);

    let preset_tiles: Rc<
        RefCell<
            Vec<(
                BlazeThemePreset,
                gtk4::glib::WeakRef<Button>,
                Rc<Cell<bool>>,
                gtk4::glib::WeakRef<DrawingArea>,
                gtk4::glib::WeakRef<DrawingArea>,
            )>,
        >,
    > = Rc::new(RefCell::new(Vec::new()));
    let mut strong_preset_btns: Vec<(BlazeThemePreset, Button)> = Vec::new();

    for (idx, preset) in BlazeThemePreset::ALL.iter().copied().enumerate() {
        let (_, canvas_hex, card_hex) = preset.preview_swatches();
        let active_cell = Rc::new(Cell::new(preset == app.preset));

        let card_btn = Button::new();
        card_btn.add_css_class("v2-choice-card");
        if active_cell.get() {
            card_btn.add_css_class("v2-choice-active");
        }

        let tile_box = GtkBox::new(Orientation::Vertical, 8);
        let preview_overlay = Overlay::new();
        let preview = theme_mini_preview(
            canvas_hex,
            card_hex,
            ctx.accent_rgb.clone(),
            preset.is_glass(),
            preset.is_light(),
        );
        preview_overlay.set_child(Some(&preview));

        // OriginOS 6 signature bottom-right rounded checkmark badge
        let badge = corner_check_badge(active_cell.clone(), ctx.accent_rgb.clone());
        preview_overlay.add_overlay(&badge);

        // Tuck subtle GPU glass badge into bottom-left of mini preview (clear of mini-switch & check)
        if preset.is_glass() {
            let tag = Label::new(Some("GPU"));
            tag.add_css_class("v2-chip-accent");
            tag.set_halign(Align::Start);
            tag.set_valign(Align::End);
            tag.set_margin_bottom(6);
            tag.set_margin_start(6);
            preview_overlay.add_overlay(&tag);
        }
        tile_box.append(&preview_overlay);

        let name_lbl = Label::new(Some(preset.display_name()));
        name_lbl.add_css_class("v2-row-title");
        name_lbl.set_halign(Align::Start);
        name_lbl.set_hexpand(true);
        name_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        tile_box.append(&name_lbl);

        card_btn.set_child(Some(&tile_box));
        preset_tiles.borrow_mut().push((
            preset,
            card_btn.downgrade(),
            active_cell,
            badge.downgrade(),
            preview.downgrade(),
        ));
        strong_preset_btns.push((preset, card_btn.clone()));

        let glow_tile = wrap_hover_glow(
            &card_btn,
            ctx.accent_rgb.clone(),
            ctx.reduced_motion.clone(),
            18.0,
        );
        theme_grid.attach(&glow_tile, (idx % 4) as i32, (idx / 4) as i32, 1, 1);
    }

    // Wire clicks & external topbar quick-mode sync
    for (preset, btn) in strong_preset_btns {
        let all = preset_tiles.clone();
        let ctx_c = ctx.clone();
        btn.connect_clicked(move |_| {
            for (p, bw, cell, badge_w, prev_w) in all.borrow().iter() {
                let is_sel = *p == preset;
                cell.set(is_sel);
                if let Some(b) = bw.upgrade() {
                    if is_sel {
                        b.add_css_class("v2-choice-active");
                    } else {
                        b.remove_css_class("v2-choice-active");
                    }
                }
                if let Some(badge) = badge_w.upgrade() {
                    badge.queue_draw();
                }
                if let Some(pr) = prev_w.upgrade() {
                    pr.queue_draw();
                }
            }
            ctx_c.apply_appearance_live(|c| {
                c.appearance.preset = preset;
            });
            ctx_c.toast(
                &format!("{} {}", preset.display_name(), t("uygulandı", "applied")),
                FluidCloudTone::Success,
            );
        });
    }

    // Keep theme tiles, glass material pill & expressive harmony pill in sync on topbar/external updates!
    {
        let all = preset_tiles.clone();
        let mat_btns = mat_pill_btns.clone();
        let exp_btns = exp_pill_btns.clone();
        *ctx.on_quick_mode_sync.borrow_mut() = Some(Rc::new(move |new_cfg: &SolarConfig| {
            let eff = new_cfg.effective_appearance();
            let active_p = eff.preset;
            for (p, bw, cell, badge_w, prev_w) in all.borrow().iter() {
                let is_sel = *p == active_p;
                cell.set(is_sel);
                if let Some(b) = bw.upgrade() {
                    if is_sel {
                        b.add_css_class("v2-choice-active");
                    } else {
                        b.remove_css_class("v2-choice-active");
                    }
                }
                if let Some(badge) = badge_w.upgrade() {
                    badge.queue_draw();
                }
                if let Some(pr) = prev_w.upgrade() {
                    pr.queue_draw();
                }
            }
            let mat_idx = eff.glass_material.to_index();
            for (i, bw) in mat_btns.borrow().iter().enumerate() {
                if let Some(b) = bw.upgrade() {
                    if i == mat_idx {
                        b.add_css_class("v2-seg-active");
                    } else {
                        b.remove_css_class("v2-seg-active");
                    }
                }
            }
            let exp_idx = eff.expressive_scheme.to_index();
            for (i, bw) in exp_btns.borrow().iter().enumerate() {
                if let Some(b) = bw.upgrade() {
                    if i == exp_idx {
                        b.add_css_class("v2-seg-active");
                    } else {
                        b.remove_css_class("v2-seg-active");
                    }
                }
            }
        }));
    }

    col.append(&theme_grid);

    // ── 2. Accent Swatch Ribbon Card ──────────────────────────────────────────
    col.append(&section_label(if is_glass {
        t("Optik vurgu rengi", "Optical accent color")
    } else if is_expressive {
        t("Dinamik renk kaynağı (HCT)", "Dynamic seed color (HCT)")
    } else {
        t("Vurgu rengi (2% odak)", "Focal accent (2% rule)")
    }));

    let swatch_card = GtkBox::new(Orientation::Horizontal, 14);
    swatch_card.add_css_class("v2-card-padded");

    let sw_text = GtkBox::new(Orientation::Vertical, 2);
    sw_text.set_hexpand(true);
    sw_text.set_valign(Align::Center);
    let sw_t = Label::new(Some(if is_glass {
        t("Sıvı cam vurgu paleti", "Liquid glass accent palette")
    } else if is_expressive {
        t("Material 3 Expressive kaynak palet", "Material 3 Expressive seed palette")
    } else {
        t("Odak vurgu paleti", "Focal accent palette")
    }));
    sw_t.add_css_class("v2-row-title");
    sw_t.set_halign(Align::Start);
    sw_t.set_xalign(0.0);
    sw_t.set_wrap(true);
    sw_text.append(&sw_t);
    let sw_s = Label::new(Some(if is_glass {
        t(
            "Sıvı cam ışık kırmaları, aktif durumlar, kaydırıcı ve ana düğmeler",
            "Liquid glass refractions, active states, sliders, and primary controls",
        )
    } else if is_expressive {
        t(
            "Tüm yüzey, kart, kapsül ve pastel ikon tonlarını Google HCT ile türetir",
            "Generates all surfaces, segmented cards, pills, and tonal icons via Google HCT",
        )
    } else {
        t(
            "Aktif durum noktaları, LED zirve halkası, kaydırıcı ve ana düğmeler",
            "Active status pips, LED peak arcs, slider cores, and primary CTAs",
        )
    }));
    sw_s.add_css_class("v2-row-sub");
    sw_s.set_halign(Align::Start);
    sw_s.set_xalign(0.0);
    sw_s.set_wrap(true);
    sw_text.append(&sw_s);
    swatch_card.append(&sw_text);

    let swatches_row = GtkBox::new(Orientation::Horizontal, 7);
    swatches_row.set_valign(Align::Center);

    let initial_swatch_hex = if eff_app.accent_hex.eq_ignore_ascii_case("#d71921") {
        "#e02626".to_string()
    } else if eff_app.accent_hex.eq_ignore_ascii_case("#0071e3") {
        "#38bdf8".to_string()
    } else if eff_app.accent_hex.eq_ignore_ascii_case("#d0bcff") {
        "#6750a4".to_string()
    } else {
        eff_app.accent_hex.to_ascii_lowercase()
    };
    let active_accent_hex = Rc::new(RefCell::new(initial_swatch_hex));
    let swatch_areas: Rc<RefCell<Vec<(String, gtk4::glib::WeakRef<DrawingArea>)>>> =
        Rc::new(RefCell::new(Vec::new()));

    for sw in BLAZE_ACCENT_SWATCHES {
        let hex_lower = sw.hex.to_ascii_lowercase();
        let (r, g, b) = hex_to_rgb(sw.hex);
        let btn = Button::new();
        btn.add_css_class("v2-swatch-btn");
        btn.set_tooltip_text(Some(sw.display_name()));

        let da = DrawingArea::new();
        da.set_content_width(34);
        da.set_content_height(34);
        let act_ref = active_accent_hex.clone();
        let hex_draw = hex_lower.clone();
        let light_sw = ctx.is_light.clone();
        let scheme_sw = ctx.expressive_scheme.clone();
        da.set_draw_func(move |_, cr, w, h| {
            let selected = *act_ref.borrow() == hex_draw;
            if is_expressive {
                draw_expressive_pie_swatch(
                    cr,
                    w as f64,
                    h as f64,
                    &hex_draw,
                    selected,
                    light_sw.get(),
                    scheme_sw.get(),
                );
                return;
            }
            let cx = w as f64 * 0.5;
            let cy = h as f64 * 0.5;

            if selected {
                cr.arc(cx, cy, 15.2, 0.0, 2.0 * PI);
                cr.set_source_rgba(r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, 0.92);
                cr.set_line_width(2.2);
                let _ = cr.stroke();
            }

            cr.arc(cx, cy, if selected { 11.2 } else { 12.2 }, 0.0, 2.0 * PI);
            cr.set_source_rgb(r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
            let _ = cr.fill();

            if selected {
                let lum = 0.299 * r as f64 + 0.587 * g as f64 + 0.114 * b as f64;
                if lum > 185.0 {
                    cr.set_source_rgb(0.10, 0.12, 0.16);
                } else {
                    cr.set_source_rgb(1.0, 1.0, 1.0);
                }
                cr.set_line_width(2.1);
                cr.set_line_cap(cairo::LineCap::Round);
                cr.set_line_join(cairo::LineJoin::Round);
                cr.move_to(cx - 4.2, cy + 0.4);
                cr.line_to(cx - 1.0, cy + 3.6);
                cr.line_to(cx + 4.8, cy - 3.2);
                let _ = cr.stroke();
            }
        });
        btn.set_child(Some(&da));
        swatch_areas.borrow_mut().push((hex_lower.clone(), da.downgrade()));

        let areas_c = swatch_areas.clone();
        let act_c = active_accent_hex.clone();
        let ctx_c = ctx.clone();
        let hex_val = sw.hex.to_string();
        let disp_name = sw.display_name();
        btn.connect_clicked(move |_| {
            *act_c.borrow_mut() = hex_val.to_ascii_lowercase();
            for (_, area_w) in areas_c.borrow().iter() {
                if let Some(area) = area_w.upgrade() {
                    area.queue_draw();
                }
            }
            let h = hex_val.clone();
            ctx_c.apply_appearance_live(|c| {
                c.appearance.accent_hex = h;
            });
            ctx_c.toast(
                &format!("{} {}", disp_name, t("vurgusu uygulandı", "accent applied")),
                FluidCloudTone::Success,
            );
        });
        swatches_row.append(&btn);
    }

    swatch_card.append(&swatches_row);
    col.append(&swatch_card);

    // ── 3. Glass, Geometry & Motion Grouped Card ──────────────────────────────
    col.append(&section_label(t(
        "Buzlu cam, geometri ve hareket",
        "Frosted glass, geometry & motion",
    )));

    let mut geo_card = GroupedCard::new();

    let (passes_row, _, _) = row_slider(
        None,
        t("Bulanıklık geçiş sayısı", "Blur passes"),
        Some(t(
            "Yüksek geçiş sayısı daha yumuşak buzlu cam üretir",
            "More passes produce silkier frosted glass diffusion",
        )),
        1.0,
        5.0,
        1.0,
        app.glass_blur_passes as f64,
        |v| format!("{}x", v.round() as u8),
        {
            let ctx_c = ctx.clone();
            move |v| {
                let p = (v.round() as u8).clamp(1, 5);
                ctx_c.apply_appearance_live(|c| {
                    c.appearance.glass_blur_passes = p;
                });
            }
        },
    );
    geo_card.add_row(&passes_row, false);

    let (opac_row, _, _) = row_slider(
        None,
        t("Buzlu cam opaklığı", "Frosted glass opacity"),
        Some(t(
            "Cam temalarda arka plan geçişkenliği",
            "Surface opacity on frosted glass presets",
        )),
        62.0,
        92.0,
        2.0,
        app.glass_opacity_pct.clamp(62, 92) as f64,
        |v| format!("{}%", v.round() as u8),
        {
            let ctx_c = ctx.clone();
            move |v| {
                let pct = (v.round() as u8).clamp(62, 92);
                ctx_c.apply_appearance_live(|c| {
                    c.appearance.glass_opacity_pct = pct;
                });
            }
        },
    );
    geo_card.add_row(&opac_row, false);

    let init_rad = match app.radius_scale {
        StudioRadiusScale::Sharp => 0,
        StudioRadiusScale::Balanced => 1,
        StudioRadiusScale::Soft => 2,
    };
    let (rad_row, _) = row_segmented(
        None,
        t("Köşe yuvarlaklığı", "Corner curvature"),
        Some(t(
            "Kartlar, düğmeler ve pencere G2 kavis ölçeği",
            "G2 curvature scale for cards, controls, and windows",
        )),
        &[
            t("Keskin", "Sharp"),
            t("Dengeli", "Balanced"),
            t("Yumuşak", "Soft"),
        ],
        init_rad,
        {
            let ctx_c = ctx.clone();
            move |idx| {
                let sc = match idx {
                    0 => StudioRadiusScale::Sharp,
                    1 => StudioRadiusScale::Balanced,
                    _ => StudioRadiusScale::Soft,
                };
                ctx_c.apply_appearance_live(|c| {
                    c.appearance.radius_scale = sc;
                });
            }
        },
    );
    geo_card.add_row(&rad_row, false);

    let init_dens = match app.density {
        StudioDensityMode::Comfortable => 0,
        StudioDensityMode::Compact => 1,
    };
    let (dens_row, _) = row_segmented(
        None,
        t("Arayüz yoğunluğu", "Interface density"),
        Some(t(
            "Satır aralığı ve kart iç boşluk ritmi",
            "Row spacing and card breathing rhythm",
        )),
        &[t("Rahat", "Comfortable"), t("Kompakt", "Compact")],
        init_dens,
        {
            let ctx_c = ctx.clone();
            move |idx| {
                let d = if idx == 0 {
                    StudioDensityMode::Comfortable
                } else {
                    StudioDensityMode::Compact
                };
                ctx_c.apply_appearance_live(|c| {
                    c.appearance.density = d;
                });
            }
        },
    );
    geo_card.add_row(&dens_row, false);

    let (anim_row, _, _) = row_slider(
        None,
        t("Animasyon hızı", "Animation speed"),
        Some(t(
            "Legacy profilde otomatik olarak kapatılır",
            "Automatically disabled under Legacy performance profile",
        )),
        0.5,
        2.0,
        0.1,
        app.animation_speed as f64,
        |v| format!("{:.1}x", v),
        {
            let ctx_c = ctx.clone();
            move |v| {
                let sp = (v as f32).clamp(0.5, 2.0);
                ctx_c.apply_appearance_live(|c| {
                    c.appearance.animation_speed = sp;
                });
            }
        },
    );
    geo_card.add_row(&anim_row, false);

    let (gtk_sync_row, _) = row_switch(
        None,
        t("Sistem GTK & Flatpak uygulamalarını eşitle", "Sync system GTK & Flatpak apps"),
        Some(t(
            "Sistem uygulamalarının açık/koyu ve cam temasını SolarUI ile eşler",
            "Synchronizes GTK4/Libadwaita and Flatpak themes with SolarUI",
        )),
        app.sync_system_gtk,
        {
            let ctx_c = ctx.clone();
            move |on| {
                ctx_c.apply_appearance_live(|c| {
                    c.appearance.sync_system_gtk = on;
                });
            }
        },
    );
    geo_card.add_row(&gtk_sync_row, false);

    let (lock_ext_row, _) = row_switch(
        None,
        t("Harici kabuk temasını koru", "Lock theme across external shells"),
        Some(t(
            "Noctalia / Caelestia kabuklarında seçili renk düzenini sabit tutar",
            "Preserves chosen color scheme when switching external shells",
        )),
        app.theme_lock_external_shells,
        {
            let ctx_c = ctx.clone();
            move |on| {
                ctx_c.apply_appearance_live(|c| {
                    c.appearance.theme_lock_external_shells = on;
                });
            }
        },
    );
    geo_card.add_row(&lock_ext_row, false);

    col.append(&geo_card.into_widget());

    // ── 4. Language, Icon & Cursor Theme Card ─────────────────────────────────
    col.append(&section_label(t(
        "Dil, ikon ve imleç",
        "Language, icons & cursor",
    )));

    let mut sys_card = GroupedCard::new();

    let lang_idx = if ui_lang().is_en() { 1 } else { 0 };
    let (lang_row, _) = row_segmented(
        Some(RowIcon {
            icon_name: "preferences-desktop-locale-symbolic",
            top_hex: "#6366f1",
            bottom_hex: "#4338ca",
        }),
        t("Arayüz dili", "Interface language"),
        Some(t(
            "Değişiklik SolarUI ayarlarını anında yeniler",
            "Changes refresh SolarUI settings immediately",
        )),
        &["Türkçe", "English"],
        lang_idx,
        {
            let cb = ctx.on_language_changed.clone();
            move |idx| {
                let pref = if idx == 1 {
                    UiLanguagePref::En
                } else {
                    UiLanguagePref::Tr
                };
                cb(pref);
            }
        },
    );
    sys_card.add_row(&lang_row, true);

    // Icon Theme borderless popover picker
    let mut icon_themes = vec![t("Otomatik (Önerilen)", "Auto (Recommended)").to_string()];
    let raw_icon_themes =
        crate::settings_gui::list_installed_icon_themes_in_dirs(&collect_icon_theme_dirs());
    icon_themes.extend(raw_icon_themes.clone());
    let cur_icon_idx = if app.icon_theme_override.is_empty() || app.icon_theme_override == "auto" {
        0
    } else {
        raw_icon_themes
            .iter()
            .position(|x| x == &app.icon_theme_override)
            .map(|i| i + 1)
            .unwrap_or(0)
    };
    let (icon_btn, _, _) = row_picker(
        Some(RowIcon {
            icon_name: "applications-graphics-symbolic",
            top_hex: "#f97316",
            bottom_hex: "#c2410c",
        }),
        t("İkon paketi", "Icon theme"),
        Some(t(
            "Masaüstü ve dosya yöneticisi ikon seti",
            "Desktop and file manager icon pack",
        )),
        icon_themes,
        cur_icon_idx,
        ctx.accent_rgb.clone(),
        ctx.is_light.clone(),
        {
            let ctx_c = ctx.clone();
            let raw_list = raw_icon_themes;
            move |idx, _| {
                let val = if idx == 0 {
                    String::new()
                } else {
                    raw_list.get(idx - 1).cloned().unwrap_or_default()
                };
                ctx_c.apply_appearance_live(|c| {
                    c.appearance.icon_theme_override = val;
                });
                let latest = SolarConfig::load();
                if let Some(settings) = gtk4::Settings::default() {
                    let resolved = solar_common::resolve_system_icon_theme_name(
                        &latest.effective_appearance(),
                        |name| {
                            std::path::Path::new("/usr/share/icons").join(name).is_dir()
                                || std::env::var("HOME")
                                    .map(|h| {
                                        PathBuf::from(h)
                                            .join(".local/share/icons")
                                            .join(name)
                                            .is_dir()
                                    })
                                    .unwrap_or(false)
                        },
                    );
                    settings.set_gtk_icon_theme_name(Some(&resolved));
                }
                crate::appearance_sync::reload_active_quickshell_for_icon_change(&latest);
                ctx_c.toast(
                    t("İkon teması güncellendi", "Icon theme updated"),
                    FluidCloudTone::Success,
                );
            }
        },
    );
    sys_card.add_row(&icon_btn, true);

    // Cursor Theme borderless popover picker
    let mut cursor_themes = vec![t("Sistem varsayılanı", "System default").to_string()];
    let raw_cursors = crate::settings_gui::discover_system_cursor_themes();
    cursor_themes.extend(raw_cursors.clone());
    let cur_cursor_idx = if app.cursor_theme.is_empty() {
        0
    } else {
        raw_cursors
            .iter()
            .position(|x| x == &app.cursor_theme)
            .map(|i| i + 1)
            .unwrap_or(0)
    };
    let (cursor_btn, _, _) = row_picker(
        Some(RowIcon {
            icon_name: "input-mouse-symbolic",
            top_hex: "#14b8a6",
            bottom_hex: "#0f766e",
        }),
        t("İmleç teması", "Cursor theme"),
        Some(t(
            "Wayland ve GTK uygulamalarında fare imleci",
            "Mouse cursor style across Wayland and GTK apps",
        )),
        cursor_themes,
        cur_cursor_idx,
        ctx.accent_rgb.clone(),
        ctx.is_light.clone(),
        {
            let ctx_c = ctx.clone();
            let raw_list = raw_cursors;
            move |idx, _| {
                let val = if idx == 0 {
                    String::new()
                } else {
                    raw_list.get(idx - 1).cloned().unwrap_or_default()
                };
                ctx_c.apply_appearance_live(|c| {
                    c.appearance.cursor_theme = val;
                });
                ctx_c.toast(
                    t("İmleç teması güncellendi", "Cursor theme updated"),
                    FluidCloudTone::Success,
                );
            }
        },
    );
    sys_card.add_row(&cursor_btn, true);

    let csize_idx = match app.cursor_size {
        0..=26 => 0,
        27..=38 => 1,
        _ => 2,
    };
    let (csize_row, _) = row_segmented(
        None,
        t("İmleç boyutu", "Cursor size"),
        None,
        &["24 px", "32 px", "48 px"],
        csize_idx,
        {
            let ctx_c = ctx.clone();
            move |idx| {
                let px = match idx {
                    0 => 24,
                    1 => 32,
                    _ => 48,
                };
                ctx_c.apply_appearance_live(|c| {
                    c.appearance.cursor_size = px;
                });
            }
        },
    );
    sys_card.add_row(&csize_row, false);

    col.append(&sys_card.into_widget());

    // ── 5. Desktop Wallpaper Quick Selector Card ──────────────────────────────
    col.append(&section_label(t("Duvar kağıdı", "Wallpaper")));

    let mut wp_card = GroupedCard::new();
    let available_wps = crate::wallpaper::discover_available_wallpapers();
    let current_wp = crate::wallpaper::current_effective_wallpaper();
    let wp_names: Vec<String> = available_wps.iter().map(|(name, _)| name.clone()).collect();
    let wp_paths: Vec<String> = available_wps.iter().map(|(_, path)| path.clone()).collect();
    let cur_wp_idx = wp_paths
        .iter()
        .position(|p| p == &current_wp)
        .unwrap_or(0);

    if !wp_names.is_empty() {
        let (wp_btn, _, _) = row_picker(
            Some(RowIcon {
                icon_name: "preferences-desktop-wallpaper-symbolic",
                top_hex: "#fb7185",
                bottom_hex: "#e11d48",
            }),
            t("Masaüstü duvar kağıdı", "Desktop wallpaper"),
            Some(t(
                "Tüm aktif kabuklara ve arka plana anında uygulanır",
                "Applies instantly across all active desktop shells",
            )),
            wp_names,
            cur_wp_idx,
            ctx.accent_rgb.clone(),
            ctx.is_light.clone(),
            {
                let paths = wp_paths;
                let cloud = ctx.fluid_cloud.clone();
                move |idx, name| {
                    if let Some(path) = paths.get(idx).cloned() {
                        let nm = name.to_string();
                        let cloud_c = cloud.clone();
                        run_async(
                            move || crate::wallpaper::apply_wallpaper_everywhere(&path, true),
                            move |res| match res {
                                Ok(_) => {
                                    cloud_c.widget().set_visible(true);
                                    cloud_c.pulse(
                                        &format!("{} {}", nm, t("uygulandı", "applied")),
                                        FluidCloudTone::Success,
                                        false,
                                    );
                                }
                                Err(e) => {
                                    cloud_c.widget().set_visible(true);
                                    cloud_c.pulse(&e.to_string(), FluidCloudTone::Warning, false);
                                }
                            },
                        );
                    }
                }
            },
        );
        wp_card.add_row(&wp_btn, true);
    }

    let (sddm_sync_row, _) = row_switch(
        None,
        t(
            "Duvar kağıdını SDDM giriş ekranıyla eşitle",
            "Mirror desktop wallpaper to SDDM login",
        ),
        Some(t(
            "Duvar kağıdı değiştiğinde Pixie giriş arka planını otomatik günceller",
            "Automatically updates Pixie login backdrop on wallpaper change",
        )),
        cfg.display.auto_sync_sddm_wallpaper,
        |on| {
            let _ = SolarConfig::update(|c| {
                c.display.auto_sync_sddm_wallpaper = on;
            });
        },
    );
    wp_card.add_row(&sddm_sync_row, false);

    col.append(&wp_card.into_widget());
    scroll
}

// ==============================================================================
// 2. SOLARWALLPAPER (`solarwallpaper`)
// ==============================================================================

pub fn build_solarwallpaper_page(ctx: &PageCtx) -> ScrolledWindow {
    let (scroll, col) = page_canvas(
        ctx,
        "SolarWallpaper",
        t(
            "Canlı GPU shader ve video döngülü dinamik duvar kağıdı motoru",
            "Live GPU shader and video-loop dynamic wallpaper engine",
        ),
    );

    let cfg = SolarConfig::load();
    let swp = cfg.solar_wallpaper.clone();
    let status_lbl = status_pill("");

    // ColorOS 17 3-column playback mode selector with hollow circular radio rings
    col.append(&section_label(t("Çalışma modu", "Playback mode")));

    let mode_card = GtkBox::new(Orientation::Horizontal, 8);
    mode_card.add_css_class("v2-card-padded");
    mode_card.set_homogeneous(true);

    let modes = [
        (
            SolarWallpaperMode::Static,
            "image-x-generic-symbolic",
            "#38bdf8",
            "#1d6cf6",
            t("Statik", "Static"),
            t("Sıfır GPU yükü", "Zero GPU load"),
        ),
        (
            SolarWallpaperMode::Transition,
            "media-playlist-shuffle-symbolic",
            "#a855f7",
            "#6d28d9",
            t("Geçişli", "Transition"),
            t("SDDM -> masaüstü", "SDDM to desktop"),
        ),
        (
            SolarWallpaperMode::Loop,
            "media-playlist-repeat-symbolic",
            "#10b981",
            "#047857",
            t("Canlı Döngü", "Live Loop"),
            t("Sürekli akışkan", "Continuous motion"),
        ),
    ];

    let selected_mode = Rc::new(Cell::new(swp.mode));
    let mode_rings: Rc<RefCell<Vec<(SolarWallpaperMode, Rc<Cell<bool>>, gtk4::glib::WeakRef<DrawingArea>)>>> =
        Rc::new(RefCell::new(Vec::new()));

    for (mode, icon_name, top_hex, bot_hex, title, desc) in modes {
        let btn = Button::new();
        btn.add_css_class("v2-mode-col");
        let v = GtkBox::new(Orientation::Vertical, 6);
        v.set_halign(Align::Center);

        let ic = pack_mode_tile_icon(icon_name, top_hex, bot_hex, 36);
        v.append(&ic);

        let tl = Label::new(Some(title));
        tl.add_css_class("v2-row-title");
        v.append(&tl);

        let dl = Label::new(Some(desc));
        dl.add_css_class("v2-row-sub");
        v.append(&dl);

        let is_act = Rc::new(Cell::new(mode == swp.mode));
        let ring = hollow_radio_ring(is_act.clone(), ctx.accent_rgb.clone(), ctx.is_light.clone());
        ring.set_margin_top(4);
        v.append(&ring);
        btn.set_child(Some(&v));

        mode_rings.borrow_mut().push((mode, is_act, ring.downgrade()));

        let rings_c = mode_rings.clone();
        let sel_c = selected_mode.clone();
        let cloud = ctx.fluid_cloud.clone();
        let st_c = status_lbl.clone();
        btn.connect_clicked(move |_| {
            sel_c.set(mode);
            for (m, cell, daw) in rings_c.borrow().iter() {
                cell.set(*m == mode);
                if let Some(da) = daw.upgrade() {
                    da.queue_draw();
                }
            }
            set_status_pill(
                &st_c,
                t("SolarWallpaper uygulanıyor...", "Applying SolarWallpaper..."),
                "accent",
            );
            let cloud_done = cloud.clone();
            let st_done = st_c.clone();
            run_async(
                move || crate::solar_wallpaper::apply_solar_wallpaper_mode(mode, None),
                move |res| match res {
                    Ok(_) => {
                        set_status_pill(&st_done, t("Mod uygulandı", "Mode applied"), "ok");
                        cloud_done.widget().set_visible(true);
                        cloud_done.pulse(
                            t("SolarWallpaper modu güncellendi", "SolarWallpaper mode updated"),
                            FluidCloudTone::Success,
                            false,
                        );
                    }
                    Err(e) => {
                        set_status_pill(&st_done, &e.to_string(), "warn");
                    }
                },
            );
        });
        mode_card.append(&btn);
    }
    col.append(&mode_card);

    // Built-in SolarWallpaper Asset Catalog
    col.append(&section_label(t("Yerleşik canlı duvar kağıtları", "Built-in live wallpapers")));

    let builtins = crate::solar_wallpaper::list_builtin_solarwallpapers();
    let mut asset_card = GroupedCard::new();
    if builtins.is_empty() {
        let (empty_row, _) = row_action(
            None,
            t("Yerleşik paket bulunamadı", "No built-in packs found"),
            Some(&swp.video_path),
            t("Durdur", "Stop"),
            false,
            {
                let cloud = ctx.fluid_cloud.clone();
                move |_| {
                    crate::solar_wallpaper::stop_loop_daemon();
                    cloud.widget().set_visible(true);
                    cloud.pulse(
                        t("Canlı duvar kağıdı durduruldu", "Live wallpaper stopped"),
                        FluidCloudTone::Info,
                        false,
                    );
                }
            },
        );
        asset_card.add_row(&empty_row, false);
    } else {
        let is_en = ui_lang().is_en();
        let names: Vec<String> = builtins
            .iter()
            .map(|b| {
                if is_en {
                    b.title_en.clone()
                } else {
                    b.title_tr.clone()
                }
            })
            .collect();
        let paths: Vec<String> = builtins.iter().map(|b| b.video_path.clone()).collect();
        let cur_idx = paths
            .iter()
            .position(|p| p == &swp.video_path)
            .unwrap_or(0);

        let (pick_btn, _, _) = row_picker(
            Some(RowIcon {
                icon_name: "video-x-generic-symbolic",
                top_hex: "#a855f7",
                bottom_hex: "#6d28d9",
            }),
            t("Aktif sahne", "Active scene"),
            Some(t(
                "Shader veya video döngüsü seçin",
                "Select a shader or video loop scene",
            )),
            names,
            cur_idx,
            ctx.accent_rgb.clone(),
            ctx.is_light.clone(),
            {
                let paths_c = paths;
                let sel_mode = selected_mode.clone();
                let st_c = status_lbl.clone();
                let cloud = ctx.fluid_cloud.clone();
                move |idx, title| {
                    if let Some(vp) = paths_c.get(idx).cloned() {
                        let mode = sel_mode.get();
                        let t_name = title.to_string();
                        let st_done = st_c.clone();
                        let cloud_done = cloud.clone();
                        set_status_pill(
                            &st_c,
                            &format!("{}...", t("Sahne yükleniyor", "Loading scene")),
                            "accent",
                        );
                        run_async(
                            move || {
                                crate::solar_wallpaper::apply_solar_wallpaper_mode(
                                    mode,
                                    Some(&vp),
                                )
                            },
                            move |res| match res {
                                Ok(_) => {
                                    set_status_pill(
                                        &st_done,
                                        &format!("{} {}", t_name, t("etkin", "active")),
                                        "ok",
                                    );
                                    cloud_done.widget().set_visible(true);
                                    cloud_done.pulse(
                                        &format!("{} {}", t_name, t("uygulandı", "applied")),
                                        FluidCloudTone::Success,
                                        false,
                                    );
                                }
                                Err(e) => set_status_pill(&st_done, &e.to_string(), "warn"),
                            },
                        );
                    }
                }
            },
        );
        asset_card.add_row(&pick_btn, true);
    }

    let (pause_row, _) = row_switch(
        None,
        t(
            "Tam ekran uygulamalarda otomatik duraklat",
            "Auto-pause when fullscreen apps run",
        ),
        Some(t(
            "Oyun ve video oynatırken GPU kaynağını serbest bırakır",
            "Frees GPU resources during games and fullscreen video",
        )),
        swp.pause_on_fullscreen,
        |on| {
            let _ = SolarConfig::update(|c| {
                c.solar_wallpaper.pause_on_fullscreen = on;
            });
        },
    );
    asset_card.add_row(&pause_row, false);

    let (sddm_frame_row, _) = row_switch(
        None,
        t(
            "İlk kareyi SDDM giriş ekranına aktar",
            "Sync first frame to SDDM login screen",
        ),
        Some(t(
            "Oturum açılışında pürüzsüz giriş geçişi oluşturur",
            "Creates seamless login-to-desktop visual continuity",
        )),
        swp.sync_sddm_first_frame,
        |on| {
            let _ = SolarConfig::update(|c| {
                c.solar_wallpaper.sync_sddm_first_frame = on;
            });
        },
    );
    asset_card.add_row(&sddm_frame_row, false);

    let (stop_row, _) = row_action(
        None,
        t("Döngü servisini yönet", "Manage live loop daemon"),
        Some(t(
            "Arka plan canlı duvar kağıdı işlemini hemen durdur",
            "Immediately stop the background live wallpaper daemon",
        )),
        t("Döngüyü durdur", "Stop loop"),
        false,
        {
            let cloud = ctx.fluid_cloud.clone();
            let st_c = status_lbl.clone();
            let sel_c = selected_mode.clone();
            let rings_c = mode_rings.clone();
            move |_| {
                crate::solar_wallpaper::stop_loop_daemon();
                let _ = SolarConfig::update(|c| {
                    c.solar_wallpaper.mode = SolarWallpaperMode::Static;
                });
                sel_c.set(SolarWallpaperMode::Static);
                for (m, cell, daw) in rings_c.borrow().iter() {
                    cell.set(*m == SolarWallpaperMode::Static);
                    if let Some(da) = daw.upgrade() {
                        da.queue_draw();
                    }
                }
                set_status_pill(
                    &st_c,
                    t("Canlı döngü durduruldu", "Live loop stopped"),
                    "ok",
                );
                cloud.widget().set_visible(true);
                cloud.pulse(
                    t("SolarWallpaper durduruldu", "SolarWallpaper stopped"),
                    FluidCloudTone::Info,
                    false,
                );
            }
        },
    );
    asset_card.add_row(&stop_row, false);

    col.append(&asset_card.into_widget());
    col.append(&status_lbl);
    scroll
}

// ==============================================================================
// 3. SDDM CUSTOMIZATION (`sddm`)
// ==============================================================================

pub fn build_sddm_page(ctx: &PageCtx) -> ScrolledWindow {
    let (scroll, col) = page_canvas(
        ctx,
        t("SDDM Özelleştirme", "SDDM Customization"),
        t(
            "Pixie giriş ekranı duvar kağıdı, saat biçimi, vurgu rengi ve imleç ayarları",
            "Pixie login screen backdrop, clock format, accent color, and cursor settings",
        ),
    );

    let username = std::env::var("USER").unwrap_or_else(|_| "liveuser".to_string());
    let state = Rc::new(RefCell::new(crate::settings_gui::load_current_sddm_state(
        &username,
    )));
    let st_lbl = status_pill("");

    col.append(&section_label(t("Giriş ekranı görünümü", "Login screen appearance")));

    let mut card = GroupedCard::new();

    // Sync active desktop wallpaper directly to SDDM
    let (sync_wp_row, _) = row_action(
        Some(RowIcon {
            icon_name: "preferences-desktop-wallpaper-symbolic",
            top_hex: "#38bdf8",
            bottom_hex: "#0284c7",
        }),
        t("Masaüstü duvar kağıdını SDDM'e uygula", "Apply desktop wallpaper to SDDM"),
        Some(t(
            "Yönetici onayıyla Pixie giriş arka planını günceller",
            "Updates Pixie login backdrop with administrator approval",
        )),
        t("Eşitle", "Sync now"),
        true,
        {
            let st_c = st_lbl.clone();
            let cloud = ctx.fluid_cloud.clone();
            move |_| {
                let wp = crate::wallpaper::current_effective_wallpaper();
                if wp.is_empty() {
                    set_status_pill(
                        &st_c,
                        t("Aktif duvar kağıdı bulunamadı", "No active wallpaper found"),
                        "warn",
                    );
                    return;
                }
                set_status_pill(
                    &st_c,
                    t("SDDM güncelleniyor...", "Updating SDDM..."),
                    "accent",
                );
                let st_done = st_c.clone();
                let cloud_done = cloud.clone();
                crate::settings_gui::run_sddm_customize_async(
                    vec!["--set-background".to_string(), wp],
                    move |res| match res {
                        Ok(()) => {
                            set_status_pill(
                                &st_done,
                                t("SDDM arka planı güncellendi", "SDDM backdrop updated"),
                                "ok",
                            );
                            cloud_done.widget().set_visible(true);
                            cloud_done.pulse(
                                t("SDDM duvar kağıdı eşitlendi", "SDDM wallpaper synced"),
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
    card.add_row(&sync_wp_row, true);

    let init_24h = if state.borrow().use_24h_clock { 0 } else { 1 };
    let (clock_fmt_row, _) = row_segmented(
        Some(RowIcon {
            icon_name: "preferences-system-time-symbolic",
            top_hex: "#f59e0b",
            bottom_hex: "#b45309",
        }),
        t("Giriş ekranı saat biçimi", "Login clock format"),
        None,
        &[t("24 Saat", "24-hour"), t("12 Saat", "12-hour")],
        init_24h,
        {
            let st = state.clone();
            move |idx| {
                st.borrow_mut().use_24h_clock = idx == 0;
            }
        },
    );
    card.add_row(&clock_fmt_row, true);

    let clock_styles = vec![
        "classic".to_string(),
        "dynamic".to_string(),
        "small".to_string(),
        "overlap".to_string(),
    ];
    let cur_cs = clock_styles
        .iter()
        .position(|s| s == &state.borrow().clock_style)
        .unwrap_or(0);
    let (style_btn, _, _) = row_picker(
        None,
        t("Saat stili", "Clock typography style"),
        Some(t(
            "Pixie SDDM büyük saat tasarımı",
            "Pixie SDDM display clock style",
        )),
        vec![
            t("Klasik", "Classic").to_string(),
            t("Dinamik", "Dynamic").to_string(),
            t("Minimal", "Minimal").to_string(),
            t("Katmanlı", "Overlap").to_string(),
        ],
        cur_cs,
        ctx.accent_rgb.clone(),
        ctx.is_light.clone(),
        {
            let st = state.clone();
            let raw = clock_styles;
            move |idx, _| {
                if let Some(s) = raw.get(idx) {
                    st.borrow_mut().clock_style = s.clone();
                }
            }
        },
    );
    card.add_row(&style_btn, false);

    let (auto_col_row, _) = row_switch(
        None,
        t("Otomatik duvar kağıdı rengi", "Auto wallpaper accent"),
        Some(t(
            "Vurgu rengini giriş arka planından türetir",
            "Derives accent tint from login wallpaper",
        )),
        state.borrow().auto_color,
        {
            let st = state.clone();
            move |on| {
                st.borrow_mut().auto_color = on;
            }
        },
    );
    card.add_row(&auto_col_row, false);

    // Cursor selector for SDDM
    let cursors = crate::settings_gui::discover_system_cursor_themes();
    if !cursors.is_empty() {
        let cur_idx = cursors
            .iter()
            .position(|c| c == &state.borrow().cursor_theme)
            .unwrap_or(0);
        let (cur_btn, _, _) = row_picker(
            None,
            t("SDDM imleç teması", "SDDM cursor theme"),
            None,
            cursors.clone(),
            cur_idx,
            ctx.accent_rgb.clone(),
            ctx.is_light.clone(),
            {
                let st = state.clone();
                move |_, val| {
                    st.borrow_mut().cursor_theme = val.to_string();
                }
            },
        );
        card.add_row(&cur_btn, false);
    }

    let (apply_row, _) = row_action(
        None,
        t("SDDM yapılandırmasını kaydet", "Save SDDM configuration"),
        Some(t(
            "Değişiklikleri /usr/share/sddm/themes/pixie altına uygular",
            "Writes configuration to /usr/share/sddm/themes/pixie via Polkit",
        )),
        t("Uygula", "Apply"),
        true,
        {
            let st = state.clone();
            let st_c = st_lbl.clone();
            let cloud = ctx.fluid_cloud.clone();
            move |_| {
                let s = st.borrow().clone();
                let cursor_theme_opt = if s.cursor_theme.trim().is_empty() {
                    None
                } else {
                    Some(s.cursor_theme.as_str())
                };
                // Helper accepts strictly 24 | 32 | 48
                let cursor_size_str = match s.cursor_size {
                    ..=28 => "24",
                    29..=40 => "32",
                    _ => "48",
                };
                let args = crate::clock_preview_ui::build_sddm_options_args(
                    &s.clock_style,
                    Some(s.use_24h_clock),
                    Some(s.auto_color),
                    cursor_theme_opt,
                    cursor_theme_opt.map(|_| cursor_size_str),
                    &crate::clock_preview_ui::ClockFontAction::Keep,
                );
                set_status_pill(
                    &st_c,
                    t("Yönetici onayı bekleniyor...", "Awaiting authorization..."),
                    "accent",
                );
                let st_done = st_c.clone();
                let cloud_done = cloud.clone();
                crate::settings_gui::run_sddm_customize_async(args, move |res| match res {
                    Ok(()) => {
                        set_status_pill(
                            &st_done,
                            t("SDDM ayarları uygulandı", "SDDM settings applied"),
                            "ok",
                        );
                        cloud_done.widget().set_visible(true);
                        cloud_done.pulse(
                            t("SDDM özelleştirmesi kaydedildi", "SDDM customization saved"),
                            FluidCloudTone::Success,
                            false,
                        );
                    }
                    Err(e) => set_status_pill(&st_done, &e, "warn"),
                });
            }
        },
    );
    card.add_row(&apply_row, false);

    col.append(&card.into_widget());
    col.append(&st_lbl);
    scroll
}
