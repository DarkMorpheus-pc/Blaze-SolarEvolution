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
use crate::ai_privacy::{ensure_cyber_local_llm_only, is_strict_loopback_url};
use crate::blazeai::{
    build_system_prompt_with_brain_in_dir, execute_single_model_call_streaming, probe_ollama_models,
    BlazeAiSecrets, ChatMessage, ChatRole, CharacterBrainStore, MemoryFact,
};
use crate::brain_store::normalize_turkish;
use crate::voice_pipeline::VisionAttachment;
use serde::{Deserialize, Serialize};
use solar_common::{
    t, ui_lang, AiBrainMode, BlazeAiProvider, CompanionCharacter, CyberExecutionProfile,
    OmnibarConfig, SubagentRoleBinding,
};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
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
    pub base_url: Option<String>,
}

/// Lifecycle state of a model slot managed by [`ModelScheduler`] in `llama-server` Router Mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ModelSlotState {
    #[default]
    Unloaded,
    Loading,
    Resident,
    Running,
    Evicting,
}

/// Parsed adapter entry returned by `llama-server` Router Mode `GET /lora-adapters`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RouterLoraEntry {
    pub id: usize,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub scale: f32,
}

fn router_root_url(endpoint: &str) -> String {
    let trimmed = endpoint.trim().trim_end_matches('/');
    trimmed
        .strip_suffix("/v1")
        .unwrap_or(trimmed)
        .trim_end_matches('/')
        .to_string()
}

fn validate_router_loopback(endpoint: &str) -> Result<String, String> {
    let root = router_root_url(endpoint);
    if !is_strict_loopback_url(&root) {
        return Err(t(
            "Router Mode yalnızca yerel loopback uç noktalarında (127.0.0.1, localhost, [::1]) izin verilir",
            "Router Mode is only permitted on strict loopback endpoints (127.0.0.1, localhost, [::1])",
        )
        .to_string());
    }
    Ok(root)
}

/// Coordinates VRAM-bounded model slot residency and `llama-server` Router Mode HTTP helpers.
#[derive(Debug, Clone)]
pub struct ModelScheduler {
    profile: CyberExecutionProfile,
    slots: HashMap<String, ModelSlotState>,
    lru_order: Vec<String>,
    heavy_slots: HashSet<String>,
}

#[allow(dead_code)]
impl ModelScheduler {
    pub fn new(profile: CyberExecutionProfile) -> Self {
        Self {
            profile,
            slots: HashMap::new(),
            lru_order: Vec::new(),
            heavy_slots: HashSet::new(),
        }
    }

    pub fn slot_state(&self, slot: &str) -> ModelSlotState {
        self.slots
            .get(slot)
            .copied()
            .unwrap_or(ModelSlotState::Unloaded)
    }

