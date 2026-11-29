// ==============================================================================
// Blaze AI Motion — Native GTK4 Studio Views, Character Switcher & Modals
// - 5 full studio views: Workspace (managed in omnibar.rs), Local Models,
//   API & Providers, Real Local Usage (+ 52-week Cairo heatmap), Theme Studio
// - Top-bar 6-character BlazeAI switcher with live mini Cairo vector avatars
// - Split-pane Studio Settings modal (Genel, Ses & Beyin, Hafıza & Kurallar,
//   Tarayıcı CDP, Kısayollar) wired to real SolarConfig / BrainStore / Piper
// - Searchable Ctrl+K Command Palette modal
// ==============================================================================

use crate::blazeai::{
    curated_models_for_provider, probe_ollama_models, probe_provider_models, validate_http_url,
    BlazeAiSecrets, LocalMemoryStore,
};
use crate::brain_store::BrainStore;
use crate::browser_cdp::{
    blazeai_chrome_profile_dir, ensure_cdp_chrome_ready, find_chrome_binary, list_cdp_tabs,
    CDP_DEFAULT_PORT,
};
use crate::companion_avatar::CompanionAvatarWidget;
use crate::living_flow::{FluidCloud, FluidCloudTone};
use crate::local_ai::{
    delete_ollama_model, ensure_ollama_serving, find_ollama_binary, install_userspace_ollama,
    is_ollama_serving, pull_ollama_model, HardwareProfile, PullProgress, LOCAL_MODEL_TIERS,
};
use crate::studio_theme::{
    build_usage_heatmap_canvas, compute_local_usage_snapshot, format_compact_tokens,
    generate_rust_theme_struct, generate_studio_gtk4_css, normalize_hex_color, palette_for_preset,
    LiveStudioCssManager, STUDIO_ACCENT_SWATCHES,
};
use crate::voice_pipeline::{
    install_turkish_tts_pack, install_whisper_stt_model, launch_install_whisper_cpp_in_terminal,
    VoicePackStatus, VoiceSpeaker, VOICE_PROFILES,
};
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Box as GtkBox, Button, DropDown, Entry, EventControllerKey, Grid, IconTheme, Image, Label,
    Orientation, PasswordEntry, Popover, ProgressBar, Scale, ScrolledWindow, Separator, Stack,
    StringList, Switch, TextView, Window,
};
use solar_common::{
    AgentPermissionMode, BlazeAiProvider, CompanionCharacter, SolarConfig, StudioDensityMode,
    StudioRadiusScale, StudioThemeConfig, StudioThemePreset,
};
use std::cell::{Cell, RefCell};
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StudioViewId {
    Workspace,
    Models,
    Providers,
    Usage,
    Theme,
}

impl StudioViewId {
    pub const ALL: [StudioViewId; 5] = [
        StudioViewId::Workspace,
        StudioViewId::Models,
        StudioViewId::Providers,
        StudioViewId::Usage,
        StudioViewId::Theme,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            StudioViewId::Workspace => "workspace",
            StudioViewId::Models => "models",
            StudioViewId::Providers => "providers",
            StudioViewId::Usage => "usage",
            StudioViewId::Theme => "theme",
        }
    }

    pub fn title_tr(&self) -> &'static str {
        match self {
            StudioViewId::Workspace => "Çalışma Alanı",
            StudioViewId::Models => "Yerel Modeller",
            StudioViewId::Providers => "API & Sağlayıcılar",
            StudioViewId::Usage => "Kullanım",
            StudioViewId::Theme => "Tema Stüdyosu",
        }
    }

    pub fn icon_candidates(&self) -> &'static [&'static str] {
        match self {
            StudioViewId::Workspace => &["utilities-terminal-symbolic", "applications-system-symbolic"],
            StudioViewId::Models => &["computer-symbolic", "drive-harddisk-symbolic"],
            StudioViewId::Providers => &["dialog-password-symbolic", "network-server-symbolic"],
            StudioViewId::Usage => &["utilities-system-monitor-symbolic", "view-grid-symbolic"],
            StudioViewId::Theme => &["preferences-desktop-theme-symbolic", "applications-graphics-symbolic"],
        }
    }
}

#[derive(Debug, Clone)]
pub struct StudioNavHistory {
    entries: Vec<StudioViewId>,
    index: usize,
}

impl Default for StudioNavHistory {
    fn default() -> Self {
        Self {
            entries: vec![StudioViewId::Workspace],
            index: 0,
        }
    }
}

impl StudioNavHistory {
    pub fn current(&self) -> StudioViewId {
        self.entries
            .get(self.index)
            .copied()
            .unwrap_or(StudioViewId::Workspace)
    }

    pub fn push(&mut self, view: StudioViewId) -> bool {
        if self.current() == view {
            return false;
        }
        self.entries.truncate(self.index + 1);
        self.entries.push(view);
        self.index = self.entries.len() - 1;
        true
    }

    pub fn can_back(&self) -> bool {
        self.index > 0
    }

    pub fn can_forward(&self) -> bool {
        self.index + 1 < self.entries.len()
    }

    pub fn go_back(&mut self) -> Option<StudioViewId> {
        if self.can_back() {
            self.index -= 1;
            Some(self.current())
        } else {
            None
        }
    }

    pub fn go_forward(&mut self) -> Option<StudioViewId> {
        if self.can_forward() {
            self.index += 1;
            Some(self.current())
        } else {
            None
        }
    }
}

pub fn studio_symbolic_icon(candidates: &[&str], css_class: &str) -> Image {
    let icon = Image::new();
    icon.add_css_class(css_class);
    icon.set_pixel_size(15);
    if let Some(display) = gdk::Display::default() {
        let theme = IconTheme::for_display(&display);
        for name in candidates {
            if theme.has_icon(name) {
                icon.set_icon_name(Some(name));
                return icon;
            }
        }
    }
    if let Some(first) = candidates.first() {
        icon.set_icon_name(Some(first));
    }
    icon
}

fn color_swatch_chip(hex: &str, size: i32, rounded_full: bool) -> gtk4::DrawingArea {
    let area = gtk4::DrawingArea::new();
    area.set_content_width(size);
    area.set_content_height(size);
    area.set_size_request(size, size);
    let (r, g, b) = crate::studio_theme::parse_hex_u8(hex);
    let rf = r as f64 / 255.0;
    let gf = g as f64 / 255.0;
    let bf = b as f64 / 255.0;
    area.set_draw_func(move |_, cr, w, h| {
        let wf = w as f64;
        let hf = h as f64;
        if rounded_full {
            cr.arc(wf / 2.0, hf / 2.0, (wf.min(hf) / 2.0) - 0.8, 0.0, std::f64::consts::TAU);
        } else {
            let rad = 3.0;
            cr.new_sub_path();
            cr.arc(wf - rad - 0.5, rad + 0.5, rad, -std::f64::consts::FRAC_PI_2, 0.0);
            cr.arc(wf - rad - 0.5, hf - rad - 0.5, rad, 0.0, std::f64::consts::FRAC_PI_2);
            cr.arc(rad + 0.5, hf - rad - 0.5, rad, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
            cr.arc(rad + 0.5, rad + 0.5, rad, std::f64::consts::PI, 3.0 * std::f64::consts::FRAC_PI_2);
            cr.close_path();
        }
        cr.set_source_rgb(rf, gf, bf);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.22);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
    });
    area
}

// ==============================================================================
// TOP-BAR 6-CHARACTER SELECTOR POPOVER (Live Cairo Mini Avatars + Customizer)
// ==============================================================================

pub fn build_studio_character_popover(
    parent_btn: &Button,
    store_rc: Rc<RefCell<LocalMemoryStore>>,
    on_character_selected: Rc<dyn Fn()>,
    on_open_customizer: Rc<dyn Fn()>,
) -> Popover {
    let pop = Popover::new();
    pop.set_parent(parent_btn);
    pop.set_has_arrow(false);
    pop.add_css_class("companion-popover");
    {
        let pop_w = pop.downgrade();
        parent_btn.connect_destroy(move |_| {
            if let Some(p) = pop_w.upgrade() {
                p.unparent();
            }
        });
    }

    let outer = GtkBox::new(Orientation::Vertical, 6);
    outer.add_css_class("blazeai-gear-box");
    outer.set_size_request(280, -1);

    let list_box = GtkBox::new(Orientation::Vertical, 4);
    outer.append(&list_box);
    pop.set_child(Some(&outer));

    let rebuild: Rc<dyn Fn()> = {
        let lb = list_box.clone();
        let st_rc = store_rc.clone();
        let on_sel = on_character_selected.clone();
        let on_cust = on_open_customizer.clone();
        let pop_ref = pop.clone();
        Rc::new(move || {
            while let Some(ch) = lb.first_child() {
                lb.remove(&ch);
            }
            let cfg = SolarConfig::load();
            let active_ch = cfg.omnibar.active_character();

            let hdr = Label::new(Some("BlazeAI Karakter Profili"));
            hdr.add_css_class("studio-sidebar-heading");
            hdr.set_halign(gtk4::Align::Start);
            lb.append(&hdr);

            for ch in CompanionCharacter::ALL {
                let is_act = active_ch == Some(ch);
                let btn = Button::new();
                btn.add_css_class("studio-sidebar-row-btn");
                if is_act {
                    btn.add_css_class("studio-sidebar-row-active");
                }
                let row = GtkBox::new(Orientation::Horizontal, 10);
                let mini = CompanionAvatarWidget::new_with_glasses(
                    ch.default_shape(),
                    ch.default_expression(),
                    ch.default_color(),
                    ch.wears_round_glasses(),
                    28,
                );
                row.append(mini.widget());

                let txt = GtkBox::new(Orientation::Vertical, 1);
                txt.set_hexpand(true);
                let nl = Label::new(Some(ch.display_name()));
                nl.add_css_class("blazeai-msg-speaker");
                nl.set_halign(gtk4::Align::Start);
                let rl = Label::new(Some(ch.role_title_tr()));
                rl.add_css_class("companion-opt-lbl");
                rl.set_halign(gtk4::Align::Start);
                rl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                txt.append(&nl);
                txt.append(&rl);
                row.append(&txt);

                if is_act {
                    row.append(&studio_symbolic_icon(
                        &["object-select-symbolic", "emblem-ok-symbolic"],
                        "omnibar-header-icon",
                    ));
                }
                btn.set_child(Some(&row));

                let st_c = st_rc.clone();
                let cb = on_sel.clone();
                let pop_c = pop_ref.clone();
                btn.connect_clicked(move |_| {
                    let prev_cfg = SolarConfig::load();
                    let from_name = prev_cfg.omnibar.effective_companion_name();
                    let _ = SolarConfig::update(|c| {
                        c.omnibar.apply_character_preset(ch);
                    });
                    if from_name != ch.display_name() {
                        let _ = st_c.borrow_mut().record_character_transition(
                            &from_name,
                            ch.display_name(),
                            ch.default_expression(),
                            prev_cfg.omnibar.ai_persist_chat,
                        );
                    }
                    pop_c.popdown();
                    cb();
                });
                lb.append(&btn);
            }

            lb.append(&Separator::new(Orientation::Horizontal));

            let cust_btn = Button::new();
            cust_btn.add_css_class("studio-secondary-btn");
            let crow = GtkBox::new(Orientation::Horizontal, 8);
            crow.set_halign(gtk4::Align::Center);
            crow.append(&studio_symbolic_icon(
                &["document-edit-symbolic"],
                "omnibar-header-icon",
            ));
            crow.append(&Label::new(Some("Şekil, İfade ve Renk Özelleştir")));
            cust_btn.set_child(Some(&crow));
            let pop_c2 = pop_ref.clone();
            let cust_cb = on_cust.clone();
            cust_btn.connect_clicked(move |_| {
                pop_c2.popdown();
                cust_cb();
            });
            lb.append(&cust_btn);
        })
    };

    {
        let reb = rebuild.clone();
        pop.connect_show(move |_| reb());
    }
    rebuild();
    pop
}

// ==============================================================================
// VIEW 2: LOCAL MODELS VIEW (Yerel Modeller — Full Studio Page)
// ==============================================================================

