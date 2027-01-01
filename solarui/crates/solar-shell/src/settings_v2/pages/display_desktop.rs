// ==============================================================================
// SolarUI Settings v2 — Display, Desktop Clock & Taskbar Pages
// 1. Display (Interactive Cairo Monitor Arrangement + Zero-DropDown Popovers +
//    15s/Esc Safe Black-Screen Revert Guard)
// 2. Desktop Clock (Visual Pixel Clock Style Gallery + Live Config)
// 3. Taskbar (ColorOS/OriginOS Grouped Controls + Hollow-Ring Sliders + Presets)
// ==============================================================================

use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, DrawingArea, GestureClick, Grid, Label, Orientation, Overlay,
    ScrolledWindow,
};
use solar_common::{t, SolarConfig};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::display_settings_gui::{
    can_disable_output, effective_logical_dims, execute_temporary_output_snapshot,
    get_detected_outputs, normalize_transform_kdl, normalize_vrr_mode,
    revert_output_snapshot_best_effort, show_revert_confirmation_dialog, OutputDetails,
    OutputLiveSnapshot,
};
use crate::living_flow::FluidCloudTone;
use crate::pixel_clock::{PixelClockConfig, PixelClockStyle};
use crate::settings_v2::components::{
    cairo_rounded_rect, corner_check_badge, row_action, row_picker, row_segmented, row_slider,
    row_switch, section_label, GroupedCard, RowIcon,
};
use crate::settings_v2::pages::{page_canvas, set_status_pill, status_pill, PageCtx};

// ==============================================================================
// 1. DISPLAY (`display`)
// ==============================================================================