    pub fn parse_router_lora_adapters(raw_json: &str) -> Vec<RouterLoraEntry> {
        let trimmed = raw_json.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        if let Ok(entries) = serde_json::from_str::<Vec<RouterLoraEntry>>(trimmed) {
            return entries;
        }
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
            for key in ["data", "adapters"] {
                if let Some(arr) = val.get(key) {
                    if let Ok(entries) = serde_json::from_value::<Vec<RouterLoraEntry>>(arr.clone())
                    {
                        return entries;
                    }
                }
            }
        }
        Vec::new()
    }

    pub fn resolve_lora_id_by_name(
        entries: &[RouterLoraEntry],
        adapter_name: &str,
    ) -> Option<usize> {
        let needle = adapter_name.trim();
        if needle.is_empty() {
            return None;
        }
        for entry in entries {
            if entry.path == needle {
                return Some(entry.id);
            }
            if Path::new(&entry.path)
                .file_name()
                .and_then(|s| s.to_str())
                == Some(needle)
            {
                return Some(entry.id);
            }
        }
        None
    }

    pub fn build_load_request(endpoint: &str, model_id: &str) -> (String, String) {
        let root = router_root_url(endpoint);
        let url = format!("{}/models/load", root);
        let body = serde_json::json!({ "model": model_id }).to_string();
        (url, body)
    }

    pub fn build_unload_request(endpoint: &str, model_id: &str) -> (String, String) {
        let root = router_root_url(endpoint);
        let url = format!("{}/models/unload", root);
        let body = serde_json::json!({ "model": model_id }).to_string();
        (url, body)
    }

    pub fn transition_for_request(&mut self, slot: &str, heavy_slot: bool) -> Vec<String> {
        let mut evicted = Vec::new();
        let max_resident: usize = match self.profile {
            CyberExecutionProfile::HotDualVram8Gb => {
                if heavy_slot {
                    1
                } else {
                    2
                }
            }
            CyberExecutionProfile::SequentialColdSwap
            | CyberExecutionProfile::SingleModelFallback => 1,
        };

        for (name, state) in self.slots.iter_mut() {
            if name != slot && *state == ModelSlotState::Running {
                *state = ModelSlotState::Resident;
            }
        }

        // If any previously resident slot is a heavy slot, evict it even when a non-heavy slot runs
        // under HotDualVram8Gb so a 10GB+ model never stays co-resident in an 8GB VRAM budget.
        let mut active_others: Vec<String> = self
            .lru_order
            .iter()
            .filter(|name| {
                name.as_str() != slot
                    && !matches!(
                        self.slots
                            .get(name.as_str())
                            .copied()
                            .unwrap_or(ModelSlotState::Unloaded),
                        ModelSlotState::Unloaded
                    )
            })
            .cloned()
            .collect();

        if self.profile == CyberExecutionProfile::HotDualVram8Gb && !heavy_slot {
            let heavy_victims: Vec<String> = active_others
                .iter()
                .filter(|name| self.heavy_slots.contains(name.as_str()))
                .cloned()
                .collect();
            for victim in heavy_victims {
                self.slots.insert(victim.clone(), ModelSlotState::Unloaded);
                self.lru_order.retain(|s| s != &victim);
                self.heavy_slots.remove(&victim);
                active_others.retain(|s| s != &victim);
                evicted.push(victim);
            }
        }

        let keep_others = max_resident.saturating_sub(1);
        if active_others.len() > keep_others {
            let evict_count = active_others.len() - keep_others;
            for victim in active_others.into_iter().take(evict_count) {
                self.slots.insert(victim.clone(), ModelSlotState::Unloaded);
                self.lru_order.retain(|s| s != &victim);
                self.heavy_slots.remove(&victim);
                evicted.push(victim);
            }
        }

        self.lru_order.retain(|s| s != slot);
        self.lru_order.push(slot.to_string());
        self.slots.insert(slot.to_string(), ModelSlotState::Running);
        if heavy_slot {
            self.heavy_slots.insert(slot.to_string());
        } else {
            self.heavy_slots.remove(slot);
        }

        evicted
    }

    pub fn probe_router_lora_adapters(endpoint: &str) -> Result<Vec<RouterLoraEntry>, String> {
        let root = validate_router_loopback(endpoint)?;
        let url = format!("{}/lora-adapters", root);
        let out = Command::new("/usr/bin/curl")
            .args(["-fsS", "--max-time", "5", &url])
            .output()
            .map_err(|e| format!("Failed to probe router lora-adapters: {}", e))?;
        if !out.status.success() {
            return Err(format!(
                "Router lora-adapters probe failed with status {}",
                out.status
            ));
        }
        let raw = String::from_utf8_lossy(&out.stdout);
        Ok(Self::parse_router_lora_adapters(&raw))
    }

    pub fn execute_router_unload(endpoint: &str, model_id: &str) -> Result<(), String> {
        let root = validate_router_loopback(endpoint)?;
        let (url, body) = Self::build_unload_request(&root, model_id);
        let out = Command::new("/usr/bin/curl")
            .args([
                "-fsS",
                "--max-time",
                "10",
                "-X",
                "POST",
                "-H",
                "Content-Type: application/json",
                "-d",
                &body,
                &url,
            ])
            .output()
            .map_err(|e| format!("Failed to unload router model '{}': {}", model_id, e))?;
        if !out.status.success() {
            return Err(format!(
                "Router unload for '{}' failed with status {}",
                model_id, out.status
            ));
        }
        Ok(())
    }
}