pub fn build_studio_models_view(
    fluid_cloud: FluidCloud,
    local_pull_cancel: Arc<AtomicBool>,
    on_state_changed: Rc<dyn Fn()>,
) -> (ScrolledWindow, Rc<dyn Fn()>) {
    let scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .propagate_natural_width(false)
        .propagate_natural_height(false)
        .hexpand(true)
        .vexpand(true)
        .build();

    let outer = GtkBox::new(Orientation::Vertical, 16);
    outer.set_margin_top(12);
    outer.set_margin_bottom(24);
    outer.set_margin_start(14);
    outer.set_margin_end(14);

    // Header Row
    let hdr_row = GtkBox::new(Orientation::Horizontal, 12);
    let hdr_col = GtkBox::new(Orientation::Vertical, 4);
    hdr_col.set_hexpand(true);
    let title = Label::new(Some("Yerel Modeller"));
    title.add_css_class("studio-view-title");
    title.set_halign(gtk4::Align::Start);
    let sub = Label::new(Some(
        "Çevrimdışı çalışan açık ağırlıklı modelleri donanım profilinize göre indirin ve yönetin.",
    ));
    sub.add_css_class("studio-view-sub");
    sub.set_halign(gtk4::Align::Start);
    sub.set_wrap(true);
    sub.set_xalign(0.0);
    hdr_col.append(&title);
    hdr_col.append(&sub);
    hdr_row.append(&hdr_col);

    let disk_summary_lbl = Label::new(Some("0 kurulu"));
    disk_summary_lbl.add_css_class("studio-model-readout");
    disk_summary_lbl.set_valign(gtk4::Align::End);
    hdr_row.append(&disk_summary_lbl);
    outer.append(&hdr_row);

    // Hardware + Local Engine 2-column strip
    let strip_grid = Grid::new();
    strip_grid.set_column_spacing(14);
    strip_grid.set_column_homogeneous(true);

    let hw_card = GtkBox::new(Orientation::Vertical, 8);
    hw_card.add_css_class("studio-card");
    let hw_title = Label::new(Some("Algılanan Donanım Profili (VRAM Önerisi)"));
    hw_title.add_css_class("studio-sidebar-heading");
    hw_title.set_halign(gtk4::Align::Start);
    let hw_info_lbl = Label::new(Some("Donanım algılanıyor..."));
    hw_info_lbl.add_css_class("blazeai-msg-speaker");
    hw_info_lbl.set_halign(gtk4::Align::Start);
    hw_info_lbl.set_wrap(true);
    hw_info_lbl.set_xalign(0.0);
    hw_card.append(&hw_title);
    hw_card.append(&hw_info_lbl);

    let eng_card = GtkBox::new(Orientation::Vertical, 8);
    eng_card.add_css_class("studio-card");
    let eng_hdr = GtkBox::new(Orientation::Horizontal, 8);
    let eng_title = Label::new(Some("Yerel Çıkarım Motoru (Ollama)"));
    eng_title.add_css_class("studio-sidebar-heading");
    eng_title.set_hexpand(true);
    eng_title.set_halign(gtk4::Align::Start);
    let eng_badge = Label::new(Some("Kontrol ediliyor..."));
    eng_badge.add_css_class("studio-model-readout");
    eng_hdr.append(&eng_title);
    eng_hdr.append(&eng_badge);
    eng_card.append(&eng_hdr);

    let eng_action_row = GtkBox::new(Orientation::Horizontal, 8);
    let eng_desc = Label::new(Some("Kullanıcı dizinine sudo gerektirmeden kurulur."));
    eng_desc.add_css_class("studio-view-sub");
    eng_desc.set_hexpand(true);
    eng_desc.set_halign(gtk4::Align::Start);
    eng_desc.set_wrap(true);
    eng_desc.set_xalign(0.0);
    let eng_btn = Button::with_label("Motoru Kur");
    eng_btn.add_css_class("studio-accent-btn");
    eng_action_row.append(&eng_desc);
    eng_action_row.append(&eng_btn);
    eng_card.append(&eng_action_row);

    strip_grid.attach(&hw_card, 0, 0, 1, 1);
    strip_grid.attach(&eng_card, 1, 0, 1, 1);
    outer.append(&strip_grid);

    // Pull Progress Strip
    let pull_card = GtkBox::new(Orientation::Vertical, 6);
    pull_card.add_css_class("studio-card");
    pull_card.set_visible(false);
    let pull_lbl = Label::new(Some("İndiriliyor..."));
    pull_lbl.add_css_class("studio-view-sub");
    pull_lbl.set_halign(gtk4::Align::Start);
    let pull_row = GtkBox::new(Orientation::Horizontal, 8);
    let pull_bar = ProgressBar::new();
    pull_bar.set_hexpand(true);
    pull_bar.set_show_text(true);
    let pull_cancel_btn = Button::with_label("İptal");
    pull_cancel_btn.add_css_class("danger-btn");
    pull_row.append(&pull_bar);
    pull_row.append(&pull_cancel_btn);
    pull_card.append(&pull_lbl);
    pull_card.append(&pull_row);
    outer.append(&pull_card);

    // Search + Filter pills
    let filter_row = GtkBox::new(Orientation::Horizontal, 8);
    let search_entry = Entry::new();
    search_entry.set_placeholder_text(Some("Model adı veya yetenek ara (qwen, gemma, görsel)..."));
    search_entry.set_hexpand(true);
    filter_row.append(&search_entry);

    let active_filter = Rc::new(RefCell::new(String::from("all")));
    let filter_btns: Rc<RefCell<Vec<(&'static str, Button)>>> = Rc::new(RefCell::new(Vec::new()));
    for (fid, flabel) in [
        ("all", "Tümü"),
        ("installed", "İndirilenler"),
        ("vision", "Görsel"),
        ("thinking", "Düşünme"),
        ("turkish", "Türkçe"),
    ] {
        let fb = Button::with_label(flabel);
        fb.add_css_class("studio-secondary-btn");
        if fid == "all" {
            fb.add_css_class("studio-pill-selected");
        }
        filter_row.append(&fb);
        filter_btns.borrow_mut().push((fid, fb));
    }
    outer.append(&filter_row);

    // 2-Column Model Cards Grid
    let cards_grid = Grid::new();
    cards_grid.set_row_spacing(12);
    cards_grid.set_column_spacing(12);
    cards_grid.set_column_homogeneous(true);
    outer.append(&cards_grid);

    scroll.set_child(Some(&outer));

    {
        let cancel = local_pull_cancel.clone();
        pull_cancel_btn.connect_clicked(move |_| {
            cancel.store(true, Ordering::Relaxed);
        });
    }

    let refresh_slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));

    // Engine install / start button
    {
        let cl = fluid_cloud.clone();
        let btn_c = eng_btn.clone();
        let badge_c = eng_badge.clone();
        let desc_c = eng_desc.clone();
        let ref_slot = refresh_slot.clone();
        let on_ch = on_state_changed.clone();
        let canc_eng = local_pull_cancel.clone();
        eng_btn.connect_clicked(move |_| {
            let base = SolarConfig::load().omnibar.effective_ai_base_url();
            let base_url = if base.is_empty() || !base.starts_with("http") {
                "http://127.0.0.1:11434".to_string()
            } else {
                base
            };
            btn_c.set_sensitive(false);
            if find_ollama_binary().is_some() {
                badge_c.set_text("Başlatılıyor...");
                let (tx, rx) = async_channel::bounded::<Result<(), String>>(1);
                std::thread::spawn(move || {
                    let _ = tx.send_blocking(ensure_ollama_serving(&base_url));
                });
                let b2 = btn_c.clone();
                let bg2 = badge_c.clone();
                let d2 = desc_c.clone();
                let cl2 = cl.clone();
                let rs = ref_slot.clone();
                let oc = on_ch.clone();
                glib::spawn_future_local(async move {
                    if let Ok(res) = rx.recv().await {
                        b2.set_sensitive(true);
                        match res {
                            Ok(()) => {
                                bg2.set_text("Hazır · 127.0.0.1:11434");
                                d2.set_text("Yerel motor aktif ve model indirmeye hazır.");
                                cl2.pulse("Ollama başlatıldı", FluidCloudTone::Success, false);
                                if let Some(ref f) = *rs.borrow() {
                                    f();
                                }
                                oc();
                            }
                            Err(e) => {
                                cl2.pulse(&e, FluidCloudTone::Warning, false);
                            }
                        }
                    }
                });
            } else {
                badge_c.set_text("Kuruluyor...");
                canc_eng.store(false, Ordering::Relaxed);
                let c_bg = canc_eng.clone();
                let (tx, rx) = async_channel::bounded::<Result<String, String>>(1);
                std::thread::spawn(move || {
                    let res = install_userspace_ollama(&c_bg, |_| {}).map(|p| {
                        let _ = ensure_ollama_serving(&base_url);
                        p.to_string_lossy().to_string()
                    });
                    let _ = tx.send_blocking(res);
                });
                let b2 = btn_c.clone();
                let bg2 = badge_c.clone();
                let cl2 = cl.clone();
                let rs = ref_slot.clone();
                let oc = on_ch.clone();
                glib::spawn_future_local(async move {
                    if let Ok(res) = rx.recv().await {
                        b2.set_sensitive(true);
                        match res {
                            Ok(_) => {
                                bg2.set_text("Hazır · 127.0.0.1:11434");
                                cl2.pulse("Yerel Ollama motoru kuruldu", FluidCloudTone::Success, false);
                                if let Some(ref f) = *rs.borrow() {
                                    f();
                                }
                                oc();
                            }
                            Err(e) => {
                                bg2.set_text("Kurulum başarısız");
                                cl2.pulse(&e, FluidCloudTone::Warning, false);
                            }
                        }
                    }
                });
            }
        });
    }

    let refresh: Rc<dyn Fn()> = {
        let hw_l = hw_info_lbl.clone();
        let disk_l = disk_summary_lbl.clone();
        let e_badge = eng_badge.clone();
        let e_desc = eng_desc.clone();
        let e_btn = eng_btn.clone();
        let grid = cards_grid.clone();
        let search_e = search_entry.clone();
        let f_rc = active_filter.clone();
        let p_card = pull_card.clone();
        let p_lbl = pull_lbl.clone();
        let p_bar = pull_bar.clone();
        let p_cancel = local_pull_cancel.clone();
        let cl = fluid_cloud.clone();
        let on_ch = on_state_changed.clone();
        let rs_in = refresh_slot.clone();

        Rc::new(move || {
            let hw = HardwareProfile::probe();
            hw_l.set_text(&hw.summary_tr());
            let base_url = "http://127.0.0.1:11434";
            let serving = is_ollama_serving(base_url);
            let installed_bin = find_ollama_binary().is_some();
            if serving {
                e_badge.set_text("Hazır · 127.0.0.1:11434");
                e_desc.set_text("Yerel çıkarım motoru aktif ve çevrimdışı çalışmaya hazır.");
                e_btn.set_visible(false);
            } else if installed_bin {
                e_badge.set_text("Kurulu · Kapalı");
                e_desc.set_text("Ollama kurulu ancak servis şu an durdurulmuş.");
                e_btn.set_label("Motoru Başlat");
                e_btn.set_visible(true);
            } else {
                e_badge.set_text("Kurulu değil");
                e_desc.set_text("Kullanıcı dizinine sudo gerektirmeden indirilir (~/.local/bin).");
                e_btn.set_label("Motoru Kur");
                e_btn.set_visible(true);
            }

            let installed_models = probe_ollama_models(base_url).unwrap_or_default();
            let cfg = SolarConfig::load();
            let active_model = cfg.omnibar.effective_ai_model();
            let active_is_ollama = cfg.omnibar.ai_provider == BlazeAiProvider::Ollama;

            let mut installed_cnt = 0usize;
            for tier in LOCAL_MODEL_TIERS {
                if installed_models
                    .iter()
                    .any(|m| m == tier.primary_tag || m.starts_with(tier.primary_tag))
                {
                    installed_cnt += 1;
                }
            }
            disk_l.set_text(&format!(
                "{} kurulu · {} toplam Ollama etiketi",
                installed_cnt,
                installed_models.len()
            ));

            while let Some(child) = grid.first_child() {
                grid.remove(&child);
            }

            let q = search_e.text().to_string().to_lowercase();
            let flt = f_rc.borrow().clone();
            let mut col_idx = 0i32;
            let mut row_idx = 0i32;

            for tier in LOCAL_MODEL_TIERS {
                let is_installed = installed_models
                    .iter()
                    .any(|m| m == tier.primary_tag || m.starts_with(tier.primary_tag));
                let is_active = active_is_ollama
                    && (active_model == tier.primary_tag || active_model.starts_with(tier.primary_tag));
                let is_rec = hw.recommended_tier_id == tier.tier_id;

                if flt == "installed" && !is_installed {
                    continue;
                }
                if flt == "vision" && !tier.supports_vision {
                    continue;
                }
                if flt == "thinking" && !tier.supports_thinking {
                    continue;
                }
                if !q.is_empty() {
                    let hay = format!(
                        "{} {} {} {}",
                        tier.label_tr, tier.primary_tag, tier.desc_tr, tier.size_hint
                    )
                    .to_lowercase();
                    if !hay.contains(&q) {
                        continue;
                    }
                }

                let card = GtkBox::new(Orientation::Vertical, 10);
                card.add_css_class("studio-card");

                let top_r = GtkBox::new(Orientation::Horizontal, 8);
                let title_col = GtkBox::new(Orientation::Vertical, 2);
                title_col.set_hexpand(true);
                let t_lbl = Label::new(Some(tier.label_tr));
                t_lbl.add_css_class("studio-card-title");
                t_lbl.set_halign(gtk4::Align::Start);
                let tag_lbl = Label::new(Some(&format!(
                    "{} · {} · En az {} GB RAM",
                    tier.primary_tag, tier.size_hint, tier.min_ram_gb
                )));
                tag_lbl.add_css_class("studio-kbd-hint");
                tag_lbl.set_halign(gtk4::Align::Start);
                title_col.append(&t_lbl);
                title_col.append(&tag_lbl);
                top_r.append(&title_col);

                if is_active {
                    let b = Label::new(Some("Aktif"));
                    b.add_css_class("blazeai-local-rec-badge");
                    b.set_valign(gtk4::Align::Start);
                    top_r.append(&b);
                } else if is_rec {
                    let b = Label::new(Some("Donanımına Önerilen"));
                    b.add_css_class("blazeai-local-rec-badge");
                    b.set_valign(gtk4::Align::Start);
                    top_r.append(&b);
                }
                card.append(&top_r);

                let desc = Label::new(Some(tier.desc_tr));
                desc.add_css_class("studio-view-sub");
                desc.set_halign(gtk4::Align::Start);
                desc.set_wrap(true);
                desc.set_xalign(0.0);
                desc.set_vexpand(true);
                card.append(&desc);

                let caps_row = GtkBox::new(Orientation::Horizontal, 6);
                if tier.supports_vision {
                    let c = Label::new(Some("Görsel"));
                    c.add_css_class("result-badge");
                    caps_row.append(&c);
                }
                if tier.supports_thinking {
                    let c = Label::new(Some("Düşünme"));
                    c.add_css_class("result-badge");
                    caps_row.append(&c);
                }
                let tr_b = Label::new(Some("Türkçe"));
                tr_b.add_css_class("result-badge");
                caps_row.append(&tr_b);
                card.append(&caps_row);

                let act_row = GtkBox::new(Orientation::Horizontal, 8);
                if is_installed {
                    let use_btn = Button::with_label(if is_active {
                        "Aktif Model"
                    } else {
                        "Aktif Et"
                    });
                    use_btn.add_css_class(if is_active {
                        "studio-secondary-btn"
                    } else {
                        "studio-accent-btn"
                    });
                    use_btn.set_hexpand(true);
                    let tag_u = tier.primary_tag.to_string();
                    let on_u = on_ch.clone();
                    let rs_u = rs_in.clone();
                    let cl_u = cl.clone();
                    use_btn.connect_clicked(move |_| {
                        let _ = SolarConfig::update(|c| {
                            c.omnibar.ai_provider = BlazeAiProvider::Ollama;
                            c.omnibar.ai_model = tag_u.clone();
                        });
                        cl_u.pulse(&format!("Yerel model aktif: {}", tag_u), FluidCloudTone::Success, false);
                        on_u();
                        if let Some(ref f) = *rs_u.borrow() {
                            f();
                        }
                    });
                    act_row.append(&use_btn);

                    let del_btn = Button::with_label("Sil");
                    del_btn.add_css_class("danger-btn");
                    let tag_d = tier.primary_tag.to_string();
                    let on_d = on_ch.clone();
                    let rs_d = rs_in.clone();
                    let cl_d = cl.clone();
                    del_btn.connect_clicked(move |_| {
                        match delete_ollama_model("http://127.0.0.1:11434", &tag_d) {
                            Ok(()) => {
                                cl_d.pulse("Yerel model silindi", FluidCloudTone::Info, false);
                                on_d();
                                if let Some(ref f) = *rs_d.borrow() {
                                    f();
                                }
                            }
                            Err(e) => cl_d.pulse(&e, FluidCloudTone::Warning, false),
                        }
                    });
                    act_row.append(&del_btn);
                } else {
                    let dl_btn = Button::with_label(&format!("İndir ({})", tier.size_hint));
                    dl_btn.add_css_class("studio-secondary-btn");
                    dl_btn.set_hexpand(true);
                    let tag_dl = tier.primary_tag.to_string();
                    let pc = p_card.clone();
                    let pl = p_lbl.clone();
                    let pb = p_bar.clone();
                    let pcanc = p_cancel.clone();
                    let cl_dl = cl.clone();
                    let on_dl = on_ch.clone();
                    let rs_dl = rs_in.clone();
                    dl_btn.connect_clicked(move |_| {
                        pcanc.store(false, Ordering::Relaxed);
                        pc.set_visible(true);
                        pl.set_text(&format!("{} hazırlanıyor...", tag_dl));
                        pb.set_fraction(0.02);
                        let (tx, rx) = async_channel::unbounded::<Result<PullProgress, String>>();
                        let tag_bg = tag_dl.clone();
                        let canc_bg = pcanc.clone();
                        std::thread::spawn(move || {
                            if find_ollama_binary().is_none() {
                                let _ = tx.send_blocking(Ok(PullProgress {
                                    status: "Yerel Ollama motoru kuruluyor...".to_string(),
                                    completed: 0,
                                    total: 0,
                                    fraction: Some(0.05),
                                    done: false,
                                    error: None,
                                }));
                                if let Err(e) = install_userspace_ollama(&canc_bg, |_| {}) {
                                    let _ = tx.send_blocking(Err(e));
                                    return;
                                }
                            }
                            if let Err(e) = ensure_ollama_serving("http://127.0.0.1:11434") {
                                let _ = tx.send_blocking(Err(e));
                                return;
                            }
                            let tx_p = tx.clone();
                            let res = pull_ollama_model(
                                "http://127.0.0.1:11434",
                                &tag_bg,
                                &canc_bg,
                                |prog| {
                                    let _ = tx_p.send_blocking(Ok(prog));
                                },
                            );
                            if let Err(e) = res {
                                let _ = tx.send_blocking(Err(e));
                            }
                        });
                        let pc2 = pc.clone();
                        let pl2 = pl.clone();
                        let pb2 = pb.clone();
                        let cl2 = cl_dl.clone();
                        let on2 = on_dl.clone();
                        let rs2 = rs_dl.clone();
                        let tag_done = tag_dl.clone();
                        glib::spawn_future_local(async move {
                            while let Ok(ev) = rx.recv().await {
                                match ev {
                                    Ok(prog) => {
                                        pl2.set_text(&format!("{}: {}", tag_done, prog.status));
                                        let frac = prog.fraction.unwrap_or(0.1).clamp(0.0, 1.0);
                                        pb2.set_fraction(frac);
                                        pb2.set_text(Some(&format!(
                                            "%{}",
                                            (frac * 100.0).round() as i32
                                        )));
                                        if prog.done {
                                            pc2.set_visible(false);
                                            let _ = SolarConfig::update(|c| {
                                                c.omnibar.ai_provider = BlazeAiProvider::Ollama;
                                                c.omnibar.ai_model = tag_done.clone();
                                            });
                                            cl2.pulse(
                                                &format!("{} indirildi ve aktif edildi", tag_done),
                                                FluidCloudTone::Success,
                                                false,
                                            );
                                            on2();
                                            if let Some(ref f) = *rs2.borrow() {
                                                f();
                                            }
                                            break;
                                        }
                                    }
                                    Err(err) => {
                                        pc2.set_visible(false);
                                        cl2.pulse(&err, FluidCloudTone::Warning, false);
                                        break;
                                    }
                                }
                            }
                        });
                    });
                    act_row.append(&dl_btn);
                }
                card.append(&act_row);

                grid.attach(&card, col_idx, row_idx, 1, 1);
                col_idx += 1;
                if col_idx >= 2 {
                    col_idx = 0;
                    row_idx += 1;
                }
            }
        })
    };

    *refresh_slot.borrow_mut() = Some(refresh.clone());

    {
        let reb = refresh.clone();
        search_entry.connect_changed(move |_| reb());
    }
    for (fid, fb) in filter_btns.borrow().iter() {
        let fid_s = (*fid).to_string();
        let f_rc = active_filter.clone();
        let all_btns = filter_btns.clone();
        let reb = refresh.clone();
        fb.connect_clicked(move |_| {
            *f_rc.borrow_mut() = fid_s.clone();
            for (id_i, b_i) in all_btns.borrow().iter() {
                if *id_i == fid_s {
                    b_i.add_css_class("studio-pill-selected");
                } else {
                    b_i.remove_css_class("studio-pill-selected");
                }
            }
            reb();
        });
    }

    (scroll, refresh)
}

