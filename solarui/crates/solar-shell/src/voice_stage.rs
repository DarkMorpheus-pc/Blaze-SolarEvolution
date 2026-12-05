// ==============================================================================
// Blaze AI Motion — Dedicated Serene Voice Chat Stage (VoiceStage)
// - Full-canvas voice conversation scene inside Blaze AI Motion (StudioViewId::Voice)
// - 240x240 Cairo Reactive Voice Ring gated on `is_visible() && is_mapped()` (0% idle CPU)
//   framing a centered 112px CompanionAvatarWidget
// - Real-time 16 kHz PipeWire PCM RMS waveform + adaptive 1.4s silence VAD Hands-Free loop
// - Instant TTS barge-in via Spacebar or primary button + non-blocking chat handoff pill
// - Syncs all turns into LocalMemoryStore and adapts live to Dark / Light / Frosted Glass
// ==============================================================================

use crate::blazeai::{BlazeAiSecrets, ChatRole, LocalMemoryStore};
use crate::companion_avatar::CompanionAvatarWidget;
use crate::living_flow::{FluidCloud, FluidCloudTone};
use crate::voice_pipeline::{
    resolve_voice_profile, ActiveRecording, VoicePackStatus, VoiceSpeaker,
};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, DrawingArea, Label, Orientation, Overlay, Window,
};
use solar_common::{
    resolve_theme_tokens, t, ui_lang, CompanionExpression, SolarConfig,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceStagePhase {
    Idle,
    Listening,
    Thinking,
    Speaking,
}

impl VoiceStagePhase {
    pub fn status_label(&self) -> &'static str {
        match self {
            VoiceStagePhase::Idle => t("Hazır · Space ile konuş", "Ready · Press Space to talk"),
            VoiceStagePhase::Listening => t("Dinliyorum...", "Listening..."),
            VoiceStagePhase::Thinking => t("Düşünüyor...", "Thinking..."),
            VoiceStagePhase::Speaking => t("Konuşuyor (Space ile kes)", "Speaking (Space to interrupt)"),
        }
    }

    pub fn primary_button_label(&self) -> &'static str {
        match self {
            VoiceStagePhase::Idle => t("Konuş", "Talk"),
            VoiceStagePhase::Listening => t("Gönder", "Send"),
            VoiceStagePhase::Thinking => t("Bekleniyor...", "Thinking..."),
            VoiceStagePhase::Speaking => t("Kes & Konuş", "Interrupt"),
        }
    }
}

/// Pure guard deciding whether Hands-Free mode should auto-rearm listening after TTS completes.
pub fn should_auto_rearm_after_tts(
    stage_visible: bool,
    hands_free: bool,
    muted: bool,
    phase: VoiceStagePhase,
    expected_gen: u64,
    current_gen: u64,
) -> bool {
    stage_visible
        && hands_free
        && !muted
        && phase == VoiceStagePhase::Idle
        && expected_gen == current_gen
}

/// Trims long responses into a crisp 2-3 line live caption strip for the Voice Stage.
pub fn format_voice_caption(text: &str, max_chars: usize) -> String {
    let compact = text
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with("```"))
        .collect::<Vec<_>>()
        .join(" ")
        .replace("**", "")
        .replace('`', "");
    let mut chars = compact.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}...", head.trim_end())
    } else {
        head
    }
}

pub struct VoiceStageCallbacks {
    pub on_dispatch_prompt: Rc<dyn Fn(String)>,
    pub on_back_to_chat: Rc<dyn Fn()>,
    pub on_open_voice_settings: Rc<dyn Fn()>,
}

#[derive(Clone)]
pub struct VoiceStageHandle {
    pub root: GtkBox,
    phase: Rc<Cell<VoiceStagePhase>>,
    hands_free: Rc<Cell<bool>>,
    muted: Rc<Cell<bool>>,
    turn_gen: Rc<Cell<u64>>,
    rms_source: Rc<RefCell<Arc<AtomicU32>>>,
    active_rec: Rc<RefCell<Option<ActiveRecording>>>,
    voice_speaker: VoiceSpeaker,
    store_rc: Rc<RefCell<LocalMemoryStore>>,
    fluid_cloud: FluidCloud,
    on_dispatch_prompt: Rc<dyn Fn(String)>,

