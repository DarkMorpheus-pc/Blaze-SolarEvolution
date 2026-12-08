//! Tier 2 Session Health one-click recovery notice dialog and CLI entrypoint.

use std::process::Command;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Box as GtkBox, Button, Label, Orientation, ScrolledWindow, Window};
use solar_common::session_health::{
    dismiss_recovery_notice, load_recovery_state, reset_to_system_default,
    restore_from_last_good, SessionHealthPaths, SessionRecoveryReason, SessionRecoveryRecord,
};
use solar_common::{resolve_theme_tokens, t, BlazeAppearanceConfig};

use crate::living_flow::{
    apply_living_flow_theme_dynamic, build_living_flow_topbar, load_png_emblem,
};

const RECOVERY_EMBLEM_PNG: &[u8] =
    include_bytes!("../../../data/icons/living-flow/solar-welcome-64.png");

fn generate_recovery_extra_css(cfg: &BlazeAppearanceConfig) -> String {
    let tk = resolve_theme_tokens(cfg);
    let card_border = if tk.is_light && !tk.is_glass {
        "transparent".to_string()
    } else {
        tk.border_subtle.clone()
    };
    format!(
        r#"
    .rec-body {{
        padding: 18px 24px 22px 24px;
    }}
    .rec-title {{
        color: {tp};
        font-size: 19px;
        font-weight: 600;
    }}
    .rec-sub {{
        color: {ts};
        font-size: 13px;
    }}
    .rec-card {{
        background-color: {surface_bg};
        background-image: none;
        border: 1px solid {card_border};
        border-radius: {r_card}px;
        padding: 12px 14px;
        box-shadow: {shadow_card};
    }}
    .rec-err {{
        color: {tp};
        font-family: "JetBrains Mono", monospace;
        font-size: 12px;
    }}
    .rec-meta {{
        color: {ts};
        font-size: 12px;
    }}
"#,
        tp = tk.text_primary,
        ts = tk.text_secondary,
        surface_bg = tk.surface_bg,
        card_border = card_border,
        r_card = tk.radius_card,
        shadow_card = tk.shadow_card,
    )
}

fn reload_niri_config() {
    let _ = Command::new("niri")
        .args(["msg", "action", "load-config-file"])
        .status();
}

/// Runs `solar-shell session-recovery ...` CLI or GTK4 recovery dialog.
pub fn run_session_recovery_command(args: &[String]) -> anyhow::Result<()> {
    let json_mode = args.iter().any(|a| a == "--json");
    let sub = args
        .get(2)
        .map(String::as_str)
        .filter(|s| !s.starts_with("--"))
        .unwrap_or_else(|| {
            if args.iter().any(|a| a == "--restore-last-good") {
                "restore-last-good"
            } else if args.iter().any(|a| a == "--reset-default") {
                "reset-default"
            } else if args.iter().any(|a| a == "--dismiss") {
                "dismiss"
            } else if args.iter().any(|a| a == "--status") {
                "status"
            } else {
                "gui"
            }
        });

    let paths = SessionHealthPaths::from_env();
    match sub {
        "status" => {
            let rec = load_recovery_state(&paths)?;
            let has_lg = paths.last_good_niri_kdl().is_file();
            if json_mode {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "has_last_good": has_lg,
                        "record": rec,
                    }))?
                );
            } else if let Some(r) = rec {
                println!(
                    "pending={} reason={:?} fallback={} root_rollback={}",
                    r.pending_notice,
                    r.reason,
                    r.fallback_source.as_str(),
                    r.root_rollback_triggered
                );
            } else {
                println!("pending=false has_last_good={has_lg}");
            }
            Ok(())
        }
        "restore-last-good" => {
            let rec = restore_from_last_good(&paths)?;
            reload_niri_config();
            if json_mode {
                println!("{}", serde_json::to_string_pretty(&rec)?);
            } else {
                println!("Restored last_good_config.");
            }
            Ok(())
        }
        "reset-default" => {
            let rec = reset_to_system_default(&paths)?;
            reload_niri_config();
            if json_mode {
                println!("{}", serde_json::to_string_pretty(&rec)?);
            } else {
                println!("Reset session configuration to system default.");
            }
            Ok(())
        }
        "dismiss" => {
            let changed = dismiss_recovery_notice(&paths)?;
            if json_mode {
                println!("{}", serde_json::json!({ "dismissed": changed }));
            } else {
                println!("dismissed={changed}");
            }
            Ok(())
        }
        "gui" | _ => {
            let Some(rec) = load_recovery_state(&paths)? else {
                return Ok(());
            };
            tokio::task::block_in_place(|| launch_recovery_dialog(&paths, &rec));
            Ok(())
        }
    }
}

