// ==============================================================================
// SolarUI Settings v2 — Connectivity & Time Pages
// 1. Wi-Fi (ColorOS 16/17 Grouped Network Cards, Active Pill, Inline Password)
// 2. Bluetooth (Controller Toggle, Scan, Paired & Discovered Grouped Cards)
// 3. Date & Time (OriginOS 6 Live Digital Clock Hero + NTP + Searchable TZ)
// ==============================================================================

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, Entry, Image, Label, Orientation, PasswordEntry, Popover,
    PositionType, ScrolledWindow,
};
use solar_common::t;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::living_flow::FluidCloudTone;
use crate::settings_v2::components::{
    pack_row_icon, row_action, row_switch, run_async, section_label, GroupedCard, RowIcon,
};
use crate::settings_v2::pages::{page_canvas, set_status_pill, status_pill, PageCtx};
use crate::system_settings_tabs::{
    fetch_bt_snapshot, fetch_datetime_status, fetch_timezones_list, fetch_wifi_snapshot,
    format_localized_date, run_cmd_result, run_timedatectl_privileged, validate_manual_datetime,
    wifi_signal_icon, BtControllerSnapshot, WifiHardwareSnapshot,
};

// ==============================================================================
// 1. WI-FI (`wifi`)
// ==============================================================================

