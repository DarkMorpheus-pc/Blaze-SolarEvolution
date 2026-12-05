// ==============================================================================
// Blaze AI Studio — Semantic-Preserving Prompt Enhancement Engine
// - Inspired by Perchance's hidden prompt expansion layer, adapted for technical,
//   coding, reasoning, research, and general chat across ALL model sizes:
//   * Ultra-Compact Local (1.5B–3B: qwen3.5:2b, deepseek-r1:1.5b, gemma4:e2b)
//   * Mid-Scale Local (4B–9B: qwen3.5:4b/9b, MiMo-7B, deepseek-r1:7b/8b, coder:6.7b)
//   * Large Local & Cloud APIs (12B–16B, Gemini, OpenAI, Anthropic, OpenAI-URL)
// - GOLDEN INVARIANT: Never mutates, deletes, or drifts from the user's meaning!
//   Every enhanced prompt locks the user's exact words inside an immutable
//   semantic anchor while supplying task-specific structure and guardrails.
// ==============================================================================

use crate::brain_store::normalize_turkish;
use solar_common::{t, ui_lang, BlazeAiProvider, OmnibarConfig};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelScaleClass {
    /// 1.3B–3B local models: small 8K context budget, needs explicit bulleted rails & anti-ramble rules
    UltraCompact,
    /// 4B–9B local models: sweet-spot reasoning/coding models, benefits from structured decomposition
    CompactMid,
    /// 12B+ local models & frontier Cloud APIs (Gemini, OpenAI, Claude, OpenRouter)
    LargeOrCloud,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptTaskArchetype {
    GreetingOrShort,
    ProjectComprehension,
    CodeGenerationOrFix,
    WebResearchAndAnalysis,
    MathAndLogic,
    LinuxSystemAdmin,
    GeneralKnowledge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffortLevel {
    /// Trivial greetings or tiny acknowledgements: suppress <think> overhead
    Minimal,
    /// Standard single-pass queries and system commands
    Balanced,
    /// Multi-step coding, debugging, project architecture, or math proofs
    Deep,
}

/// Computes dynamic reasoning effort (`Minimal`, `Balanced`, `Deep`) from the user prompt
/// so trivial turns do not burn reasoning tokens or latency on local/cloud models.
pub fn compute_effort_level(prompt: &str, has_project_dir: bool) -> EffortLevel {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return EffortLevel::Minimal;
    }
    if trimmed.starts_with('/') {
        let (head, rest) = match trimmed.split_once(char::is_whitespace) {
            Some((h, r)) => (h.trim(), r.trim()),
            None => (trimmed, ""),
        };
        let norm_head = normalize_turkish(head);
        match norm_head.as_str() {
            "/plan" | "/phoenix" | "/regenerate" | "/incele" | "/review" | "/code" | "/kod"
            | "/agentloop" | "/altajan" | "/subagents" | "/usedeepseekbrain" | "/deepseek"
            | "/usemathbrain" | "/math" | "/matematik" | "/usehybridbrain" | "/hybrid"
            | "/hibrit" | "/usemimobrain" | "/mimo" => return EffortLevel::Deep,
            "/caveman" | "/yogun" | "/ters" => {
                if rest.is_empty() {
                    return EffortLevel::Balanced;
                }
                let inner = compute_effort_level(rest, has_project_dir);
                return if inner == EffortLevel::Minimal {
                    EffortLevel::Balanced
                } else {
                    inner
                };
            }
            "/temizle" | "/clear" => return EffortLevel::Minimal,
            _ => {
                if rest.is_empty() {
                    return EffortLevel::Balanced;
                }
                let inner = compute_effort_level(rest, has_project_dir);
                return if inner == EffortLevel::Minimal {
                    EffortLevel::Balanced
                } else {
                    inner
                };
            }
        }
    }
    let archetype = classify_prompt_archetype(trimmed, has_project_dir);
    let words = trimmed.split_whitespace().count();
    match archetype {
        PromptTaskArchetype::GreetingOrShort => EffortLevel::Minimal,
        PromptTaskArchetype::CodeGenerationOrFix
        | PromptTaskArchetype::MathAndLogic
        | PromptTaskArchetype::ProjectComprehension => EffortLevel::Deep,
        PromptTaskArchetype::WebResearchAndAnalysis | PromptTaskArchetype::LinuxSystemAdmin => {
            if words > 35 || trimmed.contains("```") {
                EffortLevel::Deep
            } else {
                EffortLevel::Balanced
            }
        }
        PromptTaskArchetype::GeneralKnowledge => {
            if words <= 5 && !trimmed.contains('?') {
                EffortLevel::Minimal
            } else if words > 45 {
                EffortLevel::Deep
            } else {
                EffortLevel::Balanced
            }
        }
    }
}

/// Parses leading `/caveman` or `/yogun` user-invoked ultra-dense output mode.
/// Returns the remaining user prompt when matched.
pub fn is_caveman_mode_requested(prompt: &str) -> Option<String> {
    let trimmed = prompt.trim();
    if !trimmed.starts_with('/') {
        return None;
    }
    let (head, rest) = match trimmed.split_once(char::is_whitespace) {
        Some((h, r)) => (h.trim(), r.trim().to_string()),
        None => (trimmed, String::new()),
    };
    match normalize_turkish(head).as_str() {
        "/caveman" | "/yogun" | "/ters" => Some(rest),
        _ => None,
    }
}

/// User-requested surface Caveman directive (only injected when `/caveman` is explicitly used).
pub fn caveman_surface_directive() -> &'static str {
    t(
        "[CAVEMAN YOĞUN ÇIKTI MODU AÇIK]: Sıfır giriş/nezaket/dolgu cümlesi. Soruyu tekrar etme. Gereksiz bağlaçları at; ok işaretleri (->, =) ve doğrudan teknik maddeler/kod blokları ile minimum token harcayarak tam anlamı ver.",
        "[CAVEMAN DENSE OUTPUT MODE ON]: Zero pleasantries, zero filler, never restate the prompt. Drop glue words; use arrows (->, =), crisp bullets, and exact code blocks for maximum signal in minimum tokens.",
    )
}