    // Live UI widgets
    avatar: CompanionAvatarWidget,
    ring_area: DrawingArea,
    status_badge: Label,
    char_voice_lbl: Label,
    model_lbl: Label,
    pack_lbl: Label,
    user_caption_lbl: Label,
    assistant_caption_lbl: Label,
    handoff_btn: Button,
    primary_btn: Button,
    mute_btn: Button,
    hands_free_btn: Button,
}

impl VoiceStageHandle {
    pub fn build(
        window: &Window,
        store_rc: Rc<RefCell<LocalMemoryStore>>,
        voice_speaker: VoiceSpeaker,
        fluid_cloud: FluidCloud,
        callbacks: VoiceStageCallbacks,
    ) -> Self {
        let init_cfg = SolarConfig::load();
        let phase = Rc::new(Cell::new(VoiceStagePhase::Idle));
        let hands_free = Rc::new(Cell::new(true));
        let muted = Rc::new(Cell::new(false));
        let turn_gen = Rc::new(Cell::new(1u64));
        let rms_source: Rc<RefCell<Arc<AtomicU32>>> =
            Rc::new(RefCell::new(Arc::new(AtomicU32::new(0.0f32.to_bits()))));
        let active_rec: Rc<RefCell<Option<ActiveRecording>>> = Rc::new(RefCell::new(None));

        let root = GtkBox::new(Orientation::Vertical, 10);
        root.add_css_class("voice-stage-root");
        root.set_hexpand(true);
        root.set_vexpand(true);

        // 1. Quiet Voice Stage Topbar (Character/Voice pill · Model · Pack status · Back to Chat)
        let topbar = GtkBox::new(Orientation::Horizontal, 10);
        topbar.add_css_class("voice-stage-topbar");
        topbar.set_valign(Align::Center);

        let char_voice_lbl = Label::new(Some(""));
        char_voice_lbl.add_css_class("studio-card-title");
        char_voice_lbl.set_halign(Align::Start);
        topbar.append(&char_voice_lbl);

        let model_lbl = Label::new(Some(""));
        model_lbl.add_css_class("studio-model-readout");
        model_lbl.set_halign(Align::Start);
        topbar.append(&model_lbl);

        let pack_lbl = Label::new(Some(""));
        pack_lbl.add_css_class("voice-status-badge");
        pack_lbl.set_halign(Align::Start);
        topbar.append(&pack_lbl);

        let spacer = GtkBox::new(Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        topbar.append(&spacer);

        let back_btn = Button::with_label(t("Metne Dön", "Back to Chat"));
        back_btn.add_css_class("studio-secondary-btn");
        {
            let on_back = callbacks.on_back_to_chat.clone();
            back_btn.connect_clicked(move |_| on_back());
        }
        topbar.append(&back_btn);
        root.append(&topbar);

        // 2. Center Focal Point: 216x216 Cairo Reactive Voice Ring + Centered 112px Companion Avatar
        let center_box = GtkBox::new(Orientation::Vertical, 10);
        center_box.set_vexpand(true);
        center_box.set_valign(Align::Center);
        center_box.set_halign(Align::Center);

        let status_badge = Label::new(Some(VoiceStagePhase::Idle.status_label()));
        status_badge.add_css_class("voice-status-badge");
        status_badge.set_halign(Align::Center);
        center_box.append(&status_badge);

        let overlay = Overlay::new();
        overlay.set_halign(Align::Center);
        overlay.set_valign(Align::Center);
        overlay.set_size_request(216, 216);

        let ring_area = DrawingArea::new();
        ring_area.set_content_width(216);
        ring_area.set_content_height(216);
        ring_area.set_size_request(216, 216);
        overlay.set_child(Some(&ring_area));

        let avatar = CompanionAvatarWidget::new_with_glasses(
            init_cfg.omnibar.companion_shape,
            init_cfg.omnibar.companion_expression,
            &init_cfg.omnibar.companion_color,
            init_cfg.omnibar.wears_round_glasses(),
            112,
        );
        avatar.bind_window(window);
        let av_w = avatar.widget();
        av_w.set_halign(Align::Center);
        av_w.set_valign(Align::Center);
        overlay.add_overlay(av_w);

        center_box.append(&overlay);

        // 3. Live 2-3 Line Centered Caption Strip + Non-Blocking Rich Artifact Handoff Pill
        let caption_card = GtkBox::new(Orientation::Vertical, 6);
        caption_card.add_css_class("voice-caption-card");
        caption_card.set_size_request(560, -1);
        caption_card.set_halign(Align::Center);

        let user_caption_lbl = Label::new(Some(t(
            "Mikrofonu açtığında konuşman burada canlı görünür",
            "Your speech appears here once you start talking",
        )));
        user_caption_lbl.add_css_class("voice-caption-user");
        user_caption_lbl.set_wrap(true);
        user_caption_lbl.set_max_width_chars(68);
        user_caption_lbl.set_lines(2);
        user_caption_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        user_caption_lbl.set_justify(gtk4::Justification::Center);
        user_caption_lbl.set_halign(Align::Center);
        caption_card.append(&user_caption_lbl);

        let assistant_caption_lbl = Label::new(Some(t(
            "Hazırım — doğal konuş veya Eller Serbest modunu açık tut.",
            "Ready — speak naturally or keep Hands-Free mode enabled.",
        )));
        assistant_caption_lbl.add_css_class("voice-caption-assistant");
        assistant_caption_lbl.set_wrap(true);
        assistant_caption_lbl.set_max_width_chars(68);
        assistant_caption_lbl.set_lines(3);
        assistant_caption_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        assistant_caption_lbl.set_justify(gtk4::Justification::Center);
        assistant_caption_lbl.set_halign(Align::Center);
        caption_card.append(&assistant_caption_lbl);

        center_box.append(&caption_card);

        let handoff_btn = Button::with_label(t(
            "Sohbette görüntüle (onay / görsel hazır)",
            "View in Chat (approval / image ready)",
        ));
        handoff_btn.add_css_class("voice-handoff-pill");
        handoff_btn.set_halign(Align::Center);
        handoff_btn.set_visible(false);
        {
            let on_back_h = callbacks.on_back_to_chat.clone();
            handoff_btn.connect_clicked(move |_| on_back_h());
        }
        center_box.append(&handoff_btn);
        root.append(&center_box);

        // 4. Bottom Floating Control Dock (Mute · Primary Talk/Send/Interrupt · Hands-Free · Voice Settings)
        let dock = GtkBox::new(Orientation::Horizontal, 10);
        dock.add_css_class("voice-dock");
        dock.set_halign(Align::Center);
        dock.set_valign(Align::Center);
        dock.set_margin_bottom(6);

        let mute_btn = Button::with_label(t("Sesi Kapat", "Mute"));
        mute_btn.add_css_class("voice-dock-btn");
        dock.append(&mute_btn);

        let primary_btn = Button::with_label(VoiceStagePhase::Idle.primary_button_label());
        primary_btn.add_css_class("voice-primary-btn");
        primary_btn.set_tooltip_text(Some(t(
            "Konuşmayı başlat / gönder / kes (Space)",
            "Start / send / interrupt voice turn (Space)",
        )));
        dock.append(&primary_btn);

        let hands_free_btn = Button::with_label(t("Eller Serbest: Açık", "Hands-Free: On"));
        hands_free_btn.add_css_class("voice-dock-btn");
        hands_free_btn.add_css_class("voice-dock-active");
        hands_free_btn.set_tooltip_text(Some(t(
            "1.4 sn sessizlik sonrası otomatik gönder ve yanıt bitince tekrar dinle",
            "Auto-send after 1.4s of silence and auto-listen after reply finishes",
        )));
        dock.append(&hands_free_btn);

        let settings_btn = Button::with_label(t("Ses Ayarları", "Voice Settings"));
        settings_btn.add_css_class("voice-dock-btn");
        {
            let on_set = callbacks.on_open_voice_settings.clone();
            settings_btn.connect_clicked(move |_| on_set());
        }
        dock.append(&settings_btn);

        root.append(&dock);

        // Cairo 240x240 Reactive Voice Ring Draw Function
        let anim_tick: Rc<Cell<f64>> = Rc::new(Cell::new(0.0));
        let smooth_rms: Rc<Cell<f64>> = Rc::new(Cell::new(0.0));
        {
            let ph_d = phase.clone();
            let tick_d = anim_tick.clone();
            let rms_d = smooth_rms.clone();
            ring_area.set_draw_func(move |_, cr, w, h| {
                let wf = (w as f64).max(120.0);
                let hf = (h as f64).max(120.0);
                let cx = wf * 0.5;
                let cy = hf * 0.5;
                let base_r = (wf.min(hf) * 0.5) - 28.0; // sits calmly around 112px avatar (r=56)

                let app = SolarConfig::load().effective_appearance();
                let tk = resolve_theme_tokens(&app);
                let (ar, ag, ab) = tk.accent_rgb;
                let af_r = ar as f64 / 255.0;
                let af_g = ag as f64 / 255.0;
                let af_b = ab as f64 / 255.0;
                let t_sec = tick_d.get();
                let level = rms_d.get().clamp(0.0, 1.0);
                let cur_phase = ph_d.get();

                // Quiet architectural inner guide ring
                cr.set_line_width(1.2);
                if tk.is_light {
                    cr.set_source_rgba(0.04, 0.04, 0.06, 0.10);
                } else {
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.10);
                }
                cr.arc(cx, cy, base_r - 12.0, 0.0, std::f64::consts::TAU);
                let _ = cr.stroke();

                match cur_phase {
                    VoiceStagePhase::Idle => {
                        let breathe = (t_sec * 1.4).sin() * 2.2;
                        cr.set_line_width(1.6);
                        cr.set_source_rgba(af_r, af_g, af_b, 0.34);
                        cr.arc(cx, cy, base_r + breathe, 0.0, std::f64::consts::TAU);
                        let _ = cr.stroke();
                    }
                    VoiceStagePhase::Listening => {
                        // Outer reactive ring
                        let amp = (level * 3.8).clamp(0.05, 1.0);
                        cr.set_line_width(2.0);
                        cr.set_source_rgba(af_r, af_g, af_b, 0.28 + amp * 0.50);
                        cr.arc(cx, cy, base_r + amp * 6.0, 0.0, std::f64::consts::TAU);
                        let _ = cr.stroke();

                        // 40 radial acoustic bars driven by real-time 16 kHz PCM RMS
                        let bars = 40usize;
                        cr.set_line_width(2.2);
                        cr.set_line_cap(gtk4::cairo::LineCap::Round);
                        for i in 0..bars {
                            let angle = (i as f64 / bars as f64) * std::f64::consts::TAU
                                - std::f64::consts::FRAC_PI_2;
                            let harmonic = ((i as f64 * 0.65 + t_sec * 6.2).sin() * 0.5 + 0.5)
                                * 0.55
                                + ((i as f64 * 1.3 - t_sec * 4.1).cos() * 0.5 + 0.5) * 0.45;
                            let bar_len = 4.0 + amp * 22.0 * (0.25 + 0.75 * harmonic);
                            let r0 = base_r + 4.0;
                            let r1 = r0 + bar_len;
                            cr.set_source_rgba(af_r, af_g, af_b, 0.40 + amp * 0.52);
                            cr.move_to(cx + angle.cos() * r0, cy + angle.sin() * r0);
                            cr.line_to(cx + angle.cos() * r1, cy + angle.sin() * r1);
                            let _ = cr.stroke();
                        }
                    }
                    VoiceStagePhase::Thinking => {
                        // Calm rotating segmented cadence arcs
                        cr.set_line_width(3.0);
                        cr.set_line_cap(gtk4::cairo::LineCap::Round);
                        let base_angle = t_sec * 2.4;
                        for seg in 0..3 {
                            let start = base_angle + (seg as f64) * (std::f64::consts::TAU / 3.0);
                            let alpha = if seg == 0 { 0.88 } else { 0.34 };
                            cr.set_source_rgba(af_r, af_g, af_b, alpha);
                            cr.arc(cx, cy, base_r + 3.0, start, start + 1.15);
                            let _ = cr.stroke();
                        }
                    }
                    VoiceStagePhase::Speaking => {
                        // Smooth dual-harmonic acoustic cadence waves
                        let pulse_a = (t_sec * 4.8).sin() * 0.5 + 0.5;
                        let pulse_b = (t_sec * 7.2 + 1.1).sin() * 0.5 + 0.5;
                        cr.set_line_width(2.4);
                        cr.set_source_rgba(af_r, af_g, af_b, 0.78);
                        cr.arc(cx, cy, base_r + 3.0 + pulse_a * 8.0, 0.0, std::f64::consts::TAU);
                        let _ = cr.stroke();

                        cr.set_line_width(1.4);
                        cr.set_source_rgba(af_r, af_g, af_b, 0.32);
                        cr.arc(
                            cx,
                            cy,
                            base_r + 12.0 + pulse_b * 10.0,
                            0.0,
                            std::f64::consts::TAU,
                        );
                        let _ = cr.stroke();
                    }
                }
            });
        }

        // 30fps animation timer — strictly gated on `root.is_visible() && root.is_mapped()` (0% CPU when hidden)
        {
            let root_weak = root.downgrade();
            let ring_weak = ring_area.downgrade();
            let tick_t = anim_tick.clone();
            let rms_src_t = rms_source.clone();
            let smooth_t = smooth_rms.clone();
            let ph_t = phase.clone();
            glib::timeout_add_local(Duration::from_millis(33), move || {
                let Some(rt) = root_weak.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                if rt.is_visible() && rt.is_mapped() {
                    tick_t.set(tick_t.get() + 0.033);
                    let raw_rms = if ph_t.get() == VoiceStagePhase::Listening {
                        f32::from_bits(rms_src_t.borrow().load(Ordering::Relaxed)) as f64
                    } else {
                        0.0
                    };
                    let prev = smooth_t.get();
                    let next = if raw_rms > prev {
                        prev * 0.45 + raw_rms * 0.55
                    } else {
                        prev * 0.80 + raw_rms * 0.20
                    };
                    smooth_t.set(next);
                    if let Some(ra) = ring_weak.upgrade() {
                        ra.queue_draw();
                    }
                }
                glib::ControlFlow::Continue
            });
        }

        let handle = Self {
            root,
            phase,
            hands_free,
            muted,
            turn_gen,
            rms_source,
            active_rec,
            voice_speaker,
            store_rc,
            fluid_cloud,
            on_dispatch_prompt: callbacks.on_dispatch_prompt,
            avatar,
            ring_area,
            status_badge,
            char_voice_lbl,
            model_lbl,
            pack_lbl,
            user_caption_lbl,
            assistant_caption_lbl,
            handoff_btn,
            primary_btn,
            mute_btn,
            hands_free_btn,
        };

        // Wire dock buttons
        {
            let h_pri = handle.clone();
            handle.primary_btn.connect_clicked(move |_| {
                h_pri.trigger_primary_action();
            });
        }
        {
            let h_mute = handle.clone();
            handle.mute_btn.connect_clicked(move |_| {
                let next_muted = !h_mute.muted.get();
                h_mute.muted.set(next_muted);
                if next_muted {
                    h_mute.bump_gen();
                    h_mute.voice_speaker.stop();
                    if h_mute.phase.get() == VoiceStagePhase::Speaking {
                        h_mute.set_phase(VoiceStagePhase::Idle);
                    }
                    h_mute.mute_btn.set_label(t("Sesi Aç", "Unmute"));
                    h_mute.mute_btn.add_css_class("voice-dock-active");
                } else {
                    h_mute.mute_btn.set_label(t("Sesi Kapat", "Mute"));
                    h_mute.mute_btn.remove_css_class("voice-dock-active");
                }
            });
        }
        {
            let h_hf = handle.clone();
            handle.hands_free_btn.connect_clicked(move |_| {
                let next_hf = !h_hf.hands_free.get();
                h_hf.hands_free.set(next_hf);
                if next_hf {
                    h_hf.hands_free_btn
                        .set_label(t("Eller Serbest: Açık", "Hands-Free: On"));
                    h_hf.hands_free_btn.add_css_class("voice-dock-active");
                } else {
                    h_hf.hands_free_btn
                        .set_label(t("Eller Serbest: Kapalı", "Hands-Free: Off"));
                    h_hf.hands_free_btn.remove_css_class("voice-dock-active");
                }
            });
        }

        handle.refresh_meta();
        handle
    }