pub fn build_wifi_page(ctx: &PageCtx) -> ScrolledWindow {
    let (scroll, col) = page_canvas(
        ctx,
        "Wi-Fi",
        t(
            "Kablosuz ağlar, etkin bağlantılar ve hızlı şifre doğrulama",
            "Wireless networks, active connections, and quick credential sign-in",
        ),
    );

    let st_lbl = status_pill("");
    let body_box = GtkBox::new(Orientation::Vertical, 14);
    col.append(&body_box);
    col.append(&st_lbl);

    let refresh_slot: Rc<RefCell<Option<Rc<dyn Fn(bool)>>>> = Rc::new(RefCell::new(None));

    let render_wifi: Rc<dyn Fn(WifiHardwareSnapshot)> = {
        let body_w = body_box.downgrade();
        let st_c = st_lbl.clone();
        let cloud = ctx.fluid_cloud.clone();
        let ref_slot = refresh_slot.clone();

        Rc::new(move |snap: WifiHardwareSnapshot| {
            let Some(body) = body_w.upgrade() else {
                return;
            };
            while let Some(ch) = body.first_child() {
                body.remove(&ch);
            }

            // Master Wi-Fi radio toggle + Rescan
            let mut ctrl_card = GroupedCard::new();
            let sw_guard = Rc::new(Cell::new(false));
            let (radio_row, radio_sw) = row_switch(
                Some(RowIcon {
                    icon_name: "network-wireless-symbolic",
                    top_hex: "#38bdf8",
                    bottom_hex: "#1d6cf6",
                }),
                "Wi-Fi",
                Some(if !snap.has_wifi_adapter {
                    t(
                        "Kablosuz ağ bağdaştırıcısı algılanmadı",
                        "No wireless network adapter detected",
                    )
                } else if snap.radio_enabled {
                    t("Kablosuz radyo açık", "Wireless radio enabled")
                } else {
                    t("Kablosuz radyo kapalı", "Wireless radio disabled")
                }),
                snap.radio_enabled,
                {
                    let guard = sw_guard.clone();
                    let ref_c = ref_slot.clone();
                    let st = st_c.clone();
                    let cl = cloud.clone();
                    move |on| {
                        if guard.get() {
                            return;
                        }
                        let arg = if on { "on" } else { "off" };
                        let ref_done = ref_c.clone();
                        let st_done = st.clone();
                        let cl_done = cl.clone();
                        run_async(
                            move || run_cmd_result("nmcli", &["radio", "wifi", arg]),
                            move |res| match res {
                                Ok(_) => {
                                    cl_done.widget().set_visible(true);
                                    cl_done.pulse(
                                        if on {
                                            t("Wi-Fi açıldı", "Wi-Fi enabled")
                                        } else {
                                            t("Wi-Fi kapatıldı", "Wi-Fi disabled")
                                        },
                                        FluidCloudTone::Success,
                                        false,
                                    );
                                    if let Some(f) = ref_done.borrow().as_ref() {
                                        f(false);
                                    }
                                }
                                Err(e) => set_status_pill(&st_done, &e, "warn"),
                            },
                        );
                    }
                },
            );
            radio_sw.set_sensitive(snap.has_wifi_adapter);
            ctrl_card.add_row(&radio_row, true);

            let (scan_row, _) = row_action(
                None,
                t("Ağları tara", "Scan nearby networks"),
                Some(if snap.wifi_device.is_empty() {
                    t(
                        "Etkin Ethernet veya Wi-Fi bağlantılarını yeniler",
                        "Refreshes active Ethernet and Wi-Fi connections",
                    )
                } else {
                    snap.wifi_device.as_str()
                }),
                t("Yenile", "Rescan"),
                false,
                {
                    let ref_c = ref_slot.clone();
                    let st = st_c.clone();
                    move |_| {
                        set_status_pill(&st, t("Ağlar taranıyor...", "Scanning networks..."), "accent");
                        if let Some(f) = ref_c.borrow().as_ref() {
                            f(true);
                        }
                    }
                },
            );
            ctrl_card.add_row(&scan_row, false);
            body.append(&ctrl_card.into_widget());

            // Active Connections Card
            if !snap.active_connections.is_empty() {
                body.append(&section_label(t("Etkin bağlantılar", "Active connections")));
                let mut act_card = GroupedCard::new();
                for conn in snap.active_connections {
                    let row = GtkBox::new(Orientation::Horizontal, 14);
                    row.add_css_class("v2-row");

                    let is_wifi = conn.conn_type.contains("wireless");
                    row.append(&pack_row_icon(
                        RowIcon {
                            icon_name: if is_wifi {
                                "network-wireless-signal-excellent-symbolic"
                            } else {
                                "network-wired-symbolic"
                            },
                            top_hex: "#38bdf8",
                            bottom_hex: "#1d6cf6",
                        },
                        26,
                    ));

                    let col_t = GtkBox::new(Orientation::Vertical, 2);
                    col_t.set_hexpand(true);
                    let tl = Label::new(Some(&conn.name));
                    tl.add_css_class("v2-row-title");
                    tl.set_halign(Align::Start);
                    col_t.append(&tl);
                    let meta = if conn.ipv4.is_empty() {
                        format!("{} · {}", conn.device, conn.state)
                    } else {
                        format!("{} · {}", conn.device, conn.ipv4)
                    };
                    let sl = Label::new(Some(&meta));
                    sl.add_css_class("v2-row-sub");
                    sl.add_css_class("v2-tabular");
                    sl.set_halign(Align::Start);
                    col_t.append(&sl);
                    row.append(&col_t);

                    let pill = Label::new(Some(t("Bağlı", "Connected")));
                    pill.add_css_class("v2-chip-ok");
                    pill.set_valign(Align::Center);
                    row.append(&pill);

                    let disc_btn = Button::with_label(t("Kes", "Disconnect"));
                    disc_btn.add_css_class("v2-pill-btn");
                    disc_btn.set_valign(Align::Center);
                    let cname = conn.name.clone();
                    let ref_c = ref_slot.clone();
                    let st = st_c.clone();
                    disc_btn.connect_clicked(move |_| {
                        let n = cname.clone();
                        let ref_done = ref_c.clone();
                        let st_done = st.clone();
                        run_async(
                            move || run_cmd_result("nmcli", &["connection", "down", &n]),
                            move |res| {
                                if let Err(e) = res {
                                    set_status_pill(&st_done, &e, "warn");
                                }
                                if let Some(f) = ref_done.borrow().as_ref() {
                                    f(false);
                                }
                            },
                        );
                    });
                    row.append(&disc_btn);
                    act_card.add_row(&row, true);
                }
                body.append(&act_card.into_widget());
            }

            // Available Wi-Fi Networks Card
            if snap.has_wifi_adapter && snap.radio_enabled {
                body.append(&section_label(t("Kullanılabilir ağlar", "Available networks")));
                let mut net_card = GroupedCard::new();
                if snap.networks.is_empty() {
                    let row = GtkBox::new(Orientation::Horizontal, 12);
                    row.add_css_class("v2-row");
                    let empty = Label::new(Some(t(
                        "Yakında Wi-Fi ağı bulunamadı",
                        "No Wi-Fi networks found nearby",
                    )));
                    empty.add_css_class("v2-row-sub");
                    row.append(&empty);
                    net_card.add_row(&row, false);
                } else {
                    for net in snap.networks.into_iter().take(18) {
                        let row_wrap = GtkBox::new(Orientation::Vertical, 8);
                        row_wrap.add_css_class("v2-row");

                        let top = GtkBox::new(Orientation::Horizontal, 12);
                        let sig_ic = Image::from_icon_name(wifi_signal_icon(net.signal));
                        sig_ic.set_pixel_size(18);
                        sig_ic.set_valign(Align::Center);
                        top.append(&sig_ic);

                        let tcol = GtkBox::new(Orientation::Vertical, 1);
                        tcol.set_hexpand(true);
                        let nl = Label::new(Some(&net.ssid));
                        nl.add_css_class("v2-row-title");
                        nl.set_halign(Align::Start);
                        tcol.append(&nl);

                        let mut sub_parts = vec![format!("{}%", net.signal)];
                        if !net.security.is_empty() {
                            sub_parts.push(net.security.clone());
                        } else {
                            sub_parts.push(t("Açık", "Open").to_string());
                        }
                        if net.is_saved {
                            sub_parts.push(t("Kayıtlı", "Saved").to_string());
                        }
                        let sl = Label::new(Some(&sub_parts.join(" · ")));
                        sl.add_css_class("v2-row-sub");
                        sl.set_halign(Align::Start);
                        tcol.append(&sl);
                        top.append(&tcol);

                        if net.in_use {
                            let ok = Label::new(Some(t("Bağlı", "Connected")));
                            ok.add_css_class("v2-chip-ok");
                            ok.set_valign(Align::Center);
                            top.append(&ok);
                        } else {
                            let conn_btn = Button::with_label(t("Bağlan", "Connect"));
                            conn_btn.add_css_class("v2-pill-accent");
                            conn_btn.set_valign(Align::Center);
                            top.append(&conn_btn);

                            // Inline password drawer for secured unsaved networks
                            let pw_box = GtkBox::new(Orientation::Horizontal, 8);
                            pw_box.set_visible(false);
                            let pw_entry = PasswordEntry::new();
                            pw_entry.add_css_class("v2-input");
                            pw_entry.set_hexpand(true);
                            pw_entry.set_placeholder_text(Some(t("Wi-Fi parolası", "Wi-Fi password")));
                            pw_entry.set_show_peek_icon(true);
                            pw_box.append(&pw_entry);

                            let go_btn = Button::with_label(t("Onayla", "Join"));
                            go_btn.add_css_class("v2-pill-primary");
                            pw_box.append(&go_btn);

                            let ssid = net.ssid.clone();
                            let need_pw = !net.is_saved && !net.security.is_empty();
                            let pw_box_c = pw_box.clone();
                            let ref_c = ref_slot.clone();
                            let st = st_c.clone();
                            let cl = cloud.clone();

                            let do_connect = Rc::new(move |password: Option<String>| {
                                let s = ssid.clone();
                                let ref_done = ref_c.clone();
                                let st_done = st.clone();
                                let cl_done = cl.clone();
                                set_status_pill(
                                    &st_done,
                                    &format!("{} {}...", s, t("bağlanıyor", "connecting")),
                                    "accent",
                                );
                                run_async(
                                    move || {
                                        if let Some(pw) = password {
                                            run_cmd_result(
                                                "nmcli",
                                                &["dev", "wifi", "connect", &s, "password", &pw],
                                            )
                                        } else {
                                            run_cmd_result("nmcli", &["dev", "wifi", "connect", &s])
                                        }
                                    },
                                    move |res| match res {
                                        Ok(_) => {
                                            set_status_pill(
                                                &st_done,
                                                t("Wi-Fi bağlantısı kuruldu", "Connected to Wi-Fi"),
                                                "ok",
                                            );
                                            cl_done.widget().set_visible(true);
                                            cl_done.pulse(
                                                t("Ağa bağlanıldı", "Connected to network"),
                                                FluidCloudTone::Success,
                                                false,
                                            );
                                            if let Some(f) = ref_done.borrow().as_ref() {
                                                f(false);
                                            }
                                        }
                                        Err(e) => set_status_pill(&st_done, &e, "danger"),
                                    },
                                );
                            });

                            {
                                let dc = do_connect.clone();
                                conn_btn.connect_clicked(move |_| {
                                    if need_pw {
                                        pw_box_c.set_visible(!pw_box_c.is_visible());
                                    } else {
                                        dc(None);
                                    }
                                });
                            }
                            {
                                let dc = do_connect.clone();
                                let pe = pw_entry.clone();
                                go_btn.connect_clicked(move |_| {
                                    dc(Some(pe.text().to_string()));
                                });
                            }
                            {
                                let dc = do_connect.clone();
                                pw_entry.connect_activate(move |pe| {
                                    dc(Some(pe.text().to_string()));
                                });
                            }
                            row_wrap.append(&top);
                            row_wrap.append(&pw_box);
                            net_card.add_row(&row_wrap, false);
                            continue;
                        }

                        row_wrap.append(&top);
                        net_card.add_row(&row_wrap, false);
                    }
                }
                body.append(&net_card.into_widget());
            }
        })
    };

    let trigger_refresh: Rc<dyn Fn(bool)> = {
        let render = render_wifi.clone();
        let st = st_lbl.clone();
        Rc::new(move |rescan: bool| {
            let r_done = render.clone();
            let st_done = st.clone();
            run_async(
                move || fetch_wifi_snapshot(rescan),
                move |snap| {
                    set_status_pill(&st_done, "", "default");
                    r_done(snap);
                },
            );
        })
    };
    *refresh_slot.borrow_mut() = Some(trigger_refresh.clone());

    // Break self-cycle on destroy
    {
        let slot_clear = refresh_slot.clone();
        body_box.connect_destroy(move |_| {
            *slot_clear.borrow_mut() = None;
        });
    }

    trigger_refresh(false);
    scroll
}

