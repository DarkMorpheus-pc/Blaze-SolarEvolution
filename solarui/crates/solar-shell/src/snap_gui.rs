use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Box as GtkBox, Button, CssProvider, Grid, IconTheme, Label, Orientation, Window,
};
use solar_common::{resolve_theme_tokens, t, BlazeAppearanceConfig, SolarConfig};
use std::process::Command;

pub fn launch_snap_window() {
    glib::set_prgname(Some("solar-snap"));
    glib::set_application_name("SolarUI");

    if let Err(err) = gtk4::init() {
        eprintln!("Failed to initialize GTK4 for Snap HUD: {}", err);
        return;
    }

    // Find the window that was focused before opening the HUD
    let target_win_id = get_target_window_id();

    let main_loop = glib::MainLoop::new(None, false);
    build_snap_ui(main_loop.clone(), target_win_id);
    main_loop.run();
}

fn get_target_window_id() -> Option<u64> {
    let output = Command::new("niri")
        .args(["msg", "-j", "windows"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let windows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).ok()?;
    for win in windows {
        let is_focused = win.get("is_focused").and_then(|v| v.as_bool()).unwrap_or(false);
        let app_id = win.get("app_id").and_then(|v| v.as_str()).unwrap_or("");
        if is_focused && !app_id.contains("solar-shell") && !app_id.contains("solar-snap") {
            return win.get("id").and_then(|v| v.as_u64());
        }
    }
    None
}

fn execute_snap_action(action: &'static str, target_id: Option<u64>) {
    let target = target_id;
    std::thread::spawn(move || {
        if let Some(id) = target {
            // First ensure target window is focused
            let _ = Command::new("niri")
                .args(["msg", "action", "focus-window", "--id", &id.to_string()])
                .status();
        }

        match action {
            // Template 1: 50 / 50
            "half-left" => {
                let _ = Command::new("niri").args(["msg", "action", "set-column-width", "50%"]).status();
                let _ = Command::new("niri").args(["msg", "action", "move-column-left"]).status();
            }
            "half-right" => {
                let _ = Command::new("niri").args(["msg", "action", "set-column-width", "50%"]).status();
                let _ = Command::new("niri").args(["msg", "action", "move-column-right"]).status();
            }

            // Template 2: 70 / 30
            "two-thirds-left" => {
                let _ = Command::new("niri").args(["msg", "action", "set-column-width", "67%"]).status();
                let _ = Command::new("niri").args(["msg", "action", "move-column-left"]).status();
            }
            "one-third-right" => {
                let _ = Command::new("niri").args(["msg", "action", "set-column-width", "33%"]).status();
                let _ = Command::new("niri").args(["msg", "action", "move-column-right"]).status();
            }

            // Template 3: 33 / 33 / 33
            "third-left" => {
                let _ = Command::new("niri").args(["msg", "action", "set-column-width", "33.33%"]).status();
                let _ = Command::new("niri").args(["msg", "action", "move-column-left"]).status();
            }
            "third-center" => {
                let _ = Command::new("niri").args(["msg", "action", "set-column-width", "33.33%"]).status();
                let _ = Command::new("niri").args(["msg", "action", "center-column"]).status();
            }
            "third-right" => {
                let _ = Command::new("niri").args(["msg", "action", "set-column-width", "33.33%"]).status();
                let _ = Command::new("niri").args(["msg", "action", "move-column-right"]).status();
            }

            // Template 4: 50% Left Full, Right Split Top/Bottom
            "split-left-full" => {
                let _ = Command::new("niri").args(["msg", "action", "set-column-width", "50%"]).status();
                let _ = Command::new("niri").args(["msg", "action", "reset-window-height"]).status();
            }
            "split-right-top" => {
                let _ = Command::new("niri").args(["msg", "action", "set-column-width", "50%"]).status();
                let _ = Command::new("niri").args(["msg", "action", "set-window-height", "-50%"]).status();
            }
            "split-right-bottom" => {
                let _ = Command::new("niri").args(["msg", "action", "set-column-width", "50%"]).status();
                let _ = Command::new("niri").args(["msg", "action", "set-window-height", "-50%"]).status();
            }

            // Template 5: 2x2 Grid (Four Quadrants)
            "quad-top-left" => {
                let _ = Command::new("niri").args(["msg", "action", "move-window-to-floating"]).status();
                let _ = Command::new("niri").args(["msg", "action", "set-window-width", "50%"]).status();
                let _ = Command::new("niri").args(["msg", "action", "set-window-height", "50%"]).status();
                let _ = Command::new("niri").args(["msg", "action", "move-floating-window", "-x", "-500", "-y", "-300"]).status();
            }
            "quad-top-right" => {
                let _ = Command::new("niri").args(["msg", "action", "move-window-to-floating"]).status();
                let _ = Command::new("niri").args(["msg", "action", "set-window-width", "50%"]).status();
                let _ = Command::new("niri").args(["msg", "action", "set-window-height", "50%"]).status();
                let _ = Command::new("niri").args(["msg", "action", "move-floating-window", "-x", "+500", "-y", "-300"]).status();
            }
            "quad-bottom-left" => {
                let _ = Command::new("niri").args(["msg", "action", "move-window-to-floating"]).status();
                let _ = Command::new("niri").args(["msg", "action", "set-window-width", "50%"]).status();
                let _ = Command::new("niri").args(["msg", "action", "set-window-height", "50%"]).status();
                let _ = Command::new("niri").args(["msg", "action", "move-floating-window", "-x", "-500", "-y", "+300"]).status();
            }
            "quad-bottom-right" => {
                let _ = Command::new("niri").args(["msg", "action", "move-window-to-floating"]).status();
                let _ = Command::new("niri").args(["msg", "action", "set-window-width", "50%"]).status();
                let _ = Command::new("niri").args(["msg", "action", "set-window-height", "50%"]).status();
                let _ = Command::new("niri").args(["msg", "action", "move-floating-window", "-x", "+500", "-y", "+300"]).status();
            }

            // Template 6: Center Focus (25% / 50% / 25%)
            "focus-left-sidebar" => {
                let _ = Command::new("niri").args(["msg", "action", "set-column-width", "25%"]).status();
                let _ = Command::new("niri").args(["msg", "action", "move-column-left"]).status();
            }
            "focus-center-main" => {
                let _ = Command::new("niri").args(["msg", "action", "set-column-width", "50%"]).status();
                let _ = Command::new("niri").args(["msg", "action", "center-column"]).status();
            }
            "focus-right-sidebar" => {
                let _ = Command::new("niri").args(["msg", "action", "set-column-width", "25%"]).status();
                let _ = Command::new("niri").args(["msg", "action", "move-column-right"]).status();
            }

            _ => {}
        }
    });
}

fn generate_snap_css(cfg: &BlazeAppearanceConfig) -> String {
    let tk = resolve_theme_tokens(cfg);
    let r_outer = tk.radius_window;
    let r_frame = tk.radius_control;
    let r_zone = tk.radius_inner.max(4);
    let card_shadow = if tk.is_glass {
        format!("{}, {}", tk.glass_top_highlight, tk.shadow_modal)
    } else {
        tk.shadow_modal.clone()
    };
    let close_hover_border = if tk.is_light {
        "rgba(185, 28, 28, 0.32)"
    } else {
        "rgba(239, 68, 68, 0.35)"
    };
    format!(
        r#"
        window {{
            background-color: transparent;
            font-family: "DM Sans", "Adwaita Sans", "Noto Sans", sans-serif;
            font-variation-settings: "opsz" 14;
        }}

        *:focus-visible {{
            outline: 2px solid {accent_focus};
            outline-offset: 2px;
        }}

        .snap-card {{
            background-color: {shell_bg};
            border: 1px solid {border_default};
            border-radius: {r_outer}px;
            padding: 16px;
            box-shadow: {card_shadow};
        }}

        .snap-header-label {{
            color: {tp};
            font-size: 14px;
            font-weight: 600;
            letter-spacing: -0.1px;
        }}

        .snap-close-btn {{
            background-color: transparent;
            background-image: none;
            color: {tm};
            border: 1px solid transparent;
            border-radius: {r_frame}px;
            min-width: 28px;
            min-height: 28px;
            padding: 0px;
            font-size: 13px;
            font-weight: 400;
            box-shadow: none;
            transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                        border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                        color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                        transform 150ms cubic-bezier(0.22, 1, 0.36, 1);
        }}

        .snap-close-btn image {{
            -gtk-icon-size: 16px;
        }}

        .snap-close-btn:hover {{
            background-color: {danger_soft};
            border-color: {close_hover_border};
            color: {danger};
        }}

        .snap-close-btn:active {{
            transform: scale(0.98);
        }}

        .snap-template-frame {{
            background-color: {surface_bg};
            border: 1px solid {border_subtle};
            border-radius: {r_frame}px;
            padding: 4px;
        }}

        .snap-zone {{
            background-color: {raised_bg};
            background-image: none;
            border: 1px solid {border_default};
            border-radius: {r_zone}px;
            box-shadow: none;
            padding: 0px;
            margin: 0px;
            transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                        border-color 150ms cubic-bezier(0.22, 1, 0.36, 1),
                        transform 150ms cubic-bezier(0.22, 1, 0.36, 1);
        }}

        .snap-zone:hover {{
            background-color: {accent};
            border-color: {accent};
            box-shadow: none;
        }}

        .snap-zone:active {{
            transform: scale(0.98);
        }}
    "#,
        accent_focus = tk.accent_focus_ring,
        shell_bg = tk.shell_bg,
        surface_bg = tk.surface_bg,
        raised_bg = tk.raised_bg,
        border_subtle = tk.border_subtle,
        border_default = tk.border_default,
        tp = tk.text_primary,
        tm = tk.text_muted,
        accent = tk.accent_hex,
        danger = tk.danger,
        danger_soft = tk.danger_soft,
        close_hover_border = close_hover_border,
        card_shadow = card_shadow,
        r_outer = r_outer,
        r_frame = r_frame,
        r_zone = r_zone,
    )
}

fn build_snap_ui(main_loop: glib::MainLoop, target_win_id: Option<u64>) {
    let init_cfg = SolarConfig::load().effective_appearance();
    if let Some(settings) = gtk4::Settings::default() {
        settings.set_gtk_application_prefer_dark_theme(!init_cfg.preset.is_light());
    }
    let provider = CssProvider::new();
    provider.load_from_string(&generate_snap_css(&init_cfg));
    let display = gdk::Display::default().expect("No default display");
    gtk4::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk4::STYLE_PROVIDER_PRIORITY_USER + 10,
    );
    let prov_watch = provider.clone();
    crate::appearance_sync::install_live_theme_watcher(move |next_cfg| {
        prov_watch.load_from_string(&generate_snap_css(next_cfg));
    });

    let window = Window::builder()
        .title(t("Pencere yerleşimi", "Window layout"))
        .default_width(452)
        .default_height(268)
        .resizable(false)
        .decorated(false)
        .build();

    let loop_quit = main_loop.clone();
    window.connect_close_request(move |_| {
        loop_quit.quit();
        glib::Propagation::Proceed
    });

    // Escape key closes HUD
    let key_controller = gtk4::EventControllerKey::new();
    let loop_quit_key = main_loop.clone();
    key_controller.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape {
            loop_quit_key.quit();
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    window.add_controller(key_controller);

    let root_card = GtkBox::new(Orientation::Vertical, 12);
    root_card.add_css_class("snap-card");

    // Header with title and symbolic close button
    let header_box = GtkBox::new(Orientation::Horizontal, 8);
    let title_label = Label::new(Some(t("Pencere yerleşimi", "Window layout")));
    title_label.add_css_class("snap-header-label");
    title_label.set_hexpand(true);
    title_label.set_halign(gtk4::Align::Start);
    title_label.set_valign(gtk4::Align::Center);
    header_box.append(&title_label);

    let icon_theme = IconTheme::for_display(&display);
    let close_btn = if icon_theme.has_icon("window-close-symbolic") {
        Button::from_icon_name("window-close-symbolic")
    } else {
        Button::with_label("✕")
    };
    close_btn.add_css_class("snap-close-btn");
    close_btn.set_tooltip_text(Some(t("Kapat", "Close")));
    let loop_quit_btn = main_loop.clone();
    close_btn.connect_clicked(move |_| {
        loop_quit_btn.quit();
    });
    header_box.append(&close_btn);
    root_card.append(&header_box);

    // 6 Template Cards Grid (3 Columns x 2 Rows)
    let grid = Grid::new();
    grid.set_column_spacing(12);
    grid.set_row_spacing(12);
    grid.set_hexpand(true);
    grid.set_vexpand(true);

    // Helper closure to create zone buttons
    let create_zone = |action_id: &'static str,
                       tooltip: &str,
                       target_id: Option<u64>,
                       loop_handle: glib::MainLoop|
     -> Button {
        let btn = Button::new();
        btn.add_css_class("snap-zone");
        btn.set_tooltip_text(Some(tooltip));
        btn.connect_clicked(move |_| {
            execute_snap_action(action_id, target_id);
            loop_handle.quit();
        });
        btn
    };

    // Template 1: [ 1/2 | 1/2 ]
    {
        let frame = GtkBox::new(Orientation::Horizontal, 4);
        frame.add_css_class("snap-template-frame");
        frame.set_size_request(128, 84);

        let z1 = create_zone(
            "half-left",
            t("Sol yarı (%50)", "Left half (50%)"),
            target_win_id,
            main_loop.clone(),
        );
        z1.set_hexpand(true);
        z1.set_vexpand(true);
        frame.append(&z1);

        let z2 = create_zone(
            "half-right",
            t("Sağ yarı (%50)", "Right half (50%)"),
            target_win_id,
            main_loop.clone(),
        );
        z2.set_hexpand(true);
        z2.set_vexpand(true);
        frame.append(&z2);

        grid.attach(&frame, 0, 0, 1, 1);
    }

    // Template 2: [ 67% | 33% ]
    {
        let frame = GtkBox::new(Orientation::Horizontal, 4);
        frame.add_css_class("snap-template-frame");
        frame.set_size_request(128, 84);

        let z1 = create_zone(
            "two-thirds-left",
            t("Sol geniş (%67)", "Left wide (67%)"),
            target_win_id,
            main_loop.clone(),
        );
        z1.set_hexpand(true);
        z1.set_vexpand(true);
        z1.set_size_request(80, 76);
        frame.append(&z1);

        let z2 = create_zone(
            "one-third-right",
            t("Sağ dar (%33)", "Right narrow (33%)"),
            target_win_id,
            main_loop.clone(),
        );
        z2.set_hexpand(true);
        z2.set_vexpand(true);
        z2.set_size_request(36, 76);
        frame.append(&z2);

        grid.attach(&frame, 1, 0, 1, 1);
    }

    // Template 3: [ 33% | 33% | 33% ]
    {
        let frame = GtkBox::new(Orientation::Horizontal, 4);
        frame.add_css_class("snap-template-frame");
        frame.set_size_request(128, 84);

        let z1 = create_zone(
            "third-left",
            t("Sol sütun (%33)", "Left column (33%)"),
            target_win_id,
            main_loop.clone(),
        );
        z1.set_hexpand(true);
        z1.set_vexpand(true);
        frame.append(&z1);

        let z2 = create_zone(
            "third-center",
            t("Orta sütun (%33)", "Center column (33%)"),
            target_win_id,
            main_loop.clone(),
        );
        z2.set_hexpand(true);
        z2.set_vexpand(true);
        frame.append(&z2);

        let z3 = create_zone(
            "third-right",
            t("Sağ sütun (%33)", "Right column (33%)"),
            target_win_id,
            main_loop.clone(),
        );
        z3.set_hexpand(true);
        z3.set_vexpand(true);
        frame.append(&z3);

        grid.attach(&frame, 2, 0, 1, 1);
    }

    // Template 4: [ 50% Left Full | 50% Right Split (Top/Bottom) ]
    {
        let frame = GtkBox::new(Orientation::Horizontal, 4);
        frame.add_css_class("snap-template-frame");
        frame.set_size_request(128, 84);

        let z_left = create_zone(
            "split-left-full",
            t("Sol tam (%50)", "Left full (50%)"),
            target_win_id,
            main_loop.clone(),
        );
        z_left.set_hexpand(true);
        z_left.set_vexpand(true);
        frame.append(&z_left);

        let right_box = GtkBox::new(Orientation::Vertical, 4);
        right_box.set_hexpand(true);
        right_box.set_vexpand(true);

        let z_top = create_zone(
            "split-right-top",
            t("Sağ üst", "Top right"),
            target_win_id,
            main_loop.clone(),
        );
        z_top.set_hexpand(true);
        z_top.set_vexpand(true);
        right_box.append(&z_top);

        let z_bottom = create_zone(
            "split-right-bottom",
            t("Sağ alt", "Bottom right"),
            target_win_id,
            main_loop.clone(),
        );
        z_bottom.set_hexpand(true);
        z_bottom.set_vexpand(true);
        right_box.append(&z_bottom);

        frame.append(&right_box);

        grid.attach(&frame, 0, 1, 1, 1);
    }

    // Template 5: 2x2 Grid (Four Quadrants)
    {
        let frame = Grid::new();
        frame.add_css_class("snap-template-frame");
        frame.set_column_spacing(4);
        frame.set_row_spacing(4);
        frame.set_size_request(128, 84);

        let z_tl = create_zone(
            "quad-top-left",
            t("Sol üst çeyrek", "Top-left quadrant"),
            target_win_id,
            main_loop.clone(),
        );
        z_tl.set_hexpand(true);
        z_tl.set_vexpand(true);
        frame.attach(&z_tl, 0, 0, 1, 1);

        let z_tr = create_zone(
            "quad-top-right",
            t("Sağ üst çeyrek", "Top-right quadrant"),
            target_win_id,
            main_loop.clone(),
        );
        z_tr.set_hexpand(true);
        z_tr.set_vexpand(true);
        frame.attach(&z_tr, 1, 0, 1, 1);

        let z_bl = create_zone(
            "quad-bottom-left",
            t("Sol alt çeyrek", "Bottom-left quadrant"),
            target_win_id,
            main_loop.clone(),
        );
        z_bl.set_hexpand(true);
        z_bl.set_vexpand(true);
        frame.attach(&z_bl, 0, 1, 1, 1);

        let z_br = create_zone(
            "quad-bottom-right",
            t("Sağ alt çeyrek", "Bottom-right quadrant"),
            target_win_id,
            main_loop.clone(),
        );
        z_br.set_hexpand(true);
        z_br.set_vexpand(true);
        frame.attach(&z_br, 1, 1, 1, 1);

        grid.attach(&frame, 1, 1, 1, 1);
    }

    // Template 6: Center Focus (25% / 50% / 25%)
    {
        let frame = GtkBox::new(Orientation::Horizontal, 4);
        frame.add_css_class("snap-template-frame");
        frame.set_size_request(128, 84);

        let z1 = create_zone(
            "focus-left-sidebar",
            t("Sol yan sütun (%25)", "Left sidebar (25%)"),
            target_win_id,
            main_loop.clone(),
        );
        z1.set_hexpand(true);
        z1.set_vexpand(true);
        z1.set_size_request(28, 76);
        frame.append(&z1);

        let z2 = create_zone(
            "focus-center-main",
            t("Orta ana alan (%50)", "Center main (50%)"),
            target_win_id,
            main_loop.clone(),
        );
        z2.set_hexpand(true);
        z2.set_vexpand(true);
        z2.set_size_request(56, 76);
        frame.append(&z2);

        let z3 = create_zone(
            "focus-right-sidebar",
            t("Sağ yan sütun (%25)", "Right sidebar (25%)"),
            target_win_id,
            main_loop.clone(),
        );
        z3.set_hexpand(true);
        z3.set_vexpand(true);
        z3.set_size_request(28, 76);
        frame.append(&z3);

        grid.attach(&frame, 2, 1, 1, 1);
    }

    root_card.append(&grid);
    window.set_child(Some(&root_card));
    window.present();
}
