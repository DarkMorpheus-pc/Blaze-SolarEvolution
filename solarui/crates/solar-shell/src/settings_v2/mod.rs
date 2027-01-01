// ==============================================================================
// SolarUI Settings v2 — Frameless Two-Pane Desktop Settings Shell
// Built from scratch inspired by Oppo ColorOS 16/17 (Aquamorphic / Living Flow)
// and Vivo OriginOS 5/6 (Light & Shadow Space / Editorial clarity).
// ==============================================================================

pub mod components;
pub mod dot_matrix;
pub mod expressive_art;
pub mod glass_art;
pub mod pages;
pub mod systemui;
pub mod theme;
pub mod theme_expressive;
pub mod theme_glass;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, CenterBox, DrawingArea, Entry, EventControllerFocus,
    EventControllerKey, EventControllerMotion, Image, Label, Orientation, Overlay, Popover,
    PositionType, ScrolledWindow, Stack, StackTransitionType, Widget, Window, WindowHandle,
};
use solar_common::i18n::{set_active_ui_lang, UiLang, UiLanguagePref};
use solar_common::{
    t, BlazeDesignLanguage, BlazeExpressiveScheme, BlazeGlassMaterial, BlazeTitleStyle,
    PerformanceProfile, SolarConfig,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::living_flow::{FluidCloud, FluidCloudTone};
use crate::settings_design::{
    build_settings_search_index, filter_search_items, page_meta, preset_for_quick_mode,
    quick_mode_for_preset, read_blaze_os_version, should_reduce_motion, QuickThemeMode,
    ALL_SETTINGS_PAGES,
};
use components::{
    bare_row_icon, segmented_pill, set_active_design_language, set_active_expressive_context,
    squircle_badge, tonal_icon_badge,
};
use dot_matrix::{dot_matrix_solar_emblem, dot_matrix_wordmark};
use expressive_art::expressive_brand_medallion;
use glass_art::solar_glass_prism_emblem;
use pages::PageCtx;

/// Maps CLI `--tab` aliases (EN & TR) to canonical Settings v2 page IDs.
pub fn resolve_initial_page(initial_tab: Option<&str>) -> &'static str {
    match initial_tab.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("personalize" | "appearance" | "theme" | "wallpaper" | "gorunum" | "tema") => {
            "personalize"
        }
        Some("solarwallpaper" | "live-wallpaper" | "video-wallpaper") => "solarwallpaper",
        Some("sddm" | "login" | "giris") => "sddm",
        Some("display" | "monitor" | "screen" | "ekran") => "display",
        Some("clock" | "pixel-clock" | "saat") => "clock",
        Some("taskbar" | "bar" | "gorev-cubugu") => "taskbar",
        Some("shell" | "desktop" | "we10x" | "kabuk") => "shell",
        Some("caelestia") => "caelestia",
        Some("noctalia") => "noctalia",
        Some("lock" | "lock_motion" | "lock-motion" | "motion" | "kilit") => "lock_motion",
        Some("wifi" | "wi-fi" | "network" | "ag") => "wifi",
        Some("bluetooth" | "bt") => "bluetooth",
        Some("datetime" | "time" | "date" | "tarih") => "datetime",
        Some("performance" | "perf" | "performans") => "perf",
        Some("power" | "battery" | "pil" | "guc" | "thermal") => "power",
        Some("health" | "freeze-guard" | "freeze_guard" | "security" | "saglik") => "health",
        Some("omnibar" | "ai" | "blazeai") => "omnibar",
        Some(
            "magic" | "magic_pointer" | "magic-pointer" | "circle" | "circle-to-search",
        ) => "magic-pointer",
        Some("shortcuts" | "keys" | "keybinds" | "hud" | "kisayollar") => "hud",
        Some("about" | "info" | "system" | "hakkinda") => "about",
        _ => "personalize",
    }
}

/// Invalidates all descendant `GtkDrawingArea` nodes so Cairo emblems, wordmarks,
/// dot-matrix rings/bars, and hollow radio rings repaint immediately when `accent_rgb`
/// or `is_light` changes without requiring a window resize or rebuild.
fn redraw_drawing_areas_recursive(widget: &Widget) {
    if widget.is::<DrawingArea>() {
        widget.queue_draw();
    }
    let mut child = widget.first_child();
    while let Some(c) = child {
        redraw_drawing_areas_recursive(&c);
        child = c.next_sibling();
    }
}

pub fn launch_settings_window() {
    launch_settings_window_with_tab(None);
}

pub fn launch_settings_window_with_tab(initial_tab: Option<&str>) {
    // Ensure Wayland app_id matches desktop entry & Niri window-rules (`solar-settings`)
    glib::set_prgname(Some("solar-settings"));

    let initial_cfg = SolarConfig::load();
    set_active_ui_lang(UiLang::resolve(initial_cfg.ui_language));

    let _ = gtk4::init();

    // Ensure consistent symbolic icon theme resolution across Wayland/Broadway
    if let Some(settings) = gtk4::Settings::default() {
        let icon_theme = solar_common::resolve_system_icon_theme_name(
            &initial_cfg.effective_appearance(),
            |name| {
                std::path::Path::new("/usr/share/icons").join(name).is_dir()
                    || std::env::var("HOME")
                        .map(|h| {
                            std::path::PathBuf::from(h)
                                .join(".local/share/icons")
                                .join(name)
                                .is_dir()
                        })
                        .unwrap_or(false)
            },
        );
        settings.set_gtk_icon_theme_name(Some(&icon_theme));
    }

    let main_loop = glib::MainLoop::new(None, false);
    build_v2_window(main_loop.clone(), initial_tab);
    main_loop.run();
}

