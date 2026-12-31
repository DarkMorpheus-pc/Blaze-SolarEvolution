// ==============================================================================
// SolarUI Settings v2 — Shell & Lock/Motion Pages
// 1. Desktop Shell (Visual Engine Selector + We10X + Surface Providers)
// 2. Caelestia Fine Settings
// 3. Noctalia Bar Fine Settings
// 4. Lock & Motion (OriginOS 6 Editorial Banner + Lock Clock Styles + Test Lock)
// ==============================================================================

use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, DrawingArea, Grid, Label, Orientation, Overlay, ScrolledWindow,
};
use solar_common::{t, ShellEngine, SolarConfig, SurfaceProvider};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::living_flow::FluidCloudTone;
use crate::settings_v2::components::{
    corner_check_badge, motion_editorial_banner, pack_mode_tile_icon, row_action, row_picker,
    row_segmented, row_slider, row_switch, run_async, section_label, GroupedCard, RowIcon,
};
use crate::settings_v2::pages::{page_canvas, set_status_pill, status_pill, PageCtx};
use crate::shell_settings_sync::{
    load_caelestia_settings, load_noctalia_settings, save_caelestia_settings,
    save_noctalia_settings,
};

// ==============================================================================
// 1. DESKTOP SHELL (`shell`)
// ==============================================================================