/// Classifies the active provider + model tag into `UltraCompact` (1.5B–3B),
/// `CompactMid` (4B–9B), or `LargeOrCloud` (12B+ / Cloud API).
pub fn detect_model_scale(provider: BlazeAiProvider, model_tag: &str) -> ModelScaleClass {
    if provider != BlazeAiProvider::Ollama {
        return ModelScaleClass::LargeOrCloud;
    }
    let lower = model_tag.to_ascii_lowercase();
    if lower.contains(":0.5b")
        || lower.contains(":1b")
        || lower.contains(":1.3b")
        || lower.contains(":1.5b")
        || lower.contains(":2b")
        || lower.contains(":e2b")
        || lower.contains(":3b")
        || lower.contains("-1.5b")
        || lower.contains("-2b")
        || lower.contains("-3b")
    {
        ModelScaleClass::UltraCompact
    } else if lower.contains(":4b")
        || lower.contains(":6.7b")
        || lower.contains(":6b")
        || lower.contains(":7b")
        || lower.contains(":8b")
        || lower.contains(":9b")
        || lower.contains("-4b")
        || lower.contains("-7b")
        || lower.contains("-8b")
    {
        ModelScaleClass::CompactMid
    } else {
        ModelScaleClass::LargeOrCloud
    }
}