fn build_v2_window(main_loop: glib::MainLoop, initial_tab: Option<&str>) {
    let cfg = SolarConfig::load();
    let app = cfg.effective_appearance();
    let initial_pack = systemui::normalize_implemented_pack(app.design_language);
    set_active_design_language(initial_pack);
    let eff_init = theme::effective_pack_appearance(&app);
    let tokens = theme::tokens_for(&app);
    set_active_expressive_context(
        eff_init.expressive_scheme,
        &eff_init.accent_hex,
        tokens.is_light,
    );
    if let Some(settings) = gtk4::Settings::default() {
        settings.set_gtk_application_prefer_dark_theme(!tokens.is_light);
    }

    let css_provider = theme::install_v2_css(&app);

    let window = Window::builder()
        .title(t("SolarUI Ayarları", "SolarUI Settings"))
        .default_width(1140)
        .default_height(760)
        .decorated(false)
        .resizable(true)
        .build();
    window.set_size_request(920, 620);
    window.add_css_class("v2-window");

    let reduced_motion = Rc::new(Cell::new(should_reduce_motion(cfg.performance.profile)));
    if reduced_motion.get() {
        window.add_css_class("v2-reduced-motion");
    }

    let accent_rgb = Rc::new(Cell::new(tokens.accent_rgb));
    let is_light = Rc::new(Cell::new(tokens.is_light));
    let design_language = Rc::new(Cell::new(initial_pack));
    let title_style = Rc::new(Cell::new(app.effective_title_style()));
    let glass_material = Rc::new(Cell::new(app.glass_material));
    let expressive_scheme = Rc::new(Cell::new(app.expressive_scheme));

    let root_overlay = Overlay::new();
    let fluid_cloud = FluidCloud::new("");
    fluid_cloud.widget().set_halign(Align::Center);
    fluid_cloud.widget().set_valign(Align::End);
    fluid_cloud.widget().set_margin_bottom(18);
    fluid_cloud.widget().set_visible(false);
    root_overlay.add_overlay(fluid_cloud.widget());

    let current_page = Rc::new(RefCell::new(
        resolve_initial_page(initial_tab).to_string(),
    ));

    // Shared slots for TR/EN rebuild, window key controller replacement, and live stack/page sync
    let rebuild_slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let active_content_box: Rc<RefCell<Option<GtkBox>>> = Rc::new(RefCell::new(None));
    let active_key_ctrl: Rc<RefCell<Option<EventControllerKey>>> = Rc::new(RefCell::new(None));
    let active_stack_ref: Rc<RefCell<Option<glib::WeakRef<Stack>>>> = Rc::new(RefCell::new(None));
    let active_quick_mode_sync: Rc<RefCell<Option<Rc<dyn Fn(&SolarConfig)>>>> =
        Rc::new(RefCell::new(None));

    // Watch external config.toml theme, design_language, title_style, glass_material & profile mutations
    {
        let prov = css_provider.clone();
        let accent_c = accent_rgb.clone();
        let light_c = is_light.clone();
        let rm_c = reduced_motion.clone();
        let dl_c = design_language.clone();
        let ts_c = title_style.clone();
        let gm_c = glass_material.clone();
        let es_c = expressive_scheme.clone();
        let reb_c = rebuild_slot.clone();
        let win_w = window.downgrade();
        let stack_slot = active_stack_ref.clone();
        let ext_sync_slot = active_quick_mode_sync.clone();
        crate::appearance_sync::install_live_theme_watcher(move |new_app| {
            if systemui::is_systemui_reloading() {
                return;
            }
            let next_dl = systemui::normalize_implemented_pack(new_app.design_language);
            let next_ts = new_app.effective_title_style();
            gm_c.set(new_app.glass_material);
            es_c.set(new_app.expressive_scheme);
            if next_dl != dl_c.get() || next_ts != ts_c.get() {
                dl_c.set(next_dl);
                ts_c.set(next_ts);
                set_active_design_language(next_dl);
                if let Some(f) = reb_c.borrow().as_ref().cloned() {
                    glib::idle_add_local_once(move || f());
                }
                return;
            }
            let new_tok = theme::tokens_for(new_app);
            let new_eff = theme::effective_pack_appearance(new_app);
            set_active_expressive_context(
                new_eff.expressive_scheme,
                &new_eff.accent_hex,
                new_tok.is_light,
            );
            accent_c.set(new_tok.accent_rgb);
            light_c.set(new_tok.is_light);
            if let Some(settings) = gtk4::Settings::default() {
                settings.set_gtk_application_prefer_dark_theme(!new_tok.is_light);
            }
            let fresh_cfg = SolarConfig::load();
            let rm = should_reduce_motion(fresh_cfg.performance.profile);
            rm_c.set(rm);
            theme::refresh_v2_css(&prov, new_app);
            if let Some(cb) = ext_sync_slot.borrow().as_ref() {
                cb(&fresh_cfg);
            }
            if let Some(w) = win_w.upgrade() {
                if rm {
                    w.add_css_class("v2-reduced-motion");
                } else {
                    w.remove_css_class("v2-reduced-motion");
                }
                w.queue_draw();
                redraw_drawing_areas_recursive(w.upcast_ref());
            }
            if let Some(st) = stack_slot.borrow().as_ref().and_then(|s| s.upgrade()) {
                st.set_transition_type(if rm {
                    StackTransitionType::None
                } else {
                    StackTransitionType::Crossfade
                });
                st.set_transition_duration(if rm { 0 } else { 180 });
            }
        });
    }

    let build_shell_body: Rc<dyn Fn()> = {
        let root_overlay = root_overlay.clone();
        let fluid_cloud = fluid_cloud.clone();
        let window_w = window.downgrade();
        let css_provider = css_provider.clone();
        let reduced_motion = reduced_motion.clone();
        let accent_rgb = accent_rgb.clone();
        let is_light = is_light.clone();
        let design_language = design_language.clone();
        let title_style = title_style.clone();
        let glass_material = glass_material.clone();
        let expressive_scheme = expressive_scheme.clone();
        let current_page = current_page.clone();
        let rebuild_slot_c = rebuild_slot.clone();
        let active_content_box_c = active_content_box.clone();
        let active_key_ctrl_c = active_key_ctrl.clone();
        let active_stack_c = active_stack_ref.clone();
        let active_quick_mode_sync_c = active_quick_mode_sync.clone();

        Rc::new(move || {
            let Some(window) = window_w.upgrade() else {
                return;
            };
            window.set_title(Some(t("SolarUI Ayarları", "SolarUI Settings")));
            let live_cfg = SolarConfig::load();
            let live_app = live_cfg.effective_appearance();
            let active_pack = systemui::normalize_implemented_pack(live_app.design_language);
            let is_solar_glass = active_pack == BlazeDesignLanguage::SolarGlass;
            let is_living_expressive = active_pack == BlazeDesignLanguage::LivingExpressive;
            design_language.set(active_pack);
            set_active_design_language(active_pack);
            let live_tok = theme::tokens_for(&live_app);
            let live_eff = theme::effective_pack_appearance(&live_app);
            set_active_expressive_context(
                live_eff.expressive_scheme,
                &live_eff.accent_hex,
                live_tok.is_light,
            );
            accent_rgb.set(live_tok.accent_rgb);
            is_light.set(live_tok.is_light);
            if let Some(settings) = gtk4::Settings::default() {
                settings.set_gtk_application_prefer_dark_theme(!live_tok.is_light);
            }
            title_style.set(live_app.effective_title_style());
            glass_material.set(live_app.glass_material);
            expressive_scheme.set(live_app.expressive_scheme);
            let rm = should_reduce_motion(live_cfg.performance.profile);
            reduced_motion.set(rm);
            theme::refresh_v2_css(&css_provider, &live_app);
            if rm {
                window.add_css_class("v2-reduced-motion");
            } else {
                window.remove_css_class("v2-reduced-motion");
            }

            // Master horizontal split-pane (NO rigid full-width top bar!)
            let split = GtkBox::new(Orientation::Horizontal, 0);
            split.set_hexpand(true);
            split.set_vexpand(true);

            // ==================================================================
            // LEFT PANE: Translucent Recessed Navigation Rail (Fixed 280px)
            // ==================================================================
            let rail = GtkBox::new(Orientation::Vertical, 0);
            rail.add_css_class("v2-rail");
            rail.set_size_request(280, -1);
            rail.set_hexpand(false);
            rail.set_vexpand(true);

            // Draggable rail header ("Ayarlar")
            let rail_drag = WindowHandle::new();
            let rail_hdr = GtkBox::new(Orientation::Horizontal, 8);
            rail_hdr.set_margin_start(18);
            rail_hdr.set_margin_end(16);
            rail_hdr.set_margin_top(16);
            rail_hdr.set_margin_bottom(10);

            let rail_title = Label::new(Some(t("Ayarlar", "Settings")));
            rail_title.add_css_class(
                if active_pack == BlazeDesignLanguage::BlazeKinetic
                    && title_style.get() == BlazeTitleStyle::EditorialSerif
                {
                    "v2-rail-title-serif"
                } else {
                    "v2-rail-title"
                },
            );
            rail_title.set_halign(Align::Start);
            rail_title.set_hexpand(true);
            rail_hdr.append(&rail_title);

            let ver_chip = Label::new(Some(&read_blaze_os_version()));
            ver_chip.add_css_class("v2-chip");
            ver_chip.add_css_class("v2-tabular");
            ver_chip.set_valign(Align::Center);
            rail_hdr.append(&ver_chip);

            rail_drag.set_child(Some(&rail_hdr));
            rail.append(&rail_drag);

            // Floating ColorOS 16/17 Pill Search Box inside rail
            let search_wrap = GtkBox::new(Orientation::Horizontal, 6);
            search_wrap.add_css_class("v2-search-pill");
            search_wrap.set_margin_start(14);
            search_wrap.set_margin_end(14);
            search_wrap.set_margin_bottom(12);

            let search_icon = Image::from_icon_name("system-search-symbolic");
            search_icon.set_pixel_size(14);
            search_icon.add_css_class("v2-chevron");
            search_wrap.append(&search_icon);

            let search_entry = Entry::new();
            search_entry.add_css_class("v2-search-entry");
            search_entry.set_placeholder_text(Some(t("Ara...", "Search...")));
            search_entry.set_hexpand(true);
            search_entry.set_has_frame(false);
            // Prevent initial focus & stray text caret on launch until user clicks or hits Ctrl+K
            search_entry.set_can_focus(false);
            search_wrap.append(&search_entry);

            let kbd_hint = Label::new(Some("Ctrl+K"));
            kbd_hint.add_css_class("v2-search-kbd");
            kbd_hint.set_valign(Align::Center);
            search_wrap.append(&kbd_hint);

            rail.append(&search_wrap);

            // Pack-Native Quick-Glance System Card:
            // - BlazeKinetic: Dot-Matrix Solar Emblem + 5x7 BLAZE wordmark
            // - SolarGlass: Luminous Crystal Solar Prism + clean geometric sans BlazeOS
            // - LivingExpressive: Scalloped HCT Cookie Medallion + bold Google Sans Flex BlazeOS
            let profile_btn = Button::new();
            profile_btn.add_css_class("v2-rail-profile-btn");
            profile_btn.set_margin_start(14);
            profile_btn.set_margin_end(14);
            profile_btn.set_margin_bottom(10);

            let prof_h = GtkBox::new(Orientation::Horizontal, 11);
            let prof_col = GtkBox::new(Orientation::Vertical, 2);
            prof_col.set_hexpand(true);
            prof_col.set_valign(Align::Center);
            if is_solar_glass {
                prof_h.append(&solar_glass_prism_emblem(
                    36,
                    is_light.clone(),
                    accent_rgb.clone(),
                ));
                let prof_t = Label::new(Some("BlazeOS"));
                prof_t.add_css_class("v2-rail-profile-title");
                prof_t.set_halign(Align::Start);
                prof_col.append(&prof_t);
            } else if is_living_expressive {
                prof_h.append(&expressive_brand_medallion(
                    38,
                    is_light.clone(),
                    accent_rgb.clone(),
                    expressive_scheme.clone(),
                ));
                let prof_t = Label::new(Some("BlazeOS"));
                prof_t.add_css_class("v2-rail-profile-title");
                prof_t.set_halign(Align::Start);
                prof_col.append(&prof_t);
            } else {
                prof_h.append(&dot_matrix_solar_emblem(
                    34,
                    is_light.clone(),
                    accent_rgb.clone(),
                ));
                prof_col.append(&dot_matrix_wordmark(
                    "BLAZE",
                    2.55,
                    is_light.clone(),
                    accent_rgb.clone(),
                    true,
                ));
            }

            let prof_sub = Label::new(Some(&format!(
                "SolarEvolution · {}",
                read_blaze_os_version()
            )));
            prof_sub.add_css_class("v2-rail-profile-sub");
            if is_solar_glass || is_living_expressive {
                prof_sub.add_css_class("v2-tabular");
            } else {
                prof_sub.add_css_class("v2-mono");
            }
            prof_sub.set_halign(Align::Start);
            prof_sub.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            prof_col.append(&prof_sub);
            prof_h.append(&prof_col);

            let prof_chev = Image::from_icon_name("go-next-symbolic");
            prof_chev.set_pixel_size(13);
            prof_chev.add_css_class("v2-chevron");
            prof_h.append(&prof_chev);
            profile_btn.set_child(Some(&prof_h));
            rail.append(&profile_btn);

            // Scrollable category navigation list
            let nav_scroll = ScrolledWindow::builder()
                .hscrollbar_policy(gtk4::PolicyType::Never)
                .vscrollbar_policy(gtk4::PolicyType::Automatic)
                .vexpand(true)
                .build();
            let nav_list = GtkBox::new(Orientation::Vertical, 2);
            nav_list.set_margin_start(12);
            nav_list.set_margin_end(12);
            nav_list.set_margin_bottom(16);
            nav_scroll.set_child(Some(&nav_list));
            rail.append(&nav_scroll);

            split.append(&rail);

            // ==================================================================
            // RIGHT PANE: Calm Content Canvas + Borderless Floating Controls
            // ==================================================================
            let right_pane = GtkBox::new(Orientation::Vertical, 0);
            right_pane.add_css_class("v2-canvas-wrap");
            right_pane.set_hexpand(true);
            right_pane.set_vexpand(true);

            // Frameless draggable top control bar (NO border-bottom!)
            let top_handle = WindowHandle::new();
            let topbar = GtkBox::new(Orientation::Horizontal, 10);
            topbar.add_css_class("v2-topbar");

            let nav_capsule = GtkBox::new(Orientation::Horizontal, 4);
            nav_capsule.add_css_class("v2-nav-capsule");
            nav_capsule.set_valign(Align::Center);

            let back_btn = Button::new();
            back_btn.add_css_class("v2-circle-btn");
            back_btn.set_icon_name("go-previous-symbolic");
            back_btn.set_tooltip_text(Some(t("Geri", "Back")));
            back_btn.set_sensitive(false);
            nav_capsule.append(&back_btn);

            let fwd_btn = Button::new();
            fwd_btn.add_css_class("v2-circle-btn");
            fwd_btn.set_icon_name("go-next-symbolic");
            fwd_btn.set_tooltip_text(Some(t("İleri", "Forward")));
            fwd_btn.set_sensitive(false);
            nav_capsule.append(&fwd_btn);

            topbar.append(&nav_capsule);

            let breadcrumb = Label::new(Some(""));
            breadcrumb.add_css_class("v2-breadcrumb-chip");
            breadcrumb.set_valign(Align::Center);
            topbar.append(&breadcrumb);

            let spacer = GtkBox::new(Orientation::Horizontal, 0);
            spacer.set_hexpand(true);
            topbar.append(&spacer);

            // Quick Floating Theme Mode Pill (`Koyu | Cam | Açık`)
            let initial_qmode = match quick_mode_for_preset(live_app.preset) {
                QuickThemeMode::Dark => 0,
                QuickThemeMode::Glass => 1,
                QuickThemeMode::Light => 2,
            };
            let mode_sync_guard = Rc::new(Cell::new(false));
            let quick_mode_cb: Rc<RefCell<Option<Rc<dyn Fn(usize)>>>> = Rc::new(RefCell::new(None));
            let (mode_pill, mode_btns) = {
                let guard = mode_sync_guard.clone();
                let cb_slot = quick_mode_cb.clone();
                segmented_pill(
                    &[t("Koyu", "Dark"), t("Cam", "Glass"), t("Açık", "Light")],
                    initial_qmode,
                    move |idx| {
                        if guard.get() {
                            return;
                        }
                        if let Some(cb) = cb_slot.borrow().as_ref() {
                            cb(idx);
                        }
                    },
                )
            };
            mode_pill.set_valign(Align::Center);
            topbar.append(&mode_pill);

            // Frameless circular desktop window controls (grouped into glass capsule on SolarGlass)
            let win_ctrls = GtkBox::new(Orientation::Horizontal, 4);
            win_ctrls.add_css_class("v2-win-capsule");
            win_ctrls.set_margin_start(6);
            win_ctrls.set_valign(Align::Center);

            let min_btn = Button::new();
            min_btn.add_css_class("v2-win-btn");
            min_btn.set_icon_name("window-minimize-symbolic");
            min_btn.set_tooltip_text(Some(t("Küçült", "Minimize")));
            {
                let ww = window.downgrade();
                min_btn.connect_clicked(move |_| {
                    if let Some(w) = ww.upgrade() {
                        w.minimize();
                    }
                });
            }

            let max_btn = Button::new();
            max_btn.add_css_class("v2-win-btn");
            max_btn.set_icon_name("window-maximize-symbolic");
            max_btn.set_tooltip_text(Some(t("Büyüt / Geri yükle", "Maximize / Restore")));
            {
                let ww = window.downgrade();
                max_btn.connect_clicked(move |_| {
                    if let Some(w) = ww.upgrade() {
                        if w.is_maximized() {
                            w.unmaximize();
                        } else {
                            w.maximize();
                        }
                    }
                });
            }

            let close_btn = Button::new();
            close_btn.add_css_class("v2-win-btn");
            close_btn.add_css_class("v2-win-close");
            close_btn.set_icon_name("window-close-symbolic");
            close_btn.set_tooltip_text(Some(t("Kapat", "Close")));
            {
                let ww = window.downgrade();
                close_btn.connect_clicked(move |_| {
                    if let Some(w) = ww.upgrade() {
                        w.close();
                    }
                });
            }

            win_ctrls.append(&min_btn);
            win_ctrls.append(&max_btn);
            win_ctrls.append(&close_btn);
            topbar.append(&win_ctrls);

            top_handle.set_child(Some(&topbar));
            right_pane.append(&top_handle);

            // Page Stack with Legacy-gated Crossfade transition
            let stack = Stack::new();
            stack.set_hexpand(true);
            stack.set_vexpand(true);
            stack.set_transition_type(if rm {
                StackTransitionType::None
            } else {
                StackTransitionType::Crossfade
            });
            stack.set_transition_duration(if rm { 0 } else { 180 });
            *active_stack_c.borrow_mut() = Some(stack.downgrade());
            right_pane.append(&stack);

            split.append(&right_pane);

            // ==================================================================
            // NAVIGATION, HISTORY & LIVE SYNC STATE (100% WeakRef Safe!)
            // ==================================================================
            let nav_buttons: Rc<RefCell<Vec<(&'static str, glib::WeakRef<Button>)>>> =
                Rc::new(RefCell::new(Vec::new()));
            let history: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
            let hist_pos: Rc<Cell<usize>> = Rc::new(Cell::new(0));

            let sync_history_buttons: Rc<dyn Fn()> = {
                let back_w = back_btn.downgrade();
                let fwd_w = fwd_btn.downgrade();
                let hist = history.clone();
                let pos = hist_pos.clone();
                Rc::new(move || {
                    let len = hist.borrow().len();
                    let p = pos.get();
                    if let Some(b) = back_w.upgrade() {
                        b.set_sensitive(p > 0);
                    }
                    if let Some(f) = fwd_w.upgrade() {
                        f.set_sensitive(p + 1 < len);
                    }
                })
            };

            let activate_page: Rc<dyn Fn(&str, bool)> = {
                let stack_w = stack.downgrade();
                let nav_btns = nav_buttons.clone();
                let cur_page = current_page.clone();
                let crumb_w = breadcrumb.downgrade();
                let hist = history.clone();
                let pos = hist_pos.clone();
                let sync_hist = sync_history_buttons.clone();

                Rc::new(move |page_id: &str, record_history: bool| {
                    if let Some(st) = stack_w.upgrade() {
                        st.set_visible_child_name(page_id);
                    }
                    *cur_page.borrow_mut() = page_id.to_string();
                    for (id, btn_w) in nav_btns.borrow().iter() {
                        if let Some(btn) = btn_w.upgrade() {
                            if *id == page_id {
                                btn.add_css_class("v2-nav-active");
                            } else {
                                btn.remove_css_class("v2-nav-active");
                            }
                        }
                    }
                    let meta = page_meta(page_id);
                    if let Some(c) = crumb_w.upgrade() {
                        c.set_text(meta.category());
                    }
                    if record_history {
                        let mut h = hist.borrow_mut();
                        let p = pos.get();
                        if h.get(p).map(|s| s.as_str()) != Some(page_id) {
                            if !h.is_empty() && p + 1 < h.len() {
                                h.truncate(p + 1);
                            }
                            h.push(page_id.to_string());
                            pos.set(h.len().saturating_sub(1));
                        }
                    }
                    sync_hist();
                })
            };

            // Wire Back & Forward buttons
            {
                let hist = history.clone();
                let pos = hist_pos.clone();
                let act = activate_page.clone();
                back_btn.connect_clicked(move |_| {
                    let p = pos.get();
                    if p > 0 {
                        let next_p = p - 1;
                        pos.set(next_p);
                        if let Some(target) = hist.borrow().get(next_p).cloned() {
                            act(&target, false);
                        }
                    }
                });
            }
            {
                let hist = history.clone();
                let pos = hist_pos.clone();
                let act = activate_page.clone();
                fwd_btn.connect_clicked(move |_| {
                    let p = pos.get();
                    let target = hist.borrow().get(p + 1).cloned();
                    if let Some(t_id) = target {
                        pos.set(p + 1);
                        act(&t_id, false);
                    }
                });
            }

            // Wire Quick-Glance profile card -> About page
            {
                let act = activate_page.clone();
                profile_btn.connect_clicked(move |_| act("about", true));
            }

            // Populate left navigation rail grouped cleanly by calm sentence-case category.
            // Nothing OS 5.0 signature: bare razor-crisp monochrome icons -> floating active card + 6px Ember dot
            let mut last_cat = "";
            for (nav_idx, meta) in ALL_SETTINGS_PAGES.iter().enumerate() {
                let cat = meta.category();
                if cat != last_cat {
                    let cat_lbl = Label::new(Some(cat));
                    cat_lbl.add_css_class("v2-rail-cat");
                    cat_lbl.set_halign(Align::Start);
                    nav_list.append(&cat_lbl);
                    last_cat = cat;
                }

                let btn = Button::new();
                btn.add_css_class("v2-nav-btn");
                btn.set_hexpand(true);
                let row = GtkBox::new(Orientation::Horizontal, 10);
                row.set_hexpand(true);
                row.set_halign(Align::Fill);

                if is_solar_glass {
                    row.append(&squircle_badge(
                        meta.icon_name,
                        meta.badge_top_hex,
                        meta.badge_bottom_hex,
                        26,
                    ));
                } else if is_living_expressive {
                    row.append(&tonal_icon_badge(meta.icon_name, nav_idx % 3, 28));
                } else {
                    let well = CenterBox::new();
                    well.add_css_class("v2-nav-well");
                    well.set_size_request(24, 24);
                    well.set_hexpand(false);
                    well.set_vexpand(false);
                    well.set_halign(Align::Center);
                    well.set_valign(Align::Center);
                    let ic = Image::from_icon_name(meta.icon_name);
                    ic.set_pixel_size(17);
                    ic.set_halign(Align::Center);
                    ic.set_valign(Align::Center);
                    well.set_center_widget(Some(&ic));
                    row.append(&well);
                }

                let lbl = Label::new(Some(meta.title()));
                lbl.add_css_class("v2-nav-label");
                lbl.set_halign(Align::Start);
                lbl.set_xalign(0.0);
                lbl.set_hexpand(true);
                lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                row.append(&lbl);

                if active_pack == BlazeDesignLanguage::BlazeKinetic {
                    let ember_dot = GtkBox::new(Orientation::Horizontal, 0);
                    ember_dot.add_css_class("v2-nav-ember-dot");
                    ember_dot.set_size_request(6, 6);
                    ember_dot.set_hexpand(false);
                    ember_dot.set_vexpand(false);
                    ember_dot.set_halign(Align::Center);
                    ember_dot.set_valign(Align::Center);
                    ember_dot.set_margin_end(2);
                    row.append(&ember_dot);
                }

                btn.set_child(Some(&row));

                let pid = meta.page_id;
                let act = activate_page.clone();
                btn.connect_clicked(move |_| act(pid, true));

                nav_buttons.borrow_mut().push((pid, btn.downgrade()));
                nav_list.append(&btn);
            }

            // ==================================================================
            // INSTANT SEARCH POPOVER (Ctrl+K) — Bug-free arming & hover guards
            // ==================================================================
            let search_pop = Popover::new();
            search_pop.add_css_class("v2-popover");
            search_pop.set_has_arrow(false);
            search_pop.set_autohide(false);
            search_pop.set_position(PositionType::Bottom);
            search_pop.set_parent(&search_wrap);

            let search_results_box = GtkBox::new(Orientation::Vertical, 2);
            let search_scroll = ScrolledWindow::builder()
                .hscrollbar_policy(gtk4::PolicyType::Never)
                .vscrollbar_policy(gtk4::PolicyType::Automatic)
                .propagate_natural_height(true)
                .max_content_height(360)
                .min_content_width(280)
                .child(&search_results_box)
                .build();
            search_pop.set_child(Some(&search_scroll));

            let armed_by_user = Rc::new(Cell::new(false));
            let suppress_change = Rc::new(Cell::new(false));
            let pointer_in_pop = Rc::new(Cell::new(false));
            let dismiss_gen = Rc::new(Cell::new(0u64));

            let schedule_dismiss: Rc<dyn Fn()> = {
                let dgen = dismiss_gen.clone();
                let in_pop = pointer_in_pop.clone();
                let pop_w = search_pop.downgrade();
                let armed_l = armed_by_user.clone();
                let ent_l = search_entry.downgrade();
                Rc::new(move || {
                    let my_gen = dgen.get().wrapping_add(1);
                    dgen.set(my_gen);
                    let dgen_c = dgen.clone();
                    let in_pop_c = in_pop.clone();
                    let pop_c = pop_w.clone();
                    let armed_c = armed_l.clone();
                    let ent_c = ent_l.clone();
                    glib::timeout_add_local_once(
                        std::time::Duration::from_millis(160),
                        move || {
                            if dgen_c.get() != my_gen || in_pop_c.get() {
                                return;
                            }
                            if ent_c.upgrade().is_some_and(|e| e.has_focus()) {
                                return;
                            }
                            armed_c.set(false);
                            if let Some(e) = ent_c.upgrade() {
                                e.set_can_focus(false);
                            }
                            if let Some(p) = pop_c.upgrade() {
                                p.popdown();
                            }
                        },
                    );
                })
            };

            // Track pointer hover over search popover so clicks work and leaving cleanly dismisses
            {
                let in_pop = pointer_in_pop.clone();
                let motion = EventControllerMotion::new();
                motion.connect_enter(move |_, _, _| in_pop.set(true));
                let in_pop_l = pointer_in_pop.clone();
                let ent_l = search_entry.downgrade();
                let sched_l = schedule_dismiss.clone();
                motion.connect_leave(move |_| {
                    in_pop_l.set(false);
                    if !ent_l.upgrade().is_some_and(|e| e.has_focus()) {
                        sched_l();
                    }
                });
                search_pop.add_controller(motion);
            }

            let search_index = Rc::new(build_settings_search_index());

            let populate_search: Rc<dyn Fn(&str)> = {
                let box_w = search_results_box.downgrade();
                let pop_w = search_pop.downgrade();
                let entry_w = search_entry.downgrade();
                let act = activate_page.clone();
                let sup = suppress_change.clone();
                let armed_sel = armed_by_user.clone();
                let win_w = window.downgrade();
                let idx_ref = search_index.clone();

                Rc::new(move |query: &str| {
                    let Some(container) = box_w.upgrade() else {
                        return;
                    };
                    while let Some(ch) = container.first_child() {
                        container.remove(&ch);
                    }
                    let hits = filter_search_items(&idx_ref, query, 10);
                    if hits.is_empty() {
                        let empty = Label::new(Some(t(
                            "Eşleşen ayar bulunamadı",
                            "No matching settings found",
                        )));
                        empty.add_css_class("v2-row-sub");
                        empty.set_margin_top(14);
                        empty.set_margin_bottom(14);
                        container.append(&empty);
                        return;
                    }
                    for (hit_idx, item) in hits.into_iter().enumerate() {
                        let b = Button::new();
                        b.add_css_class("v2-pop-item");
                        let h = GtkBox::new(Orientation::Horizontal, 10);
                        let meta = page_meta(item.page_id);
                        if is_solar_glass {
                            h.append(&squircle_badge(
                                meta.icon_name,
                                meta.badge_top_hex,
                                meta.badge_bottom_hex,
                                26,
                            ));
                        } else if is_living_expressive {
                            h.append(&tonal_icon_badge(meta.icon_name, hit_idx % 3, 28));
                        } else {
                            h.append(&bare_row_icon(meta.icon_name, 24));
                        }
                        let col = GtkBox::new(Orientation::Vertical, 1);
                        col.set_hexpand(true);
                        let tl = Label::new(Some(item.display_title()));
                        tl.add_css_class("v2-row-title");
                        tl.set_halign(Align::Start);
                        col.append(&tl);
                        let sl = Label::new(Some(meta.title()));
                        sl.add_css_class("v2-row-sub");
                        sl.set_halign(Align::Start);
                        col.append(&sl);
                        h.append(&col);
                        b.set_child(Some(&h));

                        let pid = item.page_id;
                        let act_c = act.clone();
                        let pop_c = pop_w.clone();
                        let ent_c = entry_w.clone();
                        let sup_c = sup.clone();
                        let armed_c = armed_sel.clone();
                        let ww_c = win_w.clone();
                        b.connect_clicked(move |_| {
                            armed_c.set(false);
                            act_c(pid, true);
                            if let Some(p) = pop_c.upgrade() {
                                p.popdown();
                            }
                            if let Some(e) = ent_c.upgrade() {
                                sup_c.set(true);
                                e.set_text("");
                                e.set_can_focus(false);
                                let sup_idle = sup_c.clone();
                                glib::idle_add_local_once(move || sup_idle.set(false));
                            }
                            if let Some(w) = ww_c.upgrade() {
                                gtk4::prelude::GtkWindowExt::set_focus(
                                    &w,
                                    None::<&gtk4::Widget>,
                                );
                            }
                        });
                        container.append(&b);
                    }
                })
            };

            let open_search: Rc<dyn Fn()> = {
                let armed = armed_by_user.clone();
                let ent_w = search_entry.downgrade();
                let pop_w = search_pop.downgrade();
                let pop_fn = populate_search.clone();
                let dgen = dismiss_gen.clone();
                Rc::new(move || {
                    armed.set(true);
                    let query = ent_w
                        .upgrade()
                        .map(|e| e.text().to_string())
                        .unwrap_or_default();
                    pop_fn(&query);
                    if let Some(p) = pop_w.upgrade() {
                        p.popup();
                    }
                    // Cancel any focus-leave timer triggered while opening popover, then focus entry
                    dgen.set(dgen.get().wrapping_add(1));
                    let ent_idle = ent_w.clone();
                    let dgen_idle = dgen.clone();
                    glib::idle_add_local_once(move || {
                        dgen_idle.set(dgen_idle.get().wrapping_add(1));
                        if let Some(e) = ent_idle.upgrade() {
                            e.set_can_focus(true);
                            e.grab_focus();
                        }
                    });
                })
            };

            // Explicit user click inside search pill arms and opens popover
            {
                let click = gtk4::GestureClick::new();
                let open_c = open_search.clone();
                click.connect_pressed(move |_, _, _, _| open_c());
                search_wrap.add_controller(click);
            }

            {
                let armed = armed_by_user.clone();
                let sup = suppress_change.clone();
                let pop_w = search_pop.downgrade();
                let pop_fn = populate_search.clone();
                search_entry.connect_changed(move |e| {
                    if sup.get() || !armed.get() {
                        return;
                    }
                    pop_fn(e.text().as_str());
                    if let Some(p) = pop_w.upgrade() {
                        p.popup();
                    }
                });
            }

            // Enter jumps to top search hit immediately
            {
                let act = activate_page.clone();
                let pop_w = search_pop.downgrade();
                let sup = suppress_change.clone();
                let armed_act = armed_by_user.clone();
                let win_w = window.downgrade();
                let idx_ref = search_index.clone();
                search_entry.connect_activate(move |e| {
                    let hits = filter_search_items(&idx_ref, e.text().as_str(), 1);
                    if let Some(first) = hits.first() {
                        armed_act.set(false);
                        act(first.page_id, true);
                        if let Some(p) = pop_w.upgrade() {
                            p.popdown();
                        }
                        sup.set(true);
                        e.set_text("");
                        e.set_can_focus(false);
                        let sup_idle = sup.clone();
                        glib::idle_add_local_once(move || sup_idle.set(false));
                        if let Some(w) = win_w.upgrade() {
                            gtk4::prelude::GtkWindowExt::set_focus(&w, None::<&gtk4::Widget>);
                        }
                    }
                });
            }

            // Focus leave dismisses popover gently unless pointer is inside popover
            {
                let focus_ctrl = EventControllerFocus::new();
                let sched = schedule_dismiss.clone();
                focus_ctrl.connect_leave(move |_| sched());
                search_entry.add_controller(focus_ctrl);
            }

            // ==================================================================
            // LIVE THEME / MODE / PROFILE CALLBACKS (Shared via PageCtx)
            // ==================================================================
            let quick_mode_sync_slot = active_quick_mode_sync_c.clone();
            *quick_mode_sync_slot.borrow_mut() = None;

            let sync_mode_pill: Rc<dyn Fn(&SolarConfig)> = {
                let btns: Vec<glib::WeakRef<Button>> =
                    mode_btns.iter().map(|b| b.downgrade()).collect();
                let guard = mode_sync_guard.clone();
                Rc::new(move |cfg: &SolarConfig| {
                    let idx = match quick_mode_for_preset(cfg.effective_appearance().preset) {
                        QuickThemeMode::Dark => 0,
                        QuickThemeMode::Glass => 1,
                        QuickThemeMode::Light => 2,
                    };
                    guard.set(true);
                    for (i, bw) in btns.iter().enumerate() {
                        if let Some(b) = bw.upgrade() {
                            if i == idx {
                                b.add_css_class("v2-seg-active");
                            } else {
                                b.remove_css_class("v2-seg-active");
                            }
                        }
                    }
                    guard.set(false);
                })
            };

            let on_appearance_changed: Rc<dyn Fn(&SolarConfig)> = {
                let prov = css_provider.clone();
                let accent_c = accent_rgb.clone();
                let light_c = is_light.clone();
                let win_w = window.downgrade();
                let sync_pill = sync_mode_pill.clone();
                let ext_sync = quick_mode_sync_slot.clone();
                Rc::new(move |cfg: &SolarConfig| {
                    let app = cfg.effective_appearance();
                    let eff = theme::effective_pack_appearance(&app);
                    let tok = theme::tokens_for(&app);
                    set_active_expressive_context(
                        eff.expressive_scheme,
                        &eff.accent_hex,
                        tok.is_light,
                    );
                    accent_c.set(tok.accent_rgb);
                    light_c.set(tok.is_light);
                    if let Some(settings) = gtk4::Settings::default() {
                        settings.set_gtk_application_prefer_dark_theme(!tok.is_light);
                    }
                    theme::refresh_v2_css(&prov, &app);
                    sync_pill(cfg);
                    if let Some(cb) = ext_sync.borrow().as_ref() {
                        cb(cfg);
                    }
                    if let Some(w) = win_w.upgrade() {
                        w.queue_draw();
                        redraw_drawing_areas_recursive(w.upcast_ref());
                    }
                })
            };

            // Wire topbar quick mode pill (`Koyu | Cam | Açık`)
            {
                let on_app = on_appearance_changed.clone();
                let cloud = fluid_cloud.clone();
                *quick_mode_cb.borrow_mut() = Some(Rc::new(move |idx: usize| {
                    let mode = match idx {
                        0 => QuickThemeMode::Dark,
                        1 => QuickThemeMode::Glass,
                        _ => QuickThemeMode::Light,
                    };
                    let mut cfg = SolarConfig::load();
                    let mut app = theme::effective_pack_appearance(&cfg.effective_appearance());
                    app.preset = preset_for_quick_mode(mode, app.preset);
                    let calibrated = theme::effective_pack_appearance(&app);
                    cfg.set_appearance(calibrated);
                    if let Err(e) = cfg.save() {
                        tracing::warn!("Settings v2 quick theme save failed: {}", e);
                    }
                    crate::appearance_sync::sync_system_appearance(&cfg);
                    on_app(&cfg);
                    cloud.widget().set_visible(true);
                    cloud.pulse(
                        t("Tema modu güncellendi", "Theme mode updated"),
                        FluidCloudTone::Success,
                        false,
                    );
                }));
            }

            let on_profile_changed: Rc<dyn Fn(PerformanceProfile)> = {
                let rm_c = reduced_motion.clone();
                let win_w = window.downgrade();
                let stack_w = stack.downgrade();
                Rc::new(move |prof: PerformanceProfile| {
                    let rm = should_reduce_motion(prof);
                    rm_c.set(rm);
                    if let Some(w) = win_w.upgrade() {
                        if rm {
                            w.add_css_class("v2-reduced-motion");
                        } else {
                            w.remove_css_class("v2-reduced-motion");
                        }
                    }
                    if let Some(st) = stack_w.upgrade() {
                        st.set_transition_type(if rm {
                            StackTransitionType::None
                        } else {
                            StackTransitionType::Crossfade
                        });
                        st.set_transition_duration(if rm { 0 } else { 180 });
                    }
                })
            };

            let on_language_changed: Rc<dyn Fn(UiLanguagePref)> = {
                let reb = rebuild_slot_c.clone();
                Rc::new(move |lang: UiLanguagePref| {
                    set_active_ui_lang(UiLang::resolve(lang));
                    let _ = SolarConfig::update(|c| {
                        c.ui_language = lang;
                    });
                    crate::providers::sync_external_shell_languages(lang);
                    if let Some(f) = reb.borrow().as_ref().cloned() {
                        glib::idle_add_local_once(move || f());
                    }
                })
            };

            let on_title_style_changed: Rc<dyn Fn(BlazeTitleStyle)> = {
                let ts_c = title_style.clone();
                let reb = rebuild_slot_c.clone();
                Rc::new(move |style: BlazeTitleStyle| {
                    if ts_c.get() == style {
                        return;
                    }
                    ts_c.set(style);
                    let mut cfg = SolarConfig::load();
                    let mut app = theme::effective_pack_appearance(&cfg.effective_appearance());
                    app.set_title_style(style);
                    cfg.set_appearance(app);
                    if let Err(e) = cfg.save() {
                        tracing::warn!("Settings v2 failed to save title_style: {}", e);
                    }
                    if let Some(f) = reb.borrow().as_ref().cloned() {
                        glib::idle_add_local_once(move || f());
                    }
                })
            };

            let on_glass_material_changed: Rc<dyn Fn(BlazeGlassMaterial)> = {
                let gm_c = glass_material.clone();
                let on_app = on_appearance_changed.clone();
                let cloud = fluid_cloud.clone();
                Rc::new(move |mat: BlazeGlassMaterial| {
                    if gm_c.get() == mat {
                        return;
                    }
                    gm_c.set(mat);
                    let mut cfg = SolarConfig::load();
                    let mut app = theme::effective_pack_appearance(&cfg.effective_appearance());
                    app.glass_material = mat;
                    cfg.set_appearance(app);
                    if let Err(e) = cfg.save() {
                        tracing::warn!("Settings v2 failed to save glass_material: {}", e);
                    }
                    on_app(&cfg);
                    cloud.widget().set_visible(true);
                    cloud.pulse(
                        t("Cam malzemesi güncellendi", "Glass material updated"),
                        FluidCloudTone::Success,
                        false,
                    );
                })
            };

            let on_expressive_scheme_changed: Rc<dyn Fn(BlazeExpressiveScheme)> = {
                let es_c = expressive_scheme.clone();
                let on_app = on_appearance_changed.clone();
                let cloud = fluid_cloud.clone();
                Rc::new(move |scheme: BlazeExpressiveScheme| {
                    if es_c.get() == scheme {
                        return;
                    }
                    es_c.set(scheme);
                    let mut cfg = SolarConfig::load();
                    let mut app = theme::effective_pack_appearance(&cfg.effective_appearance());
                    app.expressive_scheme = scheme;
                    cfg.set_appearance(app);
                    if let Err(e) = cfg.save() {
                        tracing::warn!("Settings v2 failed to save expressive_scheme: {}", e);
                    }
                    on_app(&cfg);
                    cloud.widget().set_visible(true);
                    cloud.pulse(
                        t("Renk uyumu güncellendi", "Color harmony updated"),
                        FluidCloudTone::Success,
                        false,
                    );
                })
            };

            let on_systemui_reload: Rc<dyn Fn(BlazeDesignLanguage)> = {
                let win_w = window.downgrade();
                let ov_w = root_overlay.downgrade();
                let cur_p = current_page.clone();
                Rc::new(move |target_lang: BlazeDesignLanguage| {
                    let Some(w) = win_w.upgrade() else {
                        return;
                    };
                    let Some(ov) = ov_w.upgrade() else {
                        return;
                    };
                    let active_tab = cur_p.borrow().clone();
                    systemui::apply_design_language_and_reload_ui(target_lang, active_tab, &w, &ov);
                })
            };

            let on_navigate: Rc<dyn Fn(&str)> = {
                let act = activate_page.clone();
                Rc::new(move |pid: &str| act(pid, true))
            };

            let ctx = PageCtx {
                fluid_cloud: fluid_cloud.clone(),
                reduced_motion: reduced_motion.clone(),
                accent_rgb: accent_rgb.clone(),
                is_light: is_light.clone(),
                design_language: active_pack,
                title_style: title_style.clone(),
                glass_material: glass_material.clone(),
                expressive_scheme: expressive_scheme.clone(),
                on_appearance_changed,
                on_language_changed,
                on_title_style_changed,
                on_glass_material_changed,
                on_expressive_scheme_changed,
                on_systemui_reload,
                on_navigate,
                on_profile_changed,
                on_quick_mode_sync: quick_mode_sync_slot.clone(),
            };

            // ==================================================================
            // MOUNT ALL 20 ZERO-LEGACY PAGES
            // ==================================================================
            stack.add_named(&pages::appearance::build_personalize_page(&ctx), Some("personalize"));
            stack.add_named(&pages::appearance::build_solarwallpaper_page(&ctx), Some("solarwallpaper"));
            stack.add_named(&pages::appearance::build_sddm_page(&ctx), Some("sddm"));

            stack.add_named(&pages::display_desktop::build_display_page(&ctx), Some("display"));
            stack.add_named(&pages::display_desktop::build_clock_page(&ctx), Some("clock"));
            stack.add_named(&pages::display_desktop::build_taskbar_page(&ctx), Some("taskbar"));

            stack.add_named(&pages::shell_motion::build_shell_page(&ctx), Some("shell"));
            stack.add_named(&pages::shell_motion::build_caelestia_page(&ctx), Some("caelestia"));
            stack.add_named(&pages::shell_motion::build_noctalia_page(&ctx), Some("noctalia"));
            stack.add_named(&pages::shell_motion::build_lock_motion_page(&ctx), Some("lock_motion"));

            stack.add_named(&pages::connectivity::build_wifi_page(&ctx), Some("wifi"));
            stack.add_named(&pages::connectivity::build_bluetooth_page(&ctx), Some("bluetooth"));
            stack.add_named(&pages::connectivity::build_datetime_page(&ctx), Some("datetime"));

            stack.add_named(&pages::system::build_performance_page(&ctx), Some("perf"));
            stack.add_named(&pages::system::build_power_page(&ctx), Some("power"));
            stack.add_named(&pages::system::build_health_page(&ctx), Some("health"));
            stack.add_named(&pages::system::build_omnibar_page(&ctx), Some("omnibar"));
            stack.add_named(&pages::system::build_magic_pointer_page(&ctx), Some("magic-pointer"));
            stack.add_named(&pages::system::build_shortcuts_page(&ctx), Some("hud"));
            stack.add_named(&pages::system::build_about_page(&ctx), Some("about"));

            // Activate starting page & seed history
            let start_id = current_page.borrow().clone();
            activate_page(&start_id, true);

            // Clean up popover, WeakRef nav table & per-split callbacks when split shell is replaced/destroyed
            let pop_destroy_w = search_pop.downgrade();
            let qm_cb_clear = quick_mode_cb.clone();
            let nav_clear = nav_buttons.clone();
            split.connect_destroy(move |_| {
                if let Some(p) = pop_destroy_w.upgrade() {
                    p.unparent();
                }
                *qm_cb_clear.borrow_mut() = None;
                nav_clear.borrow_mut().clear();
            });

            // Attach global keyboard shortcut controller directly to `window` (so Ctrl+K
            // works even when `window.set_focus(None)` clears widget focus!)
            if let Some(prev_ctrl) = active_key_ctrl_c.borrow_mut().take() {
                window.remove_controller(&prev_ctrl);
            }
            let key_ctrl = EventControllerKey::new();
            let open_k = open_search.clone();
            let pop_k = search_pop.downgrade();
            let ent_k = search_entry.downgrade();
            let back_k = back_btn.downgrade();
            let fwd_k = fwd_btn.downgrade();
            let win_k = window.downgrade();
            let armed_k = armed_by_user.clone();
            key_ctrl.connect_key_pressed(move |_, key, _, mods| {
                if mods.contains(gdk::ModifierType::CONTROL_MASK)
                    && (key == gdk::Key::k || key == gdk::Key::K)
                {
                    open_k();
                    return glib::Propagation::Stop;
                }
                if key == gdk::Key::Escape {
                    armed_k.set(false);
                    if let Some(e) = ent_k.upgrade() {
                        e.set_can_focus(false);
                    }
                    if let Some(p) = pop_k.upgrade() {
                        if p.is_visible() {
                            p.popdown();
                            if let Some(w) = win_k.upgrade() {
                                gtk4::prelude::GtkWindowExt::set_focus(
                                    &w,
                                    None::<&gtk4::Widget>,
                                );
                            }
                            return glib::Propagation::Stop;
                        }
                    }
                }
                if mods.contains(gdk::ModifierType::ALT_MASK) && key == gdk::Key::Left {
                    if let Some(b) = back_k.upgrade() {
                        if b.is_sensitive() {
                            b.emit_clicked();
                            return glib::Propagation::Stop;
                        }
                    }
                }
                if mods.contains(gdk::ModifierType::ALT_MASK) && key == gdk::Key::Right {
                    if let Some(f) = fwd_k.upgrade() {
                        if f.is_sensitive() {
                            f.emit_clicked();
                            return glib::Propagation::Stop;
                        }
                    }
                }
                glib::Propagation::Proceed
            });
            window.add_controller(key_ctrl.clone());
            *active_key_ctrl_c.borrow_mut() = Some(key_ctrl);

            *active_content_box_c.borrow_mut() = Some(split.clone());
            root_overlay.set_child(Some(&split));

            // Guarantee search entry does NOT steal focus on initial launch
            let win_idle = window.downgrade();
            glib::idle_add_local_once(move || {
                if let Some(w) = win_idle.upgrade() {
                    gtk4::prelude::GtkWindowExt::set_focus(&w, None::<&gtk4::Widget>);
                }
            });
        })
    };

    *rebuild_slot.borrow_mut() = Some(build_shell_body.clone());
    build_shell_body();

    window.set_child(Some(&root_overlay));

    // Break rebuild_slot Rc cycle and clear window-scoped sync slots cleanly on close
    let reb_close = rebuild_slot.clone();
    let act_close = active_content_box.clone();
    let key_close = active_key_ctrl.clone();
    let st_close = active_stack_ref.clone();
    let qm_close = active_quick_mode_sync.clone();
    let ml_quit = main_loop.clone();
    window.connect_close_request(move |_| {
        *reb_close.borrow_mut() = None;
        *act_close.borrow_mut() = None;
        *key_close.borrow_mut() = None;
        *st_close.borrow_mut() = None;
        *qm_close.borrow_mut() = None;
        ml_quit.quit();
        glib::Propagation::Proceed
    });

    window.present();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_initial_page_handles_aliases() {
        assert_eq!(resolve_initial_page(None), "personalize");
        assert_eq!(resolve_initial_page(Some("theme")), "personalize");
        assert_eq!(resolve_initial_page(Some("BATTERY")), "power");
        assert_eq!(resolve_initial_page(Some("freeze-guard")), "health");
        assert_eq!(resolve_initial_page(Some("performance")), "perf");
        assert_eq!(resolve_initial_page(Some("shortcuts")), "hud");
        assert_eq!(resolve_initial_page(Some("circle")), "magic-pointer");
        assert_eq!(resolve_initial_page(Some("about")), "about");
        assert_eq!(resolve_initial_page(Some("unknown-xyz")), "personalize");
    }

    #[test]
    fn all_twenty_settings_pages_and_search_items_resolve_cleanly() {
        assert_eq!(ALL_SETTINGS_PAGES.len(), 20);
        for meta in ALL_SETTINGS_PAGES {
            assert_eq!(
                resolve_initial_page(Some(meta.page_id)),
                meta.page_id,
                "canonical page_id `{}` must resolve to itself",
                meta.page_id
            );
        }
        let idx = build_settings_search_index();
        for item in &idx {
            assert_eq!(
                resolve_initial_page(Some(item.page_id)),
                item.page_id,
                "search item `{}` targets unmapped page_id `{}`",
                item.title_en,
                item.page_id
            );
        }
    }
}
