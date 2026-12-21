//! Native GTK4 Material 3 Glass UI for Portadora AUR Bridge (`solar-shell portadora`).
//!
//! Zero stubs: every button and selector executes real `blaze-portadora` operations on
//! background worker threads and renders deterministic Security Audit, Portability Score,
//! Arch -> Fedora 45 dependency mappings, RPM `.spec` export, isolated install/run/remove,
//! and system doctor diagnostics.

use blaze_portadora::aur::search_aur;
use blaze_portadora::cil::{
    load_registry, remove_installed_package, rollback_installed_package, run_doctor,
    save_audit_receipt, InstallOptions, PortadoraPaths, RemoveOutcome,
};
use blaze_portadora::ir::{
    require_non_root, AiMode, AuditVerdict, AurSearchHit, InstallStrategy, PortabilityReport,
    RequestedStrategy, Severity, StageStatus, ThreatProfilePreset,
};
use blaze_portadora::rpm_build::RpmBuildOptions;
use blaze_portadora::rpm_spec::generate_fedora_rpm_spec_checked;
use blaze_portadora::{
    audit_and_build_fedora_rpm, audit_and_install_package, inspect_or_audit_package,
};
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CheckButton, CssProvider,
    DropDown, Entry, Label, Orientation, PolicyType, ProgressBar, ScrolledWindow, Separator, Stack,
    StackTransitionType, StringList,
};
use solar_common::{resolve_theme_tokens, t, SolarConfig};
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;

const PORTADORA_CSS: &str = r#"
window.portadora-window {
    background: #0d111a;
    color: #f1f5f9;
}
.portadora-header {
    background: rgba(18, 24, 38, 0.94);
    border-bottom: 1px solid rgba(148, 163, 184, 0.18);
    padding: 12px 18px;
}
.portadora-title {
    font-size: 18px;
    font-weight: 800;
    color: #f8fafc;
}
.portadora-subtitle {
    font-size: 12px;
    color: #94a3b8;
}
.portadora-card {
    background: rgba(22, 30, 46, 0.88);
    border: 1px solid rgba(148, 163, 184, 0.18);
    border-radius: 14px;
    padding: 14px 16px;
}
.portadora-row {
    background: rgba(15, 22, 36, 0.78);
    border: 1px solid rgba(148, 163, 184, 0.14);
    border-radius: 10px;
    padding: 10px 12px;
}
.portadora-pill {
    border-radius: 999px;
    padding: 3px 10px;
    font-size: 11px;
    font-weight: 700;
}
.pill-portable {
    background: rgba(16, 185, 129, 0.20);
    color: #6ee7b7;
    border: 1px solid rgba(16, 185, 129, 0.45);
}
.pill-review {
    background: rgba(245, 158, 11, 0.20);
    color: #fcd34d;
    border: 1px solid rgba(245, 158, 11, 0.45);
}
.pill-rejected {
    background: rgba(244, 63, 94, 0.22);
    color: #fda4af;
    border: 1px solid rgba(244, 63, 94, 0.50);
}
.pill-neutral {
    background: rgba(56, 189, 248, 0.16);
    color: #7dd3fc;
    border: 1px solid rgba(56, 189, 248, 0.36);
}
.portadora-primary {
    background: #38bdf8;
    color: #082f49;
    font-weight: 700;
    border-radius: 10px;
    padding: 7px 14px;
}
.portadora-danger {
    background: rgba(244, 63, 94, 0.20);
    color: #fda4af;
    border: 1px solid rgba(244, 63, 94, 0.45);
    font-weight: 700;
    border-radius: 10px;
    padding: 7px 12px;
}
.portadora-status {
    font-size: 12px;
    color: #cbd5e1;
}
"#;

fn clear_box(container: &GtkBox) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn stage_label(st: StageStatus) -> &'static str {
    match st {
        StageStatus::Passed => "PASS",
        StageStatus::Partial => "PARTIAL",
        StageStatus::Failed => "FAIL",
        StageStatus::Skipped => "SKIP",
    }
}

fn selected_ai_mode(dd: &DropDown) -> AiMode {
    match dd.selected() {
        1 => AiMode::Assisted,
        2 => AiMode::Advanced,
        _ => AiMode::Off,
    }
}

fn selected_strategy(dd: &DropDown) -> RequestedStrategy {
    match dd.selected() {
        1 => RequestedStrategy::Native,
        2 => RequestedStrategy::ArchOci,
        _ => RequestedStrategy::Auto,
    }
}

fn selected_profile(dd: &DropDown) -> Option<ThreatProfilePreset> {
    match dd.selected() {
        1 => Some(ThreatProfilePreset::CliStrict),
        2 => Some(ThreatProfilePreset::CliNet),
        3 => Some(ThreatProfilePreset::GuiStandard),
        _ => None,
    }
}