/// Classifies the user's intent without altering any of their words.
pub fn classify_prompt_archetype(prompt: &str, has_project_dir: bool) -> PromptTaskArchetype {
    let trimmed = prompt.trim();
    let norm = normalize_turkish(trimmed);
    let words = norm.split_whitespace().count();

    if trimmed.starts_with('/') {
        return PromptTaskArchetype::GreetingOrShort;
    }

    // Short greetings / 1-2 word chit-chat should never be bloated
    const GREETINGS: &[&str] = &[
        "merhaba",
        "selam",
        "naber",
        "nasilsin",
        "gunaydin",
        "iyi geceler",
        "tesekkurler",
        "sagol",
        "tamam",
        "evet",
        "hayir",
        "hi",
        "hello",
        "hey",
        "thanks",
        "ok",
    ];
    if words <= 3 && GREETINGS.iter().any(|g| norm == *g || norm.starts_with(&format!("{} ", g))) {
        return PromptTaskArchetype::GreetingOrShort;
    }

    // Project / folder / repository comprehension
    let proj_cues = [
        "klasor",
        "dizin",
        "proje",
        "kaynak kod",
        "cargo.toml",
        "package.json",
        "amaci",
        "amacini",
        "ne ise yariyor",
        "mimarisi",
        "hepsini tektek oku",
        "dosyalari oku",
        "folder",
        "repository",
        "codebase",
        "purpose of",
    ];
    if proj_cues.iter().any(|c| norm.contains(c))
        || (has_project_dir && (norm.contains("incele") || norm.contains("oku") || norm.contains("anlat")))
    {
        return PromptTaskArchetype::ProjectComprehension;
    }

    // Web research & sentiment / review analysis
    let web_cues = [
        "web'de",
        "webde",
        "internette",
        "arastir",
        "kullanici yorum",
        "nasil taniniyor",
        "guncel",
        "son surum",
        "search online",
        "research",
    ];
    if web_cues.iter().any(|c| norm.contains(c)) {
        return PromptTaskArchetype::WebResearchAndAnalysis;
    }

    // Math & symbolic proofs
    let math_cues = [
        "integral",
        "turev",
        "matris",
        "denklem",
        "olasilik",
        "ispat",
        "teorem",
        "derivative",
        "equation",
        "proof",
    ];
    if math_cues.iter().any(|c| norm.contains(c)) {
        return PromptTaskArchetype::MathAndLogic;
    }

    // Code writing, debugging, refactoring
    let code_cues = [
        "```",
        "rust",
        "python",
        "javascript",
        "typescript",
        "c++",
        "gtk4",
        "qml",
        "kod",
        "fonksiyon",
        "hata",
        "bug",
        "refactor",
        "derleme",
        "compile",
        "deadlock",
        "async",
        "code",
        "function",
        "debug",
    ];
    if code_cues.iter().any(|c| norm.contains(c)) {
        return PromptTaskArchetype::CodeGenerationOrFix;
    }

    // Linux / BlazeOS system administration
    let sys_cues = [
        "dnf5",
        "flatpak",
        "systemd",
        "systemctl",
        "wayland",
        "niri",
        "sddm",
        "kernel",
        "selinux",
        "btrfs",
        "terminal",
        "komut",
    ];
    if sys_cues.iter().any(|c| norm.contains(c)) {
        return PromptTaskArchetype::LinuxSystemAdmin;
    }

    if words < 3 {
        PromptTaskArchetype::GreetingOrShort
    } else {
        PromptTaskArchetype::GeneralKnowledge
    }
}

/// Extracts explicit user constraints (negations like "kullanma / yapma / without / only")
/// so small models never violate negative constraints during expansion.
pub fn extract_hard_constraints(prompt: &str) -> Vec<String> {
    let mut constraints = Vec::new();
    let norm = normalize_turkish(prompt);
    for kw in [
        "kullanma",
        "yapma",
        "ekleme",
        "silme",
        "degistirme",
        "sadece",
        "yalnizca",
        "kesinlikle",
        "do not",
        "don't",
        "without",
        "only ",
        "never ",
    ] {
        if norm.contains(kw) {
            constraints.push(
                t(
                    "Kullanıcının cümlesindeki tüm olumsuz kısıtlara ('yapma/kullanma/sadece') harfiyen uy.",
                    "Strictly obey every negative or exclusive constraint ('do not / without / only') in the user's request.",
                )
                .to_string(),
            );
            break;
        }
    }
    constraints
}