    fn bump_gen(&self) -> u64 {
        let g = self.turn_gen.get().wrapping_add(1);
        self.turn_gen.set(g);
        g
    }

    pub fn is_stage_visible(&self) -> bool {
        self.root.is_visible() && self.root.is_mapped()
    }

    pub fn set_phase(&self, next: VoiceStagePhase) {
        self.phase.set(next);
        self.status_badge.set_text(next.status_label());
        self.primary_btn.set_label(next.primary_button_label());
        self.primary_btn.remove_css_class("voice-recording");
        self.primary_btn.remove_css_class("voice-speaking");
        self.primary_btn.set_sensitive(next != VoiceStagePhase::Thinking);

        match next {
            VoiceStagePhase::Idle => {
                let cfg = SolarConfig::load();
                self.avatar.set_expression(cfg.omnibar.companion_expression);
            }
            VoiceStagePhase::Listening => {
                self.primary_btn.add_css_class("voice-recording");
                self.avatar.set_expression(CompanionExpression::Curious);
            }
            VoiceStagePhase::Thinking => {
                self.avatar.set_expression(CompanionExpression::Attentive);
            }
            VoiceStagePhase::Speaking => {
                self.primary_btn.add_css_class("voice-speaking");
                self.avatar.set_expression(CompanionExpression::Happy);
            }
        }
        self.ring_area.queue_draw();
    }