pub fn build_shell_page(ctx: &PageCtx) -> ScrolledWindow {
    let (scroll, col) = page_canvas(
        ctx,
        t("Masaüstü kabuğu", "Desktop shell"),
        t(
            "Anlık kabuk motoru geçişi, We10X klasik masaüstü ve modüler yüzey sağlayıcıları",
            "Live desktop shell engine switcher, We10X classic desktop, and surface providers",
        ),
    );

    let cfg = SolarConfig::load();
    let st_lbl = status_pill("");

    // Visual Desktop Shell Engine Grid (OriginOS 6 choice tiles with corner check)
    col.append(&section_label(t("Aktif kabuk motoru", "Active shell engine")));

    let engines: Vec<(ShellEngine, &str, &str, &str, &str)> = {
        let mut v = vec![
            (
                ShellEngine::Noctalia,
                "Noctalia",
                t("Modern cam bar & bildirimler", "Modern frosted bar & OSD"),
                "#64748b",
                "#334155",
            ),
            (
                ShellEngine::Caelestia,
                "Caelestia",
                t("Zengin kontrol paneli & başlatıcı", "Rich dashboard & launcher"),
                "#c084fc",
                "#7e22ce",
            ),
            (
                ShellEngine::End4Pc,
                "end4-pC",
                t("Material 3 dinamik üst çubuk", "Material 3 dynamic topbar"),
                "#38bdf8",
                "#0369a1",
            ),
            (
                ShellEngine::IiP3drovfx,
                "ii-p3drovfx",
                t("Material 3 + ada & canlı widgetlar", "Material 3 + island & live widgets"),
                "#f43f5e",
                "#be123c",
            ),
            (
                ShellEngine::We10x,
                "We10X",
                t("Klasik Windows 10 masaüstü", "Classic Windows 10 desktop"),
                "#3b82f6",
                "#1d4ed8",
            ),
        ];
        if cfg.shell.experimental_features {
            v.push((
                ShellEngine::SolarNative,
                "Solar Native (Beta)",
                t("Saf Rust/GPU yerel kabuk", "Pure Rust/GPU native shell"),
                "#f97316",
                "#c2410c",
            ));
        }
        v
    };

    let grid = Grid::new();
    grid.set_row_spacing(12);
    grid.set_column_spacing(12);
    grid.set_column_homogeneous(true);

    let tile_states: Rc<
        RefCell<Vec<(ShellEngine, gtk4::glib::WeakRef<Button>, Rc<Cell<bool>>, gtk4::glib::WeakRef<DrawingArea>)>>,
    > = Rc::new(RefCell::new(Vec::new()));
    let mut tile_btns: Vec<(ShellEngine, Button)> = Vec::new();

    for (idx, (eng, name, desc, c1, c2)) in engines.iter().copied().enumerate() {
        let is_act = Rc::new(Cell::new(eng == cfg.shell.engine));
        let btn = Button::new();
        btn.add_css_class("v2-choice-card");
        if is_act.get() {
            btn.add_css_class("v2-choice-active");
        }

        let ov = Overlay::new();
        let h = GtkBox::new(Orientation::Horizontal, 12);
        h.set_margin_top(4);
        h.set_margin_bottom(4);
        h.append(&pack_mode_tile_icon("user-desktop-symbolic", c1, c2, 36));

        let v = GtkBox::new(Orientation::Vertical, 2);
        v.set_hexpand(true);
        v.set_valign(Align::Center);
        let nl = Label::new(Some(name));
        nl.add_css_class("v2-row-title");
        nl.set_halign(Align::Start);
        v.append(&nl);
        let dl = Label::new(Some(desc));
        dl.add_css_class("v2-row-sub");
        dl.set_halign(Align::Start);
        dl.set_wrap(true);
        dl.set_xalign(0.0);
        v.append(&dl);
        h.append(&v);

        ov.set_child(Some(&h));
        let badge = corner_check_badge(is_act.clone(), ctx.accent_rgb.clone());
        ov.add_overlay(&badge);
        btn.set_child(Some(&ov));

        tile_states
            .borrow_mut()
            .push((eng, btn.downgrade(), is_act, badge.downgrade()));
        tile_btns.push((eng, btn.clone()));
        grid.attach(&btn, (idx % 2) as i32, (idx / 2) as i32, 1, 1);
    }

    for (eng, btn) in tile_btns {
        let all = tile_states.clone();
        let st_c = st_lbl.clone();
        let cloud = ctx.fluid_cloud.clone();
        btn.connect_clicked(move |_| {
            for (e, bw, c, badge_w) in all.borrow().iter() {
                let on = *e == eng;
                c.set(on);
                if let Some(b) = bw.upgrade() {
                    if on {
                        b.add_css_class("v2-choice-active");
                    } else {
                        b.remove_css_class("v2-choice-active");
                    }
                }
                if let Some(badge) = badge_w.upgrade() {
                    badge.queue_draw();
                }
            }
            set_status_pill(
                &st_c,
                &format!("{} {}...", eng.as_str(), t("başlatılıyor", "switching")),
                "accent",
            );
            let st_done = st_c.clone();
            let cloud_done = cloud.clone();
            run_async(
                move || {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|e| e.to_string())?;
                    rt.block_on(async {
                        crate::switcher::SolarShellSwitcher::new()
                            .switch_engine(eng)
                            .await
                            .map_err(|e| e.to_string())
                    })
                },
                move |res| match res {
                    Ok(()) => {
                        set_status_pill(
                            &st_done,
                            &format!("{} {}", eng.as_str(), t("aktif edildi", "activated")),
                            "ok",
                        );
                        cloud_done.widget().set_visible(true);
                        cloud_done.pulse(
                            &format!("{} {}", eng.as_str(), t("aktif", "active")),
                            FluidCloudTone::Success,
                            false,
                        );
                    }
                    Err(e) => set_status_pill(&st_done, &e, "warn"),
                },
            );
        });
    }

    col.append(&grid);
    col.append(&st_lbl);

    // Surface Providers Grouped Card
    col.append(&section_label(t("Bileşen sağlayıcıları", "Surface providers")));
    let mut prov_card = GroupedCard::new();

    let providers = [
        SurfaceProvider::Noctalia,
        SurfaceProvider::Caelestia,
        SurfaceProvider::End4Pc,
        SurfaceProvider::IiP3drovfx,
        SurfaceProvider::We10x,
        SurfaceProvider::SolarUI,
    ];
    let prov_labels: Vec<String> = providers
        .iter()
        .map(|p| match p {
            SurfaceProvider::Noctalia => "Noctalia".to_string(),
            SurfaceProvider::Caelestia => "Caelestia".to_string(),
            SurfaceProvider::End4Pc => "end4-pC".to_string(),
            SurfaceProvider::We10x => "We10X".to_string(),
            SurfaceProvider::SolarUI => "SolarUI".to_string(),
            SurfaceProvider::IiP3drovfx => "ii-p3drovfx".to_string(),
        })
        .collect();

    let add_provider_row = |card: &mut GroupedCard,
                            title: &str,
                            current: SurfaceProvider,
                            setter: fn(&mut SolarConfig, SurfaceProvider)| {
        let cur_idx = providers.iter().position(|p| *p == current).unwrap_or(0);
        let (btn, _, _) = row_picker(
            None,
            title,
            None,
            prov_labels.clone(),
            cur_idx,
            ctx.accent_rgb.clone(),
            ctx.is_light.clone(),
            move |idx, _| {
                if let Some(&p) = providers.get(idx) {
                    let _ = SolarConfig::update(|c| setter(c, p));
                }
            },
        );
        card.add_row(&btn, false);
    };

    add_provider_row(
        &mut prov_card,
        t("Uygulama başlatıcı", "App launcher"),
        cfg.shell.launcher_provider,
        |c, p| c.shell.launcher_provider = p,
    );
    add_provider_row(
        &mut prov_card,
        t("Kontrol paneli", "Dashboard"),
        cfg.shell.dashboard_provider,
        |c, p| c.shell.dashboard_provider = p,
    );
    add_provider_row(
        &mut prov_card,
        t("Üst / alt çubuk", "System bar"),
        cfg.shell.bar_provider,
        |c, p| c.shell.bar_provider = p,
    );
    add_provider_row(
        &mut prov_card,
        t("Bildirim merkezi", "Notifications"),
        cfg.shell.notifications_provider,
        |c, p| c.shell.notifications_provider = p,
    );

    let (snd_row, _) = row_switch(
        None,
        t("Kabuk geçiş sesi", "Shell transition sound"),
        Some(t(
            "Kabuk değiştirirken hafif akustik geçiş darbesi çalar",
            "Plays a subtle low-pass acoustic pulse when switching shells",
        )),
        cfg.shell.transition_sound,
        |on| {
            let _ = SolarConfig::update(|c| c.shell.transition_sound = on);
        },
    );
    prov_card.add_row(&snd_row, false);

    let (exp_row, _) = row_switch(
        None,
        t("Deneysel kabuk motorları", "Experimental shell engines"),
        Some(t(
            "Beta aşamasındaki Solar Native Rust kabuğunu açar",
            "Unlocks beta Solar Native pure-Rust shell option",
        )),
        cfg.shell.experimental_features,
        |on| {
            let _ = SolarConfig::update(|c| c.shell.experimental_features = on);
        },
    );
    prov_card.add_row(&exp_row, false);

    col.append(&prov_card.into_widget());

    // We10X Fine Customization Grouped Card (with live `solar-shell we10x-config` IPC reload)
    fn spawn_we10x_cfg(subcmd: &str, val: &str) {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe)
                .args(["we10x-config", subcmd, val])
                .spawn();
        }
    }

    col.append(&section_label(t("We10X masaüstü ince ayarları", "We10X desktop preferences")));
    let mut w10_card = GroupedCard::new();

    let w10_theme_idx = if cfg.shell.we10x_theme_mode == "light" { 1 } else { 0 };
    let (w10_th, _) = row_segmented(
        None,
        t("We10X görünüm modu", "We10X color mode"),
        None,
        &[t("Koyu", "Dark"), t("Açık", "Light")],
        w10_theme_idx,
        |idx| {
            let m = if idx == 1 { "light" } else { "dark" };
            let _ = SolarConfig::update(|c| c.shell.we10x_theme_mode = m.to_string());
            spawn_we10x_cfg("set-theme", m);
        },
    );
    w10_card.add_row(&w10_th, false);

    let (w10_icons, _) = row_switch(
        None,
        t("Masaüstü simgeleri", "Desktop icons"),
        None,
        cfg.shell.we10x_desktop_icons,
        |on| {
            let _ = SolarConfig::update(|c| c.shell.we10x_desktop_icons = on);
            spawn_we10x_cfg("set-desktop-icons", if on { "true" } else { "false" });
        },
    );
    w10_card.add_row(&w10_icons, false);

    let (w10_op, _, _) = row_slider(
        None,
        t("We10X görev çubuğu opaklığı", "We10X taskbar opacity"),
        None,
        50.0,
        100.0,
        5.0,
        cfg.shell.we10x_taskbar_opacity_pct as f64,
        |v| format!("{}%", v.round() as u8),
        |v| {
            let pct = (v.round() as u8).clamp(50, 100);
            let _ = SolarConfig::update(|c| c.shell.we10x_taskbar_opacity_pct = pct);
            spawn_we10x_cfg("set-opacity", &pct.to_string());
        },
    );
    w10_card.add_row(&w10_op, false);

    let (w10_24h, _) = row_switch(
        None,
        t("24 saat biçimi", "24-hour clock"),
        None,
        cfg.shell.we10x_clock_24h,
        |on| {
            let _ = SolarConfig::update(|c| c.shell.we10x_clock_24h = on);
            spawn_we10x_cfg("set-clock-24h", if on { "true" } else { "false" });
        },
    );
    w10_card.add_row(&w10_24h, false);

    col.append(&w10_card.into_widget());
    scroll
}

