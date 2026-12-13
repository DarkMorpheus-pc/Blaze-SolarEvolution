// ==============================================================================
// Blaze AI Studio — Multi-Brain Router & Subagent Orchestrator
// - Supports manual brain switching: /usemimobrain, /usedeepseekbrain,
//   /usehybridbrain, /useqwenbrain, /usemathbrain, /useautobrain, /agentloop
// - Auto-routes complex coding/debugging/math tasks through a sequential,
//   VRAM-safe subagent pipeline: Orchestrator -> Coder (MiMo) -> Critic (DeepSeek)
// - Automatically resolves installed Ollama models per role, gracefully falls
//   back to specialized prompts on single-model or cloud setups, and supports
//   per-request Multi-LoRA hot-swap payloads for llama-server OpenAI endpoints.
// ==============================================================================

use crate::agent_stream::LiveTurnEvent;
use crate::blazeai::{
    build_system_prompt_with_brain, execute_single_model_call_streaming, probe_ollama_models,
    BlazeAiSecrets, ChatMessage, ChatRole, MemoryFact,
};
use crate::brain_store::normalize_turkish;
use crate::voice_pipeline::VisionAttachment;
use serde::{Deserialize, Serialize};
use solar_common::{
    t, ui_lang, AiBrainMode, BlazeAiProvider, CompanionCharacter, OmnibarConfig,
    SubagentRoleBinding,
};
use std::time::Instant;

/// Explicit engineering specialization for the core BlazeOS companion roster
/// (Persephone, Stolas, Köz) injected into system prompts during coding/SysDoctor tasks
/// while keeping each character's unique voice and personality intact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RosterEngineeringRole {
    ArchitectAndSysDoctor,
    CoderAndDebugger,
    QaAndAutomation,
}

impl RosterEngineeringRole {
    pub fn for_character(ch: Option<CompanionCharacter>) -> Option<Self> {
        match ch {
            Some(CompanionCharacter::Persephone) => Some(Self::ArchitectAndSysDoctor),
            Some(CompanionCharacter::Stolas) => Some(Self::CoderAndDebugger),
            Some(CompanionCharacter::Koz) => Some(Self::QaAndAutomation),
            _ => None,
        }
    }

    pub fn localized_badge(&self) -> &'static str {
        match self {
            Self::ArchitectAndSysDoctor => t(
                "Baş Mimar & SysDoctor",
                "Lead Architect & SysDoctor",
            ),
            Self::CoderAndDebugger => t(
                "Kodlama & Hata Ayıklama",
                "Coding & Deep Debugger",
            ),
            Self::QaAndAutomation => t(
                "Kaos / QA & Otomasyon",
                "Chaos QA & Fast Automation",
            ),
        }
    }

    pub fn localized_summary(&self) -> &'static str {
        match self {
            Self::ArchitectAndSysDoctor => t(
                "Sistem mimarisi, Blaze SysDoctor tanı raporları, Btrfs/GRUB/SELinux kök neden analizi ve çoklu ajan koordinasyonu.",
                "System architecture, Blaze SysDoctor diagnostics, Btrfs/GRUB/SELinux root-cause analysis, and multi-agent coordination.",
            ),
            Self::CoderAndDebugger => t(
                "Derin kaynak kod incelemesi, hedefli yama/refactoring, Git durum analizi ve adım adım açıklamalı hata ayıklama.",
                "Deep source-code analysis, surgical edits/refactoring, Git inspection, and step-by-step explained debugging.",
            ),
            Self::QaAndAutomation => t(
                "Sert test doğrulaması, regresyon avı, komut/test koşumu, hız optimizasyonu ve güvenlik açığı denetimi.",
                "Adversarial test verification, regression hunting, command/test runs, speed optimization, and security audits.",
            ),
        }
    }

    pub fn prompt_directive(&self) -> &'static str {
        if ui_lang().is_en() {
            match self {
                Self::ArchitectAndSysDoctor => {
                    "ENGINEERING ROLE (Persephone — Lead Architect & BlazeOS SysDoctor): \
                     For coding, OS debugging, boot/Btrfs/systemd/SELinux/Niri diagnostics, or architecture questions, \
                     always inspect real evidence first using [SYS_DEBUG: <probe>], [GIT_INSPECT: status | .], and [READ_FILE: ...]. \
                     Identify the true root cause, protect system bootability and user data, and propose safe, reversible steps."
                }
                Self::CoderAndDebugger => {
                    "ENGINEERING ROLE (Stolas — Deep Coding & Debugging Engine): \
                     Read the relevant source files and git state before proposing edits. Prefer surgical [EDIT_FILE] diffs \
                     over full rewrites, run targeted tests via [RUN_TESTS: title | cmd] when permitted, and clearly explain \
                     why the bug occurred and why the fix holds."
                }
                Self::QaAndAutomation => {
                    "ENGINEERING ROLE (Köz — Adversarial QA & Fast Automation): \
                     Challenge weak assumptions, hunt for edge cases, race conditions, security leaks, and missing tests. \
                     Verify fixes with [RUN_TESTS: title | cmd], [GIT_INSPECT: diff | .], and [SYS_DEBUG: failed_units] before declaring victory."
                }
            }
        } else {
            match self {
                Self::ArchitectAndSysDoctor => {
                    "MÜHENDİSLİK ROLÜ (Persephone — Baş Mimar & BlazeOS SysDoctor): \
                     Kodlama, sistem hata ayıklama, önyükleme/Btrfs/systemd/SELinux/Niri teşhisleri veya mimari kararlarda \
                     önce gerçek veriyi topla ([SISTEM_TESHIS: <probe>], [GIT_DURUM: status | .], [DOSYA_OKU: ...]). \
                     Kök nedeni netleştir, sistemin önyüklenebilirliğini ve kullanıcı verilerini koru, geri alınabilir adımlar öner."
                }
                Self::CoderAndDebugger => {
                    "MÜHENDİSLİK ROLÜ (Stolas — Derin Kodlama & Hata Ayıklama Motoru): \
                     Değişiklik önermeden önce ilgili kaynak dosyaları ve git durumunu oku. Baştan yazmak yerine hedefli [DOSYA_DUZENLE] \
                     yamalarını tercih et, izin varsa [TEST_CALISTIR: başlık | komut] ile doğrula ve hatanın nedenini anlaşılır biçimde açıkla."
                }
                Self::QaAndAutomation => {
                    "MÜHENDİSLİK ROLÜ (Köz — Acımasız QA & Hızlı Otomasyon): \
                     Zayıf varsayımları sorgula; sınır durumlarını, yarış koşullarını, güvenlik sızıntılarını ve eksik testleri yakala. \
                     Başarı ilan etmeden önce [TEST_CALISTIR: başlık | komut], [GIT_DURUM: diff | .] ve [SISTEM_TESHIS: failed_units] ile kanıt topla."
                }
            }
        }
    }
}

pub fn build_engineering_role_directive(ch: Option<CompanionCharacter>) -> Option<&'static str> {
    RosterEngineeringRole::for_character(ch).map(|r| r.prompt_directive())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubagentRole {
    Orchestrator,
    Coder,
    Critic,
    Math,
    Synthesizer,
}