    pub fn refresh_meta(&self) {
        let cfg = SolarConfig::load();
        let voice_prof = resolve_voice_profile(&cfg.omnibar.effective_tts_voice());
        self.char_voice_lbl.set_text(&format!(
            "{} · {}",
            cfg.omnibar.effective_companion_name(),
            voice_prof.display_name
        ));
        self.model_lbl.set_text(&cfg.omnibar.effective_ai_model());

        let vs = VoicePackStatus::probe(&cfg.omnibar.ai_voice_stt_model);
        let status_txt = if vs.tts_ready_for(&cfg.omnibar.effective_tts_voice()) && vs.stt_ready() {
            t("Piper + Whisper hazır", "Piper + Whisper ready").to_string()
        } else if vs.tts_ready_for(&cfg.omnibar.effective_tts_voice()) {
            t("Piper TTS hazır · STT yedekli", "Piper TTS ready · STT fallback").to_string()
        } else {
            vs.status_summary()
        };
        self.pack_lbl.set_text(&status_txt);

        self.avatar.set_shape(cfg.omnibar.companion_shape);
        self.avatar.set_color(&cfg.omnibar.companion_color);
        self.avatar.set_glasses(cfg.omnibar.wears_round_glasses());
        if self.phase.get() == VoiceStagePhase::Idle {
            self.avatar.set_expression(cfg.omnibar.companion_expression);
        }

        // Sync latest transcript from LocalMemoryStore so captions reflect active chat
        let st = self.store_rc.borrow();
        if let Some(last_u) = st.messages.iter().rev().find(|m| m.role == ChatRole::User) {
            self.user_caption_lbl.set_text(&format!(
                "{}: {}",
                t("Sen", "You"),
                format_voice_caption(&last_u.content, 160)
            ));
        }
        if let Some(last_a) = st
            .messages
            .iter()
            .rev()
            .find(|m| m.role == ChatRole::Assistant)
        {
            self.assistant_caption_lbl
                .set_text(&format_voice_caption(&last_a.content, 240));
            let has_rich = !last_a.file_proposals.is_empty()
                || !last_a.command_proposals.is_empty()
                || !last_a.plan_cards.is_empty()
                || !last_a.generated_images.is_empty();
            self.handoff_btn.set_visible(has_rich);
        }
        self.ring_area.queue_draw();
    }