/// Requirement fact tracked across a Cyber/Subagent session (`confirmed` | `unknown` | `suggested`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRequirementEntry {
    pub key: String,
    pub value: String,
    pub status: String,
}

/// Persisted `0600` JSON store separating confirmed facts from unknown/suggested requirements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SessionStateStore {
    pub session_id: String,
    #[serde(default)]
    pub entries: Vec<SessionRequirementEntry>,
}

fn sanitize_session_id(session_id: &str) -> String {
    let sanitized: String = session_id
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    if sanitized.is_empty() {
        "default".to_string()
    } else {
        sanitized
    }
}

fn session_state_path(dir: &Path, session_id: &str) -> PathBuf {
    dir.join(format!("session_{}.json", sanitize_session_id(session_id)))
}

#[allow(dead_code)]
impl SessionStateStore {
    pub fn new(session_id: &str) -> Self {
        Self {
            session_id: sanitize_session_id(session_id),
            entries: Vec::new(),
        }
    }

    pub fn load_from_dir(dir: &Path, session_id: &str) -> Self {
        let path = session_state_path(dir, session_id);
        let Ok(mut file) = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)
        else {
            return Self::new(session_id);
        };
        let mut raw = String::new();
        if std::io::Read::read_to_string(&mut file, &mut raw).is_err() {
            return Self::new(session_id);
        }
        match serde_json::from_str::<Self>(&raw) {
            Ok(mut parsed) => {
                parsed.session_id = sanitize_session_id(session_id);
                parsed
            }
            Err(_) => Self::new(session_id),
        }
    }

    pub fn save_to_dir(&self, dir: &Path) -> Result<(), String> {
        fs::create_dir_all(dir)
            .map_err(|e| format!("Failed to create session state dir: {}", e))?;
        let safe_id = sanitize_session_id(&self.session_id);
        let target_path = session_state_path(dir, &safe_id);
        let tmp_path = dir.join(format!(".session_{}.{}.tmp", safe_id, std::process::id()));
        let bytes = serde_json::to_vec_pretty(self)
            .map_err(|e| format!("Failed to serialize session state: {}", e))?;

        let write_res = (|| -> std::io::Result<()> {
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&tmp_path)?;
            f.set_permissions(fs::Permissions::from_mode(0o600))?;
            f.write_all(&bytes)?;
            f.sync_all()?;
            Ok(())
        })();
        if let Err(e) = write_res {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("Failed to write session state: {}", e));
        }
        if let Err(e) = fs::rename(&tmp_path, &target_path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("Failed to commit session state: {}", e));
        }
        let _ = fs::set_permissions(&target_path, fs::Permissions::from_mode(0o600));
        Ok(())
    }

    pub fn upsert_requirement(&mut self, key: &str, value: &str, status: &str) {
        let clean_key = key.trim();
        if clean_key.is_empty() {
            return;
        }
        let clean_value = value.trim().to_string();
        let clean_status = match status.trim().to_ascii_lowercase().as_str() {
            "confirmed" => "confirmed",
            "suggested" => "suggested",
            _ => "unknown",
        }
        .to_string();

        if let Some(existing) = self.entries.iter_mut().find(|e| e.key == clean_key) {
            existing.value = clean_value;
            existing.status = clean_status;
        } else {
            self.entries.push(SessionRequirementEntry {
                key: clean_key.to_string(),
                value: clean_value,
                status: clean_status,
            });
        }
    }

    pub fn confirmed_summary(&self) -> String {
        self.entries
            .iter()
            .filter(|e| e.status == "confirmed" && !e.key.trim().is_empty())
            .map(|e| format!("{}={}", e.key, e.value))
            .collect::<Vec<_>>()
            .join(", ")
    }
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

    let base_url = {
        let trimmed = binding.base_url.trim().trim_end_matches('/');
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    };

    ResolvedRoleTarget {
        provider,
        model,
        brain_label,
        loras,
        keep_alive_override,
        base_url,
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
    if let Some(ref url) = target.base_url {
        let trimmed = url.trim().trim_end_matches('/');
        if !trimmed.is_empty() {
            c.ai_custom_base_url = trimmed.to_string();
        }
    } else if target.provider != base.ai_provider {
        c.ai_custom_base_url.clear();
    }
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

fn ensure_drift_anchor_context(
    extra_context: &str,
    char_brain: &CharacterBrainStore,
    cfg: &OmnibarConfig,
    role_block: &str,
) -> String {
    let mut parts = Vec::new();
    let trimmed_extra = extra_context.trim();
    if !trimmed_extra.is_empty() {
        parts.push(trimmed_extra.to_string());
    }
    let has_anchor = trimmed_extra.contains("[CHARACTER IDENTITY ANCHOR")
        || trimmed_extra.contains("[KARAKTER KİMLİK ÇIPASI");
    if !has_anchor {
        parts.push(char_brain.build_character_drift_anchor(cfg));
    }
    if !role_block.trim().is_empty() {
        parts.push(role_block.trim().to_string());
    }
    parts.join("\n\n")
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
    execute_subagent_route_with_brain_dir(
        cfg,
        secrets,
        memory_facts,
        extra_context,
        history,
        latest_prompt,
        visions,
        route,
        live_tx,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn execute_subagent_route_with_brain_dir(
    cfg: &OmnibarConfig,
    secrets: &BlazeAiSecrets,
    memory_facts: &[MemoryFact],
    extra_context: &str,
    history: &[ChatMessage],
    latest_prompt: &str,
    visions: &[VisionAttachment],
    route: &SubagentRoutePlan,
    live_tx: Option<&async_channel::Sender<LiveTurnEvent>>,
    brain_dir: Option<&Path>,
) -> Result<Option<SubagentPipelineResult>, String> {
    if matches!(route, SubagentRoutePlan::Direct) {
        return Ok(None);
    }
    let char_brain = match brain_dir {
        Some(dir) => CharacterBrainStore::open_in_brain_dir(dir.to_path_buf()),
        None => CharacterBrainStore::open_default(),
    };

    if cfg.cyber_security.enabled {
        ensure_cyber_local_llm_only(cfg.ai_provider, &cfg.effective_ai_base_url())?;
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
            let ctx = ensure_drift_anchor_context(
                extra_context,
                &char_brain,
                &step_cfg,
                role_brain_directive(*role),
            );
            let sys = build_system_prompt_with_brain_in_dir(
                &step_cfg,
                memory_facts,
                &ctx,
                brain_dir,
            );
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
                let ctx = ensure_drift_anchor_context(
                    extra_context,
                    &char_brain,
                    cfg,
                    directive,
                );
                let sys = build_system_prompt_with_brain_in_dir(
                    cfg,
                    memory_facts,
                    &ctx,
                    brain_dir,
                );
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
                brain_dir,
                &char_brain,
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
            brain_dir,
            &char_brain,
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
    brain_dir: Option<&Path>,
    char_brain: &CharacterBrainStore,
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
        let ctx = ensure_drift_anchor_context(
            extra_context,
            char_brain,
            &hybrid_cfg,
            directive,
        );
        let sys = build_system_prompt_with_brain_in_dir(
            &hybrid_cfg,
            memory_facts,
            &ctx,
            brain_dir,
        );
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
    let coder_ctx = ensure_drift_anchor_context(
        extra_context,
        char_brain,
        &coder_cfg,
        role_brain_directive(SubagentRole::Coder),
    );
    let coder_sys = build_system_prompt_with_brain_in_dir(
        &coder_cfg,
        memory_facts,
        &coder_ctx,
        brain_dir,
    );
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
    let critic_drift = char_brain.build_character_drift_anchor(&critic_cfg);
    let critic_directive_owned = if is_hybrid_mode {
        format!(
            "{}\n\n{}",
            critic_drift,
            t(
                "HİBRİT ELEŞTİRMEN & SENTEZ (DeepSeek): Aşağıdaki MiMo taslağını denetle; hata veya eksikleri doğrudan düzelterek kullanıcıya sunulacak temiz, doğrulanmış nihai çözümü yaz. Eğer taslak zaten kusursuzsa ilk satıra 'ONAYLANDI' yazıp temizleştirilmiş nihai cevabı ver.",
                "HYBRID CRITIC & SYNTHESIS (DeepSeek): Audit the MiMo draft below; fix any defects directly and output the clean, verified final answer for the user. If the draft is already sound, start line 1 with 'APPROVED' followed by the polished answer.",
            )
        )
    } else {
        format!(
            "{}\n\n{}\n\n{}",
            critic_drift,
            role_brain_directive(critic_role),
            caveman_subagent_wire_directive()
        )
    };
    let critic_sys = build_system_prompt_with_brain_in_dir(
        &critic_cfg,
        memory_facts,
        &critic_directive_owned,
        brain_dir,
    );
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
        cyber_findings: Vec::new(),
        cyber_audit_summary: String::new(),
        cyber_evidence_count: 0,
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
            cyber_findings: Vec::new(),
            cyber_audit_summary: String::new(),
            cyber_evidence_count: 0,
        }];
        let synth_ctx = ensure_drift_anchor_context(
            extra_context,
            char_brain,
            &coder_cfg,
            role_brain_directive(SubagentRole::Synthesizer),
        );
        let synth_sys = build_system_prompt_with_brain_in_dir(
            &coder_cfg,
            memory_facts,
            &synth_ctx,
            brain_dir,
        );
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

    #[test]
    fn model_scheduler_hot_dual_keeps_two_slots_resident_and_cold_swap_evicts() {
        let mut hot = ModelScheduler::new(CyberExecutionProfile::HotDualVram8Gb);
        assert!(hot.transition_for_request("cybercore_4b", false).is_empty());
        assert!(hot.transition_for_request("specialist_1_7b", false).is_empty());
        assert_eq!(hot.slot_state("cybercore_4b"), ModelSlotState::Resident);
        assert_eq!(hot.slot_state("specialist_1_7b"), ModelSlotState::Running);

        let mut cold = ModelScheduler::new(CyberExecutionProfile::SequentialColdSwap);
        assert!(cold.transition_for_request("cybercore_4b", false).is_empty());
        let evicted = cold.transition_for_request("coder_7b", true);
        assert_eq!(evicted, vec!["cybercore_4b".to_string()]);
        assert_eq!(cold.slot_state("cybercore_4b"), ModelSlotState::Unloaded);
        assert_eq!(cold.slot_state("coder_7b"), ModelSlotState::Running);
    }

    #[test]
    fn model_scheduler_hot_dual_evicts_previously_resident_heavy_slot_when_small_slot_runs() {
        let mut hot = ModelScheduler::new(CyberExecutionProfile::HotDualVram8Gb);
        assert!(hot.transition_for_request("heavy_14b", true).is_empty());
        assert_eq!(hot.slot_state("heavy_14b"), ModelSlotState::Running);

        let evicted = hot.transition_for_request("specialist_1_7b", false);
        assert_eq!(evicted, vec!["heavy_14b".to_string()]);
        assert_eq!(hot.slot_state("heavy_14b"), ModelSlotState::Unloaded);
        assert_eq!(hot.slot_state("specialist_1_7b"), ModelSlotState::Running);

        // Two consecutive non-heavy slots still stay co-resident
        assert!(hot.transition_for_request("cybercore_4b", false).is_empty());
        assert_eq!(hot.slot_state("specialist_1_7b"), ModelSlotState::Resident);
        assert_eq!(hot.slot_state("cybercore_4b"), ModelSlotState::Running);
    }

    #[test]
    fn router_lora_adapter_id_lookup_matches_filename_suffix() {
        let json = r#"[{"id":0,"path":"/models/cyber_sast.gguf","scale":0.0},{"id":1,"path":"/models/cyber_vm_probe.gguf","scale":0.0}]"#;
        let parsed = ModelScheduler::parse_router_lora_adapters(json);
        assert_eq!(
            ModelScheduler::resolve_lora_id_by_name(&parsed, "cyber_vm_probe.gguf"),
            Some(1)
        );
        assert_eq!(
            ModelScheduler::resolve_lora_id_by_name(&parsed, "missing.gguf"),
            None
        );
    }

    #[test]
    fn model_scheduler_build_requests_and_rejects_non_loopback_endpoints() {
        let (load_url, load_body) =
            ModelScheduler::build_load_request("http://127.0.0.1:8081/v1/", "cybercore_4b");
        assert_eq!(load_url, "http://127.0.0.1:8081/models/load");
        assert_eq!(load_body, r#"{"model":"cybercore_4b"}"#);

        let (unload_url, unload_body) =
            ModelScheduler::build_unload_request("http://localhost:8081", "specialist_1_7b");
        assert_eq!(unload_url, "http://localhost:8081/models/unload");
        assert_eq!(unload_body, r#"{"model":"specialist_1_7b"}"#);

        assert!(ModelScheduler::probe_router_lora_adapters("http://192.168.1.50:8081").is_err());
        assert!(ModelScheduler::execute_router_unload("http://127.0.0.1.evil.tld:8081", "m").is_err());
    }

    #[test]
    fn session_state_store_roundtrips_confirmed_vs_unknown_requirements() {
        let dir = std::env::temp_dir().join(format!("blaze_sched_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let mut store = SessionStateStore::new("sess_1");
        store.upsert_requirement("target_scope", "qemu_iso", "confirmed");
        store.upsert_requirement("berp_disk", "", "unknown");
        store.save_to_dir(&dir).expect("save");
        let loaded = SessionStateStore::load_from_dir(&dir, "sess_1");
        assert_eq!(loaded.entries.len(), 2);
        assert!(loaded.confirmed_summary().contains("target_scope=qemu_iso"));
        assert!(!loaded.confirmed_summary().contains("berp_disk"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_state_store_enforces_0600_perms_and_sanitizes_session_id() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("blaze_sched_perm_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");

        let mut store = SessionStateStore::new("../../etc/passwd");
        store.upsert_requirement("scope", "local", "suggested");
        store.upsert_requirement("scope", "qemu_iso", "confirmed");
        store.save_to_dir(&dir).expect("save");

        let files: Vec<_> = std::fs::read_dir(&dir)
            .expect("readdir")
            .filter_map(|e| e.ok())
            .collect();
        assert_eq!(files.len(), 1);
        let path = files[0].path();
        assert!(path.starts_with(&dir));
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        let loaded = SessionStateStore::load_from_dir(&dir, "../../etc/passwd");
        assert_eq!(loaded.entries.len(), 1);
        assert_eq!(loaded.entries[0].value, "qemu_iso");
        assert_eq!(loaded.entries[0].status, "confirmed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn role_base_url_override_applies_without_mutating_global_config() {
        let mut cfg = OmnibarConfig::default();
        cfg.ai_provider = BlazeAiProvider::Ollama;
        cfg.ai_custom_base_url = "http://127.0.0.1:11434".to_string();
        cfg.subagent_router.coder_mimo.provider = Some(BlazeAiProvider::OpenAiCompatible);
        cfg.subagent_router.coder_mimo.model = "cyber_coder".to_string();
        cfg.subagent_router.coder_mimo.base_url = "http://127.0.0.1:8081/v1".to_string();

        cfg.subagent_router.orchestrator.base_url = "http://127.0.0.1:11435".to_string();

        let coder_target =
            resolve_target_for_role_with_hw(&cfg, SubagentRole::Coder, &[], false, 16_384, 8_192);
        assert_eq!(
            coder_target.base_url.as_deref(),
            Some("http://127.0.0.1:8081/v1")
        );
        let coder_cfg = clone_cfg_for_target(&cfg, &coder_target);
        assert_eq!(coder_cfg.ai_provider, BlazeAiProvider::OpenAiCompatible);
        assert_eq!(coder_cfg.effective_ai_base_url(), "http://127.0.0.1:8081/v1");

        let orch_target = resolve_target_for_role_with_hw(
            &cfg,
            SubagentRole::Orchestrator,
            &["qwen3.5:4b".to_string()],
            false,
            16_384,
            8_192,
        );
        let orch_cfg = clone_cfg_for_target(&cfg, &orch_target);
        assert_eq!(orch_cfg.ai_provider, BlazeAiProvider::Ollama);
        assert_eq!(orch_cfg.effective_ai_base_url(), "http://127.0.0.1:11435");

        // Global config remains unmutated
        assert_eq!(cfg.ai_provider, BlazeAiProvider::Ollama);
        assert_eq!(cfg.ai_custom_base_url, "http://127.0.0.1:11434");
    }
}