// ==============================================================================
// 2. BLUETOOTH (`bluetooth`)
// ==============================================================================

pub fn build_bluetooth_page(ctx: &PageCtx) -> ScrolledWindow {
    let (scroll, col) = page_canvas(
        ctx,
        "Bluetooth",
        t(
            "Kablosuz kulaklık, klavye, fare ve oyun kolu eşleştirme yönetimi",
            "Wireless audio, keyboard, mouse, and gamepad pairing management",
        ),
    );

    let st_lbl = status_pill("");
    let body_box = GtkBox::new(Orientation::Vertical, 14);
    col.append(&body_box);
    col.append(&st_lbl);

    let refresh_slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));

    let render_bt: Rc<dyn Fn(BtControllerSnapshot)> = {
        let body_w = body_box.downgrade();
        let st_c = st_lbl.clone();
        let cloud = ctx.fluid_cloud.clone();
        let ref_slot = refresh_slot.clone();

        Rc::new(move |snap: BtControllerSnapshot| {
            let Some(body) = body_w.upgrade() else {
                return;
            };
            while let Some(ch) = body.first_child() {
                body.remove(&ch);
            }

            let mut ctrl_card = GroupedCard::new();
            let (pwr_row, pwr_sw) = row_switch(
                Some(RowIcon {
                    icon_name: "bluetooth-active-symbolic",
                    top_hex: "#3b82f6",
                    bottom_hex: "#1d4ed8",
                }),
                "Bluetooth",
                Some(if !snap.available {
                    t("Bluetooth denetleyicisi bulunamadı", "No Bluetooth adapter detected")
                } else if snap.powered {
                    t("Denetleyici açık", "Controller powered on")
                } else {
                    t("Denetleyici kapalı", "Controller powered off")
                }),
                snap.powered,
                {
                    let ref_c = ref_slot.clone();
                    let st = st_c.clone();
                    let cl = cloud.clone();
                    move |on| {
                        let arg = if on { "on" } else { "off" };
                        let ref_done = ref_c.clone();
                        let st_done = st.clone();
                        let cl_done = cl.clone();
                        run_async(
                            move || {
                                if on {
                                    let _ = std::process::Command::new("rfkill")
                                        .args(["unblock", "bluetooth"])
                                        .output();
                                }
                                run_cmd_result("bluetoothctl", &["power", arg])
                            },
                            move |res| match res {
                                Ok(_) => {
                                    cl_done.widget().set_visible(true);
                                    cl_done.pulse(
                                        if on {
                                            t("Bluetooth açıldı", "Bluetooth enabled")
                                        } else {
                                            t("Bluetooth kapatıldı", "Bluetooth disabled")
                                        },
                                        FluidCloudTone::Success,
                                        false,
                                    );
                                    if let Some(f) = ref_done.borrow().as_ref() {
                                        f();
                                    }
                                }
                                Err(e) => set_status_pill(&st_done, &e, "warn"),
                            },
                        );
                    }
                },
            );
            pwr_sw.set_sensitive(snap.available);
            ctrl_card.add_row(&pwr_row, true);

            let (scan_row, scan_btn) = row_action(
                None,
                t("Yakındaki cihazları tara", "Scan nearby devices"),
                Some(if snap.alias.is_empty() {
                    t("6 saniyelik Bluetooth keşfi başlatır", "Runs a 6-second Bluetooth discovery")
                } else {
                    snap.alias.as_str()
                }),
                t("Tara", "Scan"),
                false,
                {
                    let ref_c = ref_slot.clone();
                    let st = st_c.clone();
                    move |_| {
                        set_status_pill(
                            &st,
                            t("Bluetooth cihazları taranıyor...", "Scanning Bluetooth devices..."),
                            "accent",
                        );
                        let ref_done = ref_c.clone();
                        let st_done = st.clone();
                        run_async(
                            || run_cmd_result("bluetoothctl", &["--timeout", "6", "scan", "on"]),
                            move |_| {
                                set_status_pill(&st_done, "", "default");
                                if let Some(f) = ref_done.borrow().as_ref() {
                                    f();
                                }
                            },
                        );
                    }
                },
            );
            scan_btn.set_sensitive(snap.available && snap.powered);
            ctrl_card.add_row(&scan_row, false);
            body.append(&ctrl_card.into_widget());

            if snap.available && snap.powered {
                body.append(&section_label(t("Cihazlar", "Devices")));
                let mut dev_card = GroupedCard::new();
                if snap.devices.is_empty() {
                    let row = GtkBox::new(Orientation::Horizontal, 12);
                    row.add_css_class("v2-row");
                    let empty = Label::new(Some(t(
                        "Eşleştirilmiş veya keşfedilen cihaz yok",
                        "No paired or discovered devices yet",
                    )));
                    empty.add_css_class("v2-row-sub");
                    row.append(&empty);
                    dev_card.add_row(&row, false);
                } else {
                    for dev in snap.devices {
                        let row = GtkBox::new(Orientation::Horizontal, 12);
                        row.add_css_class("v2-row");

                        let ic = Image::from_icon_name("bluetooth-active-symbolic");
                        ic.set_pixel_size(18);
                        row.append(&ic);

                        let col_t = GtkBox::new(Orientation::Vertical, 2);
                        col_t.set_hexpand(true);
                        let nl = Label::new(Some(&dev.name));
                        nl.add_css_class("v2-row-title");
                        nl.set_halign(Align::Start);
                        col_t.append(&nl);

                        let sub = format!(
                            "{} · {}",
                            dev.mac,
                            if dev.connected {
                                t("Bağlı", "Connected")
                            } else if dev.paired {
                                t("Eşleştirildi", "Paired")
                            } else {
                                t("Kullanılabilir", "Available")
                            }
                        );
                        let sl = Label::new(Some(&sub));
                        sl.add_css_class("v2-row-sub");
                        sl.set_halign(Align::Start);
                        col_t.append(&sl);
                        row.append(&col_t);

                        let act_btn = Button::with_label(if dev.connected {
                            t("Kes", "Disconnect")
                        } else if dev.paired {
                            t("Bağlan", "Connect")
                        } else {
                            t("Eşleştir", "Pair")
                        });
                        act_btn.add_css_class(if dev.connected {
                            "v2-pill-btn"
                        } else {
                            "v2-pill-accent"
                        });
                        act_btn.set_valign(Align::Center);
                        {
                            let mac = dev.mac.clone();
                            let action = if dev.connected {
                                "disconnect"
                            } else if dev.paired {
                                "connect"
                            } else {
                                "pair"
                            };
                            let ref_c = ref_slot.clone();
                            let st = st_c.clone();
                            act_btn.connect_clicked(move |_| {
                                let m = mac.clone();
                                let ref_done = ref_c.clone();
                                let st_done = st.clone();
                                set_status_pill(&st_done, t("İşleniyor...", "Working..."), "accent");
                                run_async(
                                    move || run_cmd_result("bluetoothctl", &[action, &m]),
                                    move |res| {
                                        match res {
                                            Ok(_) => set_status_pill(&st_done, "", "default"),
                                            Err(e) => set_status_pill(&st_done, &e, "warn"),
                                        }
                                        if let Some(f) = ref_done.borrow().as_ref() {
                                            f();
                                        }
                                    },
                                );
                            });
                        }
                        row.append(&act_btn);
                        dev_card.add_row(&row, false);
                    }
                }
                body.append(&dev_card.into_widget());
            }
        })
    };

    let trigger: Rc<dyn Fn()> = {
        let r = render_bt.clone();
        Rc::new(move || {
            let r_done = r.clone();
            run_async(fetch_bt_snapshot, move |snap| r_done(snap));
        })
    };
    *refresh_slot.borrow_mut() = Some(trigger.clone());
    {
        let clear = refresh_slot.clone();
        body_box.connect_destroy(move |_| {
            *clear.borrow_mut() = None;
        });
    }
    trigger();
    scroll
}

