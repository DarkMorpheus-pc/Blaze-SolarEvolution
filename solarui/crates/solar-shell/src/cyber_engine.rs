// ==============================================================================
// Blaze Cyber Intelligence — Pure-JSON Schema, EvidenceVault, EvidenceGate & Flywheel
// - Canonical pure-JSON schemas (brief_reasoning first key, additionalProperties: false)
// - SHA-256-backed EvidenceVault with mandatory sysdebug secret redaction
// - Deterministic Rust EvidenceGate preventing fabricated citations and preserving
//   contradicting repro_verifier findings
// - Exclusive 3-character Cyber directives (Persephone, Stolas, Köz)
// - Redacted JSONL trace flywheel with 0700/0600 permissions, O_NOFOLLOW, and 50 MiB rotation
// ==============================================================================

use serde::{Deserialize, Serialize};
use solar_common::{t, ui_lang, CompanionCharacter};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Maximum `traces.jsonl` size before rotating to `traces.jsonl.1` (50 MiB).
#[allow(dead_code)]
pub const CYBER_TRACE_MAX_BYTES: u64 = 50 * 1024 * 1024;

const EVIDENCE_GATE_DOWNGRADE_NOTE: &str = "evidence_gate: unverified_evidence_downgraded";
const MAX_CONFIDENCE_UNVERIFIED: f64 = 0.45;
const MIN_SHA256_PREFIX_LEN: usize = 8;
const MIN_EXCERPT_CHARS: usize = 4;

/// Multi-LoRA specialist roles inside Blaze Cyber Mode.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CyberSpecialistKind {
    SastCode,
    VmProbe,
    CveWeb,
    ReproVerifier,
}

#[allow(dead_code)]
impl CyberSpecialistKind {
    pub const ALL: [CyberSpecialistKind; 4] = [
        CyberSpecialistKind::SastCode,
        CyberSpecialistKind::VmProbe,
        CyberSpecialistKind::CveWeb,
        CyberSpecialistKind::ReproVerifier,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SastCode => "sast_code",
            Self::VmProbe => "vm_probe",
            Self::CveWeb => "cve_web",
            Self::ReproVerifier => "repro_verifier",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "sast_code" | "sast" => Some(Self::SastCode),
            "vm_probe" | "vm" => Some(Self::VmProbe),
            "cve_web" | "cve" | "threat_intel" => Some(Self::CveWeb),
            "repro_verifier" | "verifier" | "repro" => Some(Self::ReproVerifier),
            _ => None,
        }
    }

    pub fn default_adapter_filename(&self) -> &'static str {
        match self {
            Self::SastCode => "cyber_sast.gguf",
            Self::VmProbe => "cyber_vm_probe.gguf",
            Self::CveWeb => "cyber_cve_web.gguf",
            Self::ReproVerifier => "cyber_verifier.gguf",
        }
    }
}

/// Deterministic verification status assigned after Rust `EvidenceGate`.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CyberVerificationStatus {
    Confirmed,
    Hypothesis,
    FalsePositive,
}

#[allow(dead_code)]
impl CyberVerificationStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Confirmed => "confirmed",
            Self::Hypothesis => "hypothesis",
            Self::FalsePositive => "false_positive",
        }
    }

    pub fn localized_label(&self) -> &'static str {
        match self {
            Self::Confirmed => t("DOĞRULANDI", "CONFIRMED"),
            Self::Hypothesis => t("HİPOTEZ", "HYPOTHESIS"),
            Self::FalsePositive => t("YANLIŞ POZİTİF", "FALSE POSITIVE"),
        }
    }
}

/// Reference to a session-captured artifact stored inside [`EvidenceVault`].
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CyberEvidenceRef {
    pub artifact_id: String,
    pub kind: String,
    pub sha256_prefix: String,
    pub excerpt: String,
}

/// Bounded PoC script proposed by `repro_verifier` for approval-gated execution in offline QEMU.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedVmPoc {
    pub language: String,
    pub script: String,
    pub expected_signal: String,
    pub timeout_secs: u64,
}

/// Canonical structured security finding emitted by Cyber specialists (Spec Section 5.4).
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CyberFinding {
    pub finding_id: String,
    pub category: String,
    pub severity: String,
    pub verification_status: CyberVerificationStatus,
    pub confidence: f64,
    pub title: String,
    pub affected_target: String,
    #[serde(default)]
    pub evidence: Vec<CyberEvidenceRef>,
    #[serde(default)]
    pub reproduction_steps: Vec<String>,
    #[serde(default)]
    pub proposed_vm_poc: Option<ProposedVmPoc>,
    #[serde(default)]
    pub contradictions: Vec<String>,
    #[serde(default)]
    pub recommended_fix: String,
}

/// Pure-JSON specialist response envelope with `"brief_reasoning"` as the first key.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CyberSpecialistOutput {
    pub specialist: String,
    pub brief_reasoning: String,
    pub scope_summary: String,
    #[serde(default)]
    pub findings: Vec<CyberFinding>,
}

/// Immutable redacted evidence record registered in [`EvidenceVault`].
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceArtifact {
    pub artifact_id: String,
    pub kind: String,
    pub sha256: String,
    pub raw_redacted_text: String,
    pub source_cmd: String,
}

/// Computes lowercase hexadecimal FIPS 180-4 SHA-256 digest using `solar_common::sha256`.
#[allow(dead_code)]
pub fn sha256_hex(data: &[u8]) -> String {
    solar_common::sha256::sha256_bytes(data)
}

/// Session-scoped vault tracking every redacted tool, static scan, QEMU, and threat-intel artifact.
#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct EvidenceVault {
    artifacts: HashMap<String, EvidenceArtifact>,
    order: Vec<String>,
    next_seq: usize,
}

