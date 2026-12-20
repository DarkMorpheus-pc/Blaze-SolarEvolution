//! Native GTK4 Material 3 Glass Manager for BSM / Portadora macOS (`solar-shell bsm`).
//!
//! Zero stubs: every button, dropdown, switch, and file dialog executes real `blaze-bsm`
//! operations on background worker threads and renders live host doctor checks, toolchain
//! status, macOS setup state, app catalog, `.desktop` shortcut sync, WebDAV sharing,
//! Btrfs CoW snapshots, and runtime password management.

use blaze_bsm::apps::{install_package_file, sync_desktop_entries, AppRegistry};
use blaze_bsm::daemon::daemon_call;
use blaze_bsm::host_probe::{run_host_doctor, CheckStatus};
use blaze_bsm::provisioner::{
    ensure_runtime_password, save_runtime_password, start_setup, ProvSnapshot, SetupOptions,
};
use blaze_bsm::runtime_host::{RuntimeHost, RuntimeState};
use blaze_bsm::toolchain::{
    inspect_toolchain, install_prebuilt_toolchain, stage_patched_source_build,
};
use blaze_bsm::{require_non_root, BsmConfig, BsmPaths, GraphicsMode, BSM_VERSION};
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CssProvider, DropDown, Entry,
    FileDialog, Label, Orientation, PolicyType, ProgressBar, ScrolledWindow, Stack,
    StackTransitionType, StringList, Switch,
};
use serde_json::json;
use solar_common::{resolve_theme_tokens, t, SolarConfig};
use std::cell::RefCell;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;

const BSM_CSS: &str = r#"
window.bsm-window {
    background: #0b1019;
    color: #f1f5f9;
}
.bsm-header {
    background: rgba(16, 22, 36, 0.95);
    border-bottom: 1px solid rgba(148, 163, 184, 0.18);
    padding: 12px 18px;
}
.bsm-title {
    font-size: 18px;
    font-weight: 800;
    color: #f8fafc;
}
.bsm-subtitle {
    font-size: 12px;
    color: #94a3b8;
}
.bsm-card {
    background: rgba(20, 28, 44, 0.88);
    border: 1px solid rgba(148, 163, 184, 0.18);
    border-radius: 14px;
    padding: 14px 16px;
}
.bsm-row {
    background: rgba(14, 20, 34, 0.78);
    border: 1px solid rgba(148, 163, 184, 0.14);
    border-radius: 10px;
    padding: 10px 12px;
}
.bsm-pill {
    border-radius: 999px;
    padding: 3px 10px;
    font-size: 11px;
    font-weight: 700;
}
.pill-ok {
    background: rgba(16, 185, 129, 0.20);
    color: #6ee7b7;
    border: 1px solid rgba(16, 185, 129, 0.45);
}
.pill-warn {
    background: rgba(245, 158, 11, 0.20);
    color: #fcd34d;
    border: 1px solid rgba(245, 158, 11, 0.45);
}
.pill-fail {
    background: rgba(244, 63, 94, 0.22);
    color: #fda4af;
    border: 1px solid rgba(244, 63, 94, 0.50);
}
.bsm-primary {
    background: #38bdf8;
    color: #082f49;
    font-weight: 700;
    border-radius: 10px;
    padding: 7px 14px;
}
.bsm-danger {
    background: rgba(244, 63, 94, 0.20);
    color: #fda4af;
    border: 1px solid rgba(244, 63, 94, 0.45);
    font-weight: 700;
    border-radius: 10px;
    padding: 7px 12px;
}
.bsm-status {
    font-size: 12px;
    color: #cbd5e1;
}
.bsm-nav-active {
    background: rgba(56, 189, 248, 0.20);
    color: #f8fafc;
    font-weight: 700;
    border: 1px solid #38bdf8;
    border-radius: 8px;
}
"#;

fn clear_box(container: &GtkBox) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn spawn_bg<T, F, C>(work: F, on_done: C)
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
    C: FnOnce(T) + 'static,
{
    let (tx, rx) = async_channel::bounded::<T>(1);
    std::thread::spawn(move || {
        let _ = tx.send_blocking(work());
    });
    glib::spawn_future_local(async move {
        if let Ok(val) = rx.recv().await {
            on_done(val);
        }
    });
}

pub fn launch_bsm_window() {
    launch_bsm_window_with_page(None);
}