pub fn launch_recovery_dialog(paths: &SessionHealthPaths, record: &SessionRecoveryRecord) {
    glib::set_prgname(Some("solar-session-recovery"));
    glib::set_application_name("SolarUI");

    if let Err(err) = gtk4::init() {
        eprintln!("Failed to initialize GTK4 session recovery dialog: {err}");
        return;
    }

    let main_loop = glib::MainLoop::new(None, false);
    let _live_theme = apply_living_flow_theme_dynamic(generate_recovery_extra_css);

    let window = Window::builder()
        .title(t("Oturum Yapılandırma Kurtarması", "Session Configuration Recovery"))
        .decorated(false)
        .default_width(680)
        .default_height(460)
        .resizable(false)
        .build();

    let loop_quit = main_loop.clone();
    window.connect_close_request(move |_| {
        loop_quit.quit();
        glib::Propagation::Proceed
    });

    let key_ctl = gtk4::EventControllerKey::new();
    let win_weak = window.downgrade();
    key_ctl.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape {
            if let Some(w) = win_weak.upgrade() {
                w.close();
            }
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    window.add_controller(key_ctl);

    let shell_box = GtkBox::new(Orientation::Vertical, 0);
    shell_box.add_css_class("lf-window-shell");

    let emblem = load_png_emblem(RECOVERY_EMBLEM_PNG, 24);
    let loop_top = main_loop.clone();
    let topbar = build_living_flow_topbar(
        &window,
        Some(emblem),
        t("Oturum Sağlığı", "Session Health"),
        "SolarUI",
        None,
        Some(Box::new(move || loop_top.quit())),
    );
    shell_box.append(&topbar);

    let body = GtkBox::new(Orientation::Vertical, 12);
    body.add_css_class("rec-body");
    body.set_vexpand(true);

    let heading = Label::new(Some(t(
        "Oturum ayarınız güvenli yedeğe geri yüklendi",
        "Your session configuration was safely recovered",
    )));
    heading.add_css_class("rec-title");
    heading.set_halign(gtk4::Align::Start);
    heading.set_wrap(true);
    body.append(&heading);

    let desc_text = match record.reason {
        SessionRecoveryReason::PrelaunchValidationFailed => t(
            "Kullanıcı Niri / SolarUI yapılandırmasında sözdizimi hatası tespit edildi. Kök sistem geri alınmadı; bozuk dosya karantinaya alındı ve çalışan yedek yüklendi.",
            "A syntax error was detected in your user Niri / SolarUI configuration. No system root rollback was triggered; the broken file was quarantined and a valid backup was loaded.",
        ),
        SessionRecoveryReason::EarlyCompositorCrash => t(
            "Kompozitör başlangıç penceresinde (< 3 sn) beklenmedik biçimde kapandı. Kök sistem geri alınmadı; son çalışan oturum ayarınız devreye alındı.",
            "The compositor exited unexpectedly within the 3-second startup window. No system root rollback was triggered; your last known-good session config was restored.",
        ),
        SessionRecoveryReason::ManualRestore => t(
            "Oturum yapılandırması isteğe bağlı olarak geri yüklendi.",
            "Session configuration was restored manually.",
        ),
    };
    let sub = Label::new(Some(desc_text));
    sub.add_css_class("rec-sub");
    sub.set_halign(gtk4::Align::Start);
    sub.set_wrap(true);
    body.append(&sub);

    let detail_card = GtkBox::new(Orientation::Vertical, 8);
    detail_card.add_css_class("rec-card");

    let repaired_joined = record.repaired_files.join(", ");
    let source_lbl = Label::new(Some(&format!(
        "{}: {}  |  {}: {}",
        t("Yedek Kaynağı", "Fallback Source"),
        record.fallback_source.as_str(),
        t("Onarılan Dosyalar", "Repaired Files"),
        if record.repaired_files.is_empty() {
            "-"
        } else {
            &repaired_joined
        }
    )));
    source_lbl.add_css_class("rec-meta");
    source_lbl.set_halign(gtk4::Align::Start);
    source_lbl.set_wrap(true);
    detail_card.append(&source_lbl);

    let scroll = ScrolledWindow::new();
    scroll.set_min_content_height(130);
    scroll.set_vexpand(true);
    let err_lbl = Label::new(Some(if record.validation_error.is_empty() {
        t("Ayrıntı kaydedilmedi.", "No extra diagnostic details.")
    } else {
        &record.validation_error
    }));
    err_lbl.add_css_class("rec-err");
    err_lbl.set_halign(gtk4::Align::Start);
    err_lbl.set_valign(gtk4::Align::Start);
    err_lbl.set_wrap(true);
    err_lbl.set_selectable(true);
    scroll.set_child(Some(&err_lbl));
    detail_card.append(&scroll);
    body.append(&detail_card);

    let btn_row = GtkBox::new(Orientation::Horizontal, 8);
    btn_row.set_halign(gtk4::Align::End);

    if let Some(first_broken) = record.broken_backups.first().cloned() {
        let open_btn = Button::with_label(t("Bozuk Dosyayı Aç", "Inspect Broken File"));
        open_btn.add_css_class("lf-btn-glass");
        open_btn.connect_clicked(move |_| {
            let _ = Command::new("xdg-open").arg(&first_broken).spawn();
        });
        btn_row.append(&open_btn);
    }

    let reset_btn = Button::with_label(t("Sistem Varsayılanına Sıfırla", "Reset to Default"));
    reset_btn.add_css_class("lf-btn-glass");
    let p_reset = paths.clone();
    let w_reset = window.downgrade();
    reset_btn.connect_clicked(move |_| {
        let _ = reset_to_system_default(&p_reset);
        reload_niri_config();
        if let Some(w) = w_reset.upgrade() {
            w.close();
        }
    });
    btn_row.append(&reset_btn);

    if paths.last_good_niri_kdl().is_file() {
        let lg_btn = Button::with_label(t("Son Çalışana Dön", "Restore Last Good"));
        lg_btn.add_css_class("lf-btn-glass");
        let p_lg = paths.clone();
        let w_lg = window.downgrade();
        lg_btn.connect_clicked(move |_| {
            let _ = restore_from_last_good(&p_lg);
            reload_niri_config();
            if let Some(w) = w_lg.upgrade() {
                w.close();
            }
        });
        btn_row.append(&lg_btn);
    }

    let keep_btn = Button::with_label(t("Geçerliyle Devam Et", "Keep Current"));
    keep_btn.add_css_class("lf-btn-primary");
    let p_keep = paths.clone();
    let w_keep = window.downgrade();
    keep_btn.connect_clicked(move |_| {
        let _ = dismiss_recovery_notice(&p_keep);
        if let Some(w) = w_keep.upgrade() {
            w.close();
        }
    });
    btn_row.append(&keep_btn);

    body.append(&btn_row);
    shell_box.append(&body);
    window.set_child(Some(&shell_box));
    window.present();
    main_loop.run();
}