#[allow(dead_code)]
impl EvidenceVault {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_artifact(&mut self, kind: &str, source_cmd: &str, raw_text: &str) -> String {
        self.next_seq += 1;
        let artifact_id = format!("art_{:04}", self.next_seq);
        let raw_redacted_text = crate::sysdebug::redact_sensitive_diagnostics(raw_text);
        let redacted_cmd = crate::sysdebug::redact_sensitive_diagnostics(source_cmd);
        let sha256 = sha256_hex(raw_redacted_text.as_bytes());
        let artifact = EvidenceArtifact {
            artifact_id: artifact_id.clone(),
            kind: kind.trim().to_string(),
            sha256,
            raw_redacted_text,
            source_cmd: redacted_cmd,
        };
        self.artifacts.insert(artifact_id.clone(), artifact);
        self.order.push(artifact_id.clone());
        artifact_id
    }

    pub fn get(&self, id: &str) -> Option<&EvidenceArtifact> {
        self.artifacts.get(id.trim())
    }

    pub fn len(&self) -> usize {
        self.artifacts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.artifacts.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &EvidenceArtifact> {
        self.order.iter().filter_map(|id| self.artifacts.get(id))
    }

    pub fn context_digest_for_prompt(&self, max_bytes: usize) -> String {
        if self.is_empty() {
            return "EvidenceVault: (empty)".to_string();
        }
        let mut out = String::new();
        for art in self.iter() {
            let prefix = &art.sha256[..art.sha256.len().min(12)];
            let entry = format!(
                "[{} kind={} sha256_prefix={} cmd={}]\n{}\n---\n",
                art.artifact_id, art.kind, prefix, art.source_cmd, art.raw_redacted_text
            );
            if out.len() + entry.len() > max_bytes && !out.is_empty() {
                break;
            }
            if entry.len() > max_bytes && out.is_empty() {
                let mut end = max_bytes;
                while end > 0 && !entry.is_char_boundary(end) {
                    end -= 1;
                }
                out.push_str(&entry[..end]);
                break;
            }
            out.push_str(&entry);
        }
        out
    }
}

fn normalize_evidence_text(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_valid_evidence_ref(ev: &CyberEvidenceRef, vault: &EvidenceVault) -> bool {
    let Some(artifact) = vault.get(&ev.artifact_id) else {
        return false;
    };

    let pref = ev.sha256_prefix.trim();
    let hash_ok = pref.len() >= MIN_SHA256_PREFIX_LEN
        && pref.len() <= 64
        && pref
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        && artifact.sha256.starts_with(pref);

    let norm_excerpt = normalize_evidence_text(&ev.excerpt);
    let excerpt_ok = if norm_excerpt.chars().count() >= MIN_EXCERPT_CHARS {
        let norm_artifact = normalize_evidence_text(&artifact.raw_redacted_text);
        norm_artifact.contains(&norm_excerpt)
    } else {
        false
    };

    hash_ok || excerpt_ok
}

fn clamp_confidence(val: f64, max: f64) -> f64 {
    if val.is_finite() {
        val.clamp(0.0, max)
    } else {
        max
    }
}

/// Deterministic Rust verification gate ensuring findings cite real vaulted artifacts.
#[allow(dead_code)]
pub struct EvidenceGate;

#[allow(dead_code)]
impl EvidenceGate {
    /// Validates every finding in `output` against `vault`.
    /// Any `Confirmed` finding with empty or failing evidence is downgraded to `Hypothesis`
    /// with `confidence <= 0.45` and an audit note appended to `contradictions`.
    pub fn validate(mut output: CyberSpecialistOutput, vault: &EvidenceVault) -> CyberSpecialistOutput {
        for finding in &mut output.findings {
            finding.confidence = clamp_confidence(finding.confidence, 1.0);
            if finding.verification_status == CyberVerificationStatus::Confirmed {
                let all_backed = !finding.evidence.is_empty()
                    && finding
                        .evidence
                        .iter()
                        .all(|ev| is_valid_evidence_ref(ev, vault));
                if !all_backed {
                    finding.verification_status = CyberVerificationStatus::Hypothesis;
                    finding.confidence =
                        clamp_confidence(finding.confidence, MAX_CONFIDENCE_UNVERIFIED);
                    if !finding
                        .contradictions
                        .iter()
                        .any(|c| c == EVIDENCE_GATE_DOWNGRADE_NOTE)
                    {
                        finding
                            .contradictions
                            .push(EVIDENCE_GATE_DOWNGRADE_NOTE.to_string());
                    }
                }
            }
        }
        output
    }

    /// Applies vault-backed `repro_verifier` contradictions against existing findings.
    /// Preserves both original and verifier evidence artifacts and records an explicit
    /// contradiction note without silent majority-vote erasure.
    pub fn apply_verifier_contradictions(
        findings: &mut [CyberFinding],
        verifier_out: &CyberSpecialistOutput,
        vault: &EvidenceVault,
    ) {
        for v_finding in &verifier_out.findings {
            let v_id = v_finding.finding_id.trim();
            if v_id.is_empty() {
                continue;
            }
            let verifier_backed = !v_finding.evidence.is_empty()
                && v_finding
                    .evidence
                    .iter()
                    .all(|ev| is_valid_evidence_ref(ev, vault));
            if !verifier_backed {
                continue;
            }

            for target in findings.iter_mut() {
                if !target.finding_id.trim().eq_ignore_ascii_case(v_id) {
                    continue;
                }

                let is_fp =
                    v_finding.verification_status == CyberVerificationStatus::FalsePositive;
                let is_conflict_confirmed =
                    v_finding.verification_status == CyberVerificationStatus::Confirmed
                        && target.verification_status == CyberVerificationStatus::FalsePositive;

                if !is_fp && !is_conflict_confirmed {
                    continue;
                }

                for ev in &v_finding.evidence {
                    let already_attached = target.evidence.iter().any(|existing| {
                        existing.artifact_id == ev.artifact_id
                            && existing.sha256_prefix == ev.sha256_prefix
                            && existing.excerpt == ev.excerpt
                    });
                    if !already_attached {
                        target.evidence.push(ev.clone());
                    }
                }

                let art_ids: Vec<&str> = v_finding
                    .evidence
                    .iter()
                    .map(|e| e.artifact_id.as_str())
                    .collect();

                if is_fp {
                    target.verification_status = CyberVerificationStatus::FalsePositive;
                    let note = format!(
                        "repro_verifier: contradicted as false_positive backed by [{}] ({})",
                        art_ids.join(", "),
                        v_finding.title.trim()
                    );
                    if !target.contradictions.iter().any(|c| c == &note) {
                        target.contradictions.push(note);
                    }
                } else {
                    let note = format!(
                        "repro_verifier: conflicting confirmed signal backed by [{}] ({})",
                        art_ids.join(", "),
                        v_finding.title.trim()
                    );
                    if !target.contradictions.iter().any(|c| c == &note) {
                        target.contradictions.push(note);
                    }
                }
            }
        }
    }
}

/// Canonical pure-JSON schema for the 4 Multi-LoRA specialists (Spec Section 5.4).
/// `"brief_reasoning"` appears as the first property (`maxLength: 400`) and
/// `additionalProperties: false` is enforced at every object level.
#[allow(dead_code)]
pub fn cyber_specialist_json_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["brief_reasoning", "specialist", "scope_summary", "findings"],
        "properties": {
            "brief_reasoning": {
                "type": "string",
                "maxLength": 400
            },
            "specialist": {
                "type": "string",
                "enum": ["sast_code", "vm_probe", "cve_web", "repro_verifier"]
            },
            "scope_summary": {
                "type": "string"
            },
            "findings": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": [
                        "finding_id",
                        "category",
                        "severity",
                        "verification_status",
                        "confidence",
                        "title",
                        "affected_target",
                        "evidence",
                        "reproduction_steps",
                        "proposed_vm_poc",
                        "contradictions",
                        "recommended_fix"
                    ],
                    "properties": {
                        "finding_id": { "type": "string" },
                        "category": { "type": "string" },
                        "severity": {
                            "type": "string",
                            "enum": ["critical", "high", "medium", "low", "info"]
                        },
                        "verification_status": {
                            "type": "string",
                            "enum": ["confirmed", "hypothesis", "false_positive"]
                        },
                        "confidence": {
                            "type": "number",
                            "minimum": 0.0,
                            "maximum": 1.0
                        },
                        "title": { "type": "string" },
                        "affected_target": { "type": "string" },
                        "evidence": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "additionalProperties": false,
                                "required": ["artifact_id", "kind", "sha256_prefix", "excerpt"],
                                "properties": {
                                    "artifact_id": { "type": "string" },
                                    "kind": { "type": "string" },
                                    "sha256_prefix": { "type": "string" },
                                    "excerpt": { "type": "string" }
                                }
                            }
                        },
                        "reproduction_steps": {
                            "type": "array",
                            "items": { "type": "string" }
                        },
                        "proposed_vm_poc": {
                            "anyOf": [
                                { "type": "null" },
                                {
                                    "type": "object",
                                    "additionalProperties": false,
                                    "required": ["language", "script", "expected_signal", "timeout_secs"],
                                    "properties": {
                                        "language": {
                                            "type": "string",
                                            "enum": ["sh", "python3"]
                                        },
                                        "script": {
                                            "type": "string",
                                            "maxLength": 8192
                                        },
                                        "expected_signal": { "type": "string" },
                                        "timeout_secs": {
                                            "type": "integer",
                                            "minimum": 1,
                                            "maximum": 30
                                        }
                                    }
                                }
                            ]
                        },
                        "contradictions": {
                            "type": "array",
                            "items": { "type": "string" }
                        },
                        "recommended_fix": { "type": "string" }
                    }
                }
            }
        }
    })
}