// ==============================================================================
// VIEW 3: API & PROVIDERS VIEW (API & Sağlayıcılar — Full Studio Page)
// ==============================================================================

pub fn build_studio_providers_view(
    fluid_cloud: FluidCloud,
    on_state_changed: Rc<dyn Fn()>,
) -> (ScrolledWindow, Rc<dyn Fn()>) {
    let scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .propagate_natural_width(false)
        .propagate_natural_height(false)
        .hexpand(true)
        .vexpand(true)
        .build();

    let outer = GtkBox::new(Orientation::Vertical, 16);
    outer.set_margin_top(12);
    outer.set_margin_bottom(24);
    outer.set_margin_start(14);
    outer.set_margin_end(14);

    let title = Label::new(Some("API & Sağlayıcılar"));
    title.add_css_class("studio-view-title");
    title.set_halign(gtk4::Align::Start);
    let sub = Label::new(Some(
        "Google Gemini, OpenAI, Anthropic veya yerel Ollama / OpenAI-uyumlu uç noktaları 0600 yerel kasa ile yapılandırın.",
    ));
    sub.add_css_class("studio-view-sub");
    sub.set_halign(gtk4::Align::Start);
    sub.set_wrap(true);
    sub.set_xalign(0.0);
    outer.append(&title);
    outer.append(&sub);

    let split = GtkBox::new(Orientation::Horizontal, 16);
    split.set_vexpand(true);

    let rail = GtkBox::new(Orientation::Vertical, 8);
    rail.set_size_request(264, -1);
    split.append(&rail);

    let detail_card = GtkBox::new(Orientation::Vertical, 14);
    detail_card.add_css_class("studio-card");
    detail_card.set_hexpand(true);
    detail_card.set_valign(gtk4::Align::Start);
    split.append(&detail_card);

    outer.append(&split);
    scroll.set_child(Some(&outer));

    let selected_prov = Rc::new(Cell::new(SolarConfig::load().omnibar.ai_provider));
    let refresh_slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));

    let refresh: Rc<dyn Fn()> = {
        let rail_c = rail.clone();
        let card_c = detail_card.clone();
        let sel_p = selected_prov.clone();
        let cl = fluid_cloud.clone();
        let on_ch = on_state_changed.clone();
        let rs_in = refresh_slot.clone();

        Rc::new(move || {
            let cfg = SolarConfig::load();
            let secrets = BlazeAiSecrets::load();
            let current_sel = sel_p.get();

            while let Some(ch) = rail_c.first_child() {
                rail_c.remove(&ch);
            }
            for prov in BlazeAiProvider::ALL {
                let is_sel = prov == current_sel;
                let ready = if prov == BlazeAiProvider::Ollama {
                    is_ollama_serving("http://127.0.0.1:11434")
                } else {
                    secrets.has_key_for(prov)
                };
                let btn = Button::new();
                btn.add_css_class("studio-card-selectable");
                if is_sel {
                    btn.add_css_class("studio-card-active");
                }
                let col = GtkBox::new(Orientation::Vertical, 4);
                let top = GtkBox::new(Orientation::Horizontal, 8);
                let name = Label::new(Some(prov.display_name()));
                name.add_css_class("blazeai-msg-speaker");
                name.set_hexpand(true);
                name.set_halign(gtk4::Align::Start);
                let st = Label::new(Some(if ready { "Hazır" } else { "Pasif" }));
                st.add_css_class("studio-kbd-hint");
                top.append(&name);
                top.append(&st);
                let desc_txt = match prov {
                    BlazeAiProvider::Gemini => "Yüksek bağlamlı çok modlu bulut modelleri",
                    BlazeAiProvider::OpenAi => "GPT serisi ve akıl yürütme modelleri",
                    BlazeAiProvider::Anthropic => "Kod üretimi ve uzun doküman analizi",
                    BlazeAiProvider::Ollama => "Tamamen çevrimdışı yerel HTTP çalışma zamanı",
                    BlazeAiProvider::OpenAiCompatible => "LM Studio, vLLM, llama.cpp veya OpenRouter",
                };
                let dl = Label::new(Some(desc_txt));
                dl.add_css_class("companion-opt-lbl");
                dl.set_halign(gtk4::Align::Start);
                dl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                col.append(&top);
                col.append(&dl);
                btn.set_child(Some(&col));

                let sp = sel_p.clone();
                let rs = rs_in.clone();
                btn.connect_clicked(move |_| {
                    sp.set(prov);
                    if let Some(ref f) = *rs.borrow() {
                        f();
                    }
                });
                rail_c.append(&btn);
            }

            while let Some(ch) = card_c.first_child() {
                card_c.remove(&ch);
            }

            let d_hdr = GtkBox::new(Orientation::Horizontal, 8);
            let d_title = Label::new(Some(current_sel.display_name()));
            d_title.add_css_class("studio-card-title");
            d_title.set_hexpand(true);
            d_title.set_halign(gtk4::Align::Start);
            d_hdr.append(&d_title);
            if cfg.omnibar.ai_provider == current_sel {
                let act_b = Label::new(Some("Aktif Sağlayıcı"));
                act_b.add_css_class("blazeai-local-rec-badge");
                d_hdr.append(&act_b);
            }
            card_c.append(&d_hdr);

            let m_lbl = Label::new(Some("Model adı"));
            m_lbl.add_css_class("studio-sidebar-heading");
            m_lbl.set_halign(gtk4::Align::Start);
            card_c.append(&m_lbl);

            let m_entry = Entry::new();
            let initial_model = if cfg.omnibar.ai_provider == current_sel {
                cfg.omnibar.effective_ai_model()
            } else {
                current_sel.default_model().to_string()
            };
            m_entry.set_text(&initial_model);
            card_c.append(&m_entry);

            // Curated quick model chips
            let chips_row = GtkBox::new(Orientation::Horizontal, 6);
            for model_id in curated_models_for_provider(current_sel).iter().take(4) {
                let mb = Button::with_label(model_id);
                mb.add_css_class("studio-secondary-btn");
                if *model_id == initial_model {
                    mb.add_css_class("studio-pill-selected");
                }
                let me = m_entry.clone();
                let mid = (*model_id).to_string();
                mb.connect_clicked(move |_| {
                    me.set_text(&mid);
                });
                chips_row.append(&mb);
            }
            card_c.append(&chips_row);

            let u_lbl = Label::new(Some("Özel API veya Ollama adresi"));
            u_lbl.add_css_class("studio-sidebar-heading");
            u_lbl.set_halign(gtk4::Align::Start);
            card_c.append(&u_lbl);

            let u_entry = Entry::new();
            let init_url = if cfg.omnibar.ai_provider == current_sel
                && !cfg.omnibar.ai_custom_base_url.trim().is_empty()
            {
                cfg.omnibar.ai_custom_base_url.clone()
            } else {
                current_sel.default_base_url().to_string()
            };
            u_entry.set_text(&init_url);
            u_entry.set_placeholder_text(Some("https://... veya http://127.0.0.1:11434"));
            card_c.append(&u_entry);

            let k_entry = PasswordEntry::builder()
                .placeholder_text("API anahtarınızı girin (0600 yerel kasa)")
                .show_peek_icon(true)
                .build();
            if current_sel.requires_api_key() {
                let k_lbl = Label::new(Some("API Anahtarı (0600 yerel kasa · diskte korumalı)"));
                k_lbl.add_css_class("studio-sidebar-heading");
                k_lbl.set_halign(gtk4::Align::Start);
                card_c.append(&k_lbl);
                k_entry.set_text(secrets.key_for(current_sel));
                card_c.append(&k_entry);
            }

            let status_lbl = Label::new(Some(""));
            status_lbl.add_css_class("studio-view-sub");
            status_lbl.set_halign(gtk4::Align::Start);
            status_lbl.set_wrap(true);
            status_lbl.set_xalign(0.0);
            card_c.append(&status_lbl);

            let foot_row = GtkBox::new(Orientation::Horizontal, 8);
            let probe_btn = Button::with_label("Modelleri Test Et / Listele");
            probe_btn.add_css_class("studio-secondary-btn");
            let save_btn = Button::with_label("Kaydet ve Aktif Yap");
            save_btn.add_css_class("studio-accent-btn");
            let spc = GtkBox::new(Orientation::Horizontal, 0);
            spc.set_hexpand(true);
            foot_row.append(&probe_btn);
            foot_row.append(&spc);
            foot_row.append(&save_btn);
            card_c.append(&foot_row);

            {
                let ke = k_entry.clone();
                let ue = u_entry.clone();
                let sl = status_lbl.clone();
                probe_btn.connect_clicked(move |_| {
                    let key = ke.text().to_string();
                    let url = ue.text().to_string();
                    sl.set_text("Sağlayıcıdan desteklenen modeller sorgulanıyor...");
                    let (tx, rx) = async_channel::bounded::<Result<Vec<String>, String>>(1);
                    std::thread::spawn(move || {
                        let _ = tx.send_blocking(probe_provider_models(current_sel, &key, &url));
                    });
                    let sl2 = sl.clone();
                    glib::spawn_future_local(async move {
                        if let Ok(res) = rx.recv().await {
                            match res {
                                Ok(models) if !models.is_empty() => {
                                    sl2.set_text(&format!(
                                        "{} model doğrulandı: {}",
                                        models.len(),
                                        models.iter().take(5).cloned().collect::<Vec<_>>().join(", ")
                                    ));
                                }
                                Ok(_) => sl2.set_text("Bağlantı başarılı; model listesi boş döndü."),
                                Err(err) => sl2.set_text(&format!("Doğrulama hatası: {}", err)),
                            }
                        }
                    });
                });
            }

            {
                let me = m_entry.clone();
                let ue = u_entry.clone();
                let ke = k_entry.clone();
                let sl = status_lbl.clone();
                let cl_s = cl.clone();
                let on_s = on_ch.clone();
                let rs_s = rs_in.clone();
                save_btn.connect_clicked(move |_| {
                    let model_val = me.text().trim().to_string();
                    let url_val = ue.text().trim().to_string();
                    if !url_val.is_empty() {
                        if let Err(err) = validate_http_url(&url_val) {
                            sl.set_text(&format!("Geçersiz adres: {}", err));
                            return;
                        }
                    }
                    if current_sel.requires_api_key() {
                        let mut sec = BlazeAiSecrets::load();
                        sec.set_key_for(current_sel, ke.text().trim());
                        let _ = sec.save();
                    }
                    let _ = SolarConfig::update(|c| {
                        c.omnibar.ai_provider = current_sel;
                        c.omnibar.ai_model = if model_val.is_empty() {
                            current_sel.default_model().to_string()
                        } else {
                            model_val.clone()
                        };
                        c.omnibar.ai_custom_base_url = url_val.clone();
                    });
                    sl.set_text(&format!(
                        "{} ({}) kaydedildi ve aktif edildi.",
                        current_sel.display_name(),
                        if model_val.is_empty() {
                            current_sel.default_model()
                        } else {
                            &model_val
                        }
                    ));
                    cl_s.pulse("Sağlayıcı kaydedildi", FluidCloudTone::Success, false);
                    on_s();
                    if let Some(ref f) = *rs_s.borrow() {
                        f();
                    }
                });
            }
        })
    };

    *refresh_slot.borrow_mut() = Some(refresh.clone());
    (scroll, refresh)
}

