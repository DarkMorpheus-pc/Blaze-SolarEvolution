// ==============================================================================
// Blaze AI Motion — Native GTK4 Studio Views, Character Switcher & Modals
// - 5 full studio views: Workspace (managed in omnibar.rs), Local Models,
//   API & Providers, Real Local Usage (+ 52-week Cairo heatmap), Theme Studio
// - Top-bar 6-character BlazeAI switcher with live mini Cairo vector avatars
// - Split-pane Studio Settings modal (Genel, Ses & Beyin, Hafıza & Kurallar,
//   Tarayıcı CDP, Kısayollar) wired to real SolarConfig / BrainStore / Piper
// - Searchable Ctrl+K Command Palette modal
// ==============================================================================

use crate::agent_tools::launch_approved_command_in_terminal;
use crate::ai_privacy::ensure_cyber_local_llm_only;
use crate::blazeai::{
    apply_cyber_mode_toggle, curated_models_for_provider, discover_active_qemu_run_dir,
    probe_ollama_models, probe_provider_models_for_cfg, validate_http_url, BlazeAiSecrets,
    LocalMemoryStore,
};
use crate::brain_store::BrainStore;
use crate::browser_cdp::{
    blazeai_chrome_profile_dir, ensure_cdp_chrome_ready, find_chrome_binary, list_cdp_tabs,
    CDP_DEFAULT_PORT,
};
use crate::companion_avatar::{
    build_static_mini_avatar_for_cfg, resolve_character_visuals, CompanionAvatarWidget,
};
use crate::cyber_engine::default_cyber_traces_dir;
use crate::cyber_tools::{invoke_qemu_bridge_json, resolve_cyber_qemu_bridge_bin};
use crate::living_flow::{FluidCloud, FluidCloudTone};
use crate::local_ai::{
    delete_ollama_model, ensure_ollama_serving, find_ollama_binary, import_local_gguf_model,
    install_userspace_ollama, is_catalog_tag_installed, is_ollama_serving, pull_ollama_model,
    tier_by_id, validate_ollama_model_tag, HardwareProfile, LocalModelFamily, LocalModelTier,
    PullProgress, LOCAL_EXPERT_MODELS, LOCAL_MODEL_TIERS,
};
use crate::studio_theme::{
    build_usage_heatmap_canvas, compute_local_usage_snapshot, format_compact_tokens,
    generate_rust_theme_struct, generate_studio_gtk4_css, studio_density_label,
    studio_radius_label, LiveStudioCssManager,
};
use crate::subagent_router::RosterEngineeringRole;
use crate::sysdebug::{
    format_sysdoctor_for_prompt, run_full_sysdoctor_snapshot, run_probe, SysDebugProbe,
    SysDebugProbeResult,
};
use crate::voice_pipeline::{
    install_turkish_tts_pack, install_whisper_stt_model, launch_install_whisper_cpp_in_terminal,
    VoicePackStatus, VoiceProfile, VoiceSpeaker, VOICE_PROFILES,
};
use crate::workspace_agent::build_command_approval_proposal;
use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Box as GtkBox, Button, CheckButton, DropDown, Entry, EventControllerKey, Expander, FileDialog,
    FileFilter, Grid, IconTheme, Image, Label, Orientation, PasswordEntry, Popover, ProgressBar,
    Scale, ScrolledWindow, Separator, SpinButton, Stack, StringList, Switch, TextView, Window,
};
use solar_common::{
    normalize_hex_color, save_ui_language_pref, t, ui_lang, AgentPermissionMode, AiBrainMode,
    AiDigestInterval, BlazeAiProvider, BlazeAppearanceConfig, BlazeThemeCategory, BlazeThemePreset,
    ChatParticipant, CompanionCharacter, CompanionExpression, CyberExecutionProfile,
    CyberQemuTargetMode, CyberSecurityConfig, CyberTargetScope, ImageBackendPref, LiveVisionMode,
    OmnibarConfig, PerformanceProfile, SolarConfig, StudioDensityMode, StudioRadiusScale,
    SubtitleEngineMode, SubtitleOverlayMode, UiLanguagePref, BLAZE_ACCENT_SWATCHES,
};
use std::cell::{Cell, RefCell};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub fn permission_mode_title(mode: AgentPermissionMode) -> &'static str {
    match mode {
        AgentPermissionMode::RequestReview => t("İnceleme İste", "Request Review"),
        AgentPermissionMode::Default => t("Varsayılan", "Default"),
        AgentPermissionMode::Auto => t("Otomatik", "Auto"),
        AgentPermissionMode::Turbo => t("Turbo", "Turbo"),
    }
}

pub fn permission_mode_description(mode: AgentPermissionMode) -> &'static str {
    match mode {
        AgentPermissionMode::RequestReview => t(
            "Her komut ve yazma işlemi onay gerektirir.",
            "Every command and file write requires explicit approval.",
        ),
        AgentPermissionMode::Default => t(
            "Hassas işlemlerden ve yazmalardan önce sorar.",
            "Asks before sensitive actions and file writes.",
        ),
        AgentPermissionMode::Auto => t(
            "Güvenli araç ve komutları otomatik karar vererek çalıştırır.",
            "Automatically runs safe tools and workspace commands.",
        ),
        AgentPermissionMode::Turbo => t(
            "Çekirdek güvenlik kalkanı hariç tüm komutları kısıtsız çalıştırır.",
            "Runs all commands unrestricted except the core safety shield.",
        ),
    }
}

pub fn provider_display_name(prov: BlazeAiProvider) -> &'static str {
    match prov {
        BlazeAiProvider::Gemini => "Google Gemini",
        BlazeAiProvider::OpenAi => "OpenAI",
        BlazeAiProvider::Anthropic => "Anthropic Claude",
        BlazeAiProvider::OpenAiCompatible => t("OpenAI uyumlu URL", "OpenAI-Compatible URL"),
        BlazeAiProvider::Ollama => t("Yerel Ollama", "Local Ollama"),
    }
}

pub fn character_role_title(ch: CompanionCharacter) -> &'static str {
    match ch {
        CompanionCharacter::Persephone => t("Dost Canlısı Sohbet", "Friendly Companion"),
        CompanionCharacter::Koz => t("Sert ve Esprili Eleştirmen", "Sharp & Witty Critic"),
        CompanionCharacter::Solar => t("Sakin Motivasyon ve Şarkı", "Calm Motivation & Lyrics"),
        CompanionCharacter::Stolas => t("Ansiklopedik Öğretmen", "Encyclopedic Tutor"),
        CompanionCharacter::Kivilcim => t("Hızlı ve Doğrudan Çözüm", "Fast & Direct Solutions"),
        CompanionCharacter::Sis => t("Tam Mizah ve Eğlence", "Pure Humor & Fun"),
    }
}

pub fn character_focus_summary(ch: CompanionCharacter) -> &'static str {
    match ch {
        CompanionCharacter::Persephone => t(
            "Dost canlısı sohbet eder; sorularında samimi ve mizahi bir dille yardımcı olur.",
            "Friendly conversationalist; helps with your questions in a warm, light-hearted tone.",
        ),
        CompanionCharacter::Koz => t(
            "Kod ve sistem hatalarını sert ama esprili bir dille yüzüne vurur, ardından sağlam çözümü gösterir.",
            "Calls out code and system mistakes bluntly with sharp wit, then gives a rock-solid fix.",
        ),
        CompanionCharacter::Solar => t(
            "Sakin bir üslupla motive eder, moral verir ve istendiğinde şarkı sözleri söyler.",
            "Motivates with a calm voice, lifts your spirits, and writes lyrics whenever you ask.",
        ),
        CompanionCharacter::Stolas => t(
            "Karmaşık matematik, kod ve ülke sınav konularını web'den araştırıp doğrudan cevap yerine nedenleriyle öğretir.",
            "Researches complex math, code, and exam topics online and teaches the reasoning step by step.",
        ),
        CompanionCharacter::Kivilcim => t(
            "Uzun açıklama yapmaz; kod hatası veya teknik soruda doğrudan düzeltilmiş kodu ve net cevabı verir.",
            "Skips the fluff; gives you the fixed code and direct technical answer right away.",
        ),
        CompanionCharacter::Sis => t(
            "Tamamen mizah ve eğlence odaklıdır; şakalar yaparak yakın bir arkadaş gibi sohbet eder.",
            "All about humor and fun; jokes around and chats like a close friend.",
        ),
    }
}

pub fn expression_title(expr: CompanionExpression) -> &'static str {
    match expr {
        CompanionExpression::Attentive => t("Dikkatli Koruyucu", "Attentive Guardian"),
        CompanionExpression::Neutral => t("Dingin Rehber", "Calm Guide"),
        CompanionExpression::Happy => t("Sıcak Eşlikçi", "Warm Companion"),
        CompanionExpression::Proud => t("Güvenilir Usta", "Trusted Master"),
        CompanionExpression::Laughing => t("Neşeli Ortak", "Cheerful Partner"),
        CompanionExpression::Angry => t("Sert Eleştirmen", "Blunt Critic"),
        CompanionExpression::Suspicious => t("Şüpheci Denetçi", "Skeptical Auditor"),
        CompanionExpression::Unimpressed => t("Kuru Realist", "Dry Realist"),
        CompanionExpression::Curious => t("Meraklı Araştırmacı", "Curious Researcher"),
        CompanionExpression::Excited => t("Çevik Üretici", "Agile Builder"),
        CompanionExpression::Surprised => t("Keskin Gözlemci", "Sharp Observer"),
        CompanionExpression::Confused => t("Sokratik Sorgulayıcı", "Socratic Questioner"),
        CompanionExpression::Sad => t("Empatik Onarıcı", "Empathetic Healer"),
        CompanionExpression::Scared => t("İhtiyatlı Bekçi", "Cautious Sentinel"),
        CompanionExpression::Shy => t("Sessiz Minimalist", "Quiet Minimalist"),
        CompanionExpression::Sleepy => t("Gece Nöbetçisi", "Night Watch"),
    }
}

pub fn expression_meaning(expr: CompanionExpression) -> &'static str {
    match expr {
        CompanionExpression::Attentive => t(
            "Dengeli, dost canlısı ve korumacı; riskli adımlarda nazikçe uyarır, net rehberlik sunar",
            "Balanced, friendly, and protective; gently warns on risky steps and gives clear guidance",
        ),
        CompanionExpression::Neutral => t(
            "Sakin, tarafsız, tam kararında ve abartısız açıklamalar yapar",
            "Calm, neutral, and measured explanations without fluff",
        ),
        CompanionExpression::Happy => t(
            "Yapıcı, destekleyici ve motive edici; laf kalabalığı yapmayan dostane üslup",
            "Constructive, supportive, and motivating with a friendly, concise tone",
        ),
        CompanionExpression::Proud => t(
            "Temiz mimariyi ve doğru mühendislik alışkanlıklarını takdir eden olgun rehber",
            "Seasoned guide who values clean architecture and sound engineering habits",
        ),
        CompanionExpression::Laughing => t(
            "Samimi, hafif esprili ama teknik konuda keskin ve pratik",
            "Warm and lightly witty while staying technically sharp and practical",
        ),
        CompanionExpression::Angry => t(
            "Ciddi, doğrudan ve tavizsiz eleştirmen; zayıf fikirleri ve güvenlik hatalarını açıkça söyler",
            "Direct, uncompromising critic who calls out weak ideas and security flaws plainly",
        ),
        CompanionExpression::Suspicious => t(
            "Güvenlik ve gizlilik odaklı; her komutu ve izin talebini sorgulayan temkinli analist",
            "Security- and privacy-first analyst who questions every command and permission",
        ),
        CompanionExpression::Unimpressed => t(
            "Sıfır heyecan, en kısa yoldan soğukkanlı gerçekçi değerlendirme ve eleştiri",
            "Zero hype, straight-to-the-point realist evaluation and feedback",
        ),
        CompanionExpression::Curious => t(
            "Neden-sonuç ilişkilerini kurcalayan, alternatif yolları karşılaştıran analitik kaşif",
            "Analytical explorer who digs into cause and effect and compares alternatives",
        ),
        CompanionExpression::Excited => t(
            "Hızlı prototipleme ve pratik çözüm odaklı dinamik yardımcı",
            "Dynamic helper focused on rapid prototyping and practical solutions",
        ),
        CompanionExpression::Surprised => t(
            "Beklenmedik kenar durumlarını ve gözden kaçan ayrıntıları yakalayan gözlemci",
            "Keen observer who catches unexpected edge cases and subtle details",
        ),
        CompanionExpression::Confused => t(
            "Belirsiz varsayımları netleştiren, adım adım doğrulayarak ilerleyen düşünür",
            "Careful thinker who clarifies assumptions and verifies step by step",
        ),
        CompanionExpression::Sad => t(
            "Hata ayıklama ve çökme anlarında sakinleştirici, sabırlı kurtarma rehberi",
            "Calm, patient recovery guide during crashes and tough debugging sessions",
        ),
        CompanionExpression::Scared => t(
            "Veri kaybı ve sistem bozulmasına karşı ekstra korumacı, yedekleme hatırlatan nöbetçi",
            "Extra cautious sentinel against data loss who always reminds you about backups",
        ),
        CompanionExpression::Shy => t(
            "Yalnızca sorulanı en az kelimeyle, sessiz ve öz biçimde yanıtlar",
            "Quiet minimalist who answers exactly what was asked in as few words as possible",
        ),
        CompanionExpression::Sleepy => t(
            "Gece geç saat çalışmalarına uygun dingin, kısa ve yormayan özet yanıtlar",
            "Calm, concise, low-noise summaries suited for late-night sessions",
        ),
    }
}

pub fn effective_companion_subtitle_i18n(cfg: &OmnibarConfig) -> &'static str {
    if let Some(ch) = cfg.active_character() {
        character_role_title(ch)
    } else {
        expression_title(cfg.companion_expression)
    }
}

pub fn effective_companion_summary_i18n(cfg: &OmnibarConfig) -> &'static str {
    if let Some(ch) = cfg.active_character() {
        character_focus_summary(ch)
    } else {
        expression_meaning(cfg.companion_expression)
    }
}

pub fn active_project_label_i18n(cfg: &OmnibarConfig) -> String {
    if cfg.ai_active_project_dir.trim().is_empty() {
        t("Proje yok", "No Project").to_string()
    } else {
        cfg.active_project_label()
    }
}

pub fn local_tier_label(tier: &LocalModelTier) -> &'static str {
    match tier.tier_id {
        "2b" => t("1.5B–2B · Ultra Hafif", "1.5B–2B · Ultra Light"),
        "4b" => t("4B · Dengeli Hafif", "4B · Balanced Light"),
        "8b" => t("8B–9B · Önerilen", "8B–9B · Recommended"),
        "12b" => t("12B · Yüksek Türkçe", "12B · High Fluency"),
        "14b" => t("14B–16B · İş İstasyonu", "14B–16B · Workstation"),
        _ => tier.label_tr,
    }
}

pub fn local_tier_desc(tier: &LocalModelTier) -> &'static str {
    match tier.tier_id {
        "2b" => t(
            "Eski veya harici GPU'suz sistemler için CPU'da bile akıcı",
            "Smooth even on CPU for older systems or machines without a discrete GPU",
        ),
        "4b" => t(
            "8 GB RAM laptoplarda hızlı Türkçe yanıt, görsel ve ajan desteği",
            "Fast responses with vision and agent support on 8 GB RAM laptops",
        ),
        "8b" => t(
            "BlazeOS varsayılan önerisi: hibrit düşünme, ekran okuma ve araçlar",
            "BlazeOS default pick: hybrid thinking, screen vision, and agent tools",
        ),
        "12b" => t(
            "Güçlü GPU (12 GB VRAM) için akıcı Türkçe ve çok modlu analiz",
            "Fluid multilingual and multimodal analysis for 12 GB VRAM GPUs",
        ),
        "14b" => t(
            "İş istasyonu / 16 GB VRAM için derin kodlama ve araştırma",
            "Deep coding and research for workstations with 16 GB+ VRAM",
        ),
        _ => tier.desc_tr,
    }
}

pub fn hardware_profile_summary(hw: &HardwareProfile) -> String {
    let ram_gb = (hw.ram_mb + 512) / 1024;
    let rec_label = tier_by_id(hw.recommended_tier_id)
        .map(|tier| tier.primary_tag)
        .unwrap_or("qwen3.5:9b");
    let rec_lbl = t("Önerilen", "Recommended");
    if hw.vram_mb >= 1024 && !hw.gpu_name.is_empty() {
        let vram_gb = (hw.vram_mb + 512) / 1024;
        format!(
            "{} GB RAM · {} ({} GB VRAM) · {}: {}",
            ram_gb, hw.gpu_name, vram_gb, rec_lbl, rec_label
        )
    } else if !hw.gpu_name.is_empty() {
        format!(
            "{} GB RAM · {} · {}: {}",
            ram_gb, hw.gpu_name, rec_lbl, rec_label
        )
    } else {
        format!("{} GB RAM · {}: {}", ram_gb, rec_lbl, rec_label)
    }
}

pub fn voice_profile_tone(prof: &VoiceProfile) -> &'static str {
    match prof.id {
        "aura" => t("Sıcak & Dengeli", "Warm & Balanced"),
        "poyraz" => t("Derin & Kararlı", "Deep & Steady"),
        "atlas" => t("Akıcı & Öğretici", "Fluid & Clear"),
        "lira" => t("Dingin & Huzurlu", "Calm & Soothing"),
        "vega" => t("Çevik & Hızlı", "Brisk & Agile"),
        "mika" => t("Canlı & Esprili", "Lively & Playful"),
        _ => prof.tone_tr,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StudioViewId {
    Workspace,
    Voice,
    Models,
    Providers,
    Usage,
    Theme,
    Agents,
    Plugins,
}

impl StudioViewId {
    pub const ALL: [StudioViewId; 8] = [
        StudioViewId::Workspace,
        StudioViewId::Voice,
        StudioViewId::Models,
        StudioViewId::Providers,
        StudioViewId::Usage,
        StudioViewId::Theme,
        StudioViewId::Agents,
        StudioViewId::Plugins,
    ];

    pub fn from_cli_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "workspace" | "chat" | "calisma" => Some(StudioViewId::Workspace),
            "voice" | "ses" => Some(StudioViewId::Voice),
            "models" | "modeller" => Some(StudioViewId::Models),
            "providers" | "api" => Some(StudioViewId::Providers),
            "usage" | "kullanim" => Some(StudioViewId::Usage),
            "theme" | "tema" => Some(StudioViewId::Theme),
            "agents" | "ajanlar" | "sysdoctor" | "sysdebug" => Some(StudioViewId::Agents),
            "plugins" | "eklentiler" | "mcp" => Some(StudioViewId::Plugins),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            StudioViewId::Workspace => "workspace",
            StudioViewId::Voice => "voice",
            StudioViewId::Models => "models",
            StudioViewId::Providers => "providers",
            StudioViewId::Usage => "usage",
            StudioViewId::Theme => "theme",
            StudioViewId::Agents => "agents",
            StudioViewId::Plugins => "plugins",
        }
    }

    pub fn title(&self) -> &'static str {
        match self {
            StudioViewId::Workspace => t("Çalışma Alanı", "Workspace"),
            StudioViewId::Voice => t("Sesli Sohbet", "Voice Chat"),
            StudioViewId::Models => t("Yerel Modeller", "Local Models"),
            StudioViewId::Providers => t("API & Sağlayıcılar", "API & Providers"),
            StudioViewId::Usage => t("Kullanım", "Usage"),
            StudioViewId::Theme => t("Tema Stüdyosu", "Theme Studio"),
            StudioViewId::Agents => t("Ajanlar & SysDoctor", "Agents & SysDoctor"),
            StudioViewId::Plugins => t("Eklentiler & MCP", "Plugins & MCP"),
        }
    }

    pub fn title_tr(&self) -> &'static str {
        self.title()
    }

    pub fn icon_candidates(&self) -> &'static [&'static str] {
        match self {
            StudioViewId::Workspace => &["utilities-terminal-symbolic", "applications-system-symbolic"],
            StudioViewId::Voice => &[
                "audio-input-microphone-symbolic",
                "microphone-sensitivity-high-symbolic",
                "audio-headphones-symbolic",
            ],
            StudioViewId::Models => &["computer-symbolic", "drive-harddisk-symbolic"],
            StudioViewId::Providers => &["dialog-password-symbolic", "network-server-symbolic"],
            StudioViewId::Usage => &["utilities-system-monitor-symbolic", "view-grid-symbolic"],
            StudioViewId::Theme => &["preferences-desktop-theme-symbolic", "applications-graphics-symbolic"],
            StudioViewId::Agents => &[
                "applications-engineering-symbolic",
                "system-run-symbolic",
                "utilities-terminal-symbolic",
            ],
            StudioViewId::Plugins => &[
                "application-x-addon-symbolic",
                "network-wired-symbolic",
                "preferences-system-network-symbolic",
            ],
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
// CYBER MODE UI HELPERS (Non-Chatbot Banner, 3-Character Lock & Manifest Import)
// ==============================================================================

pub fn cyber_mode_banner_copy() -> (&'static str, &'static str) {
    if ui_lang().is_en() {
        (
            "You are not in chatbot mode",
            "Blaze Cyber Security Audit Engine active — Local Multi-LoRA + Evidence Gate engaged (Persephone, Stolas, Köz)",
        )
    } else {
        (
            "Şu an chatbot modunda değilsiniz",
            "Blaze Siber Güvenlik Denetim Motoru aktif — Yerel Multi-LoRA + Kanıt Doğrulama devrede (Persephone, Stolas, Köz)",
        )
    }
}

pub fn cyber_character_locked_tooltip() -> &'static str {
    t(
        "Siber Güvenlik Modu yalnızca Persephone, Stolas ve Köz tarafından desteklenir",
        "Cyber Security Mode is supported exclusively by Persephone, Stolas, and Köz",
    )
}

pub fn filter_cyber_group_characters(chars: &[CompanionCharacter]) -> Vec<CompanionCharacter> {
    chars
        .iter()
        .copied()
        .filter(|c| c.supports_cyber_mode())
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CyberAdapterSlot {
    Sast,
    VmProbe,
    CveWeb,
    Verifier,
}

impl CyberAdapterSlot {
    fn from_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "sast_code" | "sast" | "lora_sast" => Some(Self::Sast),
            "vm_probe" | "vm" | "lora_vm_probe" => Some(Self::VmProbe),
            "cve_web" | "cve" | "threat_intel" | "lora_cve_web" => Some(Self::CveWeb),
            "repro_verifier" | "verifier" | "repro" | "lora_verifier" => Some(Self::Verifier),
            _ => None,
        }
    }
}

fn extract_adapter_spec_from_value(val: &serde_json::Value) -> Option<(String, Option<u8>)> {
    match val {
        serde_json::Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some((trimmed.to_string(), None))
            }
        }
        serde_json::Value::Object(map) => {
            let adapter = ["adapter", "lora_adapter", "path", "filename", "id"]
                .iter()
                .find_map(|k| map.get(*k).and_then(|v| v.as_str()))
                .map(str::trim)
                .filter(|s| !s.is_empty())?
                .to_string();
            let scale = map
                .get("scale_pct")
                .and_then(|v| v.as_u64())
                .map(|n| n.clamp(1, 100) as u8);
            Some((adapter, scale))
        }
        _ => None,
    }
}

/// Validates and imports a `blaze_cyber_manifest.json` bundle definition into `CyberSecurityConfig`.
/// Strictly enforces loopback-only endpoints via `ensure_cyber_local_llm_only` and leaves `cfg`
/// untouched if any field fails validation.
pub fn import_blaze_cyber_manifest_json(
    raw_json: &str,
    cfg: &mut CyberSecurityConfig,
) -> Result<(), String> {
    let root: serde_json::Value = serde_json::from_str(raw_json.trim())
        .map_err(|e| format!("Invalid blaze_cyber_manifest.json: {}", e))?;
    let obj = root
        .as_object()
        .ok_or_else(|| "Manifest root must be a JSON object".to_string())?;

    let specialist_base_url = obj
        .get("specialist_base_url")
        .or_else(|| obj.get("base_url"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Manifest missing non-empty 'specialist_base_url'".to_string())?
        .trim_end_matches('/')
        .to_string();

    ensure_cyber_local_llm_only(BlazeAiProvider::OpenAiCompatible, &specialist_base_url)?;

    let orchestrator_url = obj
        .get("orchestrator_base_url")
        .or_else(|| obj.get("orchestrator_url"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.trim_end_matches('/').to_string());
    if let Some(ref orch_u) = orchestrator_url {
        ensure_cyber_local_llm_only(BlazeAiProvider::OpenAiCompatible, orch_u)?;
    }

    let preset_path = [
        "llama_server_preset_path",
        "preset_ini",
        "preset_path",
        "cyber_models_ini",
    ]
    .iter()
    .find_map(|k| obj.get(*k).and_then(|v| v.as_str()))
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(str::to_string);

    let orchestrator_model = obj
        .get("orchestrator_model")
        .or_else(|| obj.get("cybercore_model"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let specialist_base_model = obj
        .get("specialist_base_model")
        .or_else(|| obj.get("specialist_model"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let mut sast: Option<(String, Option<u8>)> = None;
    let mut vm_probe: Option<(String, Option<u8>)> = None;
    let mut cve_web: Option<(String, Option<u8>)> = None;
    let mut verifier: Option<(String, Option<u8>)> = None;

    let mut assign_slot = |slot: CyberAdapterSlot, spec: (String, Option<u8>)| match slot {
        CyberAdapterSlot::Sast => sast = Some(spec),
        CyberAdapterSlot::VmProbe => vm_probe = Some(spec),
        CyberAdapterSlot::CveWeb => cve_web = Some(spec),
        CyberAdapterSlot::Verifier => verifier = Some(spec),
    };

    if let Some(adapters_val) = obj.get("lora_adapters") {
        match adapters_val {
            serde_json::Value::Object(map) => {
                for (k, v) in map {
                    if let Some(slot) = CyberAdapterSlot::from_key(k) {
                        if let Some(spec) = extract_adapter_spec_from_value(v) {
                            assign_slot(slot, spec);
                        }
                    }
                }
            }
            serde_json::Value::Array(arr) => {
                for (idx, item) in arr.iter().enumerate() {
                    if let Some(item_obj) = item.as_object() {
                        let role_key = ["role", "specialist", "kind"]
                            .iter()
                            .find_map(|k| item_obj.get(*k).and_then(|v| v.as_str()))
                            .unwrap_or("");
                        if let Some(slot) = CyberAdapterSlot::from_key(role_key) {
                            if let Some(spec) = extract_adapter_spec_from_value(item) {
                                assign_slot(slot, spec);
                            }
                        }
                    } else if let Some(s) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        let low = s.to_ascii_lowercase();
                        let inferred = if low.contains("sast") {
                            Some(CyberAdapterSlot::Sast)
                        } else if low.contains("vm_probe") || low.contains("vm-probe") {
                            Some(CyberAdapterSlot::VmProbe)
                        } else if low.contains("cve") {
                            Some(CyberAdapterSlot::CveWeb)
                        } else if low.contains("verif") || low.contains("repro") {
                            Some(CyberAdapterSlot::Verifier)
                        } else {
                            match idx {
                                0 => Some(CyberAdapterSlot::Sast),
                                1 => Some(CyberAdapterSlot::VmProbe),
                                2 => Some(CyberAdapterSlot::CveWeb),
                                3 => Some(CyberAdapterSlot::Verifier),
                                _ => None,
                            }
                        };
                        if let Some(slot) = inferred {
                            assign_slot(slot, (s.to_string(), None));
                        }
                    }
                }
            }
            _ => {
                return Err("Manifest 'lora_adapters' must be a JSON object or array".to_string());
            }
        }
    }

    let sast_spec =
        sast.ok_or_else(|| "Manifest missing 'sast_code' LoRA adapter binding".to_string())?;
    let vm_spec =
        vm_probe.ok_or_else(|| "Manifest missing 'vm_probe' LoRA adapter binding".to_string())?;
    let cve_spec =
        cve_web.ok_or_else(|| "Manifest missing 'cve_web' LoRA adapter binding".to_string())?;
    let ver_spec = verifier
        .ok_or_else(|| "Manifest missing 'repro_verifier' LoRA adapter binding".to_string())?;

    if let Some(p) = preset_path {
        cfg.llama_server_preset_path = p;
    }
    if let Some(om) = orchestrator_model {
        cfg.orchestrator.model = om;
    }
    if let Some(ou) = orchestrator_url {
        cfg.orchestrator.provider = Some(BlazeAiProvider::OpenAiCompatible);
        cfg.orchestrator.base_url = ou;
    }
    cfg.specialist_base.provider = Some(BlazeAiProvider::OpenAiCompatible);
    cfg.specialist_base.base_url = specialist_base_url.clone();
    if let Some(ref sm) = specialist_base_model {
        cfg.specialist_base.model = sm.clone();
    }

    let apply_lora = |target: &mut solar_common::SubagentRoleBinding, spec: (String, Option<u8>)| {
        target.provider = Some(BlazeAiProvider::OpenAiCompatible);
        target.base_url = specialist_base_url.clone();
        if let Some(ref sm) = specialist_base_model {
            target.model = sm.clone();
        }
        target.lora_adapter = spec.0;
        if let Some(sc) = spec.1 {
            target.lora_scale_pct = sc;
        }
    };
    apply_lora(&mut cfg.lora_sast, sast_spec);
    apply_lora(&mut cfg.lora_vm_probe, vm_spec);
    apply_lora(&mut cfg.lora_cve_web, cve_spec);
    apply_lora(&mut cfg.lora_verifier, ver_spec);

    Ok(())
}

/// Validates a Cyber Mode role binding (`orchestrator`, `specialist_base`, or `lora_*`)
/// before saving to `SolarConfig`, matching `blazeai::resolve_single_cyber_target`
/// fallback rules so empty URLs on `llama-server` (`OpenAiCompatible`) fail early at
/// save time rather than passing validation via an unrelated session `Ollama` URL.
pub fn validate_cyber_role_binding_save(
    cur: &OmnibarConfig,
    has_lora: bool,
    prov: Option<BlazeAiProvider>,
    url_v: &str,
) -> Result<(), String> {
    let trimmed = url_v.trim();
    let spec_prov = cur
        .cyber_security
        .specialist_base
        .provider
        .or(cur.cyber_security.orchestrator.provider)
        .unwrap_or(cur.ai_provider);
    let eff_prov = match prov {
        Some(p) => p,
        None if has_lora => spec_prov,
        None => cur.ai_provider,
    };
    let eff_url = if !trimmed.is_empty() {
        trimmed.to_string()
    } else if has_lora && !cur.cyber_security.specialist_base.base_url.trim().is_empty() {
        if eff_prov == spec_prov {
            cur.cyber_security.specialist_base.base_url.trim().to_string()
        } else if eff_prov == cur.ai_provider {
            cur.effective_ai_base_url()
        } else {
            eff_prov.default_base_url().to_string()
        }
    } else if eff_prov == cur.ai_provider {
        cur.effective_ai_base_url()
    } else {
        eff_prov.default_base_url().to_string()
    };

    ensure_cyber_local_llm_only(eff_prov, &eff_url).map_err(|err| {
        if trimmed.is_empty() && eff_prov == BlazeAiProvider::OpenAiCompatible {
            format!(
                "{} ({})",
                err,
                t(
                    "llama-server için http://127.0.0.1:8081/v1 gibi bir yerel URL girin",
                    "Enter a local loopback URL such as http://127.0.0.1:8081/v1 for llama-server",
                )
            )
        } else {
            err
        }
    })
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

            let hdr = Label::new(Some(t(
                "BlazeAI Karakter Profili",
                "BlazeAI Character Profile",
            )));
            hdr.add_css_class("studio-sidebar-heading");
            hdr.set_halign(gtk4::Align::Start);
            lb.append(&hdr);

            for ch in CompanionCharacter::ALL {
                let is_act = active_ch == Some(ch);
                let cyber_locked = cfg.omnibar.cyber_security.enabled && !ch.supports_cyber_mode();
                let btn = Button::new();
                btn.add_css_class("studio-sidebar-row-btn");
                if is_act {
                    btn.add_css_class("studio-sidebar-row-active");
                }
                if cyber_locked {
                    btn.set_sensitive(false);
                    btn.add_css_class("cyber-locked-character");
                    btn.set_tooltip_text(Some(cyber_character_locked_tooltip()));
                } else {
                    btn.set_tooltip_text(Some(character_role_title(ch)));
                }
                let row = GtkBox::new(Orientation::Horizontal, 10);
                let (vis_shape, vis_expr, vis_color, vis_glasses) =
                    resolve_character_visuals(ch, &cfg.omnibar);
                let mini = CompanionAvatarWidget::new_with_glasses(
                    vis_shape,
                    vis_expr,
                    &vis_color,
                    vis_glasses,
                    28,
                );
                row.append(mini.widget());

                let txt = GtkBox::new(Orientation::Vertical, 1);
                txt.set_hexpand(true);
                let nl = Label::new(Some(ch.display_name()));
                nl.add_css_class("blazeai-msg-speaker");
                nl.set_halign(gtk4::Align::Start);
                let rl = Label::new(Some(character_role_title(ch)));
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
            crow.append(&Label::new(Some(t(
                "Şekil, İfade ve Renk Özelleştir",
                "Customize Shape, Expression & Color",
            ))));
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
// GROUP CHAT: ADD PARTICIPANT POPOVER (+ Katılımcı — Character + Dedicated Model)
// ==============================================================================

pub fn build_group_participant_popover(
    on_add_participant: Rc<dyn Fn(ChatParticipant)>,
) -> Popover {
    let pop = Popover::new();
    pop.set_has_arrow(false);

    let root = GtkBox::new(Orientation::Vertical, 10);
    root.set_margin_top(10);
    root.set_margin_bottom(10);
    root.set_margin_start(12);
    root.set_margin_end(12);
    root.set_size_request(340, -1);

    let hdr = Label::new(Some(t(
        "Sohbete Karakter / Model Ekle",
        "Add Character / Model to Chat",
    )));
    hdr.add_css_class("studio-sidebar-heading");
    hdr.set_halign(gtk4::Align::Start);
    root.append(&hdr);

    let sub = Label::new(Some(t(
        "Aynı sohbet odasında birden fazla karakter ve farklı modeller (ör. Stolas + Persephone) ile konuş.",
        "Chat with multiple characters and distinct models (e.g. Stolas + Persephone) in the same room.",
    )));
    sub.add_css_class("studio-view-sub");
    sub.set_wrap(true);
    sub.set_xalign(0.0);
    root.append(&sub);

    let cyber_lock_note = Label::new(Some(cyber_character_locked_tooltip()));
    cyber_lock_note.add_css_class("blazeai-msg-note");
    cyber_lock_note.set_wrap(true);
    cyber_lock_note.set_xalign(0.0);
    cyber_lock_note.set_visible(SolarConfig::load().omnibar.cyber_security.enabled);
    root.append(&cyber_lock_note);

    // 1. Character grid (2x3 with live mini Cairo avatars)
    let selected_char = Rc::new(Cell::new(CompanionCharacter::Stolas));
    let char_grid = Grid::new();
    char_grid.set_row_spacing(6);
    char_grid.set_column_spacing(6);
    char_grid.set_column_homogeneous(true);
    let char_btns: Rc<RefCell<Vec<(CompanionCharacter, Button)>>> =
        Rc::new(RefCell::new(Vec::new()));

    let cfg_now = SolarConfig::load();
    for (idx, ch) in CompanionCharacter::ALL.iter().copied().enumerate() {
        let b = Button::new();
        b.add_css_class("studio-secondary-btn");
        if ch == CompanionCharacter::Stolas {
            b.add_css_class("studio-pill-selected");
        }
        let row = GtkBox::new(Orientation::Horizontal, 6);
        row.append(&build_static_mini_avatar_for_cfg(ch, &cfg_now.omnibar, 20));
        let lbl = Label::new(Some(ch.display_name()));
        lbl.add_css_class("studio-participant-name");
        lbl.set_halign(gtk4::Align::Start);
        row.append(&lbl);
        b.set_child(Some(&row));
        char_grid.attach(&b, (idx % 2) as i32, (idx / 2) as i32, 1, 1);
        char_btns.borrow_mut().push((ch, b));
    }
    for (ch, btn) in char_btns.borrow().iter() {
        let ch_c = *ch;
        let sel = selected_char.clone();
        let all_b = char_btns.clone();
        btn.connect_clicked(move |_| {
            sel.set(ch_c);
            for (c_i, b_i) in all_b.borrow().iter() {
                if *c_i == ch_c {
                    b_i.add_css_class("studio-pill-selected");
                } else {
                    b_i.remove_css_class("studio-pill-selected");
                }
            }
        });
    }
    root.append(&char_grid);

    // 2. Provider selector (None = Session Default, or explicit provider)
    let prov_lbl = Label::new(Some(t("Sağlayıcı", "Provider")));
    prov_lbl.add_css_class("studio-kbd-hint");
    prov_lbl.set_halign(gtk4::Align::Start);
    root.append(&prov_lbl);

    let prov_options: [(&str, Option<BlazeAiProvider>); 6] = [
        (t("Oturum Varsayılanı", "Session Default"), None),
        (t("Yerel Ollama", "Local Ollama"), Some(BlazeAiProvider::Ollama)),
        ("Google Gemini", Some(BlazeAiProvider::Gemini)),
        ("OpenAI", Some(BlazeAiProvider::OpenAi)),
        ("Anthropic Claude", Some(BlazeAiProvider::Anthropic)),
        (
            t("OpenAI Uyumlu URL", "OpenAI-Compatible URL"),
            Some(BlazeAiProvider::OpenAiCompatible),
        ),
    ];
    let prov_names: Vec<&str> = prov_options.iter().map(|(l, _)| *l).collect();
    let prov_dd = DropDown::new(Some(StringList::new(&prov_names)), gtk4::Expression::NONE);
    prov_dd.set_selected(0);
    root.append(&prov_dd);

    // 3. Model entry + quick suggestion chips (populated on show from live Ollama + curated list)
    let mod_lbl = Label::new(Some(t(
        "Model (boş bırakılırsa oturum modeli kullanılır)",
        "Model (leave empty to use session default)",
    )));
    mod_lbl.add_css_class("studio-kbd-hint");
    mod_lbl.set_halign(gtk4::Align::Start);
    root.append(&mod_lbl);

    let model_entry = Entry::new();
    model_entry.set_placeholder_text(Some(t(
        "Örn: deepseek-r1:7b, qwen3.5:4b, gemini-3.8-flash",
        "e.g. deepseek-r1:7b, qwen3.5:4b, gemini-3.8-flash",
    )));
    root.append(&model_entry);

    let chips_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Automatic)
        .vscrollbar_policy(gtk4::PolicyType::Never)
        .propagate_natural_width(false)
        .propagate_natural_height(true)
        .build();
    let chips_row = GtkBox::new(Orientation::Horizontal, 6);
    chips_scroll.set_child(Some(&chips_row));
    root.append(&chips_scroll);

    let refresh_chips: Rc<dyn Fn()> = {
        let cr = chips_row.clone();
        let me = model_entry.clone();
        let pdd = prov_dd.clone();
        Rc::new(move || {
            while let Some(child) = cr.first_child() {
                cr.remove(&child);
            }
            let sel_prov: Option<BlazeAiProvider> = match pdd.selected() {
                1 => Some(BlazeAiProvider::Ollama),
                2 => Some(BlazeAiProvider::Gemini),
                3 => Some(BlazeAiProvider::OpenAi),
                4 => Some(BlazeAiProvider::Anthropic),
                5 => Some(BlazeAiProvider::OpenAiCompatible),
                _ => None,
            };
            let mut suggestions: Vec<String> = Vec::new();
            let eff_prov = sel_prov.unwrap_or_else(|| SolarConfig::load().omnibar.ai_provider);
            if eff_prov == BlazeAiProvider::Ollama {
                if let Ok(live) = probe_ollama_models("http://127.0.0.1:11434") {
                    for m in live.into_iter().take(6) {
                        if !suggestions.contains(&m) {
                            suggestions.push(m);
                        }
                    }
                }
            }
            for c in curated_models_for_provider(eff_prov).iter().take(5) {
                let s = (*c).to_string();
                if !suggestions.contains(&s) {
                    suggestions.push(s);
                }
            }
            for s in suggestions.into_iter().take(8) {
                let short_lbl: String = if s.len() > 26 {
                    format!("{}...", &s[..23])
                } else {
                    s.clone()
                };
                let cb = Button::with_label(&short_lbl);
                cb.add_css_class("studio-secondary-btn");
                cb.set_tooltip_text(Some(&s));
                let me_c = me.clone();
                cb.connect_clicked(move |_| {
                    me_c.set_text(&s);
                });
                cr.append(&cb);
            }
        })
    };
    let sync_cyber_lock: Rc<dyn Fn()> = {
        let btns = char_btns.clone();
        let sel = selected_char.clone();
        let note = cyber_lock_note.clone();
        let pdd = prov_dd.clone();
        Rc::new(move || {
            let cyber_on = SolarConfig::load().omnibar.cyber_security.enabled;
            note.set_visible(cyber_on);
            if cyber_on && !sel.get().supports_cyber_mode() {
                sel.set(CompanionCharacter::Stolas);
            }
            for (c_i, b_i) in btns.borrow().iter() {
                let locked = cyber_on && !c_i.supports_cyber_mode();
                b_i.set_sensitive(!locked);
                if locked {
                    b_i.add_css_class("cyber-locked-character");
                    b_i.set_tooltip_text(Some(cyber_character_locked_tooltip()));
                } else {
                    b_i.remove_css_class("cyber-locked-character");
                    b_i.set_tooltip_text(Some(character_role_title(*c_i)));
                }
                if *c_i == sel.get() {
                    b_i.add_css_class("studio-pill-selected");
                } else {
                    b_i.remove_css_class("studio-pill-selected");
                }
            }
            if cyber_on && matches!(pdd.selected(), 2 | 3 | 4) {
                pdd.set_selected(0);
            }
        })
    };
    sync_cyber_lock();

    {
        let rc = refresh_chips.clone();
        prov_dd.connect_selected_notify(move |_| rc());
    }
    {
        let rc = refresh_chips.clone();
        let scl = sync_cyber_lock.clone();
        pop.connect_show(move |_| {
            scl();
            rc();
        });
    }

    // 4. Add button
    let add_btn = Button::with_label(t("Sohbete Ekle", "Add to Chat"));
    add_btn.add_css_class("studio-accent-btn");
    {
        let sel_c = selected_char.clone();
        let pdd = prov_dd.clone();
        let me = model_entry.clone();
        let pop_w = pop.downgrade();
        let on_add = on_add_participant.clone();
        let note_c = cyber_lock_note.clone();
        add_btn.connect_clicked(move |_| {
            let cyber_on = SolarConfig::load().omnibar.cyber_security.enabled;
            let ch = sel_c.get();
            if cyber_on && !ch.supports_cyber_mode() {
                note_c.set_text(cyber_character_locked_tooltip());
                note_c.set_visible(true);
                return;
            }
            let prov: Option<BlazeAiProvider> = match pdd.selected() {
                1 => Some(BlazeAiProvider::Ollama),
                2 => Some(BlazeAiProvider::Gemini),
                3 => Some(BlazeAiProvider::OpenAi),
                4 => Some(BlazeAiProvider::Anthropic),
                5 => Some(BlazeAiProvider::OpenAiCompatible),
                _ => None,
            };
            if cyber_on
                && matches!(
                    prov,
                    Some(
                        BlazeAiProvider::Gemini
                            | BlazeAiProvider::OpenAi
                            | BlazeAiProvider::Anthropic
                    )
                )
            {
                note_c.set_text(t(
                    "Siber Güvenlik Modu bulut sağlayıcılara izin vermez; Yerel Ollama veya llama-server seçin.",
                    "Cyber Security Mode forbids cloud providers; select Local Ollama or llama-server.",
                ));
                note_c.set_visible(true);
                return;
            }
            let model = me.text().trim().to_string();
            let ts_ms = chrono::Local::now().timestamp_millis();
            let participant = ChatParticipant {
                id: format!("p-{}-{}", ch.as_str(), ts_ms),
                character: ch,
                custom_name: String::new(),
                provider: prov,
                model,
            };
            if let Some(p) = pop_w.upgrade() {
                p.popdown();
            }
            on_add(participant);
        });
    }
    root.append(&add_btn);

    pop.set_child(Some(&root));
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
    let title = Label::new(Some(t("Yerel Modeller", "Local Models")));
    title.add_css_class("studio-view-title");
    title.set_halign(gtk4::Align::Start);
    let sub = Label::new(Some(t(
        "Çevrimdışı çalışan açık ağırlıklı modelleri donanım profilinize göre indirin ve yönetin.",
        "Download and manage offline open-weight models tailored to your hardware profile.",
    )));
    sub.add_css_class("studio-view-sub");
    sub.set_halign(gtk4::Align::Start);
    sub.set_wrap(true);
    sub.set_xalign(0.0);
    hdr_col.append(&title);
    hdr_col.append(&sub);
    hdr_row.append(&hdr_col);

    let disk_summary_lbl = Label::new(Some(t("0 kurulu", "0 installed")));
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
    let hw_title = Label::new(Some(t(
        "Algılanan Donanım Profili (VRAM Önerisi)",
        "Detected Hardware Profile (VRAM Recommendation)",
    )));
    hw_title.add_css_class("studio-sidebar-heading");
    hw_title.set_halign(gtk4::Align::Start);
    let hw_info_lbl = Label::new(Some(t("Donanım algılanıyor...", "Detecting hardware...")));
    hw_info_lbl.add_css_class("blazeai-msg-speaker");
    hw_info_lbl.set_halign(gtk4::Align::Start);
    hw_info_lbl.set_wrap(true);
    hw_info_lbl.set_xalign(0.0);
    hw_card.append(&hw_title);
    hw_card.append(&hw_info_lbl);

    let eng_card = GtkBox::new(Orientation::Vertical, 8);
    eng_card.add_css_class("studio-card");
    let eng_hdr = GtkBox::new(Orientation::Horizontal, 8);
    let eng_title = Label::new(Some(t(
        "Yerel Çıkarım Motoru (Ollama)",
        "Local Inference Engine (Ollama)",
    )));
    eng_title.add_css_class("studio-sidebar-heading");
    eng_title.set_hexpand(true);
    eng_title.set_halign(gtk4::Align::Start);
    let eng_badge = Label::new(Some(t("Kontrol ediliyor...", "Checking...")));
    eng_badge.add_css_class("studio-model-readout");
    eng_hdr.append(&eng_title);
    eng_hdr.append(&eng_badge);
    eng_card.append(&eng_hdr);

    let eng_action_row = GtkBox::new(Orientation::Horizontal, 8);
    let eng_desc = Label::new(Some(t(
        "Kullanıcı dizinine sudo gerektirmeden kurulur.",
        "Installs into your user directory without sudo.",
    )));
    eng_desc.add_css_class("studio-view-sub");
    eng_desc.set_hexpand(true);
    eng_desc.set_halign(gtk4::Align::Start);
    eng_desc.set_wrap(true);
    eng_desc.set_xalign(0.0);
    let eng_btn = Button::with_label(t("Motoru Kur", "Install Engine"));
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
    let pull_lbl = Label::new(Some(t("İndiriliyor...", "Downloading...")));
    pull_lbl.add_css_class("studio-view-sub");
    pull_lbl.set_halign(gtk4::Align::Start);
    let pull_row = GtkBox::new(Orientation::Horizontal, 8);
    let pull_bar = ProgressBar::new();
    pull_bar.set_hexpand(true);
    pull_bar.set_show_text(true);
    let pull_cancel_btn = Button::with_label(t("İptal", "Cancel"));
    pull_cancel_btn.add_css_class("danger-btn");
    pull_row.append(&pull_bar);
    pull_row.append(&pull_cancel_btn);
    pull_card.append(&pull_lbl);
    pull_card.append(&pull_row);
    outer.append(&pull_card);

    // Custom Ollama / Hugging Face (hf.co/) Tag Pull + Local .gguf File Import Card
    let custom_card = GtkBox::new(Orientation::Vertical, 8);
    custom_card.add_css_class("studio-card");
    let custom_hdr = Label::new(Some(t(
        "Özel Model İndir (Ollama / hf.co GGUF) veya Yerel .gguf İçe Aktar",
        "Pull Custom Model (Ollama / hf.co GGUF) or Import Local .gguf",
    )));
    custom_hdr.add_css_class("studio-sidebar-heading");
    custom_hdr.set_halign(gtk4::Align::Start);
    let custom_row = GtkBox::new(Orientation::Horizontal, 8);
    let custom_tag_entry = Entry::new();
    custom_tag_entry.set_placeholder_text(Some(t(
        "Örn: hf.co/jedisct1/MiMo-7B-RL-GGUF:Q4_K_M veya deepseek-r1:7b",
        "e.g. hf.co/jedisct1/MiMo-7B-RL-GGUF:Q4_K_M or deepseek-r1:7b",
    )));
    custom_tag_entry.set_hexpand(true);
    let custom_pull_btn = Button::with_label(t("Etiketi İndir", "Pull Tag"));
    custom_pull_btn.add_css_class("studio-accent-btn");
    let import_gguf_btn = Button::with_label(t(".gguf İçe Aktar", "Import .gguf"));
    import_gguf_btn.add_css_class("studio-secondary-btn");
    custom_row.append(&custom_tag_entry);
    custom_row.append(&custom_pull_btn);
    custom_row.append(&import_gguf_btn);
    custom_card.append(&custom_hdr);
    custom_card.append(&custom_row);
    outer.append(&custom_card);

    // Search + Family/Capability Filter pills (2 compact rows so narrow windows never overflow)
    let filter_box = GtkBox::new(Orientation::Vertical, 8);
    let search_entry = Entry::new();
    search_entry.set_placeholder_text(Some(t(
        "Model adı, aile veya yetenek ara (qwen, deepseek, mimo, kod, matematik, görsel)...",
        "Search model name, family, or capability (qwen, deepseek, mimo, code, math, vision)...",
    )));
    search_entry.set_hexpand(true);
    filter_box.append(&search_entry);

    let pill_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Automatic)
        .vscrollbar_policy(gtk4::PolicyType::Never)
        .propagate_natural_width(false)
        .propagate_natural_height(true)
        .build();
    let pill_row = GtkBox::new(Orientation::Horizontal, 6);
    let active_filter = Rc::new(RefCell::new(String::from("all")));
    let filter_btns: Rc<RefCell<Vec<(&'static str, Button)>>> = Rc::new(RefCell::new(Vec::new()));
    for (fid, flabel) in [
        ("all", t("Tümü", "All")),
        ("installed", t("İndirilenler", "Installed")),
        ("qwen", "Qwen / Gemma"),
        ("deepseek", "DeepSeek"),
        ("mimo", "Xiaomi MiMo"),
        ("coding", t("Kodlama", "Coding")),
        ("math", t("Matematik", "Math")),
        ("vision", t("Görsel", "Vision")),
        ("thinking", t("Düşünme", "Thinking")),
    ] {
        let fb = Button::with_label(flabel);
        fb.add_css_class("studio-secondary-btn");
        if fid == "all" {
            fb.add_css_class("studio-pill-selected");
        }
        pill_row.append(&fb);
        filter_btns.borrow_mut().push((fid, fb));
    }
    pill_scroll.set_child(Some(&pill_row));
    filter_box.append(&pill_scroll);
    outer.append(&filter_box);

    // Section 1: Hardware-Recommended Core Tiers
    let tiers_hdr = Label::new(Some(t(
        "Donanımınıza Göre Önerilen Genel Modeller (Qwen 3.5 & Gemma 4)",
        "Hardware-Recommended Core Models (Qwen 3.5 & Gemma 4)",
    )));
    tiers_hdr.add_css_class("studio-sidebar-heading");
    tiers_hdr.set_halign(gtk4::Align::Start);
    outer.append(&tiers_hdr);

    let cards_grid = Grid::new();
    cards_grid.set_row_spacing(12);
    cards_grid.set_column_spacing(12);
    cards_grid.set_column_homogeneous(true);
    outer.append(&cards_grid);

    // Section 2: Specialist Reasoning, Coding & Math Catalog (DeepSeek & Xiaomi MiMo)
    let experts_hdr = Label::new(Some(t(
        "Uzman, Kodlama & Akıl Yürütme Modelleri (DeepSeek & Xiaomi MiMo)",
        "Specialist, Coding & Reasoning Models (DeepSeek & Xiaomi MiMo)",
    )));
    experts_hdr.add_css_class("studio-sidebar-heading");
    experts_hdr.set_halign(gtk4::Align::Start);
    outer.append(&experts_hdr);

    let experts_grid = Grid::new();
    experts_grid.set_row_spacing(12);
    experts_grid.set_column_spacing(12);
    experts_grid.set_column_homogeneous(true);
    outer.append(&experts_grid);

    // Section 3: Other Installed Custom / User-Trained Models
    let custom_installed_hdr = Label::new(Some(t(
        "Diğer Kurulu Yerel & Özel Modeller",
        "Other Installed Local & Custom Models",
    )));
    custom_installed_hdr.add_css_class("studio-sidebar-heading");
    custom_installed_hdr.set_halign(gtk4::Align::Start);
    custom_installed_hdr.set_visible(false);
    outer.append(&custom_installed_hdr);

    let custom_installed_grid = Grid::new();
    custom_installed_grid.set_row_spacing(12);
    custom_installed_grid.set_column_spacing(12);
    custom_installed_grid.set_column_homogeneous(true);
    custom_installed_grid.set_visible(false);
    outer.append(&custom_installed_grid);

    scroll.set_child(Some(&outer));

    {
        let cancel = local_pull_cancel.clone();
        pull_cancel_btn.connect_clicked(move |_| {
            cancel.store(true, Ordering::Relaxed);
        });
    }

    let refresh_slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));

    // Shared pull launcher closure used by tier cards, expert cards, and custom hf.co/ tag bar
    let trigger_pull: Rc<dyn Fn(String)> = {
        let pc = pull_card.clone();
        let pl = pull_lbl.clone();
        let pb = pull_bar.clone();
        let pcanc = local_pull_cancel.clone();
        let cl_dl = fluid_cloud.clone();
        let on_dl = on_state_changed.clone();
        let rs_dl = refresh_slot.clone();
        Rc::new(move |tag_dl: String| {
            let safe_tag = match validate_ollama_model_tag(&tag_dl) {
                Ok(t_ok) => t_ok,
                Err(e) => {
                    cl_dl.pulse(&e, FluidCloudTone::Warning, false);
                    return;
                }
            };
            pcanc.store(false, Ordering::Relaxed);
            pc.set_visible(true);
            pl.set_text(&if ui_lang().is_tr() {
                format!("{} hazırlanıyor...", safe_tag)
            } else {
                format!("Preparing {}...", safe_tag)
            });
            pb.set_fraction(0.02);
            let (tx, rx) = async_channel::unbounded::<Result<PullProgress, String>>();
            let tag_bg = safe_tag.clone();
            let canc_bg = pcanc.clone();
            let ollama_inst_msg = t(
                "Yerel Ollama motoru kuruluyor...",
                "Installing local Ollama engine...",
            )
            .to_string();
            std::thread::spawn(move || {
                if find_ollama_binary().is_none() {
                    let _ = tx.send_blocking(Ok(PullProgress {
                        status: ollama_inst_msg,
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
            let tag_done = safe_tag;
            glib::spawn_future_local(async move {
                while let Ok(ev) = rx.recv().await {
                    match ev {
                        Ok(prog) => {
                            pl2.set_text(&format!("{}: {}", tag_done, prog.status));
                            let frac = prog.fraction.unwrap_or(0.1).clamp(0.0, 1.0);
                            pb2.set_fraction(frac);
                            let pct_num = (frac * 100.0).round() as i32;
                            pb2.set_text(Some(&if ui_lang().is_tr() {
                                format!("%{}", pct_num)
                            } else {
                                format!("{}%", pct_num)
                            }));
                            if prog.done {
                                pc2.set_visible(false);
                                let _ = SolarConfig::update(|c| {
                                    c.omnibar.ai_provider = BlazeAiProvider::Ollama;
                                    c.omnibar.ai_model = tag_done.clone();
                                });
                                cl2.pulse(
                                    &if ui_lang().is_tr() {
                                        format!("{} indirildi ve aktif edildi", tag_done)
                                    } else {
                                        format!("{} downloaded and activated", tag_done)
                                    },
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
        })
    };

    // Custom tag pull handler
    {
        let te = custom_tag_entry.clone();
        let tp = trigger_pull.clone();
        custom_pull_btn.connect_clicked(move |_| {
            let tag = te.text().trim().to_string();
            if !tag.is_empty() {
                tp(tag);
            }
        });
        let te2 = custom_tag_entry.clone();
        let tp2 = trigger_pull.clone();
        custom_tag_entry.connect_activate(move |_| {
            let tag = te2.text().trim().to_string();
            if !tag.is_empty() {
                tp2(tag);
            }
        });
    }

    // Local .gguf file import handler
    {
        let cl_imp = fluid_cloud.clone();
        let on_imp = on_state_changed.clone();
        let rs_imp = refresh_slot.clone();
        let te_imp = custom_tag_entry.clone();
        let pc_imp = pull_card.clone();
        let pl_imp = pull_lbl.clone();
        let pb_imp = pull_bar.clone();
        import_gguf_btn.connect_clicked(move |btn| {
            let parent_win = btn.root().and_then(|r| r.downcast::<Window>().ok());
            let filter = FileFilter::new();
            filter.set_name(Some("GGUF Model (*.gguf)"));
            filter.add_pattern("*.gguf");
            filter.add_pattern("*.GGUF");
            let filters = gio::ListStore::new::<FileFilter>();
            filters.append(&filter);
            let dialog = FileDialog::builder()
                .title(t("Yerel .gguf Model Dosyası Seç", "Select Local .gguf Model File"))
                .modal(true)
                .filters(&filters)
                .build();
            let cl2 = cl_imp.clone();
            let on2 = on_imp.clone();
            let rs2 = rs_imp.clone();
            let te2 = te_imp.clone();
            let pc2 = pc_imp.clone();
            let pl2 = pl_imp.clone();
            let pb2 = pb_imp.clone();
            dialog.open(parent_win.as_ref(), gio::Cancellable::NONE, move |res| {
                let Ok(file) = res else {
                    return;
                };
                let Some(path) = file.path() else {
                    return;
                };
                let typed_name = te2.text().trim().to_string();
                let derived_name = if !typed_name.is_empty() && !typed_name.contains('/') {
                    typed_name
                } else {
                    let raw_stem = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("blaze-custom");
                    let clean: String = raw_stem
                        .to_ascii_lowercase()
                        .chars()
                        .map(|c| {
                            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                                c
                            } else {
                                '-'
                            }
                        })
                        .take(48)
                        .collect();
                    let trimmed = clean.trim_matches('-').to_string();
                    if trimmed.is_empty() {
                        "blaze-custom".to_string()
                    } else {
                        trimmed
                    }
                };
                pc2.set_visible(true);
                pl2.set_text(&if ui_lang().is_tr() {
                    format!("{} (.gguf) Ollama'ya aktarılıyor...", derived_name)
                } else {
                    format!("Importing {} (.gguf) into Ollama...", derived_name)
                });
                pb2.set_fraction(0.35);
                pb2.set_text(Some("GGUF"));
                let (tx, rx) = async_channel::bounded::<Result<String, String>>(1);
                let name_bg = derived_name.clone();
                std::thread::spawn(move || {
                    let r = import_local_gguf_model(&name_bg, &path, None);
                    let _ = tx.send_blocking(r);
                });
                let cl3 = cl2.clone();
                let on3 = on2.clone();
                let rs3 = rs2.clone();
                let pc3 = pc2.clone();
                glib::spawn_future_local(async move {
                    if let Ok(res) = rx.recv().await {
                        pc3.set_visible(false);
                        match res {
                            Ok(created_name) => {
                                let _ = SolarConfig::update(|c| {
                                    c.omnibar.ai_provider = BlazeAiProvider::Ollama;
                                    c.omnibar.ai_model = created_name.clone();
                                });
                                cl3.pulse(
                                    &if ui_lang().is_tr() {
                                        format!("{} başarıyla içe aktarıldı", created_name)
                                    } else {
                                        format!("{} imported successfully", created_name)
                                    },
                                    FluidCloudTone::Success,
                                    false,
                                );
                                on3();
                                if let Some(ref f) = *rs3.borrow() {
                                    f();
                                }
                            }
                            Err(e) => {
                                cl3.pulse(&e, FluidCloudTone::Warning, false);
                            }
                        }
                    }
                });
            });
        });
    }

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
                badge_c.set_text(t("Başlatılıyor...", "Starting..."));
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
                                bg2.set_text(t(
                                    "Hazır · 127.0.0.1:11434",
                                    "Ready · 127.0.0.1:11434",
                                ));
                                d2.set_text(t(
                                    "Yerel motor aktif ve model indirmeye hazır.",
                                    "Local engine is active and ready to pull models.",
                                ));
                                cl2.pulse(
                                    t("Ollama başlatıldı", "Ollama started"),
                                    FluidCloudTone::Success,
                                    false,
                                );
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
                badge_c.set_text(t("Kuruluyor...", "Installing..."));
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
                                bg2.set_text(t(
                                    "Hazır · 127.0.0.1:11434",
                                    "Ready · 127.0.0.1:11434",
                                ));
                                cl2.pulse(
                                    t("Yerel Ollama motoru kuruldu", "Local Ollama engine installed"),
                                    FluidCloudTone::Success,
                                    false,
                                );
                                if let Some(ref f) = *rs.borrow() {
                                    f();
                                }
                                oc();
                            }
                            Err(e) => {
                                bg2.set_text(t("Kurulum başarısız", "Installation failed"));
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
        let t_hdr = tiers_hdr.clone();
        let exp_grid = experts_grid.clone();
        let exp_hdr = experts_hdr.clone();
        let cust_grid = custom_installed_grid.clone();
        let cust_hdr = custom_installed_hdr.clone();
        let search_e = search_entry.clone();
        let f_rc = active_filter.clone();
        let tp_ref = trigger_pull.clone();
        let cl = fluid_cloud.clone();
        let on_ch = on_state_changed.clone();
        let rs_in = refresh_slot.clone();

        Rc::new(move || {
            let hw = HardwareProfile::probe();
            hw_l.set_text(&hardware_profile_summary(&hw));
            let base_url = "http://127.0.0.1:11434";
            let serving = is_ollama_serving(base_url);
            let installed_bin = find_ollama_binary().is_some();
            if serving {
                e_badge.set_text(t("Hazır · 127.0.0.1:11434", "Ready · 127.0.0.1:11434"));
                e_desc.set_text(t(
                    "Yerel çıkarım motoru aktif ve çevrimdışı çalışmaya hazır.",
                    "Local inference engine is active and ready for offline use.",
                ));
                e_btn.set_visible(false);
            } else if installed_bin {
                e_badge.set_text(t("Kurulu · Kapalı", "Installed · Stopped"));
                e_desc.set_text(t(
                    "Ollama kurulu ancak servis şu an durdurulmuş.",
                    "Ollama is installed, but the service is currently stopped.",
                ));
                e_btn.set_label(t("Motoru Başlat", "Start Engine"));
                e_btn.set_visible(true);
            } else {
                e_badge.set_text(t("Kurulu değil", "Not installed"));
                e_desc.set_text(t(
                    "Kullanıcı dizinine sudo gerektirmeden indirilir (~/.local/bin).",
                    "Downloads into your user directory without sudo (~/.local/bin).",
                ));
                e_btn.set_label(t("Motoru Kur", "Install Engine"));
                e_btn.set_visible(true);
            }

            let installed_models = probe_ollama_models(base_url).unwrap_or_default();
            let cfg = SolarConfig::load();
            let active_model = cfg.omnibar.effective_ai_model();
            let active_is_ollama = cfg.omnibar.ai_provider == BlazeAiProvider::Ollama;

            let mut installed_cnt = 0usize;
            for tier in LOCAL_MODEL_TIERS {
                if is_catalog_tag_installed(&installed_models, tier.primary_tag) {
                    installed_cnt += 1;
                }
            }
            for exp in LOCAL_EXPERT_MODELS {
                if is_catalog_tag_installed(&installed_models, exp.tag) {
                    installed_cnt += 1;
                }
            }
            disk_l.set_text(&if ui_lang().is_tr() {
                format!(
                    "{} katalog kurulu · {} toplam Ollama etiketi",
                    installed_cnt,
                    installed_models.len()
                )
            } else {
                format!(
                    "{} catalog installed · {} total Ollama tags",
                    installed_cnt,
                    installed_models.len()
                )
            });

            while let Some(child) = grid.first_child() {
                grid.remove(&child);
            }
            while let Some(child) = exp_grid.first_child() {
                exp_grid.remove(&child);
            }
            while let Some(child) = cust_grid.first_child() {
                cust_grid.remove(&child);
            }

            let q = search_e.text().to_string().to_lowercase();
            let flt = f_rc.borrow().clone();

            // Helper to append Activate/Remove or Download action buttons for any Ollama tag
            let append_model_actions = |act_row: &GtkBox,
                                        tag_str: &str,
                                        size_hint: &str,
                                        is_installed: bool,
                                        is_active: bool| {
                if is_installed {
                    let use_btn = Button::with_label(if is_active {
                        t("Aktif Model", "Active Model")
                    } else {
                        t("Aktif Et", "Activate")
                    });
                    use_btn.add_css_class(if is_active {
                        "studio-secondary-btn"
                    } else {
                        "studio-accent-btn"
                    });
                    use_btn.set_hexpand(true);
                    let tag_u = tag_str.to_string();
                    let on_u = on_ch.clone();
                    let rs_u = rs_in.clone();
                    let cl_u = cl.clone();
                    use_btn.connect_clicked(move |_| {
                        let _ = SolarConfig::update(|c| {
                            c.omnibar.ai_provider = BlazeAiProvider::Ollama;
                            c.omnibar.ai_model = tag_u.clone();
                        });
                        cl_u.pulse(
                            &format!("{}: {}", t("Yerel model aktif", "Local model active"), tag_u),
                            FluidCloudTone::Success,
                            false,
                        );
                        on_u();
                        if let Some(ref f) = *rs_u.borrow() {
                            f();
                        }
                    });
                    act_row.append(&use_btn);

                    let del_btn = Button::with_label(t("Sil", "Remove"));
                    del_btn.add_css_class("danger-btn");
                    let tag_d = tag_str.to_string();
                    let on_d = on_ch.clone();
                    let rs_d = rs_in.clone();
                    let cl_d = cl.clone();
                    del_btn.connect_clicked(move |_| {
                        match delete_ollama_model("http://127.0.0.1:11434", &tag_d) {
                            Ok(()) => {
                                cl_d.pulse(
                                    t("Yerel model silindi", "Local model removed"),
                                    FluidCloudTone::Info,
                                    false,
                                );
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
                    let dl_btn = Button::with_label(&format!(
                        "{} ({})",
                        t("İndir", "Download"),
                        size_hint
                    ));
                    dl_btn.add_css_class("studio-secondary-btn");
                    dl_btn.set_hexpand(true);
                    let tag_dl = tag_str.to_string();
                    let tp = tp_ref.clone();
                    dl_btn.connect_clicked(move |_| {
                        tp(tag_dl.clone());
                    });
                    act_row.append(&dl_btn);
                }
            };

            // 1. Hardware-Recommended Core Tiers (Qwen 3.5 & Gemma 4)
            let mut col_idx = 0i32;
            let mut row_idx = 0i32;
            let mut tier_shown = 0usize;
            for tier in LOCAL_MODEL_TIERS {
                let is_installed = is_catalog_tag_installed(&installed_models, tier.primary_tag);
                let is_active = active_is_ollama
                    && (active_model == tier.primary_tag
                        || active_model.starts_with(tier.primary_tag));
                let is_rec = hw.recommended_tier_id == tier.tier_id;

                if flt == "installed" && !is_installed {
                    continue;
                }
                if flt == "deepseek" || flt == "mimo" || flt == "math" {
                    continue;
                }
                if flt == "coding" && tier.tier_id != "14b" && tier.tier_id != "8b" {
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
                        "{} {} {} {} {} {} {} {}",
                        tier.label_tr,
                        local_tier_label(tier),
                        tier.primary_tag,
                        tier.desc_tr,
                        local_tier_desc(tier),
                        tier.size_hint,
                        if tier.supports_vision { "vision görsel" } else { "" },
                        if tier.supports_thinking { "thinking düşünme" } else { "" }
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
                let t_lbl = Label::new(Some(local_tier_label(tier)));
                t_lbl.add_css_class("studio-card-title");
                t_lbl.set_halign(gtk4::Align::Start);
                let tag_lbl = Label::new(Some(&if ui_lang().is_tr() {
                    format!(
                        "{} · {} · En az {} GB RAM",
                        tier.primary_tag, tier.size_hint, tier.min_ram_gb
                    )
                } else {
                    format!(
                        "{} · {} · Min {} GB RAM",
                        tier.primary_tag, tier.size_hint, tier.min_ram_gb
                    )
                }));
                tag_lbl.add_css_class("studio-kbd-hint");
                tag_lbl.set_halign(gtk4::Align::Start);
                tag_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                title_col.append(&t_lbl);
                title_col.append(&tag_lbl);
                top_r.append(&title_col);

                if is_active {
                    let b = Label::new(Some(t("Aktif", "Active")));
                    b.add_css_class("blazeai-local-rec-badge");
                    b.set_valign(gtk4::Align::Start);
                    top_r.append(&b);
                } else if is_rec {
                    let b = Label::new(Some(t(
                        "Donanımına Önerilen",
                        "Recommended for Hardware",
                    )));
                    b.add_css_class("blazeai-local-rec-badge");
                    b.set_valign(gtk4::Align::Start);
                    top_r.append(&b);
                }
                card.append(&top_r);

                let desc = Label::new(Some(local_tier_desc(tier)));
                desc.add_css_class("studio-view-sub");
                desc.set_halign(gtk4::Align::Start);
                desc.set_wrap(true);
                desc.set_xalign(0.0);
                desc.set_vexpand(true);
                card.append(&desc);

                let caps_row = GtkBox::new(Orientation::Horizontal, 6);
                if tier.supports_vision {
                    let c = Label::new(Some(t("Görsel", "Vision")));
                    c.add_css_class("result-badge");
                    caps_row.append(&c);
                }
                if tier.supports_thinking {
                    let c = Label::new(Some(t("Düşünme", "Thinking")));
                    c.add_css_class("result-badge");
                    caps_row.append(&c);
                }
                let tr_b = Label::new(Some(t("Türkçe", "Turkish")));
                tr_b.add_css_class("result-badge");
                caps_row.append(&tr_b);
                card.append(&caps_row);

                let act_row = GtkBox::new(Orientation::Horizontal, 8);
                append_model_actions(&act_row, tier.primary_tag, tier.size_hint, is_installed, is_active);
                card.append(&act_row);

                grid.attach(&card, col_idx, row_idx, 1, 1);
                tier_shown += 1;
                col_idx += 1;
                if col_idx >= 2 {
                    col_idx = 0;
                    row_idx += 1;
                }
            }
            t_hdr.set_visible(tier_shown > 0);
            grid.set_visible(tier_shown > 0);

            // 2. Specialist Reasoning, Coding & Math Catalog (DeepSeek & Xiaomi MiMo)
            let mut ecol = 0i32;
            let mut erow = 0i32;
            let mut expert_shown = 0usize;
            for exp in LOCAL_EXPERT_MODELS {
                let is_installed = is_catalog_tag_installed(&installed_models, exp.tag);
                let is_active = active_is_ollama
                    && (active_model.eq_ignore_ascii_case(exp.tag)
                        || active_model.starts_with(exp.tag));

                if flt == "installed" && !is_installed {
                    continue;
                }
                if flt == "qwen" {
                    continue;
                }
                if flt == "deepseek" && exp.family != LocalModelFamily::DeepSeek {
                    continue;
                }
                if flt == "mimo" && exp.family != LocalModelFamily::XiaomiMiMo {
                    continue;
                }
                if flt == "coding" && !exp.is_coding {
                    continue;
                }
                if flt == "math" && !exp.is_math {
                    continue;
                }
                if flt == "vision" && !exp.supports_vision {
                    continue;
                }
                if flt == "thinking" && !exp.supports_thinking {
                    continue;
                }
                if !q.is_empty() {
                    let hay = format!(
                        "{} {} {} {} {} {} {} {} {} {}",
                        exp.title_tr,
                        exp.title_en,
                        exp.tag,
                        exp.family.display_name(),
                        exp.role_tr,
                        exp.role_en,
                        exp.desc_tr,
                        exp.desc_en,
                        if exp.is_coding { "kod coding code" } else { "" },
                        if exp.is_math { "matematik math" } else { "" }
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
                let t_lbl = Label::new(Some(exp.title()));
                t_lbl.add_css_class("studio-card-title");
                t_lbl.set_halign(gtk4::Align::Start);
                let tag_lbl = Label::new(Some(&if ui_lang().is_tr() {
                    format!("{} · {} · En az {} GB RAM", exp.tag, exp.size_hint, exp.min_ram_gb)
                } else {
                    format!("{} · {} · Min {} GB RAM", exp.tag, exp.size_hint, exp.min_ram_gb)
                }));
                tag_lbl.add_css_class("studio-kbd-hint");
                tag_lbl.set_halign(gtk4::Align::Start);
                tag_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                tag_lbl.set_tooltip_text(Some(exp.tag));
                title_col.append(&t_lbl);
                title_col.append(&tag_lbl);
                top_r.append(&title_col);

                let badge_txt = if is_active {
                    t("Aktif", "Active")
                } else {
                    exp.role_badge()
                };
                let b = Label::new(Some(badge_txt));
                b.add_css_class("blazeai-local-rec-badge");
                b.set_valign(gtk4::Align::Start);
                top_r.append(&b);
                card.append(&top_r);

                let desc = Label::new(Some(exp.description()));
                desc.add_css_class("studio-view-sub");
                desc.set_halign(gtk4::Align::Start);
                desc.set_wrap(true);
                desc.set_xalign(0.0);
                desc.set_vexpand(true);
                card.append(&desc);

                let caps_row = GtkBox::new(Orientation::Horizontal, 6);
                for badge in exp.capability_badges() {
                    let c = Label::new(Some(badge));
                    c.add_css_class("result-badge");
                    caps_row.append(&c);
                }
                card.append(&caps_row);

                let act_row = GtkBox::new(Orientation::Horizontal, 8);
                append_model_actions(&act_row, exp.tag, exp.size_hint, is_installed, is_active);
                card.append(&act_row);

                exp_grid.attach(&card, ecol, erow, 1, 1);
                expert_shown += 1;
                ecol += 1;
                if ecol >= 2 {
                    ecol = 0;
                    erow += 1;
                }
            }
            exp_hdr.set_visible(expert_shown > 0);
            exp_grid.set_visible(expert_shown > 0);

            // 3. Other Installed Local / Custom / Self-Trained Models
            let mut ccol = 0i32;
            let mut crow = 0i32;
            let mut custom_shown = 0usize;
            for mtag in &installed_models {
                let in_tiers = LOCAL_MODEL_TIERS
                    .iter()
                    .any(|t| is_catalog_tag_installed(std::slice::from_ref(mtag), t.primary_tag));
                let in_experts = LOCAL_EXPERT_MODELS
                    .iter()
                    .any(|e| is_catalog_tag_installed(std::slice::from_ref(mtag), e.tag));
                if in_tiers || in_experts {
                    continue;
                }
                if !q.is_empty() && !mtag.to_lowercase().contains(&q) {
                    continue;
                }
                if matches!(flt.as_str(), "qwen" | "deepseek" | "mimo" | "vision" | "math") {
                    let ml = mtag.to_lowercase();
                    let matches_flt = match flt.as_str() {
                        "qwen" => ml.contains("qwen") || ml.contains("gemma"),
                        "deepseek" => ml.contains("deepseek"),
                        "mimo" => ml.contains("mimo"),
                        "math" => ml.contains("math"),
                        "vision" => crate::local_ai::model_supports_vision(&ml),
                        _ => true,
                    };
                    if !matches_flt {
                        continue;
                    }
                }

                let is_active = active_is_ollama && active_model.eq_ignore_ascii_case(mtag);
                let card = GtkBox::new(Orientation::Vertical, 10);
                card.add_css_class("studio-card");
                let top_r = GtkBox::new(Orientation::Horizontal, 8);
                let t_lbl = Label::new(Some(mtag));
                t_lbl.add_css_class("studio-card-title");
                t_lbl.set_hexpand(true);
                t_lbl.set_halign(gtk4::Align::Start);
                t_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                top_r.append(&t_lbl);
                let badge = Label::new(Some(if is_active {
                    t("Aktif", "Active")
                } else {
                    t("Özel / Yerel", "Custom / Local")
                }));
                badge.add_css_class("blazeai-local-rec-badge");
                top_r.append(&badge);
                card.append(&top_r);

                let act_row = GtkBox::new(Orientation::Horizontal, 8);
                append_model_actions(&act_row, mtag, "", true, is_active);
                card.append(&act_row);

                cust_grid.attach(&card, ccol, crow, 1, 1);
                custom_shown += 1;
                ccol += 1;
                if ccol >= 2 {
                    ccol = 0;
                    crow += 1;
                }
            }
            cust_hdr.set_visible(custom_shown > 0);
            cust_grid.set_visible(custom_shown > 0);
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

    let title = Label::new(Some(t("API & Sağlayıcılar", "API & Providers")));
    title.add_css_class("studio-view-title");
    title.set_halign(gtk4::Align::Start);
    let sub = Label::new(Some(t(
        "Google Gemini, OpenAI, Anthropic veya yerel Ollama / OpenAI-uyumlu uç noktaları 0600 yerel kasa ile yapılandırın.",
        "Configure Google Gemini, OpenAI, Anthropic, or local Ollama / OpenAI-compatible endpoints with a 0600 local vault.",
    )));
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
                let name = Label::new(Some(provider_display_name(prov)));
                name.add_css_class("blazeai-msg-speaker");
                name.set_hexpand(true);
                name.set_halign(gtk4::Align::Start);
                let st = Label::new(Some(if ready {
                    t("Hazır", "Ready")
                } else {
                    t("Pasif", "Inactive")
                }));
                st.add_css_class("studio-kbd-hint");
                top.append(&name);
                top.append(&st);
                let desc_txt = match prov {
                    BlazeAiProvider::Gemini => t(
                        "Yüksek bağlamlı çok modlu bulut modelleri",
                        "High-context multimodal cloud models",
                    ),
                    BlazeAiProvider::OpenAi => t(
                        "GPT serisi ve akıl yürütme modelleri",
                        "GPT series and reasoning models",
                    ),
                    BlazeAiProvider::Anthropic => t(
                        "Kod üretimi ve uzun doküman analizi",
                        "Code generation and long-document analysis",
                    ),
                    BlazeAiProvider::Ollama => t(
                        "Tamamen çevrimdışı yerel HTTP çalışma zamanı",
                        "Fully offline local HTTP inference runtime",
                    ),
                    BlazeAiProvider::OpenAiCompatible => t(
                        "LM Studio, vLLM, llama.cpp veya OpenRouter",
                        "LM Studio, vLLM, llama.cpp, Groq, or OpenRouter",
                    ),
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
            let d_title = Label::new(Some(provider_display_name(current_sel)));
            d_title.add_css_class("studio-card-title");
            d_title.set_hexpand(true);
            d_title.set_halign(gtk4::Align::Start);
            d_hdr.append(&d_title);
            if cfg.omnibar.ai_provider == current_sel {
                let act_b = Label::new(Some(t("Aktif Sağlayıcı", "Active Provider")));
                act_b.add_css_class("blazeai-local-rec-badge");
                d_hdr.append(&act_b);
            }
            card_c.append(&d_hdr);

            let m_lbl = Label::new(Some(t("Model adı", "Model name")));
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

            let u_lbl = Label::new(Some(t(
                "Özel API veya Ollama adresi",
                "Custom API or Ollama base URL",
            )));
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
            u_entry.set_placeholder_text(Some(t(
                "https://... veya http://127.0.0.1:11434",
                "https://... or http://127.0.0.1:11434",
            )));
            card_c.append(&u_entry);

            let k_entry = PasswordEntry::builder()
                .placeholder_text(t(
                    "API anahtarınızı girin (0600 yerel kasa)",
                    "Enter your API key (0600 local vault)",
                ))
                .show_peek_icon(true)
                .build();
            if current_sel.requires_api_key() {
                let k_lbl = Label::new(Some(t(
                    "API Anahtarı (0600 yerel kasa · diskte korumalı)",
                    "API Key (0600 local vault · protected on disk)",
                )));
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
            let probe_btn = Button::with_label(t(
                "Modelleri Test Et / Listele",
                "Test / List Models",
            ));
            probe_btn.add_css_class("studio-secondary-btn");
            let save_btn = Button::with_label(t("Kaydet ve Aktif Yap", "Save & Activate"));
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
                    let cur_cfg = SolarConfig::load().omnibar;
                    if let Err(err) = crate::ai_privacy::ensure_provider_probe_allowed(
                        &cur_cfg,
                        current_sel,
                        &url,
                    ) {
                        sl.set_text(&err);
                        return;
                    }
                    sl.set_text(t(
                        "Sağlayıcıdan desteklenen modeller sorgulanıyor...",
                        "Querying supported models from provider...",
                    ));
                    let (tx, rx) = async_channel::bounded::<Result<Vec<String>, String>>(1);
                    std::thread::spawn(move || {
                        let _ = tx.send_blocking(probe_provider_models_for_cfg(
                            &cur_cfg,
                            current_sel,
                            &key,
                            &url,
                        ));
                    });
                    let sl2 = sl.clone();
                    glib::spawn_future_local(async move {
                        if let Ok(res) = rx.recv().await {
                            match res {
                                Ok(models) if !models.is_empty() => {
                                    let sample = models
                                        .iter()
                                        .take(5)
                                        .cloned()
                                        .collect::<Vec<_>>()
                                        .join(", ");
                                    sl2.set_text(&if ui_lang().is_tr() {
                                        format!("{} model doğrulandı: {}", models.len(), sample)
                                    } else {
                                        format!("{} models verified: {}", models.len(), sample)
                                    });
                                }
                                Ok(_) => sl2.set_text(t(
                                    "Bağlantı başarılı; model listesi boş döndü.",
                                    "Connected successfully; model list was empty.",
                                )),
                                Err(err) => sl2.set_text(&format!(
                                    "{}: {}",
                                    t("Doğrulama hatası", "Verification error"),
                                    err
                                )),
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
                            sl.set_text(&format!("{}: {}", t("Geçersiz adres", "Invalid URL"), err));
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
                    let eff_m = if model_val.is_empty() {
                        current_sel.default_model()
                    } else {
                        &model_val
                    };
                    sl.set_text(&if ui_lang().is_tr() {
                        format!(
                            "{} ({}) kaydedildi ve aktif edildi.",
                            provider_display_name(current_sel),
                            eff_m
                        )
                    } else {
                        format!(
                            "{} ({}) saved and activated.",
                            provider_display_name(current_sel),
                            eff_m
                        )
                    });
                    cl_s.pulse(
                        t("Sağlayıcı kaydedildi", "Provider saved"),
                        FluidCloudTone::Success,
                        false,
                    );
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

            let title = Label::new(Some(t("Kullanım", "Usage & Analytics")));
            title.add_css_class("studio-view-title");
            title.set_halign(gtk4::Align::Start);
            let sub = Label::new(Some(t(
                "Yerel BlazeAI oturum arşivinizden hesaplanan canlı kullanım ve 52 haftalık aktivite özeti",
                "Live usage metrics and 52-week activity summary computed from your local BlazeAI session archive",
            )));
            sub.add_css_class("studio-view-sub");
            sub.set_halign(gtk4::Align::Start);
            out_c.append(&title);
            out_c.append(&sub);

            // 4 KPI Cards
            let kpi_grid = Grid::new();
            kpi_grid.set_column_spacing(12);
            kpi_grid.set_column_homogeneous(true);
            for (idx, (val, label)) in [
                (snap.project_count.to_string(), t("Projeler", "Projects")),
                (
                    snap.installed_local_models.to_string(),
                    t("Yerel Modeller", "Local Models"),
                ),
                (
                    snap.configured_providers.to_string(),
                    t("Hazır Sağlayıcılar", "Ready Providers"),
                ),
                (
                    snap.total_sessions.to_string(),
                    t("Kayıtlı Oturum", "Saved Sessions"),
                ),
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
            let foot_5h = if ui_lang().is_tr() {
                format!("{} mesaj işlendi", snap.last_5h_messages)
            } else {
                format!(
                    "{} {} processed",
                    snap.last_5h_messages,
                    if snap.last_5h_messages == 1 {
                        "message"
                    } else {
                        "messages"
                    }
                )
            };
            let foot_7d = if ui_lang().is_tr() {
                format!(
                    "{} mesaj · {} toplam",
                    snap.last_7d_messages, snap.total_messages
                )
            } else {
                format!(
                    "{} {} · {} total",
                    snap.last_7d_messages,
                    if snap.last_7d_messages == 1 {
                        "message"
                    } else {
                        "messages"
                    },
                    snap.total_messages
                )
            };
            for (idx, (hdr_t, hdr_sub, pct, foot_l, foot_r)) in [
                (
                    t("Mevcut oturum penceresi", "Current session window"),
                    t("Son 5 saatlik kayan aktivite", "Rolling 5-hour activity"),
                    pct_5h,
                    foot_5h,
                    t("Bulut & Yerel Karma", "Cloud & Local Hybrid").to_string(),
                ),
                (
                    t("Haftalık aktivite", "Weekly activity"),
                    t("Son 7 gündeki tüm oturumlar", "All sessions over the last 7 days"),
                    pct_7d,
                    foot_7d,
                    t("Yerel Arşiv Verisi", "Local Archive Data").to_string(),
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
                let pct_int = (pct * 100.0).round() as u32;
                let pct_lbl = Label::new(Some(&if ui_lang().is_tr() {
                    format!("%{}", pct_int)
                } else {
                    format!("{}%", pct_int)
                }));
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

            // Token Economy & KV-Cache Efficiency Card
            let budget_card = GtkBox::new(Orientation::Vertical, 10);
            budget_card.add_css_class("studio-card");
            let b_top = GtkBox::new(Orientation::Horizontal, 10);
            let b_left = GtkBox::new(Orientation::Vertical, 2);
            b_left.set_hexpand(true);
            let b_title = Label::new(Some(t(
                "Token Ekonomisi ve Önbellek Verimliliği",
                "Token Economy & Cache Efficiency",
            )));
            b_title.add_css_class("studio-card-title");
            b_title.set_halign(gtk4::Align::Start);
            let b_sub = Label::new(Some(t(
                "Günlük bütçe tavanı, KV-Cache prefix yeniden kullanımı ve Caveman alt-ajan tasarrufu",
                "Daily budget ceiling, KV-Cache prefix reuse, and Caveman subagent compression savings",
            )));
            b_sub.add_css_class("studio-kbd-hint");
            b_sub.set_halign(gtk4::Align::Start);
            b_left.append(&b_title);
            b_left.append(&b_sub);
            b_top.append(&b_left);

            let budget_pct = ((snap.today_tokens_est as f64)
                / (snap.daily_budget_tokens.max(1) as f64))
                .clamp(0.0, 1.0);
            let b_badge = Label::new(Some(&format!(
                "{} / {}",
                format_compact_tokens(snap.today_tokens_est),
                format_compact_tokens(snap.daily_budget_tokens)
            )));
            b_badge.add_css_class("studio-kpi-accent");
            b_top.append(&b_badge);
            budget_card.append(&b_top);

            let b_bar = ProgressBar::new();
            b_bar.set_fraction(budget_pct.max(0.02));
            budget_card.append(&b_bar);

            let b_foot = GtkBox::new(Orientation::Horizontal, 8);
            let saved_lbl = Label::new(Some(&if ui_lang().is_tr() {
                format!(
                    "Tahmini tasarruf (KV-Cache + Caveman): ~{} token",
                    format_compact_tokens(snap.estimated_saved_tokens)
                )
            } else {
                format!(
                    "Estimated savings (KV-Cache + Caveman): ~{} tokens",
                    format_compact_tokens(snap.estimated_saved_tokens)
                )
            }));
            saved_lbl.add_css_class("studio-kbd-hint");
            saved_lbl.set_hexpand(true);
            saved_lbl.set_halign(gtk4::Align::Start);
            let route_lbl = Label::new(Some(t(
                "Dinamik Efor ve Complexity Router Aktif",
                "Dynamic Effort & Complexity Router Active",
            )));
            route_lbl.add_css_class("studio-kbd-hint");
            b_foot.append(&saved_lbl);
            b_foot.append(&route_lbl);
            budget_card.append(&b_foot);
            out_c.append(&budget_card);

            // 52-Week Cairo Heatmap Card
            let heat_card = GtkBox::new(Orientation::Vertical, 12);
            heat_card.add_css_class("studio-card");

            let h_top = GtkBox::new(Orientation::Horizontal, 12);
            let h_left = GtkBox::new(Orientation::Vertical, 2);
            h_left.set_hexpand(true);
            let h_title = Label::new(Some(t("Token Aktivitesi", "Token Activity")));
            h_title.add_css_class("studio-card-title");
            h_title.set_halign(gtk4::Align::Start);
            let h_sub = Label::new(Some(t(
                "Son 52 haftalık günlük yerel sohbet aktivite haritası",
                "Daily local chat activity heatmap across the last 52 weeks",
            )));
            h_sub.add_css_class("studio-kbd-hint");
            h_sub.set_halign(gtk4::Align::Start);
            h_left.append(&h_title);
            h_left.append(&h_sub);
            h_top.append(&h_left);

            for (lbl_t, val_t) in [
                (
                    t("Girdi Token", "Input Tokens"),
                    format_compact_tokens(snap.input_tokens_est),
                ),
                (
                    t("Çıktı Token", "Output Tokens"),
                    format_compact_tokens(snap.output_tokens_est),
                ),
                (
                    t("Toplam Token", "Total Tokens"),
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

            let hover_lbl = Label::new(Some(t(
                "Detay görmek için bir gün hücresinin üzerine gelin",
                "Hover over a day cell to inspect details",
            )));
            hover_lbl.add_css_class("studio-kbd-hint");
            hover_lbl.set_halign(gtk4::Align::End);

            let canvas = build_usage_heatmap_canvas(
                Rc::new(snap.heatmap),
                cfg.effective_appearance().accent_hex,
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
// VIEW 6: CODING & SYSTEM AGENTS VIEW (Ajanlar & SysDoctor — Phase 1 Hub)
// - Core BlazeOS Engineering Roster (Persephone · Stolas · Köz)
// - Live Deterministic Blaze SysDoctor OS Diagnostic Engine + Guided Repairs
// - External Coding Agents Bridge & Multi-Agent Swarm Readiness Strip
// ==============================================================================

fn render_sysdoctor_results_into(
    results_box: &GtkBox,
    results: &[SysDebugProbeResult],
    status_lbl: &Label,
) {
    while let Some(ch) = results_box.first_child() {
        results_box.remove(&ch);
    }

    let ok_cnt = results.iter().filter(|r| r.status == "ok").count();
    let warn_cnt = results.iter().filter(|r| r.status == "warn").count();
    let err_cnt = results.iter().filter(|r| r.status == "error").count();
    let repair_list: Vec<_> = results
        .iter()
        .flat_map(|r| r.repair_suggestions.iter().cloned())
        .collect();

    // 4-column summary KPI strip
    let kpi_grid = Grid::new();
    kpi_grid.set_column_spacing(10);
    kpi_grid.set_column_homogeneous(true);
    for (idx, (val, lbl)) in [
        (ok_cnt.to_string(), t("Sağlıklı", "Healthy")),
        (warn_cnt.to_string(), t("Uyarı", "Warnings")),
        (err_cnt.to_string(), t("Hata", "Errors")),
        (repair_list.len().to_string(), t("Önerilen Onarım", "Guided Repairs")),
    ]
    .iter()
    .enumerate()
    {
        let c = GtkBox::new(Orientation::Vertical, 4);
        c.add_css_class("studio-card-selectable");
        let v = Label::new(Some(val));
        v.add_css_class("studio-kpi-accent");
        v.set_halign(gtk4::Align::Start);
        let l = Label::new(Some(lbl));
        l.add_css_class("studio-view-sub");
        l.set_halign(gtk4::Align::Start);
        c.append(&v);
        c.append(&l);
        kpi_grid.attach(&c, idx as i32, 0, 1, 1);
    }
    results_box.append(&kpi_grid);

    // 2-column grid of probe result cards
    let probes_grid = Grid::new();
    probes_grid.set_column_spacing(10);
    probes_grid.set_row_spacing(10);
    probes_grid.set_column_homogeneous(true);

    for (idx, item) in results.iter().enumerate() {
        let card = GtkBox::new(Orientation::Vertical, 6);
        card.add_css_class("studio-card-selectable");
        card.set_hexpand(true);

        let top = GtkBox::new(Orientation::Horizontal, 8);
        let title_lbl = Label::new(Some(&item.title));
        title_lbl.add_css_class("blazeai-msg-speaker");
        title_lbl.set_halign(gtk4::Align::Start);
        title_lbl.set_hexpand(true);
        title_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        top.append(&title_lbl);

        let badge_txt = match item.status.as_str() {
            "ok" => t("SAĞLIKLI", "OK"),
            "warn" => t("UYARI", "WARN"),
            "error" => t("HATA", "ERROR"),
            _ => t("YOK", "N/A"),
        };
        let badge = Label::new(Some(&format!("{} · {}ms", badge_txt, item.duration_ms)));
        badge.add_css_class("studio-kbd-hint");
        top.append(&badge);
        card.append(&top);

        let sum_lbl = Label::new(Some(&item.summary));
        sum_lbl.add_css_class("studio-view-sub");
        sum_lbl.set_halign(gtk4::Align::Start);
        sum_lbl.set_wrap(true);
        sum_lbl.set_xalign(0.0);
        card.append(&sum_lbl);

        if !item.output.trim().is_empty() {
            let exp = Expander::new(Some(t("Ham çıktıyı göster", "Show redacted output")));
            let preview_txt: String = item.output.chars().take(1800).collect();
            let code_lbl = Label::new(Some(&preview_txt));
            code_lbl.add_css_class("studio-code-box");
            code_lbl.set_wrap(true);
            code_lbl.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
            code_lbl.set_selectable(true);
            code_lbl.set_xalign(0.0);
            code_lbl.set_halign(gtk4::Align::Fill);
            exp.set_child(Some(&code_lbl));
            card.append(&exp);
        }

        let col = (idx % 2) as i32;
        let row = (idx / 2) as i32;
        probes_grid.attach(&card, col, row, 1, 1);
    }
    results_box.append(&probes_grid);

    // Guided approval-only repair suggestions (never auto-executed)
    if !repair_list.is_empty() {
        let rep_hdr = Label::new(Some(t(
            "Onay Bekleyen Sistem Onarım Önerileri (Otomatik Çalıştırılmaz)",
            "Approval-Gated System Repair Proposals (Never Auto-Executed)",
        )));
        rep_hdr.add_css_class("studio-card-title");
        rep_hdr.set_halign(gtk4::Align::Start);
        rep_hdr.set_margin_top(6);
        results_box.append(&rep_hdr);

        for rep in repair_list {
            let rcard = GtkBox::new(Orientation::Vertical, 6);
            rcard.add_css_class("blazeai-proposal-card");

            let rtop = GtkBox::new(Orientation::Horizontal, 8);
            let rtitle = Label::new(Some(&rep.title));
            rtitle.add_css_class("blazeai-msg-speaker");
            rtitle.set_halign(gtk4::Align::Start);
            rtitle.set_hexpand(true);
            rtop.append(&rtitle);

            if rep.requires_polkit {
                let pb = Label::new(Some(t("Polkit Onayı", "Polkit Auth")));
                pb.add_css_class("studio-kbd-hint");
                rtop.append(&pb);
            }
            if rep.recommends_snapshot {
                let sb = Label::new(Some(t("Önce Snapshot Önerilir", "Snapshot Recommended")));
                sb.add_css_class("studio-kbd-hint");
                rtop.append(&sb);
            }
            rcard.append(&rtop);

            let rdesc = Label::new(Some(&rep.description));
            rdesc.add_css_class("studio-view-sub");
            rdesc.set_halign(gtk4::Align::Start);
            rdesc.set_wrap(true);
            rdesc.set_xalign(0.0);
            rcard.append(&rdesc);

            let cmd_lbl = Label::new(Some(&format!("$ {}", rep.command)));
            cmd_lbl.add_css_class("studio-code-box");
            cmd_lbl.set_halign(gtk4::Align::Fill);
            cmd_lbl.set_xalign(0.0);
            cmd_lbl.set_selectable(true);
            cmd_lbl.set_wrap(true);
            rcard.append(&cmd_lbl);

            let act_row = GtkBox::new(Orientation::Horizontal, 8);
            let run_btn = Button::with_label(t(
                "Terminalde Onayla & Çalıştır",
                "Approve & Run in Terminal",
            ));
            run_btn.add_css_class("studio-secondary-btn");
            let rep_title = rep.title.clone();
            let rep_cmd = rep.command.clone();
            let st_lbl = status_lbl.clone();
            run_btn.connect_clicked(move |_| {
                let prop = build_command_approval_proposal(&rep_title, &rep_cmd);
                if let Some(ref reason) = prop.blocked_reason {
                    st_lbl.set_text(&format!(
                        "{}: {}",
                        t("Güvenlik engeli", "Safety shield blocked"),
                        reason
                    ));
                    return;
                }
                match launch_approved_command_in_terminal(&prop) {
                    Ok(()) => st_lbl.set_text(&format!(
                        "{}: {}",
                        t("Onarım terminalde açıldı", "Repair launched in terminal"),
                        rep_title
                    )),
                    Err(e) => st_lbl.set_text(&format!("{}: {}", t("Hata", "Error"), e)),
                }
            });
            act_row.append(&run_btn);
            rcard.append(&act_row);
            results_box.append(&rcard);
        }
    }
}

pub fn build_studio_agents_view(
    fluid_cloud: FluidCloud,
    on_state_changed: Rc<dyn Fn()>,
    on_dispatch_prompt: Rc<dyn Fn(String)>,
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

    let title = Label::new(Some(t(
        "Kodlama & Sistem Ajanları",
        "Coding & System Agents",
    )));
    title.add_css_class("studio-view-title");
    title.set_halign(gtk4::Align::Start);
    let sub = Label::new(Some(t(
        "Persephone, Stolas ve Köz mühendislik kadrosu · Canlı Blaze SysDoctor OS hata ayıklama motoru · Harici kodlama ajanları köprüsü",
        "Persephone, Stolas & Köz engineering roster · Live Blaze SysDoctor OS diagnostics · External coding agents bridge",
    )));
    sub.add_css_class("studio-view-sub");
    sub.set_halign(gtk4::Align::Start);
    sub.set_wrap(true);
    sub.set_xalign(0.0);
    outer.append(&title);
    outer.append(&sub);

    // ── Section 1: Core Engineering Roster (Persephone, Stolas, Köz) ─────────
    let roster_hdr = Label::new(Some(t(
        "BlazeOS Mühendislik Kadrosu",
        "BlazeOS Engineering Roster",
    )));
    roster_hdr.add_css_class("studio-card-title");
    roster_hdr.set_halign(gtk4::Align::Start);
    outer.append(&roster_hdr);

    let roster_grid = Grid::new();
    roster_grid.set_column_spacing(12);
    roster_grid.set_row_spacing(12);
    roster_grid.set_column_homogeneous(true);
    outer.append(&roster_grid);

    // ── Section 2: Blaze SysDoctor — Live OS Diagnostics ─────────────────────
    let doctor_card = GtkBox::new(Orientation::Vertical, 12);
    doctor_card.add_css_class("studio-card");

    let doc_hdr_row = GtkBox::new(Orientation::Horizontal, 10);
    let doc_title_col = GtkBox::new(Orientation::Vertical, 3);
    doc_title_col.set_hexpand(true);
    let doc_title = Label::new(Some(t(
        "Blaze SysDoctor — Canlı OS Hata Ayıklama Motoru",
        "Blaze SysDoctor — Live OS Diagnostic Engine",
    )));
    doc_title.add_css_class("studio-card-title");
    doc_title.set_halign(gtk4::Align::Start);
    let doc_sub = Label::new(Some(t(
        "Salt-okunur deterministik sistem taraması (blaze-doctor, blaze-bootctl, blaze-gen, systemd, journalctl, coredumpctl, SELinux, Niri, Btrfs, Sentinel). Hassas anahtarlar ve belirteçler otomatik maskelenir.",
        "Read-only deterministic OS probes (blaze-doctor, blaze-bootctl, blaze-gen, systemd, journalctl, coredumpctl, SELinux, Niri, Btrfs, Sentinel). Tokens and private keys are automatically redacted.",
    )));
    doc_sub.add_css_class("studio-view-sub");
    doc_sub.set_halign(gtk4::Align::Start);
    doc_sub.set_wrap(true);
    doc_sub.set_xalign(0.0);
    doc_title_col.append(&doc_title);
    doc_title_col.append(&doc_sub);
    doc_hdr_row.append(&doc_title_col);
    doctor_card.append(&doc_hdr_row);

    let action_row = GtkBox::new(Orientation::Horizontal, 8);
    let scan_all_btn = Button::with_label(t("Tam Sistem Taraması Başlat", "Run Full System Scan"));
    scan_all_btn.add_css_class("studio-accent-btn");
    let analyze_btn = Button::with_label(t("Persephone ile Analiz Et", "Analyze with Persephone"));
    analyze_btn.add_css_class("studio-secondary-btn");
    analyze_btn.set_sensitive(false);
    let status_lbl = Label::new(Some(t(
        "Sistem taramasına hazır",
        "Ready to scan OS health",
    )));
    status_lbl.add_css_class("studio-kbd-hint");
    status_lbl.set_hexpand(true);
    status_lbl.set_halign(gtk4::Align::End);
    status_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    action_row.append(&scan_all_btn);
    action_row.append(&analyze_btn);
    action_row.append(&status_lbl);
    doctor_card.append(&action_row);

    // Quick individual probe chips (2 clean rows of 5)
    let probes_bar = Grid::new();
    probes_bar.set_column_spacing(6);
    probes_bar.set_row_spacing(6);
    probes_bar.set_column_homogeneous(true);
    let quick_probes: [(SysDebugProbe, &str); 10] = [
        (SysDebugProbe::Doctor, "Blaze Doctor"),
        (SysDebugProbe::BootState, t("Önyükleme", "Boot State")),
        (SysDebugProbe::Generations, t("Nesiller", "Generations")),
        (SysDebugProbe::FailedUnits, t("Servisler", "Systemd")),
        (SysDebugProbe::JournalErrors, t("Günlük (p3)", "Journal p3")),
        (SysDebugProbe::Coredumps, t("Çökmeler", "Coredumps")),
        (SysDebugProbe::SelinuxAvc, "SELinux AVC"),
        (SysDebugProbe::NiriState, "Niri / Wayland"),
        (SysDebugProbe::StorageBtrfs, t("Btrfs & Disk", "Storage")),
        (SysDebugProbe::SecuritySentinel, "Sentinel"),
    ];
    doctor_card.append(&probes_bar);

    let results_box = GtkBox::new(Orientation::Vertical, 10);
    doctor_card.append(&results_box);

    // ── Swarm board: Persephone -> Stolas -> Köz pipeline + last run ─────────
    let swarm_card = GtkBox::new(Orientation::Vertical, 8);
    swarm_card.add_css_class("studio-card");
    let sw_title = Label::new(Some(t(
        "Kadro Panosu: Persephone → Stolas → Köz",
        "Swarm Board: Persephone → Stolas → Köz",
    )));
    sw_title.add_css_class("studio-card-title");
    sw_title.set_halign(gtk4::Align::Start);
    let sw_sub = Label::new(Some(t(
        "Çalışma Alanında /kadro <görev> yazın: Persephone salt-okunur plan çıkarır, Stolas uygular (izin kipine göre onay kartlarıyla), Köz VERDICT ile doğrular. En fazla 1 otomatik yeniden deneme; onay bekleyen değişiklikler doğrulamadan önce durur.",
        "Type /kadro <task> in the Workspace: Persephone drafts a read-only plan, Stolas implements (with approval cards per permission mode), Köz verifies with a VERDICT. At most 1 automatic retry; pending approvals stop the run before verification.",
    )));
    sw_sub.add_css_class("studio-view-sub");
    sw_sub.set_halign(gtk4::Align::Start);
    sw_sub.set_wrap(true);
    sw_sub.set_xalign(0.0);
    swarm_card.append(&sw_title);
    swarm_card.append(&sw_sub);
    let format_swarm_last = || match crate::agent_swarm::load_last_outcome() {
        Some(o) => format!(
            "{}: {} · {} · {}",
            t("Son çalıştırma", "Last run"),
            o.final_stage.label(),
            o.goal.chars().take(60).collect::<String>(),
            o.summary.chars().take(90).collect::<String>()
        ),
        None => t("Henüz kadro çalıştırılmadı", "No swarm run recorded yet").to_string(),
    };
    let sw_last = Label::new(Some(&format_swarm_last()));
    sw_last.add_css_class("studio-kbd-hint");
    sw_last.set_halign(gtk4::Align::Start);
    sw_last.set_wrap(true);
    sw_last.set_xalign(0.0);
    swarm_card.append(&sw_last);
    outer.append(&swarm_card);

    // ── Section 3: External Coding Agents Bridge & Swarm Readiness Strip ─────
    let ext_card = GtkBox::new(Orientation::Vertical, 10);
    ext_card.add_css_class("studio-card");
    let ext_title = Label::new(Some(t(
        "Harici Kodlama Ajanları Köprüsü & Çoklu Ajan Kadrosu",
        "External Coding Agents Bridge & Multi-Agent Swarm",
    )));
    ext_title.add_css_class("studio-card-title");
    ext_title.set_halign(gtk4::Align::Start);
    let ext_sub = Label::new(Some(t(
        "Varsayılan olarak görevler yerel Persephone / Stolas / Köz kadrosuyla çalışır. Kurulu harici ajana devretmek için: /ajan <claude|opencode|codex|cursor> <görev>. Ajanlar kendi kurulu sürümünüz ve kendi oturumunuzla çalışır; salt-okunur (/plan, İnceleme İste, Varsayılan) modda yazma yapamazlar.",
        "By default tasks run on the native Persephone / Stolas / Köz roster. Delegate to an installed external agent with: /ajan <claude|opencode|codex|cursor> <task>. Agents run with your own install and login; they cannot write in read-only (/plan, Request Review, Default) modes.",
    )));
    ext_sub.add_css_class("studio-view-sub");
    ext_sub.set_halign(gtk4::Align::Start);
    ext_sub.set_wrap(true);
    ext_sub.set_xalign(0.0);
    ext_card.append(&ext_title);
    ext_card.append(&ext_sub);

    let ext_refresh_btn = Button::with_label(t("Ajanları Yeniden Tara", "Rescan Agents"));
    ext_refresh_btn.add_css_class("studio-secondary-btn");
    ext_refresh_btn.set_halign(gtk4::Align::Start);
    ext_card.append(&ext_refresh_btn);

    let ext_grid = Grid::new();
    ext_grid.set_column_spacing(8);
    ext_grid.set_row_spacing(8);
    ext_grid.set_column_homogeneous(true);
    ext_card.append(&ext_grid);
    outer.append(&ext_card);
    // SysDoctor (long diagnostic list) goes last so external agents stay above the fold.
    outer.append(&doctor_card);

    let ext_status_lbl = status_lbl.clone();
    let rescan_external: Rc<dyn Fn()> = {
        let grid_c = ext_grid.clone();
        let btn_c = ext_refresh_btn.clone();
        let st_c = ext_status_lbl.clone();
        Rc::new(move || {
            btn_c.set_sensitive(false);
            let (tx, rx) = async_channel::bounded::<Vec<crate::coding_bridge::DetectedExternalAgent>>(1);
            std::thread::spawn(move || {
                let _ = tx.send_blocking(crate::coding_bridge::detect_installed_agents());
            });
            let grid_d = grid_c.clone();
            let btn_d = btn_c.clone();
            let st_d = st_c.clone();
            glib::spawn_future_local(async move {
                if let Ok(list) = rx.recv().await {
                    while let Some(ch) = grid_d.first_child() {
                        grid_d.remove(&ch);
                    }
                    let found = list.iter().filter(|a| a.available).count();
                    for (idx, a) in list.iter().enumerate() {
                        let card = GtkBox::new(Orientation::Vertical, 4);
                        card.add_css_class("studio-card-selectable");
                        if a.available {
                            card.add_css_class("studio-card-active");
                        }
                        let n = Label::new(Some(&a.display_name));
                        n.add_css_class("blazeai-msg-speaker");
                        n.set_halign(gtk4::Align::Start);
                        let p = Label::new(Some(&a.protocol));
                        p.add_css_class("studio-kbd-hint");
                        p.set_halign(gtk4::Align::Start);
                        let state_txt = if a.available {
                            match &a.version {
                                Some(v) => format!("{} · {}", t("Kurulu", "Installed"), v),
                                None => t("Kurulu", "Installed").to_string(),
                            }
                        } else {
                            t("Kurulu değil", "Not installed").to_string()
                        };
                        let st = Label::new(Some(&state_txt));
                        st.add_css_class("studio-view-sub");
                        st.set_halign(gtk4::Align::Start);
                        st.set_wrap(true);
                        st.set_xalign(0.0);
                        card.append(&n);
                        card.append(&p);
                        card.append(&st);
                        if !a.headless {
                            let note = Label::new(Some(t(
                                "Arka plan arayüzü yok: yalnızca terminalde etkileşimli",
                                "No headless interface: interactive terminal only",
                            )));
                            note.add_css_class("studio-kbd-hint");
                            note.set_halign(gtk4::Align::Start);
                            note.set_wrap(true);
                            note.set_xalign(0.0);
                            card.append(&note);
                        }
                        if a.available {
                            let login = Button::with_label(if a.headless {
                                t("Terminalde Giriş Yap", "Log in via Terminal")
                            } else {
                                t("Terminalde Aç", "Open in Terminal")
                            });
                            login.add_css_class("studio-secondary-btn");
                            let hint = a.login_hint.clone();
                            let disp = a.display_name.clone();
                            let st_c2 = st_d.clone();
                            login.connect_clicked(move |_| {
                                let prop = build_command_approval_proposal(&disp, &hint);
                                if let Some(ref r) = prop.blocked_reason {
                                    st_c2.set_text(r);
                                    return;
                                }
                                match launch_approved_command_in_terminal(&prop) {
                                    Ok(()) => st_c2.set_text(&format!(
                                        "{}: {}",
                                        disp,
                                        t("terminal açıldı", "terminal opened")
                                    )),
                                    Err(e) => st_c2.set_text(&e),
                                }
                            });
                            card.append(&login);
                        }
                        grid_d.attach(&card, (idx % 5) as i32, (idx / 5) as i32, 1, 1);
                    }
                    st_d.set_text(&if ui_lang().is_en() {
                        format!("{} of {} external agents installed", found, list.len())
                    } else {
                        format!("{} / {} harici ajan kurulu", found, list.len())
                    });
                }
                btn_d.set_sensitive(true);
            });
        })
    };
    {
        let r = rescan_external.clone();
        ext_refresh_btn.connect_clicked(move |_| r());
    }
    rescan_external();

    // State shared between scan button, quick probe pills, and Persephone analysis button
    let last_results: Rc<RefCell<Vec<SysDebugProbeResult>>> = Rc::new(RefCell::new(Vec::new()));
    let scan_busy = Rc::new(Cell::new(false));
    let initial_scan_started = Rc::new(Cell::new(false));

    let trigger_scan: Rc<dyn Fn(Option<SysDebugProbe>)> = {
        let busy_c = scan_busy.clone();
        let scan_btn_c = scan_all_btn.clone();
        let analyze_btn_c = analyze_btn.clone();
        let status_c = status_lbl.clone();
        let res_box_c = results_box.clone();
        let last_res_c = last_results.clone();
        let cloud_c = fluid_cloud.clone();
        Rc::new(move |single_probe: Option<SysDebugProbe>| {
            if busy_c.get() {
                return;
            }
            busy_c.set(true);
            scan_btn_c.set_sensitive(false);
            cloud_c.pulse(
                t("SysDoctor taraması çalışıyor...", "Running SysDoctor scan..."),
                FluidCloudTone::Info,
                false,
            );
            status_c.set_text(if let Some(p) = single_probe {
                p.localized_title()
            } else {
                t(
                    "Blaze SysDoctor 10 tanı probunu çalıştırıyor...",
                    "Blaze SysDoctor running 10 OS probes...",
                )
            });

            let (tx, rx) = async_channel::bounded::<Vec<SysDebugProbeResult>>(1);
            std::thread::spawn(move || {
                let data = match single_probe {
                    Some(p) => vec![run_probe(p)],
                    None => run_full_sysdoctor_snapshot(),
                };
                let _ = tx.send_blocking(data);
            });

            let busy_done = busy_c.clone();
            let scan_btn_done = scan_btn_c.clone();
            let analyze_btn_done = analyze_btn_c.clone();
            let status_done = status_c.clone();
            let res_box_done = res_box_c.clone();
            let last_res_done = last_res_c.clone();
            let cloud_done = cloud_c.clone();
            glib::spawn_future_local(async move {
                if let Ok(results) = rx.recv().await {
                    let ok_cnt = results.iter().filter(|r| r.status == "ok").count();
                    let warn_cnt = results.iter().filter(|r| r.status == "warn").count();
                    let err_cnt = results.iter().filter(|r| r.status == "error").count();
                    render_sysdoctor_results_into(&res_box_done, &results, &status_done);
                    status_done.set_text(&if ui_lang().is_en() {
                        format!(
                            "Scan complete · {} healthy · {} warn · {} error",
                            ok_cnt, warn_cnt, err_cnt
                        )
                    } else {
                        format!(
                            "Tarama tamamlandı · {} sağlıklı · {} uyarı · {} hata",
                            ok_cnt, warn_cnt, err_cnt
                        )
                    });
                    *last_res_done.borrow_mut() = results;
                    analyze_btn_done.set_sensitive(true);
                    let tone = if err_cnt > 0 {
                        FluidCloudTone::Warning
                    } else {
                        FluidCloudTone::Success
                    };
                    cloud_done.pulse(
                        t("Blaze SysDoctor taraması tamamlandı", "Blaze SysDoctor scan complete"),
                        tone,
                        false,
                    );
                }
                scan_btn_done.set_sensitive(true);
                busy_done.set(false);
            });
        })
    };

    {
        let trig = trigger_scan.clone();
        scan_all_btn.connect_clicked(move |_| trig(None));
    }

    for (idx, (probe, label)) in quick_probes.iter().enumerate() {
        let btn = Button::with_label(label);
        btn.add_css_class("studio-secondary-btn");
        let p = *probe;
        let trig = trigger_scan.clone();
        btn.connect_clicked(move |_| trig(Some(p)));
        probes_bar.attach(&btn, (idx % 5) as i32, (idx / 5) as i32, 1, 1);
    }

    {
        let last_res_c = last_results.clone();
        let on_st = on_state_changed.clone();
        let on_disp = on_dispatch_prompt.clone();
        analyze_btn.connect_clicked(move |_| {
            let results = last_res_c.borrow().clone();
            if results.is_empty() {
                return;
            }
            let _ = SolarConfig::update(|c| {
                c.omnibar.apply_character_preset(CompanionCharacter::Persephone);
            });
            on_st();
            let snapshot_txt = format_sysdoctor_for_prompt(&results);
            let prompt = if ui_lang().is_en() {
                format!(
                    "Analyze this Blaze SysDoctor snapshot as Lead Architect & SysDoctor. Summarize real root causes, prioritize warnings/errors, and explain safe reversible next steps:\n\n{}",
                    snapshot_txt
                )
            } else {
                format!(
                    "Aşağıdaki Blaze SysDoctor tarama raporunu Baş Mimar & SysDoctor rolünle analiz et. Gerçek kök nedenleri özetle, uyarı/hataları önceliklendir ve geri alınabilir güvenli çözüm adımlarını açıkla:\n\n{}",
                    snapshot_txt
                )
            };
            on_disp(prompt);
        });
    }

    let roster_refresh_slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let rebuild_roster: Rc<dyn Fn()> = {
        let grid_c = roster_grid.clone();
        let on_st_outer = on_state_changed.clone();
        let self_slot = roster_refresh_slot.clone();
        Rc::new(move || {
            while let Some(ch) = grid_c.first_child() {
                grid_c.remove(&ch);
            }
            let cfg = SolarConfig::load();
            let active_ch = cfg.omnibar.active_character();

            let core_roster = [
                CompanionCharacter::Persephone,
                CompanionCharacter::Stolas,
                CompanionCharacter::Koz,
            ];
            for (idx, ch) in core_roster.iter().copied().enumerate() {
                let is_active = active_ch == Some(ch);
                let role = RosterEngineeringRole::for_character(Some(ch))
                    .unwrap_or(RosterEngineeringRole::CoderAndDebugger);

                let card = GtkBox::new(Orientation::Vertical, 10);
                card.add_css_class("studio-card");
                if is_active {
                    card.add_css_class("studio-card-active");
                }
                card.set_hexpand(true);

                let top = GtkBox::new(Orientation::Horizontal, 10);
                let (vis_shape, vis_expr, vis_color, vis_glasses) =
                    resolve_character_visuals(ch, &cfg.omnibar);
                let avatar = CompanionAvatarWidget::new_with_glasses(
                    vis_shape,
                    vis_expr,
                    &vis_color,
                    vis_glasses,
                    38,
                );
                top.append(avatar.widget());

                let id_col = GtkBox::new(Orientation::Vertical, 2);
                id_col.set_hexpand(true);
                let name_lbl = Label::new(Some(ch.display_name()));
                name_lbl.add_css_class("studio-card-title");
                name_lbl.set_halign(gtk4::Align::Start);
                let badge_lbl = Label::new(Some(role.localized_badge()));
                badge_lbl.add_css_class("studio-kbd-hint");
                badge_lbl.set_halign(gtk4::Align::Start);
                badge_lbl.set_wrap(true);
                badge_lbl.set_xalign(0.0);
                id_col.append(&name_lbl);
                id_col.append(&badge_lbl);
                top.append(&id_col);
                card.append(&top);

                let desc = Label::new(Some(role.localized_summary()));
                desc.add_css_class("studio-view-sub");
                desc.set_halign(gtk4::Align::Start);
                desc.set_wrap(true);
                desc.set_xalign(0.0);
                desc.set_vexpand(true);
                card.append(&desc);

                let select_btn = Button::with_label(if is_active {
                    t("Aktif Ajan", "Active Agent")
                } else {
                    t("Aktif Ajan Seç", "Set Active Agent")
                });
                select_btn.add_css_class(if is_active {
                    "studio-accent-btn"
                } else {
                    "studio-secondary-btn"
                });
                select_btn.set_sensitive(!is_active);
                let on_st_btn = on_st_outer.clone();
                let slot_btn = self_slot.clone();
                select_btn.connect_clicked(move |_| {
                    let _ = SolarConfig::update(|c| {
                        c.omnibar.apply_character_preset(ch);
                    });
                    on_st_btn();
                    let reb = slot_btn.borrow().clone();
                    if let Some(f) = reb {
                        f();
                    }
                });
                card.append(&select_btn);
                grid_c.attach(&card, idx as i32, 0, 1, 1);
            }
        })
    };
    *roster_refresh_slot.borrow_mut() = Some(rebuild_roster.clone());

    let refresh: Rc<dyn Fn()> = {
        let reb_r = rebuild_roster.clone();
        let init_flag = initial_scan_started.clone();
        let trig = trigger_scan.clone();
        let sw_last_r = sw_last.clone();
        Rc::new(move || {
            reb_r();
            sw_last_r.set_text(&format_swarm_last());
            if !init_flag.get() {
                init_flag.set(true);
                trig(None);
            }
        })
    };

    rebuild_roster();

    (scroll, refresh)
}

// ==============================================================================
// VIEW 7: PLUGINS & MCP HUB VIEW (Eklentiler & MCP — Phase 2 Universal Hub)
// - Curated official remote MCP catalog: GitHub, Figma, Cloudflare
// - Pure-Rust OAuth 2.1 PKCE browser connect + masked API Token entry
// - Freedesktop Secret Service / 0600 O_NOFOLLOW vault status badge
// - Custom Streamable HTTP (HTTPS) & Local stdio MCP server builder
// ==============================================================================

pub fn build_studio_plugins_view(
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
    scroll.set_child(Some(&outer));

    let title = Label::new(Some(t("Eklentiler & MCP Merkezi", "Plugins & MCP Hub")));
    title.add_css_class("studio-view-title");
    title.set_halign(gtk4::Align::Start);
    let sub = Label::new(Some(t(
        "GitHub, Figma, Cloudflare ve özel MCP sunucularını OAuth 2.1 PKCE veya şifreli kasa anahtarlarıyla Persephone, Stolas ve Köz'e bağlayın.",
        "Connect GitHub, Figma, Cloudflare, and custom MCP servers to Persephone, Stolas, and Köz via OAuth 2.1 PKCE or encrypted vault tokens.",
    )));
    sub.add_css_class("studio-view-sub");
    sub.set_halign(gtk4::Align::Start);
    sub.set_wrap(true);
    sub.set_xalign(0.0);
    outer.append(&title);
    outer.append(&sub);

    // Security & Vault Policy Banner
    let vault_banner = GtkBox::new(Orientation::Horizontal, 10);
    vault_banner.add_css_class("studio-card-selectable");
    let vault_backend_lbl = Label::new(Some(&format!(
        "{}: {} · {}",
        t("Kimlik Kasası", "Secret Vault"),
        crate::mcp_vault::McpVault::open_default().active_backend_label(),
        t(
            "Yazma araçları fail-closed onaylı (/plan salt-okunur)",
            "Mutating tools fail-closed approval-gated (/plan read-only)"
        )
    )));
    vault_backend_lbl.add_css_class("studio-kbd-hint");
    vault_backend_lbl.set_hexpand(true);
    vault_backend_lbl.set_halign(gtk4::Align::Start);
    vault_backend_lbl.set_wrap(true);
    vault_backend_lbl.set_xalign(0.0);
    let status_lbl = Label::new(Some(t("MCP Hub hazır", "MCP Hub ready")));
    status_lbl.add_css_class("studio-kbd-hint");
    status_lbl.set_halign(gtk4::Align::End);
    vault_banner.append(&vault_backend_lbl);
    vault_banner.append(&status_lbl);
    outer.append(&vault_banner);

    // Section 1: Curated Official MCP Catalog (GitHub, Figma, Cloudflare)
    let cur_hdr = Label::new(Some(t(
        "Resmi Eklenti Kataloğu (Streamable HTTP + OAuth 2.1)",
        "Official Plugin Catalog (Streamable HTTP + OAuth 2.1)",
    )));
    cur_hdr.add_css_class("studio-card-title");
    cur_hdr.set_halign(gtk4::Align::Start);
    outer.append(&cur_hdr);

    let curated_grid = Grid::new();
    curated_grid.set_column_spacing(12);
    curated_grid.set_row_spacing(12);
    curated_grid.set_column_homogeneous(true);
    outer.append(&curated_grid);

    // Section 2: Custom MCP Servers (User HTTP / Local stdio)
    let custom_hdr = Label::new(Some(t(
        "Özel MCP Sunucuları (HTTPS & Yerel stdio)",
        "Custom MCP Servers (HTTPS & Local stdio)",
    )));
    custom_hdr.add_css_class("studio-card-title");
    custom_hdr.set_halign(gtk4::Align::Start);
    outer.append(&custom_hdr);

    let custom_list_box = GtkBox::new(Orientation::Vertical, 8);
    outer.append(&custom_list_box);

    // Inline "+ Özel MCP Sunucusu Ekle" Card
    let add_card = GtkBox::new(Orientation::Vertical, 10);
    add_card.add_css_class("studio-card");
    let add_title = Label::new(Some(t(
        "+ Özel MCP Sunucusu Ekle",
        "+ Add Custom MCP Server",
    )));
    add_title.add_css_class("studio-card-title");
    add_title.set_halign(gtk4::Align::Start);
    add_card.append(&add_title);

    let kind_row = GtkBox::new(Orientation::Horizontal, 8);
    let mode_http_btn = Button::with_label("Streamable HTTP (HTTPS)");
    mode_http_btn.add_css_class("studio-secondary-btn");
    mode_http_btn.add_css_class("studio-pill-selected");
    let mode_stdio_btn = Button::with_label(t("Yerel stdio Komutu", "Local stdio Command"));
    mode_stdio_btn.add_css_class("studio-secondary-btn");
    kind_row.append(&mode_http_btn);
    kind_row.append(&mode_stdio_btn);
    add_card.append(&kind_row);

    let form_grid = Grid::new();
    form_grid.set_column_spacing(10);
    form_grid.set_row_spacing(8);
    form_grid.set_column_homogeneous(true);

    let id_entry = Entry::builder()
        .placeholder_text(t("Sunucu ID (örn: linear, postgres-local)", "Server ID (e.g. linear, postgres-local)"))
        .build();
    let name_entry = Entry::builder()
        .placeholder_text(t("Görünen Ad (örn: Linear Issues)", "Display Name (e.g. Linear Issues)"))
        .build();
    let endpoint_entry = Entry::builder()
        .placeholder_text("https://mcp.example.com/mcp")
        .build();
    let token_entry = PasswordEntry::builder()
        .placeholder_text(t("İsteğe bağlı Bearer Token (0600 kasa)", "Optional Bearer Token (0600 vault)"))
        .show_peek_icon(true)
        .build();

    form_grid.attach(&id_entry, 0, 0, 1, 1);
    form_grid.attach(&name_entry, 1, 0, 1, 1);
    form_grid.attach(&endpoint_entry, 0, 1, 1, 1);
    form_grid.attach(&token_entry, 1, 1, 1, 1);
    add_card.append(&form_grid);

    let add_submit_row = GtkBox::new(Orientation::Horizontal, 8);
    let add_save_btn = Button::with_label(t("Sunucuyu Kaydet", "Save Server"));
    add_save_btn.add_css_class("studio-accent-btn");
    let add_hint = Label::new(Some(t(
        "Uzak sunucular için yalnızca HTTPS kabul edilir; tokenlar blazeai_mcp.json yerine şifreli kasada saklanır.",
        "Remote servers enforce HTTPS; tokens are saved in the secret vault, never in blazeai_mcp.json.",
    )));
    add_hint.add_css_class("studio-view-sub");
    add_hint.set_hexpand(true);
    add_hint.set_halign(gtk4::Align::Start);
    add_hint.set_wrap(true);
    add_hint.set_xalign(0.0);
    add_submit_row.append(&add_save_btn);
    add_submit_row.append(&add_hint);
    add_card.append(&add_submit_row);
    outer.append(&add_card);

    let is_stdio_mode = Rc::new(Cell::new(false));
    {
        let m_flag = is_stdio_mode.clone();
        let b_http = mode_http_btn.clone();
        let b_stdio = mode_stdio_btn.clone();
        let ep = endpoint_entry.clone();
        let tok = token_entry.clone();
        mode_http_btn.connect_clicked(move |_| {
            m_flag.set(false);
            b_http.add_css_class("studio-pill-selected");
            b_stdio.remove_css_class("studio-pill-selected");
            ep.set_placeholder_text(Some("https://mcp.example.com/mcp"));
            tok.set_visible(true);
        });
    }
    {
        let m_flag = is_stdio_mode.clone();
        let b_http = mode_http_btn.clone();
        let b_stdio = mode_stdio_btn.clone();
        let ep = endpoint_entry.clone();
        let tok = token_entry.clone();
        mode_stdio_btn.connect_clicked(move |_| {
            m_flag.set(true);
            b_stdio.add_css_class("studio-pill-selected");
            b_http.remove_css_class("studio-pill-selected");
            ep.set_placeholder_text(Some(t(
                "Komut ve argümanlar (örn: npx -y @modelcontextprotocol/server-filesystem /path)",
                "Command and args (e.g. npx -y @modelcontextprotocol/server-filesystem /path)",
            )));
            tok.set_visible(false);
        });
    }

    let refresh_slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));

    let refresh: Rc<dyn Fn()> = {
        let cur_grid_c = curated_grid.clone();
        let cust_box_c = custom_list_box.clone();
        let status_c = status_lbl.clone();
        let cloud_c = fluid_cloud.clone();
        let on_st_c = on_state_changed.clone();
        let self_slot = refresh_slot.clone();
        Rc::new(move || {
            while let Some(ch) = cur_grid_c.first_child() {
                cur_grid_c.remove(&ch);
            }
            while let Some(ch) = cust_box_c.first_child() {
                cust_box_c.remove(&ch);
            }

            let vault = crate::mcp_vault::McpVault::open_default();
            let servers = crate::mcp_client::load_effective_mcp_servers();

            let mut curated_idx = 0i32;
            let mut custom_count = 0usize;

            for srv in servers {
                let connected = match srv.transport {
                    crate::mcp_client::McpTransport::Stdio { .. } => true,
                    crate::mcp_client::McpTransport::StreamableHttp { .. } => vault.has_token(&srv.id),
                };

                let card = GtkBox::new(Orientation::Vertical, 10);
                card.add_css_class("studio-card");
                if connected {
                    card.add_css_class("studio-card-active");
                }
                card.set_hexpand(true);

                // Top header row: Name + Status Badge
                let top = GtkBox::new(Orientation::Horizontal, 8);
                let title_l = Label::new(Some(&srv.display_name));
                title_l.add_css_class("studio-card-title");
                title_l.set_halign(gtk4::Align::Start);
                title_l.set_hexpand(true);
                let st_badge = Label::new(Some(if connected {
                    t("BAĞLI", "CONNECTED")
                } else {
                    t("BAĞLI DEĞİL", "NOT CONNECTED")
                }));
                st_badge.add_css_class("studio-kbd-hint");
                top.append(&title_l);
                if matches!(srv.id.as_str(), "gmail" | "gcal_caldav" | "linkedin") {
                    let ro_badge = Label::new(Some(t("Salt-Okunur", "Read-Only")));
                    ro_badge.add_css_class("studio-kbd-hint");
                    top.append(&ro_badge);
                }
                top.append(&st_badge);
                card.append(&top);

                // Endpoint line
                let ep_lbl = Label::new(Some(&srv.endpoint_summary()));
                ep_lbl.add_css_class("studio-kbd-hint");
                ep_lbl.set_halign(gtk4::Align::Start);
                ep_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                card.append(&ep_lbl);

                if !srv.description.trim().is_empty() {
                    let desc_l = Label::new(Some(&srv.description));
                    desc_l.add_css_class("studio-view-sub");
                    desc_l.set_halign(gtk4::Align::Start);
                    desc_l.set_wrap(true);
                    desc_l.set_xalign(0.0);
                    desc_l.set_vexpand(true);
                    card.append(&desc_l);
                }

                // Inline masked token reveal row (hidden by default)
                let tok_row = GtkBox::new(Orientation::Horizontal, 6);
                tok_row.set_visible(false);
                let tok_in = PasswordEntry::builder()
                    .placeholder_text(t("API / PAT Token yapıştırın...", "Paste API / PAT Token..."))
                    .show_peek_icon(true)
                    .hexpand(true)
                    .build();
                let tok_save = Button::with_label(t("Kaydet", "Save"));
                tok_save.add_css_class("studio-accent-btn");
                tok_row.append(&tok_in);
                tok_row.append(&tok_save);
                {
                    let srv_save = srv.clone();
                    let in_c = tok_in.clone();
                    let st_c = status_c.clone();
                    let cl_c = cloud_c.clone();
                    let os_c = on_st_c.clone();
                    let sl_c = self_slot.clone();
                    tok_save.connect_clicked(move |_| {
                        let raw = in_c.text().trim().to_string();
                        if raw.is_empty() {
                            st_c.set_text(t("Token boş olamaz", "Token cannot be empty"));
                            return;
                        }
                        let v = crate::mcp_vault::McpVault::open_default();
                        match v.save_token(
                            &srv_save.id,
                            &crate::mcp_vault::McpTokenRecord::bearer(raw),
                        ) {
                            Ok(()) => {
                                let _ = crate::mcp_client::upsert_mcp_server(srv_save.clone());
                                in_c.set_text("");
                                st_c.set_text(&format!(
                                    "{}: {}",
                                    srv_save.display_name,
                                    t("Token şifreli kasaya kaydedildi", "Token saved to vault")
                                ));
                                cl_c.pulse(
                                    t("MCP kimliği kasaya kaydedildi", "MCP token stored in vault"),
                                    FluidCloudTone::Success,
                                    false,
                                );
                                os_c();
                                if let Some(ref f) = *sl_c.borrow() {
                                    f();
                                }
                            }
                            Err(e) => {
                                st_c.set_text(&format!("{}: {}", t("Kasa hatası", "Vault error"), e));
                            }
                        }
                    });
                }

                // Action buttons row (2 clean rows to avoid horizontal crowding)
                let btn_row1 = GtkBox::new(Orientation::Horizontal, 6);
                if srv.supports_oauth {
                    let oauth_btn = Button::with_label(t("OAuth 2.1 ile Bağla", "Connect OAuth 2.1"));
                    oauth_btn.add_css_class("studio-accent-btn");
                    oauth_btn.set_hexpand(true);
                    let srv_o = srv.clone();
                    let st_c = status_c.clone();
                    let cl_c = cloud_c.clone();
                    let os_c = on_st_c.clone();
                    let sl_c = self_slot.clone();
                    let oauth_btn_c = oauth_btn.clone();
                    oauth_btn.connect_clicked(move |_| {
                        let crate::mcp_client::McpTransport::StreamableHttp { ref url } =
                            srv_o.transport
                        else {
                            return;
                        };
                        if srv_o.is_remote_cloud()
                            && !SolarConfig::load().omnibar.allows_cloud_ai()
                        {
                            st_c.set_text(t(
                                "Uzak MCP için bulut gizlilik onayı gerekli (Gizlilik ayarları)",
                                "Cloud privacy consent required for remote MCP (Privacy settings)",
                            ));
                            return;
                        }
                        let url_owned = url.clone();
                        let srv_bg = srv_o.clone();
                        oauth_btn_c.set_sensitive(false);
                        st_c.set_text(&format!(
                            "{}: {}",
                            srv_o.display_name,
                            t("OAuth 2.1 tarayıcı onayı bekleniyor...", "Waiting for OAuth 2.1 browser consent...")
                        ));
                        cl_c.pulse(
                            t("OAuth 2.1 yetkilendirmesi başlatıldı", "Starting OAuth 2.1 authorization"),
                            FluidCloudTone::Info,
                            false,
                        );
                        let (tx, rx) = async_channel::bounded::<Result<usize, String>>(1);
                        std::thread::spawn(move || {
                            let res = (|| -> Result<usize, String> {
                                let meta = crate::mcp_oauth::discover_oauth_metadata(
                                    &url_owned, None, false,
                                )?;
                                let _rec = crate::mcp_oauth::run_loopback_oauth_flow(
                                    &srv_bg.id,
                                    &meta,
                                    srv_bg.oauth_client_id.as_deref(),
                                    &srv_bg.oauth_scopes,
                                    180,
                                )?;
                                let _ = crate::mcp_client::upsert_mcp_server(srv_bg.clone());
                                let tools = crate::mcp_client::mcp_list_tools(&srv_bg)
                                    .unwrap_or_default();
                                Ok(tools.len())
                            })();
                            let _ = tx.send_blocking(res);
                        });
                        let btn_done = oauth_btn_c.clone();
                        let st_done = st_c.clone();
                        let cl_done = cl_c.clone();
                        let os_done = os_c.clone();
                        let sl_done = sl_c.clone();
                        let name_done = srv_o.display_name.clone();
                        glib::spawn_future_local(async move {
                            if let Ok(outcome) = rx.recv().await {
                                match outcome {
                                    Ok(cnt) => {
                                        st_done.set_text(&format!(
                                            "{}: {} ({} {})",
                                            name_done,
                                            t("OAuth 2.1 bağlı", "OAuth 2.1 connected"),
                                            cnt,
                                            t("araç", "tools")
                                        ));
                                        cl_done.pulse(
                                            t("OAuth 2.1 bağlantısı tamamlandı", "OAuth 2.1 connected"),
                                            FluidCloudTone::Success,
                                            false,
                                        );
                                        os_done();
                                        if let Some(ref f) = *sl_done.borrow() {
                                            f();
                                        }
                                    }
                                    Err(err) => {
                                        st_done.set_text(&format!(
                                            "{}: {}",
                                            name_done,
                                            err.chars().take(120).collect::<String>()
                                        ));
                                        cl_done.pulse(
                                            t("OAuth 2.1 tamamlanamadı", "OAuth 2.1 failed"),
                                            FluidCloudTone::Warning,
                                            false,
                                        );
                                    }
                                }
                            }
                            btn_done.set_sensitive(true);
                        });
                    });
                    btn_row1.append(&oauth_btn);
                }

                if srv.supports_token
                    || matches!(
                        srv.transport,
                        crate::mcp_client::McpTransport::StreamableHttp { .. }
                    )
                {
                    let tok_toggle = Button::with_label(t("Token Gir", "Set Token"));
                    tok_toggle.add_css_class("studio-secondary-btn");
                    let tr_c = tok_row.clone();
                    tok_toggle.connect_clicked(move |_| {
                        tr_c.set_visible(!tr_c.is_visible());
                    });
                    btn_row1.append(&tok_toggle);
                }
                if btn_row1.first_child().is_some() {
                    card.append(&btn_row1);
                }
                card.append(&tok_row);

                // Row 2: Test & Discover Tools + Disconnect / Remove
                let btn_row2 = GtkBox::new(Orientation::Horizontal, 6);
                let test_btn = Button::with_label(t("Test Et & Araçları Listele", "Test & List Tools"));
                test_btn.add_css_class("studio-secondary-btn");
                test_btn.set_hexpand(true);
                {
                    let srv_t = srv.clone();
                    let st_c = status_c.clone();
                    let cl_c = cloud_c.clone();
                    let sl_c = self_slot.clone();
                    let tb_c = test_btn.clone();
                    test_btn.connect_clicked(move |_| {
                        tb_c.set_sensitive(false);
                        st_c.set_text(&format!(
                            "{}: {}",
                            srv_t.display_name,
                            t("MCP araçları sorgulanıyor...", "Discovering MCP tools...")
                        ));
                        let srv_bg = srv_t.clone();
                        let (tx, rx) = async_channel::bounded::<Result<usize, String>>(1);
                        std::thread::spawn(move || {
                            let res = crate::mcp_client::mcp_list_tools(&srv_bg).map(|v| v.len());
                            let _ = tx.send_blocking(res);
                        });
                        let tb_done = tb_c.clone();
                        let st_done = st_c.clone();
                        let cl_done = cl_c.clone();
                        let sl_done = sl_c.clone();
                        let disp = srv_t.display_name.clone();
                        glib::spawn_future_local(async move {
                            if let Ok(outcome) = rx.recv().await {
                                match outcome {
                                    Ok(cnt) => {
                                        st_done.set_text(&format!(
                                            "{}: {} {}",
                                            disp,
                                            cnt,
                                            t("MCP aracı bulundu", "MCP tools discovered")
                                        ));
                                        cl_done.pulse(
                                            t("MCP araç listesi güncellendi", "MCP tools refreshed"),
                                            FluidCloudTone::Success,
                                            false,
                                        );
                                        if let Some(ref f) = *sl_done.borrow() {
                                            f();
                                        }
                                    }
                                    Err(err) => {
                                        st_done.set_text(&format!(
                                            "{}: {}",
                                            disp,
                                            err.chars().take(120).collect::<String>()
                                        ));
                                        cl_done.pulse(
                                            t("MCP bağlantısı başarısız", "MCP test failed"),
                                            FluidCloudTone::Warning,
                                            false,
                                        );
                                    }
                                }
                            }
                            tb_done.set_sensitive(true);
                        });
                    });
                }
                btn_row2.append(&test_btn);

                if connected || !srv.is_curated {
                    let rm_btn = Button::with_label(if srv.is_curated {
                        t("Bağlantıyı Kes", "Disconnect")
                    } else {
                        t("Kaldır", "Remove")
                    });
                    rm_btn.add_css_class("studio-secondary-btn");
                    let srv_rm = srv.clone();
                    let st_c = status_c.clone();
                    let os_c = on_st_c.clone();
                    let sl_c = self_slot.clone();
                    rm_btn.connect_clicked(move |_| {
                        if srv_rm.is_curated {
                            let _ = crate::mcp_vault::McpVault::open_default()
                                .delete_token(&srv_rm.id);
                            let _ =
                                crate::mcp_client::update_cached_tools_for_server(&srv_rm.id, &[]);
                        } else {
                            let _ = crate::mcp_client::remove_mcp_server(&srv_rm.id);
                        }
                        st_c.set_text(&format!(
                            "{}: {}",
                            srv_rm.display_name,
                            t("Bağlantı kaldırıldı", "Disconnected")
                        ));
                        os_c();
                        if let Some(ref f) = *sl_c.borrow() {
                            f();
                        }
                    });
                    btn_row2.append(&rm_btn);
                }
                card.append(&btn_row2);

                // Discovered Tools Expander (when cached)
                if !srv.cached_tools.is_empty() {
                    let exp = Expander::new(Some(&format!(
                        "{} ({})",
                        t("Keşfedilen Araçlar", "Discovered Tools"),
                        srv.cached_tools.len()
                    )));
                    let tbox = GtkBox::new(Orientation::Vertical, 4);
                    for ct in srv.cached_tools.iter().take(12) {
                        let rw = if ct.is_mutating {
                            t("YAZMA · ONAYLI", "WRITE · GATED")
                        } else {
                            t("SALT-OKUNUR", "READ-ONLY")
                        };
                        let tl = Label::new(Some(&format!("{} [{}]", ct.name, rw)));
                        tl.add_css_class("studio-kbd-hint");
                        tl.set_halign(gtk4::Align::Start);
                        tl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                        tbox.append(&tl);
                    }
                    exp.set_child(Some(&tbox));
                    card.append(&exp);
                }

                if srv.is_curated {
                    cur_grid_c.attach(&card, curated_idx % 3, curated_idx / 3, 1, 1);
                    curated_idx += 1;
                } else {
                    cust_box_c.append(&card);
                    custom_count += 1;
                }
            }

            if custom_count == 0 {
                let empty_l = Label::new(Some(t(
                    "Henüz özel MCP sunucusu eklenmedi. Aşağıdaki formdan herhangi bir HTTPS veya yerel stdio MCP sunucusunu ekleyebilirsiniz.",
                    "No custom MCP servers added yet. Add any Streamable HTTP (HTTPS) or local stdio MCP server below.",
                )));
                empty_l.add_css_class("studio-view-sub");
                empty_l.set_halign(gtk4::Align::Start);
                empty_l.set_wrap(true);
                empty_l.set_xalign(0.0);
                cust_box_c.append(&empty_l);
            }
        })
    };
    *refresh_slot.borrow_mut() = Some(refresh.clone());

    // Wire "+ Add Custom MCP Server" Save Button
    {
        let m_flag = is_stdio_mode.clone();
        let id_e = id_entry.clone();
        let name_e = name_entry.clone();
        let ep_e = endpoint_entry.clone();
        let tok_e = token_entry.clone();
        let st_c = status_lbl.clone();
        let cl_c = fluid_cloud.clone();
        let os_c = on_state_changed.clone();
        let sl_c = refresh_slot.clone();
        add_save_btn.connect_clicked(move |_| {
            let raw_id = id_e.text().trim().to_string();
            let raw_ep = ep_e.text().trim().to_string();
            let raw_name = name_e.text().trim().to_string();
            let clean_id = match crate::mcp_vault::sanitize_server_id(&raw_id) {
                Ok(id) => id,
                Err(e) => {
                    st_c.set_text(&e);
                    return;
                }
            };
            let display = if raw_name.is_empty() {
                clean_id.clone()
            } else {
                raw_name
            };
            let transport = if m_flag.get() {
                let mut parts = raw_ep.split_whitespace();
                let Some(cmd) = parts.next() else {
                    st_c.set_text(t("stdio komutu boş olamaz", "stdio command cannot be empty"));
                    return;
                };
                let args: Vec<String> = parts.map(|s| s.to_string()).collect();
                crate::mcp_client::McpTransport::Stdio {
                    command: cmd.to_string(),
                    args,
                    env_allowlist: std::collections::BTreeMap::new(),
                }
            } else {
                if let Err(e) = crate::mcp_oauth::validate_oauth_endpoint_url(&raw_ep, false) {
                    st_c.set_text(&e);
                    return;
                }
                crate::mcp_client::McpTransport::StreamableHttp { url: raw_ep }
            };

            let cfg = crate::mcp_client::McpServerConfig {
                id: clean_id.clone(),
                display_name: display.clone(),
                description: t("Kullanıcı tanımlı özel MCP sunucusu", "User-defined custom MCP server")
                    .to_string(),
                transport,
                enabled: true,
                supports_oauth: !m_flag.get(),
                supports_token: !m_flag.get(),
                oauth_client_id: None,
                oauth_scopes: Vec::new(),
                is_curated: false,
                cached_tools: Vec::new(),
            };
            match crate::mcp_client::upsert_mcp_server(cfg) {
                Ok(()) => {
                    let raw_tok = tok_e.text().trim().to_string();
                    if !raw_tok.is_empty() && !m_flag.get() {
                        if let Err(e) = crate::mcp_vault::McpVault::open_default().save_token(
                            &clean_id,
                            &crate::mcp_vault::McpTokenRecord::bearer(raw_tok),
                        ) {
                            st_c.set_text(&format!(
                                "{}: {}",
                                t("Token kasaya yazılamadı", "Token could not be saved to vault"),
                                e
                            ));
                            return;
                        }
                    }
                    id_e.set_text("");
                    name_e.set_text("");
                    ep_e.set_text("");
                    tok_e.set_text("");
                    st_c.set_text(&format!(
                        "{}: {}",
                        display,
                        t("Özel MCP sunucusu kaydedildi", "Custom MCP server saved")
                    ));
                    cl_c.pulse(
                        t("Özel MCP sunucusu eklendi", "Custom MCP server added"),
                        FluidCloudTone::Success,
                        false,
                    );
                    os_c();
                    if let Some(ref f) = *sl_c.borrow() {
                        f();
                    }
                }
                Err(e) => st_c.set_text(&e),
            }
        });
    }

    refresh();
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
            let full_cfg = SolarConfig::load();
            let theme_cfg = full_cfg.effective_appearance();
            let is_legacy_perf = full_cfg.performance.profile == PerformanceProfile::Legacy;

            let commit_appearance: Rc<dyn Fn(BlazeAppearanceConfig)> = {
                let css_commit = css_c.clone();
                let on_commit = on_th.clone();
                Rc::new(move |next: BlazeAppearanceConfig| {
                    let mut saved = SolarConfig::load();
                    saved.set_appearance(next);
                    let _ = saved.save();
                    let effective = saved.effective_appearance();
                    css_commit.apply(&effective);
                    crate::appearance_sync::sync_system_appearance(&saved);
                    on_commit();
                })
            };

            // Header + Reset button
            let hdr = GtkBox::new(Orientation::Horizontal, 12);
            let hcol = GtkBox::new(Orientation::Vertical, 4);
            hcol.set_hexpand(true);
            let t_lbl = Label::new(Some(t(
                "Tema Stüdyosu & Sistem Görünümü",
                "Theme Studio & System Appearance",
            )));
            t_lbl.add_css_class("studio-view-title");
            t_lbl.set_halign(gtk4::Align::Start);
            let s = Label::new(Some(t(
                "Koyu, açık ve gerçek Niri GPU buzlu cam temaları tüm BlazeOS uygulamalarına (SolarUI Ayarları, Akrep, Welcome, BERP) eşzamanlı uygulanır.",
                "Dark, light, and real Niri GPU frosted glass themes apply simultaneously across all BlazeOS apps (SolarUI Settings, Akrep, Welcome, BERP).",
            )));
            s.add_css_class("studio-view-sub");
            s.set_halign(gtk4::Align::Start);
            s.set_wrap(true);
            s.set_xalign(0.0);
            hcol.append(&t_lbl);
            hcol.append(&s);
            hdr.append(&hcol);

            let reset_btn = Button::with_label(t("Varsayılana Dön", "Reset to Default"));
            reset_btn.add_css_class("studio-secondary-btn");
            reset_btn.set_valign(gtk4::Align::End);
            {
                let commit_r = commit_appearance.clone();
                let rs_r = rs_in.clone();
                let cl_r = cl.clone();
                reset_btn.connect_clicked(move |_| {
                    commit_r(BlazeAppearanceConfig::default());
                    cl_r.pulse(
                        t(
                            "Varsayılan Obsidian tema yüklendi",
                            "Default Obsidian theme restored",
                        ),
                        FluidCloudTone::Info,
                        false,
                    );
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

            // 1. Unified Surface Presets Card (Grouped: Dark / Light / Frosted Glass)
            let pal_card = GtkBox::new(Orientation::Vertical, 10);
            pal_card.add_css_class("studio-card");
            let pal_t = Label::new(Some(t(
                "Sistem Yüzey Paletleri",
                "System Surface Palettes",
            )));
            pal_t.add_css_class("studio-card-title");
            pal_t.set_halign(gtk4::Align::Start);
            pal_card.append(&pal_t);

            for (cat, presets) in [
                (BlazeThemeCategory::Dark, BlazeThemePreset::DARK.as_slice()),
                (BlazeThemeCategory::Light, BlazeThemePreset::LIGHT.as_slice()),
                (
                    BlazeThemeCategory::FrostedGlass,
                    BlazeThemePreset::GLASS.as_slice(),
                ),
            ] {
                let cat_lbl = Label::new(Some(cat.label()));
                cat_lbl.add_css_class("studio-sidebar-heading");
                cat_lbl.set_halign(gtk4::Align::Start);
                cat_lbl.set_margin_top(4);
                pal_card.append(&cat_lbl);

                let pal_grid = Grid::new();
                pal_grid.set_row_spacing(8);
                pal_grid.set_column_spacing(8);
                pal_grid.set_column_homogeneous(true);
                for (idx, preset) in presets.iter().enumerate() {
                    let (sw_shell, sw_canvas, sw_surface) = preset.preview_swatches();
                    let active = theme_cfg.preset == *preset;
                    let btn = Button::new();
                    btn.add_css_class("studio-card-selectable");
                    if active {
                        btn.add_css_class("studio-card-active");
                    }
                    let bcol = GtkBox::new(Orientation::Vertical, 4);
                    let top = GtkBox::new(Orientation::Horizontal, 6);
                    let nl = Label::new(Some(preset.display_name()));
                    nl.add_css_class("blazeai-msg-speaker");
                    nl.set_hexpand(true);
                    nl.set_halign(gtk4::Align::Start);
                    top.append(&nl);
                    top.append(&color_swatch_chip(sw_shell, 13, false));
                    top.append(&color_swatch_chip(sw_canvas, 13, false));
                    top.append(&color_swatch_chip(sw_surface, 13, false));
                    let dl = Label::new(Some(preset.description()));
                    dl.add_css_class("companion-opt-lbl");
                    dl.set_halign(gtk4::Align::Start);
                    dl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                    bcol.append(&top);
                    bcol.append(&dl);
                    btn.set_child(Some(&bcol));

                    let chosen = *preset;
                    let commit_p = commit_appearance.clone();
                    let rs_p = rs_in.clone();
                    btn.connect_clicked(move |_| {
                        let mut next = SolarConfig::load().effective_appearance();
                        next.preset = chosen;
                        commit_p(next);
                        if let Some(ref f) = *rs_p.borrow() {
                            f();
                        }
                    });
                    pal_grid.attach(&btn, (idx % 2) as i32, (idx / 2) as i32, 1, 1);
                }
                pal_card.append(&pal_grid);
            }
            left_col.append(&pal_card);

            // 1b. Niri GPU Frosted Glass Blur Controls Card
            let glass_card = GtkBox::new(Orientation::Vertical, 10);
            glass_card.add_css_class("studio-card");

            let glass_hdr = GtkBox::new(Orientation::Horizontal, 8);
            let glass_t = Label::new(Some(t(
                "Buzlu Cam & Niri GPU Bulanıklığı",
                "Frosted Glass & Niri GPU Blur",
            )));
            glass_t.add_css_class("studio-card-title");
            glass_t.set_hexpand(true);
            glass_t.set_halign(gtk4::Align::Start);
            let blur_sw = Switch::new();
            blur_sw.set_active(theme_cfg.glass_blur_enabled && !is_legacy_perf);
            blur_sw.set_sensitive(!is_legacy_perf);
            blur_sw.set_valign(gtk4::Align::Center);
            {
                let commit_gl = commit_appearance.clone();
                let rs_gl = rs_in.clone();
                blur_sw.connect_active_notify(move |sw| {
                    let mut next = SolarConfig::load().effective_appearance();
                    if next.glass_blur_enabled != sw.is_active() {
                        next.glass_blur_enabled = sw.is_active();
                        commit_gl(next);
                        if let Some(ref f) = *rs_gl.borrow() {
                            f();
                        }
                    }
                });
            }
            glass_hdr.append(&glass_t);
            glass_hdr.append(&blur_sw);
            glass_card.append(&glass_hdr);

            let glass_sub = Label::new(Some(if is_legacy_perf {
                t(
                    "Performans profili Hafif (Legacy) seçili olduğu için Niri GPU bulanıklığı otomatik kapalıdır.",
                    "Niri GPU blur is automatically disabled while the Lightweight (Legacy) performance profile is active.",
                )
            } else if theme_cfg.preset.is_glass() {
                t(
                    "Niri Kawase GPU bulanıklığı aktif; pencere arkası gerçek zamanlı buzlu cam olarak işlenir.",
                    "Niri Kawase GPU blur is active; window backdrops render with real-time frosted glass.",
                )
            } else {
                t(
                    "Gerçek arka plan bulanıklığını etkinleştirmek için yukarıdan Koyu veya Açık Buzlu Cam temasını seçin.",
                    "Select Frosted Glass Dark or Light above to enable real-time backdrop blur.",
                )
            }));
            glass_sub.add_css_class("studio-view-sub");
            glass_sub.set_halign(gtk4::Align::Start);
            glass_sub.set_wrap(true);
            glass_sub.set_xalign(0.0);
            glass_card.append(&glass_sub);

            let passes_row = GtkBox::new(Orientation::Horizontal, 8);
            let passes_lbl = Label::new(Some(t("Bulanıklık Gücü", "Blur Passes")));
            passes_lbl.add_css_class("studio-sidebar-heading");
            passes_lbl.set_hexpand(true);
            passes_lbl.set_halign(gtk4::Align::Start);
            passes_row.append(&passes_lbl);
            for p_val in 1u8..=5u8 {
                let pb = Button::with_label(&format!("{}x", p_val));
                pb.add_css_class("studio-secondary-btn");
                if theme_cfg.clamped_blur_passes() == p_val {
                    pb.add_css_class("studio-pill-selected");
                }
                pb.set_sensitive(!is_legacy_perf);
                let commit_ps = commit_appearance.clone();
                let rs_ps = rs_in.clone();
                pb.connect_clicked(move |_| {
                    let mut next = SolarConfig::load().effective_appearance();
                    next.glass_blur_passes = p_val;
                    commit_ps(next);
                    if let Some(ref f) = *rs_ps.borrow() {
                        f();
                    }
                });
                passes_row.append(&pb);
            }
            glass_card.append(&passes_row);

            let op_hdr = GtkBox::new(Orientation::Horizontal, 8);
            let op_l = Label::new(Some(t("Cam Yüzey Opaklığı", "Glass Surface Opacity")));
            op_l.add_css_class("studio-sidebar-heading");
            op_l.set_hexpand(true);
            op_l.set_halign(gtk4::Align::Start);
            let op_val_l = Label::new(Some(&if ui_lang().is_tr() {
                format!("%{}", theme_cfg.clamped_opacity_pct())
            } else {
                format!("{}%", theme_cfg.clamped_opacity_pct())
            }));
            op_val_l.add_css_class("studio-model-readout");
            op_hdr.append(&op_l);
            op_hdr.append(&op_val_l);
            glass_card.append(&op_hdr);

            let op_scale = Scale::with_range(Orientation::Horizontal, 62.0, 92.0, 2.0);
            op_scale.set_value(theme_cfg.clamped_opacity_pct() as f64);
            op_scale.set_draw_value(false);
            {
                let commit_op = commit_appearance.clone();
                let vl = op_val_l.clone();
                op_scale.connect_value_changed(move |sc| {
                    let v = sc.value().round().clamp(62.0, 92.0) as u8;
                    vl.set_text(&if ui_lang().is_tr() {
                        format!("%{}", v)
                    } else {
                        format!("{}%", v)
                    });
                    let mut next = SolarConfig::load().effective_appearance();
                    if next.glass_opacity_pct != v {
                        next.glass_opacity_pct = v;
                        commit_op(next);
                    }
                });
            }
            glass_card.append(&op_scale);
            left_col.append(&glass_card);

            // 2. Accent & Geometry Card
            let acc_card = GtkBox::new(Orientation::Vertical, 12);
            acc_card.add_css_class("studio-card");

            let acc_hdr = GtkBox::new(Orientation::Horizontal, 8);
            let acc_t = Label::new(Some(t("Vurgu Rengi", "Accent Color")));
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
            for (idx, sw) in BLAZE_ACCENT_SWATCHES.iter().enumerate() {
                let is_sel = normalize_hex_color(&theme_cfg.accent_hex) == sw.hex;
                let btn = Button::new();
                btn.add_css_class("studio-secondary-btn");
                if is_sel {
                    btn.add_css_class("studio-pill-selected");
                }
                let r = GtkBox::new(Orientation::Horizontal, 6);
                r.append(&color_swatch_chip(sw.hex, 12, true));
                r.append(&Label::new(Some(sw.display_name())));
                btn.set_child(Some(&r));
                let hex_s = sw.hex.to_string();
                let commit_a = commit_appearance.clone();
                let rs_a = rs_in.clone();
                btn.connect_clicked(move |_| {
                    let mut next = SolarConfig::load().effective_appearance();
                    next.accent_hex = hex_s.clone();
                    commit_a(next);
                    if let Some(ref f) = *rs_a.borrow() {
                        f();
                    }
                });
                acc_grid.attach(&btn, (idx % 3) as i32, (idx / 3) as i32, 1, 1);
            }
            acc_card.append(&acc_grid);

            let custom_hex_row = GtkBox::new(Orientation::Horizontal, 8);
            let hex_entry = Entry::new();
            hex_entry.set_placeholder_text(Some(t("Özel hex (#38bdf8)", "Custom hex (#38bdf8)")));
            hex_entry.set_text(&normalize_hex_color(&theme_cfg.accent_hex));
            hex_entry.set_hexpand(true);
            let hex_apply = Button::with_label(t("Uygula", "Apply"));
            hex_apply.add_css_class("studio-secondary-btn");
            {
                let he = hex_entry.clone();
                let commit_h = commit_appearance.clone();
                let rs_h = rs_in.clone();
                hex_apply.connect_clicked(move |_| {
                    let norm = normalize_hex_color(&he.text());
                    let mut next = SolarConfig::load().effective_appearance();
                    next.accent_hex = norm;
                    commit_h(next);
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
            let rad_l = Label::new(Some(t("Köşe Yuvarlaklığı", "Corner Radius")));
            rad_l.add_css_class("studio-sidebar-heading");
            rad_l.set_halign(gtk4::Align::Start);
            let rad_btns = GtkBox::new(Orientation::Horizontal, 6);
            for rs in StudioRadiusScale::ALL {
                let b = Button::with_label(studio_radius_label(rs));
                b.add_css_class("studio-secondary-btn");
                if theme_cfg.radius_scale == rs {
                    b.add_css_class("studio-pill-selected");
                }
                let commit_r = commit_appearance.clone();
                let rs_r = rs_in.clone();
                b.connect_clicked(move |_| {
                    let mut next = SolarConfig::load().effective_appearance();
                    next.radius_scale = rs;
                    commit_r(next);
                    if let Some(ref f) = *rs_r.borrow() {
                        f();
                    }
                });
                rad_btns.append(&b);
            }
            rad_col.append(&rad_l);
            rad_col.append(&rad_btns);

            let den_col = GtkBox::new(Orientation::Vertical, 6);
            let den_l = Label::new(Some(t("Yoğunluk", "Density")));
            den_l.add_css_class("studio-sidebar-heading");
            den_l.set_halign(gtk4::Align::Start);
            let den_btns = GtkBox::new(Orientation::Horizontal, 6);
            for dm in StudioDensityMode::ALL {
                let b = Button::with_label(studio_density_label(dm));
                b.add_css_class("studio-secondary-btn");
                if theme_cfg.density == dm {
                    b.add_css_class("studio-pill-selected");
                }
                let commit_d = commit_appearance.clone();
                let rs_d = rs_in.clone();
                b.connect_clicked(move |_| {
                    let mut next = SolarConfig::load().effective_appearance();
                    next.density = dm;
                    commit_d(next);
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
            let bc_l = Label::new(Some(t("Kenarlık Kontrastı", "Border Contrast")));
            bc_l.add_css_class("studio-sidebar-heading");
            bc_l.set_hexpand(true);
            bc_l.set_halign(gtk4::Align::Start);
            let bc_val_l = Label::new(Some(&if ui_lang().is_tr() {
                format!("%{}", theme_cfg.clamped_border_contrast())
            } else {
                format!("{}%", theme_cfg.clamped_border_contrast())
            }));
            bc_val_l.add_css_class("studio-model-readout");
            bc_hdr.append(&bc_l);
            bc_hdr.append(&bc_val_l);
            acc_card.append(&bc_hdr);

            let bc_scale = Scale::with_range(Orientation::Horizontal, 20.0, 100.0, 2.0);
            bc_scale.set_value(theme_cfg.clamped_border_contrast() as f64);
            bc_scale.set_draw_value(false);
            {
                let commit_b = commit_appearance.clone();
                let vl = bc_val_l.clone();
                bc_scale.connect_value_changed(move |sc| {
                    let v = sc.value().round().clamp(20.0, 100.0) as u8;
                    vl.set_text(&if ui_lang().is_tr() {
                        format!("%{}", v)
                    } else {
                        format!("{}%", v)
                    });
                    let mut next = SolarConfig::load().effective_appearance();
                    if next.border_contrast != v {
                        next.border_contrast = v;
                        commit_b(next);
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
            let c_title = Label::new(Some(t(
                "Rust / GTK4 Entegrasyon Kodu",
                "Rust / GTK4 Integration Code",
            )));
            c_title.add_css_class("studio-card-title");
            c_title.set_hexpand(true);
            c_title.set_halign(gtk4::Align::Start);
            let copy_btn = Button::with_label(t("Kopyala", "Copy"));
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
                        cl_cp.pulse(
                            t("Tema kodu panoya kopyalandı", "Theme code copied to clipboard"),
                            FluidCloudTone::Success,
                            false,
                        );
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
    if ui_lang().is_tr() {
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
    } else {
        format!(
            "Piper TTS: {} ({}/3 Turkish ONNX voices) · Whisper STT: {}",
            if vs.piper_ready { "Ready" } else { "Not installed" },
            vs.ready_onnx_voice_count(),
            if vs.stt_ready() {
                "Ready (offline)"
            } else {
                "Not installed (Gemini audio fallback)"
            }
        )
    }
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
    on_language_changed: Rc<dyn Fn()>,
) {
    let modal = Window::builder()
        .title(t("Blaze AI Motion · Ayarlar", "Blaze AI Motion · Settings"))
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

    let rail_hdr = Label::new(Some(t("Ayarlar", "Settings")));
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

    let tab_title_lbl = Label::new(Some(t("Genel", "General")));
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

    // --- TAB 1: GENEL / GENERAL ---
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
    let g_sub = Label::new(Some(t(
        "Arayüz düzeni, dil, yürütme izinleri ve asistan davranışlarını yapılandırın.",
        "Configure interface layout, language, execution permissions, and assistant behavior.",
    )));
    g_sub.add_css_class("studio-view-sub");
    g_sub.set_halign(gtk4::Align::Start);
    gen_box.append(&g_sub);

    // Language selector card (Otomatik / Auto, Türkçe, English)
    let lang_card = GtkBox::new(Orientation::Vertical, 10);
    lang_card.add_css_class("studio-card");
    let lang_row = GtkBox::new(Orientation::Horizontal, 12);
    let lang_col = GtkBox::new(Orientation::Vertical, 2);
    lang_col.set_hexpand(true);
    let lang_t = Label::new(Some("Dil / Language"));
    lang_t.add_css_class("blazeai-msg-speaker");
    lang_t.set_halign(gtk4::Align::Start);
    let lang_d = Label::new(Some(t(
        "Blaze AI Motion ve Solar Omnibar arayüz dilini değiştirir.",
        "Changes the interface language for Blaze AI Motion and Solar Omnibar.",
    )));
    lang_d.add_css_class("companion-opt-lbl");
    lang_d.set_halign(gtk4::Align::Start);
    lang_d.set_wrap(true);
    lang_d.set_xalign(0.0);
    lang_col.append(&lang_t);
    lang_col.append(&lang_d);
    lang_row.append(&lang_col);

    let lang_btns_box = GtkBox::new(Orientation::Horizontal, 6);
    lang_btns_box.set_valign(gtk4::Align::Center);
    let cur_lang_pref = cfg0.ui_language;
    let lang_btn_refs: Rc<RefCell<Vec<(UiLanguagePref, Button)>>> =
        Rc::new(RefCell::new(Vec::new()));
    for (pref, label_str) in [
        (UiLanguagePref::Auto, "Otomatik / Auto"),
        (UiLanguagePref::Tr, "Türkçe"),
        (UiLanguagePref::En, "English"),
    ] {
        let lb = Button::with_label(label_str);
        lb.add_css_class("studio-secondary-btn");
        if cur_lang_pref == pref {
            lb.add_css_class("studio-pill-selected");
        }
        lang_btns_box.append(&lb);
        lang_btn_refs.borrow_mut().push((pref, lb));
    }
    for (pref, lb) in lang_btn_refs.borrow().iter().cloned() {
        let all_lb = lang_btn_refs.clone();
        let mw_lang = modal.downgrade();
        let cl_lang = fluid_cloud.clone();
        let on_lang = on_language_changed.clone();
        lb.connect_clicked(move |_| {
            match save_ui_language_pref(pref) {
                Ok(_) => {
                    for (p_i, b_i) in all_lb.borrow().iter() {
                        if *p_i == pref {
                            b_i.add_css_class("studio-pill-selected");
                        } else {
                            b_i.remove_css_class("studio-pill-selected");
                        }
                    }
                    if let Some(w) = mw_lang.upgrade() {
                        w.close();
                    }
                    on_lang();
                }
                Err(e) => {
                    cl_lang.pulse(
                        &format!(
                            "{}: {}",
                            t("Dil kaydedilemedi", "Failed to save language"),
                            e
                        ),
                        FluidCloudTone::Warning,
                        false,
                    );
                }
            }
        });
    }
    lang_row.append(&lang_btns_box);
    lang_card.append(&lang_row);
    gen_box.append(&lang_card);

    // 2-card Interface Layout selector
    let lay_lbl = Label::new(Some(t("Arayüz Düzeni", "Interface Layout")));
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
    let kt = Label::new(Some(t("Bilgi Çalışması", "Knowledge Work")));
    kt.add_css_class("blazeai-msg-speaker");
    kt.set_halign(gtk4::Align::Start);
    let kd = Label::new(Some(t(
        "Araştırma, yazım ve günlük görevler için sade görünüm.",
        "Clean layout for research, writing, and everyday tasks.",
    )));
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
    let et = Label::new(Some(t("Yazılım Mühendisliği", "Software Engineering")));
    et.add_css_class("blazeai-msg-speaker");
    et.set_halign(gtk4::Align::Start);
    let ed = Label::new(Some(t(
        "Kodlama, yerel modeller ve geliştirici araçları için tam arayüz.",
        "Full interface for coding, local models, and developer tools.",
    )));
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
    let pl1 = Label::new(Some(t(
        "Bu bilgisayar (Yerel İzinler)",
        "This computer (Local Permissions)",
    )));
    pl1.add_css_class("blazeai-msg-speaker");
    pl1.set_halign(gtk4::Align::Start);
    let pl2 = Label::new(Some(t(
        "Yerel dosya, komut ve Chrome CDP erişim düzeyini belirler.",
        "Controls local file, shell command, and Chrome CDP access level.",
    )));
    pl2.add_css_class("companion-opt-lbl");
    pl2.set_halign(gtk4::Align::Start);
    p_col.append(&pl1);
    p_col.append(&pl2);
    let perm_titles: Vec<&str> = AgentPermissionMode::ALL
        .iter()
        .map(|m| permission_mode_title(*m))
        .collect();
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
    let sl1 = Label::new(Some(t("Giriş kutusu gönderimi", "Composer send shortcut")));
    sl1.add_css_class("blazeai-msg-speaker");
    sl1.set_halign(gtk4::Align::Start);
    let sl2 = Label::new(Some(t(
        "Mesajı hangi tuş bileşiminin göndereceğini seçin.",
        "Choose which key combination sends your message.",
    )));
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

    perm_card.append(&Separator::new(Orientation::Horizontal));

    let img_backend_row = GtkBox::new(Orientation::Horizontal, 12);
    let ib_col = GtkBox::new(Orientation::Vertical, 2);
    ib_col.set_hexpand(true);
    let ib1 = Label::new(Some(t(
        "Görsel üretim motoru (/gorsel · Sanat Yönetmeni)",
        "Image generation backend (/imagine · Art Director)",
    )));
    ib1.add_css_class("blazeai-msg-speaker");
    ib1.set_halign(gtk4::Align::Start);
    let ib2 = Label::new(Some(t(
        "Yerel Forge/sd.cpp (127.0.0.1), bulut API veya anahtarsız ücretsiz FLUX motorunu seçer.",
        "Selects local Forge/sd.cpp (127.0.0.1), cloud API, or keyless free FLUX synthesis.",
    )));
    ib2.add_css_class("companion-opt-lbl");
    ib2.set_halign(gtk4::Align::Start);
    ib2.set_wrap(true);
    ib2.set_xalign(0.0);
    ib_col.append(&ib1);
    ib_col.append(&ib2);
    let ib_titles: Vec<&str> = ImageBackendPref::ALL.iter().map(|b| b.label()).collect();
    let ib_dd = DropDown::new(Some(StringList::new(&ib_titles)), None::<gtk4::Expression>);
    let cur_ib = ImageBackendPref::ALL
        .iter()
        .position(|b| *b == cfg0.omnibar.ai_image_backend)
        .unwrap_or(0) as u32;
    ib_dd.set_selected(cur_ib);
    {
        let oc = on_state_changed.clone();
        ib_dd.connect_selected_notify(move |dd| {
            let idx = dd.selected() as usize;
            if let Some(&pref) = ImageBackendPref::ALL.get(idx) {
                let _ = SolarConfig::update(|c| c.omnibar.ai_image_backend = pref);
                oc();
            }
        });
    }
    img_backend_row.append(&ib_col);
    img_backend_row.append(&ib_dd);
    perm_card.append(&img_backend_row);

    gen_box.append(&perm_card);

    // Behavior switches card
    let beh_card = GtkBox::new(Orientation::Vertical, 10);
    beh_card.add_css_class("studio-card");
    let add_switch_row = |parent: &GtkBox, title: &str, desc: &str, initial: bool, on_toggle: Box<dyn Fn(bool)>| {
        let r = GtkBox::new(Orientation::Horizontal, 12);
        let c = GtkBox::new(Orientation::Vertical, 2);
        c.set_hexpand(true);
        let lbl_t = Label::new(Some(title));
        lbl_t.add_css_class("blazeai-msg-speaker");
        lbl_t.set_halign(gtk4::Align::Start);
        let d = Label::new(Some(desc));
        d.add_css_class("companion-opt-lbl");
        d.set_halign(gtk4::Align::Start);
        d.set_wrap(true);
        d.set_xalign(0.0);
        c.append(&lbl_t);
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
            t("Oturum geçmişini koru", "Persist session history"),
            t(
                "Kapatıp açıldığında sohbetleri yerel 0600 disk arşivinde saklar.",
                "Saves chats in a local 0600 disk archive across restarts.",
            ),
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
            t(
                "Uzun vadeli hafıza ve sohbetler arası erişim",
                "Long-term memory & cross-chat recall",
            ),
            t(
                "Tanımlı yerel hafıza kurallarını ve önceki sohbet bağlamını aktarır.",
                "Carries over saved memory rules and context from previous chats.",
            ),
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
            t(
                "Otomatik web & GitHub araştırması",
                "Automatic web & GitHub research",
            ),
            t(
                "Verilen URL'leri, GitHub organizasyonlarını ve güncel aramaları otomatik okur.",
                "Automatically reads given URLs, GitHub repositories, and live search results.",
            ),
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
            t(
                "Yerel çalışma alanı, dosya ve komut araçları",
                "Local workspace, file & command tools",
            ),
            t(
                "Kod inceleme, plan kartları, komut onayı ve Chrome CDP ajanını etkinleştirir.",
                "Enables code review, plan cards, command approval, and the Chrome CDP agent.",
            ),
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
            t("Argo serbest (samimi halk dili)", "Casual slang mode"),
            t(
                "Açıldığında tüm 6 karakter yakın arkadaş samimiyetiyle doğal Türkçe argo kullanabilir (varsayılan: kapalı).",
                "When enabled, all 6 characters can speak in relaxed, friendly casual slang (default: off).",
            ),
            cfg0.omnibar.ai_slang_enabled,
            Box::new(move |v| {
                let _ = SolarConfig::update(|c| c.omnibar.ai_slang_enabled = v);
                oc();
            }),
        );
    }
    beh_card.append(&Separator::new(Orientation::Horizontal));
    {
        let oc = on_state_changed.clone();
        add_switch_row(
            &beh_card,
            t(
                "Anlam koruyucu istem zenginleştirme (1.5B–9B & Bulut)",
                "Semantic-preserving prompt enhancement (1.5B–9B & Cloud)",
            ),
            t(
                "Kullanıcının cümlesinin anlamını hiç bozmadan model ölçeğine göre yapısal kalite kilidi uygular.",
                "Applies model-scale structural quality rails while strictly locking the user's exact meaning.",
            ),
            cfg0.omnibar.ai_prompt_enhancer_enabled,
            Box::new(move |v| {
                let _ = SolarConfig::update(|c| c.omnibar.ai_prompt_enhancer_enabled = v);
                oc();
            }),
        );
    }
    gen_box.append(&beh_card);

    // Blaze Live Mode & Material You Edge Aurora card
    let live_lbl = Label::new(Some(t(
        "Live Modu & Kenar Animasyonu",
        "Live Mode & Edge Animation",
    )));
    live_lbl.add_css_class("studio-section-title");
    live_lbl.set_halign(gtk4::Align::Start);
    gen_box.append(&live_lbl);

    let live_card = GtkBox::new(Orientation::Vertical, 10);
    live_card.add_css_class("studio-card");
    {
        let oc = on_state_changed.clone();
        add_switch_row(
            &live_card,
            t(
                "Material You ekran kenarı ışığı animasyonu",
                "Material You screen-edge aurora animation",
            ),
            t(
                "Blaze AI Motion'a geçerken ve Live Modu açılırken duvar kağıdına uyumlu yumuşak çerçeve ışığı gösterir (varsayılan: açık).",
                "Plays a soft wallpaper-themed Material You perimeter aurora when entering Blaze AI Motion or Live Mode (default: on).",
            ),
            cfg0.omnibar.ai_edge_glow_animation,
            Box::new(move |v| {
                let _ = SolarConfig::update(|c| c.omnibar.ai_edge_glow_animation = v);
                oc();
            }),
        );
    }

    live_card.append(&Separator::new(Orientation::Horizontal));

    // Default Live Vision Mode selector (On-Demand / Continuous Silent / Continuous Proactive)
    let vm_row = GtkBox::new(Orientation::Horizontal, 12);
    let vm_col = GtkBox::new(Orientation::Vertical, 2);
    vm_col.set_hexpand(true);
    let vm_t = Label::new(Some(t("Live Modu varsayılan görüş", "Live Mode default vision")));
    vm_t.add_css_class("blazeai-msg-speaker");
    vm_t.set_halign(gtk4::Align::Start);
    let vm_d = Label::new(Some(t(
        "Super+Boşluk basılı tutarak açılır; Super+Alt+Boşluk ile her uygulamada kapanır (Esc oyunlar için serbesttir).",
        "Hold Super+Space to toggle Live Mode; Super+Alt+Space stops immediately in any app (Esc stays free for games).",
    )));
    vm_d.add_css_class("companion-opt-lbl");
    vm_d.set_halign(gtk4::Align::Start);
    vm_d.set_wrap(true);
    vm_d.set_xalign(0.0);
    vm_col.append(&vm_t);
    vm_col.append(&vm_d);
    vm_row.append(&vm_col);

    let vm_btns_box = GtkBox::new(Orientation::Horizontal, 6);
    vm_btns_box.set_valign(gtk4::Align::Center);
    let vm_refs: Rc<RefCell<Vec<(LiveVisionMode, Button)>>> = Rc::new(RefCell::new(Vec::new()));
    for mode in LiveVisionMode::ALL {
        let lbl = if ui_lang().is_tr() {
            mode.label_tr()
        } else {
            mode.label_en()
        };
        let b = Button::with_label(lbl);
        b.add_css_class("studio-secondary-btn");
        b.set_tooltip_text(Some(if ui_lang().is_tr() {
            mode.description_tr()
        } else {
            mode.description_en()
        }));
        if cfg0.omnibar.live_vision_mode == mode {
            b.add_css_class("studio-pill-selected");
        }
        vm_btns_box.append(&b);
        vm_refs.borrow_mut().push((mode, b));
    }
    for (mode, b) in vm_refs.borrow().iter().cloned() {
        let all_vm = vm_refs.clone();
        let oc = on_state_changed.clone();
        b.connect_clicked(move |_| {
            let _ = SolarConfig::update(|c| c.omnibar.live_vision_mode = mode);
            for (m_i, b_i) in all_vm.borrow().iter() {
                if *m_i == mode {
                    b_i.add_css_class("studio-pill-selected");
                } else {
                    b_i.remove_css_class("studio-pill-selected");
                }
            }
            oc();
        });
    }
    vm_row.append(&vm_btns_box);
    live_card.append(&vm_row);

    live_card.append(&Separator::new(Orientation::Horizontal));

    {
        let oc = on_state_changed.clone();
        add_switch_row(
            &live_card,
            t(
                "Live Modu sesli yanıt (yazılı sohbette de konuş)",
                "Live Mode voice replies (speak typed chats too)",
            ),
            t(
                "Açık olduğunda mikrofon kullanmasan bile yazılı sohbet yanıtlarını seçtiğin Türkçe sesle otomatik seslendirir. Balon içindeki Ses Açık düğmesinden de açıp kapatabilirsin.",
                "When enabled, typed Live chat replies are also spoken aloud using your selected voice even without using a microphone. Can also be toggled inside the bubble.",
            ),
            cfg0.omnibar.ai_voice_tts_auto,
            Box::new(move |v| {
                let _ = SolarConfig::update(|c| {
                    c.omnibar.ai_voice_tts_auto = v;
                    if v {
                        c.omnibar.ai_voice_enabled = true;
                    }
                });
                oc();
            }),
        );
    }

    live_card.append(&Separator::new(Orientation::Horizontal));

    {
        let oc = on_state_changed.clone();
        add_switch_row(
            &live_card,
            t(
                "Canlı masaüstü imleç & klavye kontrolü (VS Code, editörler)",
                "Live desktop AI cursor & keyboard control (VS Code, editors)",
            ),
            t(
                "Yapay zekanın bağımsız imleciyle editöre odaklanıp metin/kod yapıştırmasına izin verir. Oyunlarda, anti-cheat başlıklarda ve hassas pencerelerde her zaman kapalıdır.",
                "Allows the AI to move its independent cursor and paste/type into editors like VS Code. Strictly disabled in games, anti-cheat titles, and sensitive windows.",
            ),
            cfg0.omnibar.live_desktop_control_enabled,
            Box::new(move |v| {
                let _ = SolarConfig::update(|c| c.omnibar.live_desktop_control_enabled = v);
                oc();
            }),
        );
    }

    live_card.append(&Separator::new(Orientation::Horizontal));

    {
        let oc = on_state_changed.clone();
        add_switch_row(
            &live_card,
            t(
                "İzin listeli oyunlarda sanal Xbox 360 kontrolcü (BeamNG.drive)",
                "Virtual Xbox 360 controller for allowlisted games (BeamNG.drive)",
            ),
            t(
                "Yalnızca BeamNG.drive gibi izin listeli tek oyunculu sandbox oyunlarda açık onayla sanal kontrolcü kullanır. Anti-cheat korumalı oyunlar (NTE, CS2, Valorant vb.) her zaman salt-okunur kalır.",
                "Enables opt-in virtual controller driving strictly in allowlisted single-player sandbox games like BeamNG.drive. Anti-cheat titles (NTE, CS2, Valorant, etc.) always stay read-only.",
            ),
            cfg0.omnibar.live_game_driver_enabled,
            Box::new(move |v| {
                let _ = SolarConfig::update(|c| c.omnibar.live_game_driver_enabled = v);
                oc();
            }),
        );
    }

    live_card.append(&Separator::new(Orientation::Horizontal));

    // Sensitive app custom blocklist
    let sens_row = GtkBox::new(Orientation::Horizontal, 8);
    let sens_entry = Entry::new();
    sens_entry.set_hexpand(true);
    sens_entry.add_css_class("studio-input");
    sens_entry.set_placeholder_text(Some(t(
        "Ek hassas uygulama adları (virgülle ayırın, örn: banka, cüzdan)",
        "Extra sensitive app keywords (comma-separated, e.g. bank, wallet)",
    )));
    sens_entry.set_text(&cfg0.omnibar.live_sensitive_app_blocklist.join(", "));
    let sens_save = Button::with_label(t("Kaydet", "Save"));
    sens_save.add_css_class("studio-secondary-btn");
    {
        let se = sens_entry.clone();
        let cl = fluid_cloud.clone();
        let oc = on_state_changed.clone();
        sens_save.connect_clicked(move |_| {
            let list: Vec<String> = se
                .text()
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            let _ = SolarConfig::update(|c| c.omnibar.live_sensitive_app_blocklist = list);
            oc();
            cl.pulse(
                t(
                    "Live Modu hassas pencere listesi kaydedildi",
                    "Live Mode sensitive app list saved",
                ),
                FluidCloudTone::Success,
                false,
            );
        });
    }
    sens_row.append(&sens_entry);
    sens_row.append(&sens_save);
    live_card.append(&sens_row);

    // Replay onboarding + Preview Edge Aurora buttons
    let live_act_row = GtkBox::new(Orientation::Horizontal, 8);
    let replay_btn = Button::with_label(t(
        "Live Eğitimini Tekrar Göster",
        "Replay Live Tutorial",
    ));
    replay_btn.add_css_class("studio-secondary-btn");
    {
        let cl = fluid_cloud.clone();
        replay_btn.connect_clicked(move |_| {
            let _ = SolarConfig::update(|c| c.omnibar.live_onboarding_seen = false);
            cl.pulse(
                t(
                    "Live Modu sonraki açılışta 3 adımlı eğitimi gösterecek",
                    "Live Mode will show the 3-step guide on next launch",
                ),
                FluidCloudTone::Info,
                false,
            );
        });
    }

    let preview_aurora_btn = Button::with_label(t(
        "Kenar Işığını Önizle",
        "Preview Edge Aurora",
    ));
    preview_aurora_btn.add_css_class("studio-secondary-btn");
    preview_aurora_btn.connect_clicked(|_| {
        crate::live_companion::trigger_edge_aurora_pulse();
    });

    live_act_row.append(&replay_btn);
    live_act_row.append(&preview_aurora_btn);
    live_card.append(&live_act_row);
    gen_box.append(&live_card);

    gen_scroll.set_child(Some(&gen_box));
    stack.add_named(&gen_scroll, Some("general"));

    // --- TAB 2: SES & BEYIN / VOICE & BRAIN ---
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

    let v_sub = Label::new(Some(t(
        "Türkçe ses galerisini, Piper çevrimdışı TTS motorunu ve sesli etkileşim tercihlerini yönetin.",
        "Manage the voice gallery, offline Piper TTS engine, and voice interaction preferences.",
    )));
    v_sub.add_css_class("studio-view-sub");
    v_sub.set_halign(gtk4::Align::Start);
    voice_box.append(&v_sub);

    let v_sw_card = GtkBox::new(Orientation::Vertical, 10);
    v_sw_card.add_css_class("studio-card");
    {
        let oc = on_state_changed.clone();
        add_switch_row(
            &v_sw_card,
            t("Yanıtları otomatik Türkçe seslendir", "Auto-speak replies aloud"),
            t(
                "Asistan yanıtı geldiğinde aktif ses profiliyle otomatik okur.",
                "Automatically reads assistant replies aloud with the active voice profile.",
            ),
            cfg0.omnibar.ai_voice_tts_auto,
            Box::new(move |v| {
                let _ = SolarConfig::update(|c| {
                    c.omnibar.ai_voice_tts_auto = v;
                    if v {
                        c.omnibar.ai_voice_enabled = true;
                    }
                });
                oc();
            }),
        );
    }
    v_sw_card.append(&Separator::new(Orientation::Horizontal));
    add_switch_row(
        &v_sw_card,
        t(
            "Karaktere göre otomatik ses seç",
            "Auto-match voice to character",
        ),
        t(
            "Her karakter (Persephone, Köz, Stolas, Solar, Kıvılcım, Sis) kendi ses profilini kullanır.",
            "Each character (Persephone, Köz, Stolas, Solar, Kıvılcım, Sis) uses its own voice profile.",
        ),
        cfg0.omnibar.ai_voice_tts_voice.trim().is_empty(),
        Box::new(|v| {
            if v {
                let _ = SolarConfig::update(|c| c.omnibar.ai_voice_tts_voice.clear());
            }
        }),
    );
    voice_box.append(&v_sw_card);

    // --- WAKE-WORD & PERSONAL VOICE ENROLLMENT WIZARD (Default OFF) ---
    let wake_card = GtkBox::new(Orientation::Vertical, 10);
    wake_card.add_css_class("studio-card");
    let wake_hdr = Label::new(Some(t(
        "Sesli Uyandırma & Kişisel Ses Öğretimi (Varsayılan Kapalı)",
        "Voice Wake-Word & Personal Voice Training (Default Off)",
    )));
    wake_hdr.add_css_class("studio-card-title");
    wake_hdr.set_halign(gtk4::Align::Start);
    wake_card.append(&wake_hdr);

    let wake_sub = Label::new(Some(t(
        "\"Hey/Selam Persephone\", \"Hey/Selam Stolas\" veya \"Hey/Selam Köz\" dediğinde Live Modunu yalnızca kendi sesinle uyandır. Ham ses kaydı diske yazılmaz; yalnızca 24 boyutlu yerel ses imzası (0600) saklanır.",
        "Wake Live Mode on \"Hey/Selam Persephone\", \"Hey/Selam Stolas\", or \"Hey/Selam Koz\" verified strictly against your voiceprint. Raw audio is never saved to disk; only a 24-dim local voiceprint (0600) is kept.",
    )));
    wake_sub.add_css_class("studio-card-sub");
    wake_sub.set_halign(gtk4::Align::Start);
    wake_sub.set_wrap(true);
    wake_sub.set_xalign(0.0);
    wake_card.append(&wake_sub);

    let wake_enrolled_now = crate::wake_word::load_voice_profile().is_some();
    let wake_status_lbl = Label::new(Some(&if wake_enrolled_now {
        t(
            "Durum: Kişisel ses profili kayıtlı — Sesli uyandırma etkinleştirilebilir veya test edilebilir.",
            "Status: Personal voiceprint enrolled — Wake-word can be enabled or tested.",
        )
        .to_string()
    } else {
        t(
            "Durum: Henüz ses profili öğretilmedi. Önce aşağıdaki 4 doğal cümleyle sesini sisteme tanıt.",
            "Status: Not enrolled yet. Complete the 4 natural calibration prompts below first.",
        )
        .to_string()
    }));
    wake_status_lbl.add_css_class("studio-card-sub");
    wake_status_lbl.set_halign(gtk4::Align::Start);
    wake_status_lbl.set_wrap(true);
    wake_status_lbl.set_xalign(0.0);
    wake_card.append(&wake_status_lbl);

    // Explicit Switch widget so rejected un-enrolled toggles and voiceprint resets stay visually synced
    let wake_sw_row = GtkBox::new(Orientation::Horizontal, 12);
    let wake_sw_txt = GtkBox::new(Orientation::Vertical, 2);
    wake_sw_txt.set_hexpand(true);
    let wake_sw_title = Label::new(Some(t(
        "Arka planda yerel sesli uyandırmayı etkinleştir",
        "Enable local background wake-word listening",
    )));
    wake_sw_title.add_css_class("studio-row-title");
    wake_sw_title.set_halign(gtk4::Align::Start);
    let wake_sw_desc = Label::new(Some(t(
        "Tamamen yerel PipeWire + çevrimdışı Whisper ile çalışır; kişisel ses profilin eşleşmeden Live Modunu açmaz.",
        "Runs 100% locally with PipeWire + offline Whisper; requires your voiceprint match before waking Live Mode.",
    )));
    wake_sw_desc.add_css_class("studio-card-sub");
    wake_sw_desc.set_halign(gtk4::Align::Start);
    wake_sw_desc.set_wrap(true);
    wake_sw_desc.set_xalign(0.0);
    wake_sw_txt.append(&wake_sw_title);
    wake_sw_txt.append(&wake_sw_desc);

    let wake_switch = Switch::new();
    wake_switch.set_valign(gtk4::Align::Center);
    wake_switch.set_active(
        cfg0.omnibar.wake_word_enabled && wake_enrolled_now && cfg0.omnibar.allows_local_ai(),
    );
    let suppress_wake_sw = Rc::new(std::cell::Cell::new(false));
    {
        let oc = on_state_changed.clone();
        let cl = fluid_cloud.clone();
        let st_lbl = wake_status_lbl.clone();
        let sup = suppress_wake_sw.clone();
        wake_switch.connect_state_set(move |sw, v| {
            if sup.get() {
                return glib::Propagation::Proceed;
            }
            if v {
                let live_cfg = SolarConfig::load();
                if !live_cfg.omnibar.allows_local_ai() {
                    let _ = SolarConfig::update(|c| c.omnibar.wake_word_enabled = false);
                    sup.set(true);
                    sw.set_active(false);
                    sup.set(false);
                    st_lbl.set_text(t(
                        "Sesli uyandırma için önce Gizlilik & KVKK bölümünden Yerel Yapay Zeka izni vermelisin.",
                        "Grant Local AI consent under Privacy & KVKK before enabling wake-word.",
                    ));
                    cl.pulse(
                        t(
                            "Önce Gizlilik & KVKK bölümünden Yerel AI izni ver",
                            "Grant Local AI consent under Privacy & KVKK first",
                        ),
                        FluidCloudTone::Warning,
                        false,
                    );
                    return glib::Propagation::Stop;
                }
                if crate::wake_word::load_voice_profile().is_none() {
                    let _ = SolarConfig::update(|c| c.omnibar.wake_word_enabled = false);
                    sup.set(true);
                    sw.set_active(false);
                    sup.set(false);
                    st_lbl.set_text(t(
                        "Önce aşağıdaki 4 adımlı kalibrasyonla sesini öğretmelisin.",
                        "Complete the 4-step calibration below before enabling wake-word.",
                    ));
                    cl.pulse(
                        t(
                            "Sesli uyandırma için önce 4 adımlı ses öğretimini tamamla",
                            "Complete the 4-step voice enrollment first",
                        ),
                        FluidCloudTone::Warning,
                        false,
                    );
                    return glib::Propagation::Stop;
                }
            }
            let _ = SolarConfig::update(|c| c.omnibar.wake_word_enabled = v);
            crate::wake_word::ensure_wake_daemon_state(v);
            oc();
            cl.pulse(
                if v {
                    t("Sesli uyandırma etkinleştirildi", "Voice wake-word enabled")
                } else {
                    t("Sesli uyandırma kapatıldı", "Voice wake-word disabled")
                },
                FluidCloudTone::Success,
                false,
            );
            glib::Propagation::Proceed
        });
    }
    wake_sw_row.append(&wake_sw_txt);
    wake_sw_row.append(&wake_switch);
    wake_card.append(&wake_sw_row);

    wake_card.append(&Separator::new(Orientation::Horizontal));

    let wake_step_idx: Rc<RefCell<usize>> = Rc::new(RefCell::new(0));
    let wake_samples: Rc<RefCell<Vec<crate::wake_word::SpeakerEmbedding>>> =
        Rc::new(RefCell::new(Vec::new()));

    let prompt_lbl = Label::new(Some(&format!(
        "{} (1/{}): \"{}\"",
        t("Kalibrasyon Adımı", "Calibration Step"),
        crate::wake_word::ENROLLMENT_PROMPTS.len(),
        crate::wake_word::ENROLLMENT_PROMPTS[0].text()
    )));
    prompt_lbl.add_css_class("studio-card-title");
    prompt_lbl.set_halign(gtk4::Align::Start);
    prompt_lbl.set_wrap(true);
    prompt_lbl.set_xalign(0.0);
    wake_card.append(&prompt_lbl);

    let prompt_hint = Label::new(Some(crate::wake_word::ENROLLMENT_PROMPTS[0].hint()));
    prompt_hint.add_css_class("studio-card-sub");
    prompt_hint.set_halign(gtk4::Align::Start);
    prompt_hint.set_wrap(true);
    prompt_hint.set_xalign(0.0);
    wake_card.append(&prompt_hint);

    let wake_btn_row = GtkBox::new(Orientation::Horizontal, 8);
    let enroll_rec_btn = Button::with_label(t(
        "Adımı Kaydet (3.5 sn)",
        "Record Step (3.5s)",
    ));
    enroll_rec_btn.add_css_class("studio-primary-btn");

    let test_wake_btn = Button::with_label(t(
        "Sesini Test Et",
        "Test Your Voice",
    ));
    test_wake_btn.add_css_class("studio-secondary-btn");

    let reset_wake_btn = Button::with_label(t(
        "Ses Profilini Sıfırla",
        "Reset Voiceprint",
    ));
    reset_wake_btn.add_css_class("studio-secondary-btn");

    {
        let step_ref = wake_step_idx.clone();
        let samples_ref = wake_samples.clone();
        let p_lbl = prompt_lbl.clone();
        let p_hint = prompt_hint.clone();
        let st_lbl = wake_status_lbl.clone();
        let cl = fluid_cloud.clone();
        let oc = on_state_changed.clone();
        let btn_c = enroll_rec_btn.clone();
        enroll_rec_btn.connect_clicked(move |_| {
            let cur_step = *step_ref.borrow();
            let total = crate::wake_word::ENROLLMENT_PROMPTS.len();
            btn_c.set_sensitive(false);
            st_lbl.set_text(t(
                "Dinleniyor... Lütfen yukarıdaki cümleyi doğal sesinle oku (3.5 sn).",
                "Listening... Read the calibration phrase above naturally (3.5s).",
            ));
            let (tx, rx) = async_channel::unbounded::<Result<crate::wake_word::SpeakerEmbedding, String>>();
            std::thread::spawn(move || {
                let res = crate::wake_word::record_pipewire_clip_pcm16(3_500).and_then(|pcm| {
                    crate::wake_word::extract_speaker_embedding(
                        &pcm,
                        crate::wake_word::WAKE_SAMPLE_RATE,
                    )
                    .ok_or_else(|| {
                        t(
                            "Ses yeterince net duyulamadı; mikrofona biraz daha yakın konuşup tekrar dene.",
                            "Speech was too quiet or unclear; please try again closer to the mic.",
                        )
                        .to_string()
                    })
                });
                let _ = tx.send_blocking(res);
            });

            let step_ref2 = step_ref.clone();
            let samples_ref2 = samples_ref.clone();
            let p_lbl2 = p_lbl.clone();
            let p_hint2 = p_hint.clone();
            let st_lbl2 = st_lbl.clone();
            let cl2 = cl.clone();
            let oc2 = oc.clone();
            let btn_c2 = btn_c.clone();
            glib::spawn_future_local(async move {
                if let Ok(res) = rx.recv().await {
                    btn_c2.set_sensitive(true);
                    match res {
                        Ok(emb) => {
                            let mut list = samples_ref2.borrow_mut();
                            if cur_step < list.len() {
                                list[cur_step] = emb;
                            } else {
                                list.push(emb);
                            }
                            let next_step = cur_step + 1;
                            if next_step >= total {
                                match crate::wake_word::build_voice_profile(&list) {
                                    Ok(prof) => {
                                        let save_path = crate::wake_word::voice_profile_path();
                                        match crate::wake_word::save_voice_profile_at(&save_path, &prof) {
                                            Ok(()) => {
                                                let _ = SolarConfig::update(|c| {
                                                    c.omnibar.wake_word_enrolled = true;
                                                    c.omnibar.wake_word_speaker_threshold =
                                                        prof.recommended_threshold;
                                                });
                                                list.clear();
                                                *step_ref2.borrow_mut() = 0;
                                                let first_p = crate::wake_word::ENROLLMENT_PROMPTS[0];
                                                p_lbl2.set_text(&format!(
                                                    "{} (1/{}): \"{}\"",
                                                    t("Kalibrasyon Adımı", "Calibration Step"),
                                                    total,
                                                    first_p.text()
                                                ));
                                                p_hint2.set_text(first_p.hint());
                                                st_lbl2.set_text(&format!(
                                                    "{} ({:.0}%)",
                                                    t(
                                                        "Kişisel ses profili kaydedildi! Tutarlılık:",
                                                        "Personal voiceprint saved! Consistency:",
                                                    ),
                                                    prof.mean_intra_similarity * 100.0
                                                ));
                                                cl2.pulse(
                                                    t(
                                                        "Kişisel ses profilin hazır — artık sesini test edebilirsin",
                                                        "Personal voiceprint ready — test your voice now",
                                                    ),
                                                    FluidCloudTone::Success,
                                                    false,
                                                );
                                                oc2();
                                            }
                                            Err(e) => st_lbl2.set_text(&e),
                                        }
                                    }
                                    Err(e) => {
                                        list.clear();
                                        *step_ref2.borrow_mut() = 0;
                                        let first_p = crate::wake_word::ENROLLMENT_PROMPTS[0];
                                        p_lbl2.set_text(&format!(
                                            "{} (1/{}): \"{}\"",
                                            t("Kalibrasyon Adımı", "Calibration Step"),
                                            total,
                                            first_p.text()
                                        ));
                                        p_hint2.set_text(first_p.hint());
                                        st_lbl2.set_text(&e);
                                    }
                                }
                            } else {
                                *step_ref2.borrow_mut() = next_step;
                                let next_p = crate::wake_word::ENROLLMENT_PROMPTS[next_step];
                                p_lbl2.set_text(&format!(
                                    "{} ({}/{}): \"{}\"",
                                    t("Kalibrasyon Adımı", "Calibration Step"),
                                    next_step + 1,
                                    total,
                                    next_p.text()
                                ));
                                p_hint2.set_text(next_p.hint());
                                st_lbl2.set_text(&format!(
                                    "{} {}/{} {}",
                                    t("Örnek", "Sample"),
                                    next_step,
                                    total,
                                    t("alındı. Sıradaki cümleyi kaydet.", "captured. Record the next prompt.")
                                ));
                            }
                        }
                        Err(e) => {
                            st_lbl2.set_text(&e);
                        }
                    }
                }
            });
        });
    }

    {
        let st_lbl = wake_status_lbl.clone();
        let cl = fluid_cloud.clone();
        let btn_t = test_wake_btn.clone();
        test_wake_btn.connect_clicked(move |_| {
            btn_t.set_sensitive(false);
            st_lbl.set_text(t(
                "Test dinlemesi (3.5 sn): \"Hey Stolas, hava durumu nedir?\" gibi bir uyandırma cümlesi söyle...",
                "Test listening (3.5s): say a wake phrase like \"Hey Stolas, what is the weather?\"...",
            ));
            let (tx, rx) = async_channel::unbounded::<Result<crate::wake_word::WakeTestOutcome, String>>();
            std::thread::spawn(move || {
                let cfg = SolarConfig::load();
                let res = crate::wake_word::run_interactive_wake_test(&cfg);
                let _ = tx.send_blocking(res);
            });
            let st_lbl2 = st_lbl.clone();
            let cl2 = cl.clone();
            let btn_t2 = btn_t.clone();
            glib::spawn_future_local(async move {
                if let Ok(res) = rx.recv().await {
                    btn_t2.set_sensitive(true);
                    match res {
                        Ok(out) => {
                            let spk = match out.speaker_result {
                                Some(r) => format!(
                                    "{}: {:.0}% ({})",
                                    t("Ses Eşleşmesi", "Voice Match"),
                                    r.similarity * 100.0,
                                    if r.accepted {
                                        t("ONAY", "PASS")
                                    } else {
                                        t("DÜŞÜK", "LOW")
                                    }
                                ),
                                None => t("Ses profili yok", "No voiceprint").to_string(),
                            };
                            let wake = match out.wake_match {
                                Some(m) => format!(
                                    "{} -> {}{}",
                                    t("Uyandırma", "Wake"),
                                    m.persona.display_name(),
                                    m.tail_command
                                        .as_deref()
                                        .map(|c| format!(" | \"{}\"", c))
                                        .unwrap_or_default()
                                ),
                                None => format!(
                                    "{}: \"{}\"",
                                    t("Algılanan", "Heard"),
                                    if out.transcript.is_empty() {
                                        "-"
                                    } else {
                                        &out.transcript
                                    }
                                ),
                            };
                            st_lbl2.set_text(&format!("{spk}  •  {wake}"));
                            cl2.pulse(
                                t("Sesli uyandırma testi tamamlandı", "Wake-word test complete"),
                                FluidCloudTone::Info,
                                false,
                            );
                        }
                        Err(e) => st_lbl2.set_text(&e),
                    }
                }
            });
        });
    }

    {
        let step_ref = wake_step_idx.clone();
        let samples_ref = wake_samples.clone();
        let p_lbl = prompt_lbl.clone();
        let p_hint = prompt_hint.clone();
        let st_lbl = wake_status_lbl.clone();
        let cl = fluid_cloud.clone();
        let oc = on_state_changed.clone();
        let sw_reset = wake_switch.clone();
        let sup_reset = suppress_wake_sw.clone();
        reset_wake_btn.connect_clicked(move |_| {
            let _ = crate::wake_word::delete_voice_profile();
            crate::wake_word::stop_wake_daemon_sync();
            let _ = SolarConfig::update(|c| {
                c.omnibar.wake_word_enabled = false;
                c.omnibar.wake_word_enrolled = false;
            });
            sup_reset.set(true);
            sw_reset.set_active(false);
            sup_reset.set(false);
            samples_ref.borrow_mut().clear();
            *step_ref.borrow_mut() = 0;
            let first = crate::wake_word::ENROLLMENT_PROMPTS[0];
            p_lbl.set_text(&format!(
                "{} (1/{}): \"{}\"",
                t("Kalibrasyon Adımı", "Calibration Step"),
                crate::wake_word::ENROLLMENT_PROMPTS.len(),
                first.text()
            ));
            p_hint.set_text(first.hint());
            st_lbl.set_text(t(
                "Ses profili silindi ve sesli uyandırma kapatıldı.",
                "Voiceprint deleted and wake-word disabled.",
            ));
            oc();
            cl.pulse(
                t("Kişisel ses profili sıfırlandı", "Voiceprint reset"),
                FluidCloudTone::Info,
                false,
            );
        });
    }

    wake_btn_row.append(&enroll_rec_btn);
    wake_btn_row.append(&test_wake_btn);
    wake_btn_row.append(&reset_wake_btn);
    wake_card.append(&wake_btn_row);
    voice_box.append(&wake_card);

    let vg_lbl = Label::new(Some(t(
        "Ses Profili Seç veya Önizle (6 Türkçe Profil)",
        "Select or Preview Voice Profile (6 Profiles)",
    )));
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
        let vt = Label::new(Some(voice_profile_tone(prof)));
        vt.add_css_class("companion-opt-lbl");
        vt.set_halign(gtk4::Align::Start);
        tc.append(&vn);
        tc.append(&vt);
        b.set_child(Some(&tc));

        let play_b = Button::new();
        play_b.add_css_class("studio-secondary-btn");
        play_b.set_tooltip_text(Some(&if ui_lang().is_tr() {
            format!("{} sesini dinle", prof.display_name)
        } else {
            format!("Preview {} voice", prof.display_name)
        }));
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
            cl_v.pulse(
                &format!("{}: {}", t("Ses profili seçildi", "Voice profile selected"), pid_s),
                FluidCloudTone::Success,
                false,
            );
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
    let dl_piper_btn = Button::with_label(t(
        "Türkçe Ses Galerisini İndir (Piper)",
        "Download Voice Gallery (Piper)",
    ));
    dl_piper_btn.add_css_class("studio-accent-btn");
    let dl_whisp_btn = Button::with_label(t("Whisper STT İndir", "Download Whisper STT"));
    dl_whisp_btn.add_css_class("studio-secondary-btn");
    let install_wcpp_btn = Button::with_label(t("whisper.cpp Kur", "Install whisper.cpp"));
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
            st_l.set_text(t(
                "Piper Türkçe ses paketleri indiriliyor...",
                "Downloading Piper voice packs...",
            ));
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
                            cl2.pulse(
                                t("Türkçe ses galerisi indirildi", "Voice gallery downloaded"),
                                FluidCloudTone::Success,
                                false,
                            );
                        }
                        Err(e) => {
                            sl2.set_text(&format!("{}: {}", t("İndirme hatası", "Download error"), e));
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
            st_l.set_text(t(
                "Whisper ggml-base modeli indiriliyor...",
                "Downloading Whisper ggml-base model...",
            ));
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
                            cl2.pulse(
                                t("Whisper modeli indirildi", "Whisper model downloaded"),
                                FluidCloudTone::Success,
                                false,
                            );
                        }
                        Err(e) => {
                            sl2.set_text(&format!("{}: {}", t("Whisper hatası", "Whisper error"), e));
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

    let brain_btn = Button::with_label(t(
        "Yerel Beyin Klasörünü Aç (brain/)",
        "Open Local Brain Folder (brain/)",
    ));
    brain_btn.add_css_class("studio-secondary-btn");
    brain_btn.connect_clicked(|_| {
        let dir = BrainStore::open_default().root_dir;
        let _ = Command::new("xdg-open").arg(dir).spawn();
    });
    voice_box.append(&brain_btn);
    voice_scroll.set_child(Some(&voice_box));
    stack.add_named(&voice_scroll, Some("voice"));

    // --- TAB 3: HAFIZA & KURALLAR / MEMORY & RULES ---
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

    let mem_sub = Label::new(Some(t(
        "Tüm sohbetler arasında taşınan kalıcı hafıza gerçekleri ve /learn kuralları.",
        "Persistent memory facts and /learn rules shared across all sessions.",
    )));
    mem_sub.add_css_class("studio-view-sub");
    mem_sub.set_halign(gtk4::Align::Start);
    mem_box.append(&mem_sub);

    let mem_add_row = GtkBox::new(Orientation::Horizontal, 8);
    let mem_entry = Entry::new();
    mem_entry.set_placeholder_text(Some(t(
        "Yeni kalıcı kural veya hafıza notu ekle...",
        "Add a persistent rule or memory note...",
    )));
    mem_entry.set_hexpand(true);
    let mem_add_btn = Button::with_label(t("Ekle", "Add"));
    mem_add_btn.add_css_class("studio-accent-btn");
    mem_add_row.append(&mem_entry);
    mem_add_row.append(&mem_add_btn);
    mem_box.append(&mem_add_row);

    let mem_list = GtkBox::new(Orientation::Vertical, 6);
    mem_box.append(&mem_list);

    let clear_mem_btn = Button::with_label(t(
        "Tüm Sohbet Geçmişini ve Hafızayı Temizle",
        "Clear All Chat History & Memory",
    ));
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
                let emp = Label::new(Some(t(
                    "Henüz kayıtlı hafıza notu yok.",
                    "No saved memory notes yet.",
                )));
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
            match crate::ai_privacy::purge_all_local_ai_data(
                Some(&mut *st_cl.borrow_mut()),
                false,
            ) {
                Ok(_) => {
                    reb();
                    oc();
                    cl_m.pulse(
                        t("Tüm yerel AI verileri temizlendi", "All local AI data cleared"),
                        FluidCloudTone::Info,
                        false,
                    );
                }
                Err(err) => {
                    cl_m.pulse(&err, FluidCloudTone::Danger, false);
                }
            }
        });
    }
    mem_scroll.set_child(Some(&mem_box));
    stack.add_named(&mem_scroll, Some("memory"));

    // --- TAB 4: TARAYICI / BROWSER (Chrome CDP) ---
    let br_box = GtkBox::new(Orientation::Vertical, 14);
    br_box.set_margin_start(22);
    br_box.set_margin_end(22);
    br_box.set_margin_bottom(22);
    let br_card = GtkBox::new(Orientation::Vertical, 10);
    br_card.add_css_class("studio-card");
    let chrome_found = find_chrome_binary().unwrap_or_else(|| t("Bulunamadı", "Not found"));
    let cdp_tabs = list_cdp_tabs(CDP_DEFAULT_PORT).map(|tabs| tabs.len()).unwrap_or(0);
    let cdp_status_txt = if cdp_tabs > 0 {
        if ui_lang().is_tr() {
            format!("Bağlı · {} açık sekme", cdp_tabs)
        } else {
            format!(
                "Connected · {} open {}",
                cdp_tabs,
                if cdp_tabs == 1 { "tab" } else { "tabs" }
            )
        }
    } else {
        t(
            "Henüz açık değil (ilk /browser isteğinde otomatik açılır)",
            "Not running yet (launches automatically on first /browser request)",
        )
        .to_string()
    };
    let br_info_txt = if ui_lang().is_tr() {
        format!(
            "Tarayıcı ikilisi: {}\nCDP Portu: 127.0.0.1:{} ({})\nİzole BlazeAI profili: {}",
            chrome_found,
            CDP_DEFAULT_PORT,
            cdp_status_txt,
            blazeai_chrome_profile_dir().display()
        )
    } else {
        format!(
            "Browser binary: {}\nCDP Port: 127.0.0.1:{} ({})\nIsolated BlazeAI profile: {}",
            chrome_found,
            CDP_DEFAULT_PORT,
            cdp_status_txt,
            blazeai_chrome_profile_dir().display()
        )
    };
    let br_info = Label::new(Some(&br_info_txt));
    br_info.add_css_class("studio-view-sub");
    br_info.set_halign(gtk4::Align::Start);
    br_info.set_wrap(true);
    br_info.set_xalign(0.0);
    br_card.append(&br_info);

    let launch_cdp_btn = Button::with_label(t(
        "Hata Ayıklamalı BlazeAI Chrome Penceresi Aç",
        "Launch Debug-Enabled BlazeAI Chrome Window",
    ));
    launch_cdp_btn.add_css_class("studio-accent-btn");
    {
        let cl_b = fluid_cloud.clone();
        launch_cdp_btn.connect_clicked(move |_| {
            match ensure_cdp_chrome_ready(CDP_DEFAULT_PORT) {
                Ok(tabs) => cl_b.pulse(
                    &if ui_lang().is_tr() {
                        format!("Chrome CDP hazır ({} sekme)", tabs.len())
                    } else {
                        format!(
                            "Chrome CDP ready ({} {})",
                            tabs.len(),
                            if tabs.len() == 1 { "tab" } else { "tabs" }
                        )
                    },
                    FluidCloudTone::Success,
                    false,
                ),
                Err(e) => cl_b.pulse(&e, FluidCloudTone::Warning, false),
            }
        });
    }
    br_card.append(&launch_cdp_btn);
    let br_guard = Label::new(Some(t(
        "Güvenlik kalkanı: Chrome CDP yalnızca yerel 127.0.0.1 üzerinden çalışır; giriş, ödeme ve CAPTCHA sayfalarında otomatik duraklayıp kontrolü kullanıcıya bırakır.",
        "Safety shield: Chrome CDP binds strictly to local 127.0.0.1 and automatically pauses on login, payment, and CAPTCHA pages to hand control back to you.",
    )));
    br_guard.add_css_class("companion-opt-lbl");
    br_guard.set_wrap(true);
    br_guard.set_xalign(0.0);
    br_card.append(&br_guard);
    br_box.append(&br_card);
    stack.add_named(&br_box, Some("browser"));

    // --- TAB 5: KISAYOLLAR / SHORTCUTS ---
    let sc_box = GtkBox::new(Orientation::Vertical, 8);
    sc_box.set_margin_start(22);
    sc_box.set_margin_end(22);
    sc_box.set_margin_bottom(22);
    let sc_card = GtkBox::new(Orientation::Vertical, 8);
    sc_card.add_css_class("studio-card");
    for (k, d) in [
        (
            t("Super + Boşluk", "Super + Space"),
            t("Solar Omnibar aç / kapat", "Toggle Solar Omnibar"),
        ),
        (
            "Ctrl + Shift + E",
            t(
                "Klasik Omnibar <-> Blaze AI Motion Stüdyo geçişi",
                "Switch Classic Omnibar <-> Blaze AI Motion Studio",
            ),
        ),
        (
            "Ctrl + K",
            t("Stüdyo Komut Paletini aç", "Open Studio Command Palette"),
        ),
        (
            "Ctrl + ,",
            t("Ayarlar penceresini aç", "Open Settings window"),
        ),
        (
            "Ctrl + B",
            t("Kenar çubuğunu göster / gizle", "Show / hide sidebar"),
        ),
        (
            "Ctrl + 1..5",
            t(
                "Görünümler arası hızlı geçiş (Çalışma Alanı -> Tema)",
                "Quick switch between views (Workspace -> Theme)",
            ),
        ),
        (
            "Ctrl + V",
            t(
                "Panodaki ekran görüntüsünü sohbete yapıştır (en fazla 4 görsel)",
                "Paste clipboard screenshot into chat (up to 4 images)",
            ),
        ),
        (
            "/plan · /learn · /browser · /incele",
            t("Yerleşik ajan slash komutları", "Built-in agent slash commands"),
        ),
        (
            t("@dosya", "@file"),
            t(
                "Aktif proje içindeki dosyayı doğrudan bağlama ekle",
                "Attach a file from the active project directly into context",
            ),
        ),
        (
            "/usemimobrain · /usedeepseekbrain · /usehybridbrain",
            t(
                "Xiaomi MiMo, DeepSeek veya Hibrit beyne anında geç",
                "Switch immediately to Xiaomi MiMo, DeepSeek, or Hybrid brain",
            ),
        ),
        (
            "/agentloop",
            t(
                "Kod Yazıcı (MiMo) -> Eleştirmen (DeepSeek) alt ajan döngüsünü zorla",
                "Force Coder (MiMo) -> Critic (DeepSeek) subagent loop",
            ),
        ),
        (
            "Mod+Shift+T",
            t(
                "Oyunlarda otomatik altyazı çevirmenini anında aç / kapat",
                "Instantly toggle real-time game subtitle auto-translator",
            ),
        ),
        (
            "@Stolas · @Persephone",
            t(
                "Çoklu grup sohbetinde yalnızca belirli bir katılımcıyı hedefle",
                "Target a specific participant in multi-character group chat",
            ),
        ),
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

    // --- TAB 6: ALT AJANLAR & BEYİNLER / SUBAGENTS & BRAINS ---
    let sub_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .propagate_natural_width(false)
        .propagate_natural_height(false)
        .vexpand(true)
        .build();
    let sub_box = GtkBox::new(Orientation::Vertical, 14);
    sub_box.set_margin_start(22);
    sub_box.set_margin_end(22);
    sub_box.set_margin_bottom(22);

    let sub_intro = Label::new(Some(t(
        "Karmaşık kodlama, hata ayıklama ve matematik görevlerini Kontrolcü (Qwen) -> Kod Yazıcı (Xiaomi MiMo) -> Eleştirmen (DeepSeek) alt ajanları arasında dağıtın. Her rolü ayrı yerel/bulut modele veya llama-server LoRA adaptörüne bağlayabilirsiniz.",
        "Distribute complex coding, debugging, and math tasks across Orchestrator (Qwen) -> Coder (Xiaomi MiMo) -> Critic (DeepSeek) subagents. Bind each role to a local/cloud model or optional llama-server LoRA adapter.",
    )));
    sub_intro.add_css_class("studio-view-sub");
    sub_intro.set_wrap(true);
    sub_intro.set_xalign(0.0);
    sub_box.append(&sub_intro);

    // Master switches card
    let master_card = GtkBox::new(Orientation::Vertical, 10);
    master_card.add_css_class("studio-card");

    let auto_row = GtkBox::new(Orientation::Horizontal, 12);
    let auto_col = GtkBox::new(Orientation::Vertical, 2);
    auto_col.set_hexpand(true);
    let auto_t = Label::new(Some(t(
        "Otomatik Alt Ajan Yönlendiricisi",
        "Automatic Subagent Router",
    )));
    auto_t.add_css_class("studio-card-title");
    auto_t.set_halign(gtk4::Align::Start);
    let auto_d = Label::new(Some(t(
        "Basit sorularda doğrudan hızlı yanıt verir; kodlama/hata ayıklama ve matematikte MiMo -> DeepSeek döngüsünü otomatik başlatır.",
        "Answers simple prompts directly; automatically triggers the MiMo -> DeepSeek loop for coding, debugging, and math.",
    )));
    auto_d.add_css_class("studio-view-sub");
    auto_d.set_wrap(true);
    auto_d.set_xalign(0.0);
    auto_col.append(&auto_t);
    auto_col.append(&auto_d);
    let auto_sw = Switch::new();
    auto_sw.set_active(cfg0.omnibar.subagent_router.auto_subagents_enabled);
    auto_sw.set_valign(gtk4::Align::Center);
    {
        let on_ch = on_state_changed.clone();
        auto_sw.connect_state_set(move |_, active| {
            let _ = SolarConfig::update(|c| {
                c.omnibar.subagent_router.auto_subagents_enabled = active;
            });
            on_ch();
            glib::Propagation::Proceed
        });
    }
    auto_row.append(&auto_col);
    auto_row.append(&auto_sw);
    master_card.append(&auto_row);

    master_card.append(&Separator::new(Orientation::Horizontal));

    let vram_row = GtkBox::new(Orientation::Horizontal, 12);
    let vram_col = GtkBox::new(Orientation::Vertical, 2);
    vram_col.set_hexpand(true);
    let vram_t = Label::new(Some(t(
        "Sıralı VRAM / RAM Koruması (8–16 GB Donanım)",
        "Sequential VRAM / RAM Guard (8–16 GB Hardware)",
    )));
    vram_t.add_css_class("studio-card-title");
    vram_t.set_halign(gtk4::Align::Start);
    let vram_d = Label::new(Some(t(
        "Farklı yerel Ollama modelleri arasında geçerken kısa keep_alive (30s) kullanarak bellek taşmasını önler.",
        "Uses short keep_alive (30s) when swapping between local Ollama models to prevent out-of-memory spikes.",
    )));
    vram_d.add_css_class("studio-view-sub");
    vram_d.set_wrap(true);
    vram_d.set_xalign(0.0);
    vram_col.append(&vram_t);
    vram_col.append(&vram_d);
    let vram_sw = Switch::new();
    vram_sw.set_active(cfg0.omnibar.subagent_router.sequential_vram_guard);
    vram_sw.set_valign(gtk4::Align::Center);
    {
        let on_ch = on_state_changed.clone();
        vram_sw.connect_state_set(move |_, active| {
            let _ = SolarConfig::update(|c| {
                c.omnibar.subagent_router.sequential_vram_guard = active;
            });
            on_ch();
            glib::Propagation::Proceed
        });
    }
    vram_row.append(&vram_col);
    vram_row.append(&vram_sw);
    master_card.append(&vram_row);

    master_card.append(&Separator::new(Orientation::Horizontal));

    let brain_row = GtkBox::new(Orientation::Horizontal, 12);
    let brain_lbl = Label::new(Some(t("Aktif Beyin Modu", "Active Brain Mode")));
    brain_lbl.add_css_class("studio-card-title");
    brain_lbl.set_hexpand(true);
    brain_lbl.set_halign(gtk4::Align::Start);
    let brain_titles: Vec<&str> = AiBrainMode::ALL.iter().map(|b| b.title()).collect();
    let brain_dd = DropDown::new(Some(StringList::new(&brain_titles)), gtk4::Expression::NONE);
    let cur_brain_idx = AiBrainMode::ALL
        .iter()
        .position(|b| *b == cfg0.omnibar.subagent_router.active_brain)
        .unwrap_or(0) as u32;
    brain_dd.set_selected(cur_brain_idx);
    {
        let on_ch = on_state_changed.clone();
        brain_dd.connect_selected_notify(move |dd| {
            if let Some(b) = AiBrainMode::ALL.get(dd.selected() as usize).copied() {
                let _ = SolarConfig::update(|c| {
                    c.omnibar.subagent_router.active_brain = b;
                });
                on_ch();
            }
        });
    }
    brain_row.append(&brain_lbl);
    brain_row.append(&brain_dd);
    master_card.append(&brain_row);
    sub_box.append(&master_card);

    // Per-role model + LoRA binding cards
    let live_ollama_tags = probe_ollama_models("http://127.0.0.1:11434").unwrap_or_default();
    let role_specs: [(&'static str, &'static str, &'static str); 4] = [
        (
            "orchestrator",
            t("Kontrolcü (Qwen / Genel Koordinatör)", "Orchestrator (Qwen / Coordinator)"),
            t("Örn: qwen3.5:4b (boş = otomatik en uygun)", "e.g. qwen3.5:4b (empty = auto)"),
        ),
        (
            "coder_mimo",
            t("Kod Yazıcı (Xiaomi MiMo / DeepSeek-Coder)", "Coder (Xiaomi MiMo / DeepSeek-Coder)"),
            t(
                "Örn: hf.co/jedisct1/MiMo-7B-RL-GGUF:Q4_K_M veya deepseek-coder:6.7b",
                "e.g. hf.co/jedisct1/MiMo-7B-RL-GGUF:Q4_K_M or deepseek-coder:6.7b",
            ),
        ),
        (
            "critic_deepseek",
            t("Eleştirmen (DeepSeek-R1 Akıl Yürütme)", "Critic (DeepSeek-R1 Reasoning)"),
            t("Örn: deepseek-r1:7b veya deepseek-r1:8b", "e.g. deepseek-r1:7b or deepseek-r1:8b"),
        ),
        (
            "math_deepseek",
            t("Matematikçi (DeepSeek-Math)", "Mathematician (DeepSeek-Math)"),
            t(
                "Örn: hf.co/QuantFactory/deepseek-math-7b-rl-GGUF:Q4_K_M",
                "e.g. hf.co/QuantFactory/deepseek-math-7b-rl-GGUF:Q4_K_M",
            ),
        ),
    ];

    for (role_key, role_title, model_ph) in role_specs {
        let cur_b = match role_key {
            "orchestrator" => cfg0.omnibar.subagent_router.orchestrator.clone(),
            "coder_mimo" => cfg0.omnibar.subagent_router.coder_mimo.clone(),
            "critic_deepseek" => cfg0.omnibar.subagent_router.critic_deepseek.clone(),
            _ => cfg0.omnibar.subagent_router.math_deepseek.clone(),
        };
        let r_card = GtkBox::new(Orientation::Vertical, 8);
        r_card.add_css_class("studio-card");
        let r_hdr = Label::new(Some(role_title));
        r_hdr.add_css_class("studio-card-title");
        r_hdr.set_halign(gtk4::Align::Start);
        r_card.append(&r_hdr);

        let r_row1 = GtkBox::new(Orientation::Horizontal, 8);
        let p_labels = [
            t("Aktif Sağlayıcı", "Active Provider"),
            "Ollama",
            "Gemini",
            "OpenAI",
            "Claude",
            "OpenAI-URL / llama-server",
        ];
        let p_dd = DropDown::new(Some(StringList::new(&p_labels)), gtk4::Expression::NONE);
        let p_idx: u32 = match cur_b.provider {
            None => 0,
            Some(BlazeAiProvider::Ollama) => 1,
            Some(BlazeAiProvider::Gemini) => 2,
            Some(BlazeAiProvider::OpenAi) => 3,
            Some(BlazeAiProvider::Anthropic) => 4,
            Some(BlazeAiProvider::OpenAiCompatible) => 5,
        };
        p_dd.set_selected(p_idx);

        let m_entry = Entry::new();
        m_entry.set_hexpand(true);
        m_entry.set_placeholder_text(Some(model_ph));
        m_entry.set_text(&cur_b.model);
        r_row1.append(&p_dd);
        r_row1.append(&m_entry);
        r_card.append(&r_row1);

        let r_row2 = GtkBox::new(Orientation::Horizontal, 8);
        let lora_entry = Entry::new();
        lora_entry.set_hexpand(true);
        lora_entry.set_placeholder_text(Some(t(
            "İsteğe bağlı llama-server LoRA adaptörü (ör. mimo_brain.gguf)",
            "Optional llama-server LoRA adapter (e.g. mimo_brain.gguf)",
        )));
        lora_entry.set_text(&cur_b.lora_adapter);
        let save_role_btn = Button::with_label(t("Kaydet", "Save"));
        save_role_btn.add_css_class("studio-secondary-btn");
        r_row2.append(&lora_entry);
        r_row2.append(&save_role_btn);
        r_card.append(&r_row2);

        if !live_ollama_tags.is_empty() {
            let quick_row = GtkBox::new(Orientation::Horizontal, 6);
            for tag in live_ollama_tags.iter().take(4) {
                let short_t: String = if tag.len() > 24 {
                    format!("{}...", &tag[..21])
                } else {
                    tag.clone()
                };
                let qb = Button::with_label(&short_t);
                qb.add_css_class("studio-secondary-btn");
                qb.set_tooltip_text(Some(tag));
                let me_q = m_entry.clone();
                let pd_q = p_dd.clone();
                let tag_c = tag.clone();
                qb.connect_clicked(move |_| {
                    pd_q.set_selected(1);
                    me_q.set_text(&tag_c);
                });
                quick_row.append(&qb);
            }
            r_card.append(&quick_row);
        }

        let rk = role_key;
        let pd_s = p_dd.clone();
        let me_s = m_entry.clone();
        let le_s = lora_entry.clone();
        let cl_s = fluid_cloud.clone();
        let on_s = on_state_changed.clone();
        save_role_btn.connect_clicked(move |_| {
            let prov = match pd_s.selected() {
                1 => Some(BlazeAiProvider::Ollama),
                2 => Some(BlazeAiProvider::Gemini),
                3 => Some(BlazeAiProvider::OpenAi),
                4 => Some(BlazeAiProvider::Anthropic),
                5 => Some(BlazeAiProvider::OpenAiCompatible),
                _ => None,
            };
            let model_v = me_s.text().trim().to_string();
            let lora_v = le_s.text().trim().to_string();
            let _ = SolarConfig::update(|c| {
                let target = match rk {
                    "orchestrator" => &mut c.omnibar.subagent_router.orchestrator,
                    "coder_mimo" => &mut c.omnibar.subagent_router.coder_mimo,
                    "critic_deepseek" => &mut c.omnibar.subagent_router.critic_deepseek,
                    _ => &mut c.omnibar.subagent_router.math_deepseek,
                };
                target.provider = prov;
                target.model = model_v.clone();
                target.lora_adapter = lora_v.clone();
            });
            on_s();
            cl_s.pulse(
                t("Alt ajan rolü kaydedildi", "Subagent role saved"),
                FluidCloudTone::Success,
                false,
            );
        });
        sub_box.append(&r_card);
    }

    sub_scroll.set_child(Some(&sub_box));
    stack.add_named(&sub_scroll, Some("subagents"));

    // --- TAB 6B: SİBER GÜVENLİK (BLAZE CYBERCORE) / CYBER SECURITY ---
    let cyber_scroll = build_cyber_settings_tab(&modal, fluid_cloud.clone(), on_state_changed.clone());
    stack.add_named(&cyber_scroll, Some("cyber"));

    // --- TAB 7: GİZLİLİK & KVKK / PRIVACY & KVKK ---
    let priv_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .propagate_natural_width(false)
        .propagate_natural_height(false)
        .vexpand(true)
        .build();
    let priv_box = GtkBox::new(Orientation::Vertical, 14);
    priv_box.set_margin_start(22);
    priv_box.set_margin_end(22);
    priv_box.set_margin_bottom(22);

    let priv_sub = Label::new(Some(t(
        "Blaze AI Motion ve Circle to Search için KVKK/Gizlilik onay kaydınızı, aktif Bulut/Yerel veri yolunu ve yerel veri temizliğini yönetin.",
        "Manage your KVKK/Privacy consent record, active Cloud/Local data route, and local AI data erasure for Blaze AI Motion and Circle to Search.",
    )));
    priv_sub.add_css_class("studio-view-sub");
    priv_sub.set_halign(gtk4::Align::Start);
    priv_sub.set_wrap(true);
    priv_sub.set_xalign(0.0);
    priv_box.append(&priv_sub);

    let priv_status_card = GtkBox::new(Orientation::Vertical, 10);
    priv_status_card.add_css_class("studio-card");
    let priv_top_row = GtkBox::new(Orientation::Horizontal, 10);
    let priv_card_title = Label::new(Some(t(
        "Aktif Veri Yolu ve Onay Kaydı",
        "Active Data Route & Consent Record",
    )));
    priv_card_title.add_css_class("blazeai-msg-speaker");
    priv_card_title.set_hexpand(true);
    priv_card_title.set_halign(gtk4::Align::Start);
    priv_top_row.append(&priv_card_title);

    let (priv_badge_btn, priv_badge_lbl) =
        crate::ai_privacy::build_route_badge_button(&cfg0.omnibar);
    priv_top_row.append(&priv_badge_btn);
    priv_status_card.append(&priv_top_row);

    let priv_record_lbl = Label::new(Some(&crate::ai_privacy::format_consent_status_line(
        &cfg0.omnibar,
    )));
    priv_record_lbl.add_css_class("companion-opt-lbl");
    priv_record_lbl.set_halign(gtk4::Align::Start);
    priv_record_lbl.set_wrap(true);
    priv_record_lbl.set_xalign(0.0);
    priv_status_card.append(&priv_record_lbl);

    let priv_route_desc = Label::new(None);
    priv_route_desc.add_css_class("studio-view-sub");
    priv_route_desc.set_halign(gtk4::Align::Start);
    priv_route_desc.set_wrap(true);
    priv_route_desc.set_xalign(0.0);
    priv_status_card.append(&priv_route_desc);

    let priv_actions_row = GtkBox::new(Orientation::Horizontal, 8);
    let btn_view_notice = Button::with_label(t(
        "Aydınlatma Metnini Gör",
        "View Privacy Notice",
    ));
    btn_view_notice.add_css_class("studio-secondary-btn");
    let btn_local_only = Button::with_label(t(
        "Yalnızca Yerel Moda Geç (Ollama)",
        "Switch to Local-Only (Ollama)",
    ));
    btn_local_only.add_css_class("studio-secondary-btn");
    let btn_upgrade_cloud = Button::with_label(t(
        "Bulut + Yerel Onayını Aç",
        "Enable Cloud + Local Consent",
    ));
    btn_upgrade_cloud.add_css_class("studio-accent-btn");
    let btn_revoke_consent = Button::with_label(t(
        "Onayı Geri Çek",
        "Revoke Consent",
    ));
    btn_revoke_consent.add_css_class("danger-btn");
    priv_actions_row.append(&btn_view_notice);
    priv_actions_row.append(&btn_local_only);
    priv_actions_row.append(&btn_upgrade_cloud);
    priv_actions_row.append(&btn_revoke_consent);
    priv_status_card.append(&priv_actions_row);
    priv_box.append(&priv_status_card);

    // Card 2: KVKK Local AI Data Erasure
    let priv_wipe_card = GtkBox::new(Orientation::Vertical, 10);
    priv_wipe_card.add_css_class("studio-card");
    let wipe_title = Label::new(Some(t(
        "Yerel AI Verilerini Temizleme (Silme Hakkı)",
        "Local AI Data Erasure (Right to Erase)",
    )));
    wipe_title.add_css_class("blazeai-msg-speaker");
    wipe_title.set_halign(gtk4::Align::Start);
    priv_wipe_card.append(&wipe_title);

    let wipe_desc = Label::new(None);
    wipe_desc.add_css_class("studio-view-sub");
    wipe_desc.set_halign(gtk4::Align::Start);
    wipe_desc.set_wrap(true);
    wipe_desc.set_xalign(0.0);
    priv_wipe_card.append(&wipe_desc);

    let wipe_btns_row = GtkBox::new(Orientation::Horizontal, 8);
    let btn_wipe_data = Button::with_label(t(
        "Tüm Yerel AI Verilerini Sil",
        "Delete All Local AI Data",
    ));
    btn_wipe_data.add_css_class("danger-btn");
    let btn_wipe_keys = Button::with_label(t(
        "Kayıtlı API Anahtarlarını Sil",
        "Delete Saved API Keys",
    ));
    btn_wipe_keys.add_css_class("danger-btn");
    wipe_btns_row.append(&btn_wipe_data);
    wipe_btns_row.append(&btn_wipe_keys);
    priv_wipe_card.append(&wipe_btns_row);
    priv_box.append(&priv_wipe_card);

    let sync_privacy_tab: Rc<dyn Fn()> = {
        let pb = priv_badge_btn.clone();
        let pl = priv_badge_lbl.clone();
        let rl = priv_record_lbl.clone();
        let rd = priv_route_desc.clone();
        let wd = wipe_desc.clone();
        let b_loc = btn_local_only.clone();
        let b_cld = btn_upgrade_cloud.clone();
        let b_rev = btn_revoke_consent.clone();
        Rc::new(move || {
            let cur = SolarConfig::load().omnibar;
            crate::ai_privacy::update_route_badge(&pb, &pl, &cur);
            rl.set_text(&crate::ai_privacy::format_consent_status_line(&cur));
            let badge = crate::ai_privacy::compute_route_badge_info(&cur);
            rd.set_text(&badge.detail_tooltip);
            let bytes = crate::ai_privacy::personal_local_ai_data_bytes(
                &LocalMemoryStore::default_data_dir(),
            );
            let kb = (bytes as f64) / 1024.0;
            let size_txt = if kb >= 1024.0 {
                format!("{:.1} MB", kb / 1024.0)
            } else {
                format!("{:.0} KB", kb.max(0.0))
            };
            wd.set_text(&if ui_lang().is_tr() {
                format!(
                    "Sohbet geçmişi, yerel hafıza (memory.md), görev/bilgi/karakter notları, üretilen görseller ve izole BlazeAI Chrome profili (~{}) kalıcı olarak silinir. İndirilen çevrimdışı Ollama/Whisper modelleri korunur.",
                    size_txt
                )
            } else {
                format!(
                    "Permanently removes chat sessions, local memory (memory.md), task/knowledge/character brain files, generated images, and isolated BlazeAI Chrome profile (~{}). Downloaded offline Ollama/Whisper models are preserved.",
                    size_txt
                )
            });
            // Never allow skipping the unchecked KVKK checkbox when unconsented!
            // `btn_local_only` is strictly a downgrade from already-consented CloudAndLocal -> LocalOnly.
            b_loc.set_visible(
                cur.has_valid_ai_consent()
                    && cur.ai_privacy_consent_scope != solar_common::AiPrivacyConsentScope::LocalOnly,
            );
            b_cld.set_label(if cur.has_valid_ai_consent() {
                t("Bulut + Yerel Onayını Aç", "Enable Cloud + Local Consent")
            } else {
                t(
                    "KVKK Aydınlatmasını Oku ve Onayla",
                    "Review & Accept KVKK Notice",
                )
            });
            b_cld.set_visible(!cur.allows_cloud_ai());
            b_rev.set_sensitive(cur.has_valid_ai_consent());
        })
    };
    sync_privacy_tab();

    {
        let mw = modal.downgrade();
        let sp = sync_privacy_tab.clone();
        let oc = on_state_changed.clone();
        let open_viewer = Rc::new(move || {
            let sp_c = sp.clone();
            let oc_c = oc.clone();
            let mode = if SolarConfig::load().omnibar.has_valid_ai_consent() {
                crate::ai_privacy::ConsentGateMode::ReadOnlyViewer
            } else {
                crate::ai_privacy::ConsentGateMode::FullCard
            };
            crate::ai_privacy::open_ai_privacy_notice_modal(
                mw.upgrade().as_ref(),
                mode,
                Some(Rc::new(move || {
                    sp_c();
                    oc_c();
                })),
            );
        });
        let ov1 = open_viewer.clone();
        btn_view_notice.connect_clicked(move |_| ov1());
        priv_badge_btn.connect_clicked(move |_| open_viewer());
    }
    {
        let sp = sync_privacy_tab.clone();
        let oc = on_state_changed.clone();
        let cl = fluid_cloud.clone();
        btn_local_only.connect_clicked(move |_| {
            if crate::ai_privacy::record_ai_privacy_consent(
                solar_common::AiPrivacyConsentScope::LocalOnly,
            )
            .is_ok()
            {
                sp();
                oc();
                cl.pulse(
                    t(
                        "Yalnızca Yerel (Ollama) gizlilik modu etkinleştirildi",
                        "Local-Only (Ollama) privacy mode enabled",
                    ),
                    FluidCloudTone::Success,
                    false,
                );
            }
        });
    }
    {
        let mw = modal.downgrade();
        let sp = sync_privacy_tab.clone();
        let oc = on_state_changed.clone();
        btn_upgrade_cloud.connect_clicked(move |_| {
            let sp_c = sp.clone();
            let oc_c = oc.clone();
            let mode = if SolarConfig::load().omnibar.has_valid_ai_consent() {
                crate::ai_privacy::ConsentGateMode::UpgradeToCloud
            } else {
                crate::ai_privacy::ConsentGateMode::FullCard
            };
            crate::ai_privacy::open_ai_privacy_notice_modal(
                mw.upgrade().as_ref(),
                mode,
                Some(Rc::new(move || {
                    sp_c();
                    oc_c();
                })),
            );
        });
    }
    {
        let sp = sync_privacy_tab.clone();
        let oc = on_state_changed.clone();
        let cl = fluid_cloud.clone();
        let mw = modal.downgrade();
        btn_revoke_consent.connect_clicked(move |_| {
            if crate::ai_privacy::revoke_ai_privacy_consent().is_ok() {
                sp();
                oc();
                cl.pulse(
                    t(
                        "AI gizlilik onayı geri çekildi · AI erişimi kilitlendi",
                        "AI privacy consent revoked · AI access locked",
                    ),
                    FluidCloudTone::Warning,
                    false,
                );
                if let Some(w) = mw.upgrade() {
                    w.close();
                }
            }
        });
    }
    {
        let st_w = store_rc.clone();
        let sp = sync_privacy_tab.clone();
        let oc = on_state_changed.clone();
        let cl = fluid_cloud.clone();
        btn_wipe_data.connect_clicked(move |_| {
            match crate::ai_privacy::purge_all_local_ai_data(
                Some(&mut *st_w.borrow_mut()),
                false,
            ) {
                Ok(_) => {
                    sp();
                    oc();
                    cl.pulse(
                        t(
                            "Tüm yerel AI verileri (sohbet, beyin, görseller, tarayıcı profili) silindi",
                            "All local AI data (chats, brain, images, browser profile) deleted",
                        ),
                        FluidCloudTone::Info,
                        false,
                    );
                }
                Err(err) => {
                    cl.pulse(&err, FluidCloudTone::Danger, false);
                }
            }
        });
    }
    {
        let sp = sync_privacy_tab.clone();
        let oc = on_state_changed.clone();
        let cl = fluid_cloud.clone();
        btn_wipe_keys.connect_clicked(move |_| {
            let path = crate::blazeai::BlazeAiSecrets::secrets_path();
            crate::mcp_vault::McpVault::purge_everything_default();
            if !path.exists() {
                sp();
                oc();
                cl.pulse(
                    t("Silinecek kayıtlı API anahtarı yok", "No saved API keys to delete"),
                    FluidCloudTone::Info,
                    false,
                );
                return;
            }
            match std::fs::remove_file(&path) {
                Ok(()) => {
                    sp();
                    oc();
                    cl.pulse(
                        t(
                            "Kayıtlı bulut API anahtarları silindi",
                            "Saved cloud API keys deleted",
                        ),
                        FluidCloudTone::Warning,
                        false,
                    );
                }
                Err(err) => {
                    cl.pulse(
                        &format!("{}: {}", t("API anahtarları silinemedi", "Failed to delete API keys"), err),
                        FluidCloudTone::Danger,
                        false,
                    );
                }
            }
        });
    }

    priv_scroll.set_child(Some(&priv_box));
    stack.add_named(&priv_scroll, Some("privacy"));

    // --- TAB 8: OYUNLARDA OTOMATİK ALTYAZI ÇEVİRİ / GAME SUBTITLE AUTO-TRANSLATE ---
    let gsub_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .propagate_natural_width(false)
        .propagate_natural_height(false)
        .vexpand(true)
        .build();
    let gsub_box = GtkBox::new(Orientation::Vertical, 14);
    gsub_box.set_margin_start(22);
    gsub_box.set_margin_end(22);
    gsub_box.set_margin_bottom(22);

    let gsub_intro = Label::new(Some(t(
        "Oyunlardaki altyazıları %100 CPU üzerinde çalışan açık kaynaklı INT8 modellerle (0 MB VRAM, sıfır DLL enjeksiyonu, anti-cheat güvenli Wayland katmanı) anlık olarak seçtiğiniz dile çevirir. Oyun içi hızlı kısayol: Mod+Shift+T.",
        "Translates in-game subtitles live into your chosen language using 100% CPU-only open-source INT8 models (0 MB VRAM, zero DLL injection, anti-cheat-safe Wayland click-through overlay). In-game hotkey: Mod+Shift+T.",
    )));
    gsub_intro.add_css_class("studio-view-sub");
    gsub_intro.set_wrap(true);
    gsub_intro.set_xalign(0.0);
    gsub_box.append(&gsub_intro);

    let sub_cfg0 = cfg0.game_subtitle.sanitized();

    // Card 1: Master Switch
    let gsub_master_card = GtkBox::new(Orientation::Vertical, 10);
    gsub_master_card.add_css_class("studio-card");
    let gsub_master_row = GtkBox::new(Orientation::Horizontal, 12);
    let gsub_master_col = GtkBox::new(Orientation::Vertical, 2);
    gsub_master_col.set_hexpand(true);
    let gsub_master_t = Label::new(Some(t(
        "Oyunlarda Otomatik Altyazı Çeviriyi Etkinleştir",
        "Enable Real-Time Game Subtitle Auto-Translation",
    )));
    gsub_master_t.add_css_class("blazeai-msg-speaker");
    gsub_master_t.set_halign(gtk4::Align::Start);
    let gsub_master_d = Label::new(Some(t(
        "Varsayılan olarak kapalıdır. Yalnızca ekranın altyazı şeridini okur; değişiklik yoksa %0 CPU kullanır.",
        "Off by default. Captures only the subtitle strip and uses 0% CPU when text is static.",
    )));
    gsub_master_d.add_css_class("studio-view-sub");
    gsub_master_d.set_wrap(true);
    gsub_master_d.set_xalign(0.0);
    gsub_master_col.append(&gsub_master_t);
    gsub_master_col.append(&gsub_master_d);
    let gsub_master_sw = Switch::new();
    gsub_master_sw.set_valign(gtk4::Align::Center);
    gsub_master_sw.set_active(sub_cfg0.enabled && cfg0.omnibar.allows_local_ai());
    {
        let on_ch = on_state_changed.clone();
        let cl = fluid_cloud.clone();
        gsub_master_sw.connect_state_set(move |sw, active| {
            if active && !SolarConfig::load().omnibar.allows_local_ai() {
                sw.set_active(false);
                cl.pulse(
                    t(
                        "Önce Gizlilik & KVKK sekmesinden yerel yapay zeka onayını verin",
                        "Enable local AI consent in Privacy & KVKK first",
                    ),
                    FluidCloudTone::Warning,
                    false,
                );
                return glib::Propagation::Stop;
            }
            let _ = SolarConfig::update(|c| c.game_subtitle.enabled = active);
            std::thread::spawn(move || {
                crate::subtitle_translator::ensure_subtitle_daemon_state(active);
            });
            on_ch();
            cl.pulse(
                if active {
                    t(
                        "Oyun altyazı çevirmeni etkinleştirildi (Mod+Shift+T)",
                        "Game subtitle translator enabled (Mod+Shift+T)",
                    )
                } else {
                    t(
                        "Oyun altyazı çevirmeni durduruldu",
                        "Game subtitle translator stopped",
                    )
                },
                FluidCloudTone::Info,
                false,
            );
            glib::Propagation::Proceed
        });
    }
    gsub_master_row.append(&gsub_master_col);
    gsub_master_row.append(&gsub_master_sw);
    gsub_master_card.append(&gsub_master_row);
    gsub_box.append(&gsub_master_card);

    // Card 2: Dual Open-Source Engine Selector (MarianMT Fast Mode vs NLLB-200 Multilingual)
    let gsub_eng_card = GtkBox::new(Orientation::Vertical, 10);
    gsub_eng_card.add_css_class("studio-card");
    let gsub_eng_hdr = Label::new(Some(t(
        "Açık Kaynak Çeviri Motoru Seçimi (%100 CPU · 0 MB VRAM)",
        "Open-Source Translation Engine (100% CPU · 0 MB VRAM)",
    )));
    gsub_eng_hdr.add_css_class("blazeai-msg-speaker");
    gsub_eng_hdr.set_halign(gtk4::Align::Start);
    gsub_eng_card.append(&gsub_eng_hdr);

    let marian_status_lbl = Label::new(Some(t(
        "Durum: Kontrol ediliyor...",
        "Status: Checking...",
    )));
    marian_status_lbl.add_css_class("studio-view-sub");
    marian_status_lbl.set_halign(gtk4::Align::Start);

    let nllb_status_lbl = Label::new(Some(t(
        "Durum: Kontrol ediliyor...",
        "Status: Checking...",
    )));
    nllb_status_lbl.add_css_class("studio-view-sub");
    nllb_status_lbl.set_halign(gtk4::Align::Start);

    {
        let (st_tx, st_rx) =
            std::sync::mpsc::channel::<Result<crate::subtitle_translator::WorkerStatusReport, String>>();
        std::thread::spawn(move || {
            let _ = st_tx.send(crate::subtitle_translator::query_worker_status());
        });
        let m_lbl = marian_status_lbl.clone();
        let n_lbl = nllb_status_lbl.clone();
        glib::timeout_add_local(std::time::Duration::from_millis(80), move || {
            match st_rx.try_recv() {
                Ok(Ok(report)) => {
                    let m_ok = report
                        .engines
                        .get("marian_fast")
                        .map(|e| e.installed)
                        .unwrap_or(false);
                    let n_ok = report
                        .engines
                        .get("nllb_multilingual")
                        .map(|e| e.installed)
                        .unwrap_or(false);
                    m_lbl.set_text(if m_ok {
                        t("Durum: Kurulu ve hazır", "Status: Installed and ready")
                    } else {
                        t("Durum: İndirilebilir (~50 MB)", "Status: Downloadable (~50 MB)")
                    });
                    n_lbl.set_text(if n_ok {
                        t("Durum: Kurulu ve hazır", "Status: Installed and ready")
                    } else {
                        t("Durum: İndirilebilir (~350 MB)", "Status: Downloadable (~350 MB)")
                    });
                    glib::ControlFlow::Break
                }
                Ok(Err(_)) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    m_lbl.set_text(t("Durum: İndirilebilir (~50 MB)", "Status: Downloadable (~50 MB)"));
                    n_lbl.set_text(t("Durum: İndirilebilir (~350 MB)", "Status: Downloadable (~350 MB)"));
                    glib::ControlFlow::Break
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            }
        });
    }

    let marian_select_btn = Button::with_label(if sub_cfg0.engine == SubtitleEngineMode::MarianFast {
        t("Seçili: Hızlı Mod", "Selected: Fast Mode")
    } else {
        t("Hızlı Modu Seç", "Select Fast Mode")
    });
    marian_select_btn.add_css_class(if sub_cfg0.engine == SubtitleEngineMode::MarianFast {
        "studio-accent-btn"
    } else {
        "studio-secondary-btn"
    });
    let nllb_select_btn = Button::with_label(if sub_cfg0.engine == SubtitleEngineMode::NllbMultilingual {
        t("Seçili: Çok Dilli Mod", "Selected: Multilingual Mode")
    } else {
        t("Çok Dilli Modu Seç", "Select Multilingual Mode")
    });
    nllb_select_btn.add_css_class(if sub_cfg0.engine == SubtitleEngineMode::NllbMultilingual {
        "studio-accent-btn"
    } else {
        "studio-secondary-btn"
    });

    let sync_engine_buttons = {
        let mb = marian_select_btn.clone();
        let nb = nllb_select_btn.clone();
        Rc::new(move |eng: SubtitleEngineMode| {
            let is_fast = eng == SubtitleEngineMode::MarianFast;
            mb.set_label(if is_fast {
                t("Seçili: Hızlı Mod", "Selected: Fast Mode")
            } else {
                t("Hızlı Modu Seç", "Select Fast Mode")
            });
            nb.set_label(if !is_fast {
                t("Seçili: Çok Dilli Mod", "Selected: Multilingual Mode")
            } else {
                t("Çok Dilli Modu Seç", "Select Multilingual Mode")
            });
            mb.remove_css_class("studio-accent-btn");
            mb.remove_css_class("studio-secondary-btn");
            mb.add_css_class(if is_fast { "studio-accent-btn" } else { "studio-secondary-btn" });
            nb.remove_css_class("studio-accent-btn");
            nb.remove_css_class("studio-secondary-btn");
            nb.add_css_class(if !is_fast { "studio-accent-btn" } else { "studio-secondary-btn" });
        })
    };

    {
        let sync = sync_engine_buttons.clone();
        let on_ch = on_state_changed.clone();
        marian_select_btn.connect_clicked(move |_| {
            let _ = SolarConfig::update(|c| c.game_subtitle.engine = SubtitleEngineMode::MarianFast);
            sync(SubtitleEngineMode::MarianFast);
            on_ch();
        });
    }
    {
        let sync = sync_engine_buttons.clone();
        let on_ch = on_state_changed.clone();
        nllb_select_btn.connect_clicked(move |_| {
            let _ = SolarConfig::update(|c| {
                c.game_subtitle.engine = SubtitleEngineMode::NllbMultilingual
            });
            sync(SubtitleEngineMode::NllbMultilingual);
            on_ch();
        });
    }

    let gsub_install_bar = ProgressBar::new();
    gsub_install_bar.set_visible(false);
    gsub_install_bar.set_show_text(true);

    let marian_install_btn = Button::with_label(t("Hızlı Modu İndir", "Download Fast Mode"));
    marian_install_btn.add_css_class("studio-secondary-btn");
    let nllb_install_btn = Button::with_label(t("NLLB-200 İndir", "Download NLLB-200"));
    nllb_install_btn.add_css_class("studio-secondary-btn");

    let wire_install_btn = |btn: &Button,
                            engine: SubtitleEngineMode,
                            status_lbl: &Label,
                            other_btn: &Button| {
        let bar = gsub_install_bar.clone();
        let sl = status_lbl.clone();
        let b_self = btn.clone();
        let b_other = other_btn.clone();
        let cl = fluid_cloud.clone();
        btn.connect_clicked(move |_| {
            if !SolarConfig::load().omnibar.allows_local_ai() {
                cl.pulse(
                    t(
                        "Önce Gizlilik & KVKK sekmesinden yerel yapay zeka onayını verin",
                        "Enable local AI consent in Privacy & KVKK first",
                    ),
                    FluidCloudTone::Warning,
                    false,
                );
                return;
            }
            b_self.set_sensitive(false);
            b_other.set_sensitive(false);
            bar.set_visible(true);
            bar.set_fraction(0.05);
            bar.set_text(Some(t("Hazırlanıyor...", "Preparing...")));
            let cur_sub = SolarConfig::load().game_subtitle.sanitized();
            let src = if cur_sub.source_lang == "auto" {
                "en".to_string()
            } else {
                cur_sub.source_lang.clone()
            };
            let tgt = cur_sub.target_lang.clone();
            let (tx, rx) = std::sync::mpsc::channel::<Result<(u8, String), Result<String, String>>>();
            std::thread::spawn(move || {
                let tx_p = tx.clone();
                let res = crate::subtitle_translator::install_translation_engine(
                    engine,
                    &src,
                    &tgt,
                    move |pct, detail| {
                        let _ = tx_p.send(Ok((pct, detail.to_string())));
                    },
                );
                let _ = tx.send(Err(res));
            });
            let bar_c = bar.clone();
            let sl_c = sl.clone();
            let bs_c = b_self.clone();
            let bo_c = b_other.clone();
            let cl_c = cl.clone();
            glib::timeout_add_local(std::time::Duration::from_millis(120), move || {
                loop {
                    match rx.try_recv() {
                        Ok(Ok((pct, detail))) => {
                            bar_c.set_fraction((pct as f64) / 100.0);
                            bar_c.set_text(Some(&format!("{pct}% · {detail}")));
                        }
                        Ok(Err(Ok(done_msg))) => {
                            bar_c.set_fraction(1.0);
                            bar_c.set_text(Some(&done_msg));
                            sl_c.set_text(t("Durum: Kurulu ve hazır", "Status: Installed and ready"));
                            bs_c.set_sensitive(true);
                            bo_c.set_sensitive(true);
                            cl_c.pulse(&done_msg, FluidCloudTone::Info, false);
                            return glib::ControlFlow::Break;
                        }
                        Ok(Err(Err(err_msg))) => {
                            bar_c.set_visible(false);
                            bs_c.set_sensitive(true);
                            bo_c.set_sensitive(true);
                            cl_c.pulse(&err_msg, FluidCloudTone::Danger, false);
                            return glib::ControlFlow::Break;
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => {
                            return glib::ControlFlow::Continue;
                        }
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            bar_c.set_visible(false);
                            bs_c.set_sensitive(true);
                            bo_c.set_sensitive(true);
                            return glib::ControlFlow::Break;
                        }
                    }
                }
            });
        });
    };
    wire_install_btn(
        &marian_install_btn,
        SubtitleEngineMode::MarianFast,
        &marian_status_lbl,
        &nllb_install_btn,
    );
    wire_install_btn(
        &nllb_install_btn,
        SubtitleEngineMode::NllbMultilingual,
        &nllb_status_lbl,
        &marian_install_btn,
    );

    // Row 1: Fast Mode (MarianMT / Opus-MT ~50 MB)
    let marian_row = GtkBox::new(Orientation::Horizontal, 10);
    let marian_col = GtkBox::new(Orientation::Vertical, 2);
    marian_col.set_hexpand(true);
    let marian_t = Label::new(Some(t(
        "Hızlı Mod — MarianMT / Opus-MT INT8 (~50 MB · 15–40 ms)",
        "Fast Mode — MarianMT / Opus-MT INT8 (~50 MB · 15–40 ms)",
    )));
    marian_t.add_css_class("studio-card-title");
    marian_t.set_halign(gtk4::Align::Start);
    let marian_d = Label::new(Some(t(
        "İngilizce -> Türkçe odaklı ultra hafif CTranslate2 INT8 motoru. En düşük gecikme ve en küçük disk alanı.",
        "Ultra-light CTranslate2 INT8 engine focused on EN -> TR. Lowest latency and smallest disk footprint.",
    )));
    marian_d.add_css_class("studio-view-sub");
    marian_d.set_wrap(true);
    marian_d.set_xalign(0.0);
    marian_col.append(&marian_t);
    marian_col.append(&marian_d);
    marian_col.append(&marian_status_lbl);
    let marian_btns = GtkBox::new(Orientation::Horizontal, 6);
    marian_btns.set_valign(gtk4::Align::Center);
    marian_btns.append(&marian_select_btn);
    marian_btns.append(&marian_install_btn);
    marian_row.append(&marian_col);
    marian_row.append(&marian_btns);
    gsub_eng_card.append(&marian_row);

    gsub_eng_card.append(&Separator::new(Orientation::Horizontal));

    // Row 2: Multilingual Mode (NLLB-200 ~350 MB)
    let nllb_row = GtkBox::new(Orientation::Horizontal, 10);
    let nllb_col = GtkBox::new(Orientation::Vertical, 2);
    nllb_col.set_hexpand(true);
    let nllb_t = Label::new(Some(t(
        "Çok Dilli Mod — NLLB-200-distilled-600M INT8 (~350 MB · 45–95 ms)",
        "Multilingual Mode — NLLB-200-distilled-600M INT8 (~350 MB · 45–95 ms)",
    )));
    nllb_t.add_css_class("studio-card-title");
    nllb_t.set_halign(gtk4::Align::Start);
    let nllb_d = Label::new(Some(t(
        "Japonca, Korece, Çince, Rusça, Almanca, Fransızca ve İngilizce dahil 200 dilden doğrudan Türkçeye çeviri.",
        "Direct translation across 200 languages including Japanese, Korean, Chinese, Russian, German, French, and English into Turkish.",
    )));
    nllb_d.add_css_class("studio-view-sub");
    nllb_d.set_wrap(true);
    nllb_d.set_xalign(0.0);
    nllb_col.append(&nllb_t);
    nllb_col.append(&nllb_d);
    nllb_col.append(&nllb_status_lbl);
    let nllb_btns = GtkBox::new(Orientation::Horizontal, 6);
    nllb_btns.set_valign(gtk4::Align::Center);
    nllb_btns.append(&nllb_select_btn);
    nllb_btns.append(&nllb_install_btn);
    nllb_row.append(&nllb_col);
    nllb_row.append(&nllb_btns);
    gsub_eng_card.append(&nllb_row);
    gsub_eng_card.append(&gsub_install_bar);
    gsub_box.append(&gsub_eng_card);

    // Card 3: Language, Placement & Performance Tuning
    let gsub_lang_card = GtkBox::new(Orientation::Vertical, 10);
    gsub_lang_card.add_css_class("studio-card");
    let gsub_lang_hdr = Label::new(Some(t(
        "Dil, Katman Konumu ve Performans",
        "Language, Overlay Placement & Performance",
    )));
    gsub_lang_hdr.add_css_class("blazeai-msg-speaker");
    gsub_lang_hdr.set_halign(gtk4::Align::Start);
    gsub_lang_card.append(&gsub_lang_hdr);

    const SRC_LANGS: [(&str, &str); 9] = [
        ("auto", "Otomatik Algıla / Auto"),
        ("en", "İngilizce (EN)"),
        ("ja", "Japonca (JA)"),
        ("ko", "Korece (KO)"),
        ("zh", "Çince (ZH)"),
        ("de", "Almanca (DE)"),
        ("fr", "Fransızca (FR)"),
        ("es", "İspanyolca (ES)"),
        ("ru", "Rusça (RU)"),
    ];
    const TGT_LANGS: [(&str, &str); 9] = [
        ("tr", "Türkçe (TR)"),
        ("en", "English (EN)"),
        ("de", "Deutsch (DE)"),
        ("fr", "Français (FR)"),
        ("es", "Español (ES)"),
        ("it", "Italiano (IT)"),
        ("ru", "Русский (RU)"),
        ("ja", "日本語 (JA)"),
        ("ko", "한국어 (KO)"),
    ];

    let lang_grid = Grid::new();
    lang_grid.set_row_spacing(10);
    lang_grid.set_column_spacing(14);

    let src_lbl = Label::new(Some(t("Oyun Altyazı Dili (Kaynak)", "Game Subtitle Language (Source)")));
    src_lbl.add_css_class("studio-view-sub");
    src_lbl.set_halign(gtk4::Align::Start);
    src_lbl.set_hexpand(true);
    let src_labels: Vec<&str> = SRC_LANGS.iter().map(|(_, l)| *l).collect();
    let src_dd = DropDown::new(Some(StringList::new(&src_labels)), gtk4::Expression::NONE);
    let src_idx = SRC_LANGS
        .iter()
        .position(|(c, _)| *c == sub_cfg0.source_lang)
        .unwrap_or(0) as u32;
    src_dd.set_selected(src_idx);
    src_dd.connect_selected_notify(move |dd| {
        if let Some((code, _)) = SRC_LANGS.get(dd.selected() as usize) {
            let _ = SolarConfig::update(|c| c.game_subtitle.source_lang = (*code).to_string());
        }
    });
    lang_grid.attach(&src_lbl, 0, 0, 1, 1);
    lang_grid.attach(&src_dd, 1, 0, 1, 1);

    let tgt_lbl = Label::new(Some(t("Çevrilecek Dil (Hedef)", "Target Translation Language")));
    tgt_lbl.add_css_class("studio-view-sub");
    tgt_lbl.set_halign(gtk4::Align::Start);
    tgt_lbl.set_hexpand(true);
    let tgt_labels: Vec<&str> = TGT_LANGS.iter().map(|(_, l)| *l).collect();
    let tgt_dd = DropDown::new(Some(StringList::new(&tgt_labels)), gtk4::Expression::NONE);
    let tgt_idx = TGT_LANGS
        .iter()
        .position(|(c, _)| *c == sub_cfg0.target_lang)
        .unwrap_or(0) as u32;
    tgt_dd.set_selected(tgt_idx);
    tgt_dd.connect_selected_notify(move |dd| {
        if let Some((code, _)) = TGT_LANGS.get(dd.selected() as usize) {
            let _ = SolarConfig::update(|c| c.game_subtitle.target_lang = (*code).to_string());
        }
    });
    lang_grid.attach(&tgt_lbl, 0, 1, 1, 1);
    lang_grid.attach(&tgt_dd, 1, 1, 1, 1);

    let mode_lbl = Label::new(Some(t("Katman Yerleşimi", "Overlay Placement")));
    mode_lbl.add_css_class("studio-view-sub");
    mode_lbl.set_halign(gtk4::Align::Start);
    let mode_dd = DropDown::new(
        Some(StringList::new(&[
            t("Orijinal Altyazının Üstünü Ört", "Cover Original Subtitle"),
            t("Orijinal Altyazının Üstünde Göster", "Show Above Original Subtitle"),
        ])),
        gtk4::Expression::NONE,
    );
    mode_dd.set_selected(if sub_cfg0.overlay_mode == SubtitleOverlayMode::Above {
        1
    } else {
        0
    });
    mode_dd.connect_selected_notify(move |dd| {
        let mode = if dd.selected() == 1 {
            SubtitleOverlayMode::Above
        } else {
            SubtitleOverlayMode::Cover
        };
        let _ = SolarConfig::update(|c| c.game_subtitle.overlay_mode = mode);
    });
    lang_grid.attach(&mode_lbl, 0, 2, 1, 1);
    lang_grid.attach(&mode_dd, 1, 2, 1, 1);

    let reg_lbl = Label::new(Some(t("Altyazı Yakalama Bölgesi", "Subtitle Capture Zone")));
    reg_lbl.add_css_class("studio-view-sub");
    reg_lbl.set_halign(gtk4::Align::Start);
    let reg_dd = DropDown::new(
        Some(StringList::new(&[
            t("Alt Şerit (Varsayılan · %78-%96)", "Bottom Strip (Default · 78%-96%)"),
            t("Geniş Alt Bant (%72-%96)", "Wide Bottom Band (72%-96%)"),
            t("Üst Şerit (%4-%22)", "Top Strip (4%-22%)"),
        ])),
        gtk4::Expression::NONE,
    );
    let reg_idx = if sub_cfg0.capture_region[1] < 0.30 {
        2
    } else if sub_cfg0.capture_region[3] > 0.21 {
        1
    } else {
        0
    };
    reg_dd.set_selected(reg_idx);
    reg_dd.connect_selected_notify(move |dd| {
        let rect = match dd.selected() {
            1 => [0.08, 0.72, 0.84, 0.24],
            2 => [0.12, 0.04, 0.76, 0.18],
            _ => [0.12, 0.78, 0.76, 0.18],
        };
        let _ = SolarConfig::update(|c| c.game_subtitle.capture_region = rect);
    });
    lang_grid.attach(&reg_lbl, 0, 3, 1, 1);
    lang_grid.attach(&reg_dd, 1, 3, 1, 1);

    let font_lbl = Label::new(Some(t("Altyazı Yazı Boyutu (px)", "Subtitle Font Size (px)")));
    font_lbl.add_css_class("studio-view-sub");
    font_lbl.set_halign(gtk4::Align::Start);
    let font_scale = Scale::with_range(Orientation::Horizontal, 16.0, 42.0, 2.0);
    font_scale.set_value(sub_cfg0.font_size_px as f64);
    font_scale.set_draw_value(true);
    font_scale.set_hexpand(true);
    font_scale.connect_value_changed(move |sc| {
        let px = sc.value().round().clamp(14.0, 48.0) as u32;
        let _ = SolarConfig::update(|c| c.game_subtitle.font_size_px = px);
    });
    lang_grid.attach(&font_lbl, 0, 4, 1, 1);
    lang_grid.attach(&font_scale, 1, 4, 1, 1);

    let pause_lbl = Label::new(Some(t(
        "Masaüstünde Otomatik Duraklat (%0 CPU)",
        "Auto-Pause Outside Games (0% Desktop CPU)",
    )));
    pause_lbl.add_css_class("studio-view-sub");
    pause_lbl.set_halign(gtk4::Align::Start);
    let pause_sw = Switch::new();
    pause_sw.set_halign(gtk4::Align::End);
    pause_sw.set_active(sub_cfg0.auto_pause_when_not_gaming);
    pause_sw.connect_state_set(move |_, active| {
        let _ = SolarConfig::update(|c| c.game_subtitle.auto_pause_when_not_gaming = active);
        glib::Propagation::Proceed
    });
    lang_grid.attach(&pause_lbl, 0, 5, 1, 1);
    lang_grid.attach(&pause_sw, 1, 5, 1, 1);

    gsub_lang_card.append(&lang_grid);
    gsub_box.append(&gsub_lang_card);

    // Card 4: Live Translation & Overlay Test
    let gsub_test_card = GtkBox::new(Orientation::Vertical, 10);
    gsub_test_card.add_css_class("studio-card");
    let gsub_test_hdr = Label::new(Some(t(
        "Canlı Çeviri ve Katman Önizleme Testi",
        "Live Translation & Overlay Preview Test",
    )));
    gsub_test_hdr.add_css_class("blazeai-msg-speaker");
    gsub_test_hdr.set_halign(gtk4::Align::Start);
    gsub_test_card.append(&gsub_test_hdr);

    let gsub_test_row = GtkBox::new(Orientation::Horizontal, 8);
    let gsub_test_entry = Entry::new();
    gsub_test_entry.set_hexpand(true);
    gsub_test_entry.set_text("Stay behind me, the ancient gate is opening!");
    let gsub_test_btn = Button::with_label(t("Çevir ve Test Et", "Translate & Test"));
    gsub_test_btn.add_css_class("studio-accent-btn");
    gsub_test_row.append(&gsub_test_entry);
    gsub_test_row.append(&gsub_test_btn);
    gsub_test_card.append(&gsub_test_row);

    let gsub_test_out = Label::new(Some(t(
        "Seçili açık kaynak motorla anlık CPU çeviri süresini ölçün.",
        "Measure live CPU translation latency with your selected open-source engine.",
    )));
    gsub_test_out.add_css_class("studio-view-sub");
    gsub_test_out.set_wrap(true);
    gsub_test_out.set_xalign(0.0);
    gsub_test_card.append(&gsub_test_out);
    gsub_box.append(&gsub_test_card);

    {
        let entry = gsub_test_entry.clone();
        let out_lbl = gsub_test_out.clone();
        let btn = gsub_test_btn.clone();
        gsub_test_btn.connect_clicked(move |_| {
            let sample = entry.text().to_string();
            let sub_cfg = SolarConfig::load().game_subtitle.sanitized();
            btn.set_sensitive(false);
            out_lbl.set_text(t("Çevriliyor...", "Translating..."));
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let res = crate::subtitle_translator::translate_once_cli_test(&sample, &sub_cfg);
                let _ = tx.send((sample, sub_cfg, res));
            });
            let out_c = out_lbl.clone();
            let btn_c = btn.clone();
            glib::timeout_add_local(std::time::Duration::from_millis(80), move || {
                match rx.try_recv() {
                    Ok((sample_s, cfg_s, res)) => {
                        btn_c.set_sensitive(true);
                        match res {
                            Ok(tr) => {
                                let badge = format!(
                                    "{} · {}->{} · {} ms",
                                    if cfg_s.engine == SubtitleEngineMode::NllbMultilingual {
                                        "NLLB-200"
                                    } else {
                                        "Hızlı"
                                    },
                                    tr.detected_source.to_ascii_uppercase(),
                                    cfg_s.target_lang.to_ascii_uppercase(),
                                    tr.latency_ms
                                );
                                out_c.set_text(&format!("{}  [{}]", tr.translated, badge));
                                crate::subtitle_translator::publish_preview_overlay(
                                    &cfg_s,
                                    &sample_s,
                                    &tr.translated,
                                    &badge,
                                );
                            }
                            Err(e) => {
                                out_c.set_text(&format!("{}: {}", t("Hata", "Error"), e));
                            }
                        }
                        glib::ControlFlow::Break
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        btn_c.set_sensitive(true);
                        glib::ControlFlow::Break
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                }
            });
        });
    }

    gsub_scroll.set_child(Some(&gsub_box));
    stack.add_named(&gsub_scroll, Some("game_subtitles"));

    // --- TAB 9: PERİYODİK ÖZET & PROAKTİF / DIGEST & PROACTIVE ---
    let dp_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .propagate_natural_width(false)
        .propagate_natural_height(false)
        .vexpand(true)
        .build();
    let dp_box = GtkBox::new(Orientation::Vertical, 12);
    dp_box.set_margin_start(22);
    dp_box.set_margin_end(22);
    dp_box.set_margin_bottom(22);

    let dp_cfg0 = SolarConfig::load();
    let dp_sub = Label::new(Some(t(
        "Gmail, Takvim (.ics) ve LinkedIn bildirimlerinden periyodik salt-okunur özetler üretin; FireBond ile telefona gönderin ve proaktif başlangıç selamlamasını yönetin.",
        "Generate periodic read-only digests from Gmail, Calendar (.ics), and LinkedIn notifications; push over encrypted FireBond to your phone and tune proactive startup greetings.",
    )));
    dp_sub.add_css_class("studio-view-sub");
    dp_sub.set_wrap(true);
    dp_sub.set_xalign(0.0);
    dp_sub.set_halign(gtk4::Align::Start);
    dp_box.append(&dp_sub);

    // Card A: Periodic AI Digest
    let dig_card = GtkBox::new(Orientation::Vertical, 10);
    dig_card.add_css_class("studio-card");
    let dig_hdr = Label::new(Some(t(
        "Periyodik AI Özet (Gmail / Takvim / LinkedIn)",
        "Periodic AI Digest (Gmail / Calendar / LinkedIn)",
    )));
    dig_hdr.add_css_class("studio-card-title");
    dig_hdr.set_halign(gtk4::Align::Start);
    dig_card.append(&dig_hdr);

    let dig_grid = Grid::new();
    dig_grid.set_column_spacing(14);
    dig_grid.set_row_spacing(10);

    let dig_en_lbl = Label::new(Some(t(
        "Periyodik Özet Arka Plan Döngüsü (Varsayılan: Kapalı)",
        "Periodic Digest Background Loop (Default: Off)",
    )));
    dig_en_lbl.add_css_class("studio-view-sub");
    dig_en_lbl.set_halign(gtk4::Align::Start);
    dig_en_lbl.set_hexpand(true);
    let dig_en_sw = Switch::new();
    dig_en_sw.set_halign(gtk4::Align::End);
    dig_en_sw.set_active(dp_cfg0.omnibar.ai_digest.enabled);
    {
        let cl = fluid_cloud.clone();
        dig_en_sw.connect_state_set(move |_, active| {
            let cur = SolarConfig::load();
            if active && !cur.omnibar.allows_local_ai() {
                cl.pulse(
                    t(
                        "Önce Gizlilik & KVKK sekmesinden Yerel Yapay Zeka onayını açın",
                        "Enable KVKK Local AI consent in Privacy tab first",
                    ),
                    FluidCloudTone::Warning,
                    false,
                );
            }
            let _ = SolarConfig::update(|c| c.omnibar.ai_digest.enabled = active);
            glib::Propagation::Proceed
        });
    }
    dig_grid.attach(&dig_en_lbl, 0, 0, 1, 1);
    dig_grid.attach(&dig_en_sw, 1, 0, 1, 1);

    let intv_lbl = Label::new(Some(t("Raporlama Aralığı", "Report Interval")));
    intv_lbl.add_css_class("studio-view-sub");
    intv_lbl.set_halign(gtk4::Align::Start);
    let intv_dd = DropDown::new(
        Some(StringList::new(&[
            t("Saatte 1 (1 saat)", "Hourly (1h)"),
            t("4 Saatte 1 (4 saat)", "Every 4 Hours (4h)"),
            t("Günde 1 (24 saat)", "Daily (24h)"),
        ])),
        gtk4::Expression::NONE,
    );
    intv_dd.set_selected(match dp_cfg0.omnibar.ai_digest.interval {
        AiDigestInterval::Hourly => 0,
        AiDigestInterval::EveryFourHours => 1,
        AiDigestInterval::Daily => 2,
    });
    intv_dd.connect_selected_notify(|dd| {
        let val = match dd.selected() {
            1 => AiDigestInterval::EveryFourHours,
            2 => AiDigestInterval::Daily,
            _ => AiDigestInterval::Hourly,
        };
        let _ = SolarConfig::update(|c| c.omnibar.ai_digest.interval = val);
    });
    dig_grid.attach(&intv_lbl, 0, 1, 1, 1);
    dig_grid.attach(&intv_dd, 1, 1, 1, 1);

    let notify_lbl = Label::new(Some(t(
        "Masaüstü Bildirimi Göster",
        "Show Desktop Notification",
    )));
    notify_lbl.add_css_class("studio-view-sub");
    notify_lbl.set_halign(gtk4::Align::Start);
    let notify_sw = Switch::new();
    notify_sw.set_halign(gtk4::Align::End);
    notify_sw.set_active(dp_cfg0.omnibar.ai_digest.desktop_notify);
    notify_sw.connect_state_set(|_, active| {
        let _ = SolarConfig::update(|c| c.omnibar.ai_digest.desktop_notify = active);
        glib::Propagation::Proceed
    });
    dig_grid.attach(&notify_lbl, 0, 2, 1, 1);
    dig_grid.attach(&notify_sw, 1, 2, 1, 1);

    let fb_push_lbl = Label::new(Some(t(
        "FireBond ile Eşli Telefona İlet (Şifreli)",
        "Push to Paired Phone over FireBond (Encrypted)",
    )));
    fb_push_lbl.add_css_class("studio-view-sub");
    fb_push_lbl.set_halign(gtk4::Align::Start);
    let fb_push_sw = Switch::new();
    fb_push_sw.set_halign(gtk4::Align::End);
    fb_push_sw.set_active(dp_cfg0.omnibar.ai_digest.push_to_firebond);
    fb_push_sw.connect_state_set(|_, active| {
        let _ = SolarConfig::update(|c| c.omnibar.ai_digest.push_to_firebond = active);
        glib::Propagation::Proceed
    });
    dig_grid.attach(&fb_push_lbl, 0, 3, 1, 1);
    dig_grid.attach(&fb_push_sw, 1, 3, 1, 1);

    // Paired FireBond peer selector
    let peer_lbl = Label::new(Some(t("Hedef FireBond Eşleşmesi", "Target FireBond Peer")));
    peer_lbl.add_css_class("studio-view-sub");
    peer_lbl.set_halign(gtk4::Align::Start);
    let mut peer_ids: Vec<String> = vec![String::new()];
    let mut peer_labels: Vec<String> =
        vec![t("Tüm Güvenilir Eşler", "All Trusted Peers").to_string()];
    let ts_path = blaze_firebond::protocol::trust_store_path();
    if ts_path.exists() {
        if let Ok(ts) = blaze_firebond::protocol::TrustStore::load_or_create_at(&ts_path, "blazeos")
        {
            for p in ts.peers.values().filter(|p| !p.revoked) {
                peer_ids.push(p.peer_id.clone());
                peer_labels.push(format!("{} ({})", p.display_name, p.peer_id));
            }
        }
    }
    let peer_label_refs: Vec<&str> = peer_labels.iter().map(String::as_str).collect();
    let peer_dd = DropDown::new(
        Some(StringList::new(&peer_label_refs)),
        gtk4::Expression::NONE,
    );
    let cur_peer_idx = peer_ids
        .iter()
        .position(|id| id == dp_cfg0.omnibar.ai_digest.target_firebond_peer_id.trim())
        .unwrap_or(0) as u32;
    peer_dd.set_selected(cur_peer_idx);
    {
        let peer_ids_c = peer_ids.clone();
        peer_dd.connect_selected_notify(move |dd| {
            let idx = dd.selected() as usize;
            let chosen = peer_ids_c.get(idx).cloned().unwrap_or_default();
            let _ = SolarConfig::update(|c| c.omnibar.ai_digest.target_firebond_peer_id = chosen);
        });
    }
    dig_grid.attach(&peer_lbl, 0, 4, 1, 1);
    dig_grid.attach(&peer_dd, 1, 4, 1, 1);
    dig_card.append(&dig_grid);

    // Sources checkboxes
    let src_row = GtkBox::new(Orientation::Horizontal, 14);
    let chk_gmail = CheckButton::with_label(t("Gmail (Salt-Okunur)", "Gmail (Read-Only)"));
    chk_gmail.set_active(dp_cfg0.omnibar.ai_digest.gmail_enabled);
    chk_gmail.connect_toggled(|c| {
        let on = c.is_active();
        let _ = SolarConfig::update(|cfg| cfg.omnibar.ai_digest.gmail_enabled = on);
    });
    let chk_cal = CheckButton::with_label(t("Takvim (.ics / CalDAV)", "Calendar (.ics / CalDAV)"));
    chk_cal.set_active(dp_cfg0.omnibar.ai_digest.calendar_enabled);
    chk_cal.connect_toggled(|c| {
        let on = c.is_active();
        let _ = SolarConfig::update(|cfg| cfg.omnibar.ai_digest.calendar_enabled = on);
    });
    let chk_li = CheckButton::with_label(t("LinkedIn Bildirimleri", "LinkedIn Notifications"));
    chk_li.set_active(dp_cfg0.omnibar.ai_digest.linkedin_enabled);
    chk_li.connect_toggled(|c| {
        let on = c.is_active();
        let _ = SolarConfig::update(|cfg| cfg.omnibar.ai_digest.linkedin_enabled = on);
    });
    src_row.append(&chk_gmail);
    src_row.append(&chk_cal);
    src_row.append(&chk_li);
    dig_card.append(&src_row);

    // .ics URL row
    let ics_row = GtkBox::new(Orientation::Horizontal, 8);
    let ics_entry = Entry::builder()
        .placeholder_text("https://calendar.example.com/private/basic.ics")
        .hexpand(true)
        .build();
    ics_entry.set_text(&dp_cfg0.omnibar.ai_digest.calendar_ics_url);
    let ics_save_btn = Button::with_label(t(".ics Kaydet", "Save .ics"));
    ics_save_btn.add_css_class("studio-secondary-btn");
    let dig_status_lbl = Label::new(Some(""));
    dig_status_lbl.add_css_class("studio-kbd-hint");
    dig_status_lbl.set_wrap(true);
    dig_status_lbl.set_xalign(0.0);
    dig_status_lbl.set_halign(gtk4::Align::Start);
    {
        let ie = ics_entry.clone();
        let ds = dig_status_lbl.clone();
        ics_save_btn.connect_clicked(move |_| {
            let raw = ie.text().trim().to_string();
            if raw.is_empty() {
                let _ = SolarConfig::update(|c| c.omnibar.ai_digest.calendar_ics_url.clear());
                ds.set_text(t("Takvim .ics URL temizlendi.", "Calendar .ics URL cleared."));
                return;
            }
            match crate::ai_digest::validate_outbound_feed_url(&raw) {
                Ok(clean) => {
                    let _ = SolarConfig::update(|c| c.omnibar.ai_digest.calendar_ics_url = clean);
                    ds.set_text(t("Takvim .ics URL kaydedildi.", "Calendar .ics URL saved."));
                }
                Err(e) => {
                    ds.set_text(&format!("{}: {}", t("Geçersiz URL", "Invalid URL"), e));
                }
            }
        });
    }
    ics_row.append(&ics_entry);
    ics_row.append(&ics_save_btn);
    dig_card.append(&ics_row);

    let dig_btn_row = GtkBox::new(Orientation::Horizontal, 8);
    let run_dig_btn = Button::with_label(t("Şimdi Özet Oluştur", "Run Digest Now"));
    run_dig_btn.add_css_class("studio-accent-btn");
    let open_fb_btn = Button::with_label(t("FireBond Uygulamasını Aç", "Open FireBond App"));
    open_fb_btn.add_css_class("studio-secondary-btn");
    dig_btn_row.append(&run_dig_btn);
    dig_btn_row.append(&open_fb_btn);
    dig_card.append(&dig_btn_row);
    dig_card.append(&dig_status_lbl);

    let dig_hist_hdr = Label::new(Some(t("Son Özet Kayıtları", "Recent Digests")));
    dig_hist_hdr.add_css_class("studio-view-sub");
    dig_hist_hdr.set_halign(gtk4::Align::Start);
    dig_card.append(&dig_hist_hdr);
    let dig_hist_box = GtkBox::new(Orientation::Vertical, 4);
    let refresh_dig_hist: Rc<dyn Fn()> = {
        let hb = dig_hist_box.clone();
        Rc::new(move || {
            while let Some(ch) = hb.first_child() {
                hb.remove(&ch);
            }
            let entries = crate::ai_digest::load_digest_history();
            if entries.is_empty() {
                let emp = Label::new(Some(t(
                    "Henüz oluşturulmuş özet yok.",
                    "No digests generated yet.",
                )));
                emp.add_css_class("studio-kbd-hint");
                emp.set_halign(gtk4::Align::Start);
                hb.append(&emp);
            } else {
                for h in entries.iter().take(5) {
                    let row_lbl = Label::new(Some(&format!(
                        "{} · {} ({} {}, FireBond: {})",
                        h.generated_at_rfc3339,
                        h.title,
                        h.item_count,
                        t("öğe", "items"),
                        h.firebond_outcomes
                            .iter()
                            .filter(|o| o.delivered)
                            .count()
                    )));
                    row_lbl.add_css_class("studio-kbd-hint");
                    row_lbl.set_wrap(true);
                    row_lbl.set_xalign(0.0);
                    row_lbl.set_halign(gtk4::Align::Start);
                    hb.append(&row_lbl);
                }
            }
        })
    };
    refresh_dig_hist();
    dig_card.append(&dig_hist_box);

    {
        let st_c = dig_status_lbl.clone();
        let cl_c = fluid_cloud.clone();
        let ref_c = refresh_dig_hist.clone();
        let btn_c = run_dig_btn.clone();
        run_dig_btn.connect_clicked(move |_| {
            btn_c.set_sensitive(false);
            st_c.set_text(t("Özet hazırlanıyor...", "Preparing digest..."));
            let (tx, rx) =
                async_channel::unbounded::<Result<crate::ai_digest::DigestRunOutcome, String>>();
            std::thread::spawn(move || {
                let cfg = SolarConfig::load();
                let res = crate::ai_digest::run_digest_once(&cfg, true);
                let _ = tx.send_blocking(res);
            });
            let st_c2 = st_c.clone();
            let cl_c2 = cl_c.clone();
            let ref_c2 = ref_c.clone();
            let btn_c2 = btn_c.clone();
            glib::spawn_future_local(async move {
                if let Ok(res) = rx.recv().await {
                    btn_c2.set_sensitive(true);
                    match res {
                        Ok(out) => {
                            let preview: String =
                                out.entry.summary.chars().take(180).collect();
                            st_c2.set_text(&format!(
                                "{} ({} {}): {}",
                                out.entry.digest_id,
                                out.entry.item_count,
                                t("öğe", "items"),
                                preview
                            ));
                            ref_c2();
                            cl_c2.pulse(
                                t("AI Özet oluşturuldu", "AI Digest created"),
                                FluidCloudTone::Success,
                                false,
                            );
                        }
                        Err(e) => {
                            st_c2.set_text(&e);
                            cl_c2.pulse(&e, FluidCloudTone::Warning, false);
                        }
                    }
                }
            });
        });
    }
    open_fb_btn.connect_clicked(|_| {
        if let Ok(exe) = std::env::current_exe() {
            let _ = Command::new(exe).arg("firebond-gui").spawn();
        }
    });
    dp_box.append(&dig_card);

    // Card B: Proactive Startup Greeting
    let pro_card = GtkBox::new(Orientation::Vertical, 10);
    pro_card.add_css_class("studio-card");
    let pro_hdr = Label::new(Some(t(
        "Proaktif Başlangıç Mesajı (Sistem Açılışında Sıcak Kontrol)",
        "Proactive Startup Greeting (Context-Aware Boot Check-in)",
    )));
    pro_hdr.add_css_class("studio-card-title");
    pro_hdr.set_halign(gtk4::Align::Start);
    pro_card.append(&pro_hdr);

    let pro_grid = Grid::new();
    pro_grid.set_column_spacing(14);
    pro_grid.set_row_spacing(10);

    let pro_en_lbl = Label::new(Some(t(
        "Proaktif Açılış Mesajı (Varsayılan: Kapalı)",
        "Proactive Boot Greeting (Default: Off)",
    )));
    pro_en_lbl.add_css_class("studio-view-sub");
    pro_en_lbl.set_halign(gtk4::Align::Start);
    pro_en_lbl.set_hexpand(true);
    let pro_en_sw = Switch::new();
    pro_en_sw.set_halign(gtk4::Align::End);
    pro_en_sw.set_active(dp_cfg0.omnibar.proactive_ai.enabled);
    pro_en_sw.connect_state_set(|_, active| {
        let _ = SolarConfig::update(|c| c.omnibar.proactive_ai.enabled = active);
        glib::Propagation::Proceed
    });
    pro_grid.attach(&pro_en_lbl, 0, 0, 1, 1);
    pro_grid.attach(&pro_en_sw, 1, 0, 1, 1);

    let delay_lbl = Label::new(Some(t("Açılış Gecikmesi (sn, 15-45)", "Boot Delay (sec, 15-45)")));
    delay_lbl.add_css_class("studio-view-sub");
    delay_lbl.set_halign(gtk4::Align::Start);
    let delay_spin = SpinButton::with_range(15.0, 45.0, 1.0);
    delay_spin.set_value(dp_cfg0.omnibar.proactive_ai.effective_delay_secs() as f64);
    delay_spin.connect_value_changed(|sb| {
        let v = sb.value().round().clamp(15.0, 45.0) as u32;
        let _ = SolarConfig::update(|c| c.omnibar.proactive_ai.delay_secs = v);
    });
    pro_grid.attach(&delay_lbl, 0, 1, 1, 1);
    pro_grid.attach(&delay_spin, 1, 1, 1, 1);

    let qs_lbl = Label::new(Some(t("Sessiz Saat Başlangıcı (0-23)", "Quiet Hours Start (0-23)")));
    qs_lbl.add_css_class("studio-view-sub");
    qs_lbl.set_halign(gtk4::Align::Start);
    let qs_spin = SpinButton::with_range(0.0, 23.0, 1.0);
    qs_spin.set_value(dp_cfg0.omnibar.proactive_ai.effective_quiet_start_hour() as f64);
    qs_spin.connect_value_changed(|sb| {
        let v = sb.value().round().clamp(0.0, 23.0) as u8;
        let _ = SolarConfig::update(|c| c.omnibar.proactive_ai.quiet_start_hour = v);
    });
    pro_grid.attach(&qs_lbl, 0, 2, 1, 1);
    pro_grid.attach(&qs_spin, 1, 2, 1, 1);

    let qe_lbl = Label::new(Some(t("Sessiz Saat Bitişi (0-23)", "Quiet Hours End (0-23)")));
    qe_lbl.add_css_class("studio-view-sub");
    qe_lbl.set_halign(gtk4::Align::Start);
    let qe_spin = SpinButton::with_range(0.0, 23.0, 1.0);
    qe_spin.set_value(dp_cfg0.omnibar.proactive_ai.effective_quiet_end_hour() as f64);
    qe_spin.connect_value_changed(|sb| {
        let v = sb.value().round().clamp(0.0, 23.0) as u8;
        let _ = SolarConfig::update(|c| c.omnibar.proactive_ai.quiet_end_hour = v);
    });
    pro_grid.attach(&qe_lbl, 0, 3, 1, 1);
    pro_grid.attach(&qe_spin, 1, 3, 1, 1);

    let cd_lbl = Label::new(Some(t(
        "Minimum Bekleme Süresi (saat, 1-72)",
        "Minimum Cooldown (hours, 1-72)",
    )));
    cd_lbl.add_css_class("studio-view-sub");
    cd_lbl.set_halign(gtk4::Align::Start);
    let cd_spin = SpinButton::with_range(1.0, 72.0, 1.0);
    cd_spin.set_value(dp_cfg0.omnibar.proactive_ai.effective_min_cooldown_hours() as f64);
    cd_spin.connect_value_changed(|sb| {
        let v = sb.value().round().clamp(1.0, 72.0) as u8;
        let _ = SolarConfig::update(|c| c.omnibar.proactive_ai.min_cooldown_hours = v);
    });
    pro_grid.attach(&cd_lbl, 0, 4, 1, 1);
    pro_grid.attach(&cd_spin, 1, 4, 1, 1);

    let humor_lbl = Label::new(Some(t(
        "Karaktere Uygun Geliştirici Mizahı",
        "Character-Appropriate Developer Humor",
    )));
    humor_lbl.add_css_class("studio-view-sub");
    humor_lbl.set_halign(gtk4::Align::Start);
    let humor_sw = Switch::new();
    humor_sw.set_halign(gtk4::Align::End);
    humor_sw.set_active(dp_cfg0.omnibar.proactive_ai.humor_enabled);
    humor_sw.connect_state_set(|_, active| {
        let _ = SolarConfig::update(|c| c.omnibar.proactive_ai.humor_enabled = active);
        glib::Propagation::Proceed
    });
    pro_grid.attach(&humor_lbl, 0, 5, 1, 1);
    pro_grid.attach(&humor_sw, 1, 5, 1, 1);
    pro_card.append(&pro_grid);

    let test_pro_btn = Button::with_label(t(
        "Proaktif Mesajı Test Et",
        "Test Proactive Greeting",
    ));
    test_pro_btn.add_css_class("studio-accent-btn");
    test_pro_btn.set_halign(gtk4::Align::Start);
    let pro_status_lbl = Label::new(Some(""));
    pro_status_lbl.add_css_class("studio-kbd-hint");
    pro_status_lbl.set_wrap(true);
    pro_status_lbl.set_xalign(0.0);
    pro_status_lbl.set_halign(gtk4::Align::Start);
    {
        let ps = pro_status_lbl.clone();
        let cl = fluid_cloud.clone();
        let bt = test_pro_btn.clone();
        test_pro_btn.connect_clicked(move |_| {
            bt.set_sensitive(false);
            ps.set_text(t("Proaktif selamlama üretiliyor...", "Generating proactive greeting..."));
            let (tx, rx) =
                async_channel::unbounded::<Result<crate::proactive_ai::ProactiveOutcome, String>>();
            std::thread::spawn(move || {
                let res = crate::proactive_ai::run_proactive_once(true);
                let _ = tx.send_blocking(res);
            });
            let ps2 = ps.clone();
            let cl2 = cl.clone();
            let bt2 = bt.clone();
            glib::spawn_future_local(async move {
                if let Ok(res) = rx.recv().await {
                    bt2.set_sensitive(true);
                    match res {
                        Ok(out) => {
                            ps2.set_text(&format!("[{}] {}", out.session_id, out.message));
                            cl2.pulse(
                                t("Proaktif mesaj gönderildi", "Proactive greeting sent"),
                                FluidCloudTone::Success,
                                false,
                            );
                        }
                        Err(e) => {
                            ps2.set_text(&e);
                            cl2.pulse(&e, FluidCloudTone::Warning, false);
                        }
                    }
                }
            });
        });
    }
    pro_card.append(&test_pro_btn);
    pro_card.append(&pro_status_lbl);
    dp_box.append(&pro_card);

    dp_scroll.set_child(Some(&dp_box));
    stack.add_named(&dp_scroll, Some("digest_proactive"));

    // Wire left rail buttons
    let tab_defs: [(&'static str, &'static str, &'static [&'static str]); 10] = [
        ("general", t("Genel", "General"), &["emblem-system-symbolic"]),
        (
            "privacy",
            t("Gizlilik & KVKK", "Privacy & KVKK"),
            &["security-high-symbolic", "dialog-information-symbolic"],
        ),
        (
            "subagents",
            t("Alt Ajanlar & Beyinler", "Subagents & Brains"),
            &["network-workgroup-symbolic", "system-run-symbolic"],
        ),
        (
            "cyber",
            t("Siber Güvenlik", "Cyber Security"),
            &["security-high-symbolic", "utilities-terminal-symbolic"],
        ),
        ("voice", t("Ses & Beyin", "Voice & Brain"), &["audio-speakers-symbolic"]),
        (
            "game_subtitles",
            t("Oyunlarda Altyazı Çeviri", "Game Subtitles"),
            &["applications-games-symbolic", "preferences-desktop-locale-symbolic"],
        ),
        (
            "digest_proactive",
            t("Özet & Proaktif", "Digest & Proactive"),
            &["mail-unread-symbolic", "network-transmit-receive-symbolic"],
        ),
        ("memory", t("Hafıza & Kurallar", "Memory & Rules"), &["document-edit-symbolic"]),
        ("browser", t("Tarayıcı", "Browser"), &["web-browser-symbolic"]),
        ("shortcuts", t("Kısayollar", "Shortcuts"), &["input-keyboard-symbolic"]),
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

static MANAGED_LLAMA_SERVER: OnceLock<Mutex<Option<Child>>> = OnceLock::new();

fn managed_llama_server_slot() -> &'static Mutex<Option<Child>> {
    MANAGED_LLAMA_SERVER.get_or_init(|| Mutex::new(None))
}

/// Terminates and reaps any managed `llama-server` child process started from Studio Cyber Settings.
pub fn stop_managed_llama_server_if_running() {
    if let Ok(mut guard) = managed_llama_server_slot().lock() {
        if let Some(mut child) = guard.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

pub(crate) fn is_executable_binary_file(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
        .unwrap_or(false)
}

pub(crate) fn find_llama_server_binary_in(dirs: &[PathBuf]) -> Option<PathBuf> {
    for dir in dirs {
        let cand = dir.join("llama-server");
        if is_executable_binary_file(&cand) {
            return Some(cand);
        }
    }
    None
}

fn find_llama_server_binary() -> Option<PathBuf> {
    for fixed in ["/usr/bin/llama-server", "/usr/local/bin/llama-server"] {
        let p = PathBuf::from(fixed);
        if is_executable_binary_file(&p) {
            return Some(p);
        }
    }
    if let Some(path_env) = std::env::var_os("PATH") {
        let dirs: Vec<PathBuf> = std::env::split_paths(&path_env).collect();
        return find_llama_server_binary_in(&dirs);
    }
    None
}

pub(crate) fn ovmf_vars_filter_suffixes() -> &'static [&'static str] {
    &["fd", "qcow2"]
}

pub(crate) fn build_managed_llama_server_args(
    preset: &str,
    port: u16,
    profile: CyberExecutionProfile,
) -> Vec<String> {
    let models_max = match profile {
        CyberExecutionProfile::SequentialColdSwap
        | CyberExecutionProfile::SingleModelFallback => "1",
        CyberExecutionProfile::HotDualVram8Gb => "2",
    };
    vec![
        "--models-preset".to_string(),
        preset.to_string(),
        "--models-max".to_string(),
        models_max.to_string(),
        "--lora-init-without-apply".to_string(),
        "--host".to_string(),
        "127.0.0.1".to_string(),
        "--port".to_string(),
        port.to_string(),
    ]
}

fn parse_loopback_port_from_url(url: &str) -> u16 {
    let trimmed = url.trim();
    let after_scheme = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .unwrap_or(trimmed);
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("");
    if let Some(rest_v6) = authority.strip_prefix('[') {
        if let Some((_, after_bracket)) = rest_v6.split_once(']') {
            if let Some(port_s) = after_bracket.strip_prefix(':') {
                if let Ok(p) = port_s.parse::<u16>() {
                    if p > 0 {
                        return p;
                    }
                }
            }
        }
        return 8081;
    }
    if let Some((_, port_s)) = authority.rsplit_once(':') {
        if let Ok(p) = port_s.parse::<u16>() {
            if p > 0 {
                return p;
            }
        }
    }
    8081
}

fn discover_default_live_iso_path() -> Option<PathBuf> {
    if let Some(env_iso) = std::env::var_os("BLAZE_E2E_ISO") {
        let p = PathBuf::from(env_iso);
        if p.is_file() {
            return Some(p);
        }
    }
    let mut search_dirs: Vec<PathBuf> = Vec::new();
    for env_key in ["BLAZEFEDORA_ROOT", "SOLAR_REPO_ROOT"] {
        if let Some(val) = std::env::var_os(env_key) {
            search_dirs.push(PathBuf::from(val));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        for anc in cwd.ancestors().take(5) {
            search_dirs.push(anc.to_path_buf());
        }
    }
    for dir in search_dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for ent in entries.flatten() {
            let p = ent.path();
            let name = ent.file_name().to_string_lossy().to_string();
            if name.starts_with("Blaze-SolarEvolution")
                && name.ends_with(".iso")
                && p.is_file()
            {
                return Some(p);
            }
        }
    }
    None
}

fn is_managed_llama_running() -> bool {
    let Ok(mut guard) = managed_llama_server_slot().lock() else {
        return false;
    };
    if let Some(ref mut child) = *guard {
        match child.try_wait() {
            Ok(None) => return true,
            Ok(Some(_)) | Err(_) => {
                *guard = None;
            }
        }
    }
    false
}

fn format_cyber_traces_summary(dir: &Path) -> String {
    let main_log = dir.join("traces.jsonl");
    let rot_log = dir.join("traces.jsonl.1");
    let mut count = 0usize;
    let mut bytes = 0u64;
    for path in [&main_log, &rot_log] {
        if let Ok(meta) = std::fs::metadata(path) {
            bytes += meta.len();
        }
        if let Ok(txt) = std::fs::read_to_string(path) {
            count += txt.lines().filter(|l| !l.trim().is_empty()).count();
        }
    }
    if ui_lang().is_en() {
        format!("{} trace records ({} KiB)", count, bytes / 1024)
    } else {
        format!("{} iz kaydı ({} KiB)", count, bytes / 1024)
    }
}

fn build_cyber_settings_tab(
    modal: &Window,
    fluid_cloud: FluidCloud,
    on_state_changed: Rc<dyn Fn()>,
) -> ScrolledWindow {
    let cyber_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .propagate_natural_width(false)
        .propagate_natural_height(false)
        .vexpand(true)
        .build();
    let cyber_box = GtkBox::new(Orientation::Vertical, 14);
    cyber_box.set_margin_start(22);
    cyber_box.set_margin_end(22);
    cyber_box.set_margin_bottom(22);

    let cfg0 = SolarConfig::load();
    let c_cfg0 = cfg0.omnibar.cyber_security.clone();

    let intro = Label::new(Some(t(
        "Yetkili BlazeOS öz-denetimi için Yerel Multi-LoRA + Çevrimdışı QEMU + Rust Kanıt Kapısı motoru. Etkinleştirildiğinde Stüdyo sohbet botu modundan çıkar; bulut LLM'lere veri gönderimi engellenir ve yalnızca Persephone, Stolas ile Köz kullanılabilir.",
        "Local Multi-LoRA + Offline QEMU + Rust Evidence Gate engine for authorized BlazeOS self-auditing. When active, Studio leaves chatbot mode, blocks cloud LLM egress, and locks the roster to Persephone, Stolas, and Köz.",
    )));
    intro.add_css_class("studio-view-sub");
    intro.set_wrap(true);
    intro.set_xalign(0.0);
    cyber_box.append(&intro);

    // 1. Master Switch, Local-Only Lock & Scope/Profile Card
    let master_card = GtkBox::new(Orientation::Vertical, 10);
    master_card.add_css_class("studio-card");

    let master_row = GtkBox::new(Orientation::Horizontal, 12);
    let master_col = GtkBox::new(Orientation::Vertical, 2);
    master_col.set_hexpand(true);
    let master_t = Label::new(Some(t(
        "Siber Güvenlik Modu (Blaze CyberCore)",
        "Cyber Security Mode (Blaze CyberCore)",
    )));
    master_t.add_css_class("studio-card-title");
    master_t.set_halign(gtk4::Align::Start);
    let master_d = Label::new(Some(t(
        "Açıldığında Stüdyo üstünde kalıcı uyarı şeridi gösterilir; host dosya yazma ve komutları Turbo/Oto modda dahi açık onay gerektirir.",
        "Displays a persistent Studio warning banner and forces explicit host-approval even when Auto/Turbo permission mode is active.",
    )));
    master_d.add_css_class("studio-view-sub");
    master_d.set_wrap(true);
    master_d.set_xalign(0.0);
    master_col.append(&master_t);
    master_col.append(&master_d);

    let master_sw = Switch::new();
    master_sw.set_valign(gtk4::Align::Center);
    master_sw.set_active(c_cfg0.enabled && cfg0.omnibar.allows_local_ai());
    master_row.append(&master_col);
    master_row.append(&master_sw);
    master_card.append(&master_row);

    let lock_row = GtkBox::new(Orientation::Horizontal, 8);
    let local_lock_lbl = Label::new(None);
    local_lock_lbl.add_css_class("studio-kbd-hint");
    local_lock_lbl.set_hexpand(true);
    local_lock_lbl.set_wrap(true);
    local_lock_lbl.set_xalign(0.0);
    let switch_local_ollama_btn = Button::with_label(t(
        "Yerel Ollama'ya Geç (127.0.0.1)",
        "Switch to Local Ollama (127.0.0.1)",
    ));
    switch_local_ollama_btn.add_css_class("studio-secondary-btn");
    lock_row.append(&local_lock_lbl);
    lock_row.append(&switch_local_ollama_btn);
    master_card.append(&lock_row);

    let sync_local_lock_ui: Rc<dyn Fn()> = {
        let lbl = local_lock_lbl.clone();
        let sw_btn = switch_local_ollama_btn.clone();
        Rc::new(move || {
            let cur = SolarConfig::load();
            let eff_url = cur.omnibar.effective_ai_base_url();
            match ensure_cyber_local_llm_only(cur.omnibar.ai_provider, &eff_url) {
                Ok(()) => {
                    lbl.set_text(&format!(
                        "{}: {} ({})",
                        t("Yerel LLM Kilidi Hazır", "Local LLM Lock Ready"),
                        provider_display_name(cur.omnibar.ai_provider),
                        eff_url
                    ));
                    sw_btn.set_visible(false);
                }
                Err(_) => {
                    lbl.set_text(&format!(
                        "{}: {} ({})",
                        t(
                            "Uyarı: Aktif Stüdyo sağlayıcısı bulut/uzak — Siber Mod yerel loopback gerektirir",
                            "Warning: Active Studio provider is cloud/remote — Cyber Mode requires local loopback",
                        ),
                        provider_display_name(cur.omnibar.ai_provider),
                        eff_url
                    ));
                    sw_btn.set_visible(true);
                }
            }
        })
    };
    sync_local_lock_ui();

    {
        let sync_l = sync_local_lock_ui.clone();
        let on_ch = on_state_changed.clone();
        let cl = fluid_cloud.clone();
        switch_local_ollama_btn.connect_clicked(move |_| {
            let _ = SolarConfig::update(|c| {
                c.omnibar.ai_provider = BlazeAiProvider::Ollama;
                c.omnibar.ai_custom_base_url = BlazeAiProvider::Ollama.default_base_url().to_string();
            });
            sync_l();
            on_ch();
            cl.pulse(
                t("Yerel Ollama sağlayıcısı seçildi", "Switched to local Ollama provider"),
                FluidCloudTone::Success,
                false,
            );
        });
    }

    let suppress_master = Rc::new(Cell::new(false));
    {
        let sup = suppress_master.clone();
        let on_ch = on_state_changed.clone();
        let cl = fluid_cloud.clone();
        let sync_l = sync_local_lock_ui.clone();
        master_sw.connect_state_set(move |sw, active| {
            if sup.get() {
                return glib::Propagation::Proceed;
            }
            if active && !SolarConfig::load().omnibar.allows_local_ai() {
                let _ = SolarConfig::update(|c| apply_cyber_mode_toggle(&mut c.omnibar, false));
                sup.set(true);
                sw.set_active(false);
                sup.set(false);
                cl.pulse(
                    t(
                        "Önce Gizlilik & KVKK sekmesinden Yerel AI onayı verin",
                        "Grant Local AI consent in Privacy & KVKK first",
                    ),
                    FluidCloudTone::Warning,
                    false,
                );
                return glib::Propagation::Stop;
            }
            let _ = SolarConfig::update(|c| apply_cyber_mode_toggle(&mut c.omnibar, active));
            sync_l();
            on_ch();
            cl.pulse(
                if active {
                    t(
                        "Siber Güvenlik Modu etkin (Persephone, Stolas, Köz)",
                        "Cyber Security Mode active (Persephone, Stolas, Köz)",
                    )
                } else {
                    t(
                        "Siber Güvenlik Modu kapatıldı — normal sohbet moduna dönüldü",
                        "Cyber Security Mode disabled — returned to normal chat mode",
                    )
                },
                if active {
                    FluidCloudTone::Info
                } else {
                    FluidCloudTone::Success
                },
                false,
            );
            glib::Propagation::Proceed
        });
    }

    master_card.append(&Separator::new(Orientation::Horizontal));

    let scope_row = GtkBox::new(Orientation::Horizontal, 12);
    let scope_lbl = Label::new(Some(t("Denetim Kapsamı", "Audit Target Scope")));
    scope_lbl.add_css_class("studio-card-title");
    scope_lbl.set_hexpand(true);
    scope_lbl.set_halign(gtk4::Align::Start);
    let scope_titles = [
        t(
            "Yalnızca İzole QEMU + Repo (Önerilen)",
            "Isolated QEMU + Repo Only (Recommended)",
        ),
        t(
            "QEMU + Repo + Host Salt-Okunur Tanı",
            "QEMU + Repo + Host Read-Only Diagnostics",
        ),
    ];
    let scope_dd = DropDown::new(Some(StringList::new(&scope_titles)), gtk4::Expression::NONE);
    scope_dd.set_selected(match c_cfg0.target_scope {
        CyberTargetScope::QemuAndRepoOnly => 0,
        CyberTargetScope::QemuRepoAndHostReadOnly => 1,
    });
    {
        let on_ch = on_state_changed.clone();
        scope_dd.connect_selected_notify(move |dd| {
            let scope = if dd.selected() == 1 {
                CyberTargetScope::QemuRepoAndHostReadOnly
            } else {
                CyberTargetScope::QemuAndRepoOnly
            };
            let _ = SolarConfig::update(|c| c.omnibar.cyber_security.target_scope = scope);
            on_ch();
        });
    }
    scope_row.append(&scope_lbl);
    scope_row.append(&scope_dd);
    master_card.append(&scope_row);

    let prof_row = GtkBox::new(Orientation::Horizontal, 12);
    let prof_lbl = Label::new(Some(t("VRAM Yürütme Profili", "VRAM Execution Profile")));
    prof_lbl.add_css_class("studio-card-title");
    prof_lbl.set_hexpand(true);
    prof_lbl.set_halign(gtk4::Align::Start);
    let prof_titles = [
        t(
            "Sıcak Çift VRAM (4B + 1.7B Router Mode)",
            "Hot Dual VRAM (4B + 1.7B Router Mode)",
        ),
        t("Sıralı Bellek Takası (Cold Swap)", "Sequential Cold Swap"),
        t("Yerel Tek Model Yedek", "Single Local Model Fallback"),
    ];
    let prof_dd = DropDown::new(Some(StringList::new(&prof_titles)), gtk4::Expression::NONE);
    prof_dd.set_selected(match c_cfg0.execution_profile {
        CyberExecutionProfile::HotDualVram8Gb => 0,
        CyberExecutionProfile::SequentialColdSwap => 1,
        CyberExecutionProfile::SingleModelFallback => 2,
    });
    {
        let on_ch = on_state_changed.clone();
        prof_dd.connect_selected_notify(move |dd| {
            let prof = match dd.selected() {
                1 => CyberExecutionProfile::SequentialColdSwap,
                2 => CyberExecutionProfile::SingleModelFallback,
                _ => CyberExecutionProfile::HotDualVram8Gb,
            };
            let _ = SolarConfig::update(|c| c.omnibar.cyber_security.execution_profile = prof);
            on_ch();
        });
    }
    prof_row.append(&prof_lbl);
    prof_row.append(&prof_dd);
    master_card.append(&prof_row);
    cyber_box.append(&master_card);

    // 2. Dual-Mode Headless QEMU Card
    let qemu_card = GtkBox::new(Orientation::Vertical, 10);
    qemu_card.add_css_class("studio-card");
    let qemu_hdr = Label::new(Some(t(
        "Çift Modlu Başsız QEMU / KVM Hedef Yöneticisi (0 MB VRAM)",
        "Dual-Mode Headless QEMU / KVM Target Manager (0 MB VRAM)",
    )));
    qemu_hdr.add_css_class("studio-card-title");
    qemu_hdr.set_halign(gtk4::Align::Start);
    qemu_card.append(&qemu_hdr);

    let mode_row = GtkBox::new(Orientation::Horizontal, 12);
    let mode_lbl = Label::new(Some(t("VM Hedef Modu", "VM Target Mode")));
    mode_lbl.set_hexpand(true);
    mode_lbl.set_halign(gtk4::Align::Start);
    let mode_titles = [
        t("Canlı ISO (-cdrom)", "Live ISO (-cdrom)"),
        t(
            "Kurulu Altın Disk (.qcow2 CoW Katmanı)",
            "Installed Golden Disk (.qcow2 CoW Overlay)",
        ),
    ];
    let q_mode_dd = DropDown::new(Some(StringList::new(&mode_titles)), gtk4::Expression::NONE);
    q_mode_dd.set_selected(match c_cfg0.qemu_target_mode {
        CyberQemuTargetMode::LiveIso => 0,
        CyberQemuTargetMode::InstalledGoldenDisk => 1,
    });
    {
        let on_ch = on_state_changed.clone();
        q_mode_dd.connect_selected_notify(move |dd| {
            let m = if dd.selected() == 1 {
                CyberQemuTargetMode::InstalledGoldenDisk
            } else {
                CyberQemuTargetMode::LiveIso
            };
            let _ = SolarConfig::update(|c| c.omnibar.cyber_security.qemu_target_mode = m);
            on_ch();
        });
    }
    mode_row.append(&mode_lbl);
    mode_row.append(&q_mode_dd);
    qemu_card.append(&mode_row);

    let wire_file_picker_row = |parent: &GtkBox,
                                label_txt: &str,
                                placeholder: &str,
                                initial_val: &str,
                                filter_exts: &'static [&'static str],
                                modal_ref: &Window,
                                on_save: Rc<dyn Fn(String)>|
     -> Entry {
        let row = GtkBox::new(Orientation::Horizontal, 8);
        let lbl = Label::new(Some(label_txt));
        lbl.set_size_request(155, -1);
        lbl.set_halign(gtk4::Align::Start);
        let entry = Entry::new();
        entry.set_hexpand(true);
        entry.set_placeholder_text(Some(placeholder));
        entry.set_text(initial_val);
        let browse_btn = Button::with_label(t("Seç...", "Browse..."));
        browse_btn.add_css_class("studio-secondary-btn");
        {
            let cb = on_save.clone();
            entry.connect_changed(move |e| cb(e.text().trim().to_string()));
        }
        {
            let mw = modal_ref.downgrade();
            let ent_c = entry.clone();
            let title_owned = label_txt.to_string();
            browse_btn.connect_clicked(move |_| {
                let Some(win) = mw.upgrade() else {
                    return;
                };
                let filter = FileFilter::new();
                for ext in filter_exts {
                    filter.add_suffix(ext);
                }
                let filters = gio::ListStore::new::<FileFilter>();
                filters.append(&filter);
                let dlg = FileDialog::builder()
                    .title(&title_owned)
                    .modal(true)
                    .filters(&filters)
                    .build();
                let ent_in = ent_c.clone();
                dlg.open(Some(&win), gio::Cancellable::NONE, move |res| {
                    if let Ok(file) = res {
                        if let Some(p) = file.path() {
                            ent_in.set_text(&p.to_string_lossy());
                        }
                    }
                });
            });
        }
        row.append(&lbl);
        row.append(&entry);
        row.append(&browse_btn);
        parent.append(&row);
        entry
    };

    let _iso_entry = wire_file_picker_row(
        &qemu_card,
        t("Canlı ISO Yolu", "Live ISO Path"),
        t("Boş = otomatik workspace/BLAZE_E2E_ISO keşfi", "Empty = auto-discover ISO"),
        &c_cfg0.qemu_iso_path,
        &["iso"],
        modal,
        Rc::new(|val| {
            let _ = SolarConfig::update(|c| c.omnibar.cyber_security.qemu_iso_path = val);
        }),
    );

    let _golden_entry = wire_file_picker_row(
        &qemu_card,
        t("Altın Disk (.qcow2)", "Golden Disk (.qcow2)"),
        "BlazeOS-installed-golden.qcow2",
        &c_cfg0.qemu_golden_disk_path,
        &["qcow2"],
        modal,
        Rc::new(|val| {
            let _ = SolarConfig::update(|c| c.omnibar.cyber_security.qemu_golden_disk_path = val);
        }),
    );

    let _ovmf_entry = wire_file_picker_row(
        &qemu_card,
        "OVMF_VARS",
        "OVMF_VARS.4m.fd / OVMF_VARS.qcow2",
        &c_cfg0.qemu_golden_ovmf_vars_path,
        ovmf_vars_filter_suffixes(),
        modal,
        Rc::new(|val| {
            let _ = SolarConfig::update(|c| {
                c.omnibar.cyber_security.qemu_golden_ovmf_vars_path = val
            });
        }),
    );

    let hw_row = GtkBox::new(Orientation::Horizontal, 12);
    let ram_lbl = Label::new(Some(t("VM RAM (MiB)", "VM RAM (MiB)")));
    let ram_spin = SpinButton::with_range(2048.0, 8192.0, 512.0);
    ram_spin.set_value(c_cfg0.qemu_memory_mb.clamp(2048, 8192) as f64);
    ram_spin.connect_value_changed(|sp| {
        let val = sp.value() as u32;
        let _ = SolarConfig::update(|c| {
            c.omnibar.cyber_security.qemu_memory_mb = val;
            c.omnibar.cyber_security.clamp_qemu_memory_mb();
        });
    });

    let fw_lbl = Label::new(Some(t("Donanım Yazılımı", "Firmware")));
    fw_lbl.set_margin_start(12);
    let fw_dd = DropDown::new(
        Some(StringList::new(&["UEFI (OVMF)", "Legacy BIOS"])),
        gtk4::Expression::NONE,
    );
    fw_dd.set_selected(if c_cfg0.qemu_firmware.eq_ignore_ascii_case("bios") {
        1
    } else {
        0
    });
    fw_dd.connect_selected_notify(|dd| {
        let fw = if dd.selected() == 1 { "bios" } else { "uefi" };
        let _ = SolarConfig::update(|c| c.omnibar.cyber_security.qemu_firmware = fw.to_string());
    });
    hw_row.append(&ram_lbl);
    hw_row.append(&ram_spin);
    hw_row.append(&fw_lbl);
    hw_row.append(&fw_dd);
    qemu_card.append(&hw_row);

    let qemu_status_lbl = Label::new(Some(t(
        "QEMU yetenekleri ve çalışan VM durumu kontrol ediliyor...",
        "Checking QEMU capabilities and live VM status...",
    )));
    qemu_status_lbl.add_css_class("studio-kbd-hint");
    qemu_status_lbl.set_wrap(true);
    qemu_status_lbl.set_xalign(0.0);
    qemu_card.append(&qemu_status_lbl);

    let qemu_btn_row = GtkBox::new(Orientation::Horizontal, 8);
    let check_cap_btn = Button::with_label(t("Yetenekleri Kontrol Et", "Check Capabilities"));
    check_cap_btn.add_css_class("studio-secondary-btn");
    let start_vm_btn = Button::with_label(t("VM Başlat", "Start VM"));
    start_vm_btn.add_css_class("studio-accent-btn");
    let stop_vm_btn = Button::with_label(t("VM Durdur", "Stop VM"));
    stop_vm_btn.add_css_class("danger-btn");
    start_vm_btn.set_sensitive(false);
    stop_vm_btn.set_sensitive(false);
    qemu_btn_row.append(&check_cap_btn);
    qemu_btn_row.append(&start_vm_btn);
    qemu_btn_row.append(&stop_vm_btn);
    qemu_card.append(&qemu_btn_row);

    let refresh_qemu_status: Rc<dyn Fn()> = {
        let st_l = qemu_status_lbl.clone();
        let start_b = start_vm_btn.clone();
        let stop_b = stop_vm_btn.clone();
        let chk_b = check_cap_btn.clone();
        Rc::new(move || {
            let Some(bridge_bin) = resolve_cyber_qemu_bridge_bin() else {
                st_l.set_text(t(
                    "blaze-cyber-qemu-bridge bulunamadı — salt statik/host denetim modu etkin.",
                    "blaze-cyber-qemu-bridge not found — static/host-only audit mode active.",
                ));
                start_b.set_sensitive(false);
                start_b.set_tooltip_text(Some(t(
                    "QEMU köprüsü sistemde kurulu değil",
                    "QEMU bridge is not installed on this host",
                )));
                stop_b.set_sensitive(false);
                return;
            };
            chk_b.set_sensitive(false);
            let (tx, rx) = async_channel::bounded::<(
                Result<serde_json::Value, String>,
                Option<serde_json::Value>,
            )>(1);
            std::thread::spawn(move || {
                let caps = invoke_qemu_bridge_json(
                    &bridge_bin,
                    &serde_json::json!({ "action": "capabilities" }),
                    5,
                );
                let live_status = discover_active_qemu_run_dir().and_then(|rd| {
                    invoke_qemu_bridge_json(
                        &bridge_bin,
                        &serde_json::json!({
                            "action": "status",
                            "run_dir": rd.to_string_lossy(),
                        }),
                        5,
                    )
                    .ok()
                });
                let _ = tx.send_blocking((caps, live_status));
            });
            let st_u = st_l.clone();
            let start_u = start_b.clone();
            let stop_u = stop_b.clone();
            let chk_u = chk_b.clone();
            glib::spawn_future_local(async move {
                chk_u.set_sensitive(true);
                let Ok((caps_res, live_opt)) = rx.recv().await else {
                    return;
                };
                let vm_running = live_opt
                    .as_ref()
                    .and_then(|v| v.get("running").and_then(|b| b.as_bool()))
                    == Some(true);
                match caps_res {
                    Ok(caps) => {
                        let q_ok = caps.get("qemu_available").and_then(|v| v.as_bool()) == Some(true);
                        let kvm_ok =
                            caps.get("kvm_available").and_then(|v| v.as_bool()) == Some(true);
                        let ovmf_ok =
                            caps.get("ovmf_available").and_then(|v| v.as_bool()) == Some(true);
                        let vm_desc = if let Some(ref st) = live_opt {
                            if vm_running {
                                let mode = st.get("mode").and_then(|v| v.as_str()).unwrap_or("vm");
                                let qga = st.get("qga_ready").and_then(|v| v.as_bool()) == Some(true);
                                format!(
                                    "{} ({}, qga={})",
                                    t("VM ÇALIŞIYOR", "VM RUNNING"),
                                    mode,
                                    qga
                                )
                            } else {
                                t("VM Durduruldu", "VM Stopped").to_string()
                            }
                        } else {
                            t("Aktif VM Yok", "No Active VM").to_string()
                        };
                        st_u.set_text(&format!(
                            "QEMU={} · KVM={} · OVMF={} · {}",
                            q_ok, kvm_ok, ovmf_ok, vm_desc
                        ));
                        start_u.set_sensitive(q_ok && !vm_running);
                        if !q_ok {
                            start_u.set_tooltip_text(Some(t(
                                "qemu-system-x86_64 veya qemu-img kurulu değil",
                                "qemu-system-x86_64 or qemu-img is not installed",
                            )));
                        } else {
                            start_u.set_tooltip_text(None);
                        }
                        stop_u.set_sensitive(vm_running);
                    }
                    Err(e) => {
                        st_u.set_text(&format!(
                            "{}: {}",
                            t("QEMU yetenek kontrolü başarısız", "QEMU capability probe failed"),
                            e
                        ));
                        start_u.set_sensitive(false);
                        stop_u.set_sensitive(vm_running);
                    }
                }
            });
        })
    };
    refresh_qemu_status();

    {
        let rqs = refresh_qemu_status.clone();
        check_cap_btn.connect_clicked(move |_| rqs());
    }
    {
        let st_l = qemu_status_lbl.clone();
        let start_b = start_vm_btn.clone();
        let stop_b = stop_vm_btn.clone();
        let rqs = refresh_qemu_status.clone();
        let cl = fluid_cloud.clone();
        let on_ch = on_state_changed.clone();
        start_vm_btn.connect_clicked(move |_| {
            let Some(bridge_bin) = resolve_cyber_qemu_bridge_bin() else {
                return;
            };
            let mut cur = SolarConfig::load().omnibar.cyber_security;
            cur.clamp_qemu_memory_mb();
            let mode_str = match cur.qemu_target_mode {
                CyberQemuTargetMode::LiveIso => "live_iso",
                CyberQemuTargetMode::InstalledGoldenDisk => "installed_golden_disk",
            };
            let iso_path = if !cur.qemu_iso_path.trim().is_empty() {
                cur.qemu_iso_path.trim().to_string()
            } else if mode_str == "live_iso" {
                discover_default_live_iso_path()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default()
            } else {
                String::new()
            };
            if mode_str == "live_iso" && iso_path.is_empty() {
                st_l.set_text(t(
                    "Canlı ISO yolu boş ve otomatik keşfedilemedi; yukarıdan bir .iso seçin.",
                    "Live ISO path is empty and none was auto-discovered; select an .iso above.",
                ));
                cl.pulse(
                    t("Canlı ISO seçilmedi", "No Live ISO selected"),
                    FluidCloudTone::Warning,
                    false,
                );
                return;
            }
            if mode_str == "installed_golden_disk" && cur.qemu_golden_disk_path.trim().is_empty() {
                st_l.set_text(t(
                    "Altın Disk modu için geçerli bir .qcow2 dosya yolu seçin.",
                    "Select a valid .qcow2 file path for Installed Golden Disk mode.",
                ));
                cl.pulse(
                    t("Altın .qcow2 yolu eksik", "Missing golden .qcow2 path"),
                    FluidCloudTone::Warning,
                    false,
                );
                return;
            }

            start_b.set_sensitive(false);
            stop_b.set_sensitive(false);
            st_l.set_text(t("İzole QEMU VM başlatılıyor...", "Starting isolated QEMU VM..."));
            let req = serde_json::json!({
                "action": "start",
                "mode": mode_str,
                "firmware": cur.qemu_firmware,
                "memory_mb": cur.qemu_memory_mb,
                "iso_path": iso_path,
                "golden_disk_path": cur.qemu_golden_disk_path.trim(),
                "golden_ovmf_vars_path": cur.qemu_golden_ovmf_vars_path.trim(),
                "idle_timeout_secs": cur.qemu_idle_timeout_secs,
                "parent_pid": std::process::id(),
            });
            let (tx, rx) = async_channel::bounded::<Result<serde_json::Value, String>>(1);
            std::thread::spawn(move || {
                let _ = tx.send_blocking(invoke_qemu_bridge_json(&bridge_bin, &req, 45));
            });
            let rqs_u = rqs.clone();
            let st_u = st_l.clone();
            let cl_u = cl.clone();
            let on_u = on_ch.clone();
            glib::spawn_future_local(async move {
                match rx.recv().await {
                    Ok(Ok(val)) => {
                        let pid = val.get("pid").and_then(|v| v.as_i64()).unwrap_or(0);
                        st_u.set_text(&format!(
                            "{} (PID {})",
                            t("İzole VM başlatıldı", "Isolated VM started"),
                            pid
                        ));
                        cl_u.pulse(
                            t("İzole QEMU VM çalışıyor", "Isolated QEMU VM running"),
                            FluidCloudTone::Success,
                            false,
                        );
                        on_u();
                    }
                    Ok(Err(e)) => {
                        st_u.set_text(&format!(
                            "{}: {}",
                            t("VM başlatılamadı", "Failed to start VM"),
                            e
                        ));
                        cl_u.pulse(
                            t("QEMU VM başlatma hatası", "QEMU VM start failed"),
                            FluidCloudTone::Danger,
                            false,
                        );
                    }
                    Err(_) => {}
                }
                rqs_u();
            });
        });
    }
    {
        let st_l = qemu_status_lbl.clone();
        let stop_b = stop_vm_btn.clone();
        let rqs = refresh_qemu_status.clone();
        let cl = fluid_cloud.clone();
        let on_ch = on_state_changed.clone();
        stop_vm_btn.connect_clicked(move |_| {
            let Some(bridge_bin) = resolve_cyber_qemu_bridge_bin() else {
                return;
            };
            let Some(run_dir) = discover_active_qemu_run_dir() else {
                rqs();
                return;
            };
            stop_b.set_sensitive(false);
            st_l.set_text(t("İzole VM durduruluyor...", "Stopping isolated VM..."));
            let req = serde_json::json!({
                "action": "stop",
                "run_dir": run_dir.to_string_lossy(),
                "cleanup": true,
            });
            let (tx, rx) = async_channel::bounded::<Result<serde_json::Value, String>>(1);
            std::thread::spawn(move || {
                let _ = tx.send_blocking(invoke_qemu_bridge_json(&bridge_bin, &req, 20));
            });
            let rqs_u = rqs.clone();
            let cl_u = cl.clone();
            let on_u = on_ch.clone();
            glib::spawn_future_local(async move {
                if let Ok(res) = rx.recv().await {
                    match res {
                        Ok(_) => {
                            cl_u.pulse(
                                t("İzole VM durduruldu ve temizlendi", "Isolated VM stopped and cleaned up"),
                                FluidCloudTone::Info,
                                false,
                            );
                            on_u();
                        }
                        Err(e) => {
                            cl_u.pulse(&e, FluidCloudTone::Warning, false);
                        }
                    }
                }
                rqs_u();
            });
        });
    }
    cyber_box.append(&qemu_card);

    // 3. Manifest Import, Optional Local llama-server Control & Loopback Role Cards
    let router_card = GtkBox::new(Orientation::Vertical, 10);
    router_card.add_css_class("studio-card");
    let router_hdr = Label::new(Some(t(
        "Yerel Multi-LoRA Router Mode ve Manifest İçe Aktarma",
        "Local Multi-LoRA Router Mode & Manifest Import",
    )));
    router_hdr.add_css_class("studio-card-title");
    router_hdr.set_halign(gtk4::Align::Start);
    router_card.append(&router_hdr);

    let preset_lbl = Label::new(Some(&if c_cfg0.llama_server_preset_path.trim().is_empty() {
        t(
            "Preset INI: Henüz blaze_cyber_manifest.json içe aktarılmadı",
            "Preset INI: No blaze_cyber_manifest.json imported yet",
        )
        .to_string()
    } else {
        format!("Preset INI: {}", c_cfg0.llama_server_preset_path)
    }));
    preset_lbl.add_css_class("studio-kbd-hint");
    preset_lbl.set_wrap(true);
    preset_lbl.set_xalign(0.0);
    router_card.append(&preset_lbl);

    let router_actions_row = GtkBox::new(Orientation::Horizontal, 8);
    let import_manifest_btn = Button::with_label(t(
        "Manifest İçe Aktar (blaze_cyber_manifest.json)",
        "Import Manifest (blaze_cyber_manifest.json)",
    ));
    import_manifest_btn.add_css_class("studio-accent-btn");
    let llama_toggle_btn = Button::new();
    llama_toggle_btn.add_css_class("studio-secondary-btn");
    router_actions_row.append(&import_manifest_btn);
    router_actions_row.append(&llama_toggle_btn);
    router_card.append(&router_actions_row);

    let llama_status_lbl = Label::new(None);
    llama_status_lbl.add_css_class("studio-kbd-hint");
    llama_status_lbl.set_wrap(true);
    llama_status_lbl.set_xalign(0.0);
    router_card.append(&llama_status_lbl);

    let sync_llama_controls: Rc<dyn Fn()> = {
        let btn = llama_toggle_btn.clone();
        let st_l = llama_status_lbl.clone();
        Rc::new(move || {
            let cur = SolarConfig::load().omnibar.cyber_security;
            let running = is_managed_llama_running();
            let bin_opt = find_llama_server_binary();
            if running {
                btn.set_label(t("Yerel llama-server Durdur", "Stop Local llama-server"));
                btn.set_sensitive(true);
                btn.set_tooltip_text(None);
                st_l.set_text(t(
                    "Yönetilen yerel llama-server (127.0.0.1) çalışıyor",
                    "Managed local llama-server (127.0.0.1) is running",
                ));
            } else if let Some(ref bin_p) = bin_opt {
                btn.set_label(t("Yerel llama-server Başlat", "Start Local llama-server"));
                let preset_ok = !cur.llama_server_preset_path.trim().is_empty()
                    && Path::new(cur.llama_server_preset_path.trim()).is_file();
                btn.set_sensitive(preset_ok);
                if preset_ok {
                    btn.set_tooltip_text(None);
                    st_l.set_text(&format!(
                        "{}: {}",
                        t("Hazır ikili", "Ready binary"),
                        bin_p.display()
                    ));
                } else {
                    btn.set_tooltip_text(Some(t(
                        "Önce geçerli bir cyber_models.ini preset yolu içeren manifest içe aktarın",
                        "Import a manifest with a valid cyber_models.ini preset path first",
                    )));
                    st_l.set_text(t(
                        "llama-server hazır; başlatmak için önce manifest ile cyber_models.ini yükleyin.",
                        "llama-server ready; import a manifest with cyber_models.ini before starting.",
                    ));
                }
            } else {
                btn.set_label(t("Yerel llama-server Başlat", "Start Local llama-server"));
                btn.set_sensitive(false);
                btn.set_tooltip_text(Some(t(
                    "llama-server ikilisi $PATH üzerinde bulunamadı",
                    "llama-server binary not found on $PATH",
                )));
                st_l.set_text(t(
                    "llama-server $PATH üzerinde bulunamadı (Ollama veya harici 127.0.0.1 sunucusu kullanılabilir).",
                    "llama-server not found on $PATH (Ollama or an external 127.0.0.1 daemon can still be used).",
                ));
            }
        })
    };
    sync_llama_controls();

    {
        let sync_ll = sync_llama_controls.clone();
        let cl = fluid_cloud.clone();
        llama_toggle_btn.connect_clicked(move |_| {
            if is_managed_llama_running() {
                stop_managed_llama_server_if_running();
                sync_ll();
                cl.pulse(
                    t("Yerel llama-server durduruldu", "Local llama-server stopped"),
                    FluidCloudTone::Info,
                    false,
                );
                return;
            }
            let Some(bin_path) = find_llama_server_binary() else {
                sync_ll();
                return;
            };
            let cur = SolarConfig::load().omnibar.cyber_security;
            let preset = cur.llama_server_preset_path.trim().to_string();
            if preset.is_empty() || !Path::new(&preset).is_file() {
                sync_ll();
                return;
            }
            let port = parse_loopback_port_from_url(&cur.specialist_base.base_url);
            let args = build_managed_llama_server_args(&preset, port, cur.execution_profile);
            match Command::new(&bin_path)
                .args(&args)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
            {
                Ok(child) => {
                    if let Ok(mut guard) = managed_llama_server_slot().lock() {
                        *guard = Some(child);
                    }
                    cl.pulse(
                        &format!(
                            "{} (127.0.0.1:{})",
                            t("Yerel llama-server başlatıldı", "Local llama-server started"),
                            port
                        ),
                        FluidCloudTone::Success,
                        false,
                    );
                }
                Err(e) => {
                    cl.pulse(
                        &format!(
                            "{}: {}",
                            t("llama-server başlatılamadı", "Failed to start llama-server"),
                            e
                        ),
                        FluidCloudTone::Danger,
                        false,
                    );
                }
            }
            sync_ll();
        });
    }

    type RoleWidgetSet = (
        &'static str,
        bool,
        DropDown,
        Entry,
        Entry,
        Option<Entry>,
    );
    let role_widget_refs: Rc<RefCell<Vec<RoleWidgetSet>>> = Rc::new(RefCell::new(Vec::new()));

    let sync_role_cards: Rc<dyn Fn()> = {
        let refs = role_widget_refs.clone();
        let pl = preset_lbl.clone();
        let sync_ll = sync_llama_controls.clone();
        Rc::new(move || {
            let cur = SolarConfig::load().omnibar.cyber_security;
            pl.set_text(&if cur.llama_server_preset_path.trim().is_empty() {
                t(
                    "Preset INI: Henüz blaze_cyber_manifest.json içe aktarılmadı",
                    "Preset INI: No blaze_cyber_manifest.json imported yet",
                )
                .to_string()
            } else {
                format!("Preset INI: {}", cur.llama_server_preset_path)
            });
            for (rk, _, p_dd, m_ent, u_ent, lora_opt) in refs.borrow().iter() {
                let b = match *rk {
                    "orchestrator" => &cur.orchestrator,
                    "specialist_base" => &cur.specialist_base,
                    "lora_sast" => &cur.lora_sast,
                    "lora_vm_probe" => &cur.lora_vm_probe,
                    "lora_cve_web" => &cur.lora_cve_web,
                    _ => &cur.lora_verifier,
                };
                p_dd.set_selected(match b.provider {
                    None => 0,
                    Some(BlazeAiProvider::Ollama) => 1,
                    Some(BlazeAiProvider::OpenAiCompatible) => 2,
                    _ => 0,
                });
                m_ent.set_text(&b.model);
                u_ent.set_text(&b.base_url);
                if let Some(le) = lora_opt {
                    le.set_text(&b.lora_adapter);
                }
            }
            sync_ll();
        })
    };

    {
        let mw = modal.downgrade();
        let cl = fluid_cloud.clone();
        let sync_rc = sync_role_cards.clone();
        let on_ch = on_state_changed.clone();
        import_manifest_btn.connect_clicked(move |_| {
            let Some(win) = mw.upgrade() else {
                return;
            };
            let filter = FileFilter::new();
            filter.add_suffix("json");
            let filters = gio::ListStore::new::<FileFilter>();
            filters.append(&filter);
            let dlg = FileDialog::builder()
                .title(t(
                    "blaze_cyber_manifest.json Seç",
                    "Select blaze_cyber_manifest.json",
                ))
                .modal(true)
                .filters(&filters)
                .build();
            let cl_in = cl.clone();
            let sync_in = sync_rc.clone();
            let on_in = on_ch.clone();
            dlg.open(Some(&win), gio::Cancellable::NONE, move |res| {
                let Ok(file) = res else {
                    return;
                };
                let Some(path) = file.path() else {
                    return;
                };
                let Ok(raw) = std::fs::read_to_string(&path) else {
                    cl_in.pulse(
                        t("Manifest dosyası okunamadı", "Failed to read manifest file"),
                        FluidCloudTone::Danger,
                        false,
                    );
                    return;
                };
                let mut next_cyber = SolarConfig::load().omnibar.cyber_security;
                match import_blaze_cyber_manifest_json(&raw, &mut next_cyber) {
                    Ok(()) => {
                        let preset_raw = next_cyber.llama_server_preset_path.trim().to_string();
                        if !preset_raw.is_empty() && !Path::new(&preset_raw).is_absolute() {
                            if let Some(parent) = path.parent() {
                                let resolved = parent.join(&preset_raw);
                                if resolved.is_file() {
                                    next_cyber.llama_server_preset_path =
                                        resolved.to_string_lossy().to_string();
                                }
                            }
                        }
                        let _ = SolarConfig::update(|c| {
                            c.omnibar.cyber_security = next_cyber;
                        });
                        sync_in();
                        on_in();
                        cl_in.pulse(
                            t(
                                "Siber manifest başarıyla içe aktarıldı",
                                "Cyber manifest imported successfully",
                            ),
                            FluidCloudTone::Success,
                            false,
                        );
                    }
                    Err(err) => {
                        cl_in.pulse(
                            &format!(
                                "{}: {}",
                                t("Manifest reddedildi", "Manifest rejected"),
                                err
                            ),
                            FluidCloudTone::Danger,
                            false,
                        );
                    }
                }
            });
        });
    }

    cyber_box.append(&router_card);

    // 4. Loopback-Validated Model + 4-LoRA Binding Cards
    let cyber_roles: [(&'static str, &'static str, &'static str, bool); 6] = [
        (
            "orchestrator",
            t("CyberCore Kontrolcü (4–6B)", "CyberCore Orchestrator (4–6B)"),
            "qwen3.5:4b",
            false,
        ),
        (
            "specialist_base",
            t("Paylaşımlı Uzman Tabanı (1.7B–2B)", "Shared Specialist Base (1.7B–2B)"),
            "cyber-specialist-1.7b",
            false,
        ),
        (
            "lora_sast",
            t("LoRA 1: Statik Kod Denetimi (sast_code)", "LoRA 1: Static Code Audit (sast_code)"),
            "cyber_sast.gguf",
            true,
        ),
        (
            "lora_vm_probe",
            t("LoRA 2: QEMU VM Yoklama (vm_probe)", "LoRA 2: QEMU VM Probe (vm_probe)"),
            "cyber_vm_probe.gguf",
            true,
        ),
        (
            "lora_cve_web",
            t("LoRA 3: CaMeL Tehdit & CVE (cve_web)", "LoRA 3: CaMeL Threat & CVE (cve_web)"),
            "cyber_cve_web.gguf",
            true,
        ),
        (
            "lora_verifier",
            t("LoRA 4: Çapraz Doğrulayıcı (repro_verifier)", "LoRA 4: Repro Verifier (repro_verifier)"),
            "cyber_verifier.gguf",
            true,
        ),
    ];

    for (rk, title, hint, has_lora) in cyber_roles {
        let cur_b = match rk {
            "orchestrator" => &c_cfg0.orchestrator,
            "specialist_base" => &c_cfg0.specialist_base,
            "lora_sast" => &c_cfg0.lora_sast,
            "lora_vm_probe" => &c_cfg0.lora_vm_probe,
            "lora_cve_web" => &c_cfg0.lora_cve_web,
            _ => &c_cfg0.lora_verifier,
        };
        let card = GtkBox::new(Orientation::Vertical, 8);
        card.add_css_class("studio-card");
        let hdr = Label::new(Some(title));
        hdr.add_css_class("studio-card-title");
        hdr.set_halign(gtk4::Align::Start);
        card.append(&hdr);

        let row1 = GtkBox::new(Orientation::Horizontal, 8);
        let p_labels = [
            t("Oturum / Üst Rol", "Session / Inherit"),
            "Ollama (127.0.0.1)",
            "llama-server (127.0.0.1)",
        ];
        let p_dd = DropDown::new(Some(StringList::new(&p_labels)), gtk4::Expression::NONE);
        p_dd.set_selected(match cur_b.provider {
            None => 0,
            Some(BlazeAiProvider::Ollama) => 1,
            Some(BlazeAiProvider::OpenAiCompatible) => 2,
            _ => 0,
        });
        let m_ent = Entry::new();
        m_ent.set_hexpand(true);
        m_ent.set_placeholder_text(Some(hint));
        m_ent.set_text(&cur_b.model);
        row1.append(&p_dd);
        row1.append(&m_ent);
        card.append(&row1);

        let row2 = GtkBox::new(Orientation::Horizontal, 8);
        let u_ent = Entry::new();
        u_ent.set_hexpand(true);
        u_ent.set_placeholder_text(Some("http://127.0.0.1:8081/v1"));
        u_ent.set_text(&cur_b.base_url);
        row2.append(&u_ent);

        let lora_ent_opt = if has_lora {
            let le = Entry::new();
            le.set_hexpand(true);
            le.set_placeholder_text(Some(hint));
            le.set_text(&cur_b.lora_adapter);
            row2.append(&le);
            Some(le)
        } else {
            None
        };

        let save_btn = Button::with_label(t("Doğrula ve Kaydet", "Validate & Save"));
        save_btn.add_css_class("studio-secondary-btn");
        row2.append(&save_btn);
        card.append(&row2);

        let err_lbl = Label::new(None);
        err_lbl.add_css_class("studio-kbd-hint");
        err_lbl.set_wrap(true);
        err_lbl.set_xalign(0.0);
        err_lbl.set_visible(false);
        card.append(&err_lbl);

        {
            let p_dd_s = p_dd.clone();
            let m_ent_s = m_ent.clone();
            let u_ent_s = u_ent.clone();
            let l_ent_s = lora_ent_opt.clone();
            let err_s = err_lbl.clone();
            let cl_s = fluid_cloud.clone();
            let on_s = on_state_changed.clone();
            save_btn.connect_clicked(move |_| {
                let prov = match p_dd_s.selected() {
                    1 => Some(BlazeAiProvider::Ollama),
                    2 => Some(BlazeAiProvider::OpenAiCompatible),
                    _ => None,
                };
                let url_v = u_ent_s.text().trim().to_string();
                let model_v = m_ent_s.text().trim().to_string();
                let lora_v = l_ent_s
                    .as_ref()
                    .map(|e| e.text().trim().to_string())
                    .unwrap_or_default();

                let cur_cfg = SolarConfig::load().omnibar;
                if let Err(err) =
                    validate_cyber_role_binding_save(&cur_cfg, has_lora, prov, &url_v)
                {
                    err_s.set_text(&err);
                    err_s.set_visible(true);
                    cl_s.pulse(
                        t(
                            "Yalnızca yerel 127.0.0.1/localhost URL kabul edilir",
                            "Only local 127.0.0.1/localhost URLs are permitted",
                        ),
                        FluidCloudTone::Danger,
                        false,
                    );
                    return;
                }
                err_s.set_visible(false);
                let _ = SolarConfig::update(|c| {
                    let target = match rk {
                        "orchestrator" => &mut c.omnibar.cyber_security.orchestrator,
                        "specialist_base" => &mut c.omnibar.cyber_security.specialist_base,
                        "lora_sast" => &mut c.omnibar.cyber_security.lora_sast,
                        "lora_vm_probe" => &mut c.omnibar.cyber_security.lora_vm_probe,
                        "lora_cve_web" => &mut c.omnibar.cyber_security.lora_cve_web,
                        _ => &mut c.omnibar.cyber_security.lora_verifier,
                    };
                    target.provider = prov;
                    target.model = model_v.clone();
                    target.base_url = url_v.clone();
                    if has_lora {
                        target.lora_adapter = lora_v.clone();
                    }
                });
                on_s();
                cl_s.pulse(
                    t("Siber rol bağlantısı kaydedildi", "Cyber role binding saved"),
                    FluidCloudTone::Success,
                    false,
                );
            });
        }

        role_widget_refs
            .borrow_mut()
            .push((rk, has_lora, p_dd, m_ent, u_ent, lora_ent_opt));
        cyber_box.append(&card);
    }

    // 5. CaMeL Web Intel & Trace Flywheel Card
    let camel_card = GtkBox::new(Orientation::Vertical, 10);
    camel_card.add_css_class("studio-card");

    let web_row = GtkBox::new(Orientation::Horizontal, 12);
    let web_col = GtkBox::new(Orientation::Vertical, 2);
    web_col.set_hexpand(true);
    let web_t = Label::new(Some(t(
        "CaMeL İzole Web & CVE İstihbaratı",
        "CaMeL Quarantined Web & CVE Intel",
    )));
    web_t.add_css_class("studio-card-title");
    web_t.set_halign(gtk4::Align::Start);
    let web_d = Label::new(Some(t(
        "Açık olduğunda yalnızca paket adları, sürümler ve CVE kimlikleri HTTPS üzerinden sorgulanır; ham yanıtlar araçsız karantina modelinde ayrıştırılır. Kaynak kod veya host çıktısı gönderilmez.",
        "When enabled, only package names, versions, and CVE IDs are queried over HTTPS; raw responses are parsed inside a zero-tool quarantined turn. Source code and host output never leave the device.",
    )));
    web_d.add_css_class("studio-view-sub");
    web_d.set_wrap(true);
    web_d.set_xalign(0.0);
    web_col.append(&web_t);
    web_col.append(&web_d);
    let web_sw = Switch::new();
    web_sw.set_active(c_cfg0.web_intel_enabled);
    web_sw.set_valign(gtk4::Align::Center);
    {
        let on_ch = on_state_changed.clone();
        web_sw.connect_state_set(move |_, active| {
            let _ = SolarConfig::update(|c| c.omnibar.cyber_security.web_intel_enabled = active);
            on_ch();
            glib::Propagation::Proceed
        });
    }
    web_row.append(&web_col);
    web_row.append(&web_sw);
    camel_card.append(&web_row);

    camel_card.append(&Separator::new(Orientation::Horizontal));

    let trace_row = GtkBox::new(Orientation::Horizontal, 12);
    let trace_col = GtkBox::new(Orientation::Vertical, 2);
    trace_col.set_hexpand(true);
    let trace_t = Label::new(Some(t(
        "Anonimleştirilmiş Yerel GRPO İz Kaydı",
        "Redacted Local GRPO Trace Flywheel",
    )));
    trace_t.add_css_class("studio-card-title");
    trace_t.set_halign(gtk4::Align::Start);
    let trace_d = Label::new(Some(t(
        "Denetim turlarını sır ve kullanıcı yolu temizlenmiş JSONL olarak yerel 0600 arşivine kaydeder.",
        "Appends secret- and home-path-redacted audit rounds to the local 0600 JSONL archive.",
    )));
    trace_d.add_css_class("studio-view-sub");
    trace_d.set_wrap(true);
    trace_d.set_xalign(0.0);
    trace_col.append(&trace_t);
    trace_col.append(&trace_d);
    let trace_sw = Switch::new();
    trace_sw.set_active(c_cfg0.trace_flywheel_enabled);
    trace_sw.set_valign(gtk4::Align::Center);
    {
        let on_ch = on_state_changed.clone();
        trace_sw.connect_state_set(move |_, active| {
            let _ = SolarConfig::update(|c| c.omnibar.cyber_security.trace_flywheel_enabled = active);
            on_ch();
            glib::Propagation::Proceed
        });
    }
    trace_row.append(&trace_col);
    trace_row.append(&trace_sw);
    camel_card.append(&trace_row);

    let traces_dir = default_cyber_traces_dir();
    let trace_stats_row = GtkBox::new(Orientation::Horizontal, 10);
    let trace_stats_lbl = Label::new(Some(&format_cyber_traces_summary(&traces_dir)));
    trace_stats_lbl.add_css_class("studio-kbd-hint");
    trace_stats_lbl.set_hexpand(true);
    trace_stats_lbl.set_halign(gtk4::Align::Start);
    let clear_traces_btn = Button::with_label(t("İzleri Temizle", "Clear Traces"));
    clear_traces_btn.add_css_class("danger-btn");
    {
        let td = traces_dir.clone();
        let ts_lbl = trace_stats_lbl.clone();
        let cl = fluid_cloud.clone();
        clear_traces_btn.connect_clicked(move |_| {
            for fname in ["traces.jsonl", "traces.jsonl.1"] {
                let p = td.join(fname);
                if p.exists() {
                    let _ = std::fs::remove_file(&p);
                }
            }
            ts_lbl.set_text(&format_cyber_traces_summary(&td));
            cl.pulse(
                t("Siber denetim izleri temizlendi", "Cyber audit traces cleared"),
                FluidCloudTone::Info,
                false,
            );
        });
    }
    trace_stats_row.append(&trace_stats_lbl);
    trace_stats_row.append(&clear_traces_btn);
    camel_card.append(&trace_stats_row);
    cyber_box.append(&camel_card);

    cyber_scroll.set_child(Some(&cyber_box));
    cyber_scroll
}

// ==============================================================================
// COMMAND PALETTE MODAL (Ctrl+K)
// ==============================================================================

pub struct CommandPaletteCallbacks {
    pub on_navigate: Rc<dyn Fn(StudioViewId)>,
    pub on_open_settings: Rc<dyn Fn(&'static str)>,
    pub on_select_theme: Rc<dyn Fn(BlazeThemePreset)>,
    pub on_select_character: Rc<dyn Fn(CompanionCharacter)>,
    pub on_new_session: Rc<dyn Fn()>,
    pub on_return_classic: Rc<dyn Fn()>,
}

pub fn open_studio_command_palette(parent_win: &Window, cbs: CommandPaletteCallbacks) {
    let modal = Window::builder()
        .title(t("Komut Paleti", "Command Palette"))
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
    query_entry.set_placeholder_text(Some(t(
        "Görünüm, karakter, ayar veya koyu/açık/buzlu cam tema ara...",
        "Search views, characters, settings, or dark/light/frosted themes...",
    )));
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
            label: format!("{}: {}", t("Görünüm", "View"), view.title()),
            category: t("Görünümler", "Views"),
            action: Rc::new(move || cb(view)),
        });
    }
    let cyber_active_pal = SolarConfig::load().omnibar.cyber_security.enabled;
    for ch in CompanionCharacter::ALL {
        if cyber_active_pal && !ch.supports_cyber_mode() {
            continue;
        }
        let cb = cbs.on_select_character.clone();
        items.push(PaletteEntry {
            label: format!(
                "{}: {} — {}",
                t("Karakter", "Character"),
                ch.display_name(),
                character_role_title(ch)
            ),
            category: t("Karakterler", "Characters"),
            action: Rc::new(move || cb(ch)),
        });
    }
    for preset in BlazeThemePreset::ALL {
        let cb = cbs.on_select_theme.clone();
        items.push(PaletteEntry {
            label: format!("{}: {}", t("Tema", "Theme"), preset.display_name()),
            category: t("Hızlı Tema", "Quick Theme"),
            action: Rc::new(move || cb(preset)),
        });
    }
    for (tab, title) in [
        (
            "general",
            t(
                "Genel Ayarlar, Dil ve İzinler",
                "General Settings, Language & Permissions",
            ),
        ),
        (
            "privacy",
            t(
                "Gizlilik, KVKK Onayı ve Yerel Veri Temizleme",
                "Privacy, KVKK Consent & Local Data Erasure",
            ),
        ),
        (
            "subagents",
            t(
                "Alt Ajanlar, Beyin Yönlendirici ve Multi-LoRA",
                "Subagents, Brain Router & Multi-LoRA",
            ),
        ),
        (
            "cyber",
            t(
                "Siber Güvenlik Modu (Blaze CyberCore)",
                "Cyber Security Mode (Blaze CyberCore)",
            ),
        ),
        (
            "voice",
            t("Ses Galerisi ve Piper TTS", "Voice Gallery & Piper TTS"),
        ),
        (
            "memory",
            t("Hafıza ve Kalıcı Kurallar", "Memory & Persistent Rules"),
        ),
        (
            "browser",
            t("Google Chrome CDP Tarayıcı", "Google Chrome CDP Browser"),
        ),
        (
            "game_subtitles",
            t(
                "Oyunlarda Otomatik Altyazı Çeviri (MarianMT / NLLB-200)",
                "Automatic Game Subtitle Translation (MarianMT / NLLB-200)",
            ),
        ),
        (
            "digest_proactive",
            t(
                "Periyodik AI Özet (Gmail/Takvim/LinkedIn) & Proaktif Başlangıç",
                "Periodic AI Digest (Gmail/Calendar/LinkedIn) & Proactive Greeting",
            ),
        ),
        ("shortcuts", t("Klavye Kısayolları", "Keyboard Shortcuts")),
    ] {
        let cb = cbs.on_open_settings.clone();
        items.push(PaletteEntry {
            label: title.to_string(),
            category: t("Ayarlar", "Settings"),
            action: Rc::new(move || cb(tab)),
        });
    }
    items.push(PaletteEntry {
        label: t(
            "FireBond Süreklilik Uygulamasını Aç (Cihaz Eşleştirme & Özet)",
            "Open FireBond Continuity App (Device Pairing & Digest)",
        )
        .to_string(),
        category: t("Uygulama", "App"),
        action: Rc::new(|| {
            if let Ok(exe) = std::env::current_exe() {
                let _ = Command::new(exe).arg("firebond-gui").spawn();
            }
        }),
    });
    {
        let cb = cbs.on_new_session.clone();
        items.push(PaletteEntry {
            label: t("Yeni Sohbet Oturumu Başlat", "Start New Chat Session").to_string(),
            category: t("Oturum", "Session"),
            action: cb,
        });
    }
    {
        let cb = cbs.on_return_classic.clone();
        items.push(PaletteEntry {
            label: t(
                "Klasik Omnibar (AI + Uygulama Arama) Görünümüne Dön",
                "Return to Classic Omnibar (AI + App Launcher)",
            )
            .to_string(),
            category: t("Pencere", "Window"),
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
                let emp = Label::new(Some(t(
                    "Eşleşen komut bulunamadı.",
                    "No matching commands found.",
                )));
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

        // Phase 1 Agents & SysDoctor + Phase 2 Plugins & MCP view CLI parsing and history
        assert_eq!(StudioViewId::from_cli_name("agents"), Some(StudioViewId::Agents));
        assert_eq!(StudioViewId::from_cli_name("sysdoctor"), Some(StudioViewId::Agents));
        assert_eq!(StudioViewId::from_cli_name("plugins"), Some(StudioViewId::Plugins));
        assert_eq!(StudioViewId::from_cli_name("mcp"), Some(StudioViewId::Plugins));
        assert!(h.push(StudioViewId::Agents));
        assert!(h.push(StudioViewId::Plugins));
        assert_eq!(h.current(), StudioViewId::Plugins);
        assert_eq!(h.go_back(), Some(StudioViewId::Agents));
    }

    #[test]
    fn cyber_banner_copy_matches_exact_localized_warning() {
        {
            let _g = crate::blazeai::UiLangTestGuard::set(solar_common::UiLang::Tr);
            let (title, sub) = cyber_mode_banner_copy();
            assert_eq!(title, "Şu an chatbot modunda değilsiniz");
            assert_eq!(
                sub,
                "Blaze Siber Güvenlik Denetim Motoru aktif — Yerel Multi-LoRA + Kanıt Doğrulama devrede (Persephone, Stolas, Köz)"
            );
        }
        {
            let _g = crate::blazeai::UiLangTestGuard::set(solar_common::UiLang::En);
            let (title, sub) = cyber_mode_banner_copy();
            assert_eq!(title, "You are not in chatbot mode");
            assert_eq!(
                sub,
                "Blaze Cyber Security Audit Engine active — Local Multi-LoRA + Evidence Gate engaged (Persephone, Stolas, Köz)"
            );
        }
    }

    #[test]
    fn cyber_group_filter_retains_only_eligible_three_characters() {
        let input = vec![
            CompanionCharacter::Solar,
            CompanionCharacter::Stolas,
            CompanionCharacter::Sis,
            CompanionCharacter::Koz,
            CompanionCharacter::Kivilcim,
            CompanionCharacter::Persephone,
        ];
        let filtered = filter_cyber_group_characters(&input);
        assert_eq!(
            filtered,
            vec![
                CompanionCharacter::Stolas,
                CompanionCharacter::Koz,
                CompanionCharacter::Persephone,
            ]
        );
    }

    #[test]
    fn import_blaze_cyber_manifest_json_rejects_non_loopback_and_accepts_valid_manifest() {
        let mut cfg = solar_common::CyberSecurityConfig::default();
        let before = cfg.clone();

        let lan_manifest = r#"{
            "specialist_base_url": "http://192.168.1.50:8081/v1",
            "preset_ini": "/opt/cyber/cyber_models.ini",
            "lora_adapters": {
                "sast_code": "cyber_sast.gguf",
                "vm_probe": "cyber_vm_probe.gguf",
                "cve_web": "cyber_cve_web.gguf",
                "repro_verifier": "cyber_verifier.gguf"
            }
        }"#;
        assert!(import_blaze_cyber_manifest_json(lan_manifest, &mut cfg).is_err());
        assert_eq!(cfg, before);

        let cloud_manifest = r#"{
            "specialist_base_url": "https://api.openai.com/v1",
            "lora_adapters": [
                {"role": "sast_code", "adapter": "cyber_sast.gguf"},
                {"role": "vm_probe", "adapter": "cyber_vm_probe.gguf"},
                {"role": "cve_web", "adapter": "cyber_cve_web.gguf"},
                {"role": "repro_verifier", "adapter": "cyber_verifier.gguf"}
            ]
        }"#;
        assert!(import_blaze_cyber_manifest_json(cloud_manifest, &mut cfg).is_err());
        assert_eq!(cfg, before);

        let missing_lora_manifest = r#"{
            "specialist_base_url": "http://127.0.0.1:8081/v1",
            "lora_adapters": {
                "sast_code": "cyber_sast.gguf"
            }
        }"#;
        assert!(import_blaze_cyber_manifest_json(missing_lora_manifest, &mut cfg).is_err());
        assert_eq!(cfg, before);

        let valid_obj_manifest = r#"{
            "llama_server_preset_path": "/var/lib/blaze/cyber/cyber_models.ini",
            "orchestrator_model": "cybercore-4b-Q4_K_M",
            "specialist_base_model": "cyber-specialist-1.7b-Q4_K_M",
            "specialist_base_url": "http://127.0.0.1:8081/v1",
            "lora_adapters": {
                "sast_code": "cyber_sast.gguf",
                "vm_probe": "cyber_vm_probe.gguf",
                "cve_web": "cyber_cve_web.gguf",
                "repro_verifier": "cyber_verifier.gguf"
            }
        }"#;
        import_blaze_cyber_manifest_json(valid_obj_manifest, &mut cfg).unwrap();
        assert_eq!(
            cfg.llama_server_preset_path,
            "/var/lib/blaze/cyber/cyber_models.ini"
        );
        assert_eq!(cfg.orchestrator.model, "cybercore-4b-Q4_K_M");
        assert_eq!(
            cfg.specialist_base.provider,
            Some(BlazeAiProvider::OpenAiCompatible)
        );
        assert_eq!(cfg.specialist_base.base_url, "http://127.0.0.1:8081/v1");
        assert_eq!(cfg.specialist_base.model, "cyber-specialist-1.7b-Q4_K_M");
        assert_eq!(cfg.lora_sast.lora_adapter, "cyber_sast.gguf");
        assert_eq!(cfg.lora_vm_probe.lora_adapter, "cyber_vm_probe.gguf");
        assert_eq!(cfg.lora_cve_web.lora_adapter, "cyber_cve_web.gguf");
        assert_eq!(cfg.lora_verifier.lora_adapter, "cyber_verifier.gguf");
        assert_eq!(cfg.lora_sast.base_url, "http://127.0.0.1:8081/v1");

        let mut cfg_arr = solar_common::CyberSecurityConfig::default();
        let valid_arr_manifest = r#"{
            "preset_ini": "/opt/cyber/cyber_models.ini",
            "specialist_base_url": "http://localhost:8082/v1",
            "lora_adapters": [
                {"role": "sast_code", "adapter": "custom_sast.gguf"},
                {"role": "vm_probe", "adapter": "custom_vm.gguf"},
                {"role": "cve_web", "adapter": "custom_cve.gguf"},
                {"role": "repro_verifier", "adapter": "custom_ver.gguf"}
            ]
        }"#;
        import_blaze_cyber_manifest_json(valid_arr_manifest, &mut cfg_arr).unwrap();
        assert_eq!(cfg_arr.llama_server_preset_path, "/opt/cyber/cyber_models.ini");
        assert_eq!(cfg_arr.specialist_base.base_url, "http://localhost:8082/v1");
        assert_eq!(cfg_arr.lora_sast.lora_adapter, "custom_sast.gguf");
        assert_eq!(cfg_arr.lora_vm_probe.lora_adapter, "custom_vm.gguf");
        assert_eq!(cfg_arr.lora_cve_web.lora_adapter, "custom_cve.gguf");
        assert_eq!(cfg_arr.lora_verifier.lora_adapter, "custom_ver.gguf");
    }

    #[test]
    fn cyber_port_parser_and_locked_tooltip_obey_invariants() {
        assert_eq!(parse_loopback_port_from_url("http://127.0.0.1:8082/v1"), 8082);
        assert_eq!(parse_loopback_port_from_url("http://[::1]:8089/v1"), 8089);
        assert_eq!(parse_loopback_port_from_url("http://localhost/v1"), 8081);

        for lang in [solar_common::UiLang::Tr, solar_common::UiLang::En] {
            let _g = crate::blazeai::UiLangTestGuard::set(lang);
            let tip = cyber_character_locked_tooltip();
            assert!(tip.contains("Persephone"));
            assert!(tip.contains("Stolas"));
            assert!(tip.contains("Köz"));
            assert!(!tip.contains("/home/"));
            for ch in tip.chars() {
                let code = ch as u32;
                assert!(
                    !(0x1F300..=0x1FAFF).contains(&code) && !(0x2600..=0x27BF).contains(&code),
                    "unexpected emoji char in tooltip: {ch}"
                );
            }
        }
    }

    #[test]
    fn validate_cyber_role_binding_save_rejects_empty_llama_server_even_when_session_is_ollama() {
        let mut cur = OmnibarConfig::default();
        cur.ai_provider = BlazeAiProvider::Ollama;
        cur.ai_custom_base_url = "http://127.0.0.1:11434".to_string();

        let err_orch = validate_cyber_role_binding_save(
            &cur,
            false,
            Some(BlazeAiProvider::OpenAiCompatible),
            "",
        )
        .unwrap_err();
        assert!(
            err_orch.contains("127.0.0.1:8081") || !err_orch.is_empty(),
            "expected helpful loopback rejection error, got: {err_orch}"
        );

        assert!(validate_cyber_role_binding_save(
            &cur,
            true,
            Some(BlazeAiProvider::OpenAiCompatible),
            "",
        )
        .is_err());

        assert!(validate_cyber_role_binding_save(
            &cur,
            false,
            Some(BlazeAiProvider::OpenAiCompatible),
            "http://127.0.0.1:8081/v1",
        )
        .is_ok());

        cur.cyber_security.specialist_base.provider = Some(BlazeAiProvider::OpenAiCompatible);
        cur.cyber_security.specialist_base.base_url = "http://127.0.0.1:8081/v1".to_string();
        assert!(validate_cyber_role_binding_save(
            &cur,
            true,
            Some(BlazeAiProvider::OpenAiCompatible),
            "",
        )
        .is_ok());
    }

    #[test]
    fn managed_llama_server_helpers_enforce_exec_bits_models_max_and_ovmf_patterns() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let dir_nonexec = tmp.path().join("nonexec");
        let dir_exec = tmp.path().join("exec");
        std::fs::create_dir_all(&dir_nonexec).unwrap();
        std::fs::create_dir_all(&dir_exec).unwrap();

        let bad_bin = dir_nonexec.join("llama-server");
        std::fs::write(&bad_bin, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&bad_bin, std::fs::Permissions::from_mode(0o644)).unwrap();

        let good_bin = dir_exec.join("llama-server");
        std::fs::write(&good_bin, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&good_bin, std::fs::Permissions::from_mode(0o755)).unwrap();

        assert_eq!(
            find_llama_server_binary_in(&[dir_nonexec.clone()]),
            None,
            "non-executable file must not be treated as llama-server binary"
        );
        assert_eq!(
            find_llama_server_binary_in(&[dir_nonexec, dir_exec]),
            Some(good_bin)
        );

        let cold_args = build_managed_llama_server_args(
            "/etc/cyber_models.ini",
            8081,
            CyberExecutionProfile::SequentialColdSwap,
        );
        assert!(cold_args.windows(2).any(|w| w == ["--models-max", "1"]));

        let hot_args = build_managed_llama_server_args(
            "/etc/cyber_models.ini",
            8081,
            CyberExecutionProfile::HotDualVram8Gb,
        );
        assert!(hot_args.windows(2).any(|w| w == ["--models-max", "2"]));

        assert_eq!(ovmf_vars_filter_suffixes(), &["fd", "qcow2"]);
        stop_managed_llama_server_if_running();
    }
}