/// Builds a semantic-preserving execution scaffold injected into turn context.
/// Notice how it NEVER replaces the user's prompt — it anchors the exact user intent
/// and adds compact, high-leverage reasoning/formatting guidance calibrated to model size!
pub fn build_semantic_preserving_enhancement(
    cfg: &OmnibarConfig,
    user_prompt: &str,
    has_project_dir: bool,
) -> Option<String> {
    if !cfg.ai_prompt_enhancer_enabled {
        return None;
    }
    let trimmed = user_prompt.trim();
    if trimmed.is_empty() {
        return None;
    }
    let archetype = classify_prompt_archetype(trimmed, has_project_dir);
    if archetype == PromptTaskArchetype::GreetingOrShort {
        return None;
    }

    let scale = detect_model_scale(cfg.ai_provider, &cfg.effective_ai_model());
    let hard = extract_hard_constraints(trimmed);

    let scale_rail = match scale {
        ModelScaleClass::UltraCompact => t(
            "KÜÇÜK MODEL VERİMLİLİK KİLİDİ (1.5B–3B): Bağlam penceresini verimli kullan; gereksiz giriş cümleleri kurma, konudan sapma, uydurma bilgi ekleme ve doğrudan net maddelerle cevapla.",
            "SMALL-MODEL EFFICIENCY LOCK (1.5B–3B): Keep high signal density; skip filler intros, never drift off-topic, never invent facts, and answer in clear structured points.",
        ),
        ModelScaleClass::CompactMid => t(
            "ORTA ÖLÇEK MODEL KALİTE KİLİDİ (4B–9B): Soruyu önce içsel olarak alt adımlara ayır, kenar durumlarını kontrol et, tekrara düşmeden somut ve uygulanabilir yanıt üret.",
            "MID-SCALE QUALITY LOCK (4B–9B): Decompose the problem cleanly, verify edge cases, and deliver a concrete, non-repetitive, actionable response.",
        ),
        ModelScaleClass::LargeOrCloud => t(
            "DERİN MÜHENDİSLİK KALİTE KİLİDİ: Kullanıcının asıl hedefini tam koruyarak eksiksiz, doğrulanabilir ve üretim kalitesinde yanıt sun.",
            "ENGINEERING QUALITY LOCK: Preserve the user's exact goal while delivering a complete, verifiable, production-grade answer.",
        ),
    };

    let task_scaffold = match archetype {
        PromptTaskArchetype::ProjectComprehension => t(
            "GÖREV TİPİ — OTONOM PROJE & KOD KAVRAMA:\n\
- ASLA 'Cargo.toml okuyalım mı?' veya 'Hangi dosyadan başlayalım?' diye kullanıcıdan izin isteme!\n\
- Yukarıda otomatik yüklenen proje dosyalarını (Cargo.toml / README / src/*) doğrudan incele; ek dosya gerekirse [DOSYA_OKU: yol1 | yol2] ile kendin sıraya koyup oku.\n\
- Çıktıda sırasıyla: (1) Projenin/aracın net amacı, (2) Mimari ve modül/crate yapısı, (3) Çalışma akışı ve önemli teknik detayları açıkla.",
            "TASK TYPE — AUTONOMOUS PROJECT & CODEBASE COMPREHENSION:\n\
- NEVER ask 'Should we read Cargo.toml?' or wait for file-by-file permission!\n\
- Inspect the pre-loaded project files directly; if more files are needed, read them autonomously in order via [READ_FILE: path1 | path2].\n\
- Present: (1) Clear purpose of the app/tool, (2) Architecture & module/crate layout, (3) Key execution flow and technical details.",
        ),
        PromptTaskArchetype::CodeGenerationOrFix => t(
            "GÖREV TİPİ — KOD YAZIMI & HATA AYIKLAMA:\n\
- Kök nedeni kısaca belirt, ardından eksik veya yarım bırakılmamış tam/çalışır kodu ver.\n\
- Bellek güvenliği, hata yönetimi (Result/Option) ve kenar durumlarını gözden geçir.",
            "TASK TYPE — CODE GENERATION & DEBUGGING:\n\
- State the root cause briefly, then provide complete, non-truncated working code.\n\
- Check memory safety, error handling, and edge cases.",
        ),
        PromptTaskArchetype::WebResearchAndAnalysis => t(
            "GÖREV TİPİ — WEB ARAŞTIRMASI & ANALİZ:\n\
- Sağlanan arama sonuçları yetersiz veya alakasızsa odaklanmış [WEB_ARA: net anahtar kelimeler] ile aramayı daralt.\n\
- Asla ham [WEB_ARA: ...] etiketiyle cevabı bitirme; bulguları başlıklar altında sentezle ve doğrulanmamış hiçbir iddiayı gerçekmiş gibi sunma.",
            "TASK TYPE — WEB RESEARCH & SYNTHESIS:\n\
- If initial search hits are off-topic, refine with a focused [WEB_SEARCH: crisp keywords] call.\n\
- Never end your turn with a bare [WEB_SEARCH] tag; synthesize verified findings clearly and state honestly if public sources are scarce.",
        ),
        PromptTaskArchetype::MathAndLogic => t(
            "GÖREV TİPİ — MATEMATİK & MANTIK:\n\
- Tanımları ve verilenleri sabitle, her cebirsel/mantıksal adımı sırayla doğrula ve son sonucu açıkça vurgula.",
            "TASK TYPE — MATH & LOGIC:\n\
- State definitions and givens, verify each logical/algebraic step sequentially, and highlight the final answer clearly.",
        ),
        PromptTaskArchetype::LinuxSystemAdmin => t(
            "GÖREV TİPİ — BLAZEOS / FEDORA 45 SİSTEM YÖNETİMİ:\n\
- Yalnızca Fedora 45 / dnf5 / Wayland / Niri / systemd uyumlu doğru komutları ve yapılandırma yollarını kullan.",
            "TASK TYPE — BLAZEOS / FEDORA 45 SYSTEM ADMINISTRATION:\n\
- Use strictly accurate Fedora 45 / dnf5 / Wayland / Niri / systemd commands and paths.",
        ),
        PromptTaskArchetype::GeneralKnowledge | PromptTaskArchetype::GreetingOrShort => t(
            "GÖREV TİPİ — NET VE DOĞRUDAN YANIT:\n\
- Kullanıcının sorusunu anlam kaybı yaratmadan, yapılandırılmış ve anlaşılır biçimde yanıtla.",
            "TASK TYPE — CLEAR & DIRECT RESPONSE:\n\
- Answer the user's exact question clearly and accurately with zero meaning drift.",
        ),
    };

    let mut block = if ui_lang().is_tr() {
        format!(
            "[ANLAM KORUYUCU İSTEM ZENGİNLEŞTİRME KATMANI]\n\
DEĞİŞMEZ KULLANICI NİYETİ (Anlamı asla değiştirme veya daraltma): \"{}\"\n\
{}\n{}",
            trimmed, scale_rail, task_scaffold
        )
    } else {
        format!(
            "[SEMANTIC-PRESERVING PROMPT ENHANCEMENT LAYER]\n\
IMMUTABLE USER INTENT (Never alter or drift from this meaning): \"{}\"\n\
{}\n{}",
            trimmed, scale_rail, task_scaffold
        )
    };

    for c in hard {
        block.push_str("\n- ");
        block.push_str(&c);
    }
    Some(block)
}