// ==============================================================================
// 2. CAELESTIA (`caelestia`)
// ==============================================================================

pub fn build_caelestia_page(ctx: &PageCtx) -> ScrolledWindow {
    let (scroll, col) = page_canvas(
        ctx,
        "Caelestia",
        t(
            "Caelestia kabuk çubuğu yerleşimi, saydamlık ve kontrol paneli modülleri",
            "Caelestia shell bar placement, transparency, and dashboard modules",
        ),
    );

    let state = Rc::new(RefCell::new(load_caelestia_settings()));
    let cur = state.borrow().clone();

    col.append(&section_label(t("Çubuk ve yüzeyler", "Bar & surfaces")));
    let mut card = GroupedCard::new();

    let (pos_row, _) = row_segmented(
        Some(RowIcon {
            icon_name: "view-grid-symbolic",
            top_hex: "#c084fc",
            bottom_hex: "#9333ea",
        }),
        t("Çubuk konumu", "Bar position"),
        None,
        &[t("Üst", "Top"), t("Alt", "Bottom")],
        if cur.bar_bottom { 1 } else { 0 },
        {
            let st = state.clone();
            let cloud = ctx.fluid_cloud.clone();
            move |idx| {
                let mut s = st.borrow_mut();
                s.bar_bottom = idx == 1;
                let _ = save_caelestia_settings(&s);
                cloud.widget().set_visible(true);
                cloud.pulse(
                    t("Caelestia güncellendi", "Caelestia updated"),
                    FluidCloudTone::Success,
                    false,
                );
            }
        },
    );
    card.add_row(&pos_row, true);

    let (pers_row, _) = row_switch(
        None,
        t("Sabit görünür çubuk", "Persistent visible bar"),
        Some(t(
            "Otomatik gizlenme yerine çubuğu sürekli görünür tutar",
            "Keeps bar persistently visible instead of auto-hiding",
        )),
        cur.bar_persistent,
        {
            let st = state.clone();
            move |on| {
                let mut s = st.borrow_mut();
                s.bar_persistent = on;
                let _ = save_caelestia_settings(&s);
            }
        },
    );
    card.add_row(&pers_row, false);

    let (dash_row, _) = row_switch(
        None,
        t("Kontrol paneli (Dashboard)", "Dashboard module"),
        None,
        cur.show_dashboard,
        {
            let st = state.clone();
            move |on| {
                let mut s = st.borrow_mut();
                s.show_dashboard = on;
                let _ = save_caelestia_settings(&s);
            }
        },
    );
    card.add_row(&dash_row, false);

    let (lnch_row, _) = row_switch(
        None,
        t("Uygulama başlatıcı", "App launcher module"),
        None,
        cur.show_launcher,
        {
            let st = state.clone();
            move |on| {
                let mut s = st.borrow_mut();
                s.show_launcher = on;
                let _ = save_caelestia_settings(&s);
            }
        },
    );
    card.add_row(&lnch_row, false);

    let (tr_row, _) = row_switch(
        None,
        t("Yarı saydamlık", "Surface transparency"),
        None,
        cur.transparency_enabled,
        {
            let st = state.clone();
            move |on| {
                let mut s = st.borrow_mut();
                s.transparency_enabled = on;
                let _ = save_caelestia_settings(&s);
            }
        },
    );
    card.add_row(&tr_row, false);

    let (op_row, _, _) = row_slider(
        None,
        t("Saydamlık tabanı", "Base opacity"),
        None,
        0.45,
        1.0,
        0.05,
        cur.transparency_base.clamp(0.45, 1.0),
        |v| format!("{:.0}%", v * 100.0),
        {
            let st = state.clone();
            move |v| {
                let mut s = st.borrow_mut();
                s.transparency_base = v.clamp(0.45, 1.0);
                let _ = save_caelestia_settings(&s);
            }
        },
    );
    card.add_row(&op_row, false);

    col.append(&card.into_widget());
    scroll
}