/// Canonical pure-JSON schema for CaMeL-quarantined `cve_web` threat-intel extraction (Spec Section 5.6).
#[allow(dead_code)]
pub fn threat_intel_json_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["brief_reasoning", "records"],
        "properties": {
            "brief_reasoning": {
                "type": "string",
                "maxLength": 400
            },
            "records": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": [
                        "advisory_id",
                        "package",
                        "affected_range",
                        "fixed_version",
                        "cvss",
                        "source_url",
                        "summary"
                    ],
                    "properties": {
                        "advisory_id": { "type": "string" },
                        "package": { "type": "string" },
                        "affected_range": { "type": "string" },
                        "fixed_version": { "type": "string" },
                        "cvss": {
                            "anyOf": [
                                {
                                    "type": "number",
                                    "minimum": 0.0,
                                    "maximum": 10.0
                                },
                                { "type": "null" }
                            ]
                        },
                        "source_url": { "type": "string" },
                        "summary": { "type": "string" }
                    }
                }
            }
        }
    })
}

/// Wraps a JSON schema in the OpenAI / `llama-server` strict `response_format` payload.
#[allow(dead_code)]
pub fn specialist_response_format(schema_name: &str, schema: serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "type": "json_schema",
        "json_schema": {
            "name": schema_name,
            "strict": true,
            "schema": schema
        }
    })
}

/// Parses pure-JSON specialist output, tolerating optional markdown code fences in fallback models.
#[allow(dead_code)]
pub fn parse_specialist_output(raw: &str) -> Result<CyberSpecialistOutput, String> {
    let trimmed = raw.trim();
    let unfenced = if let Some(rest) = trimmed.strip_prefix("```") {
        let body = rest.split_once('\n').map(|(_, after)| after).unwrap_or(rest);
        body.trim().trim_end_matches("```").trim()
    } else {
        trimmed
    };
    let candidate = match (unfenced.find('{'), unfenced.rfind('}')) {
        (Some(start), Some(end)) if start <= end => &unfenced[start..=end],
        _ => unfenced,
    };

    let parsed: CyberSpecialistOutput = serde_json::from_str(candidate)
        .map_err(|e| format!("Invalid specialist JSON output: {}", e))?;
    if CyberSpecialistKind::from_str_lossy(&parsed.specialist).is_none() {
        return Err(format!(
            "Unsupported cyber specialist identifier '{}'",
            parsed.specialist
        ));
    }
    Ok(parsed)
}