// ==============================================================================
// 3. DATE & TIME (`datetime`)
// ==============================================================================

pub fn build_datetime_page(ctx: &PageCtx) -> ScrolledWindow {
    let (scroll, col) = page_canvas(
        ctx,
        t("Tarih & Saat", "Date & Time"),
        t(
            "Otomatik ağ zamanı (NTP), saat dilimi, 24 saat biçimi ve donanım saati",
            "Automatic network time (NTP), timezone, 24-hour format, and hardware clock",
        ),
    );

    let initial = fetch_datetime_status();
    let st_lbl = status_pill("");

    // OriginOS 6 Live Digital Clock Hero Card
    let clock_card = GtkBox::new(Orientation::Vertical, 4);
    clock_card.add_css_class("v2-card-padded");
    clock_card.set_halign(Align::Fill);

    let use_24h = Rc::new(Cell::new(initial.clock_24h));
    let now0 = chrono::Local::now();
    let time_lbl = Label::new(Some(&now0.format(if use_24h.get() { "%H:%M:%S" } else { "%I:%M:%S %p" }).to_string()));
    time_lbl.add_css_class("v2-hero-num");
    time_lbl.set_halign(Align::Start);
    clock_card.append(&time_lbl);

    let date_lbl = Label::new(Some(&format_localized_date(&now0)));
    date_lbl.add_css_class("v2-row-sub");
    date_lbl.set_halign(Align::Start);
    clock_card.append(&date_lbl);

    let tz_chip = Label::new(Some(&format!(
        "{} · {}",
        initial.timezone,
        if initial.ntp_synced {
            t("NTP eşitlendi", "NTP synced")
        } else if initial.ntp_enabled {
            t("NTP etkin", "NTP enabled")
        } else {
            t("Manuel saat", "Manual clock")
        }
    )));
    tz_chip.add_css_class("v2-chip-accent");
    tz_chip.set_halign(Align::Start);
    tz_chip.set_margin_top(6);
    clock_card.append(&tz_chip);
    col.append(&clock_card);

    // WeakRef 1-second live clock ticker (stops cleanly when page is destroyed!)
    {
        let t_w = time_lbl.downgrade();
        let d_w = date_lbl.downgrade();
        let fmt24 = use_24h.clone();
        glib::timeout_add_seconds_local(1, move || {
            let (Some(tl), Some(dl)) = (t_w.upgrade(), d_w.upgrade()) else {
                return glib::ControlFlow::Break;
            };
            let now = chrono::Local::now();
            tl.set_text(
                &now.format(if fmt24.get() { "%H:%M:%S" } else { "%I:%M:%S %p" })
                    .to_string(),
            );
            dl.set_text(&format_localized_date(&now));
            glib::ControlFlow::Continue
        });
    }

    // Time & Sync Grouped Card
    col.append(&section_label(t("Zaman eşitleme ve bölge", "Time sync & region")));
    let mut card = GroupedCard::new();

    let manual_box = GtkBox::new(Orientation::Vertical, 0);
    manual_box.set_visible(!initial.ntp_enabled);

    let (ntp_row, _) = row_switch(
        Some(RowIcon {
            icon_name: "preferences-system-time-symbolic",
            top_hex: "#06b6d4",
            bottom_hex: "#0e7490",
        }),
        t("Otomatik tarih ve saat (NTP)", "Automatic date & time (NTP)"),
        Some(t(
            "Sistem saatini internet zaman sunucularıyla eşitler",
            "Synchronizes system clock with network time servers",
        )),
        initial.ntp_enabled,
        {
            let mb = manual_box.clone();
            let st = st_lbl.clone();
            let cl = ctx.fluid_cloud.clone();
            move |on| {
                mb.set_visible(!on);
                let arg = if on { "true" } else { "false" };
                let st_done = st.clone();
                let cl_done = cl.clone();
                run_async(
                    move || run_timedatectl_privileged(&["set-ntp", arg]),
                    move |res| match res {
                        Ok(()) => {
                            cl_done.widget().set_visible(true);
                            cl_done.pulse(
                                t("NTP ayarı güncellendi", "NTP setting updated"),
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
    card.add_row(&ntp_row, true);

    let (f24_row, _) = row_switch(
        None,
        t("24 saat biçimi", "24-hour clock format"),
        None,
        initial.clock_24h,
        {
            let u24 = use_24h.clone();
            move |on| {
                u24.set(on);
                let fmt = if on { "24h" } else { "12h" };
                let _ = std::process::Command::new("gsettings")
                    .args(["set", "org.gnome.desktop.interface", "clock-format", fmt])
                    .spawn();
            }
        },
    );
    card.add_row(&f24_row, false);

    let (rtc_row, _) = row_switch(
        None,
        t("Yerel donanım saati (Windows Dual-Boot)", "Local RTC (Windows Dual-Boot)"),
        Some(t(
            "Windows ile çift önyüklemede saat kaymasını önler",
            "Prevents clock drift when dual-booting with Windows",
        )),
        initial.local_rtc,
        {
            let st = st_lbl.clone();
            move |on| {
                let arg = if on { "1" } else { "0" };
                let st_done = st.clone();
                run_async(
                    move || run_timedatectl_privileged(&["set-local-rtc", arg]),
                    move |res| {
                        if let Err(e) = res {
                            set_status_pill(&st_done, &e, "warn");
                        }
                    },
                );
            }
        },
    );
    card.add_row(&rtc_row, false);

    // Searchable Timezone Popover Picker Row
    let tz_btn = Button::new();
    tz_btn.add_css_class("v2-row-btn");
    let tz_h = GtkBox::new(Orientation::Horizontal, 12);
    let tz_tcol = GtkBox::new(Orientation::Vertical, 2);
    tz_tcol.set_hexpand(true);
    let tzl = Label::new(Some(t("Saat dilimi", "Time zone")));
    tzl.add_css_class("v2-row-title");
    tzl.set_halign(Align::Start);
    tz_tcol.append(&tzl);
    let tzs = Label::new(Some(t(
        "Şehir veya bölge arayarak seçin",
        "Search by city or region",
    )));
    tzs.add_css_class("v2-row-sub");
    tzs.set_halign(Align::Start);
    tz_tcol.append(&tzs);
    tz_h.append(&tz_tcol);

    let tz_val_lbl = Label::new(Some(&initial.timezone));
    tz_val_lbl.add_css_class("v2-row-val");
    tz_h.append(&tz_val_lbl);

    let chev = Image::from_icon_name("go-next-symbolic");
    chev.set_pixel_size(14);
    chev.add_css_class("v2-chevron");
    tz_h.append(&chev);
    tz_btn.set_child(Some(&tz_h));

    let tz_pop = Popover::new();
    tz_pop.add_css_class("v2-popover");
    tz_pop.set_has_arrow(false);
    tz_pop.set_position(PositionType::Bottom);
    tz_pop.set_parent(&tz_btn);

    let pop_v = GtkBox::new(Orientation::Vertical, 6);
    pop_v.set_size_request(280, -1);
    let tz_search = Entry::new();
    tz_search.add_css_class("v2-input");
    tz_search.set_placeholder_text(Some(t("Saat dilimi ara (ör. Istanbul)...", "Search timezone...")));
    pop_v.append(&tz_search);

    let tz_list_box = GtkBox::new(Orientation::Vertical, 2);
    let tz_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .max_content_height(260)
        .propagate_natural_height(true)
        .child(&tz_list_box)
        .build();
    pop_v.append(&tz_scroll);
    tz_pop.set_child(Some(&pop_v));

    let all_tzs = Rc::new(fetch_timezones_list());
    let fill_tzs: Rc<dyn Fn(&str)> = {
        let lb_w = tz_list_box.downgrade();
        let tzs_c = all_tzs.clone();
        let val_c = tz_val_lbl.clone();
        let chip_c = tz_chip.clone();
        let pop_w = tz_pop.downgrade();
        let st_c = st_lbl.clone();
        let cloud = ctx.fluid_cloud.clone();
        Rc::new(move |q: &str| {
            let Some(lb) = lb_w.upgrade() else { return };
            while let Some(ch) = lb.first_child() {
                lb.remove(&ch);
            }
            let ql = q.trim().to_ascii_lowercase();
            for tz in tzs_c
                .iter()
                .filter(|z| ql.is_empty() || z.to_ascii_lowercase().contains(&ql))
                .take(40)
            {
                let item = Button::with_label(tz);
                item.add_css_class("v2-pop-item");
                if let Some(child) = item.child().and_downcast::<Label>() {
                    child.set_halign(Align::Start);
                    child.set_xalign(0.0);
                }
                let tz_str = tz.clone();
                let val_u = val_c.clone();
                let chip_u = chip_c.clone();
                let pop_u = pop_w.clone();
                let st_u = st_c.clone();
                let cl_u = cloud.clone();
                item.connect_clicked(move |_| {
                    let tz_arg = tz_str.clone();
                    let tz_disp = tz_str.clone();
                    let v = val_u.clone();
                    let ch = chip_u.clone();
                    let st = st_u.clone();
                    let cl = cl_u.clone();
                    if let Some(p) = pop_u.upgrade() {
                        p.popdown();
                    }
                    run_async(
                        move || run_timedatectl_privileged(&["set-timezone", &tz_arg]),
                        move |res| match res {
                            Ok(()) => {
                                v.set_text(&tz_disp);
                                ch.set_text(&tz_disp);
                                cl.widget().set_visible(true);
                                cl.pulse(
                                    t("Saat dilimi güncellendi", "Time zone updated"),
                                    FluidCloudTone::Success,
                                    false,
                                );
                            }
                            Err(e) => set_status_pill(&st, &e, "warn"),
                        },
                    );
                });
                lb.append(&item);
            }
        })
    };
    fill_tzs("");
    {
        let f = fill_tzs.clone();
        tz_search.connect_changed(move |e| f(e.text().as_str()));
    }
    {
        let pop_w = tz_pop.downgrade();
        tz_btn.connect_clicked(move |_| {
            if let Some(p) = pop_w.upgrade() {
                p.popup();
            }
        });
    }
    {
        let pop_w = tz_pop.downgrade();
        tz_btn.connect_destroy(move |_| {
            if let Some(p) = pop_w.upgrade() {
                p.unparent();
            }
        });
    }
    card.add_row(&tz_btn, false);
    col.append(&card.into_widget());

    // Manual Date & Time Entry (visible when NTP is OFF)
    let mut man_card = GroupedCard::new();
    let man_row = GtkBox::new(Orientation::Horizontal, 10);
    man_row.add_css_class("v2-row");

    let date_ent = Entry::new();
    date_ent.add_css_class("v2-input");
    date_ent.set_text(&now0.format("%Y-%m-%d").to_string());
    date_ent.set_placeholder_text(Some("YYYY-MM-DD"));
    date_ent.set_hexpand(true);
    man_row.append(&date_ent);

    let time_ent = Entry::new();
    time_ent.add_css_class("v2-input");
    time_ent.set_text(&now0.format("%H:%M:%S").to_string());
    time_ent.set_placeholder_text(Some("HH:MM:SS"));
    time_ent.set_hexpand(true);
    man_row.append(&time_ent);

    let set_btn = Button::with_label(t("Saati ayarla", "Set time"));
    set_btn.add_css_class("v2-pill-primary");
    {
        let de = date_ent.clone();
        let te = time_ent.clone();
        let st = st_lbl.clone();
        let cl = ctx.fluid_cloud.clone();
        set_btn.connect_clicked(move |_| {
            match validate_manual_datetime(de.text().as_str(), te.text().as_str()) {
                Ok(spec) => {
                    let st_done = st.clone();
                    let cl_done = cl.clone();
                    run_async(
                        move || run_timedatectl_privileged(&["set-time", &spec]),
                        move |res| match res {
                            Ok(()) => {
                                set_status_pill(&st_done, t("Saat güncellendi", "Time updated"), "ok");
                                cl_done.widget().set_visible(true);
                                cl_done.pulse(
                                    t("Sistem saati ayarlandı", "System time set"),
                                    FluidCloudTone::Success,
                                    false,
                                );
                            }
                            Err(e) => set_status_pill(&st_done, &e, "warn"),
                        },
                    );
                }
                Err(code) => {
                    let msg = match code {
                        "date_format" => t(
                            "Tarih biçimi geçersiz (YYYY-AA-GG kullanın).",
                            "Invalid date format (use YYYY-MM-DD).",
                        ),
                        "date_range" => t(
                            "Tarih aralığı geçersiz (ay 1-12, gün 1-31).",
                            "Date out of range (month 1-12, day 1-31).",
                        ),
                        "time_format" => t(
                            "Saat biçimi geçersiz (SS:DD veya SS:DD:SS kullanın).",
                            "Invalid time format (use HH:MM or HH:MM:SS).",
                        ),
                        "time_range" => t(
                            "Saat aralığı geçersiz (saat 0-23, dakika/saniye 0-59).",
                            "Time out of range (hour 0-23, min/sec 0-59).",
                        ),
                        other => other,
                    };
                    set_status_pill(&st, msg, "danger");
                }
            }
        });
    }
    man_row.append(&set_btn);
    man_card.add_row(&man_row, false);
    manual_box.append(&section_label(t("Manuel tarih ve saat", "Manual date & time")));
    manual_box.append(&man_card.into_widget());
    col.append(&manual_box);
    col.append(&st_lbl);

    scroll
}