// ==============================================================================
// 3. NOCTALIA BAR (`noctalia`)
// ==============================================================================

pub fn build_noctalia_page(ctx: &PageCtx) -> ScrolledWindow {
    let (scroll, col) = page_canvas(
        ctx,
        "Noctalia Bar",
        t(
            "Noctalia üst/alt sistem çubuğu yoğunluğu, yüzen kapsül ve ses görselleştiricisi",
            "Noctalia bar density, floating capsule style, and audio visualizer",
        ),
    );

    let state = Rc::new(RefCell::new(load_noctalia_settings()));
    let cur = state.borrow().clone();

    col.append(&section_label(t("Çubuk yerleşimi ve görünüm", "Bar layout & visuals")));
    let mut card = GroupedCard::new();

    fn reload_noctalia_bar() {
        let _ = std::process::Command::new("noctalia")
            .args(["msg", "reload"])
            .spawn();
    }

    let pos_idx = if cur.bar_position == "bottom" { 1 } else { 0 };
    let (pos_row, _) = row_segmented(
        Some(RowIcon {
            icon_name: "weather-clear-night-symbolic",
            top_hex: "#64748b",
            bottom_hex: "#334155",
        }),
        t("Çubuk konumu", "Bar position"),
        None,
        &[t("Üst", "Top"), t("Alt", "Bottom")],
        pos_idx,
        {
            let st = state.clone();
            let cloud = ctx.fluid_cloud.clone();
            move |idx| {
                let mut s = st.borrow_mut();
                s.bar_position = if idx == 1 { "bottom" } else { "top" }.to_string();
                let _ = save_noctalia_settings(&s);
                reload_noctalia_bar();
                cloud.widget().set_visible(true);
                cloud.pulse(
                    t("Noctalia Bar güncellendi", "Noctalia Bar updated"),
                    FluidCloudTone::Success,
                    false,
                );
            }
        },
    );
    card.add_row(&pos_row, true);

    let (flt_row, _) = row_switch(
        None,
        t("Yüzen kapsül çubuk", "Floating capsule bar"),
        Some(t(
            "Kenarlardan ayrık modern yüzen cam bar görünümü",
            "Detached floating pill bar with soft breathing margins",
        )),
        cur.bar_floating,
        {
            let st = state.clone();
            move |on| {
                let mut s = st.borrow_mut();
                s.bar_floating = on;
                let _ = save_noctalia_settings(&s);
                reload_noctalia_bar();
            }
        },
    );
    card.add_row(&flt_row, false);

    let dens_idx = if cur.bar_density == "compact" { 0 } else { 1 };
    let (dens_row, _) = row_segmented(
        None,
        t("Çubuk yoğunluğu", "Bar density"),
        None,
        &[t("Kompakt", "Compact"), t("Varsayılan", "Default")],
        dens_idx,
        {
            let st = state.clone();
            move |idx| {
                let mut s = st.borrow_mut();
                s.bar_density = if idx == 0 { "compact" } else { "default" }.to_string();
                let _ = save_noctalia_settings(&s);
                reload_noctalia_bar();
            }
        },
    );
    card.add_row(&dens_row, false);

    let (op_row, _, _) = row_slider(
        None,
        t("Arka plan opaklığı", "Background opacity"),
        None,
        0.40,
        1.0,
        0.05,
        cur.background_opacity.clamp(0.40, 1.0),
        |v| format!("{:.0}%", v * 100.0),
        {
            let st = state.clone();
            move |v| {
                let mut s = st.borrow_mut();
                s.background_opacity = v.clamp(0.40, 1.0);
                let _ = save_noctalia_settings(&s);
                reload_noctalia_bar();
            }
        },
    );
    card.add_row(&op_row, false);

    let (vis_row, _) = row_switch(
        None,
        t("Medya ses görselleştiricisi", "Audio visualizer"),
        None,
        cur.visualizer_enabled,
        {
            let st = state.clone();
            move |on| {
                let mut s = st.borrow_mut();
                s.visualizer_enabled = on;
                let _ = save_noctalia_settings(&s);
                reload_noctalia_bar();
            }
        },
    );
    card.add_row(&vis_row, false);

    let (ws_row, _) = row_switch(
        None,
        t("Çalışma alanı etiketleri", "Workspace labels"),
        None,
        cur.workspace_labels,
        {
            let st = state.clone();
            move |on| {
                let mut s = st.borrow_mut();
                s.workspace_labels = on;
                let _ = save_noctalia_settings(&s);
                reload_noctalia_bar();
            }
        },
    );
    card.add_row(&ws_row, false);

    col.append(&card.into_widget());
    scroll
}