pub fn launch_portadora_window() {
    if let Err(err) = require_non_root() {
        eprintln!("{err}");
        std::process::exit(1);
    }

    if std::env::var_os("BLAZE_PORTADORA_FORCE_GTK").as_deref() != Some(std::ffi::OsStr::new("1")) {
        let webui_path = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().and_then(|d| d.parent()).map(|p| p.join("libexec/blaze-portadora-webui")))
            .filter(|p| p.is_file())
            .unwrap_or_else(|| PathBuf::from("/usr/libexec/blaze-portadora-webui"));
        let ui_bundle = PathBuf::from("/usr/share/blaze-portadora-ui/index.html");
        if webui_path.is_file() && (ui_bundle.is_file() || std::env::var_os("BLAZE_PORTADORA_UI_DIR").is_some()) {
            match Command::new(&webui_path).status() {
                Ok(st) if st.success() => return,
                Ok(st) => eprintln!("blaze-portadora-webui exited with {st}, falling back to GTK4 manager"),
                Err(err) => eprintln!("blaze-portadora-webui launch failed ({err}), falling back to GTK4 manager"),
            }
        }
    }

    let app = Application::builder()
        .application_id("tr.com.blazeos.Portadora")
        .build();

    app.connect_activate(|app| {
        let cfg = SolarConfig::load();
        let tokens = resolve_theme_tokens(&cfg.appearance);
        let dyn_css = format!(
            "{PORTADORA_CSS}\n.portadora-primary {{ background: {}; }}\n",
            tokens.accent_hex
        );
        let provider = CssProvider::new();
        provider.load_from_string(&dyn_css);
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_USER + 10,
            );
        }

        let win = ApplicationWindow::builder()
            .application(app)
            .title(t(
                "Portadora — AUR Köprüsü & İzolasyon Katmanı",
                "Portadora — AUR Bridge & Compatibility Layer",
            ))
            .default_width(1060)
            .default_height(720)
            .build();
        win.add_css_class("portadora-window");

        let root = GtkBox::new(Orientation::Vertical, 0);

        // Header bar
        let header = GtkBox::new(Orientation::Horizontal, 12);
        header.add_css_class("portadora-header");
        let brand_col = GtkBox::new(Orientation::Vertical, 2);
        let title = Label::new(Some("Portadora AUR Bridge"));
        title.add_css_class("portadora-title");
        title.set_halign(Align::Start);
        let sub = Label::new(Some(t(
            "Fedora 45 Rootless CIL (~/.local/share/portadora) · Deterministik Güvenlik Kapısı",
            "Fedora 45 Rootless CIL (~/.local/share/portadora) · Deterministic Security Gate",
        )));
        sub.add_css_class("portadora-subtitle");
        sub.set_halign(Align::Start);
        brand_col.append(&title);
        brand_col.append(&sub);
        header.append(&brand_col);

        let spacer = GtkBox::new(Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        header.append(&spacer);

        let nav_discover = Button::with_label(t("AUR Keşfet", "Discover AUR"));
        let nav_installed = Button::with_label(t("Kurulu Paketler", "Installed"));
        let nav_doctor = Button::with_label(t("Doktor", "Doctor"));
        let nav_macos = Button::with_label(t("Portadora macOS (BSM)", "Portadora macOS (BSM)"));
        header.append(&nav_discover);
        header.append(&nav_installed);
        header.append(&nav_doctor);
        header.append(&nav_macos);
        root.append(&header);

        let status_label = Label::new(Some(t(
            "Hazır — AUR paket adı arayın veya doğrudan denetleyin.",
            "Ready — search an AUR package or audit directly.",
        )));
        status_label.add_css_class("portadora-status");
        {
            let status_c = status_label.clone();
            nav_macos.connect_clicked(move |_| {
                let exe = std::env::current_exe()
                    .unwrap_or_else(|_| std::path::PathBuf::from("solar-shell"));
                if let Err(e) = std::process::Command::new(exe).arg("bsm").spawn() {
                    status_c.set_text(&format!("BSM (Portadora macOS) açılamadı: {e}"));
                }
            });
        }
        status_label.set_halign(Align::Start);
        status_label.set_margin_start(18);
        status_label.set_margin_end(18);
        status_label.set_margin_top(8);
        status_label.set_margin_bottom(4);
        status_label.set_wrap(true);
        root.append(&status_label);

        let stack = Stack::new();
        stack.set_transition_type(StackTransitionType::Crossfade);
        stack.set_vexpand(true);

        // ======================== DISCOVER / AUDIT PAGE ========================
        let discover_page = GtkBox::new(Orientation::Vertical, 10);
        discover_page.set_margin_start(18);
        discover_page.set_margin_end(18);
        discover_page.set_margin_top(8);
        discover_page.set_margin_bottom(14);

        // Search & Policy Controls
        let search_bar = GtkBox::new(Orientation::Horizontal, 8);
        let search_entry = Entry::new();
        search_entry.set_hexpand(true);
        search_entry.set_placeholder_text(Some(t(
            "AUR paketi ara (ör. ripgrep-bin, spotify, lazydocker)...",
            "Search AUR package (e.g. ripgrep-bin, spotify, lazydocker)...",
        )));
        let search_btn = Button::with_label(t("Ara", "Search"));
        search_btn.add_css_class("portadora-primary");
        let direct_audit_btn = Button::with_label(t("Doğrudan Denetle", "Audit Exact"));

        let strategy_dd = DropDown::new(
            Some(StringList::new(&[
                t("Strateji: Otomatik", "Strategy: Auto"),
                t("Strateji: Native İzole", "Strategy: Native Isolated"),
                t("Strateji: Arch OCI", "Strategy: Arch OCI"),
            ])),
            gtk4::Expression::NONE,
        );
        let profile_dd = DropDown::new(
            Some(StringList::new(&[
                t("Profil: Otomatik", "Profile: Auto"),
                "cli-strict",
                "cli-net",
                "gui-standard",
            ])),
            gtk4::Expression::NONE,
        );
        let ai_dd = DropDown::new(
            Some(StringList::new(&[
                t("AI: Kapalı", "AI: Off"),
                t("AI: Destekli (Öneri)", "AI: Assisted (Advisory)"),
                t("AI: Gelişmiş (Çoklu)", "AI: Advanced (Multi)"),
            ])),
            gtk4::Expression::NONE,
        );

        search_bar.append(&search_entry);
        search_bar.append(&search_btn);
        search_bar.append(&direct_audit_btn);
        search_bar.append(&strategy_dd);
        search_bar.append(&profile_dd);
        search_bar.append(&ai_dd);
        discover_page.append(&search_bar);

        // Split content: left search results, right audit/detail inspector
        let split = GtkBox::new(Orientation::Horizontal, 14);
        split.set_vexpand(true);

        let left_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .width_request(340)
            .vexpand(true)
            .build();
        let results_box = GtkBox::new(Orientation::Vertical, 8);
        left_scroll.set_child(Some(&results_box));
        split.append(&left_scroll);

        let right_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .hexpand(true)
            .vexpand(true)
            .build();
        let detail_box = GtkBox::new(Orientation::Vertical, 10);
        detail_box.add_css_class("portadora-card");
        let empty_hint = Label::new(Some(t(
            "Bir AUR paketi seçip Denetle'ye tıklayın: deterministik güvenlik taraması, Portability Score (0–100) ve Fedora 45 bağımlılık eşlemesi burada görünür.",
            "Select an AUR package and click Audit: deterministic security findings, Portability Score (0-100), and Fedora 45 dependency mapping appear here.",
        )));
        empty_hint.set_wrap(true);
        detail_box.append(&empty_hint);
        right_scroll.set_child(Some(&detail_box));
        split.append(&right_scroll);

        discover_page.append(&split);
        stack.add_named(&discover_page, Some("discover"));

        // ======================== INSTALLED PAGE ========================
        let installed_page = GtkBox::new(Orientation::Vertical, 10);
        installed_page.set_margin_start(18);
        installed_page.set_margin_end(18);
        installed_page.set_margin_top(10);
        installed_page.set_margin_bottom(14);
        let inst_top = GtkBox::new(Orientation::Horizontal, 8);
        let inst_title = Label::new(Some(t(
            "~/.local/share/portadora/ Altında Kurulu İzole Paketler",
            "Isolated Packages Installed Under ~/.local/share/portadora/",
        )));
        inst_title.add_css_class("portadora-title");
        inst_title.set_hexpand(true);
        inst_title.set_halign(Align::Start);
        let refresh_inst_btn = Button::with_label(t("Yenile", "Refresh"));
        inst_top.append(&inst_title);
        inst_top.append(&refresh_inst_btn);
        installed_page.append(&inst_top);

        let inst_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .vexpand(true)
            .build();
        let inst_list = GtkBox::new(Orientation::Vertical, 8);
        inst_scroll.set_child(Some(&inst_list));
        installed_page.append(&inst_scroll);
        stack.add_named(&installed_page, Some("installed"));

        // ======================== DOCTOR PAGE ========================
        let doctor_page = GtkBox::new(Orientation::Vertical, 10);
        doctor_page.set_margin_start(18);
        doctor_page.set_margin_end(18);
        doctor_page.set_margin_top(10);
        doctor_page.set_margin_bottom(14);
        let doc_top = GtkBox::new(Orientation::Horizontal, 8);
        let doc_title = Label::new(Some(t(
            "Portadora Sistem Doktoru (bwrap / podman / subuid / RAM)",
            "Portadora System Doctor (bwrap / podman / subuid / RAM)",
        )));
        doc_title.add_css_class("portadora-title");
        doc_title.set_hexpand(true);
        doc_title.set_halign(Align::Start);
        let refresh_doc_btn = Button::with_label(t("Yeniden Denetle", "Re-Check"));
        doc_top.append(&doc_title);
        doc_top.append(&refresh_doc_btn);
        doctor_page.append(&doc_top);

        let doc_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .vexpand(true)
            .build();
        let doc_list = GtkBox::new(Orientation::Vertical, 8);
        doc_scroll.set_child(Some(&doc_list));
        doctor_page.append(&doc_scroll);
        stack.add_named(&doctor_page, Some("doctor"));

        root.append(&stack);
        win.set_child(Some(&root));

        // Helper: refresh installed view
        let populate_installed: Rc<dyn Fn()> = {
            let inst_list = inst_list.clone();
            let status_label = status_label.clone();
            Rc::new(move || {
                clear_box(&inst_list);
                let Ok(paths) = PortadoraPaths::from_env() else {
                    return;
                };
                match load_registry(&paths) {
                    Ok(reg) if reg.packages.is_empty() => {
                        let lbl = Label::new(Some(t(
                            "Henüz Portadora üzerinden kurulu paket yok.",
                            "No packages installed via Portadora yet.",
                        )));
                        lbl.add_css_class("portadora-subtitle");
                        inst_list.append(&lbl);
                    }
                    Ok(reg) => {
                        for rec in reg.packages.values() {
                            let row = GtkBox::new(Orientation::Horizontal, 10);
                            row.add_css_class("portadora-row");
                            let info_col = GtkBox::new(Orientation::Vertical, 2);
                            info_col.set_hexpand(true);
                            let name_lbl = Label::new(Some(&format!(
                                "{}  ({})  ·  {}/100",
                                rec.pkgname, rec.version, rec.portability_score
                            )));
                            name_lbl.set_halign(Align::Start);
                            let sub_lbl = Label::new(Some(&format!(
                                "{}  ·  {}  ·  {}",
                                rec.strategy.label_tr(),
                                rec.threat_profile.label_tr(),
                                rec.install_root
                            )));
                            sub_lbl.add_css_class("portadora-subtitle");
                            sub_lbl.set_halign(Align::Start);
                            info_col.append(&name_lbl);
                            info_col.append(&sub_lbl);
                            row.append(&info_col);

                            if let Some(launcher) = rec.launchers.first().cloned() {
                                let run_btn = Button::with_label(t("Çalıştır", "Run"));
                                run_btn.add_css_class("portadora-primary");
                                let status_c = status_label.clone();
                                let pkg_c = rec.pkgname.clone();
                                run_btn.connect_clicked(move |_| {
                                    match Command::new(&launcher).spawn() {
                                        Ok(mut child) => {
                                            std::thread::spawn(move || {
                                                let _ = child.wait();
                                            });
                                            status_c.set_text(&format!(
                                                "{} ({pkg_c})",
                                                t("Başlatıldı", "Launched")
                                            ));
                                        }
                                        Err(e) => status_c.set_text(&format!("Hata: {e}")),
                                    }
                                });
                                row.append(&run_btn);
                            }

                            if rec.strategy == InstallStrategy::NativeIsolated
                                && rec.previous_version.is_some()
                            {
                                let rb_btn = Button::with_label(t("Geri Al", "Rollback"));
                                let pkg_rb = rec.pkgname.clone();
                                let status_c = status_label.clone();
                                let name_w = name_lbl.downgrade();
                                let sub_w = sub_lbl.downgrade();
                                rb_btn.connect_clicked(move |btn| {
                                    btn.set_sensitive(false);
                                    status_c.set_text(&format!("Geri alınıyor: {pkg_rb}..."));
                                    let pkg_bg = pkg_rb.clone();
                                    let (tx, rx) = async_channel::bounded(1);
                                    std::thread::spawn(move || {
                                        let res = PortadoraPaths::from_env()
                                            .and_then(|p| rollback_installed_package(&p, &pkg_bg))
                                            .map_err(|e| format!("{e:#}"));
                                        let _ = tx.send_blocking(res);
                                    });
                                    let btn_c = btn.clone();
                                    let status_ui = status_c.clone();
                                    let nw = name_w.clone();
                                    let sw = sub_w.clone();
                                    glib::spawn_future_local(async move {
                                        if let Ok(res) = rx.recv().await {
                                            match res {
                                                Ok(updated) => {
                                                    status_ui.set_text(&format!(
                                                        "{}: {} -> {}",
                                                        t("Geri alındı", "Rolled back"),
                                                        updated.pkgname,
                                                        updated.version
                                                    ));
                                                    if let Some(lbl) = nw.upgrade() {
                                                        lbl.set_text(&format!(
                                                            "{}  ({})  ·  {}/100",
                                                            updated.pkgname,
                                                            updated.version,
                                                            updated.portability_score
                                                        ));
                                                    }
                                                    if let Some(lbl) = sw.upgrade() {
                                                        lbl.set_text(&format!(
                                                            "{}  ·  {}  ·  {}",
                                                            updated.strategy.label_tr(),
                                                            updated.threat_profile.label_tr(),
                                                            updated.install_root
                                                        ));
                                                    }
                                                }
                                                Err(e) => {
                                                    status_ui.set_text(&format!("Geri alma hatası: {e}"));
                                                }
                                            }
                                        }
                                        btn_c.set_sensitive(true);
                                    });
                                });
                                row.append(&rb_btn);
                            }

                            let rem_btn = Button::with_label(t("Kaldır", "Remove"));
                            rem_btn.add_css_class("portadora-danger");
                            let pkg_rem = rec.pkgname.clone();
                            let status_c = status_label.clone();
                            let row_weak = row.downgrade();
                            let list_weak = inst_list.downgrade();
                            rem_btn.connect_clicked(move |btn| {
                                btn.set_sensitive(false);
                                status_c.set_text(&format!("Kaldırılıyor: {pkg_rem}..."));
                                let pkg_bg = pkg_rem.clone();
                                let (tx, rx) = async_channel::bounded::<Result<RemoveOutcome, String>>(1);
                                std::thread::spawn(move || {
                                    let res = PortadoraPaths::from_env()
                                        .and_then(|p| remove_installed_package(&p, &pkg_bg, false))
                                        .map_err(|e| format!("{e:#}"));
                                    let _ = tx.send_blocking(res);
                                });
                                let btn_c = btn.clone();
                                let status_ui = status_c.clone();
                                let pkg_done = pkg_rem.clone();
                                let row_w = row_weak.clone();
                                let list_w = list_weak.clone();
                                glib::spawn_future_local(async move {
                                    if let Ok(res) = rx.recv().await {
                                        match res {
                                            Ok(out) if out.removed => {
                                                let msg = if out.preserved_data_paths.is_empty() {
                                                    format!(
                                                        "{} ({pkg_done})",
                                                        t("Kaldırıldı", "Removed")
                                                    )
                                                } else {
                                                    format!(
                                                        "{} ({pkg_done}) — {}",
                                                        t("Kaldırıldı", "Removed"),
                                                        t(
                                                            "kullanıcı verileri korundu (silmek için: portadora remove --purge-data)",
                                                            "user data preserved (delete with: portadora remove --purge-data)"
                                                        )
                                                    )
                                                };
                                                status_ui.set_text(&msg);
                                                if let (Some(l), Some(r)) =
                                                    (list_w.upgrade(), row_w.upgrade())
                                                {
                                                    l.remove(&r);
                                                }
                                            }
                                            Ok(_) => status_ui.set_text("Paket zaten kurulu değil."),
                                            Err(e) => status_ui.set_text(&format!("Kaldırma hatası: {e}")),
                                        }
                                    }
                                    btn_c.set_sensitive(true);
                                });
                            });
                            row.append(&rem_btn);
                            inst_list.append(&row);
                        }
                    }
                    Err(e) => {
                        let lbl = Label::new(Some(&format!("Registry okuma hatası: {e}")));
                        inst_list.append(&lbl);
                    }
                }
            })
        };

        // Helper: refresh doctor view asynchronously so `podman unshare` never blocks GTK4 main thread
        let populate_doctor: Rc<dyn Fn()> = {
            let doc_list = doc_list.clone();
            Rc::new(move || {
                clear_box(&doc_list);
                let loading = Label::new(Some(t(
                    "Sistem denetleniyor (bwrap / podman / subuid / RAM)...",
                    "Checking system (bwrap / podman / subuid / RAM)...",
                )));
                loading.add_css_class("portadora-subtitle");
                loading.set_halign(Align::Start);
                doc_list.append(&loading);

                let (tx, rx) = async_channel::bounded(1);
                std::thread::spawn(move || {
                    let res = PortadoraPaths::from_env().map(|p| run_doctor(&p));
                    let _ = tx.send_blocking(res);
                });
                let doc_ui = doc_list.clone();
                glib::spawn_future_local(async move {
                    if let Ok(Ok(rep)) = rx.recv().await {
                        clear_box(&doc_ui);
                        let summary = Label::new(Some(&format!(
                            "Dizin: {}  ·  Live ISO: {}  ·  Kullanılabilir RAM: {} MiB",
                            rep.root_dir, rep.is_live_iso, rep.mem_available_mib
                        )));
                        summary.add_css_class("portadora-subtitle");
                        summary.set_halign(Align::Start);
                        doc_ui.append(&summary);
                        for c in rep.checks {
                            let row = GtkBox::new(Orientation::Horizontal, 10);
                            row.add_css_class("portadora-row");
                            let badge = Label::new(Some(if c.ok { "OK" } else { "WARN" }));
                            badge.add_css_class("portadora-pill");
                            badge.add_css_class(if c.ok { "pill-portable" } else { "pill-review" });
                            let name = Label::new(Some(&c.name));
                            name.set_width_chars(24);
                            name.set_halign(Align::Start);
                            let det = Label::new(Some(&c.detail));
                            det.set_wrap(true);
                            det.set_halign(Align::Start);
                            det.set_hexpand(true);
                            row.append(&badge);
                            row.append(&name);
                            row.append(&det);
                            doc_ui.append(&row);
                        }
                    }
                });
            })
        };

        // Helper: render PortabilityReport into right detail panel
        let render_report: Rc<dyn Fn(PortabilityReport)> = {
            let detail_box = detail_box.clone();
            let status_label = status_label.clone();
            let strategy_dd = strategy_dd.clone();
            let profile_dd = profile_dd.clone();
            let ai_dd = ai_dd.clone();
            let populate_installed = populate_installed.clone();
            Rc::new(move |rep: PortabilityReport| {
                clear_box(&detail_box);

                let top = GtkBox::new(Orientation::Horizontal, 10);
                let pkg_lbl = Label::new(Some(&format!(
                    "{}  {}",
                    rep.ir.pkgname,
                    rep.ir.full_version()
                )));
                pkg_lbl.add_css_class("portadora-title");
                pkg_lbl.set_hexpand(true);
                pkg_lbl.set_halign(Align::Start);

                let verdict_pill = Label::new(Some(rep.verdict.label_tr()));
                verdict_pill.add_css_class("portadora-pill");
                verdict_pill.add_css_class(match rep.verdict {
                    AuditVerdict::Portable => "pill-portable",
                    AuditVerdict::NeedsReview => "pill-review",
                    AuditVerdict::Rejected => "pill-rejected",
                });
                let strat_pill = Label::new(Some(rep.recommended_strategy.label_tr()));
                strat_pill.add_css_class("portadora-pill");
                strat_pill.add_css_class("pill-neutral");
                top.append(&pkg_lbl);
                top.append(&verdict_pill);
                top.append(&strat_pill);
                detail_box.append(&top);

                if !rep.ir.pkgdesc.is_empty() {
                    let desc = Label::new(Some(&rep.ir.pkgdesc));
                    desc.add_css_class("portadora-subtitle");
                    desc.set_halign(Align::Start);
                    desc.set_wrap(true);
                    detail_box.append(&desc);
                }

                // Portability Score progress bar
                let score_bar = ProgressBar::new();
                score_bar.set_fraction((rep.score as f64 / 100.0).clamp(0.0, 1.0));
                score_bar.set_show_text(true);
                score_bar.set_text(Some(&format!(
                    "Portability Score: {}/100  ·  Derleme: {}",
                    rep.score,
                    rep.ir.build_system.label_tr()
                )));
                detail_box.append(&score_bar);

                // Breakdown strip
                let bd = Label::new(Some(&format!(
                    "Mod: {}  |  Profil: {}\nMetadata: {}  |  Deps: {}  |  Build: {}  |  Security: {}  |  ELF/ABI: {}",
                    rep.compatibility_mode.label_tr(),
                    rep.audit_fingerprint.target_profile.label_tr(),
                    stage_label(rep.breakdown.metadata),
                    stage_label(rep.breakdown.dependencies),
                    stage_label(rep.breakdown.build_instructions),
                    stage_label(rep.breakdown.security_audit),
                    stage_label(rep.breakdown.elf_abi),
                )));
                bd.add_css_class("portadora-subtitle");
                bd.set_halign(Align::Start);
                detail_box.append(&bd);

                // Action buttons row
                let actions = GtkBox::new(Orientation::Horizontal, 8);
                let allow_review_chk = CheckButton::with_label(t(
                    "İnceledim (NeedsReview izni)",
                    "Reviewed (allow NeedsReview)",
                ));
                allow_review_chk.set_visible(rep.verdict == AuditVerdict::NeedsReview);

                let install_btn = Button::with_label(t("İzole Kur", "Install Isolated"));
                install_btn.add_css_class("portadora-primary");
                install_btn.set_sensitive(rep.verdict != AuditVerdict::Rejected);
                if rep.verdict == AuditVerdict::Rejected {
                    install_btn.set_tooltip_text(Some(t(
                        "Deterministik güvenlik motoru tarafından kritik bulgu nedeniyle engellendi.",
                        "Blocked by deterministic Security Engine due to critical finding(s).",
                    )));
                }

                let export_spec_btn = Button::with_label(t("RPM .spec Dışa Aktar", "Export RPM .spec"));
                export_spec_btn.set_sensitive(rep.verdict != AuditVerdict::Rejected);
                if rep.verdict == AuditVerdict::Rejected {
                    export_spec_btn.set_tooltip_text(Some(t(
                        "Reddedilmiş paket için derlenebilir RPM .spec üretilemez.",
                        "Cannot emit a buildable RPM .spec for a Rejected package.",
                    )));
                }
                let build_rpm_btn = Button::with_label(t("RPM Derle (.rpm)", "Build RPM (.rpm)"));
                let can_build_rpm = rep.verdict != AuditVerdict::Rejected
                    && rep.ir.build_system.is_declarative_native_candidate();
                build_rpm_btn.set_sensitive(can_build_rpm);
                if !can_build_rpm {
                    build_rpm_btn.set_tooltip_text(Some(t(
                        "Yalnızca reddedilmemiş hazır ikili/AppImage paketler için yerel RPM derlenebilir.",
                        "Local RPM build is only supported for non-rejected declarative binary/AppImage packages.",
                    )));
                }

                let verify_repro_chk = CheckButton::with_label(t(
                    "Tekrarlanabilirlik (2x)",
                    "Verify Reproducible (2x)",
                ));
                verify_repro_chk.set_sensitive(can_build_rpm);

                let clean_chroot_chk = CheckButton::with_label(t(
                    "Mock Chroot",
                    "Mock Chroot",
                ));
                let mock_present = std::path::Path::new("/usr/bin/mock").is_file();
                clean_chroot_chk.set_sensitive(can_build_rpm && mock_present);
                if !mock_present {
                    clean_chroot_chk.set_tooltip_text(Some(t(
                        "/usr/bin/mock kurulu değil (temiz Fedora 45 chroot için `mock` paketini kurun).",
                        "/usr/bin/mock is not installed (install `mock` for clean Fedora 45 chroot builds).",
                    )));
                }

                actions.append(&install_btn);
                actions.append(&export_spec_btn);
                actions.append(&build_rpm_btn);
                actions.append(&verify_repro_chk);
                actions.append(&clean_chroot_chk);
                actions.append(&allow_review_chk);
                detail_box.append(&actions);

                // Wire Build Fedora 45 RPM (.rpm) on background thread
                {
                    let pkg_c = rep.ir.pkgname.clone();
                    let audited_fp = rep.audit_fingerprint.fingerprint_sha256.clone();
                    let status_c = status_label.clone();
                    let profile_dd = profile_dd.clone();
                    let allow_review_chk = allow_review_chk.clone();
                    let verify_repro_chk = verify_repro_chk.clone();
                    let clean_chroot_chk = clean_chroot_chk.clone();
                    build_rpm_btn.connect_clicked(move |btn| {
                        btn.set_sensitive(false);
                        let want_repro = verify_repro_chk.is_active();
                        let want_chroot = clean_chroot_chk.is_active();
                        status_c.set_text(&format!(
                            "Fedora 45 RPM derleniyor: {pkg_c} ({}{})...",
                            if want_chroot { "mock clean chroot" } else { "rpmbuild + rpmlint" },
                            if want_repro { " + 2x reproducibility" } else { "" }
                        ));
                        let req_prof = selected_profile(&profile_dd);
                        let allow_nr = allow_review_chk.is_active();
                        let pkg_bg = pkg_c.clone();
                        let fp_bg = audited_fp.clone();
                        let (tx, rx) = async_channel::bounded::<Result<String, String>>(1);
                        std::thread::spawn(move || {
                            let res = PortadoraPaths::from_env()
                                .and_then(|p| {
                                    let opts = RpmBuildOptions {
                                        allow_needs_review: allow_nr,
                                        requested_profile: req_prof,
                                        expected_audit_fingerprint: Some(fp_bg),
                                        use_clean_chroot: want_chroot,
                                        verify_reproducible: want_repro,
                                        no_cache: false,
                                        source_date_epoch: None,
                                        out_dir: None,
                                        local_snapshot_dir: None,
                                        quiet_stdout: true,
                                    };
                                    audit_and_build_fedora_rpm(&p, &pkg_bg, AiMode::Off, &opts)
                                })
                                .map(|(_, rpm_rep)| {
                                    let cache_tag = if rpm_rep.cache_hit { " [cache]" } else { "" };
                                    format!(
                                        "RPM hazır{cache_tag}: {} [{} | {}] — {}",
                                        rpm_rep.rpm_path.as_deref().unwrap_or("-"),
                                        rpm_rep.stage.label_tr(),
                                        rpm_rep.reproducibility.status.label_tr(),
                                        rpm_rep
                                            .rpm_sha256
                                            .as_deref()
                                            .map(|h| &h[..12.min(h.len())])
                                            .unwrap_or("-")
                                    )
                                })
                                .map_err(|e| format!("{e:#}"));
                            let _ = tx.send_blocking(res);
                        });
                        let btn_c = btn.clone();
                        let status_done = status_c.clone();
                        glib::MainContext::default().spawn_local(async move {
                            if let Ok(result) = rx.recv().await {
                                match result {
                                    Ok(msg) => status_done.set_text(&msg),
                                    Err(err) => status_done.set_text(&format!("RPM derleme hatası: {err}")),
                                }
                            }
                            btn_c.set_sensitive(true);
                        });
                    });
                }

                // Wire Export RPM .spec
                {
                    let rep_c = rep.clone();
                    let status_c = status_label.clone();
                    export_spec_btn.connect_clicked(move |_| {
                        match generate_fedora_rpm_spec_checked(&rep_c, false) {
                            Ok((spec_text, rpm_rep)) => {
                                let Some(home) = std::env::var_os("HOME")
                                    .filter(|v| !v.is_empty())
                                    .map(PathBuf::from)
                                else {
                                    status_c.set_text(t(
                                        "Hata: HOME ortam değişkeni tanımlı değil.",
                                        "Error: HOME environment variable is not set.",
                                    ));
                                    return;
                                };
                                let out_dir = home.join("portadora-specs");
                                if let Err(e) = std::fs::create_dir_all(&out_dir) {
                                    status_c.set_text(&format!("Dizin hatası: {e}"));
                                    return;
                                }
                                let out_file = out_dir.join(format!("{}.spec", rep_c.ir.pkgname));
                                match solar_common::persistence::atomic_write(
                                    &out_file,
                                    spec_text.as_bytes(),
                                ) {
                                    Ok(()) => status_c.set_text(&format!(
                                        "RPM .spec kaydedildi: {} ({})",
                                        out_file.display(),
                                        rpm_rep.stage.label_tr()
                                    )),
                                    Err(e) => status_c.set_text(&format!("Yazma hatası: {e}")),
                                }
                            }
                            Err(e) => status_c.set_text(&format!("Spec üretme hatası: {e}")),
                        }
                    });
                }

                // Wire Install Isolated (background thread)
                {
                    let pkg_c = rep.ir.pkgname.clone();
                    let audited_fp_struct = rep.audit_fingerprint.clone();
                    let status_c = status_label.clone();
                    let strategy_dd = strategy_dd.clone();
                    let profile_dd = profile_dd.clone();
                    let ai_dd = ai_dd.clone();
                    let allow_review_chk = allow_review_chk.clone();
                    let populate_installed = populate_installed.clone();
                    install_btn.connect_clicked(move |btn| {
                        btn.set_sensitive(false);
                        status_c.set_text(&format!(
                            "Kuruluyor: {pkg_c} (doğrulanmış izole kurulum)..."
                        ));
                        let req_strat = selected_strategy(&strategy_dd);
                        let req_prof = selected_profile(&profile_dd);
                        let ai_mode = selected_ai_mode(&ai_dd);
                        let allow_nr = allow_review_chk.is_active();
                        let pkg_bg = pkg_c.clone();
                        // Bind strictly to the audited fingerprint as inspected — changing the profile
                        // dropdown post-audit MUST trigger AUDIT_FINGERPRINT_MISMATCH requiring re-audit!
                        let fp_bg = audited_fp_struct.fingerprint_sha256.clone();
                        let (tx, rx) = async_channel::bounded::<Result<String, String>>(1);
                        std::thread::spawn(move || {
                            let res = PortadoraPaths::from_env()
                                .and_then(|p| {
                                    let opts = InstallOptions {
                                        requested_strategy: req_strat,
                                        requested_profile: req_prof,
                                        allow_needs_review: allow_nr,
                                        expected_audit_fingerprint: Some(fp_bg),
                                        allow_live_ram: false,
                                        no_cache: false,
                                        local_snapshot_dir: None,
                                        quiet_stdout: true,
                                    };
                                    audit_and_install_package(&p, &pkg_bg, ai_mode, &opts)
                                })
                                .map(|(_, rec)| {
                                    format!(
                                        "Kuruldu: {} ({}) -> {}",
                                        rec.pkgname,
                                        rec.strategy.label_tr(),
                                        rec.install_root
                                    )
                                })
                                .map_err(|e| format!("{e:#}"));
                            let _ = tx.send_blocking(res);
                        });
                        let btn_c = btn.clone();
                        let status_ui = status_c.clone();
                        let pop_inst = populate_installed.clone();
                        glib::spawn_future_local(async move {
                            if let Ok(res) = rx.recv().await {
                                match res {
                                    Ok(msg) => {
                                        status_ui.set_text(&msg);
                                        pop_inst();
                                    }
                                    Err(err) => status_ui.set_text(&format!("Kurulum hatası: {err}")),
                                }
                            }
                            btn_c.set_sensitive(true);
                        });
                    });
                }

                detail_box.append(&Separator::new(Orientation::Horizontal));

                // Security Findings
                let sec_hdr = Label::new(Some(&format!(
                    "{} (Critical: {}, High: {}, Warn: {})",
                    t("Deterministik Güvenlik Bulguları", "Deterministic Security Findings"),
                    rep.security.critical_count,
                    rep.security.high_count,
                    rep.security.warn_count
                )));
                sec_hdr.set_halign(Align::Start);
                detail_box.append(&sec_hdr);

                if rep.security.findings.is_empty() {
                    let ok_lbl = Label::new(Some(t(
                        "Kritik veya yüksek riskli statik bulgu saptanmadı.",
                        "No critical or high static findings detected.",
                    )));
                    ok_lbl.add_css_class("portadora-subtitle");
                    ok_lbl.set_halign(Align::Start);
                    detail_box.append(&ok_lbl);
                } else {
                    for f in &rep.security.findings {
                        let frow = GtkBox::new(Orientation::Horizontal, 8);
                        frow.add_css_class("portadora-row");
                        let sev_lbl = Label::new(Some(&format!("{:?}", f.severity)));
                        sev_lbl.add_css_class("portadora-pill");
                        sev_lbl.add_css_class(match f.severity {
                            Severity::Critical => "pill-rejected",
                            Severity::High | Severity::Warn => "pill-review",
                            Severity::Info => "pill-neutral",
                        });
                        let msg = Label::new(Some(&format!(
                            "[{}]{} {}",
                            f.code,
                            f.line.map(|l| format!(" L{l}")).unwrap_or_default(),
                            f.message
                        )));
                        msg.set_wrap(true);
                        msg.set_halign(Align::Start);
                        msg.set_hexpand(true);
                        frow.append(&sev_lbl);
                        frow.append(&msg);
                        detail_box.append(&frow);
                    }
                }

                // Dependencies table
                if !rep.dependencies.is_empty() {
                    detail_box.append(&Separator::new(Orientation::Horizontal));
                    let dep_hdr = Label::new(Some(t(
                        "Arch -> Fedora 45 Bağımlılık Eşlemesi",
                        "Arch -> Fedora 45 Dependency Mapping",
                    )));
                    dep_hdr.set_halign(Align::Start);
                    detail_box.append(&dep_hdr);

                    for d in &rep.dependencies {
                        let target = if d.fedora_packages.is_empty() {
                            t("Eşleşmedi (Arch OCI önerilir)", "Unmapped (Arch OCI recommended)").to_string()
                        } else {
                            d.fedora_packages.join(", ")
                        };
                        let dlbl = Label::new(Some(&format!(
                            "• [{}] {}  ->  {}  ({})",
                            d.role, d.arch_name, target, d.source
                        )));
                        dlbl.add_css_class("portadora-subtitle");
                        dlbl.set_halign(Align::Start);
                        dlbl.set_wrap(true);
                        detail_box.append(&dlbl);
                    }
                }

                // Optional AI Advisor note
                if let Some(ref ai) = rep.ai_note {
                    detail_box.append(&Separator::new(Orientation::Horizontal));
                    let ai_hdr = Label::new(Some(&format!(
                        "Blaze AI Motion Önerisi ({:?} · Modeller: {})",
                        ai.mode,
                        if ai.models_consulted.is_empty() {
                            "yok".to_string()
                        } else {
                            ai.models_consulted.join(", ")
                        }
                    )));
                    ai_hdr.set_halign(Align::Start);
                    detail_box.append(&ai_hdr);
                    let ai_body = Label::new(Some(&ai.summary));
                    ai_body.set_wrap(true);
                    ai_body.set_halign(Align::Start);
                    detail_box.append(&ai_body);
                    let disc = Label::new(Some(&ai.authority_disclaimer));
                    disc.add_css_class("portadora-subtitle");
                    disc.set_wrap(true);
                    disc.set_halign(Align::Start);
                    detail_box.append(&disc);
                }
            })
        };

        // Helper: trigger audit for a specific pkgname on a background thread
        let run_audit_for: Rc<dyn Fn(String)> = {
            let status_label = status_label.clone();
            let ai_dd = ai_dd.clone();
            let profile_dd = profile_dd.clone();
            let render_report = render_report.clone();
            Rc::new(move |pkgname: String| {
                let ai_mode = selected_ai_mode(&ai_dd);
                let req_prof = selected_profile(&profile_dd);
                if ai_mode != AiMode::Off && !SolarConfig::load().omnibar.allows_local_ai() {
                    status_label.set_text(t(
                        "KVKK yerel AI onayı olmadan AI Advisor çalışmaz (SolarUI Ayarları -> Gizlilik); salt deterministik denetim yapılıyor.",
                        "Local AI KVKK consent required for AI Advisor; running deterministic audit only.",
                    ));
                } else {
                    status_label.set_text(&format!("AUR snapshot indiriliyor & denetleniyor: {pkgname}..."));
                }

                let (tx, rx) = async_channel::bounded::<Result<PortabilityReport, String>>(1);
                let pkg_bg = pkgname.clone();
                std::thread::spawn(move || {
                    let res = PortadoraPaths::from_env()
                        .and_then(|p| {
                            let (_, mut rep) =
                                inspect_or_audit_package(&p, &pkg_bg, None, true, ai_mode)?;
                            if let Some(prof) = req_prof {
                                rep.audit_fingerprint.target_profile = prof;
                                rep.audit_fingerprint.recompute_digest();
                            }
                            save_audit_receipt(&p, &rep.audit_fingerprint)?;
                            Ok(rep)
                        })
                        .map_err(|e| format!("{e:#}"));
                    let _ = tx.send_blocking(res);
                });

                let status_ui = status_label.clone();
                let render_ui = render_report.clone();
                glib::spawn_future_local(async move {
                    if let Ok(res) = rx.recv().await {
                        match res {
                            Ok(rep) => {
                                status_ui.set_text(&format!(
                                    "Denetim tamamlandı: {} — {}/100 ({})",
                                    rep.ir.pkgname,
                                    rep.score,
                                    rep.verdict.label_tr()
                                ));
                                render_ui(rep);
                            }
                            Err(err) => status_ui.set_text(&format!("Denetim hatası: {err}")),
                        }
                    }
                });
            })
        };

        // Wire Search Action
        let do_search: Rc<dyn Fn()> = {
            let search_entry = search_entry.clone();
            let results_box = results_box.clone();
            let status_label = status_label.clone();
            let run_audit_for = run_audit_for.clone();
            Rc::new(move || {
                let q = search_entry.text().trim().to_string();
                if q.len() < 2 {
                    status_label.set_text(t(
                        "En az 2 karakter girin.",
                        "Enter at least 2 characters.",
                    ));
                    return;
                }
                status_label.set_text(&format!("AUR aranıyor: '{q}'..."));
                let (tx, rx) = async_channel::bounded::<Result<Vec<AurSearchHit>, String>>(1);
                std::thread::spawn(move || {
                    let res = PortadoraPaths::from_env()
                        .and_then(|p| {
                            p.ensure_dirs()?;
                            search_aur(&q, &p.cache_dir, 30)
                        })
                        .map_err(|e| format!("{e:#}"));
                    let _ = tx.send_blocking(res);
                });
                let results_ui = results_box.clone();
                let status_ui = status_label.clone();
                let audit_fn = run_audit_for.clone();
                glib::spawn_future_local(async move {
                    if let Ok(res) = rx.recv().await {
                        clear_box(&results_ui);
                        match res {
                            Ok(hits) if hits.is_empty() => {
                                status_ui.set_text(t("Sonuç bulunamadı.", "No results found."));
                            }
                            Ok(hits) => {
                                status_ui.set_text(&format!(
                                    "{} AUR paketi bulundu.",
                                    hits.len()
                                ));
                                for hit in hits {
                                    let row = GtkBox::new(Orientation::Vertical, 4);
                                    row.add_css_class("portadora-row");
                                    let top = GtkBox::new(Orientation::Horizontal, 6);
                                    let n = Label::new(Some(&hit.name));
                                    n.set_halign(Align::Start);
                                    n.set_hexpand(true);
                                    let v = Label::new(Some(&format!("★ {}", hit.num_votes)));
                                    v.add_css_class("portadora-subtitle");
                                    top.append(&n);
                                    top.append(&v);
                                    row.append(&top);

                                    let desc = Label::new(Some(&hit.description));
                                    desc.add_css_class("portadora-subtitle");
                                    desc.set_halign(Align::Start);
                                    desc.set_wrap(true);
                                    row.append(&desc);

                                    let btn = Button::with_label(t("Denetle", "Audit"));
                                    let pkg_name = hit.name.clone();
                                    let audit_c = audit_fn.clone();
                                    btn.connect_clicked(move |_| audit_c(pkg_name.clone()));
                                    row.append(&btn);
                                    results_ui.append(&row);
                                }
                            }
                            Err(e) => status_ui.set_text(&format!("AUR arama hatası: {e}")),
                        }
                    }
                });
            })
        };

        {
            let do_search = do_search.clone();
            search_btn.connect_clicked(move |_| do_search());
        }
        {
            let do_search = do_search.clone();
            search_entry.connect_activate(move |_| do_search());
        }
        {
            let search_entry = search_entry.clone();
            let run_audit_for = run_audit_for.clone();
            direct_audit_btn.connect_clicked(move |_| {
                let pkg = search_entry.text().trim().to_string();
                if !pkg.is_empty() {
                    run_audit_for(pkg);
                }
            });
        }

        // Nav wiring
        {
            let stack = stack.clone();
            nav_discover.connect_clicked(move |_| stack.set_visible_child_name("discover"));
        }
        {
            let stack = stack.clone();
            let pop = populate_installed.clone();
            nav_installed.connect_clicked(move |_| {
                pop();
                stack.set_visible_child_name("installed");
            });
        }
        {
            let pop = populate_installed.clone();
            refresh_inst_btn.connect_clicked(move |_| pop());
        }
        {
            let stack = stack.clone();
            let pop = populate_doctor.clone();
            nav_doctor.connect_clicked(move |_| {
                pop();
                stack.set_visible_child_name("doctor");
            });
        }
        {
            let pop = populate_doctor.clone();
            refresh_doc_btn.connect_clicked(move |_| pop());
        }

        win.present();
    });

    app.run_with_args::<&str>(&[]);
}