pub fn build_display_page(ctx: &PageCtx) -> ScrolledWindow {
    let (scroll, col) = page_canvas(
        ctx,
        t("Ekran", "Display"),
        t(
            "Çoklu monitör yerleşimi, çözünürlük, yenileme hızı, VRR ve 15 sn güvenli geri alma koruması",
            "Multi-monitor layout, resolution, refresh rate, VRR, and 15s safe revert protection",
        ),
    );

    let outputs: Rc<RefCell<Vec<OutputDetails>>> = Rc::new(RefCell::new(get_detected_outputs()));
    let selected_idx = Rc::new(Cell::new(0usize));
    let status_lbl = status_pill("");

    // ── Interactive Monitor Arrangement Canvas ────────────────────────────────
    col.append(&section_label(t("Bağlı ekranlar", "Connected displays")));

    let canvas_card = GtkBox::new(Orientation::Vertical, 10);
    canvas_card.add_css_class("v2-card-padded");

    let rects_cache: Rc<RefCell<Vec<(usize, f64, f64, f64, f64)>>> =
        Rc::new(RefCell::new(Vec::new()));

    let canvas = DrawingArea::new();
    canvas.set_content_height(156);
    canvas.set_hexpand(true);
    {
        let outs = outputs.clone();
        let sel = selected_idx.clone();
        let rects = rects_cache.clone();
        let rgb = ctx.accent_rgb.clone();
        let light = ctx.is_light.clone();
        canvas.set_draw_func(move |_, cr, w, h| {
            let wf = w as f64;
            let hf = h as f64;
            let list = outs.borrow();
            let mut hit_rects = rects.borrow_mut();
            hit_rects.clear();

            if list.is_empty() {
                cr.set_source_rgba(0.5, 0.54, 0.62, 0.6);
                cr.select_font_face(
                    "Google Sans Flex",
                    cairo::FontSlant::Normal,
                    cairo::FontWeight::Normal,
                );
                cr.set_font_size(13.5);
                let msg = t(
                    "Niri ekran bilgisi alınamadı (canlı oturum dışı)",
                    "No active Niri displays detected",
                );
                if let Ok(ext) = cr.text_extents(msg) {
                    cr.move_to((wf - ext.width()) * 0.5, (hf + ext.height()) * 0.5);
                    let _ = cr.show_text(msg);
                }
                return;
            }

            // Compute bounding box of all monitors
            let mut min_x = f64::MAX;
            let mut min_y = f64::MAX;
            let mut max_x = f64::MIN;
            let mut max_y = f64::MIN;
            let mut boxes = Vec::new();
            for o in list.iter() {
                let (lw, lh) = effective_logical_dims(
                    o.current_width.max(1280),
                    o.current_height.max(720),
                    o.scale.max(0.5),
                    &o.transform,
                );
                let x = o.logical_x as f64;
                let y = o.logical_y as f64;
                let bw = lw.max(320) as f64;
                let bh = lh.max(200) as f64;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x + bw);
                max_y = max_y.max(y + bh);
                boxes.push((x, y, bw, bh));
            }

            let span_x = (max_x - min_x).max(1.0);
            let span_y = (max_y - min_y).max(1.0);
            let scale = ((wf - 44.0) / span_x)
                .min((hf - 36.0) / span_y)
                .min(0.11)
                .max(0.01);
            let total_w = span_x * scale;
            let total_h = span_y * scale;
            let off_x = (wf - total_w) * 0.5;
            let off_y = (hf - total_h) * 0.5;

            let (ar, ag, ab) = rgb.get();
            let is_l = light.get();

            for (i, (o, (bx, by, bw, bh))) in list.iter().zip(boxes.iter()).enumerate() {
                let rx = off_x + (bx - min_x) * scale;
                let ry = off_y + (by - min_y) * scale;
                let rw = (bw * scale).max(118.0);
                let rh = (bh * scale).max(74.0);
                hit_rects.push((i, rx, ry, rw, rh));

                let active = i == sel.get();
                cairo_rounded_rect(cr, rx, ry, rw, rh, 14.0);
                if active {
                    cr.set_source_rgba(
                        ar as f64 / 255.0,
                        ag as f64 / 255.0,
                        ab as f64 / 255.0,
                        if is_l { 0.14 } else { 0.22 },
                    );
                } else if is_l {
                    cr.set_source_rgba(0.10, 0.14, 0.22, 0.055);
                } else {
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.06);
                }
                let _ = cr.fill_preserve();

                if active {
                    cr.set_source_rgba(ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0, 0.92);
                    cr.set_line_width(2.0);
                } else {
                    cr.set_source_rgba(
                        if is_l { 0.10 } else { 1.0 },
                        if is_l { 0.14 } else { 1.0 },
                        if is_l { 0.22 } else { 1.0 },
                        0.16,
                    );
                    cr.set_line_width(1.1);
                }
                let _ = cr.stroke();

                // Monitor name & mode text centered inside rectangle
                cr.select_font_face(
                    "Google Sans Flex",
                    cairo::FontSlant::Normal,
                    cairo::FontWeight::Bold,
                );
                cr.set_font_size(13.0);
                if is_l {
                    cr.set_source_rgb(0.08, 0.10, 0.15);
                } else {
                    cr.set_source_rgb(0.95, 0.96, 0.98);
                }
                let title = if o.is_primary {
                    format!("{} · {}", o.name, t("Birincil", "Primary"))
                } else {
                    o.name.clone()
                };
                if let Ok(ext) = cr.text_extents(&title) {
                    cr.move_to(rx + (rw - ext.width()) * 0.5, ry + rh * 0.45);
                    let _ = cr.show_text(&title);
                }

                cr.select_font_face(
                    "Google Sans Flex",
                    cairo::FontSlant::Normal,
                    cairo::FontWeight::Normal,
                );
                cr.set_font_size(11.0);
                if is_l {
                    cr.set_source_rgba(0.25, 0.30, 0.38, 0.85);
                } else {
                    cr.set_source_rgba(0.70, 0.74, 0.82, 0.85);
                }
                let sub = format!(
                    "{}x{} · {:.0}Hz · {:.0}%",
                    o.current_width,
                    o.current_height,
                    o.current_refresh_mhz as f64 / 1000.0,
                    o.scale * 100.0
                );
                if let Ok(ext) = cr.text_extents(&sub) {
                    cr.move_to(rx + (rw - ext.width()) * 0.5, ry + rh * 0.68);
                    let _ = cr.show_text(&sub);
                }
            }
        });
    }
    canvas_card.append(&canvas);
    col.append(&canvas_card);

    // Dynamic selected-monitor settings container
    let detail_holder = GtkBox::new(Orientation::Vertical, 12);
    col.append(&detail_holder);

    let rebuild_slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));

    let rebuild_monitor_panel: Rc<dyn Fn()> = {
        let outs = outputs.clone();
        let sel = selected_idx.clone();
        let holder_w = detail_holder.downgrade();
        let ctx_c = ctx.clone();
        let canvas_w = canvas.downgrade();
        let st_c = status_lbl.clone();
        let reb_slot = rebuild_slot.clone();

        Rc::new(move || {
            let Some(holder) = holder_w.upgrade() else {
                return;
            };
            while let Some(ch) = holder.first_child() {
                holder.remove(&ch);
            }
            let list = outs.borrow();
            let Some(out) = list.get(sel.get()).cloned() else {
                let mut empty_card = GroupedCard::new();
                let (r, _) = row_action(
                    Some(RowIcon {
                        icon_name: "video-display-symbolic",
                        top_hex: "#60a5fa",
                        bottom_hex: "#2563eb",
                    }),
                    t("Ekranları yeniden tara", "Rescan displays"),
                    Some(t(
                        "Bağlı Wayland/Niri monitörlerini sorgular",
                        "Queries connected Wayland/Niri outputs",
                    )),
                    t("Yenile", "Refresh"),
                    false,
                    {
                        let outs_r = outs.clone();
                        let sel_r = sel.clone();
                        let cw = canvas_w.clone();
                        let rs = reb_slot.clone();
                        move |_| {
                            *outs_r.borrow_mut() = get_detected_outputs();
                            sel_r.set(0);
                            if let Some(c) = cw.upgrade() {
                                c.queue_draw();
                            }
                            if let Some(f) = rs.borrow().as_ref().cloned() {
                                gtk4::glib::idle_add_local_once(move || f());
                            }
                        }
                    },
                );
                empty_card.add_row(&r, true);
                holder.append(&empty_card.into_widget());
                return;
            };

            let proposed = Rc::new(RefCell::new(OutputLiveSnapshot::from_details(&out)));
            let original = OutputLiveSnapshot::from_details(&out);
            let vrr_supported = out.vrr_supported;

            holder.append(&section_label(&format!(
                "{} — {}",
                out.name,
                if out.description.is_empty() {
                    t("Ekran yapılandırması", "Display settings")
                } else {
                    out.description.as_str()
                }
            )));

            let mut card = GroupedCard::new();

            // Enabled toggle (protected against disabling last screen)
            let can_off = can_disable_output(&list, &out.name);
            let (en_row, en_sw) = row_switch(
                Some(RowIcon {
                    icon_name: "video-display-symbolic",
                    top_hex: "#60a5fa",
                    bottom_hex: "#2563eb",
                }),
                t("Ekran etkin", "Display enabled"),
                Some(if can_off {
                    t(
                        "Bu monitörü geçici olarak kapatıp açabilirsiniz",
                        "Enable or disable this monitor",
                    )
                } else {
                    t(
                        "Son etkin ekran güvenlik nedeniyle kapatılamaz",
                        "Last active display cannot be disabled",
                    )
                }),
                out.enabled,
                {
                    let prop = proposed.clone();
                    move |on| {
                        prop.borrow_mut().enabled = on;
                    }
                },
            );
            en_sw.set_sensitive(can_off);
            card.add_row(&en_row, true);

            // Resolution & Refresh Rate Popover Picker (ZERO GtkDropDown!)
            let mut mode_labels: Vec<String> = Vec::new();
            let mut mode_values: Vec<String> = Vec::new();
            let mut cur_mode_idx = 0usize;
            for (i, m) in out.modes.iter().enumerate() {
                let hz = m.refresh_mhz as f64 / 1000.0;
                let pref = if m.is_preferred {
                    format!(" ({})", t("Önerilen", "Preferred"))
                } else {
                    String::new()
                };
                mode_labels.push(format!("{} × {}  ·  {:.2} Hz{}", m.width, m.height, hz, pref));
                mode_values.push(format!("{}x{}@{:.3}", m.width, m.height, hz));
                if m.width == out.current_width
                    && m.height == out.current_height
                    && (m.refresh_mhz as i64 - out.current_refresh_mhz as i64).abs() < 500
                {
                    cur_mode_idx = i;
                }
            }
            if mode_labels.is_empty() {
                let cur = format!(
                    "{} × {}  ·  {:.0} Hz",
                    out.current_width,
                    out.current_height,
                    out.current_refresh_mhz as f64 / 1000.0
                );
                mode_labels.push(cur);
                mode_values.push(format!(
                    "{}x{}@{:.3}",
                    out.current_width,
                    out.current_height,
                    out.current_refresh_mhz as f64 / 1000.0
                ));
            }

            let (mode_btn, _, _) = row_picker(
                None,
                t("Çözünürlük ve yenileme hızı", "Resolution & refresh rate"),
                None,
                mode_labels,
                cur_mode_idx,
                ctx_c.accent_rgb.clone(),
                ctx_c.is_light.clone(),
                {
                    let prop = proposed.clone();
                    let vals = mode_values;
                    move |idx, _| {
                        if let Some(m) = vals.get(idx) {
                            let mut p = prop.borrow_mut();
                            p.mode = Some(m.clone());
                            p.custom_mode = false;
                        }
                    }
                },
            );
            card.add_row(&mode_btn, false);

            // Display Scale Picker
            let scales = [0.75, 0.85, 1.0, 1.15, 1.25, 1.5, 1.75, 2.0];
            let scale_labels: Vec<String> =
                scales.iter().map(|s| format!("{:.0}%", s * 100.0)).collect();
            let cur_sc = scales
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    (**a - out.scale)
                        .abs()
                        .partial_cmp(&(**b - out.scale).abs())
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|(i, _)| i)
                .unwrap_or(2);
            let (scale_btn, _, _) = row_picker(
                None,
                t("Ölçeklendirme", "Display scale"),
                Some(t(
                    "HiDPI keskinliği ve arayüz boyutu",
                    "HiDPI crispness and interface scaling",
                )),
                scale_labels,
                cur_sc,
                ctx_c.accent_rgb.clone(),
                ctx_c.is_light.clone(),
                {
                    let prop = proposed.clone();
                    move |idx, _| {
                        if let Some(&sc) = scales.get(idx) {
                            prop.borrow_mut().scale = sc;
                        }
                    }
                },
            );
            card.add_row(&scale_btn, false);

            // Orientation / Rotation Picker
            let transforms = ["normal", "90", "180", "270"];
            let transform_labels = vec![
                t("Yatay (Normal)", "Landscape (Normal)").to_string(),
                t("Dikey (90°)", "Portrait (90°)").to_string(),
                t("Ters Yatay (180°)", "Flipped (180°)").to_string(),
                t("Dikey (270°)", "Portrait (270°)").to_string(),
            ];
            let cur_tr = transforms
                .iter()
                .position(|&x| x == normalize_transform_kdl(&out.transform))
                .unwrap_or(0);
            let (rot_btn, _, _) = row_picker(
                None,
                t("Yönlendirme", "Orientation"),
                None,
                transform_labels,
                cur_tr,
                ctx_c.accent_rgb.clone(),
                ctx_c.is_light.clone(),
                {
                    let prop = proposed.clone();
                    move |idx, _| {
                        if let Some(&tr) = transforms.get(idx) {
                            prop.borrow_mut().transform = tr.to_string();
                        }
                    }
                },
            );
            card.add_row(&rot_btn, false);

            // VRR Segmented Pill
            let cur_vrr = match normalize_vrr_mode(&out.vrr_mode) {
                "on-demand" => 1,
                "on" => 2,
                _ => 0,
            };
            let (vrr_row, vrr_btns) = row_segmented(
                None,
                t("Değişken yenileme (VRR)", "Variable refresh rate (VRR)"),
                Some(if vrr_supported {
                    t(
                        "FreeSync / G-Sync uyumlu akıcı kare zamanlaması",
                        "FreeSync / G-Sync adaptive frame pacing",
                    )
                } else {
                    t(
                        "Bu monitör VRR desteği bildirmiyor",
                        "Monitor did not report VRR support",
                    )
                }),
                &[
                    t("Kapalı", "Off"),
                    t("Oyunlarda", "On-Demand"),
                    t("Her zaman", "Always"),
                ],
                cur_vrr,
                {
                    let prop = proposed.clone();
                    move |idx| {
                        prop.borrow_mut().vrr = match idx {
                            1 => "on-demand".to_string(),
                            2 => "on".to_string(),
                            _ => "off".to_string(),
                        };
                    }
                },
            );
            if !vrr_supported {
                for b in &vrr_btns {
                    b.set_sensitive(false);
                }
            }
            card.add_row(&vrr_row, false);

            // Apply Display Changes with Safe 15s / Esc Revert Confirmation Guard
            let (apply_row, _) = row_action(
                None,
                t("Ekran değişikliklerini uygula", "Apply display changes"),
                Some(t(
                    "15 saniye içinde onaylanmazsa önceki çalışan ayarlara döner",
                    "Reverts to previous working mode if not confirmed within 15s",
                )),
                t("Uygula", "Apply"),
                true,
                {
                    let prop = proposed.clone();
                    let orig = original.clone();
                    let st_apply = st_c.clone();
                    let cloud = ctx_c.fluid_cloud.clone();
                    let cw = canvas_w.clone();
                    let outs_r = outs.clone();
                    let sel_r = sel.clone();
                    let rs = reb_slot.clone();
                    move |btn| {
                        let target = prop.borrow().clone();
                        match execute_temporary_output_snapshot(&target, vrr_supported) {
                            Ok(_) => {
                                let st_done = st_apply.clone();
                                let cloud_done = cloud.clone();
                                let cw_done = cw.clone();
                                let outs_done = outs_r.clone();
                                let sel_done = sel_r.clone();
                                let rs_done = rs.clone();
                                show_revert_confirmation_dialog(
                                    btn,
                                    orig.clone(),
                                    target,
                                    vrr_supported,
                                    Rc::new(move |kept, msg| {
                                        // Note: show_revert_confirmation_dialog already calls
                                        // persist_confirmed_output(&proposed) when kept == true.
                                        if kept {
                                            set_status_pill(&st_done, &msg, "ok");
                                            cloud_done.widget().set_visible(true);
                                            cloud_done.pulse(
                                                t(
                                                    "Ekran ayarları kaydedildi",
                                                    "Display settings saved",
                                                ),
                                                FluidCloudTone::Success,
                                                false,
                                            );
                                        } else {
                                            set_status_pill(&st_done, &msg, "warn");
                                        }
                                        let refreshed = get_detected_outputs();
                                        if sel_done.get() >= refreshed.len() {
                                            sel_done.set(0);
                                        }
                                        *outs_done.borrow_mut() = refreshed;
                                        if let Some(c) = cw_done.upgrade() {
                                            c.queue_draw();
                                        }
                                        if let Some(f) = rs_done.borrow().as_ref().cloned() {
                                            gtk4::glib::idle_add_local_once(move || f());
                                        }
                                    }),
                                );
                            }
                            Err(e) => {
                                revert_output_snapshot_best_effort(&orig, vrr_supported);
                                set_status_pill(&st_apply, &e.to_string(), "danger");
                            }
                        }
                    }
                },
            );
            card.add_row(&apply_row, false);

            holder.append(&card.into_widget());
        })
    };
    *rebuild_slot.borrow_mut() = Some(rebuild_monitor_panel.clone());
    {
        let clear_rs = rebuild_slot.clone();
        detail_holder.connect_destroy(move |_| {
            *clear_rs.borrow_mut() = None;
        });
    }

    // Click on monitor rectangle in canvas switches selected monitor
    {
        let click = GestureClick::new();
        let rects = rects_cache.clone();
        let sel = selected_idx.clone();
        let cw = canvas.downgrade();
        let reb = rebuild_monitor_panel.clone();
        click.connect_pressed(move |_, _, x, y| {
            for &(idx, rx, ry, rw, rh) in rects.borrow().iter() {
                if x >= rx && x <= rx + rw && y >= ry && y <= ry + rh {
                    sel.set(idx);
                    if let Some(c) = cw.upgrade() {
                        c.queue_draw();
                    }
                    reb();
                    break;
                }
            }
        });
        canvas.add_controller(click);
    }

    rebuild_monitor_panel();

    // Global Text Scale Card
    col.append(&section_label(t("Metin ölçeği", "Text scaling")));
    let cfg = SolarConfig::load();
    let mut text_card = GroupedCard::new();
    let (ts_row, _, _) = row_slider(
        None,
        t("Sistem metin büyütme faktörü", "System text scaling factor"),
        Some(t(
            "GTK ve Adwaita uygulamalarındaki metin boyutunu ayarlar",
            "Adjusts global typography scale for GTK/Adwaita applications",
        )),
        0.85,
        1.50,
        0.05,
        cfg.display.text_scale.clamp(0.85, 1.50),
        |v| format!("{:.0}%", v * 100.0),
        |v| {
            let clean = (v * 20.0).round() / 20.0;
            let _ = SolarConfig::update(|c| {
                c.display.text_scale = clean;
            });
            let _ = std::process::Command::new("gsettings")
                .args([
                    "set",
                    "org.gnome.desktop.interface",
                    "text-scaling-factor",
                    &format!("{:.2}", clean),
                ])
                .spawn();
        },
    );
    text_card.add_row(&ts_row, false);
    col.append(&text_card.into_widget());
    col.append(&status_lbl);

    scroll
}