    /// Triggered by the center circular button or Spacebar when VoiceStage is visible.
    /// Supports instant TTS barge-in when Speaking, manual early send when Listening, or start when Idle.
    pub fn trigger_primary_action(&self) {
        match self.phase.get() {
            VoiceStagePhase::Speaking => {
                // Instant Barge-In: halt TTS and immediately begin listening
                self.bump_gen();
                self.voice_speaker.stop();
                self.start_listening();
            }
            VoiceStagePhase::Listening => {
                self.finish_listening_and_send();
            }
            VoiceStagePhase::Idle => {
                self.start_listening();
            }
            VoiceStagePhase::Thinking => {}
        }
    }

    pub fn start_listening(&self) {
        let cfg_check = SolarConfig::load().omnibar;
        if let Err(err) = crate::ai_privacy::ensure_ai_request_allowed(&cfg_check) {
            self.set_phase(VoiceStagePhase::Idle);
            self.assistant_caption_lbl.set_text(&err);
            self.fluid_cloud
                .pulse(&err, FluidCloudTone::Warning, false);
            return;
        }
        self.bump_gen();
        self.voice_speaker.stop();
        if let Some(old) = self.active_rec.borrow_mut().take() {
            old.cancel();
        }
        let hf = self.hands_free.get();
        match ActiveRecording::start_streaming_with_vad(hf) {
            Ok((rec, rms_atomic, vad_rx)) => {
                *self.rms_source.borrow_mut() = rms_atomic;
                *self.active_rec.borrow_mut() = Some(rec);
                self.set_phase(VoiceStagePhase::Listening);
                self.user_caption_lbl.set_text(if hf {
                    t(
                        "Dinliyorum — konuşman bitince 1.4 sn sonra otomatik gönderirim...",
                        "Listening — will send automatically 1.4s after you finish speaking...",
                    )
                } else {
                    t(
                        "Dinliyorum — göndermek için Space veya Gönder düğmesine bas...",
                        "Listening — press Space or Send when finished...",
                    )
                });
                self.fluid_cloud.pulse(
                    t("Sesli sohbet dinliyor", "Voice chat listening"),
                    FluidCloudTone::Info,
                    false,
                );

                // Listen for VAD AutoEndpoint signal on the GTK main loop
                let expected_gen = self.turn_gen.get();
                let h_vad = self.clone();
                glib::spawn_future_local(async move {
                    if vad_rx.recv().await.is_ok()
                        && h_vad.turn_gen.get() == expected_gen
                        && h_vad.phase.get() == VoiceStagePhase::Listening
                    {
                        h_vad.finish_listening_and_send();
                    }
                });
            }
            Err(err) => {
                self.set_phase(VoiceStagePhase::Idle);
                self.assistant_caption_lbl.set_text(&err);
                self.fluid_cloud
                    .pulse(&err, FluidCloudTone::Danger, false);
            }
        }
    }