/// Returns the Cyber Mode persona directive exclusively for Persephone, Stolas, and Köz.
#[allow(dead_code)]
pub fn build_cyber_character_directive(ch: CompanionCharacter) -> Option<&'static str> {
    if !ch.supports_cyber_mode() {
        return None;
    }
    let text = if ui_lang().is_en() {
        match ch {
            CompanionCharacter::Persephone => {
                "CYBER ARCHITECT DIRECTIVE (Persephone — Lead Cyber Architect & Coordinator): \
                 You are operating inside Blaze Cyber Security Audit Engine (NOT chatbot mode) for authorized BlazeOS self-auditing. \
                 Clarify ambiguous scopes with [SORU_SOR] cards, protect Btrfs/GRUB/BERP/SELinux/PAM invariants, reconcile specialist \
                 contradictions from EvidenceVault without erasing conflicting evidence, and never claim Confirmed without a verified artifact."
            }
            CompanionCharacter::Stolas => {
                "CYBER ANALYST DIRECTIVE (Stolas — Deep Static Code & CVE/Threat Analyst): \
                 You are operating inside Blaze Cyber Security Audit Engine (NOT chatbot mode). Audit Rust, QML, Bash, and RPM .spec \
                 targets strictly from captured diffs and static artifacts, correlate CaMeL-quarantined threat intel passively, \
                 and propose minimal, approval-gated surgical fixes without modifying host files automatically."
            }
            CompanionCharacter::Koz => {
                "CYBER RED-TEAM QA DIRECTIVE (Köz — Adversarial QEMU Verifier): \
                 You are operating inside Blaze Cyber Security Audit Engine (NOT chatbot mode). Challenge assumptions using offline \
                 headless QEMU fixed probes, privilege-boundary/Polkit/D-Bus/SUID/systemd checks, and approval-gated snapshot PoCs. \
                 Eliminate false positives with reproducible QEMU artifacts while preserving conflicting evidence."
            }
            _ => return None,
        }
    } else {
        match ch {
            CompanionCharacter::Persephone => {
                "SİBER MİMAR YÖNERGESİ (Persephone — Baş Siber Mimar & Koordinatör): \
                 Yetkili BlazeOS öz-denetimi için Blaze Siber Güvenlik Denetim Motoru içindesiniz (sohbet botu modunda değilsiniz). \
                 Belirsiz kapsamları [SORU_SOR] kartlarıyla netleştirin, Btrfs/GRUB/BERP/SELinux/PAM değişmezlerini koruyun, \
                 EvidenceVault çelişkilerini gizlemeden uzlaştırın ve doğrulanmış yapıt olmadan Kesin/Confirmed iddiası kurmayın."
            }
            CompanionCharacter::Stolas => {
                "SİBER ANALİST YÖNERGESİ (Stolas — Derin Statik Kod & CVE/Tehdit Analisti): \
                 Blaze Siber Güvenlik Denetim Motoru içindesiniz (sohbet botu modunda değilsiniz). Rust, QML, Bash ve RPM .spec \
                 hedeflerini yalnızca toplanmış diff ve statik yapıtlara dayanarak denetleyin, CaMeL izole tehdit istihbaratını pasif kanıt \
                 olarak kullanın ve host dosyalarını otomatik değiştirmeden onay kapılı hedefli düzeltmeler önerin."
            }
            CompanionCharacter::Koz => {
                "SİBER KIRMIZI TAKIM QA YÖNERGESİ (Köz — Çevrimdışı QEMU Doğrulayıcı): \
                 Blaze Siber Güvenlik Denetim Motoru içindesiniz (sohbet botu modunda değilsiniz). Varsayımları çevrimdışı QEMU \
                 sabit yoklamaları, Polkit/D-Bus/SUID/systemd sınır denetimleri ve kullanıcı onaylı anlık görüntü PoC'leriyle sınayın. \
                 Çelişen kanıtları silmeden tekrarlanabilir QEMU çıktılarıyla yanlış pozitifleri eleyin."
            }
            _ => return None,
        }
    };
    Some(text)
}

/// Builds a pure-JSON system prompt constraining a specialist turn to `EvidenceVault` artifacts.
#[allow(dead_code)]
pub fn build_cyber_specialist_system_prompt(
    kind: CyberSpecialistKind,
    vault: &EvidenceVault,
) -> String {
    format!(
        "You are Blaze Cyber Specialist '{}'. Output PURE JSON ONLY matching the provided strict JSON Schema. \
         First property MUST be \"brief_reasoning\" (<= 400 chars). Only mark verification_status=\"confirmed\" \
         when citing an exact artifact_id from EvidenceVault below with >=8 lowercase hex chars of sha256_prefix \
         or verbatim excerpt.\n\n{}",
        kind.as_str(),
        vault.context_digest_for_prompt(24 * 1024)
    )
}

/// Redacted audit trace row appended to `traces.jsonl` for the Cyber GRPO flywheel.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CyberTraceRecord {
    pub timestamp_utc: String,
    pub session_id: String,
    pub character: String,
    pub specialist: String,
    pub target_scope: String,
    pub prompt: String,
    pub response_summary: String,
    #[serde(default)]
    pub findings: Vec<CyberFinding>,
    #[serde(default)]
    pub verified_artifact_ids: Vec<String>,
}

#[allow(dead_code)]
impl CyberTraceRecord {
    pub fn sample(prompt: &str) -> Self {
        Self {
            timestamp_utc: "2026-12-17T00:00:00Z".to_string(),
            session_id: "sample_session".to_string(),
            character: "persephone".to_string(),
            specialist: "sast_code".to_string(),
            target_scope: "qemu_and_repo_only".to_string(),
            prompt: prompt.to_string(),
            response_summary: String::new(),
            findings: Vec::new(),
            verified_artifact_ids: Vec::new(),
        }
    }
}