// ==============================================================================
// 2. DESKTOP CLOCK (`clock`)
// ==============================================================================

pub fn build_clock_page(ctx: &PageCtx) -> ScrolledWindow {
    let (scroll, col) = page_canvas(
        ctx,
        t("Masaüstü saati", "Desktop clock"),
        t(
            "Pixel esintili masaüstü saat katmanı stilleri, opaklık ve görünürlük ayarları",
            "Pixel-inspired desktop clock overlay styles, opacity, and widget visibility",
        ),
    );

    let clock_cfg = Rc::new(RefCell::new(PixelClockConfig::load()));

    // Visual Style Tile Gallery (OriginOS 6 Font/Clock tile grid with corner check)
    col.append(&section_label(t("Saat stili galerisi", "Clock style gallery")));

    let styles = [
        (PixelClockStyle::BoldHorizontal, "12:45", t("Kalın Yatay", "Bold Horizontal")),
        (PixelClockStyle::StackedVertical, "12\n45", t("Dikey Katman", "Stacked Vertical")),
        (PixelClockStyle::Outline, "12:45", t("Çizgisel", "Outline")),
        (PixelClockStyle::AnalogBold, "◯", t("Analog Kalın", "Analog Bold")),
        (PixelClockStyle::AnalogOutline, "◌", t("Analog İnce", "Analog Outline")),
        (PixelClockStyle::AnalogTachymeter, "◎", t("Takimetre", "Tachymeter")),
    ];

    let style_grid = Grid::new();
    style_grid.set_row_spacing(10);
    style_grid.set_column_spacing(10);
    style_grid.set_column_homogeneous(true);

    let tile_states: Rc<
        RefCell<Vec<(PixelClockStyle, gtk4::glib::WeakRef<Button>, Rc<Cell<bool>>, gtk4::glib::WeakRef<DrawingArea>)>>,
    > = Rc::new(RefCell::new(Vec::new()));
    let mut tile_btns: Vec<(PixelClockStyle, Button)> = Vec::new();

    for (idx, (st, glyph, name)) in styles.iter().enumerate() {
        let is_act = Rc::new(Cell::new(*st == clock_cfg.borrow().style));
        let btn = Button::new();
        btn.add_css_class("v2-choice-card");
        if is_act.get() {
            btn.add_css_class("v2-choice-active");
        }

        let ov = Overlay::new();
        let v = GtkBox::new(Orientation::Vertical, 4);
        v.set_halign(Align::Center);
        v.set_margin_top(10);
        v.set_margin_bottom(10);

        let g = Label::new(Some(glyph));
        g.add_css_class("v2-hero-num");
        g.set_justify(gtk4::Justification::Center);
        v.append(&g);

        let nl = Label::new(Some(name));
        nl.add_css_class("v2-row-sub");
        v.append(&nl);

        ov.set_child(Some(&v));
        let badge = corner_check_badge(is_act.clone(), ctx.accent_rgb.clone());
        ov.add_overlay(&badge);
        btn.set_child(Some(&ov));

        tile_states.borrow_mut().push((
            st.clone(),
            btn.downgrade(),
            is_act,
            badge.downgrade(),
        ));
        tile_btns.push((st.clone(), btn.clone()));
        style_grid.attach(&btn, (idx % 3) as i32, (idx / 3) as i32, 1, 1);
    }

    for (st, btn) in tile_btns {
        let all = tile_states.clone();
        let cfg_c = clock_cfg.clone();
        let cloud = ctx.fluid_cloud.clone();
        btn.connect_clicked(move |_| {
            for (s, bw, c, badge_w) in all.borrow().iter() {
                let on = *s == st;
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
            let mut cc = cfg_c.borrow_mut();
            cc.style = st.clone();
            let _ = cc.save();
            cloud.widget().set_visible(true);
            cloud.pulse(
                t("Saat stili güncellendi", "Clock style updated"),
                FluidCloudTone::Success,
                false,
            );
        });
    }
    col.append(&style_grid);

    // Controls Grouped Card
    col.append(&section_label(t("Görünürlük ve görünüm", "Visibility & appearance")));
    let mut card = GroupedCard::new();
    let cur = clock_cfg.borrow().clone();

    let (en_row, _) = row_switch(
        Some(RowIcon {
            icon_name: "preferences-system-time-symbolic",
            top_hex: "#f59e0b",
            bottom_hex: "#b45309",
        }),
        t("Masaüstü saatini etkinleştir", "Enable desktop clock"),
        Some(t(
            "Masaüstü arka planında kayan saat katmanı gösterir",
            "Displays floating clock overlay on the desktop backdrop",
        )),
        cur.enabled,
        {
            let cfg_c = clock_cfg.clone();
            move |on| {
                let mut c = cfg_c.borrow_mut();
                c.enabled = on;
                let _ = c.save();
            }
        },
    );
    card.add_row(&en_row, true);

    let (op_row, _, _) = row_slider(
        None,
        t("Rakam opaklığı", "Numeral opacity"),
        None,
        0.2,
        1.0,
        0.05,
        cur.numeral_opacity,
        |v| format!("{:.0}%", v * 100.0),
        {
            let cfg_c = clock_cfg.clone();
            move |v| {
                let mut c = cfg_c.borrow_mut();
                c.numeral_opacity = v.clamp(0.2, 1.0);
                let _ = c.save();
            }
        },
    );
    card.add_row(&op_row, false);

    let (date_row, _) = row_switch(
        None,
        t("Tarih göster", "Show date"),
        None,
        cur.show_date,
        {
            let cfg_c = clock_cfg.clone();
            move |on| {
                let mut c = cfg_c.borrow_mut();
                c.show_date = on;
                let _ = c.save();
            }
        },
    );
    card.add_row(&date_row, false);

    let (sec_row, _) = row_switch(
        None,
        t("Saniye göster", "Show seconds"),
        None,
        cur.show_seconds,
        {
            let cfg_c = clock_cfg.clone();
            move |on| {
                let mut c = cfg_c.borrow_mut();
                c.show_seconds = on;
                let _ = c.save();
            }
        },
    );
    card.add_row(&sec_row, false);

    let (bat_row, _) = row_switch(
        None,
        t("Pil hapı göster", "Show battery pill"),
        None,
        cur.show_battery_pill,
        {
            let cfg_c = clock_cfg.clone();
            move |on| {
                let mut c = cfg_c.borrow_mut();
                c.show_battery_pill = on;
                let _ = c.save();
            }
        },
    );
    card.add_row(&bat_row, false);

    let (launch_row, _) = row_action(
        None,
        t("Masaüstü saatini yeniden başlat", "Restart desktop clock"),
        Some(t(
            "Değişiklikleri aktif katmanda anında görmek için saati yeniler",
            "Reloads the desktop clock overlay with saved preferences",
        )),
        t("Başlat / Yenile", "Launch / Reload"),
        true,
        {
            let cloud = ctx.fluid_cloud.clone();
            move |_| {
                let _ = std::process::Command::new("pkill")
                    .args(["-f", "solar-shell.*pixel-clock"])
                    .status();
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).arg("pixel-clock").spawn();
                }
                cloud.widget().set_visible(true);
                cloud.pulse(
                    t("Masaüstü saati başlatıldı", "Desktop clock launched"),
                    FluidCloudTone::Success,
                    false,
                );
            }
        },
    );
    card.add_row(&launch_row, false);

    col.append(&card.into_widget());
    scroll
}