    pub fn finish_listening_and_send(&self) {
        let Some(rec) = self.active_rec.borrow_mut().take() else {
            if self.phase.get() == VoiceStagePhase::Listening {
                self.set_phase(VoiceStagePhase::Idle);
            }
            return;
        };
        let gen = self.bump_gen();
        self.set_phase(VoiceStagePhase::Thinking);
        self.user_caption_lbl
            .set_text(t("Ses metne dönüştürülüyor...", "Transcribing speech..."));

        let omnibar_cfg = SolarConfig::load().omnibar;
        let secrets = BlazeAiSecrets::load();
        let (tx, rx) = async_channel::bounded::<Result<String, String>>(1);
        std::thread::spawn(move || {
            let _ = tx.send_blocking(rec.stop_and_transcribe_for_cfg(&omnibar_cfg, &secrets));
        });

        let h_done = self.clone();
        glib::spawn_future_local(async move {
            match rx.recv().await {
                Ok(Ok(transcript)) => {
                    if h_done.turn_gen.get() != gen {
                        return;
                    }
                    h_done.user_caption_lbl.set_text(&format!(
                        "{}: {}",
                        t("Sen", "You"),
                        format_voice_caption(&transcript, 160)
                    ));
                    h_done.assistant_caption_lbl.set_text(t(
                        "Yanıt hazırlanıyor...",
                        "Preparing response...",
                    ));
                    (h_done.on_dispatch_prompt)(transcript);
                }
                Ok(Err(err)) => {
                    if h_done.turn_gen.get() != gen {
                        return;
                    }
                    h_done.set_phase(VoiceStagePhase::Idle);
                    h_done.user_caption_lbl.set_text(&err);
                    h_done
                        .fluid_cloud
                        .pulse(&err, FluidCloudTone::Warning, false);
                }
                Err(_) => {
                    if h_done.turn_gen.get() == gen {
                        h_done.set_phase(VoiceStagePhase::Idle);
                    }
                }
            }
        });
    }