// ==============================================================================
// VIEW 4: USAGE VIEW (Kullanım — Real Local Metrics + 52-Week Cairo Heatmap)
// ==============================================================================

pub fn build_studio_usage_view(
    store_rc: Rc<RefCell<LocalMemoryStore>>,
) -> (ScrolledWindow, Rc<dyn Fn()>) {
    let scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .propagate_natural_width(false)
        .propagate_natural_height(false)
        .hexpand(true)
        .vexpand(true)
        .build();

    let outer = GtkBox::new(Orientation::Vertical, 16);
    outer.set_margin_top(12);
    outer.set_margin_bottom(24);
    outer.set_margin_start(14);
    outer.set_margin_end(14);
    scroll.set_child(Some(&outer));

    let refresh: Rc<dyn Fn()> = {
        let out_c = outer.clone();
        let st_c = store_rc.clone();
        Rc::new(move || {
            while let Some(ch) = out_c.first_child() {
                out_c.remove(&ch);
            }
            let cfg = SolarConfig::load();
            let secrets = BlazeAiSecrets::load();
            let installed_local = probe_ollama_models("http://127.0.0.1:11434")
                .map(|v| v.len())
                .unwrap_or(0);
            let snap = compute_local_usage_snapshot(
                &st_c.borrow(),
                &cfg.omnibar,
                &secrets,
                installed_local,
            );

            let title = Label::new(Some("Kullanım"));
            title.add_css_class("studio-view-title");
            title.set_halign(gtk4::Align::Start);
            let sub = Label::new(Some(
                "Yerel BlazeAI oturum arşivinizden hesaplanan canlı kullanım ve 52 haftalık aktivite özeti",
            ));
            sub.add_css_class("studio-view-sub");
            sub.set_halign(gtk4::Align::Start);
            out_c.append(&title);
            out_c.append(&sub);

            // 4 KPI Cards
            let kpi_grid = Grid::new();
            kpi_grid.set_column_spacing(12);
            kpi_grid.set_column_homogeneous(true);
            for (idx, (val, label)) in [
                (snap.project_count.to_string(), "Projeler"),
                (snap.installed_local_models.to_string(), "Yerel Modeller"),
                (snap.configured_providers.to_string(), "Hazır Sağlayıcılar"),
                (snap.total_sessions.to_string(), "Kayıtlı Oturum"),
            ]
            .iter()
            .enumerate()
            {
                let c = GtkBox::new(Orientation::Vertical, 12);
                c.add_css_class("studio-card");
                let vl = Label::new(Some(val));
                vl.add_css_class("studio-kpi-value");
                vl.set_halign(gtk4::Align::Start);
                let ll = Label::new(Some(label));
                ll.add_css_class("studio-view-sub");
                ll.set_halign(gtk4::Align::Start);
                c.append(&vl);
                c.append(&ll);
                kpi_grid.attach(&c, idx as i32, 0, 1, 1);
            }
            out_c.append(&kpi_grid);

            // 2 Rolling Activity Cards
            let win_grid = Grid::new();
            win_grid.set_column_spacing(12);
            win_grid.set_column_homogeneous(true);
            let pct_5h = ((snap.last_5h_messages as f64) / 40.0).clamp(0.0, 1.0);
            let pct_7d = ((snap.last_7d_messages as f64) / 250.0).clamp(0.0, 1.0);
            for (idx, (hdr_t, hdr_sub, pct, foot_l, foot_r)) in [
                (
                    "Mevcut oturum penceresi",
                    "Son 5 saatlik kayan aktivite",
                    pct_5h,
                    format!("{} mesaj işlendi", snap.last_5h_messages),
                    "Bulut & Yerel Karma".to_string(),
                ),
                (
                    "Haftalık aktivite",
                    "Son 7 gündeki tüm oturumlar",
                    pct_7d,
                    format!("{} mesaj · {} toplam", snap.last_7d_messages, snap.total_messages),
                    "Yerel Arşiv Verisi".to_string(),
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let card = GtkBox::new(Orientation::Vertical, 12);
                card.add_css_class("studio-card");
                let top = GtkBox::new(Orientation::Horizontal, 8);
                let left = GtkBox::new(Orientation::Vertical, 2);
                left.set_hexpand(true);
                let ht = Label::new(Some(hdr_t));
                ht.add_css_class("studio-card-title");
                ht.set_halign(gtk4::Align::Start);
                let hs = Label::new(Some(hdr_sub));
                hs.add_css_class("studio-kbd-hint");
                hs.set_halign(gtk4::Align::Start);
                left.append(&ht);
                left.append(&hs);
                let pct_lbl = Label::new(Some(&format!("%{}", (pct * 100.0).round() as u32)));
                pct_lbl.add_css_class("studio-kpi-accent");
                top.append(&left);
                top.append(&pct_lbl);
                card.append(&top);

                let bar = ProgressBar::new();
                bar.set_fraction(pct.max(0.02));
                card.append(&bar);

                let foot = GtkBox::new(Orientation::Horizontal, 8);
                let fl = Label::new(Some(&foot_l));
                fl.add_css_class("studio-kbd-hint");
                fl.set_hexpand(true);
                fl.set_halign(gtk4::Align::Start);
                let fr = Label::new(Some(&foot_r));
                fr.add_css_class("studio-kbd-hint");
                foot.append(&fl);
                foot.append(&fr);
                card.append(&foot);

                win_grid.attach(&card, idx as i32, 0, 1, 1);
            }
            out_c.append(&win_grid);

            // 52-Week Cairo Heatmap Card
            let heat_card = GtkBox::new(Orientation::Vertical, 12);
            heat_card.add_css_class("studio-card");

            let h_top = GtkBox::new(Orientation::Horizontal, 12);
            let h_left = GtkBox::new(Orientation::Vertical, 2);
            h_left.set_hexpand(true);
            let h_title = Label::new(Some("Token Aktivitesi"));
            h_title.add_css_class("studio-card-title");
            h_title.set_halign(gtk4::Align::Start);
            let h_sub = Label::new(Some("Son 52 haftalık günlük yerel sohbet aktivite haritası"));
            h_sub.add_css_class("studio-kbd-hint");
            h_sub.set_halign(gtk4::Align::Start);
            h_left.append(&h_title);
            h_left.append(&h_sub);
            h_top.append(&h_left);

            for (lbl_t, val_t) in [
                ("Girdi Token", format_compact_tokens(snap.input_tokens_est)),
                ("Çıktı Token", format_compact_tokens(snap.output_tokens_est)),
                (
                    "Toplam Token",
                    format_compact_tokens(snap.input_tokens_est + snap.output_tokens_est),
                ),
            ] {
                let col = GtkBox::new(Orientation::Vertical, 2);
                let l1 = Label::new(Some(lbl_t));
                l1.add_css_class("studio-kbd-hint");
                l1.set_halign(gtk4::Align::End);
                let l2 = Label::new(Some(&val_t));
                l2.add_css_class("studio-card-title");
                l2.set_halign(gtk4::Align::End);
                col.append(&l1);
                col.append(&l2);
                h_top.append(&col);
            }
            heat_card.append(&h_top);

            let hover_lbl = Label::new(Some("Detay görmek için bir gün hücresinin üzerine gelin"));
            hover_lbl.add_css_class("studio-kbd-hint");
            hover_lbl.set_halign(gtk4::Align::End);

            let canvas = build_usage_heatmap_canvas(
                Rc::new(snap.heatmap),
                cfg.omnibar.studio_theme.accent_hex.clone(),
                hover_lbl.clone(),
            );
            heat_card.append(&canvas);
            heat_card.append(&hover_lbl);
            out_c.append(&heat_card);
        })
    };

    (scroll, refresh)
}

// ==============================================================================
// VIEW 5: THEME STUDIO VIEW (Tema Stüdyosu — Live GTK4 CSS + Rust/JSON Export)
// ==============================================================================

pub fn build_studio_theme_view(
    css_mgr: LiveStudioCssManager,
    fluid_cloud: FluidCloud,
    on_theme_changed: Rc<dyn Fn()>,
) -> (ScrolledWindow, Rc<dyn Fn()>) {
    let scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .propagate_natural_width(false)
        .propagate_natural_height(false)
        .hexpand(true)
        .vexpand(true)
        .build();

    let outer = GtkBox::new(Orientation::Vertical, 16);
    outer.set_margin_top(12);
    outer.set_margin_bottom(24);
    outer.set_margin_start(14);
    outer.set_margin_end(14);
    scroll.set_child(Some(&outer));

    let export_tab = Rc::new(RefCell::new(String::from("gtk4")));
    let refresh_slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));

    let refresh: Rc<dyn Fn()> = {
        let out_c = outer.clone();
        let css_c = css_mgr.clone();
        let cl = fluid_cloud.clone();
        let on_th = on_theme_changed.clone();
        let exp_tab = export_tab.clone();
        let rs_in = refresh_slot.clone();

        Rc::new(move || {
            while let Some(ch) = out_c.first_child() {
                out_c.remove(&ch);
            }
            let theme_cfg = SolarConfig::load().omnibar.studio_theme;

            // Header + Reset button
            let hdr = GtkBox::new(Orientation::Horizontal, 12);
            let hcol = GtkBox::new(Orientation::Vertical, 4);
            hcol.set_hexpand(true);
            let t = Label::new(Some("Tema Stüdyosu & Rust Dışa Aktarım"));
            t.add_css_class("studio-view-title");
            t.set_halign(gtk4::Align::Start);
            let s = Label::new(Some(
                "Karanlık yüzey paletini, vurgu rengini, köşe yuvarlaklığını ve kenarlık kontrastını canlı özelleştirin.",
            ));
            s.add_css_class("studio-view-sub");
            s.set_halign(gtk4::Align::Start);
            s.set_wrap(true);
            s.set_xalign(0.0);
            hcol.append(&t);
            hcol.append(&s);
            hdr.append(&hcol);

            let reset_btn = Button::with_label("Varsayılana Dön");
            reset_btn.add_css_class("studio-secondary-btn");
            reset_btn.set_valign(gtk4::Align::End);
            {
                let css_r = css_c.clone();
                let on_r = on_th.clone();
                let rs_r = rs_in.clone();
                let cl_r = cl.clone();
                reset_btn.connect_clicked(move |_| {
                    let def = StudioThemeConfig::default();
                    let _ = SolarConfig::update(|c| {
                        c.omnibar.studio_theme = def.clone();
                    });
                    css_r.apply(&def);
                    on_r();
                    cl_r.pulse("Varsayılan Obsidian tema yüklendi", FluidCloudTone::Info, false);
                    if let Some(ref f) = *rs_r.borrow() {
                        f();
                    }
                });
            }
            hdr.append(&reset_btn);
            out_c.append(&hdr);

            let main_split = GtkBox::new(Orientation::Horizontal, 16);
            let left_col = GtkBox::new(Orientation::Vertical, 14);
            left_col.set_hexpand(true);

            // 1. Dark Surface Presets Card
            let pal_card = GtkBox::new(Orientation::Vertical, 10);
            pal_card.add_css_class("studio-card");
            let pal_t = Label::new(Some("Karanlık Yüzey Paleti"));
            pal_t.add_css_class("studio-card-title");
            pal_t.set_halign(gtk4::Align::Start);
            pal_card.append(&pal_t);

            let pal_grid = Grid::new();
            pal_grid.set_row_spacing(8);
            pal_grid.set_column_spacing(8);
            pal_grid.set_column_homogeneous(true);
            for (idx, preset) in StudioThemePreset::ALL.iter().enumerate() {
                let p = palette_for_preset(*preset);
                let active = theme_cfg.preset == *preset;
                let btn = Button::new();
                btn.add_css_class("studio-card-selectable");
                if active {
                    btn.add_css_class("studio-card-active");
                }
                let bcol = GtkBox::new(Orientation::Vertical, 4);
                let top = GtkBox::new(Orientation::Horizontal, 6);
                let nl = Label::new(Some(preset.name()));
                nl.add_css_class("blazeai-msg-speaker");
                nl.set_hexpand(true);
                nl.set_halign(gtk4::Align::Start);
                top.append(&nl);
                top.append(&color_swatch_chip(p.canvas, 13, false));
                top.append(&color_swatch_chip(p.shell, 13, false));
                top.append(&color_swatch_chip(p.elevated, 13, false));
                let dl = Label::new(Some(preset.description_tr()));
                dl.add_css_class("companion-opt-lbl");
                dl.set_halign(gtk4::Align::Start);
                dl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                bcol.append(&top);
                bcol.append(&dl);
                btn.set_child(Some(&bcol));

                let chosen = *preset;
                let css_p = css_c.clone();
                let on_p = on_th.clone();
                let rs_p = rs_in.clone();
                btn.connect_clicked(move |_| {
                    let mut next = SolarConfig::load().omnibar.studio_theme;
                    next.preset = chosen;
                    let _ = SolarConfig::update(|c| c.omnibar.studio_theme = next.clone());
                    css_p.apply(&next);
                    on_p();
                    if let Some(ref f) = *rs_p.borrow() {
                        f();
                    }
                });
                pal_grid.attach(&btn, (idx % 2) as i32, (idx / 2) as i32, 1, 1);
            }
            pal_card.append(&pal_grid);
            left_col.append(&pal_card);

            // 2. Accent & Geometry Card
            let acc_card = GtkBox::new(Orientation::Vertical, 12);
            acc_card.add_css_class("studio-card");

            let acc_hdr = GtkBox::new(Orientation::Horizontal, 8);
            let acc_t = Label::new(Some("Vurgu Rengi"));
            acc_t.add_css_class("studio-card-title");
            acc_t.set_hexpand(true);
            acc_t.set_halign(gtk4::Align::Start);
            let acc_hex_lbl = Label::new(Some(&normalize_hex_color(&theme_cfg.accent_hex)));
            acc_hex_lbl.add_css_class("studio-model-readout");
            acc_hdr.append(&acc_t);
            acc_hdr.append(&acc_hex_lbl);
            acc_card.append(&acc_hdr);

            let acc_grid = Grid::new();
            acc_grid.set_row_spacing(6);
            acc_grid.set_column_spacing(6);
            for (idx, sw) in STUDIO_ACCENT_SWATCHES.iter().enumerate() {
                let is_sel = normalize_hex_color(&theme_cfg.accent_hex) == sw.hex;
                let btn = Button::new();
                btn.add_css_class("studio-secondary-btn");
                if is_sel {
                    btn.add_css_class("studio-pill-selected");
                }
                let r = GtkBox::new(Orientation::Horizontal, 6);
                r.append(&color_swatch_chip(sw.hex, 12, true));
                r.append(&Label::new(Some(sw.name_tr)));
                btn.set_child(Some(&r));
                let hex_s = sw.hex.to_string();
                let css_a = css_c.clone();
                let on_a = on_th.clone();
                let rs_a = rs_in.clone();
                btn.connect_clicked(move |_| {
                    let mut next = SolarConfig::load().omnibar.studio_theme;
                    next.accent_hex = hex_s.clone();
                    let _ = SolarConfig::update(|c| c.omnibar.studio_theme = next.clone());
                    css_a.apply(&next);
                    on_a();
                    if let Some(ref f) = *rs_a.borrow() {
                        f();
                    }
                });
                acc_grid.attach(&btn, (idx % 3) as i32, (idx / 3) as i32, 1, 1);
            }
            acc_card.append(&acc_grid);

            let custom_hex_row = GtkBox::new(Orientation::Horizontal, 8);
            let hex_entry = Entry::new();
            hex_entry.set_placeholder_text(Some("Özel hex (#38bdf8)"));
            hex_entry.set_text(&normalize_hex_color(&theme_cfg.accent_hex));
            hex_entry.set_hexpand(true);
            let hex_apply = Button::with_label("Uygula");
            hex_apply.add_css_class("studio-secondary-btn");
            {
                let he = hex_entry.clone();
                let css_h = css_c.clone();
                let on_h = on_th.clone();
                let rs_h = rs_in.clone();
                hex_apply.connect_clicked(move |_| {
                    let norm = normalize_hex_color(&he.text());
                    let mut next = SolarConfig::load().omnibar.studio_theme;
                    next.accent_hex = norm;
                    let _ = SolarConfig::update(|c| c.omnibar.studio_theme = next.clone());
                    css_h.apply(&next);
                    on_h();
                    if let Some(ref f) = *rs_h.borrow() {
                        f();
                    }
                });
            }
            custom_hex_row.append(&hex_entry);
            custom_hex_row.append(&hex_apply);
            acc_card.append(&custom_hex_row);

            acc_card.append(&Separator::new(Orientation::Horizontal));

            // Radius & Density row
            let geom_row = GtkBox::new(Orientation::Horizontal, 16);
            let rad_col = GtkBox::new(Orientation::Vertical, 6);
            let rad_l = Label::new(Some("Köşe Yuvarlaklığı"));
            rad_l.add_css_class("studio-sidebar-heading");
            rad_l.set_halign(gtk4::Align::Start);
            let rad_btns = GtkBox::new(Orientation::Horizontal, 6);
            for rs in StudioRadiusScale::ALL {
                let b = Button::with_label(rs.label_tr());
                b.add_css_class("studio-secondary-btn");
                if theme_cfg.radius_scale == rs {
                    b.add_css_class("studio-pill-selected");
                }
                let css_r = css_c.clone();
                let on_r = on_th.clone();
                let rs_r = rs_in.clone();
                b.connect_clicked(move |_| {
                    let mut next = SolarConfig::load().omnibar.studio_theme;
                    next.radius_scale = rs;
                    let _ = SolarConfig::update(|c| c.omnibar.studio_theme = next.clone());
                    css_r.apply(&next);
                    on_r();
                    if let Some(ref f) = *rs_r.borrow() {
                        f();
                    }
                });
                rad_btns.append(&b);
            }
            rad_col.append(&rad_l);
            rad_col.append(&rad_btns);

            let den_col = GtkBox::new(Orientation::Vertical, 6);
            let den_l = Label::new(Some("Yoğunluk"));
            den_l.add_css_class("studio-sidebar-heading");
            den_l.set_halign(gtk4::Align::Start);
            let den_btns = GtkBox::new(Orientation::Horizontal, 6);
            for dm in StudioDensityMode::ALL {
                let b = Button::with_label(dm.label_tr());
                b.add_css_class("studio-secondary-btn");
                if theme_cfg.density == dm {
                    b.add_css_class("studio-pill-selected");
                }
                let css_d = css_c.clone();
                let on_d = on_th.clone();
                let rs_d = rs_in.clone();
                b.connect_clicked(move |_| {
                    let mut next = SolarConfig::load().omnibar.studio_theme;
                    next.density = dm;
                    let _ = SolarConfig::update(|c| c.omnibar.studio_theme = next.clone());
                    css_d.apply(&next);
                    on_d();
                    if let Some(ref f) = *rs_d.borrow() {
                        f();
                    }
                });
                den_btns.append(&b);
            }
            den_col.append(&den_l);
            den_col.append(&den_btns);
            geom_row.append(&rad_col);
            geom_row.append(&den_col);
            acc_card.append(&geom_row);

            // Border Contrast Slider
            let bc_hdr = GtkBox::new(Orientation::Horizontal, 8);
            let bc_l = Label::new(Some("Kenarlık Kontrastı"));
            bc_l.add_css_class("studio-sidebar-heading");
            bc_l.set_hexpand(true);
            bc_l.set_halign(gtk4::Align::Start);
            let bc_val_l = Label::new(Some(&format!("%{}", theme_cfg.border_contrast)));
            bc_val_l.add_css_class("studio-model-readout");
            bc_hdr.append(&bc_l);
            bc_hdr.append(&bc_val_l);
            acc_card.append(&bc_hdr);

            let bc_scale = Scale::with_range(Orientation::Horizontal, 10.0, 100.0, 2.0);
            bc_scale.set_value(theme_cfg.border_contrast as f64);
            bc_scale.set_draw_value(false);
            {
                let css_b = css_c.clone();
                let vl = bc_val_l.clone();
                bc_scale.connect_value_changed(move |sc| {
                    let v = sc.value().round().clamp(10.0, 100.0) as u8;
                    vl.set_text(&format!("%{}", v));
                    let mut next = SolarConfig::load().omnibar.studio_theme;
                    if next.border_contrast != v {
                        next.border_contrast = v;
                        let _ = SolarConfig::update(|c| c.omnibar.studio_theme = next.clone());
                        css_b.apply(&next);
                    }
                });
            }
            acc_card.append(&bc_scale);
            left_col.append(&acc_card);
            main_split.append(&left_col);

            // Right Column: Live Rust / GTK4 Code Export Preview
            let code_card = GtkBox::new(Orientation::Vertical, 10);
            code_card.add_css_class("studio-card");
            code_card.set_size_request(360, -1);

            let c_hdr = GtkBox::new(Orientation::Horizontal, 8);
            let c_title = Label::new(Some("Rust / GTK4 Entegrasyon Kodu"));
            c_title.add_css_class("studio-card-title");
            c_title.set_hexpand(true);
            c_title.set_halign(gtk4::Align::Start);
            let copy_btn = Button::with_label("Kopyala");
            copy_btn.add_css_class("studio-secondary-btn");
            c_hdr.append(&c_title);
            c_hdr.append(&copy_btn);
            code_card.append(&c_hdr);

            let cur_tab = exp_tab.borrow().clone();
            let tab_row = GtkBox::new(Orientation::Horizontal, 6);
            for (tid, tlbl) in [
                ("gtk4", "GTK4 style.css"),
                ("rust", "Rust theme.rs"),
                ("json", "JSON"),
            ] {
                let tb = Button::with_label(tlbl);
                tb.add_css_class("studio-secondary-btn");
                if cur_tab == tid {
                    tb.add_css_class("studio-pill-selected");
                }
                let et = exp_tab.clone();
                let rs_t = rs_in.clone();
                let tid_s = tid.to_string();
                tb.connect_clicked(move |_| {
                    *et.borrow_mut() = tid_s.clone();
                    if let Some(ref f) = *rs_t.borrow() {
                        f();
                    }
                });
                tab_row.append(&tb);
            }
            code_card.append(&tab_row);

            let code_str = match cur_tab.as_str() {
                "rust" => generate_rust_theme_struct(&theme_cfg),
                "json" => serde_json::to_string_pretty(&theme_cfg).unwrap_or_default(),
                _ => generate_studio_gtk4_css(&theme_cfg),
            };

            let code_scroll = ScrolledWindow::builder()
                .hscrollbar_policy(gtk4::PolicyType::Automatic)
                .vscrollbar_policy(gtk4::PolicyType::Automatic)
                .propagate_natural_width(false)
                .propagate_natural_height(false)
                .min_content_height(260)
                .vexpand(true)
                .build();
            let tv = TextView::new();
            tv.set_editable(false);
            tv.set_cursor_visible(false);
            tv.set_monospace(true);
            tv.add_css_class("studio-code-box");
            tv.buffer().set_text(&code_str);
            code_scroll.set_child(Some(&tv));
            code_card.append(&code_scroll);

            {
                let cs = code_str.clone();
                let cl_cp = cl.clone();
                copy_btn.connect_clicked(move |_| {
                    if let Some(disp) = gdk::Display::default() {
                        disp.clipboard().set_text(&cs);
                        cl_cp.pulse("Tema kodu panoya kopyalandı", FluidCloudTone::Success, false);
                    }
                });
            }

            main_split.append(&code_card);
            out_c.append(&main_split);
        })
    };

    *refresh_slot.borrow_mut() = Some(refresh.clone());
    (scroll, refresh)
}