// ==============================================================================
// 3. TASKBAR (`taskbar`)
// ==============================================================================

pub fn build_taskbar_page(ctx: &PageCtx) -> ScrolledWindow {
    let (scroll, col) = page_canvas(
        ctx,
        t("Görev çubuğu", "Taskbar"),
        t(
            "İsteğe bağlı SolarUI alt görev çubuğu boyut, opaklık ve bileşen ayarları",
            "Optional SolarUI bottom taskbar dimensions, opacity, and tray modules",
        ),
    );

    let cfg = SolarConfig::load();
    let tb = cfg.taskbar.clone();

    col.append(&section_label(t("Temel yapılandırma", "Core configuration")));
    let mut main_card = GroupedCard::new();

    let (en_row, _) = row_switch(
        Some(RowIcon {
            icon_name: "view-paged-symbolic",
            top_hex: "#2dd4bf",
            bottom_hex: "#0d9488",
        }),
        t("SolarUI görev çubuğunu etkinleştir", "Enable SolarUI taskbar"),
        Some(t(
            "Alt kenarda sabitlenmiş uygulama ve açık pencere çubuğu gösterir",
            "Displays bottom panel with pinned launchers and open window list",
        )),
        tb.enabled,
        {
            let cloud = ctx.fluid_cloud.clone();
            move |on| {
                let _ = SolarConfig::update(|c| {
                    c.taskbar.enabled = on;
                });
                let _ = crate::noctalia_config::sync_taskbar_state(on);
                crate::settings_gui::restart_taskbar_if_enabled();
                cloud.widget().set_visible(true);
                cloud.pulse(
                    if on {
                        t("Görev çubuğu etkinleştirildi", "Taskbar enabled")
                    } else {
                        t("Görev çubuğu kapatıldı", "Taskbar disabled")
                    },
                    FluidCloudTone::Success,
                    false,
                );
            }
        },
    );
    main_card.add_row(&en_row, true);

    let theme_idx = if tb.theme_mode == "light" { 1 } else { 0 };
    let (th_row, _) = row_segmented(
        None,
        t("Çubuk teması", "Taskbar theme"),
        None,
        &[t("Koyu", "Dark"), t("Açık", "Light")],
        theme_idx,
        |idx| {
            let mode = if idx == 1 { "light" } else { "dark" };
            let _ = SolarConfig::update(|c| {
                c.taskbar.theme_mode = mode.to_string();
            });
            crate::settings_gui::restart_taskbar_if_enabled();
        },
    );
    main_card.add_row(&th_row, false);

    let slider_sync_guard = Rc::new(Cell::new(false));

    let (h_row, h_scale, _) = row_slider(
        None,
        t("Yükseklik", "Height"),
        None,
        36.0,
        58.0,
        2.0,
        tb.height as f64,
        |v| format!("{} px", v.round() as i32),
        {
            let g = slider_sync_guard.clone();
            move |v| {
                if g.get() {
                    return;
                }
                let _ = SolarConfig::update(|c| {
                    c.taskbar.height = v.round() as i32;
                });
                crate::settings_gui::restart_taskbar_if_enabled();
            }
        },
    );
    main_card.add_row(&h_row, false);

    let (ic_row, ic_scale, _) = row_slider(
        None,
        t("İkon boyutu", "Icon size"),
        None,
        16.0,
        32.0,
        2.0,
        tb.icon_size as f64,
        |v| format!("{} px", v.round() as i32),
        {
            let g = slider_sync_guard.clone();
            move |v| {
                if g.get() {
                    return;
                }
                let _ = SolarConfig::update(|c| {
                    c.taskbar.icon_size = v.round() as i32;
                });
                crate::settings_gui::restart_taskbar_if_enabled();
            }
        },
    );
    main_card.add_row(&ic_row, false);

    let (op_row, _, _) = row_slider(
        None,
        t("Arka plan opaklığı", "Background opacity"),
        None,
        0.50,
        1.0,
        0.02,
        tb.opacity,
        |v| format!("{:.0}%", v * 100.0),
        |v| {
            let _ = SolarConfig::update(|c| {
                c.taskbar.opacity = v.clamp(0.5, 1.0);
            });
            crate::settings_gui::restart_taskbar_if_enabled();
        },
    );
    main_card.add_row(&op_row, false);

    let start_idx = if tb.start_menu_icon == "kickoff" { 1 } else { 0 };
    let (st_row, _) = row_segmented(
        None,
        t("Başlat menüsü ikonu", "Start menu icon"),
        None,
        &["Solar Logo", "Kickoff"],
        start_idx,
        |idx| {
            let icon = if idx == 1 { "kickoff" } else { "solar-logo" };
            let _ = SolarConfig::update(|c| {
                c.taskbar.start_menu_icon = icon.to_string();
            });
            crate::settings_gui::restart_taskbar_if_enabled();
        },
    );
    main_card.add_row(&st_row, false);

    col.append(&main_card.into_widget());

    // Modules & Presets
    col.append(&section_label(t("Bileşenler ve hızlı önayarlar", "Modules & quick presets")));
    let mut mod_card = GroupedCard::new();

    for (title, init, setter) in [
        (
            t("Sabitlenmiş uygulamalar", "Pinned applications"),
            tb.show_pinned,
            Box::new(|c: &mut SolarConfig, on: bool| c.taskbar.show_pinned = on)
                as Box<dyn Fn(&mut SolarConfig, bool)>,
        ),
        (
            t("Açık pencere listesi", "Open window buttons"),
            tb.show_tasks,
            Box::new(|c: &mut SolarConfig, on: bool| c.taskbar.show_tasks = on),
        ),
        (
            t("Sistem tepsisi (Wi-Fi / Ses / Güç)", "System tray"),
            tb.show_tray,
            Box::new(|c: &mut SolarConfig, on: bool| c.taskbar.show_tray = on),
        ),
        (
            t("Dijital saat", "Digital clock"),
            tb.show_clock,
            Box::new(|c: &mut SolarConfig, on: bool| c.taskbar.show_clock = on),
        ),
    ] {
        let (r, _) = row_switch(None, title, None, init, move |on| {
            let _ = SolarConfig::update(|c| setter(c, on));
            crate::settings_gui::restart_taskbar_if_enabled();
        });
        mod_card.add_row(&r, false);
    }

    let init_size_preset = if tb.height <= 40 {
        0
    } else if tb.height >= 50 {
        2
    } else {
        1
    };
    let (preset_row, _) = row_segmented(
        None,
        t("Hızlı boyut önayarı", "Quick size preset"),
        None,
        &[
            t("Kompakt", "Compact"),
            t("Dengeli", "Balanced"),
            t("Geniş", "Wide"),
        ],
        init_size_preset,
        {
            let cloud = ctx.fluid_cloud.clone();
            let h_w = h_scale.downgrade();
            let ic_w = ic_scale.downgrade();
            let g = slider_sync_guard.clone();
            move |idx| {
                let (h, ic) = match idx {
                    0 => (38, 18),
                    2 => (52, 26),
                    _ => (44, 22),
                };
                let _ = SolarConfig::update(|c| {
                    c.taskbar.height = h;
                    c.taskbar.icon_size = ic;
                });
                g.set(true);
                if let Some(s) = h_w.upgrade() {
                    s.set_value(h as f64);
                }
                if let Some(s) = ic_w.upgrade() {
                    s.set_value(ic as f64);
                }
                g.set(false);
                crate::settings_gui::restart_taskbar_if_enabled();
                cloud.widget().set_visible(true);
                cloud.pulse(
                    t("Görev çubuğu önayarı uygulandı", "Taskbar preset applied"),
                    FluidCloudTone::Success,
                    false,
                );
            }
        },
    );
    mod_card.add_row(&preset_row, false);

    col.append(&mod_card.into_widget());
    scroll
}
