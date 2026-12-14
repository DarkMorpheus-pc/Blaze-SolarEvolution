#![allow(deprecated)]
// ==============================================================================
// BlazeOS Native Rust + GTK4 System Installer (`blaze-installer`)
// - 2-Column Living Flow Wizard directly backed by Fedora 45 Anaconda D-Bus
// - Eliminates ~550 MiB Firefox + Cockpit WebUI overhead while preserving 100%
//   Blivet storage, LUKS2, Btrfs layout_version=2, Dual-Boot, and BERE Vault parity
// ==============================================================================

use gtk4::prelude::*;
use gtk4::{
    Box as GtkBox, Button, CheckButton, ComboBoxText, Entry, Image, Label, Orientation,
    PasswordEntry, ProgressBar, ScrolledWindow, Stack, StackTransitionType, TextView, Window,
};
use gtk4::{gdk, glib};
use solar_common::{resolve_theme_tokens, t, ui_lang, BlazeAppearanceConfig};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

use crate::anaconda_dbus::{
    probe_sysfs_disks, validate_hostname, validate_install_config, validate_username,
    vc_keymap_for_layout, AnacondaClient, AnacondaDiskInfo, AnacondaProbeSnapshot, DiskClearMode,
    InstallConfig, InstallProgressEvent, StoragePlanReport, StorageScheme, ANACONDA_BACKEND_READY_FLAG,
    ANACONDA_BUS_ADDR_FILE,
};
use crate::living_flow::{
    apply_living_flow_theme_dynamic, build_living_flow_topbar, FluidCloud, FluidCloudTone,
};

#[derive(Clone, Debug, Default)]
pub struct InstallerLaunchOpts {
    pub liveinst_mode: bool,
    pub bus_address_override: Option<PathBuf>,
    pub show_help: bool,
}

/// Parses `--liveinst`, `--bus-address <path>`, and `--help` flags from argv.
pub fn parse_installer_args(args: &[String]) -> InstallerLaunchOpts {
    let mut opts = InstallerLaunchOpts {
        liveinst_mode: std::env::var("BLAZE_LIVEINST_MODE")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false),
        bus_address_override: None,
        show_help: false,
    };
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--liveinst" => opts.liveinst_mode = true,
            "--help" | "-h" => opts.show_help = true,
            "--bus-address" => {
                if let Some(p) = args.get(i + 1) {
                    opts.bus_address_override = Some(PathBuf::from(p));
                    i += 1;
                }
            }
            arg if arg.starts_with("--bus-address=") => {
                if let Some((_, p)) = arg.split_once('=') {
                    opts.bus_address_override = Some(PathBuf::from(p));
                }
            }
            _ => {}
        }
        i += 1;
    }
    opts
}

fn generate_installer_extra_css(cfg: &BlazeAppearanceConfig) -> String {
    let tk = resolve_theme_tokens(cfg);
    let card_border = if tk.is_light && !tk.is_glass {
        "transparent".to_string()
    } else {
        tk.border_subtle.clone()
    };
    format!(
        r#"
    .installer-split {{
        padding: 0px;
    }}

    .installer-sidebar {{
        background-color: {surface_bg};
        border-right: 1px solid {border_subtle};
        padding: 18px 14px;
    }}

    .installer-brand-title {{
        font-size: 16px;
        font-weight: 700;
        color: {tp};
    }}

    .installer-brand-sub {{
        font-size: 11px;
        color: {ts};
    }}

    .installer-nav-btn {{
        padding: 9px 12px;
        border-radius: {r_ctrl}px;
        font-size: 13px;
        font-weight: 500;
        color: {ts};
        background-color: transparent;
        border: 1px solid transparent;
    }}

    .installer-nav-btn:hover {{
        background-color: {canvas_bg};
        color: {tp};
    }}

    .installer-nav-btn.active {{
        background-color: {accent};
        color: {on_accent};
        font-weight: 600;
    }}

    .installer-status-pill {{
        background-color: {canvas_bg};
        border: 1px solid {card_border};
        border-radius: {r_ctrl}px;
        padding: 8px 10px;
        font-size: 11px;
        color: {ts};
    }}

    .installer-body {{
        padding: 18px 22px;
    }}

    .installer-hero-title {{
        font-size: 20px;
        font-weight: 600;
        color: {tp};
        letter-spacing: -0.25px;
    }}

    .installer-hero-sub {{
        font-size: 13px;
        color: {ts};
    }}

    .installer-summary-box {{
        background-color: {canvas_bg};
        border: 1px solid {card_border};
        border-radius: {r_ctrl}px;
        padding: 12px 14px;
        font-size: 12.5px;
        color: {tp};
    }}

    .log-view,
    .log-view text {{
        background-color: {canvas_bg};
        color: {ts};
        font-family: "JetBrains Mono", monospace;
        font-size: 12px;
        padding: 10px;
        border-radius: {r_ctrl}px;
    }}

    .log-frame {{
        background-color: {canvas_bg};
        border: 1px solid {border_subtle};
        border-radius: {r_card}px;
        padding: 4px;
    }}

    .field-hint-ok {{
        font-size: 11.5px;
        color: #4cc38a;
    }}

    .field-hint-err {{
        font-size: 11.5px;
        color: #ef4444;
    }}
"#,
        tp = tk.text_primary,
        ts = tk.text_secondary,
        surface_bg = tk.surface_bg,
        canvas_bg = tk.canvas_bg,
        card_border = card_border,
        border_subtle = tk.border_subtle,
        accent = tk.accent_hex,
        on_accent = tk.accent_fg,
        r_card = tk.radius_card,
        r_ctrl = tk.radius_control,
    )
}

fn format_gib(bytes: u64) -> String {
    format!("{:.1} GiB", (bytes as f64) / (1024.0 * 1024.0 * 1024.0))
}

fn format_disk_entry(d: &AnacondaDiskInfo, allow_removable: bool) -> String {
    let model = if d.model.trim().is_empty() {
        t("Depolama Aygıtı", "Storage Device")
    } else {
        d.model.trim()
    };
    let mut tags = Vec::new();
    if d.protected {
        tags.push(t("Korumalı", "Protected").to_string());
    } else if d.removable && !allow_removable {
        tags.push(t("Çıkarılabilir", "Removable").to_string());
    }
    if !d.existing_os_names.is_empty() {
        tags.push(d.existing_os_names.join(", "));
    }
    let suffix = if tags.is_empty() {
        String::new()
    } else {
        format!(" · [{}]", tags.join(" | "))
    };
    format!("{} · {} ({}){}", d.path, model, format_gib(d.size_bytes), suffix)
}

fn validate_selected_disk(d: &AnacondaDiskInfo, allow_removable: bool) -> Result<(), String> {
    if d.protected {
        return Err(t(
            "Seçilen disk salt okunur veya canlı sistem tarafından korumalıdır.",
            "Selected disk is read-only or protected by the live system.",
        )
        .to_string());
    }
    if d.size_bytes < 16 * 1024 * 1024 * 1024 {
        return Err(t(
            "Disk kapasitesi minimum 16 GiB gereksinimini karşılamıyor.",
            "Selected disk does not meet the minimum 16 GiB capacity requirement.",
        )
        .to_string());
    }
    if d.removable && !allow_removable {
        return Err(t(
            "Çıkarılabilir USB/harici disk seçili; 2. adımdan çıkarılabilir disk iznini etkinleştirin.",
            "Removable USB/external drive selected; allow removable targets in Step 2 first.",
        )
        .to_string());
    }
    Ok(())
}

fn format_disk_details(d: &AnacondaDiskInfo, allow_removable: bool) -> (String, bool) {
    if d.protected {
        return (
            t(
                "Bu disk salt okunur veya canlı sistem tarafından kilitli.",
                "This disk is read-only or protected by the live system.",
            )
            .to_string(),
            false,
        );
    }
    if d.size_bytes < 16 * 1024 * 1024 * 1024 {
        return (
            t(
                "Uyarı: Disk kapasitesi önerilen minimum 16 GiB altındadır.",
                "Warning: Disk capacity is below the recommended 16 GiB minimum.",
            )
            .to_string(),
            false,
        );
    }
    if d.removable && !allow_removable {
        return (
            t(
                "Çıkarılabilir USB/harici disk: kurulum için aşağıdaki izni etkinleştirin.",
                "Removable USB/external drive: enable removable target permission below.",
            )
            .to_string(),
            false,
        );
    }
    let mut notes = vec![format!(
        "{}: {} · {}: {} · {}: {}",
        t("Toplam", "Total"),
        format_gib(d.size_bytes),
        t("Boş Alan", "Free"),
        format_gib(d.free_bytes),
        t("Kurtarılabilir", "Reclaimable"),
        format_gib(d.reclaimable_bytes)
    )];
    if !d.existing_os_names.is_empty() {
        notes.push(format!(
            "{}: {}",
            t("Algılanan İşletim Sistemi", "Detected OS"),
            d.existing_os_names.join(", ")
        ));
    }
    (notes.join("\n"), true)
}