// ==============================================================================
// SPLIT-PANE STUDIO SETTINGS MODAL (Ctrl+,)
// ==============================================================================

fn format_voice_pack_summary() -> String {
    let vs = VoicePackStatus::probe("ggml-base.bin");
    format!(
        "Piper TTS: {} ({}/3 Türkçe ONNX ses) · Whisper STT: {}",
        if vs.piper_ready { "Hazır" } else { "Kurulu değil" },
        vs.ready_onnx_voice_count(),
        if vs.stt_ready() {
            "Hazır (çevrimdışı)"
        } else {
            "Kurulu değil (Gemini ses yedekli)"
        }
    )
}

#[allow(clippy::too_many_arguments)]
pub fn open_studio_settings_modal(
    parent_win: &Window,
    initial_tab: &str,
    store_rc: Rc<RefCell<LocalMemoryStore>>,
    voice_speaker: VoiceSpeaker,
    stop_speak_btn: Button,
    fluid_cloud: FluidCloud,
    tts_dl_cancel: Arc<AtomicBool>,
    stt_dl_cancel: Arc<AtomicBool>,
    on_state_changed: Rc<dyn Fn()>,
) {
    let modal = Window::builder()
        .title("Blaze AI Motion · Ayarlar")
        .transient_for(parent_win)
        .modal(true)
        .decorated(false)
        .default_width(860)
        .default_height(610)
        .resizable(true)
        .build();

    let key_ctl = EventControllerKey::new();
    let mw_esc = modal.downgrade();
    key_ctl.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape {
            if let Some(w) = mw_esc.upgrade() {
                w.close();
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    modal.add_controller(key_ctl);

    let root = GtkBox::new(Orientation::Horizontal, 0);
    root.add_css_class("studio-modal-window");
    root.add_css_class("studio-shell-window");

    // Left Rail
    let rail = GtkBox::new(Orientation::Vertical, 6);
    rail.add_css_class("studio-modal-rail");
    rail.set_size_request(210, -1);

    let rail_hdr = Label::new(Some("Ayarlar"));
    rail_hdr.add_css_class("studio-sidebar-heading");
    rail_hdr.set_halign(gtk4::Align::Start);
    rail_hdr.set_margin_bottom(6);
    rail.append(&rail_hdr);

    // Right Content Area
    let right = GtkBox::new(Orientation::Vertical, 0);
    right.set_hexpand(true);
    right.set_vexpand(true);

    let top_bar = GtkBox::new(Orientation::Horizontal, 8);
    top_bar.set_margin_top(16);
    top_bar.set_margin_bottom(10);
    top_bar.set_margin_start(22);
    top_bar.set_margin_end(16);

    let tab_title_lbl = Label::new(Some("Genel"));
    tab_title_lbl.add_css_class("studio-view-title");
    tab_title_lbl.set_hexpand(true);
    tab_title_lbl.set_halign(gtk4::Align::Start);
    top_bar.append(&tab_title_lbl);

    let close_btn = Button::new();
    close_btn.add_css_class("studio-topbar-btn");
    close_btn.set_child(Some(&studio_symbolic_icon(
        &["window-close-symbolic"],
        "omnibar-header-icon",
    )));
    {
        let mw = modal.downgrade();
        close_btn.connect_clicked(move |_| {
            if let Some(w) = mw.upgrade() {
                w.close();
            }
        });
    }
    top_bar.append(&close_btn);
    right.append(&top_bar);

    let stack = Stack::new();
    stack.set_vexpand(true);
    stack.set_hexpand(true);
    right.append(&stack);

    // --- TAB 1: GENEL ---
    let gen_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .propagate_natural_width(false)
        .propagate_natural_height(false)
        .vexpand(true)
        .build();
    let gen_box = GtkBox::new(Orientation::Vertical, 14);
    gen_box.set_margin_start(22);
    gen_box.set_margin_end(22);
    gen_box.set_margin_bottom(22);

    let cfg0 = SolarConfig::load();
    let g_sub = Label::new(Some(
        "Arayüz düzeni, yürütme izinleri ve asistan davranışlarını yapılandırın.",
    ));
    g_sub.add_css_class("studio-view-sub");
    g_sub.set_halign(gtk4::Align::Start);
    gen_box.append(&g_sub);

    // 2-card Interface Layout selector
    let lay_lbl = Label::new(Some("Arayüz Düzeni"));
    lay_lbl.add_css_class("studio-sidebar-heading");
    lay_lbl.set_halign(gtk4::Align::Start);
    gen_box.append(&lay_lbl);

    let lay_grid = Grid::new();
    lay_grid.set_column_spacing(10);
    lay_grid.set_column_homogeneous(true);
    let btn_know = Button::new();
    btn_know.add_css_class("studio-card-selectable");
    if !cfg0.omnibar.ai_layout_engineering {
        btn_know.add_css_class("studio-card-active");
    }
    let kb_col = GtkBox::new(Orientation::Vertical, 4);
    let kt = Label::new(Some("Bilgi Çalışması"));
    kt.add_css_class("blazeai-msg-speaker");
    kt.set_halign(gtk4::Align::Start);
    let kd = Label::new(Some("Araştırma, yazım ve günlük görevler için sade görünüm."));
    kd.add_css_class("companion-opt-lbl");
    kd.set_wrap(true);
    kd.set_xalign(0.0);
    kb_col.append(&kt);
    kb_col.append(&kd);
    btn_know.set_child(Some(&kb_col));

    let btn_eng = Button::new();
    btn_eng.add_css_class("studio-card-selectable");
    if cfg0.omnibar.ai_layout_engineering {
        btn_eng.add_css_class("studio-card-active");
    }
    let eb_col = GtkBox::new(Orientation::Vertical, 4);
    let et = Label::new(Some("Yazılım Mühendisliği"));
    et.add_css_class("blazeai-msg-speaker");
    et.set_halign(gtk4::Align::Start);
    let ed = Label::new(Some("Kodlama, yerel modeller ve geliştirici araçları için tam arayüz."));
    ed.add_css_class("companion-opt-lbl");
    ed.set_wrap(true);
    ed.set_xalign(0.0);
    eb_col.append(&et);
    eb_col.append(&ed);
    btn_eng.set_child(Some(&eb_col));

    {
        let bk = btn_know.clone();
        let be = btn_eng.clone();
        let oc = on_state_changed.clone();
        btn_know.connect_clicked(move |_| {
            let _ = SolarConfig::update(|c| c.omnibar.ai_layout_engineering = false);
            bk.add_css_class("studio-card-active");
            be.remove_css_class("studio-card-active");
            oc();
        });
    }
    {
        let bk = btn_know.clone();
        let be = btn_eng.clone();
        let oc = on_state_changed.clone();
        btn_eng.connect_clicked(move |_| {
            let _ = SolarConfig::update(|c| c.omnibar.ai_layout_engineering = true);
            be.add_css_class("studio-card-active");
            bk.remove_css_class("studio-card-active");
            oc();
        });
    }
    lay_grid.attach(&btn_know, 0, 0, 1, 1);
    lay_grid.attach(&btn_eng, 1, 0, 1, 1);
    gen_box.append(&lay_grid);

    // Permissions & Send Key card
    let perm_card = GtkBox::new(Orientation::Vertical, 10);
    perm_card.add_css_class("studio-card");
    let perm_row = GtkBox::new(Orientation::Horizontal, 12);
    let p_col = GtkBox::new(Orientation::Vertical, 2);
    p_col.set_hexpand(true);
    let pl1 = Label::new(Some("Bu bilgisayar (Yerel İzinler)"));
    pl1.add_css_class("blazeai-msg-speaker");
    pl1.set_halign(gtk4::Align::Start);
    let pl2 = Label::new(Some("Yerel dosya, komut ve Chrome CDP erişim düzeyini belirler."));
    pl2.add_css_class("companion-opt-lbl");
    pl2.set_halign(gtk4::Align::Start);
    p_col.append(&pl1);
    p_col.append(&pl2);
    let perm_titles: Vec<&str> = AgentPermissionMode::ALL.iter().map(|m| m.title_tr()).collect();
    let perm_dd = DropDown::new(Some(StringList::new(&perm_titles)), None::<gtk4::Expression>);
    let cur_pidx = AgentPermissionMode::ALL
        .iter()
        .position(|m| *m == cfg0.omnibar.ai_permission_mode)
        .unwrap_or(1) as u32;
    perm_dd.set_selected(cur_pidx);
    {
        let oc = on_state_changed.clone();
        perm_dd.connect_selected_notify(move |dd| {
            let idx = dd.selected() as usize;
            if let Some(&mode) = AgentPermissionMode::ALL.get(idx) {
                let _ = SolarConfig::update(|c| c.omnibar.ai_permission_mode = mode);
                oc();
            }
        });
    }
    perm_row.append(&p_col);
    perm_row.append(&perm_dd);
    perm_card.append(&perm_row);

    perm_card.append(&Separator::new(Orientation::Horizontal));

    let send_row = GtkBox::new(Orientation::Horizontal, 12);
    let s_col = GtkBox::new(Orientation::Vertical, 2);
    s_col.set_hexpand(true);
    let sl1 = Label::new(Some("Giriş kutusu gönderimi"));
    sl1.add_css_class("blazeai-msg-speaker");
    sl1.set_halign(gtk4::Align::Start);
    let sl2 = Label::new(Some("Mesajı hangi tuş bileşiminin göndereceğini seçin."));
    sl2.add_css_class("companion-opt-lbl");
    sl2.set_halign(gtk4::Align::Start);
    s_col.append(&sl1);
    s_col.append(&sl2);
    let send_dd = DropDown::new(
        Some(StringList::new(&["Enter", "Ctrl+Enter"])),
        None::<gtk4::Expression>,
    );
    send_dd.set_selected(if cfg0.omnibar.ai_send_with_ctrl_enter { 1 } else { 0 });
    send_dd.connect_selected_notify(|dd| {
        let ctrl = dd.selected() == 1;
        let _ = SolarConfig::update(|c| c.omnibar.ai_send_with_ctrl_enter = ctrl);
    });
    send_row.append(&s_col);
    send_row.append(&send_dd);
    perm_card.append(&send_row);
    gen_box.append(&perm_card);

    // Behavior switches card
    let beh_card = GtkBox::new(Orientation::Vertical, 10);
    beh_card.add_css_class("studio-card");
    let add_switch_row = |parent: &GtkBox, title: &str, desc: &str, initial: bool, on_toggle: Box<dyn Fn(bool)>| {
        let r = GtkBox::new(Orientation::Horizontal, 12);
        let c = GtkBox::new(Orientation::Vertical, 2);
        c.set_hexpand(true);
        let t = Label::new(Some(title));
        t.add_css_class("blazeai-msg-speaker");
        t.set_halign(gtk4::Align::Start);
        let d = Label::new(Some(desc));
        d.add_css_class("companion-opt-lbl");
        d.set_halign(gtk4::Align::Start);
        d.set_wrap(true);
        d.set_xalign(0.0);
        c.append(&t);
        c.append(&d);
        let sw = Switch::new();
        sw.set_active(initial);
        sw.set_valign(gtk4::Align::Center);
        sw.connect_active_notify(move |s| on_toggle(s.is_active()));
        r.append(&c);
        r.append(&sw);
        parent.append(&r);
    };

    {
        let oc = on_state_changed.clone();
        add_switch_row(
            &beh_card,
            "Oturum geçmişini koru",
            "Kapatıp açıldığında sohbetleri yerel 0600 disk arşivinde saklar.",
            cfg0.omnibar.ai_persist_chat,
            Box::new(move |v| {
                let _ = SolarConfig::update(|c| c.omnibar.ai_persist_chat = v);
                oc();
            }),
        );
    }
    beh_card.append(&Separator::new(Orientation::Horizontal));
    {
        let oc = on_state_changed.clone();
        add_switch_row(
            &beh_card,
            "Uzun vadeli hafıza ve sohbetler arası erişim",
            "Tanımlı yerel hafıza kurallarını ve önceki sohbet bağlamını aktarır.",
            cfg0.omnibar.ai_local_memory_enabled,
            Box::new(move |v| {
                let _ = SolarConfig::update(|c| c.omnibar.ai_local_memory_enabled = v);
                oc();
            }),
        );
    }
    beh_card.append(&Separator::new(Orientation::Horizontal));
    {
        let oc = on_state_changed.clone();
        add_switch_row(
            &beh_card,
            "Otomatik web & GitHub araştırması",
            "Verilen URL'leri, GitHub organizasyonlarını ve güncel aramaları otomatik okur.",
            cfg0.omnibar.ai_web_research_enabled,
            Box::new(move |v| {
                let _ = SolarConfig::update(|c| c.omnibar.ai_web_research_enabled = v);
                oc();
            }),
        );
    }
    beh_card.append(&Separator::new(Orientation::Horizontal));
    {
        let oc = on_state_changed.clone();
        add_switch_row(
            &beh_card,
            "Yerel çalışma alanı, dosya ve komut araçları",
            "Kod inceleme, plan kartları, komut onayı ve Chrome CDP ajanını etkinleştirir.",
            cfg0.omnibar.ai_agent_tools_enabled,
            Box::new(move |v| {
                let _ = SolarConfig::update(|c| c.omnibar.ai_agent_tools_enabled = v);
                oc();
            }),
        );
    }
    beh_card.append(&Separator::new(Orientation::Horizontal));
    {
        let oc = on_state_changed.clone();
        add_switch_row(
            &beh_card,
            "Argo serbest (samimi halk dili)",
            "Açıldığında tüm 6 karakter yakın arkadaş samimiyetiyle doğal Türkçe argo kullanabilir (varsayılan: kapalı).",
            cfg0.omnibar.ai_slang_enabled,
            Box::new(move |v| {
                let _ = SolarConfig::update(|c| c.omnibar.ai_slang_enabled = v);
                oc();
            }),
        );
    }
    gen_box.append(&beh_card);
    gen_scroll.set_child(Some(&gen_box));
    stack.add_named(&gen_scroll, Some("general"));

    // --- TAB 2: SES & BEYIN ---
    let voice_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .propagate_natural_width(false)
        .propagate_natural_height(false)
        .vexpand(true)
        .build();
    let voice_box = GtkBox::new(Orientation::Vertical, 14);
    voice_box.set_margin_start(22);
    voice_box.set_margin_end(22);
    voice_box.set_margin_bottom(22);

    let v_sub = Label::new(Some(
        "Türkçe ses galerisini, Piper çevrimdışı TTS motorunu ve sesli etkileşim tercihlerini yönetin.",
    ));
    v_sub.add_css_class("studio-view-sub");
    v_sub.set_halign(gtk4::Align::Start);
    voice_box.append(&v_sub);

    let v_sw_card = GtkBox::new(Orientation::Vertical, 10);
    v_sw_card.add_css_class("studio-card");
    add_switch_row(
        &v_sw_card,
        "Yanıtları otomatik Türkçe seslendir",
        "Asistan yanıtı geldiğinde aktif ses profiliyle otomatik okur.",
        cfg0.omnibar.ai_voice_tts_auto,
        Box::new(|v| {
            let _ = SolarConfig::update(|c| c.omnibar.ai_voice_tts_auto = v);
        }),
    );
    v_sw_card.append(&Separator::new(Orientation::Horizontal));
    add_switch_row(
        &v_sw_card,
        "Karaktere göre otomatik ses seç",
        "Her karakter (Persephone, Köz, Stolas, Solar, Kıvılcım, Sis) kendi ses profilini kullanır.",
        cfg0.omnibar.ai_voice_tts_voice.trim().is_empty(),
        Box::new(|v| {
            if v {
                let _ = SolarConfig::update(|c| c.omnibar.ai_voice_tts_voice.clear());
            }
        }),
    );
    voice_box.append(&v_sw_card);

    let vg_lbl = Label::new(Some("Ses Profili Seç veya Önizle (6 Türkçe Profil)"));
    vg_lbl.add_css_class("studio-sidebar-heading");
    vg_lbl.set_halign(gtk4::Align::Start);
    voice_box.append(&vg_lbl);

    let vg_grid = Grid::new();
    vg_grid.set_row_spacing(8);
    vg_grid.set_column_spacing(8);
    vg_grid.set_column_homogeneous(true);
    let active_voice_id = cfg0.omnibar.effective_tts_voice();
    let voice_btns: Rc<RefCell<Vec<(&'static str, Button)>>> = Rc::new(RefCell::new(Vec::new()));
    for (idx, prof) in VOICE_PROFILES.iter().enumerate() {
        let cell = GtkBox::new(Orientation::Horizontal, 4);
        let b = Button::new();
        b.add_css_class("studio-card-selectable");
        if active_voice_id == prof.id {
            b.add_css_class("studio-card-active");
        }
        b.set_hexpand(true);
        let tc = GtkBox::new(Orientation::Vertical, 2);
        let vn = Label::new(Some(prof.display_name));
        vn.add_css_class("blazeai-msg-speaker");
        vn.set_halign(gtk4::Align::Start);
        let vt = Label::new(Some(prof.tone_tr));
        vt.add_css_class("companion-opt-lbl");
        vt.set_halign(gtk4::Align::Start);
        tc.append(&vn);
        tc.append(&vt);
        b.set_child(Some(&tc));

        let play_b = Button::new();
        play_b.add_css_class("studio-secondary-btn");
        play_b.set_tooltip_text(Some(&format!("{} sesini dinle", prof.display_name)));
        play_b.set_child(Some(&studio_symbolic_icon(
            &["audio-speakers-symbolic"],
            "omnibar-header-icon",
        )));
        let sample = prof.sample_text_tr.to_string();
        let pid = prof.id.to_string();
        let spk = voice_speaker.clone();
        let sbtn = stop_speak_btn.clone();
        let cl_v = fluid_cloud.clone();
        play_b.connect_clicked(move |_| {
            let (tx, rx) = async_channel::bounded::<()>(1);
            match spk.speak_async(sample.clone(), pid.clone(), move || {
                let _ = tx.send_blocking(());
            }) {
                Ok(()) => {
                    sbtn.set_visible(true);
                    let sb = sbtn.clone();
                    glib::spawn_future_local(async move {
                        let _ = rx.recv().await;
                        sb.set_visible(false);
                    });
                }
                Err(err) => cl_v.pulse(&err, FluidCloudTone::Warning, false),
            }
        });

        cell.append(&b);
        cell.append(&play_b);
        vg_grid.attach(&cell, (idx % 2) as i32, (idx / 2) as i32, 1, 1);
        voice_btns.borrow_mut().push((prof.id, b));
    }
    for (pid, btn) in voice_btns.borrow().iter() {
        let pid_s = (*pid).to_string();
        let all_v = voice_btns.clone();
        let cl_v = fluid_cloud.clone();
        btn.connect_clicked(move |_| {
            let _ = SolarConfig::update(|c| c.omnibar.ai_voice_tts_voice = pid_s.clone());
            for (id_i, b_i) in all_v.borrow().iter() {
                if *id_i == pid_s {
                    b_i.add_css_class("studio-card-active");
                } else {
                    b_i.remove_css_class("studio-card-active");
                }
            }
            cl_v.pulse(&format!("Ses profili seçildi: {}", pid_s), FluidCloudTone::Success, false);
        });
    }
    voice_box.append(&vg_grid);

    // Piper TTS & Whisper STT status/installer card
    let pack_card = GtkBox::new(Orientation::Vertical, 8);
    pack_card.add_css_class("studio-card");
    let v_st_lbl = Label::new(Some(&format_voice_pack_summary()));
    v_st_lbl.add_css_class("studio-view-sub");
    v_st_lbl.set_halign(gtk4::Align::Start);
    v_st_lbl.set_wrap(true);
    v_st_lbl.set_xalign(0.0);
    pack_card.append(&v_st_lbl);

    let v_btn_row = GtkBox::new(Orientation::Horizontal, 8);
    let dl_piper_btn = Button::with_label("Türkçe Ses Galerisini İndir (Piper)");
    dl_piper_btn.add_css_class("studio-accent-btn");
    let dl_whisp_btn = Button::with_label("Whisper STT İndir");
    dl_whisp_btn.add_css_class("studio-secondary-btn");
    let install_wcpp_btn = Button::with_label("whisper.cpp Kur");
    install_wcpp_btn.add_css_class("studio-secondary-btn");
    v_btn_row.append(&dl_piper_btn);
    v_btn_row.append(&dl_whisp_btn);
    v_btn_row.append(&install_wcpp_btn);
    pack_card.append(&v_btn_row);

    {
        let st_l = v_st_lbl.clone();
        let canc = tts_dl_cancel.clone();
        let cl_p = fluid_cloud.clone();
        dl_piper_btn.connect_clicked(move |b| {
            b.set_sensitive(false);
            canc.store(false, Ordering::Relaxed);
            st_l.set_text("Piper Türkçe ses paketleri indiriliyor...");
            let (tx, rx) = async_channel::bounded::<Result<(), String>>(1);
            let c_bg = canc.clone();
            std::thread::spawn(move || {
                let _ = tx.send_blocking(install_turkish_tts_pack(&c_bg, |_| {}));
            });
            let b2 = b.clone();
            let sl2 = st_l.clone();
            let cl2 = cl_p.clone();
            glib::spawn_future_local(async move {
                if let Ok(res) = rx.recv().await {
                    b2.set_sensitive(true);
                    match res {
                        Ok(()) => {
                            sl2.set_text(&format_voice_pack_summary());
                            cl2.pulse("Türkçe ses galerisi indirildi", FluidCloudTone::Success, false);
                        }
                        Err(e) => {
                            sl2.set_text(&format!("İndirme hatası: {}", e));
                            cl2.pulse(&e, FluidCloudTone::Warning, false);
                        }
                    }
                }
            });
        });
    }
    {
        let st_l = v_st_lbl.clone();
        let canc = stt_dl_cancel.clone();
        let cl_w = fluid_cloud.clone();
        dl_whisp_btn.connect_clicked(move |b| {
            b.set_sensitive(false);
            canc.store(false, Ordering::Relaxed);
            st_l.set_text("Whisper ggml-base modeli indiriliyor...");
            let (tx, rx) = async_channel::bounded::<Result<(), String>>(1);
            let c_bg = canc.clone();
            std::thread::spawn(move || {
                let _ = tx.send_blocking(install_whisper_stt_model("ggml-base.bin", &c_bg, |_| {}));
            });
            let b2 = b.clone();
            let sl2 = st_l.clone();
            let cl2 = cl_w.clone();
            glib::spawn_future_local(async move {
                if let Ok(res) = rx.recv().await {
                    b2.set_sensitive(true);
                    match res {
                        Ok(_) => {
                            sl2.set_text(&format_voice_pack_summary());
                            cl2.pulse("Whisper modeli indirildi", FluidCloudTone::Success, false);
                        }
                        Err(e) => {
                            sl2.set_text(&format!("Whisper hatası: {}", e));
                            cl2.pulse(&e, FluidCloudTone::Warning, false);
                        }
                    }
                }
            });
        });
    }
    {
        let cl_wc = fluid_cloud.clone();
        install_wcpp_btn.connect_clicked(move |_| {
            if let Err(e) = launch_install_whisper_cpp_in_terminal() {
                cl_wc.pulse(&e, FluidCloudTone::Warning, false);
            }
        });
    }
    voice_box.append(&pack_card);

    let brain_btn = Button::with_label("Yerel Beyin Klasörünü Aç (brain/)");
    brain_btn.add_css_class("studio-secondary-btn");
    brain_btn.connect_clicked(|_| {
        let dir = BrainStore::open_default().root_dir;
        let _ = Command::new("xdg-open").arg(dir).spawn();
    });
    voice_box.append(&brain_btn);
    voice_scroll.set_child(Some(&voice_box));
    stack.add_named(&voice_scroll, Some("voice"));

    // --- TAB 3: HAFIZA & KURALLAR ---
    let mem_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .propagate_natural_width(false)
        .propagate_natural_height(false)
        .vexpand(true)
        .build();
    let mem_box = GtkBox::new(Orientation::Vertical, 12);
    mem_box.set_margin_start(22);
    mem_box.set_margin_end(22);
    mem_box.set_margin_bottom(22);

    let mem_sub = Label::new(Some(
        "Tüm sohbetler arasında taşınan kalıcı hafıza gerçekleri ve /learn kuralları.",
    ));
    mem_sub.add_css_class("studio-view-sub");
    mem_sub.set_halign(gtk4::Align::Start);
    mem_box.append(&mem_sub);

    let mem_add_row = GtkBox::new(Orientation::Horizontal, 8);
    let mem_entry = Entry::new();
    mem_entry.set_placeholder_text(Some("Yeni kalıcı kural veya hafıza notu ekle..."));
    mem_entry.set_hexpand(true);
    let mem_add_btn = Button::with_label("Ekle");
    mem_add_btn.add_css_class("studio-accent-btn");
    mem_add_row.append(&mem_entry);
    mem_add_row.append(&mem_add_btn);
    mem_box.append(&mem_add_row);

    let mem_list = GtkBox::new(Orientation::Vertical, 6);
    mem_box.append(&mem_list);

    let clear_mem_btn = Button::with_label("Tüm Sohbet Geçmişini ve Hafızayı Temizle");
    clear_mem_btn.add_css_class("danger-btn");
    mem_box.append(&clear_mem_btn);

    let rebuild_mem_slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let rebuild_mem: Rc<dyn Fn()> = {
        let ml = mem_list.clone();
        let st_m = store_rc.clone();
        let rs_m = rebuild_mem_slot.clone();
        let oc_m = on_state_changed.clone();
        Rc::new(move || {
            while let Some(ch) = ml.first_child() {
                ml.remove(&ch);
            }
            let facts = st_m.borrow().memory_facts.clone();
            if facts.is_empty() {
                let emp = Label::new(Some("Henüz kayıtlı hafıza notu yok."));
                emp.add_css_class("studio-view-sub");
                emp.set_halign(gtk4::Align::Start);
                ml.append(&emp);
                return;
            }
            for f in facts {
                let row = GtkBox::new(Orientation::Horizontal, 8);
                row.add_css_class("studio-card");
                let fl = Label::new(Some(&f.text));
                fl.set_hexpand(true);
                fl.set_halign(gtk4::Align::Start);
                fl.set_wrap(true);
                fl.set_xalign(0.0);
                let del = Button::new();
                del.add_css_class("studio-topbar-btn");
                del.set_child(Some(&studio_symbolic_icon(
                    &["edit-delete-symbolic", "window-close-symbolic"],
                    "omnibar-header-icon",
                )));
                let fid = f.id.clone();
                let st_d = st_m.clone();
                let rs_d = rs_m.clone();
                let oc_d = oc_m.clone();
                del.connect_clicked(move |_| {
                    let _ = st_d.borrow_mut().remove_memory_fact(&fid);
                    oc_d();
                    if let Some(ref f) = *rs_d.borrow() {
                        f();
                    }
                });
                row.append(&fl);
                row.append(&del);
                ml.append(&row);
            }
        })
    };
    *rebuild_mem_slot.borrow_mut() = Some(rebuild_mem.clone());
    rebuild_mem();

    {
        let me = mem_entry.clone();
        let st_a = store_rc.clone();
        let reb = rebuild_mem.clone();
        let oc = on_state_changed.clone();
        mem_add_btn.connect_clicked(move |_| {
            let txt = me.text().trim().to_string();
            if !txt.is_empty() {
                let _ = st_a.borrow_mut().add_memory_fact(&txt);
                me.set_text("");
                reb();
                oc();
            }
        });
    }
    {
        let st_cl = store_rc.clone();
        let reb = rebuild_mem.clone();
        let oc = on_state_changed.clone();
        let cl_m = fluid_cloud.clone();
        clear_mem_btn.connect_clicked(move |_| {
            let _ = st_cl.borrow_mut().clear_all_memory();
            reb();
            oc();
            cl_m.pulse("Hafıza ve sohbetler temizlendi", FluidCloudTone::Info, false);
        });
    }
    mem_scroll.set_child(Some(&mem_box));
    stack.add_named(&mem_scroll, Some("memory"));

    // --- TAB 4: TARAYICI (Chrome CDP) ---
    let br_box = GtkBox::new(Orientation::Vertical, 14);
    br_box.set_margin_start(22);
    br_box.set_margin_end(22);
    br_box.set_margin_bottom(22);
    let br_card = GtkBox::new(Orientation::Vertical, 10);
    br_card.add_css_class("studio-card");
    let chrome_found = find_chrome_binary().unwrap_or("Bulunamadı");
    let cdp_tabs = list_cdp_tabs(CDP_DEFAULT_PORT).map(|t| t.len()).unwrap_or(0);
    let br_info = Label::new(Some(&format!(
        "Tarayıcı ikilisi: {}\nCDP Portu: 127.0.0.1:{} ({})\nİzole BlazeAI profili: {}",
        chrome_found,
        CDP_DEFAULT_PORT,
        if cdp_tabs > 0 {
            format!("Bağlı · {} açık sekme", cdp_tabs)
        } else {
            "Henüz açık değil (ilk /browser isteğinde otomatik açılır)".to_string()
        },
        blazeai_chrome_profile_dir().display()
    )));
    br_info.add_css_class("studio-view-sub");
    br_info.set_halign(gtk4::Align::Start);
    br_info.set_wrap(true);
    br_info.set_xalign(0.0);
    br_card.append(&br_info);

    let launch_cdp_btn = Button::with_label("Hata Ayıklamalı BlazeAI Chrome Penceresi Aç");
    launch_cdp_btn.add_css_class("studio-accent-btn");
    {
        let cl_b = fluid_cloud.clone();
        launch_cdp_btn.connect_clicked(move |_| {
            match ensure_cdp_chrome_ready(CDP_DEFAULT_PORT) {
                Ok(tabs) => cl_b.pulse(
                    &format!("Chrome CDP hazır ({} sekme)", tabs.len()),
                    FluidCloudTone::Success,
                    false,
                ),
                Err(e) => cl_b.pulse(&e, FluidCloudTone::Warning, false),
            }
        });
    }
    br_card.append(&launch_cdp_btn);
    let br_guard = Label::new(Some(
        "Güvenlik kalkanı: Chrome CDP yalnızca yerel 127.0.0.1 üzerinden çalışır; giriş, ödeme ve CAPTCHA sayfalarında otomatik duraklayıp kontrolü kullanıcıya bırakır.",
    ));
    br_guard.add_css_class("companion-opt-lbl");
    br_guard.set_wrap(true);
    br_guard.set_xalign(0.0);
    br_card.append(&br_guard);
    br_box.append(&br_card);
    stack.add_named(&br_box, Some("browser"));

    // --- TAB 5: KISAYOLLAR ---
    let sc_box = GtkBox::new(Orientation::Vertical, 8);
    sc_box.set_margin_start(22);
    sc_box.set_margin_end(22);
    sc_box.set_margin_bottom(22);
    let sc_card = GtkBox::new(Orientation::Vertical, 8);
    sc_card.add_css_class("studio-card");
    for (k, d) in [
        ("Super + Boşluk", "Solar Omnibar aç / kapat"),
        ("Ctrl + Shift + E", "Klasik Omnibar <-> Blaze AI Motion Stüdyo geçişi"),
        ("Ctrl + K", "Stüdyo Komut Paletini aç"),
        ("Ctrl + ,", "Ayarlar penceresini aç"),
        ("Ctrl + B", "Kenar çubuğunu göster / gizle"),
        ("Ctrl + 1..5", "Görünümler arası hızlı geçiş (Çalışma Alanı -> Tema)"),
        ("Ctrl + V", "Panodaki ekran görüntüsünü sohbete yapıştır (en fazla 4 görsel)"),
        ("/plan · /learn · /browser · /incele", "Yerleşik ajan slash komutları"),
        ("@dosya", "Aktif proje içindeki dosyayı doğrudan bağlama ekle"),
    ] {
        let r = GtkBox::new(Orientation::Horizontal, 12);
        let dl = Label::new(Some(d));
        dl.add_css_class("studio-view-sub");
        dl.set_hexpand(true);
        dl.set_halign(gtk4::Align::Start);
        let kl = Label::new(Some(k));
        kl.add_css_class("studio-kbd-hint");
        r.append(&dl);
        r.append(&kl);
        sc_card.append(&r);
    }
    sc_box.append(&sc_card);
    stack.add_named(&sc_box, Some("shortcuts"));

    // Wire left rail buttons
    let tab_defs: &[(&str, &str, &[&str])] = &[
        ("general", "Genel", &["emblem-system-symbolic"]),
        ("voice", "Ses & Beyin", &["audio-speakers-symbolic"]),
        ("memory", "Hafıza & Kurallar", &["document-edit-symbolic"]),
        ("browser", "Tarayıcı", &["web-browser-symbolic"]),
        ("shortcuts", "Kısayollar", &["input-keyboard-symbolic"]),
    ];
    let rail_btns: Rc<RefCell<Vec<(&'static str, &'static str, Button)>>> =
        Rc::new(RefCell::new(Vec::new()));
    for (tid, tlbl, icons) in tab_defs {
        let b = Button::new();
        b.add_css_class("studio-nav-item");
        let r = GtkBox::new(Orientation::Horizontal, 8);
        r.append(&studio_symbolic_icon(icons, "omnibar-header-icon"));
        r.append(&Label::new(Some(tlbl)));
        b.set_child(Some(&r));
        rail.append(&b);
        rail_btns.borrow_mut().push((tid, tlbl, b));
    }

    let select_tab = {
        let st = stack.clone();
        let tl = tab_title_lbl.clone();
        let rbs = rail_btns.clone();
        Rc::new(move |target: &str| {
            st.set_visible_child_name(target);
            for (tid, tlbl, b) in rbs.borrow().iter() {
                if *tid == target {
                    b.add_css_class("studio-nav-item-active");
                    tl.set_text(tlbl);
                } else {
                    b.remove_css_class("studio-nav-item-active");
                }
            }
        })
    };
    for (tid, _, b) in rail_btns.borrow().iter() {
        let tid_s = (*tid).to_string();
        let sel = select_tab.clone();
        b.connect_clicked(move |_| sel(&tid_s));
    }
    select_tab(initial_tab);

    root.append(&rail);
    root.append(&right);
    modal.set_child(Some(&root));
    modal.present();
}

// ==============================================================================
// COMMAND PALETTE MODAL (Ctrl+K)
// ==============================================================================

pub struct CommandPaletteCallbacks {
    pub on_navigate: Rc<dyn Fn(StudioViewId)>,
    pub on_open_settings: Rc<dyn Fn(&'static str)>,
    pub on_select_theme: Rc<dyn Fn(StudioThemePreset)>,
    pub on_select_character: Rc<dyn Fn(CompanionCharacter)>,
    pub on_new_session: Rc<dyn Fn()>,
    pub on_return_classic: Rc<dyn Fn()>,
}

pub fn open_studio_command_palette(parent_win: &Window, cbs: CommandPaletteCallbacks) {
    let modal = Window::builder()
        .title("Komut Paleti")
        .transient_for(parent_win)
        .modal(true)
        .decorated(false)
        .default_width(560)
        .default_height(430)
        .resizable(false)
        .build();

    let key_ctl = EventControllerKey::new();
    let mw_esc = modal.downgrade();
    key_ctl.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape {
            if let Some(w) = mw_esc.upgrade() {
                w.close();
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    modal.add_controller(key_ctl);

    let root = GtkBox::new(Orientation::Vertical, 8);
    root.add_css_class("studio-modal-window");
    root.add_css_class("studio-shell-window");
    root.set_margin_top(4);
    root.set_margin_bottom(4);

    let search_row = GtkBox::new(Orientation::Horizontal, 10);
    search_row.set_margin_top(12);
    search_row.set_margin_bottom(4);
    search_row.set_margin_start(14);
    search_row.set_margin_end(14);
    search_row.append(&studio_symbolic_icon(
        &["system-search-symbolic"],
        "omnibar-header-icon",
    ));
    let query_entry = Entry::new();
    query_entry.set_placeholder_text(Some("Görünüm, karakter, ayar veya karanlık tema ara..."));
    query_entry.set_hexpand(true);
    let esc_lbl = Label::new(Some("ESC"));
    esc_lbl.add_css_class("studio-kbd-hint");
    search_row.append(&query_entry);
    search_row.append(&esc_lbl);
    root.append(&search_row);
    root.append(&Separator::new(Orientation::Horizontal));

    let list_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .vexpand(true)
        .build();
    let list_box = GtkBox::new(Orientation::Vertical, 4);
    list_box.set_margin_top(6);
    list_box.set_margin_bottom(10);
    list_box.set_margin_start(10);
    list_box.set_margin_end(10);
    list_scroll.set_child(Some(&list_box));
    root.append(&list_scroll);

    struct PaletteEntry {
        label: String,
        category: &'static str,
        action: Rc<dyn Fn()>,
    }

    let mut items: Vec<PaletteEntry> = Vec::new();
    for view in StudioViewId::ALL {
        let cb = cbs.on_navigate.clone();
        items.push(PaletteEntry {
            label: format!("Görünüm: {}", view.title_tr()),
            category: "Görünümler",
            action: Rc::new(move || cb(view)),
        });
    }
    for ch in CompanionCharacter::ALL {
        let cb = cbs.on_select_character.clone();
        items.push(PaletteEntry {
            label: format!("Karakter: {} — {}", ch.display_name(), ch.role_title_tr()),
            category: "Karakterler",
            action: Rc::new(move || cb(ch)),
        });
    }
    for preset in StudioThemePreset::ALL {
        let cb = cbs.on_select_theme.clone();
        items.push(PaletteEntry {
            label: format!("Tema: {}", preset.name()),
            category: "Hızlı Tema",
            action: Rc::new(move || cb(preset)),
        });
    }
    for (tab, title) in [
        ("general", "Genel Ayarlar ve İzinler"),
        ("voice", "Ses Galerisi ve Piper TTS"),
        ("memory", "Hafıza ve Kalıcı Kurallar"),
        ("browser", "Google Chrome CDP Tarayıcı"),
        ("shortcuts", "Klavye Kısayolları"),
    ] {
        let cb = cbs.on_open_settings.clone();
        items.push(PaletteEntry {
            label: title.to_string(),
            category: "Ayarlar",
            action: Rc::new(move || cb(tab)),
        });
    }
    {
        let cb = cbs.on_new_session.clone();
        items.push(PaletteEntry {
            label: "Yeni Sohbet Oturumu Başlat".to_string(),
            category: "Oturum",
            action: cb,
        });
    }
    {
        let cb = cbs.on_return_classic.clone();
        items.push(PaletteEntry {
            label: "Klasik Omnibar (AI + Uygulama Arama) Görünümüne Dön".to_string(),
            category: "Pencere",
            action: cb,
        });
    }

    let items_rc = Rc::new(items);
    let render_list: Rc<dyn Fn(&str)> = {
        let lb = list_box.clone();
        let all = items_rc.clone();
        let mw = modal.downgrade();
        Rc::new(move |q_raw: &str| {
            while let Some(ch) = lb.first_child() {
                lb.remove(&ch);
            }
            let q = q_raw.trim().to_lowercase();
            let mut matched = 0usize;
            for item in all.iter() {
                if !q.is_empty()
                    && !item.label.to_lowercase().contains(&q)
                    && !item.category.to_lowercase().contains(&q)
                {
                    continue;
                }
                matched += 1;
                let btn = Button::new();
                btn.add_css_class("studio-sidebar-row-btn");
                let r = GtkBox::new(Orientation::Horizontal, 8);
                let l1 = Label::new(Some(&item.label));
                l1.set_hexpand(true);
                l1.set_halign(gtk4::Align::Start);
                l1.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                let l2 = Label::new(Some(item.category));
                l2.add_css_class("studio-kbd-hint");
                r.append(&l1);
                r.append(&l2);
                btn.set_child(Some(&r));
                let act = item.action.clone();
                let mw_c = mw.clone();
                btn.connect_clicked(move |_| {
                    if let Some(w) = mw_c.upgrade() {
                        w.close();
                    }
                    act();
                });
                lb.append(&btn);
            }
            if matched == 0 {
                let emp = Label::new(Some("Eşleşen komut bulunamadı."));
                emp.add_css_class("studio-view-sub");
                emp.set_margin_top(20);
                lb.append(&emp);
            }
        })
    };

    render_list("");
    {
        let rl = render_list.clone();
        query_entry.connect_changed(move |e| rl(&e.text()));
    }
    {
        let all = items_rc.clone();
        let mw = modal.downgrade();
        query_entry.connect_activate(move |e| {
            let q = e.text().trim().to_lowercase();
            if let Some(first) = all.iter().find(|it| {
                q.is_empty()
                    || it.label.to_lowercase().contains(&q)
                    || it.category.to_lowercase().contains(&q)
            }) {
                if let Some(w) = mw.upgrade() {
                    w.close();
                }
                (first.action)();
            }
        });
    }

    modal.set_child(Some(&root));
    modal.present();
    query_entry.grab_focus();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studio_nav_history_supports_back_forward_and_truncates_future() {
        let mut h = StudioNavHistory::default();
        assert_eq!(h.current(), StudioViewId::Workspace);
        assert!(!h.can_back());
        assert!(!h.can_forward());

        assert!(h.push(StudioViewId::Models));
        assert!(h.push(StudioViewId::Theme));
        assert!(h.can_back());
        assert!(!h.can_forward());

        assert_eq!(h.go_back(), Some(StudioViewId::Models));
        assert!(h.can_forward());
        assert_eq!(h.go_forward(), Some(StudioViewId::Theme));
        assert_eq!(h.go_back(), Some(StudioViewId::Models));

        // Pushing a new branch truncates Theme from forward history
        assert!(h.push(StudioViewId::Usage));
        assert!(!h.can_forward());
        assert_eq!(h.current(), StudioViewId::Usage);
    }
}