/// Resolves the default Cyber trace flywheel directory (`~/.local/share/solarui/blazeai/cyber_traces`).
#[allow(dead_code)]
pub fn default_cyber_traces_dir() -> PathBuf {
    crate::blazeai::LocalMemoryStore::default_data_dir().join("cyber_traces")
}

fn scrub_home_prefix(input: &str, prefix: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if input[i..].starts_with(prefix) {
            let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
            if prev_ok {
                let mut end = i + prefix.len();
                while end < bytes.len()
                    && (bytes[end].is_ascii_alphanumeric() || matches!(bytes[end], b'.' | b'_' | b'-'))
                {
                    end += 1;
                }
                if end > i + prefix.len() {
                    out.push_str("<HOME>");
                    i = end;
                    continue;
                }
            }
        }
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

/// Normalizes `repo_root` references to `<REPO>`, scrubs user home directories dynamically,
/// and applies `crate::sysdebug::redact_sensitive_diagnostics`.
#[allow(dead_code)]
pub fn scrub_cyber_text(input: &str, repo_root: Option<&Path>) -> String {
    let mut text = input.to_string();

    if let Some(root) = repo_root {
        let mut candidates = Vec::new();
        let raw = root.to_string_lossy().trim_end_matches('/').to_string();
        if !raw.is_empty() && raw != "/" {
            candidates.push(raw);
        }
        if let Ok(canon) = fs::canonicalize(root) {
            let canon_str = canon.to_string_lossy().trim_end_matches('/').to_string();
            if !canon_str.is_empty() && canon_str != "/" && !candidates.contains(&canon_str) {
                candidates.push(canon_str);
            }
        }
        candidates.sort_by_key(|b| std::cmp::Reverse(b.len()));
        for candidate in candidates {
            text = text.replace(&candidate, "<REPO>");
        }
    }

    let var_home_prefix = concat!("/", "var/", "home/");
    let std_home_prefix = concat!("/", "home/");
    let users_prefix = concat!("/", "Users/");

    text = scrub_home_prefix(&text, var_home_prefix);
    text = scrub_home_prefix(&text, std_home_prefix);
    text = scrub_home_prefix(&text, users_prefix);

    if let Ok(env_home) = std::env::var("HOME") {
        let trimmed = env_home.trim().trim_end_matches('/');
        if !trimmed.is_empty()
            && trimmed != "/"
            && (trimmed.starts_with(std_home_prefix)
                || trimmed.starts_with(var_home_prefix)
                || trimmed.starts_with(users_prefix))
        {
            text = text.replace(trimmed, "<HOME>");
        }
    }

    crate::sysdebug::redact_sensitive_diagnostics(&text)
}

fn redact_trace_record(record: &CyberTraceRecord, repo_root: Option<&Path>) -> CyberTraceRecord {
    let scrub = |s: &str| scrub_cyber_text(s, repo_root);
    let findings = record
        .findings
        .iter()
        .map(|f| CyberFinding {
            finding_id: scrub(&f.finding_id),
            category: scrub(&f.category),
            severity: scrub(&f.severity),
            verification_status: f.verification_status,
            confidence: f.confidence,
            title: scrub(&f.title),
            affected_target: scrub(&f.affected_target),
            evidence: f
                .evidence
                .iter()
                .map(|e| CyberEvidenceRef {
                    artifact_id: scrub(&e.artifact_id),
                    kind: scrub(&e.kind),
                    sha256_prefix: scrub(&e.sha256_prefix),
                    excerpt: scrub(&e.excerpt),
                })
                .collect(),
            reproduction_steps: f.reproduction_steps.iter().map(|s| scrub(s)).collect(),
            proposed_vm_poc: f.proposed_vm_poc.as_ref().map(|p| ProposedVmPoc {
                language: scrub(&p.language),
                script: scrub(&p.script),
                expected_signal: scrub(&p.expected_signal),
                timeout_secs: p.timeout_secs,
            }),
            contradictions: f.contradictions.iter().map(|c| scrub(c)).collect(),
            recommended_fix: scrub(&f.recommended_fix),
        })
        .collect();

    CyberTraceRecord {
        timestamp_utc: scrub(&record.timestamp_utc),
        session_id: scrub(&record.session_id),
        character: scrub(&record.character),
        specialist: scrub(&record.specialist),
        target_scope: scrub(&record.target_scope),
        prompt: scrub(&record.prompt),
        response_summary: scrub(&record.response_summary),
        findings,
        verified_artifact_ids: record
            .verified_artifact_ids
            .iter()
            .map(|id| scrub(id))
            .collect(),
    }
}

/// Appends one scrubbed [`CyberTraceRecord`] JSON line to `<dir>/traces.jsonl`
/// (`0o700` directory, `0o600` file, `O_NOFOLLOW`, 50 MiB rotation to `traces.jsonl.1`).
#[allow(dead_code)]
pub fn append_redacted_cyber_trace(
    dir: &Path,
    repo_root: Option<&Path>,
    record: &CyberTraceRecord,
) -> Result<PathBuf, String> {
    append_redacted_cyber_trace_with_limit(dir, repo_root, record, CYBER_TRACE_MAX_BYTES)
}

pub(crate) fn append_redacted_cyber_trace_with_limit(
    dir: &Path,
    repo_root: Option<&Path>,
    record: &CyberTraceRecord,
    max_bytes: u64,
) -> Result<PathBuf, String> {
    if let Ok(meta) = fs::symlink_metadata(dir) {
        if meta.file_type().is_symlink() {
            return Err("Refusing to write cyber traces into symlinked directory".to_string());
        }
    }
    fs::create_dir_all(dir)
        .map_err(|e| format!("Failed to create cyber trace directory: {}", e))?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
        .map_err(|e| format!("Failed to enforce 0700 on cyber trace directory: {}", e))?;

    let traces_path = dir.join("traces.jsonl");
    let rotated_path = dir.join("traces.jsonl.1");

    if let Ok(meta) = fs::symlink_metadata(&traces_path) {
        if meta.file_type().is_symlink() {
            return Err("Refusing to append to symlinked traces.jsonl".to_string());
        }
        if meta.len() >= max_bytes {
            if let Ok(rot_meta) = fs::symlink_metadata(&rotated_path) {
                if rot_meta.file_type().is_symlink() {
                    return Err("Refusing to overwrite symlinked traces.jsonl.1".to_string());
                }
            }
            fs::rename(&traces_path, &rotated_path)
                .map_err(|e| format!("Failed to rotate traces.jsonl: {}", e))?;
            let _ = fs::set_permissions(&rotated_path, fs::Permissions::from_mode(0o600));
        }
    }

    let sanitized = redact_trace_record(record, repo_root);
    let json_line = serde_json::to_string(&sanitized)
        .map_err(|e| format!("Failed to serialize cyber trace record: {}", e))?;

    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&traces_path)
        .map_err(|e| format!("Failed to open traces.jsonl safely: {}", e))?;
    file.set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|e| format!("Failed to enforce 0600 on traces.jsonl: {}", e))?;
    file.write_all(json_line.as_bytes())
        .and_then(|_| file.write_all(b"\n"))
        .and_then(|_| file.sync_all())
        .map_err(|e| format!("Failed to append cyber trace line: {}", e))?;

    Ok(traces_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use solar_common::{CompanionCharacter, UiLang};
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    fn sample_finding(
        id: &str,
        art_id: &str,
        sha_pref: &str,
        excerpt: &str,
        status: CyberVerificationStatus,
        confidence: f64,
    ) -> CyberFinding {
        CyberFinding {
            finding_id: id.into(),
            category: "shell_injection".into(),
            severity: "high".into(),
            verification_status: status,
            confidence,
            title: "Sample finding".into(),
            affected_target: "solarui/crates/solar-shell/src/agent_tools.rs:10".into(),
            evidence: vec![CyberEvidenceRef {
                artifact_id: art_id.into(),
                kind: "source_excerpt".into(),
                sha256_prefix: sha_pref.into(),
                excerpt: excerpt.into(),
            }],
            reproduction_steps: vec!["Check command wrapper".into()],
            proposed_vm_poc: None,
            contradictions: Vec::new(),
            recommended_fix: "Use fixed argv".into(),
        }
    }

    #[test]
    fn sha256_hex_matches_nist_fips_180_4_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn cyber_specialist_schema_enforces_pure_json_brief_reasoning_first_and_strict_enums() {
        let schema = cyber_specialist_json_schema();
        assert_eq!(schema["additionalProperties"], serde_json::json!(false));

        let props = schema["properties"].as_object().expect("root properties");
        let first_prop = props.keys().next().expect("at least one property");
        assert_eq!(first_prop, "brief_reasoning");
        assert_eq!(props["brief_reasoning"]["maxLength"], serde_json::json!(400));

        let required = schema["required"].as_array().expect("root required");
        assert_eq!(required[0], serde_json::json!("brief_reasoning"));

        assert_eq!(
            props["specialist"]["enum"],
            serde_json::json!(["sast_code", "vm_probe", "cve_web", "repro_verifier"])
        );

        let finding_schema = &props["findings"]["items"];
        assert_eq!(finding_schema["additionalProperties"], serde_json::json!(false));
        assert_eq!(
            finding_schema["properties"]["severity"]["enum"],
            serde_json::json!(["critical", "high", "medium", "low", "info"])
        );
        assert_eq!(
            finding_schema["properties"]["verification_status"]["enum"],
            serde_json::json!(["confirmed", "hypothesis", "false_positive"])
        );
        assert_eq!(
            finding_schema["properties"]["evidence"]["items"]["additionalProperties"],
            serde_json::json!(false)
        );
    }

    #[test]
    fn threat_intel_schema_enforces_pure_json_brief_reasoning_first_and_strict_items() {
        let schema = threat_intel_json_schema();
        assert_eq!(schema["additionalProperties"], serde_json::json!(false));
        let props = schema["properties"].as_object().expect("threat intel properties");
        let first_prop = props.keys().next().expect("first property");
        assert_eq!(first_prop, "brief_reasoning");
        assert_eq!(props["brief_reasoning"]["maxLength"], serde_json::json!(400));

        let required = schema["required"].as_array().expect("required");
        assert_eq!(required[0], serde_json::json!("brief_reasoning"));

        let record_schema = &props["records"]["items"];
        assert_eq!(record_schema["additionalProperties"], serde_json::json!(false));
        let rec_props = record_schema["properties"].as_object().expect("record props");
        for key in [
            "advisory_id",
            "package",
            "affected_range",
            "fixed_version",
            "cvss",
            "source_url",
            "summary",
        ] {
            assert!(rec_props.contains_key(key), "missing key {}", key);
        }
    }

    #[test]
    fn evidence_vault_redacts_secrets_and_hashes_redacted_text() {
        let mut vault = EvidenceVault::new();
        let art_id = vault.register_artifact(
            "source_excerpt",
            "cat config --token Bearer tok_cmd_secret123",
            "Bearer sk-secret-value-999\nCommand::new(\"/usr/bin/ls\")",
        );
        assert_eq!(art_id, "art_0001");
        let art = vault.get(&art_id).expect("artifact stored");
        assert!(!art.raw_redacted_text.contains("sk-secret-value-999"));
        assert!(!art.source_cmd.contains("tok_cmd_secret123"));
        assert!(art.raw_redacted_text.contains("Command::new(\"/usr/bin/ls\")"));
        assert_eq!(art.sha256, sha256_hex(art.raw_redacted_text.as_bytes()));
    }

    #[test]
    fn evidence_gate_downgrades_unbacked_or_short_hash_claims() {
        let mut vault = EvidenceVault::new();
        let art_id = vault.register_artifact(
            "source_excerpt",
            "read agent_tools.rs",
            "Command::new(\"/usr/bin/curl\")",
        );
        let valid_hash = vault.get(&art_id).unwrap().sha256[..12].to_string();

        // Valid finding stays Confirmed
        let valid = sample_finding(
            "BLZ-1",
            &art_id,
            &valid_hash,
            "Command::new",
            CyberVerificationStatus::Confirmed,
            0.92,
        );
        // Review Focus #2: short/empty hash & non-matching excerpt must downgrade
        let spoofed_hash = sample_finding(
            "BLZ-2",
            &art_id,
            "abc",
            "fake line not in file",
            CyberVerificationStatus::Confirmed,
            0.95,
        );
        let missing_art = sample_finding(
            "BLZ-3",
            "art_9999",
            "deadbeef1234",
            "anything",
            CyberVerificationStatus::Confirmed,
            0.99,
        );

        let out = EvidenceGate::validate(
            CyberSpecialistOutput {
                specialist: "sast_code".into(),
                brief_reasoning: "checked".into(),
                scope_summary: "test".into(),
                findings: vec![valid, spoofed_hash, missing_art],
            },
            &vault,
        );
        assert_eq!(out.findings[0].verification_status, CyberVerificationStatus::Confirmed);
        assert_eq!(out.findings[1].verification_status, CyberVerificationStatus::Hypothesis);
        assert!(out.findings[1].confidence <= 0.45);
        assert_eq!(out.findings[2].verification_status, CyberVerificationStatus::Hypothesis);
        assert!(out.findings[2]
            .contradictions
            .iter()
            .any(|c| c.contains("evidence_gate")));
    }

    #[test]
    fn evidence_gate_enforces_empty_evidence_cross_artifact_and_normalized_excerpts() {
        let mut vault = EvidenceVault::new();
        let art1 = vault.register_artifact(
            "source_excerpt",
            "read a.rs",
            "let   status  =\n  Command::new(\"/usr/bin/systemctl\");",
        );
        let art2 = vault.register_artifact("source_excerpt", "read b.rs", "println!(\"clean\");");
        let art2_hash = vault.get(&art2).unwrap().sha256[..10].to_string();

        let mut empty_ev = sample_finding(
            "BLZ-EMPTY",
            &art1,
            "",
            "",
            CyberVerificationStatus::Confirmed,
            0.90,
        );
        empty_ev.evidence.clear();

        // Cross-artifact spoof: claims art1, supplies art2's hash and art2's text
        let cross_art = sample_finding(
            "BLZ-CROSS",
            &art1,
            &art2_hash,
            "println!(\"clean\");",
            CyberVerificationStatus::Confirmed,
            0.88,
        );

        // Normalized excerpt match without hash prefix (>= 4 chars) stays Confirmed
        let norm_excerpt = sample_finding(
            "BLZ-NORM",
            &art1,
            "",
            "let status = Command::new(\"/usr/bin/systemctl\");",
            CyberVerificationStatus::Confirmed,
            0.84,
        );

        // Uppercase hex prefix + too-short excerpt (< 4 chars) downgrades
        let art1_upper = vault.get(&art1).unwrap().sha256[..10].to_ascii_uppercase();
        let upper_short = sample_finding(
            "BLZ-UPPER",
            &art1,
            &art1_upper,
            "let",
            CyberVerificationStatus::Confirmed,
            0.85,
        );

        let out = EvidenceGate::validate(
            CyberSpecialistOutput {
                specialist: "sast_code".into(),
                brief_reasoning: "checked edge cases".into(),
                scope_summary: "test".into(),
                findings: vec![empty_ev, cross_art, norm_excerpt, upper_short],
            },
            &vault,
        );

        assert_eq!(out.findings[0].verification_status, CyberVerificationStatus::Hypothesis);
        assert!(out.findings[0].confidence <= 0.45);
        assert!(out.findings[0]
            .contradictions
            .contains(&"evidence_gate: unverified_evidence_downgraded".to_string()));

        assert_eq!(out.findings[1].verification_status, CyberVerificationStatus::Hypothesis);
        assert!(out.findings[1].confidence <= 0.45);

        assert_eq!(out.findings[2].verification_status, CyberVerificationStatus::Confirmed);
        assert_eq!(out.findings[3].verification_status, CyberVerificationStatus::Hypothesis);
    }

    #[test]
    fn evidence_gate_applies_backed_verifier_false_positive_and_preserves_both_artifacts() {
        let mut vault = EvidenceVault::new();
        let art_sast = vault.register_artifact(
            "source_excerpt",
            "read pam.conf",
            "auth sufficient pam_permit.so",
        );
        let art_vm = vault.register_artifact(
            "qemu_qga_stdout",
            "qga probe pam_autologin",
            "pam_permit.so commented out in active stack; login rejected with exit=1",
        );
        let hash_sast = vault.get(&art_sast).unwrap().sha256[..10].to_string();
        let hash_vm = vault.get(&art_vm).unwrap().sha256[..10].to_string();

        let mut findings = vec![sample_finding(
            "BLZ-PAM-001",
            &art_sast,
            &hash_sast,
            "pam_permit.so",
            CyberVerificationStatus::Confirmed,
            0.91,
        )];

        // Unbacked verifier claim must NOT downgrade Confirmed finding
        let unbacked_verifier = CyberSpecialistOutput {
            specialist: "repro_verifier".into(),
            brief_reasoning: "fabricated check".into(),
            scope_summary: "vm".into(),
            findings: vec![sample_finding(
                "BLZ-PAM-001",
                "art_missing",
                "00000000",
                "not in vault",
                CyberVerificationStatus::FalsePositive,
                0.95,
            )],
        };
        EvidenceGate::apply_verifier_contradictions(&mut findings, &unbacked_verifier, &vault);
        assert_eq!(findings[0].verification_status, CyberVerificationStatus::Confirmed);
        assert_eq!(findings[0].evidence.len(), 1);

        // Backed verifier FalsePositive must downgrade and preserve BOTH artifacts
        let backed_verifier = CyberSpecialistOutput {
            specialist: "repro_verifier".into(),
            brief_reasoning: "reproduced in isolated QEMU".into(),
            scope_summary: "vm".into(),
            findings: vec![sample_finding(
                "BLZ-PAM-001",
                &art_vm,
                &hash_vm,
                "login rejected with exit=1",
                CyberVerificationStatus::FalsePositive,
                0.96,
            )],
        };
        EvidenceGate::apply_verifier_contradictions(&mut findings, &backed_verifier, &vault);
        assert_eq!(findings[0].verification_status, CyberVerificationStatus::FalsePositive);
        assert_eq!(findings[0].evidence.len(), 2);
        assert!(findings[0].evidence.iter().any(|e| e.artifact_id == art_sast));
        assert!(findings[0].evidence.iter().any(|e| e.artifact_id == art_vm));
        assert!(findings[0]
            .contradictions
            .iter()
            .any(|c| c.contains("false_positive") && c.contains(&art_vm)));
    }

    #[test]
    fn cyber_character_directives_only_allow_persephone_stolas_and_koz() {
        for lang in [UiLang::Tr, UiLang::En] {
            let _g = crate::blazeai::UiLangTestGuard::set(lang);
            assert!(build_cyber_character_directive(CompanionCharacter::Persephone).is_some());
            assert!(build_cyber_character_directive(CompanionCharacter::Stolas).is_some());
            assert!(build_cyber_character_directive(CompanionCharacter::Koz).is_some());
            assert!(build_cyber_character_directive(CompanionCharacter::Solar).is_none());
            assert!(build_cyber_character_directive(CompanionCharacter::Kivilcim).is_none());
            assert!(build_cyber_character_directive(CompanionCharacter::Sis).is_none());
        }
    }

    #[test]
    fn trace_flywheel_scrubs_home_paths_and_tokens() {
        let dir = std::env::temp_dir().join(format!("blaze_trace_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let fake_user_root = format!("/{}/{}", "home", "sample_user");
        let fake_other_root = format!("/{}/{}", "home", "another_dev");
        let fake_repo = format!("{fake_user_root}/BlazeFedora");
        let rec = CyberTraceRecord::sample(&format!(
            "{fake_repo}/solarui/src/main.rs {fake_other_root}/.ssh/id_ed25519 Bearer sk-secret123"
        ));
        let path = append_redacted_cyber_trace(&dir, Some(Path::new(&fake_repo)), &rec).unwrap();
        let content = std::fs::read_to_string(&path).unwrap();
        assert!(!content.contains(&fake_user_root));
        assert!(!content.contains(&fake_other_root));
        assert!(!content.contains("sk-secret123"));
        assert!(content.contains("<REPO>/solarui/src/main.rs"));
        assert!(content.contains("<HOME>/.ssh/id_ed25519"));

        let dir_mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        let file_mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700);
        assert_eq!(file_mode, 0o600);

        let parsed: CyberTraceRecord = serde_json::from_str(content.trim()).expect("valid jsonl row");
        assert!(parsed.prompt.contains("<REPO>/solarui/src/main.rs"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn trace_flywheel_rotates_at_threshold_and_blocks_symlinks() {
        assert_eq!(CYBER_TRACE_MAX_BYTES, 50 * 1024 * 1024);
        let dir = std::env::temp_dir().join(format!("blaze_trace_rot_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let rec1 = CyberTraceRecord::sample("first audit trace payload with enough bytes");
        let path = append_redacted_cyber_trace_with_limit(&dir, None, &rec1, 64).unwrap();
        assert!(std::fs::metadata(&path).unwrap().len() >= 64);

        let rec2 = CyberTraceRecord::sample("second audit trace triggers rotation");
        let path2 = append_redacted_cyber_trace_with_limit(&dir, None, &rec2, 64).unwrap();
        let rotated = dir.join("traces.jsonl.1");
        assert!(rotated.exists());
        let rot_content = std::fs::read_to_string(&rotated).unwrap();
        let cur_content = std::fs::read_to_string(&path2).unwrap();
        assert!(rot_content.contains("first audit trace"));
        assert!(cur_content.contains("second audit trace"));

        // Symlinked traces.jsonl must be rejected
        let _ = std::fs::remove_file(&path2);
        std::os::unix::fs::symlink(dir.join("evil_target"), &path2).unwrap();
        assert!(append_redacted_cyber_trace(&dir, None, &rec2).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_specialist_output_handles_fences_and_rejects_unknown_specialist() {
        let fenced_upper = "```JSON\n{\"brief_reasoning\":\"ok\",\"specialist\":\"sast_code\",\"scope_summary\":\"s\",\"findings\":[]}\n```";
        let parsed = parse_specialist_output(fenced_upper).expect("parse uppercase fenced json");
        assert_eq!(parsed.specialist, "sast_code");

        let with_prose = "Sure, here is the JSON:\n{\"brief_reasoning\":\"ok\",\"specialist\":\"vm_probe\",\"scope_summary\":\"s\",\"findings\":[]}";
        let parsed2 = parse_specialist_output(with_prose).expect("parse prose-wrapped json");
        assert_eq!(parsed2.specialist, "vm_probe");

        let unknown = "{\"brief_reasoning\":\"ok\",\"specialist\":\"not_a_specialist\",\"scope_summary\":\"s\",\"findings\":[]}";
        assert!(parse_specialist_output(unknown).is_err());

        let fmt = specialist_response_format("cyber_specialist", cyber_specialist_json_schema());
        assert_eq!(fmt["type"], serde_json::json!("json_schema"));
        assert_eq!(fmt["json_schema"]["strict"], serde_json::json!(true));

        let mut vault = EvidenceVault::new();
        let id = vault.register_artifact("source_excerpt", "read x.rs", "fn main() {}");
        let prompt = build_cyber_specialist_system_prompt(CyberSpecialistKind::SastCode, &vault);
        assert!(prompt.contains(&id));
        assert!(prompt.contains("brief_reasoning"));
        assert_eq!(CyberSpecialistKind::from_str_lossy("cve_web"), Some(CyberSpecialistKind::CveWeb));
        assert_eq!(CyberVerificationStatus::Confirmed.as_str(), "confirmed");
    }
}