async fn wait_and_probe_anaconda(bus_override: Option<PathBuf>) -> Result<AnacondaProbeSnapshot, String> {
    let deadline = std::time::Instant::now() + Duration::from_secs(25);
    let bus_path = bus_override
        .clone()
        .unwrap_or_else(|| PathBuf::from(ANACONDA_BUS_ADDR_FILE));

    loop {
        let env_ready = std::env::var("DBUS_ANACONDA_SESSION_ADDRESS")
            .ok()
            .is_some_and(|v| !v.trim().is_empty());
        let files_ready =
            Path::new(ANACONDA_BACKEND_READY_FLAG).exists() && bus_path.exists();
        if env_ready || files_ready || bus_override.is_some() {
            match AnacondaClient::connect(bus_override.as_deref()).await {
                Ok(client) => return client.probe_environment().await.map_err(|e| e.to_string()),
                Err(e) if std::time::Instant::now() >= deadline => return Err(e.to_string()),
                Err(_) => {}
            }
        }
        if std::time::Instant::now() >= deadline {
            return Err(t(
                "Anaconda arka ucu beklenemedi; harici önizleme moduna geçildi.",
                "Anaconda backend unavailable; running in standalone preview mode.",
            )
            .to_string());
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

pub fn launch_installer_window() {
    launch_installer_window_with_opts(InstallerLaunchOpts::default());
}

pub fn launch_installer_window_with_opts(opts: InstallerLaunchOpts) {
    if opts.show_help {
        println!(
            "BlazeOS Native Installer (`blaze-installer`)\n\
             Usage: blaze-installer [--liveinst] [--bus-address <path>] [--help]\n\n\
             Options:\n  \
               --liveinst            Identify as liveinst window under Niri compositor\n  \
               --bus-address <path>  Override Anaconda D-Bus session address file\n  \
               --help                Show this help and exit"
        );
        return;
    }

    let prg = if opts.liveinst_mode {
        "liveinst"
    } else {
        "solar-installer-gui"
    };
    glib::set_prgname(Some(prg));
    glib::set_application_name(t("BlazeOS Kurulum Sihirbazı", "BlazeOS Installer"));

    if gtk4::init().is_err() {
        eprintln!("Failed to initialize GTK4 for BlazeOS Installer");
        return;
    }

    let _live_theme = apply_living_flow_theme_dynamic(generate_installer_extra_css);

    let main_loop = glib::MainLoop::new(None, false);
    let window = Window::builder()
        .title(t("BlazeOS Sistem Kurulumu", "BlazeOS System Installer"))
        .decorated(false)
        .default_width(1040)
        .default_height(660)
        .resizable(true)
        .build();

    let is_installing = Rc::new(Cell::new(false));
    let loop_quit = main_loop.clone();
    let inst_close = is_installing.clone();
    window.connect_close_request(move |_| {
        if inst_close.get() {
            return glib::Propagation::Stop;
        }
        loop_quit.quit();
        glib::Propagation::Proceed
    });

    let key_ctrl = gtk4::EventControllerKey::new();
    let win_esc = window.downgrade();
    let inst_esc = is_installing.clone();
    key_ctrl.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape && !inst_esc.get() {
            if let Some(w) = win_esc.upgrade() {
                w.close();
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    window.add_controller(key_ctrl);

    let shell_box = GtkBox::new(Orientation::Vertical, 0);
    shell_box.add_css_class("lf-window-shell");

    let fluid_cloud = FluidCloud::new(t("Adım 1/5: Dil ve klavye", "Step 1/5: Language & keyboard"));
    let emblem = Image::from_icon_name("drive-harddisk-symbolic");
    emblem.set_pixel_size(16);
    emblem.add_css_class("lf-topbar-icon");
    let loop_top = main_loop.clone();
    let inst_top = is_installing.clone();
    let topbar = build_living_flow_topbar(
        &window,
        Some(emblem),
        t("BlazeOS Kurulumu", "BlazeOS Installer"),
        "Blaze SolarEvolution",
        Some(&fluid_cloud),
        Some(Box::new(move || {
            if !inst_top.get() {
                loop_top.quit();
            }
        })),
    );
    shell_box.append(&topbar);

    let split_box = GtkBox::new(Orientation::Horizontal, 0);
    split_box.add_css_class("installer-split");
    split_box.set_vexpand(true);

    // -------------------------------------------------------------------------
    // Left Navigation Sidebar
    // -------------------------------------------------------------------------
    let sidebar = GtkBox::new(Orientation::Vertical, 10);
    sidebar.add_css_class("installer-sidebar");
    sidebar.set_width_request(232);

    let brand_row = GtkBox::new(Orientation::Horizontal, 10);
    let icon_path = Path::new("/usr/share/solarui/icons/solar-installer-64.png");
    let brand_img = if icon_path.exists() {
        Image::from_file(icon_path)
    } else {
        Image::from_icon_name("system-os-install")
    };
    brand_img.set_pixel_size(34);
    brand_row.append(&brand_img);

    let brand_txt = GtkBox::new(Orientation::Vertical, 1);
    let b_title = Label::new(Some("BlazeOS"));
    b_title.add_css_class("installer-brand-title");
    b_title.set_xalign(0.0);
    let b_sub = Label::new(Some("SolarEvolution · Native GTK4"));
    b_sub.add_css_class("installer-brand-sub");
    b_sub.set_xalign(0.0);
    brand_txt.append(&b_title);
    brand_txt.append(&b_sub);
    brand_row.append(&brand_txt);
    sidebar.append(&brand_row);

    let nav_titles = [
        t("1. Dil ve Klavye", "1. Language & Keyboard"),
        t("2. Disk ve Şifreleme", "2. Disk & Encryption"),
        t("3. BlazeOS Seçenekleri", "3. BlazeOS Options"),
        t("4. Yönetici Hesabı", "4. Admin Account"),
        t("5. Özet ve Kurulum", "5. Summary & Install"),
    ];
    let mut nav_buttons: Vec<Button> = Vec::with_capacity(5);
    for (idx, title) in nav_titles.iter().enumerate() {
        let btn = Button::with_label(title);
        btn.add_css_class("installer-nav-btn");
        if let Some(child) = btn.child() {
            if let Ok(lbl) = child.downcast::<Label>() {
                lbl.set_xalign(0.0);
            }
        }
        if idx == 0 {
            btn.add_css_class("active");
        }
        sidebar.append(&btn);
        nav_buttons.push(btn);
    }

    let side_spacer = GtkBox::new(Orientation::Vertical, 0);
    side_spacer.set_vexpand(true);
    sidebar.append(&side_spacer);

    let backend_pill = Label::new(Some(t(
        "Anaconda D-Bus bağlanıyor...",
        "Connecting Anaconda D-Bus...",
    )));
    backend_pill.add_css_class("installer-status-pill");
    backend_pill.set_wrap(true);
    backend_pill.set_xalign(0.0);
    sidebar.append(&backend_pill);

    let classic_btn = Button::with_label(t("Klasik WebUI (Yedek)", "Classic WebUI (Fallback)"));
    classic_btn.add_css_class("lf-btn-glass");
    if Path::new("/usr/bin/liveinst").exists() {
        classic_btn.set_tooltip_text(Some(t(
            "Anaconda Cockpit WebUI yedeğini başlat",
            "Launch fallback Anaconda Cockpit WebUI",
        )));
        let win_fb = window.downgrade();
        let inst_fb = is_installing.clone();
        classic_btn.connect_clicked(move |_| {
            if inst_fb.get() {
                return;
            }
            let _ = Command::new("/usr/bin/liveinst")
                .env("BLAZE_CLASSIC_WEBUI", "1")
                .spawn();
            if let Some(w) = win_fb.upgrade() {
                w.close();
            }
        });
    } else {
        classic_btn.set_sensitive(false);
        classic_btn.set_tooltip_text(Some(t(
            "Yalnızca Live ISO (/usr/bin/liveinst) ortamında kullanılabilir",
            "Available only inside Live ISO environment (/usr/bin/liveinst)",
        )));
    }
    sidebar.append(&classic_btn);

    split_box.append(&sidebar);

    // -------------------------------------------------------------------------
    // Right Content Area
    // -------------------------------------------------------------------------
    let content_body = GtkBox::new(Orientation::Vertical, 12);
    content_body.add_css_class("installer-body");
    content_body.set_hexpand(true);
    content_body.set_vexpand(true);

    let stack = Stack::new();
    stack.set_transition_type(StackTransitionType::SlideLeftRight);
    stack.set_transition_duration(180);
    stack.set_vexpand(true);

    let probe_state: Rc<RefCell<AnacondaProbeSnapshot>> =
        Rc::new(RefCell::new(AnacondaProbeSnapshot {
            backend_connected: false,
            is_efi: Path::new("/sys/firmware/efi").exists(),
            windows_detected: false,
            disks: probe_sysfs_disks(),
            ..Default::default()
        }));

    // -------------------------------------------------------------------------
    // Page 1: Language, Keyboard & Timezone
    // -------------------------------------------------------------------------
    let page1 = GtkBox::new(Orientation::Vertical, 12);
    let p1_title = Label::new(Some(t("Dil, Klavye ve Saat Dilimi", "Language, Keyboard & Time Zone")));
    p1_title.add_css_class("installer-hero-title");
    p1_title.set_xalign(0.0);
    let p1_sub = Label::new(Some(t(
        "Kurulan sistemde kullanılacak bölge, klavye düzeni ve saat ayarlarını seçin",
        "Choose system locale, keyboard layout, and time zone settings",
    )));
    p1_sub.add_css_class("installer-hero-sub");
    p1_sub.set_xalign(0.0);
    page1.append(&p1_title);
    page1.append(&p1_sub);

    let p1_card = GtkBox::new(Orientation::Vertical, 12);
    p1_card.add_css_class("installer-card");

    let combo_locale = ComboBoxText::new();
    combo_locale.append(Some("tr_TR.UTF-8"), "Türkçe (tr_TR.UTF-8)");
    combo_locale.append(Some("en_US.UTF-8"), "English (en_US.UTF-8)");
    combo_locale.append(Some("de_DE.UTF-8"), "Deutsch (de_DE.UTF-8)");
    combo_locale.append(Some("fr_FR.UTF-8"), "Français (fr_FR.UTF-8)");
    combo_locale.set_active_id(Some(if ui_lang().is_en() { "en_US.UTF-8" } else { "tr_TR.UTF-8" }));

    let combo_kb = ComboBoxText::new();
    combo_kb.append(Some("tr"), t("Türkçe (Q)", "Turkish (Q)"));
    combo_kb.append(Some("us"), t("İngilizce (ABD)", "English (US)"));
    combo_kb.append(Some("de"), t("Almanca", "German"));
    combo_kb.append(Some("fr"), t("Fransızca", "French"));
    combo_kb.set_active_id(Some(if ui_lang().is_en() { "us" } else { "tr" }));
    let cloud_kb = fluid_cloud.clone();
    combo_kb.connect_changed(move |cb| {
        if let Some(id) = cb.active_id() {
            let idx = match id.as_str() {
                "tr" => "0",
                "us" => "1",
                _ => "0",
            };
            let _ = Command::new("niri")
                .args(["msg", "action", "switch-layout", idx])
                .status();
            let msg = format!("{}: {}", t("Klavye", "Keyboard"), id);
            cloud_kb.pulse(&msg, FluidCloudTone::Success, false);
        }
    });

    let kb_test_entry = Entry::builder()
        .placeholder_text(t("Klavyeyi test etmek için buraya yazın...", "Type here to test keyboard layout..."))
        .build();

    let combo_tz = ComboBoxText::new();
    combo_tz.append(Some("Europe/Istanbul"), "Europe/Istanbul (GMT+3)");
    combo_tz.append(Some("UTC"), "UTC");
    combo_tz.append(Some("Europe/Berlin"), "Europe/Berlin");
    combo_tz.append(Some("Europe/London"), "Europe/London");
    combo_tz.append(Some("America/New_York"), "America/New_York");
    combo_tz.append(Some("Asia/Tokyo"), "Asia/Tokyo");
    combo_tz.set_active_id(Some(if ui_lang().is_en() { "UTC" } else { "Europe/Istanbul" }));

    let chk_ntp = CheckButton::with_label(t(
        "Ağ saati (NTP) ile otomatik senkronize et",
        "Synchronize clock automatically over network (NTP)",
    ));
    chk_ntp.set_active(true);

    for (label_text, w) in [
        (t("Sistem Dili", "System Language"), combo_locale.clone().upcast::<gtk4::Widget>()),
        (t("Klavye Düzeni", "Keyboard Layout"), combo_kb.clone().upcast::<gtk4::Widget>()),
        (t("Klavye Testi", "Keyboard Test"), kb_test_entry.clone().upcast::<gtk4::Widget>()),
        (t("Saat Dilimi", "Time Zone"), combo_tz.clone().upcast::<gtk4::Widget>()),
    ] {
        let row = GtkBox::new(Orientation::Horizontal, 12);
        let l = Label::new(Some(label_text));
        l.set_width_chars(18);
        l.set_xalign(0.0);
        w.set_hexpand(true);
        row.append(&l);
        row.append(&w);
        p1_card.append(&row);
    }
    p1_card.append(&chk_ntp);
    page1.append(&p1_card);

    let p1_nav = GtkBox::new(Orientation::Horizontal, 8);
    p1_nav.set_halign(gtk4::Align::End);
    let p1_next = Button::with_label(t("İleri: Disk Seçimi", "Next: Disk Selection"));
    p1_next.add_css_class("lf-btn-flame");
    p1_nav.append(&p1_next);
    page1.append(&p1_nav);

    // -------------------------------------------------------------------------
    // Page 2: Disk, Filesystem & LUKS2 Encryption + Live Blivet Preview
    // -------------------------------------------------------------------------
    let page2 = GtkBox::new(Orientation::Vertical, 10);
    let p2_title = Label::new(Some(t("Disk, Bölümleme ve Şifreleme", "Disk, Partitioning & Encryption")));
    p2_title.add_css_class("installer-hero-title");
    p2_title.set_xalign(0.0);
    page2.append(&p2_title);

    let p2_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .vexpand(true)
        .build();

    let p2_card = GtkBox::new(Orientation::Vertical, 10);
    p2_card.add_css_class("installer-card");

    let disk_row = GtkBox::new(Orientation::Horizontal, 8);
    let combo_disk = ComboBoxText::new();
    combo_disk.set_hexpand(true);
    let refresh_disks_btn = Button::with_label(t("Diskleri Yenile", "Refresh Disks"));
    refresh_disks_btn.add_css_class("lf-btn-glass");
    disk_row.append(&combo_disk);
    disk_row.append(&refresh_disks_btn);
    p2_card.append(&disk_row);

    let disk_badge_lbl = Label::new(Some(""));
    disk_badge_lbl.set_xalign(0.0);
    disk_badge_lbl.set_wrap(true);
    p2_card.append(&disk_badge_lbl);

    let combo_scheme = ComboBoxText::new();
    combo_scheme.append(Some("btrfs"), t("Btrfs (Önerilen — Snapshot & Otomatik Rollback)", "Btrfs (Recommended — Snapshots & Auto Rollback)"));
    combo_scheme.append(Some("ext4"), t("Ext4 (Standart Bölümleme)", "Ext4 (Standard Partitioning)"));
    combo_scheme.set_active_id(Some("btrfs"));

    let combo_clear_mode = ComboBoxText::new();
    combo_clear_mode.append(Some("clear_all"), t("Seçilen diski temizle ve otomatik kur", "Erase selected disk and install automatically"));
    combo_clear_mode.append(Some("keep_free"), t("Mevcut bölümleri koru, boş alanı kullan", "Keep existing partitions, use free space"));
    combo_clear_mode.set_active_id(Some("clear_all"));

    for (label_text, w) in [
        (t("Dosya Sistemi", "Filesystem"), combo_scheme.clone().upcast::<gtk4::Widget>()),
        (t("Bölümleme Yöntemi", "Disk Mode"), combo_clear_mode.clone().upcast::<gtk4::Widget>()),
    ] {
        let row = GtkBox::new(Orientation::Horizontal, 12);
        let l = Label::new(Some(label_text));
        l.set_width_chars(18);
        l.set_xalign(0.0);
        w.set_hexpand(true);
        row.append(&l);
        row.append(&w);
        p2_card.append(&row);
    }

    let chk_removable = CheckButton::with_label(t(
        "Çıkarılabilir USB/harici disklere kuruluma izin ver",
        "Allow installation onto removable USB/external drives",
    ));
    p2_card.append(&chk_removable);

    let chk_luks = CheckButton::with_label(t(
        "LUKS2 ile tam disk şifrelemesi etkinleştir",
        "Enable full-disk LUKS2 encryption",
    ));
    p2_card.append(&chk_luks);

    let luks_box = GtkBox::new(Orientation::Vertical, 6);
    luks_box.set_visible(false);
    let entry_luks1 = PasswordEntry::builder()
        .placeholder_text(t("LUKS2 şifreleme parolası (en az 8 karakter)", "LUKS2 passphrase (at least 8 characters)"))
        .show_peek_icon(true)
        .build();
    let entry_luks2 = PasswordEntry::builder()
        .placeholder_text(t("LUKS2 parolasını tekrar girin", "Confirm LUKS2 passphrase"))
        .show_peek_icon(true)
        .build();
    let luks_hint = Label::new(Some(""));
    luks_hint.set_xalign(0.0);
    luks_box.append(&entry_luks1);
    luks_box.append(&entry_luks2);
    luks_box.append(&luks_hint);
    p2_card.append(&luks_box);

    let preview_row = GtkBox::new(Orientation::Horizontal, 8);
    let preview_plan_btn = Button::with_label(t(
        "Bölümleme Planını Önizle (Blivet)",
        "Preview Partitioning Plan (Blivet)",
    ));
    preview_plan_btn.add_css_class("lf-btn-glass");
    preview_row.append(&preview_plan_btn);
    p2_card.append(&preview_row);

    let plan_scroll = ScrolledWindow::builder()
        .min_content_height(110)
        .vexpand(true)
        .build();
    plan_scroll.add_css_class("log-frame");
    let plan_view = TextView::new();
    plan_view.set_editable(false);
    plan_view.set_monospace(true);
    plan_view.add_css_class("log-view");
    plan_view.buffer().set_text(t(
        "Blivet planını görmek için yukarıdaki önizleme düğmesine basın.",
        "Press the preview button above to inspect the live Blivet plan.",
    ));
    plan_scroll.set_child(Some(&plan_view));
    p2_card.append(&plan_scroll);

    p2_scroll.set_child(Some(&p2_card));
    page2.append(&p2_scroll);

    let p2_nav = GtkBox::new(Orientation::Horizontal, 8);
    p2_nav.set_halign(gtk4::Align::End);
    let p2_back = Button::with_label(t("Geri", "Back"));
    p2_back.add_css_class("lf-btn-glass");
    let p2_next = Button::with_label(t("İleri: BlazeOS Seçenekleri", "Next: BlazeOS Options"));
    p2_next.add_css_class("lf-btn-flame");
    p2_nav.append(&p2_back);
    p2_nav.append(&p2_next);
    page2.append(&p2_nav);

    // -------------------------------------------------------------------------
    // Page 3: BlazeOS Options (Desktop, Bootloader, BERE Vault)
    // -------------------------------------------------------------------------
    let page3 = GtkBox::new(Orientation::Vertical, 12);
    let p3_title = Label::new(Some(t("BlazeOS Masaüstü, Önyükleyici ve Kurtarma", "BlazeOS Desktop, Bootloader & Recovery")));
    p3_title.add_css_class("installer-hero-title");
    p3_title.set_xalign(0.0);
    page3.append(&p3_title);

    let p3_card = GtkBox::new(Orientation::Vertical, 12);
    p3_card.add_css_class("installer-card");

    let combo_desktop = ComboBoxText::new();
    for (id, label) in [
        ("solarui", "SolarUI (Niri Wayland — Önerilen)"),
        ("gnome", "GNOME"),
        ("kde", "KDE Plasma"),
        ("cosmic", "COSMIC"),
        ("hyprland", "Hyprland"),
        ("niri", "Saf Niri"),
        ("cinnamon", "Cinnamon"),
        ("xfce", "Xfce"),
        ("sway", "Sway"),
    ] {
        combo_desktop.append(Some(id), label);
    }
    combo_desktop.set_active_id(Some("solarui"));

    let combo_dprof = ComboBoxText::new();
    combo_dprof.append(Some("minimal"), t("Minimal (Temiz Çekirdek)", "Minimal (Clean Core)"));
    combo_dprof.append(Some("full"), t("Full (Geniş Paket Seti)", "Full (Extended Suite)"));
    combo_dprof.set_active_id(Some("minimal"));

    let combo_uprof = ComboBoxText::new();
    combo_uprof.append(Some("standard"), t("Standart", "Standard"));
    combo_uprof.append(Some("gaming"), t("Oyun (GameForge / Proton)", "Gaming (GameForge / Proton)"));
    combo_uprof.append(Some("developer"), t("Geliştirici", "Developer"));
    combo_uprof.append(Some("office"), t("Ofis", "Office"));
    combo_uprof.append(Some("daily"), t("Günlük", "Daily"));
    combo_uprof.append(Some("light"), t("Hafif", "Light"));
    combo_uprof.set_active_id(Some("standard"));

    let chk_remove_solarui = CheckButton::with_label(t(
        "Alternatif masaüstü seçildiğinde SolarUI paketlerini kaldır",
        "Remove SolarUI packages when an alternate desktop is chosen",
    ));
    chk_remove_solarui.set_sensitive(false);

    let combo_bootloader = ComboBoxText::new();
    combo_bootloader.append(Some("grub2"), t("GRUB 2 (Tam Otomatik Rollback)", "GRUB 2 (Full Auto Rollback)"));
    combo_bootloader.append(Some("limine"), t("Limine (UEFI · Sınırlı Kurtarma)", "Limine (UEFI · Degraded Fallback)"));
    combo_bootloader.set_active_id(Some("grub2"));

    let bl_hint = Label::new(Some(""));
    bl_hint.set_xalign(0.0);
    bl_hint.set_wrap(true);

    let combo_bere = ComboBoxText::new();
    combo_bere.append(Some("full"), t("Tam BERE Kurtarma Kasası (Önerilen)", "Full BERE Recovery Vault (Recommended)"));
    combo_bere.append(Some("minimal"), t("Minimal BERE Kurtarma", "Minimal BERE Recovery"));
    combo_bere.append(Some("none"), t("BERE Kasası Devre Dışı", "Disable BERE Vault"));
    combo_bere.set_active_id(Some("full"));

    for (label_text, w) in [
        (t("Masaüstü Ortamı", "Desktop Environment"), combo_desktop.clone().upcast::<gtk4::Widget>()),
        (t("Masaüstü Profili", "Desktop Profile"), combo_dprof.clone().upcast::<gtk4::Widget>()),
        (t("Kullanım Profili", "Usage Profile"), combo_uprof.clone().upcast::<gtk4::Widget>()),
        (t("Önyükleyici", "Bootloader"), combo_bootloader.clone().upcast::<gtk4::Widget>()),
        (t("BERE Kurtarma Kasası", "BERE Recovery Vault"), combo_bere.clone().upcast::<gtk4::Widget>()),
    ] {
        let row = GtkBox::new(Orientation::Horizontal, 12);
        let l = Label::new(Some(label_text));
        l.set_width_chars(20);
        l.set_xalign(0.0);
        w.set_hexpand(true);
        row.append(&l);
        row.append(&w);
        p3_card.append(&row);
    }
    p3_card.append(&chk_remove_solarui);
    p3_card.append(&bl_hint);
    page3.append(&p3_card);

    let p3_nav = GtkBox::new(Orientation::Horizontal, 8);
    p3_nav.set_halign(gtk4::Align::End);
    let p3_back = Button::with_label(t("Geri", "Back"));
    p3_back.add_css_class("lf-btn-glass");
    let p3_next = Button::with_label(t("İleri: Yönetici Hesabı", "Next: Admin Account"));
    p3_next.add_css_class("lf-btn-flame");
    p3_nav.append(&p3_back);
    p3_nav.append(&p3_next);
    page3.append(&p3_nav);

    // -------------------------------------------------------------------------
    // Page 4: Admin User & Hostname
    // -------------------------------------------------------------------------
    let page4 = GtkBox::new(Orientation::Vertical, 12);
    let p4_title = Label::new(Some(t("Yönetici Hesabı ve Cihaz Adı", "Administrator Account & Hostname")));
    p4_title.add_css_class("installer-hero-title");
    p4_title.set_xalign(0.0);
    page4.append(&p4_title);

    let p4_card = GtkBox::new(Orientation::Vertical, 10);
    p4_card.add_css_class("installer-card");

    let entry_fullname = Entry::builder()
        .placeholder_text(t("Ad Soyad", "Full Name"))
        .text(t("Blaze Kullanıcısı", "Blaze User"))
        .build();
    let entry_username = Entry::builder()
        .placeholder_text(t("Örn. blaze", "e.g. blaze"))
        .text("blaze")
        .build();
    let user_hint = Label::new(Some(""));
    user_hint.set_xalign(0.0);

    let entry_hostname = Entry::builder()
        .placeholder_text(t("Örn. blazeos", "e.g. blazeos"))
        .text("blazeos")
        .build();
    let host_hint = Label::new(Some(""));
    host_hint.set_xalign(0.0);

    let entry_pass1 = PasswordEntry::builder()
        .placeholder_text(t("En az 6 karakter", "At least 6 characters"))
        .show_peek_icon(true)
        .build();
    let entry_pass2 = PasswordEntry::builder()
        .placeholder_text(t("Parolayı tekrar girin", "Confirm password"))
        .show_peek_icon(true)
        .build();
    let pass_hint = Label::new(Some(""));
    pass_hint.set_xalign(0.0);

    for (label_text, w) in [
        (t("Tam Ad", "Full Name"), entry_fullname.clone().upcast::<gtk4::Widget>()),
        (t("Kullanıcı Adı", "Username"), entry_username.clone().upcast::<gtk4::Widget>()),
        (t("Bilgisayar Adı", "Hostname"), entry_hostname.clone().upcast::<gtk4::Widget>()),
        (t("Yönetici Parolası", "Admin Password"), entry_pass1.clone().upcast::<gtk4::Widget>()),
        (t("Parola Tekrarı", "Confirm Password"), entry_pass2.clone().upcast::<gtk4::Widget>()),
    ] {
        let row = GtkBox::new(Orientation::Horizontal, 12);
        let l = Label::new(Some(label_text));
        l.set_width_chars(18);
        l.set_xalign(0.0);
        w.set_hexpand(true);
        row.append(&l);
        row.append(&w);
        p4_card.append(&row);
    }
    p4_card.append(&user_hint);
    p4_card.append(&host_hint);
    p4_card.append(&pass_hint);
    page4.append(&p4_card);

    let p4_nav = GtkBox::new(Orientation::Horizontal, 8);
    p4_nav.set_halign(gtk4::Align::End);
    let p4_back = Button::with_label(t("Geri", "Back"));
    p4_back.add_css_class("lf-btn-glass");
    let p4_next = Button::with_label(t("İleri: Özet ve Kurulum", "Next: Summary & Install"));
    p4_next.add_css_class("lf-btn-flame");
    p4_nav.append(&p4_back);
    p4_nav.append(&p4_next);
    page4.append(&p4_nav);

    // -------------------------------------------------------------------------
    // Page 5: Summary, Erase Confirmation & Live Anaconda Installation
    // -------------------------------------------------------------------------
    let page5 = GtkBox::new(Orientation::Vertical, 10);
    let p5_title = Label::new(Some(t("Kurulum Özeti ve İlerleme", "Installation Summary & Progress")));
    p5_title.add_css_class("installer-hero-title");
    p5_title.set_xalign(0.0);
    page5.append(&p5_title);

    let p5_card = GtkBox::new(Orientation::Vertical, 10);
    p5_card.add_css_class("installer-card");
    p5_card.set_vexpand(true);

    let summary_lbl = Label::new(Some(""));
    summary_lbl.add_css_class("installer-summary-box");
    summary_lbl.set_xalign(0.0);
    summary_lbl.set_wrap(true);
    p5_card.append(&summary_lbl);

    let chk_confirm_erase = CheckButton::with_label(t(
        "Seçilen disk üzerindeki bölüm değişikliklerini ve veri silme işlemini onaylıyorum",
        "I confirm partitioning changes and data erasure on the selected disk",
    ));
    p5_card.append(&chk_confirm_erase);

    let progress = ProgressBar::new();
    progress.set_show_text(true);
    progress.set_text(Some(t("Kurulum başlatılmaya hazır", "Ready to start installation")));
    p5_card.append(&progress);

    let log_scroll = ScrolledWindow::builder()
        .min_content_height(150)
        .vexpand(true)
        .build();
    log_scroll.add_css_class("log-frame");
    let log_view = TextView::new();
    log_view.set_editable(false);
    log_view.set_monospace(true);
    log_view.add_css_class("log-view");
    log_scroll.set_child(Some(&log_view));
    p5_card.append(&log_scroll);

    let p5_actions = GtkBox::new(Orientation::Horizontal, 8);
    let p5_back = Button::with_label(t("Geri", "Back"));
    p5_back.add_css_class("lf-btn-glass");
    p5_actions.append(&p5_back);

    let p5_spacer = GtkBox::new(Orientation::Horizontal, 0);
    p5_spacer.set_hexpand(true);
    p5_actions.append(&p5_spacer);

    let install_btn = Button::with_label(t("Kurulumu Başlat", "Start Installation"));
    install_btn.add_css_class("lf-btn-danger");
    p5_actions.append(&install_btn);

    let reboot_btn = Button::with_label(t("Sistemi Yeniden Başlat", "Reboot System"));
    reboot_btn.add_css_class("lf-btn-flame");
    reboot_btn.set_visible(false);
    let reboot_bus_override = opts.bus_address_override.clone();
    reboot_btn.connect_clicked(move |_| {
        let bus_ov = reboot_bus_override.clone();
        std::thread::spawn(move || {
            if let Ok(rt) = tokio::runtime::Runtime::new() {
                let _ = rt.block_on(async move {
                    if let Ok(client) = AnacondaClient::connect(bus_ov.as_deref()).await {
                        let _ = client.request_reboot().await;
                    }
                });
            }
            let _ = Command::new("systemctl").arg("reboot").spawn();
        });
    });
    p5_actions.append(&reboot_btn);

    p5_card.append(&p5_actions);
    page5.append(&p5_card);

    stack.add_named(&page1, Some("step0"));
    stack.add_named(&page2, Some("step1"));
    stack.add_named(&page3, Some("step2"));
    stack.add_named(&page4, Some("step3"));
    stack.add_named(&page5, Some("step4"));
    stack.set_visible_child_name("step0");

    content_body.append(&stack);
    split_box.append(&content_body);
    shell_box.append(&split_box);

    // -------------------------------------------------------------------------
    // Shared State Collection & Reactive Helpers
    // -------------------------------------------------------------------------
    let collect_config = {
        let probe_state = probe_state.clone();
        let combo_locale = combo_locale.clone();
        let combo_kb = combo_kb.clone();
        let combo_tz = combo_tz.clone();
        let chk_ntp = chk_ntp.clone();
        let combo_disk = combo_disk.clone();
        let combo_scheme = combo_scheme.clone();
        let combo_clear_mode = combo_clear_mode.clone();
        let chk_removable = chk_removable.clone();
        let chk_luks = chk_luks.clone();
        let entry_luks1 = entry_luks1.clone();
        let combo_desktop = combo_desktop.clone();
        let combo_dprof = combo_dprof.clone();
        let combo_uprof = combo_uprof.clone();
        let chk_remove_solarui = chk_remove_solarui.clone();
        let combo_bootloader = combo_bootloader.clone();
        let combo_bere = combo_bere.clone();
        let entry_fullname = entry_fullname.clone();
        let entry_username = entry_username.clone();
        let entry_hostname = entry_hostname.clone();
        let entry_pass1 = entry_pass1.clone();
        move || -> InstallConfig {
            let x_layout = combo_kb
                .active_id()
                .map(|s| s.to_string())
                .unwrap_or_else(|| "tr".to_string());
            let disk_id = combo_disk
                .active_id()
                .map(|s| s.to_string())
                .unwrap_or_default();
            let disk_path = probe_state
                .borrow()
                .disks
                .iter()
                .find(|d| d.device_id == disk_id || d.path == disk_id)
                .map(|d| d.path.clone())
                .unwrap_or_else(|| format!("/dev/{}", disk_id));
            let scheme = if combo_scheme.active_id().as_deref() == Some("ext4") {
                StorageScheme::Ext4
            } else {
                StorageScheme::Btrfs
            };
            let clear_mode = if combo_clear_mode.active_id().as_deref() == Some("keep_free") {
                DiskClearMode::KeepExistingUseFreeSpace
            } else {
                DiskClearMode::ClearAll
            };
            InstallConfig {
                locale: combo_locale
                    .active_id()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "tr_TR.UTF-8".to_string()),
                vc_keymap: vc_keymap_for_layout(&x_layout).to_string(),
                x_layout,
                timezone: combo_tz
                    .active_id()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "Europe/Istanbul".to_string()),
                ntp_enabled: chk_ntp.is_active(),
                selected_disk_id: disk_id,
                selected_disk_path: disk_path,
                storage_scheme: scheme,
                clear_mode,
                encrypt_disk: chk_luks.is_active(),
                luks_passphrase: entry_luks1.text().to_string(),
                allow_removable: chk_removable.is_active(),
                desktop_choice: combo_desktop
                    .active_id()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "solarui".to_string()),
                desktop_profile: combo_dprof
                    .active_id()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "minimal".to_string()),
                usage_profile: combo_uprof
                    .active_id()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "standard".to_string()),
                remove_solarui: chk_remove_solarui.is_active(),
                bootloader_choice: combo_bootloader
                    .active_id()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "grub2".to_string()),
                bere_vault_mode: combo_bere
                    .active_id()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "full".to_string()),
                full_name: entry_fullname.text().trim().to_string(),
                username: entry_username.text().trim().to_string(),
                hostname: entry_hostname.text().trim().to_string(),
                password: entry_pass1.text().to_string(),
            }
        }
    };

    let refresh_summary = {
        let collect = collect_config.clone();
        let probe_state = probe_state.clone();
        let summary_lbl = summary_lbl.clone();
        move || {
            let cfg = collect();
            let snap = probe_state.borrow();
            let fw = if snap.is_efi { "UEFI" } else { "Legacy BIOS" };
            let fs_name = match cfg.storage_scheme {
                StorageScheme::Btrfs => "Btrfs (zstd:1)",
                StorageScheme::Ext4 => "Ext4",
            };
            let enc = if cfg.encrypt_disk {
                t("Etkin (LUKS2)", "Enabled (LUKS2)")
            } else {
                t("Kapalı", "Disabled")
            };
            let txt = format!(
                "{}: {} ({})  ·  {}: {} ({})\n\
                 {}: {} ({}, {})\n\
                 {}: {} · {}: {}/{} · {}: {} · BERE: {}\n\
                 {}: {} ({})  ·  {}: {}",
                t("Hedef Disk", "Target Disk"),
                if cfg.selected_disk_path.is_empty() {
                    "-"
                } else {
                    &cfg.selected_disk_path
                },
                fw,
                t("Dosya Sistemi", "Filesystem"),
                fs_name,
                enc,
                t("Dil / Klavye / Saat", "Locale / KB / TZ"),
                cfg.locale,
                cfg.x_layout,
                cfg.timezone,
                t("Masaüstü", "Desktop"),
                cfg.desktop_choice,
                t("Profil", "Profile"),
                cfg.desktop_profile,
                cfg.usage_profile,
                t("Önyükleyici", "Bootloader"),
                cfg.bootloader_choice,
                cfg.bere_vault_mode,
                t("Kullanıcı", "User"),
                cfg.username,
                cfg.full_name,
                t("Bilgisayar Adı", "Hostname"),
                cfg.hostname,
            );
            summary_lbl.set_text(&txt);
        }
    };

    let switch_step = {
        let stack_c = stack.clone();
        let nav_btns = nav_buttons.clone();
        let cloud = fluid_cloud.clone();
        let inst_chk = is_installing.clone();
        let ref_sum = refresh_summary.clone();
        Rc::new(move |idx: usize| {
            if inst_chk.get() {
                return;
            }
            for (i, b) in nav_btns.iter().enumerate() {
                if i == idx {
                    b.add_css_class("active");
                } else {
                    b.remove_css_class("active");
                }
            }
            stack_c.set_visible_child_name(&format!("step{}", idx));
            let cloud_msg = match idx {
                0 => t("Adım 1/5: Dil ve klavye", "Step 1/5: Language & keyboard"),
                1 => t("Adım 2/5: Disk ve şifreleme", "Step 2/5: Disk & encryption"),
                2 => t("Adım 3/5: BlazeOS seçenekleri", "Step 3/5: BlazeOS options"),
                3 => t("Adım 4/5: Yönetici hesabı", "Step 4/5: Admin account"),
                _ => {
                    ref_sum();
                    t("Adım 5/5: Özet ve kurulum", "Step 5/5: Summary & install")
                }
            };
            let tone = if idx == 4 {
                FluidCloudTone::Success
            } else {
                FluidCloudTone::Info
            };
            cloud.pulse(cloud_msg, tone, false);
        })
    };

    for (idx, btn) in nav_buttons.iter().enumerate() {
        let sw = switch_step.clone();
        btn.connect_clicked(move |_| sw(idx));
    }
    {
        let sw = switch_step.clone();
        p1_next.connect_clicked(move |_| sw(1));
    }
    {
        let sw = switch_step.clone();
        p2_back.connect_clicked(move |_| sw(0));
    }
    {
        let sw = switch_step.clone();
        p2_next.connect_clicked(move |_| sw(2));
    }
    {
        let sw = switch_step.clone();
        p3_back.connect_clicked(move |_| sw(1));
    }
    {
        let sw = switch_step.clone();
        p3_next.connect_clicked(move |_| sw(3));
    }
    {
        let sw = switch_step.clone();
        p4_back.connect_clicked(move |_| sw(2));
    }
    {
        let sw = switch_step.clone();
        p4_next.connect_clicked(move |_| sw(4));
    }
    {
        let sw = switch_step.clone();
        p5_back.connect_clicked(move |_| sw(3));
    }

    // -------------------------------------------------------------------------
    // Reactive Disk UI, LUKS2 UI, Bootloader Firmware Guard, Live User Checks
    // -------------------------------------------------------------------------
    let populate_disk_combo = {
        let probe_state = probe_state.clone();
        let combo_disk = combo_disk.clone();
        let chk_removable = chk_removable.clone();
        let disk_badge_lbl = disk_badge_lbl.clone();
        Rc::new(move || {
            let allow_rem = chk_removable.is_active();
            let prev_id = combo_disk.active_id().map(|s| s.to_string());
            combo_disk.remove_all();
            let snap = probe_state.borrow();
            for d in &snap.disks {
                combo_disk.append(Some(&d.device_id), &format_disk_entry(d, allow_rem));
            }
            let target_id = prev_id
                .filter(|p| snap.disks.iter().any(|d| &d.device_id == p))
                .or_else(|| {
                    snap.disks
                        .iter()
                        .find(|d| !d.protected && (!d.removable || allow_rem))
                        .or_else(|| snap.disks.first())
                        .map(|d| d.device_id.clone())
                });
            if let Some(tid) = target_id {
                combo_disk.set_active_id(Some(&tid));
                if let Some(d) = snap.disks.iter().find(|x| x.device_id == tid) {
                    let (msg, ok) = format_disk_details(d, allow_rem);
                    disk_badge_lbl.remove_css_class("disk-badge-ok");
                    disk_badge_lbl.remove_css_class("disk-badge-warn");
                    disk_badge_lbl.add_css_class(if ok { "disk-badge-ok" } else { "disk-badge-warn" });
                    disk_badge_lbl.set_text(&msg);
                }
            } else {
                disk_badge_lbl.remove_css_class("disk-badge-ok");
                disk_badge_lbl.add_css_class("disk-badge-warn");
                disk_badge_lbl.set_text(t(
                    "Kurulum için kullanılabilir disk bulunamadı.",
                    "No usable disk detected for installation.",
                ));
            }
        })
    };
    populate_disk_combo();

    {
        let probe_state = probe_state.clone();
        let chk_removable = chk_removable.clone();
        let disk_badge_lbl = disk_badge_lbl.clone();
        combo_disk.connect_changed(move |cb| {
            let allow_rem = chk_removable.is_active();
            if let Some(id) = cb.active_id() {
                if let Some(d) = probe_state.borrow().disks.iter().find(|x| x.device_id == id.as_str()) {
                    let (msg, ok) = format_disk_details(d, allow_rem);
                    disk_badge_lbl.remove_css_class("disk-badge-ok");
                    disk_badge_lbl.remove_css_class("disk-badge-warn");
                    disk_badge_lbl.add_css_class(if ok { "disk-badge-ok" } else { "disk-badge-warn" });
                    disk_badge_lbl.set_text(&msg);
                }
            }
        });
    }
    {
        let pop = populate_disk_combo.clone();
        chk_removable.connect_toggled(move |_| pop());
    }
    {
        let luks_box_c = luks_box.clone();
        chk_luks.connect_toggled(move |cb| luks_box_c.set_visible(cb.is_active()));
    }
    {
        let e1 = entry_luks1.clone();
        let e2 = entry_luks2.clone();
        let hint = luks_hint.clone();
        let update_luks = Rc::new(move || {
            let p1 = e1.text().to_string();
            let p2 = e2.text().to_string();
            hint.remove_css_class("field-hint-ok");
            hint.remove_css_class("field-hint-err");
            if p1.len() < 8 {
                hint.add_css_class("field-hint-err");
                hint.set_text(t("En az 8 karakter girin.", "Enter at least 8 characters."));
            } else if p1 != p2 {
                hint.add_css_class("field-hint-err");
                hint.set_text(t("LUKS2 parolaları eşleşmiyor.", "LUKS2 passphrases do not match."));
            } else {
                hint.add_css_class("field-hint-ok");
                hint.set_text(t("LUKS2 parolası hazır.", "LUKS2 passphrase ready."));
            }
        });
        let u1 = update_luks.clone();
        entry_luks1.connect_changed(move |_| u1());
        let u2 = update_luks.clone();
        entry_luks2.connect_changed(move |_| u2());
    }

    {
        let chk_rem_s = chk_remove_solarui.clone();
        combo_desktop.connect_changed(move |cb| {
            let is_solar = matches!(cb.active_id().as_deref(), Some("solarui") | None);
            if is_solar {
                chk_rem_s.set_active(false);
                chk_rem_s.set_sensitive(false);
            } else {
                chk_rem_s.set_sensitive(true);
            }
        });
    }

    {
        let probe_c = probe_state.clone();
        let bl_hint_c = bl_hint.clone();
        combo_bootloader.connect_changed(move |cb| {
            let is_efi = probe_c.borrow().is_efi;
            if cb.active_id().as_deref() == Some("limine") && !is_efi {
                bl_hint_c.set_text(t(
                    "Legacy BIOS algılandı: Limine yalnızca UEFI sistemlerde desteklenir. Devam etmek için GRUB 2 seçin.",
                    "Legacy BIOS detected: Limine requires UEFI only. Select GRUB 2 to continue.",
                ));
                bl_hint_c.add_css_class("field-hint-err");
            } else {
                bl_hint_c.set_text("");
                bl_hint_c.remove_css_class("field-hint-err");
            }
        });
    }

    {
        let uh = user_hint.clone();
        entry_username.connect_changed(move |e| {
            uh.remove_css_class("field-hint-ok");
            uh.remove_css_class("field-hint-err");
            match validate_username(&e.text()) {
                Ok(()) => {
                    uh.add_css_class("field-hint-ok");
                    uh.set_text(t("Kullanıcı adı geçerli.", "Username is valid."));
                }
                Err(err) => {
                    uh.add_css_class("field-hint-err");
                    uh.set_text(&err);
                }
            }
        });
        let hh = host_hint.clone();
        entry_hostname.connect_changed(move |e| {
            hh.remove_css_class("field-hint-ok");
            hh.remove_css_class("field-hint-err");
            match validate_hostname(&e.text()) {
                Ok(()) => {
                    hh.add_css_class("field-hint-ok");
                    hh.set_text(t("Bilgisayar adı geçerli.", "Hostname is valid."));
                }
                Err(err) => {
                    hh.add_css_class("field-hint-err");
                    hh.set_text(&err);
                }
            }
        });
        let p1 = entry_pass1.clone();
        let p2 = entry_pass2.clone();
        let ph = pass_hint.clone();
        let upd_pass = Rc::new(move || {
            let a = p1.text().to_string();
            let b = p2.text().to_string();
            ph.remove_css_class("field-hint-ok");
            ph.remove_css_class("field-hint-err");
            if a.len() < 6 {
                ph.add_css_class("field-hint-err");
                ph.set_text(t("Parola en az 6 karakter olmalı.", "Password must be at least 6 characters."));
            } else if a != b {
                ph.add_css_class("field-hint-err");
                ph.set_text(t("Parolalar eşleşmiyor.", "Passwords do not match."));
            } else {
                ph.add_css_class("field-hint-ok");
                ph.set_text(t("Parola eşleşti.", "Passwords match."));
            }
        });
        let up1 = upd_pass.clone();
        entry_pass1.connect_changed(move |_| up1());
        let up2 = upd_pass.clone();
        entry_pass2.connect_changed(move |_| up2());
    }

    // -------------------------------------------------------------------------
    // Async Anaconda D-Bus Probe (Startup + Refresh)
    // -------------------------------------------------------------------------
    let run_async_probe = {
        let bus_ov = opts.bus_address_override.clone();
        let probe_state = probe_state.clone();
        let backend_pill = backend_pill.clone();
        let pop_disks = populate_disk_combo.clone();
        let cloud = fluid_cloud.clone();
        Rc::new(move || {
            let bus_override = bus_ov.clone();
            let (tx, rx) = async_channel::bounded::<Result<AnacondaProbeSnapshot, String>>(1);
            std::thread::spawn(move || {
                let res = match tokio::runtime::Runtime::new() {
                    Ok(rt) => rt.block_on(wait_and_probe_anaconda(bus_override)),
                    Err(e) => Err(e.to_string()),
                };
                let _ = tx.send_blocking(res);
            });

            let probe_ui = probe_state.clone();
            let pill_ui = backend_pill.clone();
            let pop_ui = pop_disks.clone();
            let cloud_ui = cloud.clone();
            glib::MainContext::default().spawn_local(async move {
                if let Ok(res) = rx.recv().await {
                    match res {
                        Ok(snap) => {
                            let fw = if snap.is_efi { "UEFI" } else { "BIOS" };
                            let win_note = if snap.windows_detected {
                                " · Dual-Boot Windows"
                            } else {
                                ""
                            };
                            pill_ui.set_text(&format!(
                                "{} ({}{} · {} disk)",
                                t("Anaconda Hazır", "Anaconda Ready"),
                                fw,
                                win_note,
                                snap.disks.len()
                            ));
                            *probe_ui.borrow_mut() = snap;
                            pop_ui();
                        }
                        Err(msg) => {
                            pill_ui.set_text(t(
                                "Harici Önizleme Modu (Anaconda D-Bus Yok)",
                                "Preview Mode (No Anaconda D-Bus)",
                            ));
                            let mut st = probe_ui.borrow_mut();
                            st.backend_connected = false;
                            st.disks = probe_sysfs_disks();
                            drop(st);
                            pop_ui();
                            cloud_ui.pulse(&msg, FluidCloudTone::Warning, false);
                        }
                    }
                }
            });
        })
    };
    run_async_probe();
    {
        let rap = run_async_probe.clone();
        refresh_disks_btn.connect_clicked(move |_| rap());
    }

    // -------------------------------------------------------------------------
    // Live Blivet Partitioning Plan Preview (Step 2)
    // -------------------------------------------------------------------------
    {
        let collect = collect_config.clone();
        let probe_state = probe_state.clone();
        let plan_view = plan_view.clone();
        let cloud = fluid_cloud.clone();
        let bus_ov = opts.bus_address_override.clone();
        preview_plan_btn.connect_clicked(move |btn| {
            let cfg = collect();
            let connected = probe_state.borrow().backend_connected;
            if cfg.selected_disk_id.trim().is_empty() {
                plan_view.buffer().set_text(t(
                    "[UYARI] Önizlenecek hedef disk seçilmedi.",
                    "[WARNING] No target disk selected to preview.",
                ));
                return;
            }
            if !connected {
                plan_view.buffer().set_text(&format!(
                    "{}\n\nTarget: {} ({:?}, {:?}, LUKS2={})",
                    t(
                        "[ÖNİZLEME] Anaconda D-Bus arka ucu çalışmıyor; canlı Blivet doğrulaması Live ISO (`liveinst`) içinde çalışır.",
                        "[PREVIEW] Anaconda D-Bus backend is inactive; live Blivet planning runs inside Live ISO (`liveinst`).",
                    ),
                    cfg.selected_disk_path,
                    cfg.storage_scheme,
                    cfg.clear_mode,
                    cfg.encrypt_disk
                ));
                return;
            }
            btn.set_sensitive(false);
            cloud.pulse(
                t("Blivet bölümleme planı hesaplanıyor...", "Calculating Blivet storage plan..."),
                FluidCloudTone::Info,
                false,
            );
            let bus_override = bus_ov.clone();
            let (tx, rx) = async_channel::bounded::<Result<StoragePlanReport, String>>(1);
            std::thread::spawn(move || {
                let res = match tokio::runtime::Runtime::new() {
                    Ok(rt) => rt.block_on(async move {
                        let client = AnacondaClient::connect(bus_override.as_deref())
                            .await
                            .map_err(|e| e.to_string())?;
                        client.plan_storage(&cfg).await.map_err(|e| e.to_string())
                    }),
                    Err(e) => Err(e.to_string()),
                };
                let _ = tx.send_blocking(res);
            });
            let pv = plan_view.clone();
            let btn_ui = btn.clone();
            let cloud_ui = cloud.clone();
            glib::MainContext::default().spawn_local(async move {
                if let Ok(res) = rx.recv().await {
                    btn_ui.set_sensitive(true);
                    match res {
                        Ok(report) => {
                            let mut lines = Vec::new();
                            for w in &report.validation.warning_messages {
                                lines.push(format!("[UYARI] {}", w));
                            }
                            for e in &report.validation.error_messages {
                                lines.push(format!("[HATA] {}", e));
                            }
                            for act in &report.actions {
                                lines.push(format!(
                                    "• [{} / {}] {} — {}",
                                    act.action_type,
                                    act.device_name,
                                    act.object_type,
                                    act.description
                                ));
                            }
                            if lines.is_empty() {
                                lines.push(t(
                                    "Plan doğrulandı; değişiklik listesi boş.",
                                    "Plan validated; no pending actions returned.",
                                ).to_string());
                            }
                            pv.buffer().set_text(&lines.join("\n"));
                            cloud_ui.pulse(
                                t("Blivet planı hazır", "Blivet plan ready"),
                                FluidCloudTone::Success,
                                false,
                            );
                        }
                        Err(err) => {
                            pv.buffer().set_text(&format!("[HATA] {}", err));
                            cloud_ui.pulse(&err, FluidCloudTone::Danger, false);
                        }
                    }
                }
            });
        });
    }

    // -------------------------------------------------------------------------
    // Live Installation Trigger (Step 5)
    // -------------------------------------------------------------------------
    {
        let collect = collect_config.clone();
        let probe_state = probe_state.clone();
        let chk_confirm_erase = chk_confirm_erase.clone();
        let entry_pass2 = entry_pass2.clone();
        let entry_luks2 = entry_luks2.clone();
        let progress = progress.clone();
        let log_view = log_view.clone();
        let reboot_btn = reboot_btn.clone();
        let cloud = fluid_cloud.clone();
        let is_installing_c = is_installing.clone();
        let p5_back_c = p5_back.clone();
        let classic_btn_c = classic_btn.clone();
        let nav_btns_c = nav_buttons.clone();
        let bus_ov = opts.bus_address_override.clone();

        install_btn.connect_clicked(move |btn| {
            let cfg = collect();
            let snap = probe_state.borrow().clone();

            if cfg.clear_mode == DiskClearMode::ClearAll && !chk_confirm_erase.is_active() {
                log_view.buffer().set_text(t(
                    "[UYARI] Devam etmeden önce disk silme onay kutusunu işaretleyin.",
                    "[WARNING] Check the disk erasure confirmation box before continuing.",
                ));
                cloud.pulse(
                    t("Disk silme onayı gerekli", "Erase confirmation required"),
                    FluidCloudTone::Warning,
                    false,
                );
                return;
            }
            if cfg.password != entry_pass2.text().as_str() {
                log_view.buffer().set_text(t(
                    "[HATA] 4. adımdaki yönetici parolaları eşleşmiyor.",
                    "[ERROR] Administrator passwords in Step 4 do not match.",
                ));
                cloud.pulse(t("Parolalar eşleşmiyor", "Passwords do not match"), FluidCloudTone::Danger, false);
                return;
            }
            if cfg.encrypt_disk && cfg.luks_passphrase != entry_luks2.text().as_str() {
                log_view.buffer().set_text(t(
                    "[HATA] 2. adımdaki LUKS2 parolaları eşleşmiyor.",
                    "[ERROR] LUKS2 passphrases in Step 2 do not match.",
                ));
                cloud.pulse(t("LUKS2 parolaları eşleşmiyor", "LUKS2 passphrases do not match"), FluidCloudTone::Danger, false);
                return;
            }
            if let Err(err) = validate_install_config(&cfg, snap.is_efi) {
                log_view.buffer().set_text(&format!("[HATA] {}", err));
                cloud.pulse(&err, FluidCloudTone::Danger, false);
                return;
            }
            if let Some(sel_disk) = snap.disks.iter().find(|d| d.device_id == cfg.selected_disk_id) {
                if let Err(err) = validate_selected_disk(sel_disk, cfg.allow_removable) {
                    log_view.buffer().set_text(&format!("[HATA] {}", err));
                    cloud.pulse(&err, FluidCloudTone::Danger, false);
                    return;
                }
            }
            if !snap.backend_connected {
                log_view.buffer().set_text(t(
                    "[BİLGİ] Anaconda D-Bus oturumu aktif değil; gerçek diske kurulum için Live ISO üzerinden `/usr/bin/liveinst` ile başlatın.",
                    "[INFO] Anaconda D-Bus session is not active; launch `/usr/bin/liveinst` from the Live ISO to write to disk.",
                ));
                cloud.pulse(
                    t("Anaconda D-Bus bağlantısı gerekli", "Anaconda D-Bus connection required"),
                    FluidCloudTone::Warning,
                    false,
                );
                return;
            }

            is_installing_c.set(true);
            btn.set_sensitive(false);
            p5_back_c.set_sensitive(false);
            classic_btn_c.set_sensitive(false);
            for b in &nav_btns_c {
                b.set_sensitive(false);
            }

            progress.set_fraction(0.02);
            progress.set_text(Some(t("Kurulum başlatılıyor...", "Starting installation...")));
            cloud.pulse(t("Kurulum devam ediyor", "Installation in progress"), FluidCloudTone::Info, true);

            let (tx, rx) = async_channel::unbounded::<InstallProgressEvent>();
            let bus_override = bus_ov.clone();
            std::thread::spawn(move || {
                let tx_err = tx.clone();
                let res = match tokio::runtime::Runtime::new() {
                    Ok(rt) => rt.block_on(async move {
                        let client = AnacondaClient::connect(bus_override.as_deref()).await?;
                        client
                            .execute_installation(&cfg, |ev| {
                                let _ = tx.send_blocking(ev);
                            })
                            .await
                    }),
                    Err(e) => Err(anyhow::anyhow!(e)),
                };
                if let Err(e) = res {
                    let _ = tx_err.send_blocking(InstallProgressEvent {
                        fraction: 0.0,
                        stage_title: t("Kurulum başarısız oldu", "Installation failed").to_string(),
                        log_line: format!("[HATA] {:#}", e),
                        finished: false,
                        error: Some(format!("{:#}", e)),
                    });
                }
            });

            let progress_ui = progress.clone();
            let log_ui = log_view.clone();
            let reboot_ui = reboot_btn.clone();
            let btn_ui = btn.clone();
            let p5_back_ui = p5_back_c.clone();
            let classic_ui = classic_btn_c.clone();
            let nav_ui = nav_btns_c.clone();
            let inst_done = is_installing_c.clone();
            let cloud_done = cloud.clone();

            glib::MainContext::default().spawn_local(async move {
                let mut log_buf = String::new();
                while let Ok(ev) = rx.recv().await {
                    if !ev.log_line.is_empty() {
                        log_buf.push_str(&ev.log_line);
                        log_buf.push('\n');
                        log_ui.buffer().set_text(&log_buf);
                    }
                    progress_ui.set_fraction(ev.fraction.clamp(0.0, 1.0));
                    progress_ui.set_text(Some(&ev.stage_title));
                    if ev.finished {
                        inst_done.set(false);
                        reboot_ui.set_visible(true);
                        cloud_done.pulse(
                            t("Kurulum tamamlandı", "Installation complete"),
                            FluidCloudTone::Success,
                            true,
                        );
                    } else if let Some(err) = ev.error {
                        inst_done.set(false);
                        btn_ui.set_sensitive(true);
                        p5_back_ui.set_sensitive(true);
                        classic_ui.set_sensitive(Path::new("/usr/bin/liveinst").exists());
                        for b in &nav_ui {
                            b.set_sensitive(true);
                        }
                        cloud_done.pulse(&err, FluidCloudTone::Danger, false);
                    }
                }
            });
        });
    }

    window.set_child(Some(&shell_box));
    window.present();
    main_loop.run();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_installer_args_reads_liveinst_bus_address_and_help() {
        let args = vec![
            "blaze-installer".to_string(),
            "--liveinst".to_string(),
            "--bus-address".to_string(),
            "/run/anaconda/custom.addr".to_string(),
            "--help".to_string(),
        ];
        let opts = parse_installer_args(&args);
        assert!(opts.liveinst_mode);
        assert!(opts.show_help);
        assert_eq!(
            opts.bus_address_override,
            Some(PathBuf::from("/run/anaconda/custom.addr"))
        );

        let eq_args = vec![
            "solar-shell".to_string(),
            "--bus-address=/tmp/test.bus".to_string(),
        ];
        let eq_opts = parse_installer_args(&eq_args);
        assert_eq!(
            eq_opts.bus_address_override,
            Some(PathBuf::from("/tmp/test.bus"))
        );
    }

    #[test]
    fn format_disk_details_handles_protected_small_removable_and_os_badges() {
        let gib = 1024_u64 * 1024 * 1024;
        let mut disk = AnacondaDiskInfo {
            device_id: "nvme0n1".to_string(),
            name: "nvme0n1".to_string(),
            path: "/dev/nvme0n1".to_string(),
            size_bytes: 256 * gib,
            free_bytes: 128 * gib,
            reclaimable_bytes: 64 * gib,
            model: "NVMe".to_string(),
            bus: "nvme".to_string(),
            removable: false,
            protected: false,
            description: String::new(),
            existing_os_names: vec!["Windows 11".to_string()],
        };
        let (ok_txt, ok) = format_disk_details(&disk, false);
        assert!(ok);
        assert!(ok_txt.contains("Windows 11"));

        disk.removable = true;
        assert!(!format_disk_details(&disk, false).1);
        assert!(format_disk_details(&disk, true).1);

        disk.removable = false;
        disk.size_bytes = 8 * gib;
        assert!(!format_disk_details(&disk, false).1);
        assert!(validate_selected_disk(&disk, false).is_err());

        disk.size_bytes = 256 * gib;
        disk.protected = true;
        assert!(!format_disk_details(&disk, true).1);
        assert!(validate_selected_disk(&disk, true).is_err());

        disk.protected = false;
        disk.removable = true;
        assert!(validate_selected_disk(&disk, false).is_err());
        assert!(validate_selected_disk(&disk, true).is_ok());
    }
}