// ==============================================================================
// 4. LOCK & MOTION (`lock_motion`)
// ==============================================================================

pub fn build_lock_motion_page(ctx: &PageCtx) -> ScrolledWindow {
    let (scroll, col) = page_canvas(
        ctx,
        t("Kilit & Hareket", "Lock & Motion"),
        t(
            "Birleşik Blaze kilit ekranı, kilit saat stili, uyku koruması ve görsel hareket tercihleri",
            "Unified Blaze lock screen, lock clock typography, sleep security, and visual motion",
        ),
    );

    let cfg = SolarConfig::load();
    let lock = cfg.lock.clone();

    // OriginOS 6 Editorial Vector Banner sitting calmly on canvas!
    let banner = motion_editorial_banner(ctx.accent_rgb.clone(), ctx.is_light.clone());
    col.append(&banner);

    col.append(&section_label(t("Kilit ekranı davranışı", "Lock screen behavior")));
    let mut card = GroupedCard::new();

    let style_idx = match lock.style.as_str() {
        "blaze-lock" => 1,
        "native" => 2,
        _ => 0,
    };
    let (eng_row, _) = row_segmented(
        Some(RowIcon {
            icon_name: "system-lock-screen-symbolic",
            top_hex: "#fb7185",
            bottom_hex: "#e11d48",
        }),
        t("Kilit ekranı motoru", "Lock screen engine"),
        None,
        &[
            t("Otomatik", "Auto"),
            "Blaze Lock",
            t("Yerel kabuk", "Native"),
        ],
        style_idx,
        |idx| {
            let v = match idx {
                1 => "blaze-lock",
                2 => "native",
                _ => "auto",
            };
            let _ = SolarConfig::update(|c| c.lock.style = v.to_string());
        },
    );
    card.add_row(&eng_row, true);

    let clock_styles = ["classic", "dynamic", "small", "overlap", "inflate", "puff"];
    let clock_labels = vec![
        t("Klasik", "Classic").to_string(),
        t("Dinamik", "Dynamic").to_string(),
        t("Küçük", "Small").to_string(),
        t("Üst Üste", "Overlap").to_string(),
        t("Kabarık", "Inflate").to_string(),
        t("Yumuşak", "Puff").to_string(),
    ];
    let cur_cs = clock_styles
        .iter()
        .position(|&s| s == lock.clock_style)
        .unwrap_or(0);
    let (clk_btn, _, _) = row_picker(
        None,
        t("Kilit saat tipografisi", "Lock clock typography"),
        Some(t(
            "Kilit ekranı büyük dijital saat stili",
            "Display clock typography shown on the lock screen",
        )),
        clock_labels,
        cur_cs,
        ctx.accent_rgb.clone(),
        ctx.is_light.clone(),
        move |idx, _| {
            if let Some(&st) = clock_styles.get(idx) {
                let _ = SolarConfig::update(|c| c.lock.clock_style = st.to_string());
            }
        },
    );
    card.add_row(&clk_btn, false);

    let (sleep_row, _) = row_switch(
        None,
        t("Uykudan önce kilitle", "Lock before sleep"),
        Some(t(
            "Bilgisayar askıya alınırken oturumu otomatik güvenceye alır",
            "Automatically locks session before suspend",
        )),
        lock.lock_before_sleep,
        |on| {
            let _ = SolarConfig::update(|c| c.lock.lock_before_sleep = on);
        },
    );
    card.add_row(&sleep_row, false);

    let (fp_row, _) = row_switch(
        None,
        t("Parmak izi doğrulama", "Fingerprint unlock"),
        None,
        lock.enable_fingerprint,
        |on| {
            let _ = SolarConfig::update(|c| c.lock.enable_fingerprint = on);
        },
    );
    card.add_row(&fp_row, false);

    let (blur_row, _) = row_switch(
        None,
        t("Kilit arka plan bulanıklığı", "Blur lock wallpaper"),
        None,
        lock.blur_wallpaper,
        |on| {
            let _ = SolarConfig::update(|c| c.lock.blur_wallpaper = on);
        },
    );
    card.add_row(&blur_row, false);

    let (aod_row, _) = row_switch(
        None,
        t("Her Zaman Açık Ekran (AOD)", "Always-On Display (AOD)"),
        Some(t(
            "Kilitliyken düşük parlaklıkta minimal saat gösterir",
            "Shows dim minimal ambient clock while locked",
        )),
        lock.aod_enabled,
        |on| {
            let _ = SolarConfig::update(|c| c.lock.aod_enabled = on);
        },
    );
    card.add_row(&aod_row, false);

    let (test_row, _) = row_action(
        None,
        t("Kilit ekranını şimdi sına", "Test lock screen now"),
        Some(t(
            "Seçili kilit ekranı yapılandırmasını anlık olarak başlatır",
            "Launches configured lock screen immediately",
        )),
        t("Ekranı kilitle", "Lock now"),
        true,
        {
            let cloud = ctx.fluid_cloud.clone();
            move |_| {
                let c = SolarConfig::load();
                let mut cmd = crate::lock_manager::build_blaze_lock_cmd(&c);
                match cmd.spawn() {
                    Ok(_) => {}
                    Err(e) => {
                        cloud.widget().set_visible(true);
                        cloud.pulse(&e.to_string(), FluidCloudTone::Warning, false);
                    }
                }
            }
        },
    );
    card.add_row(&test_row, false);

    col.append(&card.into_widget());
    scroll
}
