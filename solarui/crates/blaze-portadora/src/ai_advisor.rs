//! Optional Blaze AI Motion local Ollama advisor for Portadora (`off` | `assisted` | `advanced`).
//!
//! HARD INVARIANTS:
//! 1. Strictly opt-in (`AiMode::Off` by default) and gated by BlazeOS KVKK consent
//!    (`OmnibarConfig::allows_local_ai()`) + loopback-only Ollama URL (`is_loopback_http_url`).
//! 2. Advisory-only: returns an `AiAdvisorNote` that can NEVER modify `SecurityAudit`,
//!    `has_critical_veto`, or `AuditVerdict`.

use crate::ir::{AiAdvisorNote, AiMode, PortabilityReport};
use anyhow::{bail, Result};
use solar_common::{is_loopback_http_url, OmnibarConfig};
use std::io::Write;
use std::process::{Command, Stdio};

pub const AUTHORITY_DISCLAIMER: &str =
    "Blaze AI Motion yalnızca öneri sunar; güvenlik kararı ve Rejected vetosu yalnızca deterministik Rust motoruna aittir.";

const ASSISTED_MODELS: &[&str] = &["qwen3.5:4b", "qwen2.5:3b", "deepseek-coder:6.7b"];
const ADVANCED_MODELS: &[&str] = &[
    "qwen3.5:4b",
    "deepseek-coder:6.7b",
    "mimo:7b",
    "gemma4:e4b",
    "gemma3:4b",
];

/// Verifies KVKK local AI consent and loopback-only Ollama endpoint.
pub fn verify_ai_advisor_policy(omnibar: &OmnibarConfig) -> Result<String> {
    if !omnibar.allows_local_ai() {
        bail!("KVKK yerel yapay zeka onayı gerekli (Blaze AI Motion veya SolarUI Ayarları -> Gizlilik)");
    }
    let raw_url = omnibar.ai_custom_base_url.trim();
    let base = if raw_url.is_empty() {
        "http://127.0.0.1:11434"
    } else {
        raw_url.trim_end_matches('/')
    };
    if !is_loopback_http_url(base) {
        bail!("Portadora AI Advisor yalnızca yerel loopback Ollama adresine izin verir (reddedilen: {base})");
    }
    Ok(base.to_string())
}