    /// Called by `omnibar.rs` whenever an assistant reply completes.
    /// Returns `true` if VoiceStage took ownership of speaking the reply aloud.
    pub fn on_assistant_reply_ready(
        &self,
        speaker: &str,
        reply_text: &str,
        has_rich_artifacts: bool,
    ) -> bool {
        let cap = format_voice_caption(reply_text, 240);
        if !cap.is_empty() {
            let formatted = if ui_lang().is_tr() {
                format!("{}: {}", speaker, cap)
            } else {
                format!("{}: {}", speaker, cap)
            };
            self.assistant_caption_lbl.set_text(&formatted);
        }
        self.handoff_btn.set_visible(has_rich_artifacts);

        if !self.is_stage_visible() {
            if self.phase.get() == VoiceStagePhase::Thinking {
                self.set_phase(VoiceStagePhase::Idle);
            }
            return false;
        }

        if self.muted.get() || reply_text.trim().is_empty() {
            self.set_phase(VoiceStagePhase::Idle);
            return true;
        }

        let cfg = SolarConfig::load();
        let gen = self.bump_gen();
        let (stx, srx) = async_channel::bounded::<()>(1);
        match self.voice_speaker.speak_async(
            reply_text.to_string(),
            cfg.omnibar.effective_tts_voice(),
            move || {
                let _ = stx.send_blocking(());
            },
        ) {
            Ok(()) => {
                self.set_phase(VoiceStagePhase::Speaking);
                let h_after = self.clone();
                glib::spawn_future_local(async move {
                    let _ = srx.recv().await;
                    if h_after.turn_gen.get() != gen {
                        return;
                    }
                    h_after.set_phase(VoiceStagePhase::Idle);

                    // Hands-Free auto-rearm after 600ms quiet breath
                    let h_rearm = h_after.clone();
                    glib::timeout_add_local_once(Duration::from_millis(600), move || {
                        if should_auto_rearm_after_tts(
                            h_rearm.is_stage_visible(),
                            h_rearm.hands_free.get(),
                            h_rearm.muted.get(),
                            h_rearm.phase.get(),
                            gen,
                            h_rearm.turn_gen.get(),
                        ) {
                            h_rearm.start_listening();
                        }
                    });
                });
                true
            }
            Err(_) => {
                // Piper TTS not installed yet — show readable caption gracefully without crashing
                self.set_phase(VoiceStagePhase::Idle);
                true
            }
        }
    }