impl SubagentRole {
    pub fn localized_label(&self) -> &'static str {
        match self {
            SubagentRole::Orchestrator => t("Kontrolcü", "Orchestrator"),
            SubagentRole::Coder => t("Kod Yazıcı", "Coder"),
            SubagentRole::Critic => t("Eleştirmen", "Critic"),
            SubagentRole::Math => t("Matematikçi", "Mathematician"),
            SubagentRole::Synthesizer => t("Sentezleyici", "Synthesizer"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SubagentStepLog {
    pub role: String,
    pub brain_label: String,
    pub model_used: String,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub verdict: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub output: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoraRequestSpec {
    pub id: String,
    pub scale: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedRoleTarget {
    pub provider: BlazeAiProvider,
    pub model: String,
    pub brain_label: &'static str,
    pub loras: Vec<LoraRequestSpec>,
    pub keep_alive_override: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubagentRoutePlan {
    /// Standard fast single-turn completion (no extra overhead)
    Direct,
    /// Single specialized brain (e.g. /usemimobrain, /usedeepseekbrain, /usemathbrain)
    SingleBrain {
        brain: AiBrainMode,
        role: SubagentRole,
    },
    /// Multi-step Orchestrator -> Coder (MiMo) -> Critic (DeepSeek) -> (optional revision)
    CoderCriticLoop { include_math: bool },
    /// Hybrid MiMo + DeepSeek: single-pass Multi-LoRA if both LoRAs configured on llama-server,
    /// otherwise 2-stage MiMo Draft -> DeepSeek Critique & Final Synthesis
    HybridBrain,
}

#[derive(Debug, Clone)]
pub struct SubagentPipelineResult {
    pub final_text: String,
    pub thinking_text: String,
    pub steps: Vec<SubagentStepLog>,
    pub brain_badge: String,
}

/// Parses a leading brain/subagent slash command. Returns `(mode, force_loop, remaining_prompt)`.
pub fn parse_brain_slash_command(prompt: &str) -> Option<(AiBrainMode, bool, String)> {
    let trimmed = prompt.trim();
    if !trimmed.starts_with('/') {
        return None;
    }
    let (head, rest) = match trimmed.split_once(char::is_whitespace) {
        Some((h, r)) => (h.trim(), r.trim().to_string()),
        None => (trimmed, String::new()),
    };
    let norm = normalize_turkish(head);
    match norm.as_str() {
        "/usemimobrain" | "/mimo" => Some((AiBrainMode::MiMo, false, rest)),
        "/usedeepseekbrain" | "/deepseek" => Some((AiBrainMode::DeepSeek, false, rest)),
        "/usehybridbrain" | "/hybrid" | "/hibrit" => Some((AiBrainMode::Hybrid, false, rest)),
        "/useqwenbrain" | "/qwen" => Some((AiBrainMode::Qwen, false, rest)),
        "/usemathbrain" | "/math" | "/matematik" => Some((AiBrainMode::Math, false, rest)),
        "/useautobrain" | "/auto" | "/oto" => Some((AiBrainMode::Auto, false, rest)),
        "/agentloop" | "/altajan" | "/subagents" => Some((AiBrainMode::Auto, true, rest)),
        _ => None,
    }
}

/// Fast local heuristic classifier that decides whether a user prompt benefits from
/// multi-step Coder -> Critic orchestration or pure Math reasoning vs direct fast reply.
pub fn prompt_needs_coding_loop(prompt: &str) -> bool {
    let lower = normalize_turkish(prompt);
    let word_count = lower.split_whitespace().count();
    if word_count < 4 && !lower.contains("```") {
        return false;
    }
    let code_signals = [
        "```",
        "rust",
        "cargo",
        "python",
        "javascript",
        "typescript",
        "c++",
        "kotlin",
        "bash",
        "gtk4",
        "qml",
        "refactor",
        "debug",
        "hata ayikla",
        "bug",
        "duzelt",
        "fix",
        "optimize",
        "mimari",
        "architecture",
        "algoritma",
        "algorithm",
        "deadlock",
        "memory leak",
        "bellek sizintisi",
        "async",
        "sql",
        "regex",
        "kod yaz",
        "kodu duzelt",
        "kodu incele",
        "write code",
        "fix code",
        "review code",
        "implement",
        "fonksiyon",
        "struct",
        "compile",
        "derleme",
    ];
    code_signals.iter().any(|sig| lower.contains(sig))
}

pub fn prompt_needs_math_brain(prompt: &str) -> bool {
    let lower = normalize_turkish(prompt);
    let math_signals = [
        "integral",
        "turev",
        "derivative",
        "matris",
        "matrix",
        "denklem",
        "equation",
        "ispat",
        "proof",
        "teorem",
        "theorem",
        "olasilik",
        "probability",
        "kombinasyon",
        "permutasyon",
        "limit ",
        "logaritma",
        "trigonometri",
        "lineer cebir",
        "diferansiyel",
        "eigenvalue",
        "\\boxed",
    ];
    math_signals.iter().any(|sig| lower.contains(sig))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComplexityTier {
    /// Greetings, short questions, or general non-code chat -> Direct single pass
    Trivial,
    /// Focused single-function snippet or math problem -> Single specialist brain (1 call)
    SingleSpecialist,
    /// Multi-step debugging, architecture, concurrency, or security -> Coder + Critic loop
    MultiStepLoop,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComplexityAssessment {
    pub score: f64,
    pub tier: ComplexityTier,
}

/// System-1 fast complexity scorer (inspired by calibrated decision routing): evaluates
/// prompt density, bug/architecture risk signals, and code fences in microseconds so
/// simple snippets use 1 model call while high-risk engineering tasks trigger Coder->Critic.
pub fn score_prompt_complexity(prompt: &str) -> ComplexityAssessment {
    let lower = normalize_turkish(prompt);
    let words = lower.split_whitespace().count();
    if words < 4 && !lower.contains("```") {
        return ComplexityAssessment {
            score: 0.05,
            tier: ComplexityTier::Trivial,
        };
    }

    let mut score = 0.0_f64;
    if words >= 4 {
        score += 0.15;
    }
    if words >= 18 {
        score += 0.15;
    }
    if words >= 40 {
        score += 0.15;
    }
    if lower.contains("```") {
        score += 0.25;
    }

    let high_risk_cues = [
        "refactor",
        "debug",
        "hata",
        "bug",
        "duzelt",
        "fix",
        "optimize",
        "mimari",
        "architecture",
        "algoritma",
        "algorithm",
        "deadlock",
        "memory leak",
        "bellek sizintisi",
        "async",
        "guvenlik",
        "security",
        "kodu incele",
        "review code",
        "compile",
        "derleme",
    ];
    if high_risk_cues.iter().any(|c| lower.contains(c)) {
        score += 0.50;
    } else if prompt_needs_coding_loop(prompt) || prompt_needs_math_brain(prompt) {
        score += 0.30;
    }

    let clamped = score.clamp(0.0, 1.0);
    let tier = if clamped >= 0.60 {
        ComplexityTier::MultiStepLoop
    } else if clamped >= 0.35 {
        ComplexityTier::SingleSpecialist
    } else {
        ComplexityTier::Trivial
    };
    ComplexityAssessment {
        score: clamped,
        tier,
    }
}

/// Caveman internal wire directive for inter-agent critique (ADR-001: cuts subagent-to-subagent
/// output tokens by ~65% without altering the companion persona on the final user-facing turn).
pub fn caveman_subagent_wire_directive() -> &'static str {
    t(
        "[CAVEMAN ALT-AJAN TELGRAF PROTOKOLÜ]: Bu çıktı ara denetim içindir; sıfır selamlama, sıfır nezaket cümlesi, sıfır dolgu kelime. Yalnızca ilk satırda 'ONAYLANDI' veya 'REVIZYON:' ve ardından madde madde 'dosya/konum -> sorun -> net düzeltme' yaz; en alt satıra 'REVIEW blocker=<N> note=<M>' ekle.",
        "[CAVEMAN INTER-AGENT WIRE PROTOCOL]: Internal audit pass only; zero pleasantries, zero preamble, zero filler prose. Output 'APPROVED' or 'REVISION:' on line 1, telegraphic 'location -> defect -> exact fix' bullets, and end with 'REVIEW blocker=<N> note=<M>'.",
    )
}

/// Computes the execution plan given the active `AiBrainMode`, auto-subagent flag, and prompt.
pub fn decide_subagent_route(
    prompt: &str,
    active_mode: AiBrainMode,
    auto_subagents_enabled: bool,
    force_agent_loop: bool,
) -> SubagentRoutePlan {
    if force_agent_loop {
        return SubagentRoutePlan::CoderCriticLoop {
            include_math: prompt_needs_math_brain(prompt),
        };
    }
    match active_mode {
        AiBrainMode::Hybrid => SubagentRoutePlan::HybridBrain,
        AiBrainMode::MiMo => SubagentRoutePlan::SingleBrain {
            brain: AiBrainMode::MiMo,
            role: SubagentRole::Coder,
        },
        AiBrainMode::DeepSeek => SubagentRoutePlan::SingleBrain {
            brain: AiBrainMode::DeepSeek,
            role: SubagentRole::Critic,
        },
        AiBrainMode::Math => SubagentRoutePlan::SingleBrain {
            brain: AiBrainMode::Math,
            role: SubagentRole::Math,
        },
        AiBrainMode::Qwen => SubagentRoutePlan::SingleBrain {
            brain: AiBrainMode::Qwen,
            role: SubagentRole::Orchestrator,
        },
        AiBrainMode::Auto => {
            if !auto_subagents_enabled {
                return SubagentRoutePlan::Direct;
            }
            let cx = score_prompt_complexity(prompt);
            if prompt_needs_coding_loop(prompt) {
                if cx.tier == ComplexityTier::MultiStepLoop {
                    SubagentRoutePlan::CoderCriticLoop {
                        include_math: prompt_needs_math_brain(prompt),
                    }
                } else {
                    SubagentRoutePlan::SingleBrain {
                        brain: AiBrainMode::MiMo,
                        role: SubagentRole::Coder,
                    }
                }
            } else if prompt_needs_math_brain(prompt) {
                SubagentRoutePlan::SingleBrain {
                    brain: AiBrainMode::Math,
                    role: SubagentRole::Math,
                }
            } else {
                SubagentRoutePlan::Direct
            }
        }
    }
}

pub(crate) fn min_vram_mb_for_local_tag(tag: &str) -> u64 {
    let lower = tag.trim().to_ascii_lowercase();
    for tok in lower.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.')) {
        match tok {
            "32b" | "30b" | "27b" | "24b" => return 18_432,
            "16b" | "14b" | "13b" | "12b" => return 10_240,
            "9b" | "8b" | "7b" => return 6_144,
            "4b" | "3b" | "e4b" => return 3_072,
            "2b" | "1.5b" | "1b" | "e2b" | "0.5b" => return 1_536,
            _ => {}
        }
    }
    4_096
}

fn pick_vram_safe_ollama_model(
    installed: &[String],
    patterns: &[&str],
    detected_vram_mb: u64,
    active_model: &str,
) -> Option<String> {
    let active_req = min_vram_mb_for_local_tag(active_model);
    let max_allowed_vram = if detected_vram_mb >= 1_024 {
        detected_vram_mb.saturating_add(768).max(active_req)
    } else {
        // On CPU-only / iGPU machines without dedicated VRAM, never silently upgrade past the
        // user's already-chosen model tier (prevents stalling on cold 7B/8B/14B models).
        active_req.max(3_072)
    };

    for pat in patterns {
        let p_low = pat.to_ascii_lowercase();
        if let Some(found) = installed.iter().find(|m| {
            m.to_ascii_lowercase().contains(&p_low)
                && min_vram_mb_for_local_tag(m) <= max_allowed_vram
        }) {
            return Some(found.clone());
        }
    }
    None
}

fn binding_for_role(cfg: &OmnibarConfig, role: SubagentRole) -> &SubagentRoleBinding {
    match role {
        SubagentRole::Orchestrator | SubagentRole::Synthesizer => &cfg.subagent_router.orchestrator,
        SubagentRole::Coder => &cfg.subagent_router.coder_mimo,
        SubagentRole::Critic => &cfg.subagent_router.critic_deepseek,
        SubagentRole::Math => &cfg.subagent_router.math_deepseek,
    }
}

fn lora_from_binding(binding: &SubagentRoleBinding, fallback_scale_pct: u8) -> Option<LoraRequestSpec> {
    let id = binding.lora_adapter.trim();
    if id.is_empty() {
        return None;
    }
    let pct = if binding.lora_scale_pct == 0 {
        fallback_scale_pct
    } else {
        binding.lora_scale_pct.min(100)
    };
    Some(LoraRequestSpec {
        id: id.to_string(),
        scale: (pct as f64) / 100.0,
    })
}

/// Resolves the concrete provider, model tag, optional llama-server LoRAs, and VRAM-safe
/// `keep_alive` override for a given subagent role using host hardware VRAM probing.
pub fn resolve_target_for_role(
    cfg: &OmnibarConfig,
    role: SubagentRole,
    installed_ollama: &[String],
    switching_between_local_models: bool,
) -> ResolvedRoleTarget {
    let hw = crate::local_ai::HardwareProfile::probe();
    resolve_target_for_role_with_hw(
        cfg,
        role,
        installed_ollama,
        switching_between_local_models,
        hw.ram_mb,
        hw.vram_mb,
    )
}

/// Pure, hardware-parameterized role target resolver (deterministic in unit tests).
pub(crate) fn resolve_target_for_role_with_hw(
    cfg: &OmnibarConfig,
    role: SubagentRole,
    installed_ollama: &[String],
    switching_between_local_models: bool,
    ram_mb: u64,
    vram_mb: u64,
) -> ResolvedRoleTarget {
    let binding = binding_for_role(cfg, role);
    let provider = binding.provider.unwrap_or(cfg.ai_provider);
    let active_model = cfg.effective_ai_model();

    let (brain_label, ollama_priority): (&'static str, &[&str]) = match role {
        SubagentRole::Orchestrator | SubagentRole::Synthesizer => (
            "Qwen",
            &["qwen3.5:4b", "qwen3.5:9b", "qwen3.5", "gemma4", "qwen3"],
        ),
        SubagentRole::Coder => (
            "Xiaomi MiMo",
            &[
                "mimo-7b",
                "mimo-vl",
                "mimo",
                "deepseek-coder",
                "qwen3.5:4b",
                "qwen3.5",
                "qwen3",
            ],
        ),
        SubagentRole::Critic => (
            "DeepSeek",
            &[
                "deepseek-r1:7b",
                "deepseek-r1:8b",
                "deepseek-r1:14b",
                "deepseek-r1:1.5b",
                "deepseek-r1",
                "mimo",
                "qwen3.5:4b",
                "qwen3",
            ],
        ),
        SubagentRole::Math => (
            "DeepSeek Math",
            &[
                "deepseek-math",
                "deepseek-r1:7b",
                "deepseek-r1:1.5b",
                "deepseek-r1",
                "mimo",
                "qwen3.5:4b",
                "qwen3",
            ],
        ),
    };

    let explicit_model = binding.model.trim();
    let model = if !explicit_model.is_empty() {
        explicit_model.to_string()
    } else if provider == BlazeAiProvider::Ollama {
        pick_vram_safe_ollama_model(installed_ollama, ollama_priority, vram_mb, &active_model)
            .unwrap_or_else(|| active_model.clone())
    } else {
        active_model
    };

    let mut loras = Vec::new();
    if provider == BlazeAiProvider::OpenAiCompatible {
        if let Some(spec) = lora_from_binding(binding, 100) {
            loras.push(spec);
        }
    }

    let keep_alive_override = if provider == BlazeAiProvider::Ollama
        && cfg.subagent_router.sequential_vram_guard
        && switching_between_local_models
    {
        Some(
            crate::local_ai::recommend_cache_aware_keep_alive(ram_mb, vram_mb, true).to_string(),
        )
    } else {
        None
    };

    ResolvedRoleTarget {
        provider,
        model,
        brain_label,
        loras,
        keep_alive_override,
    }
}

/// Resolves combined Multi-LoRA specs for `/usehybridbrain` when running against an
/// OpenAI-compatible `llama-server` that exposes both MiMo and DeepSeek LoRA adapters.
pub fn resolve_hybrid_multi_lora(cfg: &OmnibarConfig) -> Vec<LoraRequestSpec> {
    if cfg.ai_provider != BlazeAiProvider::OpenAiCompatible {
        return Vec::new();
    }
    let mut specs = Vec::new();
    if let Some(mut mimo) = lora_from_binding(&cfg.subagent_router.coder_mimo, 50) {
        if cfg.subagent_router.coder_mimo.lora_scale_pct == 100 {
            mimo.scale = 0.5;
        }
        specs.push(mimo);
    }
    if let Some(mut ds) = lora_from_binding(&cfg.subagent_router.critic_deepseek, 50) {
        if cfg.subagent_router.critic_deepseek.lora_scale_pct == 100 {
            ds.scale = 0.5;
        }
        specs.push(ds);
    }
    if specs.len() >= 2 {
        specs
    } else {
        Vec::new()
    }
}

/// Returns the specialized TR/EN system directive for a subagent role or brain mode.
pub fn role_brain_directive(role: SubagentRole) -> &'static str {
    match role {
        SubagentRole::Orchestrator => t(
            "ALT AJAN ROLÜ — Kontrolcü (Qwen): Görevi net parçalara ayır, gereksiz uzatma yapmadan yüksek kaliteli ve doğrudan çözüm koordine et.",
            "SUBAGENT ROLE — Orchestrator (Qwen): Decompose the task crisply and coordinate a direct, high-quality solution without filler.",
        ),
        SubagentRole::Coder => t(
            "ALT AJAN ROLÜ — Kod Yazıcı (Xiaomi MiMo): Temiz, derlenebilir, modern ve kenar durumlarını hesaba katan somut kod/algoritma üret. Açıklamaları kısa ve net tut.",
            "SUBAGENT ROLE — Coder (Xiaomi MiMo): Produce clean, compilable, idiomatic code and algorithms handling edge cases. Keep explanations crisp and focused.",
        ),
        SubagentRole::Critic => t(
            "ALT AJAN ROLÜ — Eleştirmen (DeepSeek): Önerilen çözümü veya kodu acımasız bir mühendislik denetimiyle incele; mantık hatalarını, bellek/güvenlik açıklarını ve kenar durumlarını yakala. Eğer sorun yoksa ilk satıra 'ONAYLANDI' yaz; kritik hata varsa ilk satıra 'REVIZYON:' yazıp somut düzeltmeleri maddeler hâlinde ver.",
            "SUBAGENT ROLE — Critic (DeepSeek): Audit the proposed code/solution rigorously for logic bugs, memory/security flaws, and edge cases. If sound, start line 1 with 'APPROVED'; if flawed, start line 1 with 'REVISION:' and list concrete fixes.",
        ),
        SubagentRole::Math => t(
            "ALT AJAN ROLÜ — Matematikçi (DeepSeek-Math): Adım adım sembolik ve sayısal mantık yürüt, her ara adımı doğrula ve nihai sonucu netçe vurgula.",
            "SUBAGENT ROLE — Mathematician (DeepSeek-Math): Reason step by step symbolically and numerically, verify intermediate steps, and highlight the final result clearly.",
        ),
        SubagentRole::Synthesizer => t(
            "ALT AJAN ROLÜ — Sentezleyici: Kod Yazıcı taslağını ve Eleştirmen bulgularını birleştirerek kullanıcıya tek, kusursuz, hemen uygulanabilir nihai yanıtı sun.",
            "SUBAGENT ROLE — Synthesizer: Merge the Coder draft and Critic findings into one clean, verified, immediately actionable final answer for the user.",
        ),
    }
}

fn clone_cfg_for_target(base: &OmnibarConfig, target: &ResolvedRoleTarget) -> OmnibarConfig {
    let mut c = base.clone();
    c.ai_provider = target.provider;
    c.ai_model = target.model.clone();
    if let Some(ref ka) = target.keep_alive_override {
        c.ai_local_keep_alive = ka.clone();
    }
    c
}

fn compact_step_summary(text: &str, max_chars: usize) -> String {
    let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut it = clean.chars();
    let head: String = it.by_ref().take(max_chars).collect();
    if it.next().is_some() {
        format!("{}...", head.trim_end())
    } else {
        head
    }
}

pub(crate) fn critic_requested_revision(critic_reply: &str) -> bool {
    // 1. Honor deterministic Caveman / Trust Harness verdict line (`REVIEW blocker=<N> note=<M>`)
    for line in critic_reply.lines().rev() {
        let norm_line = normalize_turkish(line).trim().to_string();
        if let Some(idx) = norm_line.find("blocker=") {
            let tail = &norm_line[idx + "blocker=".len()..];
            let digits: String = tail.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(blockers) = digits.parse::<usize>() {
                if blockers > 0 {
                    return true;
                }
            }
        }
    }

    // 2. Strip leading Markdown punctuation (`**REVISION:**`, `# ONAYLANDI`, etc.) on line 1
    let raw_first = critic_reply
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("");
    let cleaned_first = raw_first
        .trim()
        .trim_start_matches(|c: char| matches!(c, '*' | '#' | '_' | '`' | '>' | '-' | ' '));
    let first_line = normalize_turkish(cleaned_first);
    if first_line.starts_with("onaylandi") || first_line.starts_with("approved") {
        return false;
    }
    first_line.starts_with("revizyon")
        || first_line.starts_with("revision")
        || first_line.contains("kritik hata")
        || first_line.contains("critical bug")
}

/// Executes the chosen subagent / multi-brain route off the GTK main thread.
/// Returns `Ok(None)` when `route == Direct` so `blazeai.rs` runs its standard single-turn tool loop.
#[allow(clippy::too_many_arguments)]
pub fn execute_subagent_route(
    cfg: &OmnibarConfig,
    secrets: &BlazeAiSecrets,
    memory_facts: &[MemoryFact],
    extra_context: &str,
    history: &[ChatMessage],
    latest_prompt: &str,
    visions: &[VisionAttachment],
    route: &SubagentRoutePlan,
    live_tx: Option<&async_channel::Sender<LiveTurnEvent>>,
) -> Result<Option<SubagentPipelineResult>, String> {
    if matches!(route, SubagentRoutePlan::Direct) {
        return Ok(None);
    }

    let emit_phase = |label: String| {
        if let Some(tx) = live_tx {
            let _ = tx.try_send(LiveTurnEvent::PhaseChanged(label));
        }
    };

    let installed_ollama = if cfg.ai_provider == BlazeAiProvider::Ollama
        || cfg.subagent_router.coder_mimo.provider == Some(BlazeAiProvider::Ollama)
        || cfg.subagent_router.critic_deepseek.provider == Some(BlazeAiProvider::Ollama)
        || cfg.subagent_router.math_deepseek.provider == Some(BlazeAiProvider::Ollama)
    {
        probe_ollama_models(&cfg.effective_ai_base_url()).unwrap_or_default()
    } else {
        Vec::new()
    };

    match route {
        SubagentRoutePlan::Direct => Ok(None),

        SubagentRoutePlan::SingleBrain { brain, role } => {
            let target = resolve_target_for_role(cfg, *role, &installed_ollama, false);
            let step_cfg = clone_cfg_for_target(cfg, &target);
            emit_phase(format!(
                "{} · {}...",
                brain.short_label(),
                target.model
            ));
            let ctx = if extra_context.trim().is_empty() {
                role_brain_directive(*role).to_string()
            } else {
                format!("{}\n\n{}", extra_context, role_brain_directive(*role))
            };
            let sys = build_system_prompt_with_brain(&step_cfg, memory_facts, &ctx);
            let t0 = Instant::now();
            let (reply, thinking) = execute_single_model_call_streaming(
                &step_cfg,
                secrets,
                &sys,
                history,
                visions,
                &target.loras,
                live_tx,
                true,
            )?;
            let elapsed = t0.elapsed().as_millis() as u64;
            let step = SubagentStepLog {
                role: role.localized_label().to_string(),
                brain_label: target.brain_label.to_string(),
                model_used: target.model.clone(),
                duration_ms: elapsed,
                verdict: t("Aktif Beyin", "Active Brain").to_string(),
                summary: compact_step_summary(&reply, 140),
                output: reply.chars().take(1200).collect(),
            };
            Ok(Some(SubagentPipelineResult {
                final_text: reply,
                thinking_text: thinking,
                steps: vec![step],
                brain_badge: format!("{} · {}", brain.short_label(), target.model),
            }))
        }

        SubagentRoutePlan::HybridBrain => {
            // Fast path: llama-server Multi-LoRA single-pass blending (50% MiMo + 50% DeepSeek)
            let hybrid_loras = resolve_hybrid_multi_lora(cfg);
            if !hybrid_loras.is_empty() {
                emit_phase(
                    t(
                        "Hibrit Multi-LoRA (MiMo + DeepSeek) yanıt üretiyor...",
                        "Hybrid Multi-LoRA (MiMo + DeepSeek) generating...",
                    )
                    .to_string(),
                );
                let directive = t(
                    "HİBRİT BEYİN (Multi-LoRA: %50 MiMo + %50 DeepSeek): Hem temiz/hızlı kod üret hem de kenar durumlarını ve mantık tutarlılığını tek geçişte doğrula.",
                    "HYBRID BRAIN (Multi-LoRA: 50% MiMo + 50% DeepSeek): Generate clean code while verifying edge cases and logical soundness in a single pass.",
                );
                let ctx = if extra_context.trim().is_empty() {
                    directive.to_string()
                } else {
                    format!("{}\n\n{}", extra_context, directive)
                };
                let sys = build_system_prompt_with_brain(cfg, memory_facts, &ctx);
                let t0 = Instant::now();
                let (reply, thinking) = execute_single_model_call_streaming(
                    cfg,
                    secrets,
                    &sys,
                    history,
                    visions,
                    &hybrid_loras,
                    live_tx,
                    true,
                )?;
                let elapsed = t0.elapsed().as_millis() as u64;
                let step = SubagentStepLog {
                    role: t("Hibrit Multi-LoRA", "Hybrid Multi-LoRA").to_string(),
                    brain_label: "MiMo + DeepSeek".to_string(),
                    model_used: cfg.effective_ai_model(),
                    duration_ms: elapsed,
                    verdict: t("Çoklu LoRA", "Multi-LoRA").to_string(),
                    summary: compact_step_summary(&reply, 140),
                    output: reply.chars().take(1200).collect(),
                };
                return Ok(Some(SubagentPipelineResult {
                    final_text: reply,
                    thinking_text: thinking,
                    steps: vec![step],
                    brain_badge: format!(
                        "{} · Multi-LoRA",
                        AiBrainMode::Hybrid.short_label()
                    ),
                }));
            }

            // Standard Hybrid: single-pass when both roles share one local Ollama model,
            // otherwise 2-stage streaming MiMo Coder draft -> DeepSeek Critic & Final Synthesis.
            run_coder_critic_stages(
                cfg,
                secrets,
                memory_facts,
                extra_context,
                history,
                latest_prompt,
                visions,
                &installed_ollama,
                false,
                true,
                live_tx,
            )
            .map(Some)
        }

        SubagentRoutePlan::CoderCriticLoop { include_math } => run_coder_critic_stages(
            cfg,
            secrets,
            memory_facts,
            extra_context,
            history,
            latest_prompt,
            visions,
            &installed_ollama,
            *include_math,
            false,
            live_tx,
        )
        .map(Some),
    }
}

#[allow(clippy::too_many_arguments)]
fn run_coder_critic_stages(
    cfg: &OmnibarConfig,
    secrets: &BlazeAiSecrets,
    memory_facts: &[MemoryFact],
    extra_context: &str,
    history: &[ChatMessage],
    latest_prompt: &str,
    visions: &[VisionAttachment],
    installed_ollama: &[String],
    include_math: bool,
    is_hybrid_mode: bool,
    live_tx: Option<&async_channel::Sender<LiveTurnEvent>>,
) -> Result<SubagentPipelineResult, String> {
    let mut steps: Vec<SubagentStepLog> = Vec::new();
    let mut combined_thinking = String::new();
    let emit_phase = |label: String| {
        if let Some(tx) = live_tx {
            let _ = tx.try_send(LiveTurnEvent::PhaseChanged(label));
        }
    };

    // Determine whether local Ollama will swap between distinct models (enables VRAM guard)
    let coder_probe = resolve_target_for_role(cfg, SubagentRole::Coder, installed_ollama, false);
    let critic_role = if include_math {
        SubagentRole::Math
    } else {
        SubagentRole::Critic
    };
    let critic_probe = resolve_target_for_role(cfg, critic_role, installed_ollama, false);
    let swaps_local = coder_probe.provider == BlazeAiProvider::Ollama
        && critic_probe.provider == BlazeAiProvider::Ollama
        && coder_probe.model != critic_probe.model;

    let coder_target =
        resolve_target_for_role(cfg, SubagentRole::Coder, installed_ollama, swaps_local);
    let critic_target =
        resolve_target_for_role(cfg, critic_role, installed_ollama, swaps_local);

    // Single-model local Hybrid optimization: when both MiMo and DeepSeek resolve to the exact
    // same local Ollama weights (e.g., 4 GB VRAM / single-model setup), execute one streaming
    // Hybrid Synthesis pass instead of blocking for two back-to-back local passes.
    if is_hybrid_mode
        && coder_target.provider == BlazeAiProvider::Ollama
        && critic_target.provider == BlazeAiProvider::Ollama
        && coder_target.model == critic_target.model
    {
        let hybrid_cfg = clone_cfg_for_target(cfg, &coder_target);
        emit_phase(format!(
            "{} · {}...",
            t("Hibrit Sentez", "Hybrid Synthesis"),
            coder_target.model
        ));
        let directive = t(
            "HİBRİT BEYİN (Tek Geçişli Sentez + Öz-Denetim): Önce çözümü tasarla, ardından kendi çözümündeki olası kenar durumlarını, mantık/güvenlik hatalarını içsel olarak denetle ve kullanıcıya doğrudan temiz, doğrulanmış nihai yanıtı ver.",
            "HYBRID BRAIN (Single-Pass Synthesis + Self-Audit): Design the solution, rigorously self-audit for edge cases and logic/security flaws internally, and output one clean, verified final answer directly.",
        );
        let ctx = if extra_context.trim().is_empty() {
            directive.to_string()
        } else {
            format!("{}\n\n{}", extra_context, directive)
        };
        let sys = build_system_prompt_with_brain(&hybrid_cfg, memory_facts, &ctx);
        let t0 = Instant::now();
        let (reply, thinking) = execute_single_model_call_streaming(
            &hybrid_cfg,
            secrets,
            &sys,
            history,
            visions,
            &coder_target.loras,
            live_tx,
            true,
        )?;
        let step = SubagentStepLog {
            role: t("Hibrit Öz-Denetim", "Hybrid Self-Audit").to_string(),
            brain_label: "MiMo + DeepSeek".to_string(),
            model_used: coder_target.model.clone(),
            duration_ms: t0.elapsed().as_millis() as u64,
            verdict: t("Tek Geçiş Doğrulandı", "Single-Pass Verified").to_string(),
            summary: compact_step_summary(&reply, 140),
            output: reply.chars().take(1600).collect(),
        };
        return Ok(SubagentPipelineResult {
            final_text: reply,
            thinking_text: thinking,
            steps: vec![step],
            brain_badge: format!("{} · {}", AiBrainMode::Hybrid.short_label(), coder_target.model),
        });
    }

    // Step 1: Coder (Xiaomi MiMo / DeepSeek-Coder) produces concrete solution draft
    let coder_cfg = clone_cfg_for_target(cfg, &coder_target);
    emit_phase(format!(
        "[1/2] {} ({})...",
        SubagentRole::Coder.localized_label(),
        coder_target.model
    ));
    let coder_ctx = if extra_context.trim().is_empty() {
        role_brain_directive(SubagentRole::Coder).to_string()
    } else {
        format!(
            "{}\n\n{}",
            extra_context,
            role_brain_directive(SubagentRole::Coder)
        )
    };
    let coder_sys = build_system_prompt_with_brain(&coder_cfg, memory_facts, &coder_ctx);
    let t_coder = Instant::now();
    let (draft_reply, draft_think) = execute_single_model_call_streaming(
        &coder_cfg,
        secrets,
        &coder_sys,
        history,
        visions,
        &coder_target.loras,
        live_tx,
        !is_hybrid_mode,
    )?;
    if !draft_think.trim().is_empty() {
        combined_thinking.push_str(&format!(
            "[{} · {}]\n{}\n",
            SubagentRole::Coder.localized_label(),
            coder_target.model,
            draft_think.trim()
        ));
    }
    steps.push(SubagentStepLog {
        role: SubagentRole::Coder.localized_label().to_string(),
        brain_label: coder_target.brain_label.to_string(),
        model_used: coder_target.model.clone(),
        duration_ms: t_coder.elapsed().as_millis() as u64,
        verdict: t("Taslak Üretildi", "Draft Produced").to_string(),
        summary: compact_step_summary(&draft_reply, 140),
        output: draft_reply.chars().take(1600).collect(),
    });

    // Step 2: Critic (DeepSeek-R1 / DeepSeek-Math) audits draft for bugs, security & edge cases
    let critic_cfg = clone_cfg_for_target(cfg, &critic_target);
    emit_phase(format!(
        "[2/2] {} ({})...",
        critic_role.localized_label(),
        critic_target.model
    ));
    let critic_directive_owned = if is_hybrid_mode {
        t(
            "HİBRİT ELEŞTİRMEN & SENTEZ (DeepSeek): Aşağıdaki MiMo taslağını denetle; hata veya eksikleri doğrudan düzelterek kullanıcıya sunulacak temiz, doğrulanmış nihai çözümü yaz. Eğer taslak zaten kusursuzsa ilk satıra 'ONAYLANDI' yazıp temizleştirilmiş nihai cevabı ver.",
            "HYBRID CRITIC & SYNTHESIS (DeepSeek): Audit the MiMo draft below; fix any defects directly and output the clean, verified final answer for the user. If the draft is already sound, start line 1 with 'APPROVED' followed by the polished answer.",
        )
        .to_string()
    } else {
        format!(
            "{}\n\n{}",
            role_brain_directive(critic_role),
            caveman_subagent_wire_directive()
        )
    };
    let critic_sys =
        build_system_prompt_with_brain(&critic_cfg, memory_facts, &critic_directive_owned);
    let critic_prompt = if ui_lang().is_tr() {
        format!(
            "Kullanıcı isteği:\n{}\n\nKod Yazıcı ({}) taslağı:\n{}\n\nLütfen bu çözümü denetle.",
            latest_prompt, coder_target.model, draft_reply
        )
    } else {
        format!(
            "User request:\n{}\n\nCoder ({}) draft:\n{}\n\nPlease audit this solution.",
            latest_prompt, coder_target.model, draft_reply
        )
    };
    let critic_hist = vec![ChatMessage {
        role: ChatRole::User,
        content: critic_prompt,
        timestamp: chrono::Local::now().to_rfc3339(),
        speaker_name: t("Kontrolcü", "Orchestrator").to_string(),
        character_id: None,
        model_tag: String::new(),
        suggested_actions: Vec::new(),
        thinking_text: String::new(),
        file_proposals: Vec::new(),
        web_links: Vec::new(),
        command_proposals: Vec::new(),
        tool_steps: Vec::new(),
        plan_cards: Vec::new(),
        subagent_steps: Vec::new(),
        generated_images: Vec::new(),
        attached_image_count: 0,
        changed_files: Vec::new(),
        grill_cards: Vec::new(),
        character_learnings: Vec::new(),
        duration_secs: 0,
    }];
    let t_critic = Instant::now();
    let (critic_reply, critic_think) = execute_single_model_call_streaming(
        &critic_cfg,
        secrets,
        &critic_sys,
        &critic_hist,
        &[],
        &critic_target.loras,
        live_tx,
        is_hybrid_mode,
    )?;
    if !critic_think.trim().is_empty() {
        combined_thinking.push_str(&format!(
            "\n[{} · {}]\n{}\n",
            critic_role.localized_label(),
            critic_target.model,
            critic_think.trim()
        ));
    }

    let needs_revision = !is_hybrid_mode && critic_requested_revision(&critic_reply);
    steps.push(SubagentStepLog {
        role: critic_role.localized_label().to_string(),
        brain_label: critic_target.brain_label.to_string(),
        model_used: critic_target.model.clone(),
        duration_ms: t_critic.elapsed().as_millis() as u64,
        verdict: if needs_revision {
            t("Revizyon İstendi", "Revision Requested").to_string()
        } else {
            t("Onaylandı", "Approved").to_string()
        },
        summary: compact_step_summary(&critic_reply, 140),
        output: critic_reply.chars().take(1600).collect(),
    });

    // Step 3 (only if Critic flagged concrete defects in non-hybrid loop): Coder applies fixes
    let final_text = if needs_revision {
        if let Some(tx) = live_tx {
            let _ = tx.try_send(LiveTurnEvent::AnswerReset);
        }
        emit_phase(format!(
            "[3/3] {} ({})...",
            SubagentRole::Synthesizer.localized_label(),
            coder_target.model
        ));
        let rev_prompt = if ui_lang().is_tr() {
            format!(
                "Orijinal istek:\n{}\n\nÖnceki taslağın:\n{}\n\nEleştirmen ({}) bulguları:\n{}\n\nTüm eleştirmen bulgularını giderip kullanıcıya tek, eksiksiz ve temiz nihai cevabı ver.",
                latest_prompt, draft_reply, critic_target.model, critic_reply
            )
        } else {
            format!(
                "Original request:\n{}\n\nYour previous draft:\n{}\n\nCritic ({}) findings:\n{}\n\nFix every issue raised by the critic and present one clean, complete final answer.",
                latest_prompt, draft_reply, critic_target.model, critic_reply
            )
        };
        let rev_hist = vec![ChatMessage {
            role: ChatRole::User,
            content: rev_prompt,
            timestamp: chrono::Local::now().to_rfc3339(),
            speaker_name: t("Kontrolcü", "Orchestrator").to_string(),
            character_id: None,
            model_tag: String::new(),
            suggested_actions: Vec::new(),
            thinking_text: String::new(),
            file_proposals: Vec::new(),
            web_links: Vec::new(),
            command_proposals: Vec::new(),
            tool_steps: Vec::new(),
            plan_cards: Vec::new(),
            subagent_steps: Vec::new(),
            generated_images: Vec::new(),
            attached_image_count: 0,
            changed_files: Vec::new(),
            grill_cards: Vec::new(),
            character_learnings: Vec::new(),
            duration_secs: 0,
        }];
        let synth_ctx = if extra_context.trim().is_empty() {
            role_brain_directive(SubagentRole::Synthesizer).to_string()
        } else {
            format!(
                "{}\n\n{}",
                extra_context,
                role_brain_directive(SubagentRole::Synthesizer)
            )
        };
        let synth_sys = build_system_prompt_with_brain(&coder_cfg, memory_facts, &synth_ctx);
        let t_rev = Instant::now();
        let (fixed_reply, rev_think) = execute_single_model_call_streaming(
            &coder_cfg,
            secrets,
            &synth_sys,
            &rev_hist,
            &[],
            &coder_target.loras,
            live_tx,
            true,
        )?;
        if !rev_think.trim().is_empty() {
            combined_thinking.push_str(&format!(
                "\n[{} · {}]\n{}\n",
                SubagentRole::Synthesizer.localized_label(),
                coder_target.model,
                rev_think.trim()
            ));
        }
        steps.push(SubagentStepLog {
            role: SubagentRole::Synthesizer.localized_label().to_string(),
            brain_label: coder_target.brain_label.to_string(),
            model_used: coder_target.model.clone(),
            duration_ms: t_rev.elapsed().as_millis() as u64,
            verdict: t("Düzeltildi & Onaylandı", "Fixed & Verified").to_string(),
            summary: compact_step_summary(&fixed_reply, 140),
            output: fixed_reply.chars().take(1600).collect(),
        });
        fixed_reply
    } else if is_hybrid_mode {
        // Strip leading APPROVED / ONAYLANDI line if present in hybrid synthesis output
        let trimmed = critic_reply.trim();
        let first_norm = normalize_turkish(trimmed.lines().next().unwrap_or(""));
        if first_norm == "onaylandi" || first_norm == "approved" {
            let rest = trimmed
                .split_once('\n')
                .map(|(_, r)| r.trim())
                .unwrap_or("");
            if rest.is_empty() {
                draft_reply
            } else {
                rest.to_string()
            }
        } else {
            critic_reply
        }
    } else {
        draft_reply
    };

    let badge = format!("{} -> {}", coder_target.brain_label, critic_target.brain_label);
    Ok(SubagentPipelineResult {
        final_text,
        thinking_text: combined_thinking.trim().to_string(),
        steps,
        brain_badge: badge,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_brain_and_agentloop_slash_commands() {
        assert_eq!(
            parse_brain_slash_command("/usemimobrain Rust async kodu yaz"),
            Some((AiBrainMode::MiMo, false, "Rust async kodu yaz".to_string()))
        );
        assert_eq!(
            parse_brain_slash_command("/usedeepseekbrain"),
            Some((AiBrainMode::DeepSeek, false, String::new()))
        );
        assert_eq!(
            parse_brain_slash_command("/usehybridbrain deadlock çöz"),
            Some((AiBrainMode::Hybrid, false, "deadlock çöz".to_string()))
        );
        assert_eq!(
            parse_brain_slash_command("/useqwenbrain"),
            Some((AiBrainMode::Qwen, false, String::new()))
        );
        assert_eq!(
            parse_brain_slash_command("/usemathbrain integral x^2 dx"),
            Some((AiBrainMode::Math, false, "integral x^2 dx".to_string()))
        );
        assert_eq!(
            parse_brain_slash_command("/agentloop refactor config.rs"),
            Some((AiBrainMode::Auto, true, "refactor config.rs".to_string()))
        );
        assert_eq!(parse_brain_slash_command("merhaba nasılsın"), None);
    }

    #[test]
    fn route_classifier_keeps_trivial_chat_direct_and_routes_coding_and_math() {
        assert_eq!(
            decide_subagent_route("Selam naber?", AiBrainMode::Auto, true, false),
            SubagentRoutePlan::Direct
        );
        assert_eq!(
            decide_subagent_route(
                "Rust kodumdaki async deadlock hatasını düzelt",
                AiBrainMode::Auto,
                true,
                false
            ),
            SubagentRoutePlan::CoderCriticLoop {
                include_math: false
            }
        );
        assert_eq!(
            decide_subagent_route(
                "Bu integral ve diferansiyel denklemin ispatını adım adım çöz",
                AiBrainMode::Auto,
                true,
                false
            ),
            SubagentRoutePlan::SingleBrain {
                brain: AiBrainMode::Math,
                role: SubagentRole::Math
            }
        );
        assert_eq!(
            decide_subagent_route("Merhaba", AiBrainMode::Hybrid, false, false),
            SubagentRoutePlan::HybridBrain
        );
        assert_eq!(
            decide_subagent_route(
                "Rust kodumdaki async deadlock hatasını düzelt",
                AiBrainMode::Auto,
                false,
                false
            ),
            SubagentRoutePlan::Direct
        );
        // Simple 1-function snippet uses 1-pass SingleSpecialist instead of burning 3 turns
        assert_eq!(
            decide_subagent_route(
                "Rust ile kısa toplama fonksiyonu yaz",
                AiBrainMode::Auto,
                true,
                false
            ),
            SubagentRoutePlan::SingleBrain {
                brain: AiBrainMode::MiMo,
                role: SubagentRole::Coder
            }
        );
        assert!(caveman_subagent_wire_directive().contains("REVIEW blocker="));
        assert!(critic_requested_revision(
            "**REVISION:** missing bounds check\nREVIEW blocker=1 note=0"
        ));
        assert!(critic_requested_revision(
            "APPROVED\nREVIEW blocker=2 note=1"
        ));
        assert!(!critic_requested_revision(
            "**ONAYLANDI**\nREVIEW blocker=0 note=2"
        ));
    }

    #[test]
    fn role_resolver_picks_installed_mimo_deepseek_qwen_and_multi_lora() {
        let mut cfg = OmnibarConfig::default();
        cfg.ai_provider = BlazeAiProvider::Ollama;
        cfg.ai_model = "qwen3.5:4b".to_string();
        let installed = vec![
            "qwen3.5:4b".to_string(),
            "deepseek-r1:7b".to_string(),
            "hf.co/jedisct1/MiMo-7B-RL-GGUF:Q4_K_M".to_string(),
            "hf.co/QuantFactory/deepseek-math-7b-rl-GGUF:Q4_K_M".to_string(),
        ];

        let coder = resolve_target_for_role_with_hw(
            &cfg,
            SubagentRole::Coder,
            &installed,
            true,
            16_384,
            8_192,
        );
        assert_eq!(coder.model, "hf.co/jedisct1/MiMo-7B-RL-GGUF:Q4_K_M");
        assert!(matches!(coder.keep_alive_override.as_deref(), Some("30s" | "5m")));

        let critic = resolve_target_for_role_with_hw(
            &cfg,
            SubagentRole::Critic,
            &installed,
            true,
            16_384,
            8_192,
        );
        assert_eq!(critic.model, "deepseek-r1:7b");

        let math = resolve_target_for_role_with_hw(
            &cfg,
            SubagentRole::Math,
            &installed,
            false,
            16_384,
            8_192,
        );
        assert_eq!(math.model, "hf.co/QuantFactory/deepseek-math-7b-rl-GGUF:Q4_K_M");
        assert_eq!(math.keep_alive_override, None);

        // Low-VRAM (4 GiB) or CPU-only (0 MiB) MUST skip cold 7B/8B/14B models that stall on CPU
        // and prefer VRAM-safe 1.5B or the user's warm 4B model, unless explicitly pinned.
        let installed_mixed = vec![
            "qwen3.5:4b".to_string(),
            "deepseek-r1:8b".to_string(),
            "deepseek-r1:14b".to_string(),
            "deepseek-r1:1.5b".to_string(),
            "hf.co/jedisct1/MiMo-7B-RL-GGUF:Q4_K_M".to_string(),
        ];
        let low_vram_critic = resolve_target_for_role_with_hw(
            &cfg,
            SubagentRole::Critic,
            &installed_mixed,
            false,
            16_384,
            4_096,
        );
        assert_eq!(low_vram_critic.model, "deepseek-r1:1.5b");

        let cpu_only_coder = resolve_target_for_role_with_hw(
            &cfg,
            SubagentRole::Coder,
            &installed_mixed,
            false,
            16_384,
            0,
        );
        assert_eq!(cpu_only_coder.model, "qwen3.5:4b");

        // Explicit user binding still overrides VRAM auto-guard
        let mut pinned_cfg = cfg.clone();
        pinned_cfg.subagent_router.critic_deepseek.model = "deepseek-r1:8b".to_string();
        let pinned_critic = resolve_target_for_role_with_hw(
            &pinned_cfg,
            SubagentRole::Critic,
            &installed_mixed,
            false,
            16_384,
            4_096,
        );
        assert_eq!(pinned_critic.model, "deepseek-r1:8b");

        // Single-model fallback when only one model exists
        let solo = resolve_target_for_role_with_hw(
            &cfg,
            SubagentRole::Critic,
            &["llama3.2".to_string()],
            false,
            16_384,
            8_192,
        );
        assert_eq!(solo.model, "qwen3.5:4b");

        // Multi-LoRA blending on OpenAI-compatible llama-server
        cfg.ai_provider = BlazeAiProvider::OpenAiCompatible;
        cfg.subagent_router.coder_mimo.lora_adapter = "mimo_brain.gguf".to_string();
        cfg.subagent_router.critic_deepseek.lora_adapter = "deepseek_brain.gguf".to_string();
        let hybrid = resolve_hybrid_multi_lora(&cfg);
        assert_eq!(hybrid.len(), 2);
        assert_eq!(hybrid[0].id, "mimo_brain.gguf");
        assert_eq!(hybrid[0].scale, 0.5);
        assert_eq!(hybrid[1].id, "deepseek_brain.gguf");
        assert_eq!(hybrid[1].scale, 0.5);
    }

    #[test]
    fn roster_engineering_roles_cover_persephone_stolas_koz() {
        assert_eq!(
            RosterEngineeringRole::for_character(Some(CompanionCharacter::Persephone)),
            Some(RosterEngineeringRole::ArchitectAndSysDoctor)
        );
        assert_eq!(
            RosterEngineeringRole::for_character(Some(CompanionCharacter::Stolas)),
            Some(RosterEngineeringRole::CoderAndDebugger)
        );
        assert_eq!(
            RosterEngineeringRole::for_character(Some(CompanionCharacter::Koz)),
            Some(RosterEngineeringRole::QaAndAutomation)
        );
        assert_eq!(
            RosterEngineeringRole::for_character(Some(CompanionCharacter::Solar)),
            None
        );

        let p_dir = build_engineering_role_directive(Some(CompanionCharacter::Persephone)).unwrap();
        assert!(p_dir.contains("Persephone"));
        assert!(p_dir.contains("SysDoctor"));
        let s_dir = build_engineering_role_directive(Some(CompanionCharacter::Stolas)).unwrap();
        assert!(s_dir.contains("Stolas"));
        let k_dir = build_engineering_role_directive(Some(CompanionCharacter::Koz)).unwrap();
        assert!(k_dir.contains("Köz"));
    }
}