fn list_local_ollama_models(base_url: &str) -> Vec<String> {
    let url = format!("{base_url}/api/tags");
    let Ok(out) = Command::new("/usr/bin/curl")
        .args(["--proto", "=http", "-fsS", "--connect-timeout", "2", "--max-time", "5", "--", &url])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
        return Vec::new();
    };
    val.get("models")
        .and_then(|m| m.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.get("name").and_then(|n| n.as_str()).map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn query_ollama_single(base_url: &str, model: &str, prompt: &str) -> Result<String> {
    let url = format!("{base_url}/api/generate");
    let body = serde_json::json!({
        "model": model,
        "prompt": prompt,
        "stream": false,
        "options": { "temperature": 0.2, "num_predict": 240 }
    });
    let payload = serde_json::to_vec(&body)?;

    let mut child = Command::new("/usr/bin/curl")
        .args([
            "--proto",
            "=http",
            "-fsS",
            "--connect-timeout",
            "3",
            "--max-time",
            "45",
            "-H",
            "Content-Type: application/json",
            "-d",
            "@-",
            "--",
            &url,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(&payload);
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        bail!("Ollama query failed for model {model}");
    }
    let val: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    Ok(val
        .get("response")
        .and_then(|r| r.as_str())
        .unwrap_or("")
        .trim()
        .to_string())
}

/// Produces an advisory `AiAdvisorNote` without ever touching `report.security` or `report.verdict`.
pub fn consult_ai_advisor(
    mode: AiMode,
    omnibar: &OmnibarConfig,
    report: &PortabilityReport,
) -> Result<Option<AiAdvisorNote>> {
    if mode == AiMode::Off {
        return Ok(None);
    }
    let base_url = verify_ai_advisor_policy(omnibar)?;
    let available = list_local_ollama_models(&base_url);
    if available.is_empty() {
        return Ok(Some(AiAdvisorNote {
            mode,
            models_consulted: Vec::new(),
            consent_verified: true,
            summary: "Yerel Ollama servisi erişilebilir değil veya kurulu model yok; yalnızca deterministik denetim kullanıldı.".to_string(),
            dependency_hints: Vec::new(),
            authority_disclaimer: AUTHORITY_DISCLAIMER.to_string(),
        }));
    }

    let preferred = match mode {
        AiMode::Off => &[][..],
        AiMode::Assisted => ASSISTED_MODELS,
        AiMode::Advanced => ADVANCED_MODELS,
    };
    let max_models = if mode == AiMode::Advanced { 2 } else { 1 };
    let mut chosen: Vec<String> = Vec::new();
    for pref in preferred {
        if let Some(found) = available.iter().find(|a| a.starts_with(pref)) {
            if !chosen.contains(found) {
                chosen.push(found.clone());
                if chosen.len() >= max_models {
                    break;
                }
            }
        }
    }
    if chosen.is_empty() {
        chosen.push(available[0].clone());
    }

    let unmapped: Vec<&str> = report
        .dependencies
        .iter()
        .filter(|d| d.source == "unmapped")
        .map(|d| d.arch_name.as_str())
        .collect();
    let prompt = format!(
        "Sen BlazeOS Fedora 45 Portadora yardımcısısın. Yalnızca kısa ve teknik Türkçe özet ver (en fazla 4 cümle).\n\
         Paket: {} ({})\n\
         Derleme: {:?}\n\
         Skor: {}/100, Karar: {:?}, Kritik bulgu: {}\n\
         Eşleşmeyen Arch bağımlılıkları: {:?}\n\
         Önerilen strateji: {:?}\n\
         Kullanıcıya Fedora 45 uyumluluğu ve eşleşmeyen bağımlılıklar hakkında kısa tavsiye ver; güvenlik kararını değiştirme.",
        report.ir.pkgname,
        report.ir.full_version(),
        report.ir.build_system,
        report.score,
        report.verdict,
        report.security.critical_count,
        unmapped,
        report.recommended_strategy
    );

    let mut responses = Vec::new();
    let mut consulted = Vec::new();
    for model in &chosen {
        if let Ok(text) = query_ollama_single(&base_url, model, &prompt) {
            if !text.is_empty() {
                consulted.push(model.clone());
                responses.push(format!("[{model}] {text}"));
            }
        }
    }

    let summary = if responses.is_empty() {
        "Yerel Ollama yanıt veremedi; deterministik Portadora raporu geçerlidir.".to_string()
    } else {
        responses.join("\n\n")
    };

    Ok(Some(AiAdvisorNote {
        mode,
        models_consulted: consulted,
        consent_verified: true,
        summary,
        dependency_hints: unmapped
            .into_iter()
            .map(|u| format!("Arch bağımlılığı '{u}' için Fedora 45 karşılığı manuel kontrol edilebilir veya Arch OCI sandbox kullanılabilir."))
            .collect(),
        authority_disclaimer: AUTHORITY_DISCLAIMER.to_string(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use solar_common::AiPrivacyConsentScope;

    #[test]
    fn enforces_kvkk_consent_and_loopback_only_ollama() {
        let mut cfg = OmnibarConfig::default();
        assert!(verify_ai_advisor_policy(&cfg).is_err(), "default config has no KVKK consent");

        cfg.grant_ai_privacy_consent(AiPrivacyConsentScope::LocalOnly, "2026-12-14T20:00:00Z");
        assert!(verify_ai_advisor_policy(&cfg).is_ok());

        cfg.ai_custom_base_url = "https://remote-attacker.example:11434".to_string();
        assert!(
            verify_ai_advisor_policy(&cfg).is_err(),
            "remote non-loopback Ollama must be blocked"
        );
    }
}
