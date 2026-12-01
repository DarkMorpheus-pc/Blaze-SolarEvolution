use crate::components::finding_row::build_finding_row;
use crate::components::nav_rail::map_card_id_to_tab;
use crate::components::status_card::build_status_card;
use crate::components::{
    build_admin_note, build_severity_indicator, build_status_dot, build_status_indicator,
    format_override_status_text, override_subsystem_label, severity_css_class,
};
use crate::dbus_client::{dispatch_cmd, UiCommand};
use crate::i18n::Lang;
use crate::state::AppUiState;
use crate::themes::solarui::{current_akrep_appearance, register_theme_redraw_widget};
use blaze_akrep_common::{ActionRequest, OverrideDuration, SelinuxDesiredMode};
use blaze_sentinel_core::AkrepSeverity;
use gtk4::cairo;
use gtk4::pango::WrapMode;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, DrawingArea, Grid, Label, Orientation};
use solar_common::{hex_to_rgb, resolve_theme_tokens};
use std::cell::RefCell;
use std::rc::Rc;

/// Theme-aware Cairo Security Posture Ring (`X/Y` core controls, calm Unslop arc, zero glow).
fn build_security_posture_ring(
    passed: usize,
    total: usize,
    overall: AkrepSeverity,
    lang: Lang,
) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(112);
    area.set_content_height(112);
    area.set_size_request(112, 112);
    area.set_halign(Align::Center);
    area.set_valign(Align::Center);
    area.set_hexpand(false);
    area.set_vexpand(false);

    register_theme_redraw_widget(&area);

    let sub_lbl = lang.pick("KONTROL", "CHECKS");
    area.set_draw_func(move |_, cr, w, h| {
        let wf = (w as f64).max(64.0);
        let hf = (h as f64).max(64.0);
        let cx = wf * 0.5;
        let cy = hf * 0.5;
        let stroke = 7.5;
        let radius = (wf.min(hf) * 0.5) - stroke - 4.0;

        let app = current_akrep_appearance();
        let tk = resolve_theme_tokens(&app);

        // Background track ring
        cr.set_line_width(stroke);
        cr.set_line_cap(cairo::LineCap::Round);
        if tk.is_light {
            cr.set_source_rgba(0.04, 0.04, 0.06, 0.09);
        } else {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.09);
        }
        cr.arc(cx, cy, radius, 0.0, std::f64::consts::TAU);
        let _ = cr.stroke();

        // Semantic progress arc
        let ratio = if total == 0 {
            0.0
        } else {
            (passed as f64 / total as f64).clamp(0.0, 1.0)
        };
        let arc_hex = match overall {
            AkrepSeverity::Protected => tk.positive,
            AkrepSeverity::Attention => tk.warning,
            AkrepSeverity::Critical => tk.danger,
            AkrepSeverity::Unavailable | AkrepSeverity::Unknown => tk.accent_hex.as_str(),
        };
        let (ar, ag, ab) = hex_to_rgb(arc_hex);
        if ratio > 0.001 {
            let start = -std::f64::consts::FRAC_PI_2;
            let end = start + ratio * std::f64::consts::TAU;
            cr.set_source_rgba(ar as f64 / 255.0, ag as f64 / 255.0, ab as f64 / 255.0, 0.96);
            cr.arc(cx, cy, radius, start, end);
            let _ = cr.stroke();
        }

        // Center tabular numeral ratio (`X/Y`)
        let ratio_txt = format!("{}/{}", passed, total);
        let (tp_r, tp_g, tp_b) = hex_to_rgb(tk.text_primary);
        let (tm_r, tm_g, tm_b) = hex_to_rgb(tk.text_muted);

        cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
        cr.set_font_size(20.0);
        if let Ok(ext) = cr.text_extents(&ratio_txt) {
            cr.set_source_rgba(tp_r as f64 / 255.0, tp_g as f64 / 255.0, tp_b as f64 / 255.0, 0.96);
            cr.move_to(cx - (ext.width() * 0.5 + ext.x_bearing()), cy + 3.0);
            let _ = cr.show_text(&ratio_txt);
        }

        cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
        cr.set_font_size(9.5);
        if let Ok(ext) = cr.text_extents(sub_lbl) {
            cr.set_source_rgba(tm_r as f64 / 255.0, tm_g as f64 / 255.0, tm_b as f64 / 255.0, 0.90);
            cr.move_to(cx - (ext.width() * 0.5 + ext.x_bearing()), cy + 19.0);
            let _ = cr.show_text(sub_lbl);
        }
    });

    area
}