/// Interactive 1-click composer prompt enhancer: expands a short draft right inside the
/// text entry while keeping the user's exact phrasing intact so the user can see & edit it!
pub fn expand_user_draft_visibly(raw_draft: &str, has_project_dir: bool) -> String {
    let trimmed = raw_draft.trim();
    if trimmed.is_empty() || trimmed.starts_with('/') {
        return raw_draft.to_string();
    }
    let archetype = classify_prompt_archetype(trimmed, has_project_dir);
    if ui_lang().is_tr() {
        match archetype {
            PromptTaskArchetype::ProjectComprehension => format!(
                "{} — Lütfen izin sormadan proje dizinini, Cargo.toml/manifest ve ana kaynak dosyalarını sırayla inceleyip uygulamanın amacını, mimarisini ve çalışma akışını detaylıca açıkla.",
                trimmed
            ),
            PromptTaskArchetype::CodeGenerationOrFix => format!(
                "{} — Kök nedeni kısaca açıkla, kenar durumlarını ve hata yönetimini gözeterek eksiksiz ve doğrudan çalışır çözümü sun.",
                trimmed
            ),
            PromptTaskArchetype::WebResearchAndAnalysis => format!(
                "{} — Konuyla doğrudan ilgili güncel kaynakları araştır, alakasız sonuçları ele ve bulguları net başlıklar hâlinde analiz et.",
                trimmed
            ),
            PromptTaskArchetype::MathAndLogic => format!(
                "{} — Her adımı atlamadan, nedenleriyle doğrula ve nihai sonucu net biçimde göster.",
                trimmed
            ),
            _ => format!(
                "{} — Asıl amacı koruyarak net, yapılandırılmış ve somut örneklerle yanıtla.",
                trimmed
            ),
        }
    } else {
        match archetype {
            PromptTaskArchetype::ProjectComprehension => format!(
                "{} — Inspect the project manifest, directory structure, and core entrypoints autonomously without asking permission first, then explain its purpose, architecture, and workflow.",
                trimmed
            ),
            PromptTaskArchetype::CodeGenerationOrFix => format!(
                "{} — Explain the root cause briefly and provide a complete, edge-case-safe working implementation.",
                trimmed
            ),
            PromptTaskArchetype::WebResearchAndAnalysis => format!(
                "{} — Search focused relevant sources, filter out noise, and synthesize the findings under clear headings.",
                trimmed
            ),
            PromptTaskArchetype::MathAndLogic => format!(
                "{} — Show and verify each reasoning step clearly and highlight the final answer.",
                trimmed
            ),
            _ => format!(
                "{} — Keep the exact intent intact and provide a clear, well-structured, concrete response.",
                trimmed
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_model_scales_and_preserves_exact_user_meaning() {
        assert_eq!(
            detect_model_scale(BlazeAiProvider::Ollama, "qwen3.5:2b"),
            ModelScaleClass::UltraCompact
        );
        assert_eq!(
            detect_model_scale(BlazeAiProvider::Ollama, "deepseek-r1:1.5b"),
            ModelScaleClass::UltraCompact
        );
        assert_eq!(
            detect_model_scale(BlazeAiProvider::Ollama, "qwen3.5:4b"),
            ModelScaleClass::CompactMid
        );
        assert_eq!(
            detect_model_scale(
aze_ollama(),
                "hf.co/jedisct1/MiMo-7B-RL-GGUF:Q4_K_M"
            ),
            ModelScaleClass::CompactMid
        );
        assert_eq!(
            detect_model_scale(BlazeAiProvider::Gemini, "gemini-3.8-flash"),
            ModelScaleClass::LargeOrCloud
        );

        let mut cfg = OmnibarConfig::default();
        cfg.ai_provider = BlazeAiProvider::Ollama;
        cfg.ai_model = "qwen3.5:4b".to_string();

        // Short greeting is not bloated
        assert!(build_semantic_preserving_enhancement(&cfg, "merhaba", false).is_none());

        // Project comprehension locks exact prompt & forbids asking permission
        let user_msg = "bu klasördeki kaynak kodları okuyup aracın amacını sadece özetle, dosya değiştirme";
        let enh = build_semantic_preserving_enhancement(&cfg, user_msg, true).unwrap();
        assert!(enh.contains(user_msg));
        assert!(enh.contains("Cargo.toml okuyalım mı?"));
        assert!(enh.contains("sadece"));

        // Dynamic effort level & /caveman detection (including slash command preservation)
        assert_eq!(compute_effort_level("merhaba", false), EffortLevel::Minimal);
        assert_eq!(compute_effort_level("tamam tesekkurler", false), EffortLevel::Minimal);
        assert_eq!(compute_effort_level("/plan yeni modul tasarla", false), EffortLevel::Deep);
        assert_eq!(compute_effort_level("/phoenix", false), EffortLevel::Deep);
        assert_eq!(compute_effort_level("/usemathbrain integral", false), EffortLevel::Deep);
        assert_eq!(compute_effort_level("/wiki notlari derle", false), EffortLevel::Balanced);
        assert_eq!(
            compute_effort_level("Rust async kanalda deadlock hatasını düzelt", false),
            EffortLevel::Deep
        );
        assert_eq!(
            is_caveman_mode_requested("/caveman dnf5 cache temizleme komutu"),
            Some("dnf5 cache temizleme komutu".to_string())
        );
    }

    fn aze_ollama() -> BlazeAiProvider {
        BlazeAiProvider::Ollama
    }
}