    pub fn notify_handoff_ready(&self, label: Option<&str>) {
        if let Some(txt) = label {
            self.handoff_btn.set_label(txt);
        }
        self.handoff_btn.set_visible(true);
    }

    pub fn on_error(&self, err_msg: &str) {
        if self.phase.get() == VoiceStagePhase::Thinking {
            self.set_phase(VoiceStagePhase::Idle);
        }
        self.assistant_caption_lbl
            .set_text(&format_voice_caption(err_msg, 180));
    }

    pub fn cancel_active_capture(&self) {
        self.bump_gen();
        if let Some(rec) = self.active_rec.borrow_mut().take() {
            rec.cancel();
        }
        if self.phase.get() == VoiceStagePhase::Listening {
            self.set_phase(VoiceStagePhase::Idle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_stage_phase_labels_and_caption_formatter_work() {
        assert!(!VoiceStagePhase::Idle.status_label().is_empty());
        assert!(!VoiceStagePhase::Listening.primary_button_label().is_empty());
        assert!(!VoiceStagePhase::Speaking.primary_button_label().is_empty());

        let sample = "**Merhaba** BlazeOS!\n```rust\nfn hidden() {}\n```\nSesli sohbet hazır.";
        let cap = format_voice_caption(sample, 120);
        assert!(cap.contains("Merhaba BlazeOS!"));
        assert!(!cap.contains("**"));

        let long = "a".repeat(300);
        let trunc = format_voice_caption(&long, 40);
        assert!(trunc.ends_with("..."));
        assert!(trunc.chars().count() <= 43);
    }

    #[test]
    fn hands_free_auto_rearm_guard_respects_visibility_mute_and_barge_in_gen() {
        assert!(should_auto_rearm_after_tts(
            true,
            true,
            false,
            VoiceStagePhase::Idle,
            5,
            5
        ));
        // Hidden stage must NOT auto-rearm
        assert!(!should_auto_rearm_after_tts(
            false,
            true,
            false,
            VoiceStagePhase::Idle,
            5,
            5
        ));
        // Muted or hands_free=false must NOT auto-rearm
        assert!(!should_auto_rearm_after_tts(
            true,
            false,
            false,
            VoiceStagePhase::Idle,
            5,
            5
        ));
        assert!(!should_auto_rearm_after_tts(
            true,
            true,
            true,
            VoiceStagePhase::Idle,
            5,
            5
        ));
        // Barge-in bumped turn_gen -> stale timer must NOT fire
        assert!(!should_auto_rearm_after_tts(
            true,
            true,
            false,
            VoiceStagePhase::Idle,
            5,
            6
        ));
    }
}