fn reenable_request_for_subsystem(subsystem: &str) -> Option<ActionRequest> {
    match subsystem {
        "selinux" => Some(ActionRequest::SelinuxSetMode {
            mode: SelinuxDesiredMode::Enforcing,
            duration: OverrideDuration::UntilChanged,
        }),
        "firewalld" => Some(ActionRequest::FirewallSetState {
            enabled: true,
            duration: OverrideDuration::UntilChanged,
        }),
        "oomd" => Some(ActionRequest::OomdSetState {
            enabled: true,
            duration: OverrideDuration::UntilChanged,
        }),
        _ => None,
    }
}

fn format_timestamp_short(iso: &str) -> String {
    iso.chars().take(16).collect::<String>().replace('T', " ")
}

fn overview_headline(sev: AkrepSeverity, lang: Lang) -> &'static str {
    match sev {
        AkrepSeverity::Protected => lang.pick("Sistem korunuyor", "System protected"),
        AkrepSeverity::Attention => lang.pick(
            "Bazı kontroller inceleme bekliyor",
            "Some controls need review",
        ),
        AkrepSeverity::Critical => lang.pick("Kritik güvenlik uyarısı", "Critical security alert"),
        AkrepSeverity::Unavailable => {
            lang.pick("Temel korumalar etkin", "Core protections active")
        }
        AkrepSeverity::Unknown => lang.pick(
            "Bazı güvenlik alanları doğrulanamadı",
            "Some security areas unverified",
        ),
    }
}