pub fn launch_bsm_window_with_page(initial_page: Option<String>) {
    if let Err(msg) = require_non_root() {
        eprintln!("{msg}");
        std::process::exit(1);
    }

    if std::env::var_os("BLAZE_BSM_FORCE_GTK").as_deref() != Some(std::ffi::OsStr::new("1")) {
        let webui_path = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().and_then(|d| d.parent()).map(|p| p.join("libexec/blaze-bsm-webui")))
            .filter(|p| p.is_file())
            .unwrap_or_else(|| PathBuf::from("/usr/libexec/blaze-bsm-webui"));
        let ui_bundle = PathBuf::from("/usr/share/blaze-bsm-ui/index.html");
        if webui_path.is_file() && (ui_bundle.is_file() || std::env::var_os("BLAZE_BSM_UI_DIR").is_some()) {
            let web_section = match initial_page.as_deref() {
                Some("apps") => "apps",
                Some("storage") | Some("sharing") => "sharing",
                Some("doctor") => "doctor",
                Some("aur") => "aur",
                _ => "general",
            };
            match Command::new(&webui_path).arg("--page").arg(web_section).status() {
                Ok(st) if st.success() => return,
                Ok(st) => eprintln!("blaze-bsm-webui exited with {st}, falling back to GTK4 manager"),
                Err(err) => eprintln!("blaze-bsm-webui launch failed ({err}), falling back to GTK4 manager"),
            }
        }
    }

    let valid_page = match initial_page.as_deref() {
        Some("overview" | "apps" | "storage" | "doctor") => initial_page,
        _ => None,
    };

    let app = Application::builder()
        .application_id("tr.com.blazeos.bsm")
        .build();

    app.connect_activate(move |app| {
        let cfg = SolarConfig::load();
        let tokens = resolve_theme_tokens(&cfg.appearance);
        let provider = CssProvider::new();
        let css = format!(
            "{BSM_CSS}\n.bsm-primary {{ background: {}; }}\n.bsm-nav-active {{ border-color: {}; }}\n",
            tokens.accent_hex, tokens.accent_hex
        );
        provider.load_from_string(&css);
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        let win = ApplicationWindow::builder()
            .application(app)
            .title(t(
                "Portadora macOS — BSM (Blaze Subsystem for macOS)",
                "Portadora macOS — BSM (Blaze Subsystem for macOS)",
            ))
            .default_width(1040)
            .default_height(720)
            .build();
        win.add_css_class("bsm-window");

        let root = GtkBox::new(Orientation::Vertical, 0);

        // Header
        let header = GtkBox::new(Orientation::Horizontal, 10);
        header.add_css_class("bsm-header");
        let brand = GtkBox::new(Orientation::Vertical, 2);
        let title = Label::new(Some(&format!("Portadora macOS (BSM v{BSM_VERSION})")));
        title.add_css_class("bsm-title");
        title.set_halign(Align::Start);
        let sub = Label::new(Some(t(
            "KVM + reims-vgpu (Vulkan) + PipeWire + Wayland/Niri · Rootless & Apple İkili İçermez",
            "KVM + reims-vgpu (Vulkan) + PipeWire + Wayland/Niri · Rootless & Zero Apple Binaries",
        )));
        sub.add_css_class("bsm-subtitle");
        sub.set_halign(Align::Start);
        brand.append(&title);
        brand.append(&sub);
        header.append(&brand);

        let spacer = GtkBox::new(Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        header.append(&spacer);

        let nav_overview = Button::with_label(t("Genel & Kurulum", "Overview & Setup"));
        let nav_apps = Button::with_label(t("Uygulamalar", "Apps"));
        let nav_storage = Button::with_label(t("Paylaşım & Disk", "Sharing & Storage"));
        let nav_doctor = Button::with_label(t("Doktor", "Doctor"));
        let nav_aur = Button::with_label(t("AUR Köprüsü", "AUR Bridge"));
        header.append(&nav_overview);
        header.append(&nav_apps);
        header.append(&nav_storage);
        header.append(&nav_doctor);
        header.append(&nav_aur);
        root.append(&header);

        let status_label = Label::new(Some(t(
            "Hazır — sistem durumu yükleniyor...",
            "Ready — loading runtime status...",
        )));
        status_label.add_css_class("bsm-status");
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

        // Shared mutable selection for setup dialog
        let selected_installer: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));
        let selected_storage: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));
        let suppress_webdav_signal: Rc<std::cell::Cell<bool>> =
            Rc::new(std::cell::Cell::new(false));

        // ======================== OVERVIEW & SETUP PAGE ========================
        let overview_page = GtkBox::new(Orientation::Vertical, 12);
        overview_page.set_margin_start(18);
        overview_page.set_margin_end(18);
        overview_page.set_margin_top(8);
        overview_page.set_margin_bottom(14);

        let rt_card = GtkBox::new(Orientation::Vertical, 8);
        rt_card.add_css_class("bsm-card");
        let rt_top = GtkBox::new(Orientation::Horizontal, 10);
        let rt_title = Label::new(Some(t("macOS Çalışma Zamanı", "macOS Runtime")));
        rt_title.add_css_class("bsm-title");
        rt_title.set_halign(Align::Start);
        rt_title.set_hexpand(true);
        let rt_pill = Label::new(Some("..."));
        rt_pill.add_css_class("bsm-pill");
        rt_pill.add_css_class("pill-warn");
        rt_top.append(&rt_title);
        rt_top.append(&rt_pill);
        rt_card.append(&rt_top);

        let rt_meta = Label::new(Some(""));
        rt_meta.add_css_class("bsm-subtitle");
        rt_meta.set_halign(Align::Start);
        rt_meta.set_wrap(true);
        rt_card.append(&rt_meta);

        let rt_btns = GtkBox::new(Orientation::Horizontal, 8);
        let btn_start = Button::with_label(t("Başlat", "Start"));
        btn_start.add_css_class("bsm-primary");
        let btn_fullscreen_mode = Button::with_label(t(
            "Tam macOS Modu",
            "Full macOS Mode",
        ));
        btn_fullscreen_mode.add_css_class("bsm-primary");
        let btn_pause = Button::with_label(t("Duraklat", "Pause"));
        let btn_resume = Button::with_label(t("Devam", "Resume"));
        let btn_stop = Button::with_label(t("Durdur", "Stop"));
        btn_stop.add_css_class("bsm-danger");
        let btn_refresh = Button::with_label(t("Yenile", "Refresh"));
        rt_btns.append(&btn_start);
        rt_btns.append(&btn_fullscreen_mode);
        rt_btns.append(&btn_pause);
        rt_btns.append(&btn_resume);
        rt_btns.append(&btn_stop);
        rt_btns.append(&btn_refresh);
        rt_card.append(&rt_btns);
        overview_page.append(&rt_card);

        // Toolchain card
        let tc_card = GtkBox::new(Orientation::Vertical, 8);
        tc_card.add_css_class("bsm-card");
        let tc_label = Label::new(Some(t(
            "reims-vgpu & QEMU Linux Araç Zinciri",
            "reims-vgpu & QEMU Linux Toolchain",
        )));
        tc_label.set_halign(Align::Start);
        let tc_info = Label::new(Some(""));
        tc_info.add_css_class("bsm-subtitle");
        tc_info.set_halign(Align::Start);
        tc_info.set_wrap(true);
        let tc_btns = GtkBox::new(Orientation::Horizontal, 8);
        let btn_tc_install = Button::with_label(t(
            "Hazır Toolchain Kur (SHA-256 Doğrulamalı)",
            "Install Prebuilt Toolchain (SHA-256 Verified)",
        ));
        btn_tc_install.add_css_class("bsm-primary");
        let btn_tc_patch = Button::with_label(t(
            "Yamalı Kaynak Derleme Betiği Hazırla",
            "Stage Patched Source Build Script",
        ));
        tc_btns.append(&btn_tc_install);
        tc_btns.append(&btn_tc_patch);
        tc_card.append(&tc_label);
        tc_card.append(&tc_info);
        tc_card.append(&tc_btns);
        overview_page.append(&tc_card);

        // Setup & Resource card
        let setup_card = GtkBox::new(Orientation::Vertical, 8);
        setup_card.add_css_class("bsm-card");
        let setup_title = Label::new(Some(t(
            "macOS Tahoe Kurulumu & Kaynak Ayarları",
            "macOS Tahoe Setup & Resource Settings",
        )));
        setup_title.set_halign(Align::Start);
        setup_card.append(&setup_title);

        let setup_progress = ProgressBar::new();
        setup_progress.set_show_text(true);
        setup_card.append(&setup_progress);

        let res_row = GtkBox::new(Orientation::Horizontal, 10);
        let cpu_lbl = Label::new(Some("vCPU:"));
        let cpu_entry = Entry::new();
        cpu_entry.set_width_chars(5);
        let mem_lbl = Label::new(Some("RAM (MiB):"));
        let mem_entry = Entry::new();
        mem_entry.set_width_chars(7);
        let res_lbl = Label::new(Some(t("Ekran:", "Display:")));
        let res_dd = DropDown::new(
            Some(StringList::new(&["1920x1080", "2560x1440", "1600x900", "1280x720"])),
            None::<gtk4::Expression>,
        );
        let gfx_lbl = Label::new(Some("GPU:"));
        let gfx_dd = DropDown::new(
            Some(StringList::new(&["reims-vgpu (Vulkan)", "vmware-svga (Uyumlu)"])),
            None::<gtk4::Expression>,
        );
        let btn_save_cfg = Button::with_label(t("Ayarları Kaydet", "Save Settings"));
        res_row.append(&cpu_lbl);
        res_row.append(&cpu_entry);
        res_row.append(&mem_lbl);
        res_row.append(&mem_entry);
        res_row.append(&res_lbl);
        res_row.append(&res_dd);
        res_row.append(&gfx_lbl);
        res_row.append(&gfx_dd);
        res_row.append(&btn_save_cfg);
        setup_card.append(&res_row);

        let setup_btns = GtkBox::new(Orientation::Horizontal, 8);
        let btn_pick_img = Button::with_label(t(
            "Yerel .img Seç (İsteğe Bağlı)",
            "Choose Local .img (Optional)",
        ));
        let btn_pick_dir = Button::with_label(t(
            "Depolama Klasörü Seç",
            "Choose Storage Directory",
        ));
        let btn_start_setup = Button::with_label(t("macOS Kurulumunu Başlat", "Start macOS Setup"));
        btn_start_setup.add_css_class("bsm-primary");
        setup_btns.append(&btn_pick_img);
        setup_btns.append(&btn_pick_dir);
        setup_btns.append(&btn_start_setup);
        setup_card.append(&setup_btns);

        let perf_btns = GtkBox::new(Orientation::Horizontal, 8);
        let btn_eject = Button::with_label(t(
            "Kurulum İmajını Çıkar (Eject)",
            "Eject Installer Image",
        ));
        let btn_optimize = Button::with_label(t(
            "Maksimum Performans",
            "Max Performance Preset",
        ));
        btn_optimize.add_css_class("bsm-primary");
        perf_btns.append(&btn_eject);
        perf_btns.append(&btn_optimize);
        setup_card.append(&perf_btns);

        // Password row
        let pw_row = GtkBox::new(Orientation::Horizontal, 8);
        let pw_entry = Entry::new();
        pw_entry.set_visibility(false);
        pw_entry.set_placeholder_text(Some(t(
            "macOS yönetici parolası...",
            "macOS runtime password...",
        )));
        pw_entry.set_hexpand(true);
        let btn_pw_show = Button::with_label(t("Parolayı Göster", "Show Password"));
        let btn_pw_save = Button::with_label(t("Parolayı Güncelle", "Update Password"));
        pw_row.append(&pw_entry);
        pw_row.append(&btn_pw_show);
        pw_row.append(&btn_pw_save);
        setup_card.append(&pw_row);

        overview_page.append(&setup_card);
        let ov_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .child(&overview_page)
            .build();
        stack.add_named(&ov_scroll, Some("overview"));

        // ======================== APPS PAGE ========================
        let apps_page = GtkBox::new(Orientation::Vertical, 10);
        apps_page.set_margin_start(18);
        apps_page.set_margin_end(18);
        apps_page.set_margin_top(8);
        apps_page.set_margin_bottom(14);

        let apps_bar = GtkBox::new(Orientation::Horizontal, 8);
        let btn_install_pkg = Button::with_label(t(
            ".dmg / .pkg / .zip Kur",
            "Install .dmg / .pkg / .zip",
        ));
        btn_install_pkg.add_css_class("bsm-primary");
        let btn_sync_desktop = Button::with_label(t(
            ".desktop Kısayollarını Eşitle",
            "Sync .desktop Shortcuts",
        ));
        let btn_refresh_apps = Button::with_label(t("Listeyi Yenile", "Refresh List"));
        apps_bar.append(&btn_install_pkg);
        apps_bar.append(&btn_sync_desktop);
        apps_bar.append(&btn_refresh_apps);
        apps_page.append(&apps_bar);

        let apps_list = GtkBox::new(Orientation::Vertical, 6);
        let apps_scroll = ScrolledWindow::builder()
            .vexpand(true)
            .hscrollbar_policy(PolicyType::Never)
            .child(&apps_list)
            .build();
        apps_page.append(&apps_scroll);
        stack.add_named(&apps_page, Some("apps"));

        // ======================== SHARING & STORAGE PAGE ========================
        let storage_page = GtkBox::new(Orientation::Vertical, 12);
        storage_page.set_margin_start(18);
        storage_page.set_margin_end(18);
        storage_page.set_margin_top(8);
        storage_page.set_margin_bottom(14);

        let share_card = GtkBox::new(Orientation::Vertical, 8);
        share_card.add_css_class("bsm-card");
        let share_top = GtkBox::new(Orientation::Horizontal, 10);
        let share_lbl = Label::new(Some(t(
            "WebDAV Dosya Paylaşımı (127.0.0.1 -> misafir http://10.0.2.2)",
            "WebDAV File Sharing (127.0.0.1 -> guest http://10.0.2.2)",
        )));
        share_lbl.set_hexpand(true);
        share_lbl.set_halign(Align::Start);
        let webdav_switch = Switch::new();
        share_top.append(&share_lbl);
        share_top.append(&webdav_switch);
        share_card.append(&share_top);

        let folders_box = GtkBox::new(Orientation::Vertical, 4);
        share_card.append(&folders_box);
        storage_page.append(&share_card);

        let snap_card = GtkBox::new(Orientation::Vertical, 8);
        snap_card.add_css_class("bsm-card");
        let snap_title = Label::new(Some(t(
            "Btrfs Anlık Görüntü (CoW Snapshot)",
            "Btrfs Snapshot (CoW Reflink)",
        )));
        snap_title.set_halign(Align::Start);
        let snap_row = GtkBox::new(Orientation::Horizontal, 8);
        let snap_entry = Entry::new();
        snap_entry.set_placeholder_text(Some(t(
            "Etiket (ör. xcode-oncesi)",
            "Label (e.g. before-xcode)",
        )));
        snap_entry.set_hexpand(true);
        let btn_snapshot = Button::with_label(t("Anlık Görüntü Al", "Create Snapshot"));
        btn_snapshot.add_css_class("bsm-primary");
        snap_row.append(&snap_entry);
        snap_row.append(&btn_snapshot);
        snap_card.append(&snap_title);
        snap_card.append(&snap_row);
        storage_page.append(&snap_card);

        stack.add_named(&storage_page, Some("storage"));

        // ======================== DOCTOR PAGE ========================
        let doc_page = GtkBox::new(Orientation::Vertical, 10);
        doc_page.set_margin_start(18);
        doc_page.set_margin_end(18);
        doc_page.set_margin_top(8);
        doc_page.set_margin_bottom(14);
        let btn_doc_refresh = Button::with_label(t("Taramayı Yenile", "Re-run Doctor"));
        btn_doc_refresh.set_halign(Align::Start);
        doc_page.append(&btn_doc_refresh);
        let doc_list = GtkBox::new(Orientation::Vertical, 6);
        let doc_scroll = ScrolledWindow::builder()
            .vexpand(true)
            .hscrollbar_policy(PolicyType::Never)
            .child(&doc_list)
            .build();
        doc_page.append(&doc_scroll);
        stack.add_named(&doc_page, Some("doctor"));

        root.append(&stack);
        win.set_child(Some(&root));

        // ======================== REFRESH HELPERS ========================
        let refresh_overview: Rc<dyn Fn(bool)> = {
            let rt_pill = rt_pill.clone();
            let rt_meta = rt_meta.clone();
            let tc_info = tc_info.clone();
            let setup_progress = setup_progress.clone();
            let cpu_entry = cpu_entry.clone();
            let mem_entry = mem_entry.clone();
            let res_dd = res_dd.clone();
            let gfx_dd = gfx_dd.clone();
            let webdav_switch = webdav_switch.clone();
            let suppress_wd = suppress_webdav_signal.clone();
            let folders_box = folders_box.clone();
            let status_label = status_label.clone();
            Rc::new(move |announce: bool| {
                let rp = rt_pill.clone();
                let rm = rt_meta.clone();
                let ti = tc_info.clone();
                let sp = setup_progress.clone();
                let ce = cpu_entry.clone();
                let me = mem_entry.clone();
                let rd = res_dd.clone();
                let gd = gfx_dd.clone();
                let ws = webdav_switch.clone();
                let sup_wd = suppress_wd.clone();
                let fb = folders_box.clone();
                let sl = status_label.clone();
                spawn_bg(
                    || {
                        let paths = BsmPaths::from_env().ok()?;
                        let cfg = BsmConfig::load(&paths);
                        let host = RuntimeHost::new(paths.clone(), &cfg.vm_name);
                        let rt = host.status(&cfg);
                        let tc = inspect_toolchain(&paths);
                        let prov = ProvSnapshot::load(&paths);
                        Some((cfg, rt, tc, prov))
                    },
                    move |data| {
                        let Some((cfg, rt, tc, prov)) = data else {
                            sl.set_text("HOME/XDG ortamı çözümlenemedi.");
                            return;
                        };
                        rp.remove_css_class("pill-ok");
                        rp.remove_css_class("pill-warn");
                        rp.remove_css_class("pill-fail");
                        let (txt, cls) = match rt.state {
                            RuntimeState::Ready => ("ÇALIŞIYOR", "pill-ok"),
                            RuntimeState::Starting => ("BAŞLATILIYOR", "pill-warn"),
                            RuntimeState::Paused => ("DURAKLATILDI", "pill-warn"),
                            RuntimeState::Stopping => ("DURDURULUYOR", "pill-warn"),
                            RuntimeState::Stopped => ("KAPALI", "pill-warn"),
                            RuntimeState::NotInstalled => ("KURULMADI", "pill-fail"),
                        };
                        rp.set_text(txt);
                        rp.add_css_class(cls);
                        rm.set_text(&format!(
                            "VM: {} · GPU: {} · Ekran: {} · {} vCPU · {} MiB RAM · SSH: {} · VNC: {} · RSS: {} MiB",
                            rt.vm_name,
                            rt.graphics_mode,
                            rt.display_resolution,
                            rt.cpus,
                            rt.memory_mib,
                            rt.ssh_port,
                            rt.vnc_port,
                            rt.rss_mib
                        ));
                        ti.set_text(&if tc.complete {
                            format!("Kurulu: {}", tc.source)
                        } else {
                            format!(
                                "Kurulu değil (hedef sürüm: {}). Hazır paket SHA-256 doğrulamasıyla kurulur.",
                                tc.release_tag
                            )
                        });
                        sp.set_fraction((prov.percent / 100.0).clamp(0.0, 1.0));
                        sp.set_text(Some(&format!("{:.0}% — {}", prov.percent, prov.title)));
                        ce.set_text(&cfg.cpus.to_string());
                        me.set_text(&cfg.memory_mib.to_string());
                        let res_idx = match cfg.display_resolution.as_str() {
                            "2560x1440" => 1,
                            "1600x900" => 2,
                            "1280x720" => 3,
                            _ => 0,
                        };
                        rd.set_selected(res_idx);
                        gd.set_selected(match cfg.graphics_mode {
                            GraphicsMode::ReimsVgpu => 0,
                            GraphicsMode::VmwareSvga => 1,
                        });
                        sup_wd.set(true);
                        ws.set_active(cfg.webdav_enabled);
                        sup_wd.set(false);
                        clear_box(&fb);
                        for f in &cfg.shared_folders {
                            let row = Label::new(Some(&format!(
                                "/{} -> {}",
                                f.alias,
                                f.host_path.display()
                            )));
                            row.add_css_class("bsm-subtitle");
                            row.set_halign(Align::Start);
                            fb.append(&row);
                        }
                        if announce {
                            sl.set_text(t("Durum güncellendi.", "Status refreshed."));
                        }
                    },
                );
            })
        };

        let populate_apps: Rc<dyn Fn(bool)> = {
            let apps_list = apps_list.clone();
            let status_label = status_label.clone();
            Rc::new(move |announce: bool| {
                let list_ui = apps_list.clone();
                let sl = status_label.clone();
                spawn_bg(
                    || {
                        let paths = BsmPaths::from_env().ok()?;
                        Some(AppRegistry::load(&paths).merged_catalog())
                    },
                    move |maybe_apps| {
                        clear_box(&list_ui);
                        let Some(apps) = maybe_apps else { return };
                        let count = apps.len();
                        for app in apps {
                            let row = GtkBox::new(Orientation::Horizontal, 10);
                            row.add_css_class("bsm-row");
                            let info = GtkBox::new(Orientation::Vertical, 2);
                            info.set_hexpand(true);
                            let name = Label::new(Some(&app.name));
                            name.set_halign(Align::Start);
                            let bid = Label::new(Some(&app.bundle_id));
                            bid.add_css_class("bsm-subtitle");
                            bid.set_halign(Align::Start);
                            info.append(&name);
                            info.append(&bid);
                            let btn_launch = Button::with_label(t("Başlat", "Launch"));
                            btn_launch.add_css_class("bsm-primary");
                            let target = app.bundle_id.clone();
                            let sl_c = sl.clone();
                            btn_launch.connect_clicked(move |_| {
                                let t_bg = target.clone();
                                let sl_r = sl_c.clone();
                                sl_c.set_text(&format!("Başlatılıyor: {t_bg}..."));
                                spawn_bg(
                                    move || {
                                        let paths = BsmPaths::from_env()?;
                                        daemon_call(&paths, "launch_app", json!({ "app": t_bg }))
                                    },
                                    move |res| match res {
                                        Ok(resp) if resp.ok => {
                                            sl_r.set_text("Uygulama başlatma isteği gönderildi.");
                                        }
                                        Ok(resp) => sl_r.set_text(&format!(
                                            "Başlatılamadı: {}",
                                            resp.error.unwrap_or_default()
                                        )),
                                        Err(e) => sl_r.set_text(&format!(
                                            "bsmd erişilemedi ({e:#}). Önce macOS kurulumunu ve bsmd servisini başlatın."
                                        )),
                                    },
                                );
                            });
                            row.append(&info);
                            row.append(&btn_launch);
                            list_ui.append(&row);
                        }
                        if announce {
                            sl.set_text(&format!("{count} macOS uygulaması listelendi."));
                        }
                    },
                );
            })
        };

        let populate_doctor: Rc<dyn Fn()> = {
            let doc_list = doc_list.clone();
            let status_label = status_label.clone();
            Rc::new(move || {
                let list_ui = doc_list.clone();
                let sl = status_label.clone();
                sl.set_text(t("Sistem taranıyor...", "Running host doctor..."));
                spawn_bg(
                    || {
                        let paths = BsmPaths::from_env().ok()?;
                        Some(run_host_doctor(&paths))
                    },
                    move |maybe| {
                        clear_box(&list_ui);
                        let Some(report) = maybe else { return };
                        for chk in report.checks {
                            let row = GtkBox::new(Orientation::Horizontal, 10);
                            row.add_css_class("bsm-row");
                            let badge = Label::new(Some(match chk.status {
                                CheckStatus::Pass => "PASS",
                                CheckStatus::Warn => "WARN",
                                CheckStatus::Fail => "FAIL",
                            }));
                            badge.add_css_class("bsm-pill");
                            badge.add_css_class(match chk.status {
                                CheckStatus::Pass => "pill-ok",
                                CheckStatus::Warn => "pill-warn",
                                CheckStatus::Fail => "pill-fail",
                            });
                            let col = GtkBox::new(Orientation::Vertical, 2);
                            col.set_hexpand(true);
                            let lbl = Label::new(Some(&chk.label));
                            lbl.set_halign(Align::Start);
                            let det = Label::new(Some(&chk.detail));
                            det.add_css_class("bsm-subtitle");
                            det.set_halign(Align::Start);
                            det.set_wrap(true);
                            col.append(&lbl);
                            col.append(&det);
                            row.append(&badge);
                            row.append(&col);
                            list_ui.append(&row);
                        }
                        sl.set_text(&format!(
                            "Doktor tamamlandı — Genel: {:?} | SELinux: {}",
                            report.overall_status, report.selinux_mode
                        ));
                    },
                );
            })
        };

        // ======================== ACTION WIRING ========================
        {
            let sl = status_label.clone();
            btn_fullscreen_mode.connect_clicked(move |_| {
                let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("solar-shell"));
                match Command::new(exe).arg("bsm-fullscreen").spawn() {
                    Ok(_) => sl.set_text(t(
                        "Tam macOS Modu başlatılıyor (arka plan kabukları askıya alınır, VM kapanınca geri yüklenir)...",
                        "Launching Full macOS Mode (suspending desktop shells; restored when VM exits)...",
                    )),
                    Err(e) => sl.set_text(&format!("Tam macOS Modu açılamadı: {e}")),
                }
            });
        }
        {
            let sl = status_label.clone();
            let ro = refresh_overview.clone();
            btn_eject.connect_clicked(move |_| {
                let sl_r = sl.clone();
                let ro_r = ro.clone();
                spawn_bg(
                    || {
                        let paths = BsmPaths::from_env()?;
                        let cfg = BsmConfig::load(&paths);
                        RuntimeHost::new(paths, &cfg.vm_name).eject_installer()
                    },
                    move |res| {
                        sl_r.set_text(&match res {
                            Ok(msg) if !msg.is_empty() => format!("Kurulum imajı çıkarıldı: {msg}"),
                            Ok(_) => "Kurulum imajı çıkarıldı (sonraki açılışta geçerli).".to_string(),
                            Err(e) => format!("Eject hatası: {e:#}"),
                        });
                        ro_r(false);
                    },
                );
            });
        }
        {
            let sl = status_label.clone();
            let ro = refresh_overview.clone();
            btn_optimize.connect_clicked(move |_| {
                sl.set_text(t(
                    "Maksimum performans profili uygulanıyor...",
                    "Applying max performance preset...",
                ));
                let sl_r = sl.clone();
                let ro_r = ro.clone();
                spawn_bg(
                    || {
                        let paths = BsmPaths::from_env()?;
                        let mut cfg = BsmConfig::load(&paths);
                        let host_ram_mib = std::fs::read_to_string("/proc/meminfo")
                            .map(|s| blaze_bsm::host_probe::parse_meminfo_total_mib(&s))
                            .unwrap_or(16_384);
                        RuntimeHost::new(paths, &cfg.vm_name)
                            .apply_max_performance_preset(&mut cfg, host_ram_mib)
                    },
                    move |res| {
                        sl_r.set_text(&match res {
                            Ok(items) => format!(
                                "Maksimum performans uygulandı (sonraki açılışta geçerli): {}",
                                items.join(", ")
                            ),
                            Err(e) => format!("Optimizasyon hatası: {e:#}"),
                        });
                        ro_r(false);
                    },
                );
            });
        }
        {
            let ro = refresh_overview.clone();
            btn_refresh.connect_clicked(move |_| ro(true));
        }
        {
            let sl = status_label.clone();
            let ro = refresh_overview.clone();
            btn_start.connect_clicked(move |_| {
                sl.set_text(t("macOS çalışma zamanı başlatılıyor...", "Starting macOS runtime..."));
                let sl_r = sl.clone();
                let ro_r = ro.clone();
                spawn_bg(
                    || {
                        let paths = BsmPaths::from_env()?;
                        let mut cfg = BsmConfig::load(&paths);
                        RuntimeHost::new(paths, &cfg.vm_name).ensure_running(&mut cfg)
                    },
                    move |res| {
                        match res {
                            Ok(st) => sl_r.set_text(&format!("Durum: {:?}", st.state)),
                            Err(e) => sl_r.set_text(&format!("Başlatma hatası: {e:#}")),
                        }
                        ro_r(false);
                    },
                );
            });
        }
        {
            let sl = status_label.clone();
            let ro = refresh_overview.clone();
            btn_pause.connect_clicked(move |_| {
                let sl_r = sl.clone();
                let ro_r = ro.clone();
                spawn_bg(
                    || {
                        let paths = BsmPaths::from_env()?;
                        let cfg = BsmConfig::load(&paths);
                        RuntimeHost::new(paths, &cfg.vm_name).pause()
                    },
                    move |res| {
                        sl_r.set_text(&match res {
                            Ok(()) => "Runtime duraklatıldı.".to_string(),
                            Err(e) => format!("Duraklatma hatası: {e:#}"),
                        });
                        ro_r(false);
                    },
                );
            });
        }
        {
            let sl = status_label.clone();
            let ro = refresh_overview.clone();
            btn_resume.connect_clicked(move |_| {
                let sl_r = sl.clone();
                let ro_r = ro.clone();
                spawn_bg(
                    || {
                        let paths = BsmPaths::from_env()?;
                        let cfg = BsmConfig::load(&paths);
                        RuntimeHost::new(paths, &cfg.vm_name).resume()
                    },
                    move |res| {
                        sl_r.set_text(&match res {
                            Ok(()) => "Runtime devam ettirildi.".to_string(),
                            Err(e) => format!("Devam hatası: {e:#}"),
                        });
                        ro_r(false);
                    },
                );
            });
        }
        {
            let sl = status_label.clone();
            let ro = refresh_overview.clone();
            btn_stop.connect_clicked(move |_| {
                let sl_r = sl.clone();
                let ro_r = ro.clone();
                spawn_bg(
                    || {
                        let paths = BsmPaths::from_env()?;
                        let cfg = BsmConfig::load(&paths);
                        RuntimeHost::new(paths, &cfg.vm_name).stop(false)
                    },
                    move |res| {
                        sl_r.set_text(&match res {
                            Ok(()) => "Durdurma sinyali gönderildi.".to_string(),
                            Err(e) => format!("Durdurma hatası: {e:#}"),
                        });
                        ro_r(false);
                    },
                );
            });
        }
        {
            let sl = status_label.clone();
            let ro = refresh_overview.clone();
            btn_tc_install.connect_clicked(move |_| {
                sl.set_text(t(
                    "reims-vgpu Linux x86_64 paketi indiriliyor ve SHA-256 doğrulanıyor...",
                    "Downloading pinned reims-vgpu Linux x86_64 archive and verifying SHA-256...",
                ));
                let sl_r = sl.clone();
                let ro_r = ro.clone();
                spawn_bg(
                    || {
                        let paths = BsmPaths::from_env()?;
                        install_prebuilt_toolchain(&paths, |_| {})
                    },
                    move |res| {
                        sl_r.set_text(&match res {
                            Ok(tc) => format!("Araç zinciri kuruldu: {}", tc.source),
                            Err(e) => format!("Toolchain kurulum hatası: {e:#}"),
                        });
                        ro_r(false);
                    },
                );
            });
        }
        {
            let sl = status_label.clone();
            btn_tc_patch.connect_clicked(move |_| {
                let sl_r = sl.clone();
                spawn_bg(
                    || {
                        let paths = BsmPaths::from_env()?;
                        stage_patched_source_build(&paths)
                    },
                    move |res| {
                        sl_r.set_text(&match res {
                            Ok(p) => format!("Betik hazır: bash {}", p.display()),
                            Err(e) => format!("Hata: {e:#}"),
                        });
                    },
                );
            });
        }
        {
            let sl = status_label.clone();
            let ce = cpu_entry.clone();
            let me = mem_entry.clone();
            let rd = res_dd.clone();
            let gd = gfx_dd.clone();
            let ws = webdav_switch.clone();
            let ro = refresh_overview.clone();
            btn_save_cfg.connect_clicked(move |_| {
                let cpus: u32 = match ce.text().trim().parse::<u32>() {
                    Ok(v) if (1..=64).contains(&v) => v,
                    _ => {
                        sl.set_text(t(
                            "Geçersiz vCPU değeri: 1 ile 64 arasında bir tam sayı girin.",
                            "Invalid vCPU value: enter an integer between 1 and 64.",
                        ));
                        return;
                    }
                };
                let mem: u64 = match me.text().trim().parse::<u64>() {
                    Ok(v) if (2048..=1_048_576).contains(&v) => v,
                    _ => {
                        sl.set_text(t(
                            "Geçersiz RAM değeri: en az 2048 MiB (en fazla 1048576 MiB) girin.",
                            "Invalid RAM value: enter between 2048 and 1048576 MiB.",
                        ));
                        return;
                    }
                };
                let res_str = match rd.selected() {
                    1 => "2560x1440",
                    2 => "1600x900",
                    3 => "1280x720",
                    _ => "1920x1080",
                }
                .to_string();
                let mode = if gd.selected() == 1 {
                    GraphicsMode::VmwareSvga
                } else {
                    GraphicsMode::ReimsVgpu
                };
                let wd = ws.is_active();
                let sl_r = sl.clone();
                let ro_r = ro.clone();
                spawn_bg(
                    move || {
                        let paths = BsmPaths::from_env()?;
                        let mut cfg = BsmConfig::load(&paths);
                        cfg.cpus = cpus;
                        cfg.memory_mib = mem;
                        cfg.display_resolution = res_str;
                        cfg.webdav_enabled = wd;
                        RuntimeHost::new(paths.clone(), &cfg.vm_name).set_graphics(&mut cfg, mode)?;
                        cfg.save(&paths)
                    },
                    move |res| {
                        sl_r.set_text(&match res {
                            Ok(()) => "Ayarlar kaydedildi.".to_string(),
                            Err(e) => format!("Ayar hatası: {e:#}"),
                        });
                        ro_r(false);
                    },
                );
            });
        }
        {
            let win_c = win.clone();
            let sel = selected_installer.clone();
            let sl = status_label.clone();
            btn_pick_img.connect_clicked(move |_| {
                let dlg = FileDialog::builder()
                    .title(t("macOS Installer İmajı Seç", "Select macOS Installer Image"))
                    .build();
                let sel_c = sel.clone();
                let sl_c = sl.clone();
                dlg.open(Some(&win_c), gtk4::gio::Cancellable::NONE, move |res| {
                    if let Ok(file) = res {
                        if let Some(p) = file.path() {
                            sl_c.set_text(&format!("Seçili imaj: {}", p.display()));
                            *sel_c.borrow_mut() = Some(p);
                        }
                    }
                });
            });
        }
        {
            let win_c = win.clone();
            let sel = selected_storage.clone();
            let sl = status_label.clone();
            btn_pick_dir.connect_clicked(move |_| {
                let dlg = FileDialog::builder()
                    .title(t("macOS Depolama Klasörü Seç", "Select Storage Directory"))
                    .build();
                let sel_c = sel.clone();
                let sl_c = sl.clone();
                dlg.select_folder(Some(&win_c), gtk4::gio::Cancellable::NONE, move |res| {
                    if let Ok(file) = res {
                        if let Some(p) = file.path() {
                            sl_c.set_text(&format!("Seçili depolama: {}", p.display()));
                            *sel_c.borrow_mut() = Some(p);
                        }
                    }
                });
            });
        }
        {
            let sel_img = selected_installer.clone();
            let sel_dir = selected_storage.clone();
            let sl = status_label.clone();
            let ro = refresh_overview.clone();
            btn_start_setup.connect_clicked(move |_| {
                let opts = SetupOptions {
                    macos_version: Some("tahoe".to_string()),
                    offline_installer_img: sel_img.borrow().clone(),
                    storage_dir: sel_dir.borrow().clone(),
                };
                sl.set_text(t("macOS Tahoe kurulumu başlatılıyor...", "Starting macOS Tahoe setup..."));
                let sl_r = sl.clone();
                let ro_r = ro.clone();
                spawn_bg(
                    move || {
                        let paths = BsmPaths::from_env()?;
                        let mut cfg = BsmConfig::load(&paths);
                        start_setup(&paths, &mut cfg, &opts)
                    },
                    move |res| {
                        sl_r.set_text(&match res {
                            Ok(s) => format!("Kurulum: {} ({:.0}%)", s.title, s.percent),
                            Err(e) => format!("Kurulum hatası: {e:#}"),
                        });
                        ro_r(false);
                    },
                );
            });
        }
        {
            let pe = pw_entry.clone();
            let btn = btn_pw_show.clone();
            let sl = status_label.clone();
            let pw_shown = Rc::new(std::cell::Cell::new(false));
            btn_pw_show.connect_clicked(move |_| {
                if pw_shown.get() {
                    pw_shown.set(false);
                    pe.set_visibility(false);
                    btn.set_label(t("Parolayı Göster", "Show Password"));
                    sl.set_text(t("Parola gizlendi.", "Password hidden."));
                    return;
                }
                if !pe.text().is_empty() {
                    pw_shown.set(true);
                    pe.set_visibility(true);
                    btn.set_label(t("Parolayı Gizle", "Hide Password"));
                    sl.set_text(t("Parola gösterildi.", "Password shown."));
                    return;
                }
                let pe_r = pe.clone();
                let btn_r = btn.clone();
                let sl_r = sl.clone();
                let pw_shown_r = pw_shown.clone();
                spawn_bg(
                    || {
                        let paths = BsmPaths::from_env()?;
                        ensure_runtime_password(&paths)
                    },
                    move |res| match res {
                        Ok(pw) => {
                            pw_shown_r.set(true);
                            pe_r.set_text(&pw);
                            pe_r.set_visibility(true);
                            btn_r.set_label(t("Parolayı Gizle", "Hide Password"));
                            sl_r.set_text(t(
                                "Parola gösterildi (yalnızca bu kullanıcıya ait 0600 dosya).",
                                "Password shown (0600 user-only file).",
                            ));
                        }
                        Err(e) => sl_r.set_text(&format!("Parola hatası: {e:#}")),
                    },
                );
            });
        }
        {
            let pe = pw_entry.clone();
            let sl = status_label.clone();
            btn_pw_save.connect_clicked(move |_| {
                let pw = pe.text().to_string();
                let sl_r = sl.clone();
                spawn_bg(
                    move || {
                        let paths = BsmPaths::from_env()?;
                        save_runtime_password(&paths, &pw)
                    },
                    move |res| {
                        sl_r.set_text(&match res {
                            Ok(()) => "Parola güncellendi.".to_string(),
                            Err(e) => format!("Parola hatası: {e:#}"),
                        });
                    },
                );
            });
        }
        {
            let win_c = win.clone();
            let sl = status_label.clone();
            let pa = populate_apps.clone();
            btn_install_pkg.connect_clicked(move |_| {
                let dlg = FileDialog::builder()
                    .title(t("macOS Uygulaması / Paketi Seç", "Select macOS App/Installer"))
                    .build();
                let sl_c = sl.clone();
                let pa_c = pa.clone();
                dlg.open(Some(&win_c), gtk4::gio::Cancellable::NONE, move |res| {
                    let Ok(file) = res else { return };
                    let Some(path) = file.path() else { return };
                    sl_c.set_text(&format!("Kuruluyor: {}...", path.display()));
                    let sl_r = sl_c.clone();
                    let pa_r = pa_c.clone();
                    spawn_bg(
                        move || {
                            let paths = BsmPaths::from_env()?;
                            let cfg = BsmConfig::load(&paths);
                            install_package_file(&paths, cfg.ssh_port, &path)
                        },
                        move |res| {
                            sl_r.set_text(&match res {
                                Ok(_) => {
                                    pa_r(false);
                                    "macOS paketi kuruldu.".to_string()
                                }
                                Err(e) => format!("Kurulum hatası: {e:#}"),
                            });
                        },
                    );
                });
            });
        }
        {
            let sl = status_label.clone();
            btn_sync_desktop.connect_clicked(move |_| {
                let sl_r = sl.clone();
                spawn_bg(
                    || {
                        let paths = BsmPaths::from_env()?;
                        let apps = AppRegistry::load(&paths).merged_catalog();
                        sync_desktop_entries(
                            &paths.user_applications_dir(),
                            &paths.icons_dir,
                            "/usr/bin/bsmlaunch",
                            &apps,
                        )
                    },
                    move |res| {
                        sl_r.set_text(&match res {
                            Ok((w, p)) => format!("{w} .desktop kısayolu yazıldı, {p} eski kayıt temizlendi."),
                            Err(e) => format!("Eşitleme hatası: {e:#}"),
                        });
                    },
                );
            });
        }
        {
            let pa = populate_apps.clone();
            btn_refresh_apps.connect_clicked(move |_| pa(true));
        }
        {
            let se = snap_entry.clone();
            let sl = status_label.clone();
            btn_snapshot.connect_clicked(move |_| {
                let label = if se.text().trim().is_empty() {
                    "manual".to_string()
                } else {
                    se.text().trim().to_string()
                };
                let sl_r = sl.clone();
                spawn_bg(
                    move || {
                        let paths = BsmPaths::from_env()?;
                        let cfg = BsmConfig::load(&paths);
                        RuntimeHost::new(paths, &cfg.vm_name).create_btrfs_snapshot(&label)
                    },
                    move |res| {
                        sl_r.set_text(&match res {
                            Ok(p) => format!("Snapshot oluşturuldu: {}", p.display()),
                            Err(e) => format!("Snapshot hatası: {e:#}"),
                        });
                    },
                );
            });
        }
        {
            let pd = populate_doctor.clone();
            btn_doc_refresh.connect_clicked(move |_| pd());
        }
        {
            let sl = status_label.clone();
            let sup_wd = suppress_webdav_signal.clone();
            webdav_switch.connect_state_set(move |_, active| {
                if sup_wd.get() {
                    return glib::Propagation::Proceed;
                }
                let sl_r = sl.clone();
                spawn_bg(
                    move || {
                        let paths = BsmPaths::from_env()?;
                        let mut cfg = BsmConfig::load(&paths);
                        cfg.webdav_enabled = active;
                        cfg.save(&paths)
                    },
                    move |res| {
                        sl_r.set_text(&match res {
                            Ok(()) if active => "WebDAV dosya paylaşımı etkinleştirildi (bsmd yeniden başlatıldığında aktif).".to_string(),
                            Ok(()) => "WebDAV dosya paylaşımı kapatıldı.".to_string(),
                            Err(e) => format!("WebDAV ayar hatası: {e:#}"),
                        });
                    },
                );
                glib::Propagation::Proceed
            });
        }
        let set_active_nav: Rc<dyn Fn(&str)> = {
            let n_ov = nav_overview.clone();
            let n_ap = nav_apps.clone();
            let n_st = nav_storage.clone();
            let n_dc = nav_doctor.clone();
            Rc::new(move |page: &str| {
                for (btn, name) in [
                    (&n_ov, "overview"),
                    (&n_ap, "apps"),
                    (&n_st, "storage"),
                    (&n_dc, "doctor"),
                ] {
                    if name == page {
                        btn.add_css_class("bsm-nav-active");
                    } else {
                        btn.remove_css_class("bsm-nav-active");
                    }
                }
            })
        };
        {
            let st = stack.clone();
            let ro = refresh_overview.clone();
            let san = set_active_nav.clone();
            nav_overview.connect_clicked(move |_| {
                san("overview");
                ro(true);
                st.set_visible_child_name("overview");
            });
        }
        {
            let st = stack.clone();
            let pa = populate_apps.clone();
            let san = set_active_nav.clone();
            nav_apps.connect_clicked(move |_| {
                san("apps");
                pa(true);
                st.set_visible_child_name("apps");
            });
        }
        {
            let st = stack.clone();
            let san = set_active_nav.clone();
            nav_storage.connect_clicked(move |_| {
                san("storage");
                st.set_visible_child_name("storage");
            });
        }
        {
            let st = stack.clone();
            let pd = populate_doctor.clone();
            let san = set_active_nav.clone();
            nav_doctor.connect_clicked(move |_| {
                san("doctor");
                pd();
                st.set_visible_child_name("doctor");
            });
        }
        {
            let sl = status_label.clone();
            nav_aur.connect_clicked(move |_| {
                let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("solar-shell"));
                if let Err(e) = Command::new(exe).arg("portadora").spawn() {
                    sl.set_text(&format!("Portadora AUR açılamadı: {e}"));
                }
            });
        }

        // Initial load
        refresh_overview(true);
        populate_apps(false);
        let init_page = valid_page.as_deref().unwrap_or("overview");
        set_active_nav(init_page);
        if let Some(ref page) = valid_page {
            if page == "doctor" {
                populate_doctor();
            }
            stack.set_visible_child_name(page);
        }
        win.present();
    });

    app.run_with_args::<&str>(&[]);
}