pub fn build_overview_page(
    state: &Rc<RefCell<AppUiState>>,
    cmd_tx: &async_channel::Sender<UiCommand>,
    on_select_tab: Rc<dyn Fn(&'static str)>,
) -> GtkBox {
    let st = state.borrow();
    let lang = st.lang;
    let snap = st.snapshot.clone();
    let (_, active_prof_tr, active_prof_en) = st.effective_active_profile();
    drop(st);

    let root = GtkBox::new(Orientation::Vertical, 24);

    let Some(s) = snap else {
        let hero = GtkBox::new(Orientation::Vertical, 8);
        hero.add_css_class("akrep-hero-card");
        hero.append(&build_severity_indicator(AkrepSeverity::Unavailable, lang));

        let headline = Label::new(Some(lang.pick(
            "Güvenlik servisi yanıt vermiyor",
            "Security service unreachable",
        )));
        headline.add_css_class("akrep-hero-title");
        headline.set_xalign(0.0);
        headline.set_wrap(true);
        headline.set_wrap_mode(WrapMode::WordChar);
        hero.append(&headline);

        let desc = Label::new(Some(lang.pick(
            "Üstteki yenile düğmesiyle tekrar deneyin veya sol menüden bölümleri açın",
            "Try refreshing above or open a section from the sidebar",
        )));
        desc.add_css_class("akrep-subtitle");
        desc.set_xalign(0.0);
        desc.set_wrap(true);
        desc.set_wrap_mode(WrapMode::WordChar);
        hero.append(&desc);

        root.append(&hero);
        return root;
    };

    // Overall security status block (single Unslop visual focal point: Cairo Posture Ring + Defense Strip)
    let hero = GtkBox::new(Orientation::Horizontal, 20);
    hero.add_css_class("akrep-hero-card");
    hero.set_valign(Align::Start);

    let ring = build_security_posture_ring(
        s.posture.passed as usize,
        s.posture.total as usize,
        s.overall_status,
        lang,
    );
    hero.append(&ring);

    let hero_left = GtkBox::new(Orientation::Vertical, 8);
    hero_left.set_hexpand(true);

    hero_left.append(&build_severity_indicator(s.overall_status, lang));

    let headline = Label::new(Some(overview_headline(s.overall_status, lang)));
    headline.add_css_class("akrep-hero-title");
    headline.set_xalign(0.0);
    headline.set_wrap(true);
    headline.set_wrap_mode(WrapMode::WordChar);
    hero_left.append(&headline);

    let sub_text = if s.overall_status == AkrepSeverity::Unavailable {
        lang.pick(
            "İsteğe bağlı bazı bileşenler kurulu değil; temel sistem korumaları çalışıyor",
            "Some optional components are not installed; core protections are active",
        )
        .to_string()
    } else if !s.active_overrides.is_empty() {
        format!(
            "{}: {} · {}",
            lang.pick("Etkin profil", "Active profile"),
            lang.pick(&active_prof_tr, &active_prof_en),
            lang.pick(&s.headline_tr, &s.headline_en)
        )
    } else {
        format!(
            "{}: {} · {}",
            lang.pick("Etkin profil", "Active profile"),
            lang.pick(&active_prof_tr, &active_prof_en),
            lang.pick(
                "SELinux Enforcing ve güvenlik duvarı etkin",
                "SELinux Enforcing and firewall active",
            )
        )
    };
    let sub_lbl = Label::new(Some(&sub_text));
    sub_lbl.add_css_class("akrep-subtitle");
    sub_lbl.set_xalign(0.0);
    sub_lbl.set_wrap(true);
    sub_lbl.set_wrap_mode(WrapMode::WordChar);
    hero_left.append(&sub_lbl);

    // Compact live defense status strip (SELinux · Firewall · Flatpak · ClamAV/Threat)
    let defense_strip = GtkBox::new(Orientation::Horizontal, 8);
    for (card_ids, label_tr, label_en) in [
        (&["system_protection", "selinux"][..], "SELinux", "SELinux"),
        (&["firewall"][..], "Güvenlik Duvarı", "Firewall"),
        (&["applications", "flatpak"][..], "Flatpak", "Flatpak"),
        (
            &["threat_protection", "threat_integrity"][..],
            "ClamAV / Tehdit",
            "ClamAV / Threat",
        ),
    ] {
        if let Some(c) = s.cards.iter().find(|c| card_ids.contains(&c.id.as_str())) {
            let pill = GtkBox::new(Orientation::Horizontal, 6);
            pill.add_css_class("akrep-defense-pill");
            pill.set_valign(Align::Center);
            pill.append(&build_status_dot(severity_css_class(c.status)));
            let lbl = Label::new(Some(lang.pick(label_tr, label_en)));
            lbl.add_css_class("akrep-defense-pill-label");
            pill.append(&lbl);
            defense_strip.append(&pill);
        }
    }
    if defense_strip.first_child().is_some() {
        hero_left.append(&defense_strip);
    }

    let meta_lbl = Label::new(Some(&format!(
        "{} {}/{} · Sentinel v{} · {} {}",
        lang.pick("Çekirdek kontrol", "Core controls"),
        s.posture.passed,
        s.posture.total,
        s.sentinel_version,
        lang.pick("Son denetim", "Last check"),
        format_timestamp_short(&s.generated_at),
    )));
    meta_lbl.add_css_class("akrep-meta");
    meta_lbl.set_xalign(0.0);
    meta_lbl.set_wrap(true);
    meta_lbl.set_wrap_mode(WrapMode::WordChar);
    hero_left.append(&meta_lbl);

    hero.append(&hero_left);

    let prof_btn = Button::with_label(lang.pick("Profil değiştir", "Switch profile"));
    prof_btn.add_css_class("akrep-ghost-btn");
    prof_btn.set_valign(Align::Center);
    let cb_prof = Rc::clone(&on_select_tab);
    prof_btn.connect_clicked(move |_| cb_prof("profiles"));
    hero.append(&prof_btn);

    root.append(&hero);

    if !s.active_overrides.is_empty() {
        let ov_card = GtkBox::new(Orientation::Vertical, 12);
        ov_card.add_css_class("akrep-override-card");

        let ov_hdr = GtkBox::new(Orientation::Horizontal, 12);
        ov_hdr.set_valign(Align::Center);
        let ov_title = Label::new(Some(lang.pick("Etkin gevşetmeler", "Active overrides")));
        ov_title.add_css_class("akrep-section-hdr");
        ov_title.set_xalign(0.0);
        ov_title.set_hexpand(true);
        ov_hdr.append(&ov_title);
        ov_hdr.append(&build_admin_note(lang));
        ov_card.append(&ov_hdr);

        for entry in &s.active_overrides {
            let row = GtkBox::new(Orientation::Horizontal, 12);
            row.add_css_class("akrep-diff-row");
            row.set_valign(Align::Center);

            let name_lbl = Label::new(Some(override_subsystem_label(&entry.subsystem, lang)));
            name_lbl.add_css_class("akrep-card-title");
            name_lbl.set_xalign(0.0);
            name_lbl.set_wrap(true);
            name_lbl.set_wrap_mode(WrapMode::WordChar);
            name_lbl.set_hexpand(true);
            row.append(&name_lbl);

            let dot_cls =
                if entry.subsystem == "firewalld" && entry.duration_kind == "until_changed" {
                    "akrep-sev-critical"
                } else {
                    "akrep-sev-attention"
                };
            row.append(&build_status_indicator(
                dot_cls,
                &format_override_status_text(entry, lang),
                false,
            ));

            if let Some(req) = reenable_request_for_subsystem(&entry.subsystem) {
                let btn = Button::with_label(lang.pick("Etkinleştir", "Enable"));
                btn.add_css_class("akrep-ghost-btn");
                btn.set_valign(Align::Center);
                let cmd_re = cmd_tx.clone();
                btn.connect_clicked(move |_| {
                    dispatch_cmd(
                        &cmd_re,
                        UiCommand::CreatePlan {
                            request: req.clone(),
                        },
                    );
                });
                row.append(&btn);
            }

            ov_card.append(&row);
        }

        root.append(&ov_card);
    }

    // Security areas 2-column grid
    let areas_sec = GtkBox::new(Orientation::Vertical, 12);
    let grid_hdr = Label::new(Some(lang.pick("Güvenlik alanları", "Security areas")));
    grid_hdr.add_css_class("akrep-section-hdr");
    grid_hdr.set_xalign(0.0);
    areas_sec.append(&grid_hdr);

    let grid = Grid::new();
    grid.set_column_homogeneous(true);
    grid.set_column_spacing(12);
    grid.set_row_spacing(12);
    grid.set_hexpand(true);

    for (idx, card) in s.cards.iter().enumerate() {
        let mut adjusted_card = card.clone();
        if adjusted_card.id == "profiles" {
            if s.active_overrides.is_empty() {
                adjusted_card.summary_tr = format!(
                    "Etkin profil: {} · SELinux Enforcing ve güvenlik duvarı etkin",
                    active_prof_tr
                );
                adjusted_card.summary_en = format!(
                    "Active profile: {} · SELinux Enforcing and firewall active",
                    active_prof_en
                );
            } else {
                adjusted_card.summary_tr = format!(
                    "Etkin profil: {} · Etkin gevşetmeler sürüyor",
                    active_prof_tr
                );
                adjusted_card.summary_en = format!(
                    "Active profile: {} · Active overrides in effect",
                    active_prof_en
                );
            }
            adjusted_card.metric = active_prof_en.to_ascii_uppercase();
        }
        let cb = Rc::clone(&on_select_tab);
        let btn = build_status_card(&adjusted_card, lang, move |section_id| {
            cb(map_card_id_to_tab(&section_id));
        });
        let col = (idx % 2) as i32;
        let row = (idx / 2) as i32;
        grid.attach(&btn, col, row, 1, 1);
    }
    areas_sec.append(&grid);
    root.append(&areas_sec);

    // Actionable findings
    let findings_sec = GtkBox::new(Orientation::Vertical, 12);
    let f_hdr = Label::new(Some(lang.pick(
        "Bulgular ve öneriler",
        "Findings and advisories",
    )));
    f_hdr.add_css_class("akrep-section-hdr");
    f_hdr.set_xalign(0.0);
    findings_sec.append(&f_hdr);

    if s.findings.is_empty() {
        let clean = GtkBox::new(Orientation::Horizontal, 8);
        clean.add_css_class("akrep-detail-box");
        clean.set_valign(Align::Center);
        clean.append(&build_status_dot("akrep-sev-protected"));
        let lbl = Label::new(Some(lang.pick(
            "Dikkat gerektiren güvenlik bulgusu yok",
            "No security findings require attention",
        )));
        lbl.add_css_class("akrep-subtitle");
        lbl.set_xalign(0.0);
        lbl.set_wrap(true);
        clean.append(&lbl);
        findings_sec.append(&clean);
    } else {
        for f in s.findings.iter().take(12) {
            findings_sec.append(&build_finding_row(f, lang, Some(Rc::clone(&on_select_tab))));
        }
    }
    root.append(&findings_sec);

    root
}
