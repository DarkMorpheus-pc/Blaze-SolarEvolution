// ==============================================================================
// Blaze AI Motion & Circle to Search — Shared KVKK / Privacy Consent Engine,
// Local Data Purge, Cloud/Local Route Badges, and Reusable GTK4 Gate Widgets
// ==============================================================================

use crate::blazeai::{BlazeAiSecrets, LocalMemoryStore};
use crate::brain_store::BrainStore;
use crate::studio_views::provider_display_name;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, CheckButton, CssProvider, EventControllerKey, Image as GtkImage,
    Label, Orientation, PolicyType, ScrolledWindow, Separator, Window,
};
use solar_common::{
    t, ui_lang, AiPrivacyConsentScope, BlazeAiProvider, OmnibarConfig, SolarConfig,
    CURRENT_AI_PRIVACY_CONSENT_VERSION,
};
use std::fs;
use std::path::Path;
use std::rc::Rc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiConsentVerdict {
    Allowed,
    MissingConsent,
    OutdatedConsent { accepted: u32, required: u32 },
    CloudConsentRequired { provider_label: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiRouteBadgeInfo {
    pub is_cloud: bool,
    pub consent_missing: bool,
    pub short_label: String,
    pub detail_tooltip: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LocalAiPurgeReport {
    pub removed_entries: usize,
    pub removed_secrets: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrivacyNoticeSection {
    pub title: &'static str,
    pub body: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsentGateMode {
    FullCard,
    CompactInline,
    UpgradeToCloud,
    ReadOnlyViewer,
}

pub const AI_PRIVACY_SHARED_CSS: &str = r#"
.ai-consent-shell {
    background: rgba(15, 19, 28, 0.96);
    color: #f1f5f9;
}
.ai-consent-card {
    background: rgba(18, 22, 32, 0.96);
    border: 1px solid rgba(148, 163, 184, 0.24);
    border-radius: 18px;
    padding: 20px 22px;
    box-shadow: 0 18px 44px rgba(0, 0, 0, 0.45);
}
.ai-consent-card-compact {
    background: rgba(18, 22, 32, 0.94);
    border: 1px solid rgba(148, 163, 184, 0.22);
    border-radius: 14px;
    padding: 14px 16px;
}
.ai-consent-title {
    font-size: 16px;
    font-weight: 700;
    color: #f8fafc;
}
.ai-consent-title-compact {
    font-size: 14px;
    font-weight: 700;
    color: #f8fafc;
}
.ai-consent-version-pill {
    background: rgba(56, 189, 248, 0.16);
    color: #7dd3fc;
    border: 1px solid rgba(56, 189, 248, 0.34);
    border-radius: 999px;
    padding: 2px 9px;
    font-size: 11px;
    font-weight: 700;
}
.ai-consent-sub {
    font-size: 12.5px;
    color: #cbd5e1;
}
.ai-consent-section {
    background: rgba(30, 41, 59, 0.56);
    border: 1px solid rgba(148, 163, 184, 0.16);
    border-radius: 11px;
    padding: 10px 12px;
}
.ai-consent-sec-title {
    font-size: 12.5px;
    font-weight: 700;
    color: #e2e8f0;
}
.ai-consent-sec-body {
    font-size: 12px;
    color: #cbd5e1;
}
.ai-consent-check {
    font-size: 12.5px;
    font-weight: 600;
    color: #f8fafc;
}
.ai-consent-primary-btn {
    background: #38bdf8;
    color: #082f49;
    border: none;
    border-radius: 10px;
    padding: 8px 14px;
    font-size: 12.5px;
    font-weight: 700;
}
.ai-consent-primary-btn:hover {
    opacity: 0.93;
}
.ai-consent-primary-btn:disabled {
    background: rgba(56, 189, 248, 0.24);
    color: rgba(224, 242, 254, 0.78);
    border: 1px solid rgba(56, 189, 248, 0.30);
    opacity: 1.0;
}
.ai-consent-local-btn {
    background: rgba(16, 185, 129, 0.18);
    color: #6ee7b7;
    border: 1px solid rgba(16, 185, 129, 0.42);
    border-radius: 10px;
    padding: 8px 14px;
    font-size: 12.5px;
    font-weight: 700;
}
.ai-consent-local-btn:hover {
    background: rgba(16, 185, 129, 0.28);
}
.ai-consent-local-btn:disabled {
    background: rgba(16, 185, 129, 0.12);
    color: rgba(167, 243, 208, 0.72);
    border: 1px solid rgba(16, 185, 129, 0.26);
    opacity: 1.0;
}
.ai-consent-cancel-btn {
    background: rgba(148, 163, 184, 0.14);
    color: #e2e8f0;
    border: 1px solid rgba(148, 163, 184, 0.24);
    border-radius: 10px;
    padding: 8px 13px;
    font-size: 12px;
    font-weight: 600;
}
.ai-consent-cancel-btn:hover {
    background: rgba(148, 163, 184, 0.24);
}
.ai-route-badge {
    border-radius: 999px;
    padding: 3px 10px;
    min-height: 24px;
    font-size: 11px;
    font-weight: 700;
    transition: all 140ms ease;
}
.ai-route-badge-cloud {
    background: rgba(245, 158, 11, 0.18);
    color: #fcd34d;
    border: 1px solid rgba(245, 158, 11, 0.44);
}
.ai-route-badge-cloud:hover {
    background: rgba(245, 158, 11, 0.28);
}
.ai-route-badge-local {
    background: rgba(16, 185, 129, 0.18);
    color: #6ee7b7;
    border: 1px solid rgba(16, 185, 129, 0.44);
}
.ai-route-badge-local:hover {
    background: rgba(16, 185, 129, 0.28);
}
.ai-route-badge-locked {
    background: rgba(244, 63, 94, 0.18);
    color: #fda4af;
    border: 1px solid rgba(244, 63, 94, 0.44);
}
.ai-route-badge-locked:hover {
    background: rgba(244, 63, 94, 0.28);
}
"#;

pub fn short_provider_tag(cfg: &OmnibarConfig) -> &'static str {
    match cfg.ai_provider {
        BlazeAiProvider::Gemini => "Gemini",
        BlazeAiProvider::OpenAi => "OpenAI",
        BlazeAiProvider::Anthropic => "Claude",
        BlazeAiProvider::OpenAiCompatible => {
            if cfg.is_current_provider_cloud() {
                t("Özel API", "Custom API")
            } else {
                t("Yerel API", "Local API")
            }
        }
        BlazeAiProvider::Ollama => {
            if cfg.is_current_provider_cloud() {
                t("Uzak Ollama", "Remote Ollama")
            } else {
                "Ollama"
            }
        }
    }
}

pub fn check_ai_request_consent(cfg: &OmnibarConfig) -> AiConsentVerdict {
    if cfg.ai_privacy_consent_scope == AiPrivacyConsentScope::None {
        return AiConsentVerdict::MissingConsent;
    }
    if cfg.ai_privacy_consent_version < CURRENT_AI_PRIVACY_CONSENT_VERSION {
        return AiConsentVerdict::OutdatedConsent {
            accepted: cfg.ai_privacy_consent_version,
            required: CURRENT_AI_PRIVACY_CONSENT_VERSION,
        };
    }
    if cfg.cyber_security.enabled
        && ensure_cyber_local_llm_only(cfg.ai_provider, &cfg.effective_ai_base_url()).is_err()
    {
        return AiConsentVerdict::CloudConsentRequired {
            provider_label: provider_display_name(cfg.ai_provider).to_string(),
        };
    }
    if cfg.is_current_provider_cloud() && !cfg.allows_cloud_ai() {
        return AiConsentVerdict::CloudConsentRequired {
            provider_label: provider_display_name(cfg.ai_provider).to_string(),
        };
    }
    AiConsentVerdict::Allowed
}

pub fn ensure_ai_request_allowed(cfg: &OmnibarConfig) -> Result<(), String> {
    match check_ai_request_consent(cfg) {
        AiConsentVerdict::Allowed => {
            if cfg.cyber_security.enabled {
                ensure_cyber_local_llm_only(cfg.ai_provider, &cfg.effective_ai_base_url())?;
            }
            Ok(())
        }
        AiConsentVerdict::MissingConsent => Err(t(
            "Blaze AI gizlilik ve KVKK aydınlatma onayı henüz verilmedi. Devam etmek için Blaze AI Motion veya Circle to Search onay ekranını tamamlayın.",
            "Blaze AI privacy and KVKK consent has not been accepted yet. Complete the consent screen in Blaze AI Motion or Circle to Search to continue.",
        )
        .to_string()),
        AiConsentVerdict::OutdatedConsent { accepted, required } => Err(if ui_lang().is_tr() {
            format!(
                "Blaze AI gizlilik aydınlatması güncellendi (kayıtlı: v{}, gerekli: v{}). Devam etmek için yeni metni onaylayın.",
                accepted, required
            )
        } else {
            format!(
                "Blaze AI privacy notice was updated (accepted: v{}, required: v{}). Please review and re-accept to continue.",
                accepted, required
            )
        }),
        AiConsentVerdict::CloudConsentRequired { provider_label } => {
            if cfg.cyber_security.enabled {
                return ensure_cyber_local_llm_only(cfg.ai_provider, &cfg.effective_ai_base_url());
            }
            Err(if ui_lang().is_tr() {
                format!(
                    "Yalnızca Yerel gizlilik modu etkin: '{}' bulut sağlayıcısına veri gönderimi engellendi. Ayarlar > Gizlilik & KVKK bölümünden Bulut onayına geçebilir veya yerel Ollama kullanabilirsiniz.",
                    provider_label
                )
            } else {
                format!(
                    "Local-Only privacy mode is active: outbound requests to '{}' are blocked. Upgrade to Cloud + Local consent in Settings > Privacy & KVKK, or switch to local Ollama.",
                    provider_label
                )
            })
        }
    }
}

pub fn ensure_cloud_feature_allowed(
    cfg: &OmnibarConfig,
    feature_tr: &str,
    feature_en: &str,
) -> Result<(), String> {
    if !cfg.has_valid_ai_consent() {
        return ensure_ai_request_allowed(cfg);
    }
    if cfg.cyber_security.enabled {
        return Err(if ui_lang().is_tr() {
            format!(
                "Blaze Cyber Güvenlik Modu etkin: {} dış ağa veri gönderdiği için engellendi.",
                feature_tr
            )
        } else {
            format!(
                "Blaze Cyber Security Mode is active: {} is blocked because it transmits data off-device.",
                feature_en
            )
        });
    }
    if !cfg.allows_cloud_ai() {
        return Err(if ui_lang().is_tr() {
            format!(
                "Yalnızca Yerel gizlilik modu etkin: {} dış ağa veri gönderdiği için engellendi.",
                feature_tr
            )
        } else {
            format!(
                "Local-Only privacy mode is active: {} is blocked because it transmits data off-device.",
                feature_en
            )
        });
    }
    Ok(())
}

/// Returns `true` strictly when `url` is an `http://` or `https://` URL whose host is
/// exactly `"127.0.0.1"`, `"localhost"` (case-insensitive), or `"[::1]"`, rejecting
/// userinfo (`@`), backslash host confusion, invalid ports, and lookalike domains.
pub fn is_strict_loopback_url(url: &str) -> bool {
    if !solar_common::is_loopback_http_url(url) {
        return false;
    }
    let trimmed = url.trim();
    let rest = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .unwrap_or("");
    let authority_end = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.starts_with('[') {
        let Some(end_bracket) = authority.find(']') else {
            return false;
        };
        return &authority[..=end_bracket] == "[::1]";
    }
    let host = authority
        .split_once(':')
        .map(|(h, _)| h)
        .unwrap_or(authority);
    let lower = host.to_ascii_lowercase();
    lower == "127.0.0.1" || lower == "localhost"
}

/// Enforces Cyber Security Mode's strict local-only LLM policy: cloud providers are
/// always rejected, and `Ollama` / `OpenAiCompatible` endpoints must resolve to a
/// strict loopback address (`127.0.0.1`, `localhost`, or `[::1]`).
pub fn ensure_cyber_local_llm_only(
    provider: BlazeAiProvider,
    base_url: &str,
) -> Result<(), String> {
    match provider {
        BlazeAiProvider::Gemini | BlazeAiProvider::OpenAi | BlazeAiProvider::Anthropic => {
            Err(if ui_lang().is_tr() {
                format!(
                    "Blaze Cyber Güvenlik Modu etkin: '{}' bulut LLM sağlayıcısı kesinlikle engellendi. Yalnızca yerel loopback LLM uç noktaları (127.0.0.1, localhost, [::1]) kullanılabilir.",
                    provider_display_name(provider)
                )
            } else {
                format!(
                    "Blaze Cyber Security Mode is active: cloud LLM provider '{}' is strictly blocked. Only local loopback LLM endpoints (127.0.0.1, localhost, [::1]) are allowed.",
                    provider_display_name(provider)
                )
            })
        }
        BlazeAiProvider::Ollama | BlazeAiProvider::OpenAiCompatible => {
            let trimmed = base_url.trim();
            let effective = if trimmed.is_empty() {
                provider.default_base_url()
            } else {
                trimmed
            };
            if is_strict_loopback_url(effective) {
                Ok(())
            } else {
                Err(if ui_lang().is_tr() {
                    format!(
                        "Blaze Cyber Güvenlik Modu etkin: '{}' için yerel olmayan veya geçersiz uç nokta ('{}') engellendi. Yalnızca 127.0.0.1, localhost veya [::1] izin verilir.",
                        provider_display_name(provider),
                        effective
                    )
                } else {
                    format!(
                        "Blaze Cyber Security Mode is active: non-loopback or invalid endpoint '{}' for '{}' is blocked. Only 127.0.0.1, localhost, or [::1] is permitted.",
                        effective,
                        provider_display_name(provider)
                    )
                })
            }
        }
    }
}

/// Gates CaMeL-quarantined read-only web intelligence (CVE/advisory lookup) in Cyber Mode
/// independently of `LocalOnly` vs `CloudAndLocal` LLM consent.
pub fn ensure_cyber_web_intel_allowed(cfg: &OmnibarConfig) -> Result<(), String> {
    if !cfg.has_valid_ai_consent() {
        return ensure_ai_request_allowed(cfg);
    }
    if !cfg.cyber_security.enabled {
        return Err(t(
            "Blaze Cyber Güvenlik Modu etkin değil.",
            "Blaze Cyber Security Mode is not enabled.",
        )
        .to_string());
    }
    if !cfg.cyber_security.web_intel_enabled {
        return Err(t(
            "Cyber Mod web istihbarat (CaMeL salt-okunur CVE/belge arama) izni devre dışı.",
            "Cyber Mode web intel (CaMeL read-only CVE/advisory lookup) consent is disabled.",
        )
        .to_string());
    }
    Ok(())
}

/// Returns `true` when probing `provider` at `base_url` would contact an off-device server.
pub fn is_cloud_provider_target(provider: BlazeAiProvider, base_url: &str) -> bool {
    match provider {
        BlazeAiProvider::Gemini | BlazeAiProvider::OpenAi | BlazeAiProvider::Anthropic => true,
        BlazeAiProvider::Ollama | BlazeAiProvider::OpenAiCompatible => {
            let effective = if base_url.trim().is_empty() {
                provider.default_base_url()
            } else {
                base_url.trim()
            };
            !solar_common::is_loopback_http_url(effective)
        }
    }
}

/// Guards model-discovery probes (`probe_provider_models`) so neither unconsented sessions
/// nor `LocalOnly` sessions can leak API keys or send outbound HTTPS requests.
pub fn ensure_provider_probe_allowed(
    cfg: &OmnibarConfig,
    provider: BlazeAiProvider,
    base_url: &str,
) -> Result<(), String> {
    if !cfg.has_valid_ai_consent() {
        return ensure_ai_request_allowed(cfg);
    }
    if cfg.cyber_security.enabled {
        return ensure_cyber_local_llm_only(provider, base_url);
    }
    if is_cloud_provider_target(provider, base_url) && !cfg.allows_cloud_ai() {
        return Err(if ui_lang().is_tr() {
            format!(
                "Yalnızca Yerel gizlilik modu etkin: '{}' bulut model sorgusu engellendi.",
                provider_display_name(provider)
            )
        } else {
            format!(
                "Local-Only privacy mode is active: cloud model probe for '{}' is blocked.",
                provider_display_name(provider)
            )
        });
    }
    Ok(())
}

/// Returns the Gemini API key for audio transcription ONLY when the user has explicitly
/// consented to `CloudAndLocal` data transfers (and Cyber Security Mode is not active);
/// otherwise returns an empty string so local `whisper-cli` is strictly enforced without
/// silent cloud fallback.
pub fn effective_gemini_stt_key(cfg: &OmnibarConfig, secrets: &BlazeAiSecrets) -> String {
    if cfg.cyber_security.enabled || !cfg.allows_cloud_ai() {
        return String::new();
    }
    secrets.gemini_key.trim().to_string()
}

pub fn compute_route_badge_info(cfg: &OmnibarConfig) -> AiRouteBadgeInfo {
    let is_cloud = cfg.is_current_provider_cloud();
    let tag = short_provider_tag(cfg);
    match check_ai_request_consent(cfg) {
        AiConsentVerdict::MissingConsent | AiConsentVerdict::OutdatedConsent { .. } => {
            return AiRouteBadgeInfo {
                is_cloud,
                consent_missing: true,
                short_label: t("KVKK Onayı Gerekli", "Privacy Consent Needed").to_string(),
                detail_tooltip: t(
                    "AI özellikleri şu an kilitli. Gizlilik, KVKK ve kullanım aydınlatmasını onaylamak için tıklayın.",
                    "AI features are locked until you accept the Privacy, KVKK & usage notice. Click to review.",
                )
                .to_string(),
            };
        }
        AiConsentVerdict::CloudConsentRequired { provider_label } => {
            if cfg.cyber_security.enabled {
                return AiRouteBadgeInfo {
                    is_cloud: true,
                    consent_missing: true,
                    short_label: t("Bulut Engelli · Cyber Mod", "Cloud Blocked · Cyber Mode")
                        .to_string(),
                    detail_tooltip: if ui_lang().is_tr() {
                        format!(
                            "Blaze Cyber Güvenlik Modu etkin olduğu için '{}' sağlayıcısına giden istekler engelleniyor. Yalnızca yerel loopback LLM uç noktaları (127.0.0.1, localhost, [::1]) kullanılabilir.",
                            provider_label
                        )
                    } else {
                        format!(
                            "Blaze Cyber Security Mode is active, so requests to '{}' are blocked. Only local loopback LLM endpoints (127.0.0.1, localhost, [::1]) are permitted.",
                            provider_label
                        )
                    },
                };
            }
            return AiRouteBadgeInfo {
                is_cloud: true,
                consent_missing: true,
                short_label: t("Bulut Engelli · Yerel Mod", "Cloud Blocked · Local Mode")
                    .to_string(),
                detail_tooltip: if ui_lang().is_tr() {
                    format!(
                        "Yalnızca Yerel gizlilik modu etkin olduğu için '{}' sağlayıcısına giden istekler engelleniyor. Yerel Ollama seçebilir veya Bulut onayına geçmek için tıklayabilirsiniz.",
                        provider_label
                    )
                } else {
                    format!(
                        "Local-Only privacy mode is active, so requests to '{}' are blocked. Switch to local Ollama or click to enable Cloud + Local consent.",
                        provider_label
                    )
                },
            };
        }
        AiConsentVerdict::Allowed => {}
    }

    if is_cloud {
        let short_label = if ui_lang().is_tr() {
            format!("Bulut · {}", tag)
        } else {
            format!("Cloud · {}", tag)
        };
        let detail_tooltip = if ui_lang().is_tr() {
            format!(
                "Aktif veri yolu: Bulut ({}). Metin, ekran görüntüsü, ses ve hafıza bağlamı bu üçüncü taraf sağlayıcıya (yurt dışı sunuculara) iletilir. Gizlilik & KVKK ayarları için tıklayın.",
                provider_display_name(cfg.ai_provider)
            )
        } else {
            format!(
                "Active route: Cloud ({}). Prompts, screenshots, audio, and memory context are transmitted to this third-party provider. Click to open Privacy & KVKK settings.",
                provider_display_name(cfg.ai_provider)
            )
        };
        AiRouteBadgeInfo {
            is_cloud: true,
            consent_missing: false,
            short_label,
            detail_tooltip,
        }
    } else {
        let short_label = if ui_lang().is_tr() {
            format!("Yerel · {}", tag)
        } else {
            format!("Local · {}", tag)
        };
        let detail_tooltip = if ui_lang().is_tr() {
            format!(
                "Aktif veri yolu: Yerel ({} · 127.0.0.1). Model çıkarımı cihazınızda çalışır. Gizlilik & KVKK ayarları için tıklayın.",
                tag
            )
        } else {
            format!(
                "Active route: Local ({} · 127.0.0.1). Inference runs on-device. Click to open Privacy & KVKK settings.",
                tag
            )
        };
        AiRouteBadgeInfo {
            is_cloud: false,
            consent_missing: false,
            short_label,
            detail_tooltip,
        }
    }
}

pub fn record_ai_privacy_consent(scope: AiPrivacyConsentScope) -> Result<SolarConfig, String> {
    let ts = chrono::Utc::now().to_rfc3339();
    SolarConfig::update(|c| {
        c.omnibar.grant_ai_privacy_consent(scope, &ts);
    })
    .map_err(|e| format!("{}", e))?;
    Ok(SolarConfig::load())
}

pub fn revoke_ai_privacy_consent() -> Result<SolarConfig, String> {
    SolarConfig::update(|c| {
        c.omnibar.revoke_ai_privacy_consent();
    })
    .map_err(|e| format!("{}", e))?;
    Ok(SolarConfig::load())
}

fn is_symlink_path(p: &Path) -> bool {
    fs::symlink_metadata(p)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
}

fn remove_dir_contents_safely(dir: &Path) -> usize {
    if !dir.exists() || is_symlink_path(dir) {
        return 0;
    }
    let mut removed = 0usize;
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if is_symlink_path(&p) {
                if fs::remove_file(&p).is_ok() {
                    removed += 1;
                }
                continue;
            }
            if p.is_dir() {
                if fs::remove_dir_all(&p).is_ok() {
                    removed += 1;
                }
            } else if fs::remove_file(&p).is_ok() {
                removed += 1;
            }
        }
    }
    removed
}

fn remove_path_safely(path: &Path) -> usize {
    if !path.exists() && !is_symlink_path(path) {
        return 0;
    }
    if is_symlink_path(path) {
        return usize::from(fs::remove_file(path).is_ok());
    }
    if path.is_dir() {
        usize::from(fs::remove_dir_all(path).is_ok())
    } else {
        usize::from(fs::remove_file(path).is_ok())
    }
}

/// Removes all personal local AI records under `data_dir` (chats/sessions, `memory.json`,
/// all of `brain/*` including `memory.md`, `tasks/`, `knowledge/`, `characters/`, `raw/`,
/// `wiki/`, `state/`, `plans/`, `commands/`, `generated_images/`, and isolated `chrome-profile/`),
/// while PRESERVING downloaded offline model caches (`ollama-models/`, `runtime/`, `modelfiles/`,
/// `voice/`). Refuses to follow symlinked `data_dir` or `data_dir/brain` directories so files
/// outside `data_dir` can never be deleted. Removes `secrets_path` (`blazeai_secrets.json`) ONLY
/// when explicitly provided (`Some(...)`).
pub fn purge_all_local_ai_data_in_dir(
    data_dir: &Path,
    store: Option<&mut LocalMemoryStore>,
    secrets_path: Option<&Path>,
) -> Result<LocalAiPurgeReport, String> {
    if is_symlink_path(data_dir) {
        return Err(t(
            "Güvenlik nedeniyle sembolik bağlantı olan veri dizini silinmedi",
            "Refusing to purge a symlinked AI data directory for safety",
        )
        .to_string());
    }
    let brain_dir = data_dir.join("brain");
    if is_symlink_path(&brain_dir) {
        return Err(t(
            "Güvenlik nedeniyle sembolik bağlantı olan beyin dizini izlenmedi",
            "Refusing to traverse a symlinked brain directory for safety",
        )
        .to_string());
    }

    let mut report = LocalAiPurgeReport::default();

    if let Some(st) = store {
        st.clear_all_memory().map_err(|e| e.to_string())?;
        report.removed_entries += 1;
    } else {
        let mut owned = LocalMemoryStore::open_in_dir(data_dir.to_path_buf(), true);
        owned.clear_all_memory().map_err(|e| e.to_string())?;
        report.removed_entries += 1;
    }

    // Wipe sessions folder leftovers (if any unindexed json remains)
    report.removed_entries += remove_dir_contents_safely(&data_dir.join("sessions"));

    // Wipe ALL personal files/folders under brain/* (tasks, knowledge, characters, raw, wiki, state, plans, commands, etc.)
    // then re-initialize clean empty BrainStore structure (`memory.md`, `tasks/`, `knowledge/`).
    report.removed_entries += remove_dir_contents_safely(&brain_dir);
    let _ = BrainStore::open_in_dir(brain_dir);

    // Wipe generated images & isolated Chrome CDP profile
    report.removed_entries += remove_dir_contents_safely(&data_dir.join("generated_images"));
    report.removed_entries += remove_path_safely(&data_dir.join("chrome-profile"));
    report.removed_entries += remove_path_safely(&data_dir.join("usage.json"));

    if let Some(sp) = secrets_path {
        if sp.exists() || is_symlink_path(sp) {
            if fs::remove_file(sp).is_ok() {
                report.removed_secrets = true;
                report.removed_entries += 1;
            }
        }
        // Also purge sibling MCP fallback vault if present (never following symlinks)
        if let Some(parent) = sp.parent() {
            let mcp_vault_file = parent.join("blazeai_mcp_secrets.json");
            if let Ok(meta) = fs::symlink_metadata(&mcp_vault_file) {
                if !meta.file_type().is_symlink() && fs::remove_file(&mcp_vault_file).is_ok() {
                    report.removed_secrets = true;
                    report.removed_entries += 1;
                }
            }
        }
    }

    Ok(report)
}

pub fn purge_all_local_ai_data(
    store: Option<&mut LocalMemoryStore>,
    include_secrets: bool,
) -> Result<LocalAiPurgeReport, String> {
    let data_dir = LocalMemoryStore::default_data_dir();
    let secrets_path = include_secrets.then(BlazeAiSecrets::secrets_path);
    let report = purge_all_local_ai_data_in_dir(&data_dir, store, secrets_path.as_deref())?;
    if include_secrets {
        crate::mcp_vault::McpVault::purge_everything_default();
    }
    Ok(report)
}

pub fn format_consent_status_line(cfg: &OmnibarConfig) -> String {
    if !cfg.has_valid_ai_consent() {
        if cfg.ai_privacy_consent_scope != AiPrivacyConsentScope::None
            && cfg.ai_privacy_consent_version < CURRENT_AI_PRIVACY_CONSENT_VERSION
        {
            return if ui_lang().is_tr() {
                format!(
                    "Onay güncel değil (kayıtlı v{}, gerekli v{}) — yeniden onay gerekli",
                    cfg.ai_privacy_consent_version, CURRENT_AI_PRIVACY_CONSENT_VERSION
                )
            } else {
                format!(
                    "Consent outdated (saved v{}, required v{}) — re-acceptance required",
                    cfg.ai_privacy_consent_version, CURRENT_AI_PRIVACY_CONSENT_VERSION
                )
            };
        }
        return t(
            "Durum: Onay verilmedi (AI istekleri kapalı)",
            "Status: Not consented (AI requests locked)",
        )
        .to_string();
    }
    let ts_short = cfg
        .ai_privacy_consent_accepted_at
        .split('T')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("-");
    if ui_lang().is_tr() {
        format!(
            "Onaylı (v{}) · Kapsam: {} · Tarih: {}",
            cfg.ai_privacy_consent_version,
            cfg.ai_privacy_consent_scope.label(),
            ts_short
        )
    } else {
        format!(
            "Accepted (v{}) · Scope: {} · Date: {}",
            cfg.ai_privacy_consent_version,
            cfg.ai_privacy_consent_scope.label(),
            ts_short
        )
    }
}

fn dir_size_bytes(path: &Path) -> u64 {
    if !path.exists() || is_symlink_path(path) {
        return 0;
    }
    if path.is_file() {
        return fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    }
    let mut total = 0u64;
    if let Ok(entries) = fs::read_dir(path) {
        for e in entries.flatten() {
            let p = e.path();
            if is_symlink_path(&p) {
                continue;
            }
            if p.is_dir() {
                total = total.saturating_add(dir_size_bytes(&p));
            } else if let Ok(m) = e.metadata() {
                total = total.saturating_add(m.len());
            }
        }
    }
    total
}

pub fn personal_local_ai_data_bytes(data_dir: &Path) -> u64 {
    let mut total = 0u64;
    for sub in [
        "sessions",
        "memory.json",
        "brain",
        "generated_images",
        "chrome-profile",
        "usage.json",
    ] {
        total = total.saturating_add(dir_size_bytes(&data_dir.join(sub)));
    }
    total
}

pub fn format_ai_privacy_status_json_for(cfg: &OmnibarConfig, data_dir: &Path) -> String {
    let badge = compute_route_badge_info(cfg);
    let verdict = match check_ai_request_consent(cfg) {
        AiConsentVerdict::Allowed => "allowed",
        AiConsentVerdict::MissingConsent => "missing_consent",
        AiConsentVerdict::OutdatedConsent { .. } => "outdated_consent",
        AiConsentVerdict::CloudConsentRequired { .. } => "cloud_consent_required",
    };
    let val = serde_json::json!({
        "consent_version": cfg.ai_privacy_consent_version,
        "required_version": CURRENT_AI_PRIVACY_CONSENT_VERSION,
        "consent_scope": cfg.ai_privacy_consent_scope.as_str(),
        "accepted_at": cfg.ai_privacy_consent_accepted_at,
        "has_valid_consent": cfg.has_valid_ai_consent(),
        "allows_local": cfg.allows_local_ai(),
        "allows_cloud": cfg.allows_cloud_ai(),
        "provider": cfg.ai_provider.as_str(),
        "is_cloud_route": cfg.is_current_provider_cloud(),
        "request_verdict": verdict,
        "route_badge": badge.short_label,
        "personal_data_bytes": personal_local_ai_data_bytes(data_dir),
    });
    serde_json::to_string_pretty(&val).unwrap_or_else(|_| "{}".to_string())
}

pub fn format_ai_privacy_status_json() -> String {
    let cfg = SolarConfig::load().omnibar;
    format_ai_privacy_status_json_for(&cfg, &LocalMemoryStore::default_data_dir())
}

pub fn ai_privacy_notice_sections() -> Vec<PrivacyNoticeSection> {
    vec![
        PrivacyNoticeSection {
            title: t(
                "1. BlazeOS Sıfır Telemetri ve Yerel Saklama",
                "1. BlazeOS Zero Telemetry & Local Storage",
            ),
            body: t(
                "BlazeOS geliştiricileri sohbet geçmişinizi, kırpılmış ekran görüntülerinizi, mikrofon kayıtlarınızı, yerel hafızanızı veya API anahtarlarınızı hiçbir merkezi sunucuda toplamaz. Sohbetler ve yerel beyin dosyaları yalnızca kendi cihazınızda (~/.local/share/solarui/blazeai/), API anahtarları ise 0600 izinli yerel kasada (blazeai_secrets.json) saklanır.",
                "BlazeOS developers do not collect your chats, cropped screenshots, microphone recordings, local memory, or API keys on any central server. Conversations and local brain files remain strictly on your device (~/.local/share/solarui/blazeai/), and API keys stay in a 0600 local vault (blazeai_secrets.json).",
            ),
        },
        PrivacyNoticeSection {
            title: t(
                "2. Bulut Sağlayıcılar ve Yurt Dışı Veri Aktarımı (KVKK md. 9 & 10 / GDPR)",
                "2. Cloud Providers & Cross-Border Transfer (KVKK Art. 9 & 10 / GDPR)",
            ),
            body: t(
                "Google Gemini, OpenAI, Anthropic, özel uzak API veya bulut ses/görsel/web araştırması kullanıldığında; yazdığınız metinler, Circle to Search ekran kırpmaları, çevrimdışı whisper-cpp yoksa ses kayıtları, yerel hafıza bağlamı ve ajan çıktıları doğrudan cihazınızdan seçtiğiniz üçüncü taraf sağlayıcıya (çoğunlukla yurt dışı sunuculara) iletilir ve o sağlayıcının gizlilik politikasına tabidir.",
                "When using Google Gemini, OpenAI, Anthropic, a custom remote API, or cloud voice/image/web research, your prompts, Circle to Search crops, audio recordings (if offline whisper-cpp is absent), recalled memory context, and agent outputs are transmitted directly to your chosen third-party provider (typically hosted abroad) under that provider's privacy policy.",
            ),
        },
        PrivacyNoticeSection {
            title: t(
                "3. Tamamen Yerel Mod Seçeneği (Ollama + Çevrimdışı Ses)",
                "3. Strict Local-Only Mode (Ollama + Offline Speech)",
            ),
            body: t(
                "Hiçbir verinin cihazdan çıkmamasını isterseniz 'Yalnızca Yerel Modu Onayla (Ollama)' seçeneğini kullanabilirsiniz. Bu kapsamda bulut LLM çağrıları, Gemini ses dökümü yedeği, bulut görsel üretimi ve otomatik web araması arka uçta teknik olarak engellenir.",
                "If you want zero AI data to leave your machine, choose 'Accept Local-Only Mode (Ollama)'. In this scope, cloud LLM calls, Gemini audio fallback, cloud image synthesis, and automatic web search are hard-blocked in the backend.",
            ),
        },
        PrivacyNoticeSection {
            title: t(
                "4. Özel Nitelikli Kişisel Veriler ve Yapay Zeka Sorumluluğu",
                "4. Sensitive Personal Data & AI Verification Responsibility",
            ),
            body: t(
                "T.C. kimlik numarası, parola, banka/kart bilgisi, sağlık kayıtları veya gizli belgeleri bulut yapay zeka modellerine göndermemeniz önerilir. Yapay zeka yanıtları, görsel açıklamaları ve ajan komut/dosya önerileri hata (halüsinasyon) içerebilir; uygulamadan önce kontrol etme sorumluluğu kullanıcıya aittir.",
                "Avoid sending national ID numbers, passwords, banking/card details, health records, or confidential documents to cloud AI models. AI answers, visual explanations, and agent command/file proposals may contain errors (hallucinations); always review before applying.",
            ),
        },
        PrivacyNoticeSection {
            title: t(
                "5. Onayı Geri Çekme ve Silme Haklarınız (KVKK md. 11)",
                "5. Your Rights to Revoke Consent & Erase Data (KVKK Art. 11)",
            ),
            body: t(
                "Verdiğiniz onayı dilediğiniz an Blaze AI Motion Ayarları > Gizlilik & KVKK veya SolarUI Ayarları üzerinden geri çekebilir, yalnızca yerel moda düşürebilir ve tek tıkla tüm sohbet, hafıza, beyin notları, üretilen görseller ve izole tarayıcı profilini silebilirsiniz (indirilen Ollama/Whisper modelleri korunur; API anahtarları ayrı düğmeyle silinebilir).",
                "You can revoke consent at any time from Blaze AI Motion Settings > Privacy & KVKK or SolarUI Settings, downgrade to Local-Only mode, and wipe all chats, memory, brain notes, generated images, and the isolated browser profile in one click (downloaded Ollama/Whisper models are preserved; API keys can be deleted separately).",
            ),
        },
    ]
}

fn privacy_icon(names: &[&str], size: i32) -> GtkImage {
    let icon = if let Some(display) = gdk::Display::default() {
        let theme = gtk4::IconTheme::for_display(&display);
        names
            .iter()
            .copied()
            .find(|n| theme.has_icon(n))
            .map(GtkImage::from_icon_name)
            .unwrap_or_else(|| GtkImage::from_icon_name("dialog-information-symbolic"))
    } else {
        GtkImage::from_icon_name(names.first().copied().unwrap_or("dialog-information-symbolic"))
    };
    icon.set_pixel_size(size);
    icon
}

/// Ensures shared privacy CSS is attached once to the default display (idempotent for standalone modals).
pub fn attach_shared_privacy_css() {
    thread_local! {
        static ATTACHED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    ATTACHED.with(|flag| {
        if flag.get() {
            return;
        }
        if let Some(display) = gdk::Display::default() {
            let provider = CssProvider::new();
            provider.load_from_string(AI_PRIVACY_SHARED_CSS);
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_USER + 12,
            );
            flag.set(true);
        }
    });
}

/// Builds a clickable Cloud/Local/Locked data-route indicator badge.
pub fn build_route_badge_button(cfg: &OmnibarConfig) -> (Button, Label) {
    attach_shared_privacy_css();
    let btn = Button::new();
    btn.add_css_class("ai-route-badge");
    btn.set_hexpand(false);
    let row = GtkBox::new(Orientation::Horizontal, 5);
    row.set_valign(Align::Center);
    let icon = privacy_icon(&["security-high-symbolic", "network-server-symbolic"], 13);
    let lbl = Label::new(None);
    lbl.set_ellipsize(gtk4::pango::EllipsizeMode::None);
    lbl.set_single_line_mode(true);
    row.append(&icon);
    row.append(&lbl);
    btn.set_child(Some(&row));
    update_route_badge(&btn, &lbl, cfg);
    (btn, lbl)
}

/// Synchronizes badge text, tooltip, and color class (`cloud` / `local` / `locked`) from `cfg`.
pub fn update_route_badge(btn: &Button, lbl: &Label, cfg: &OmnibarConfig) {
    let info = compute_route_badge_info(cfg);
    lbl.set_text(&info.short_label);
    btn.set_tooltip_text(Some(&info.detail_tooltip));
    for cls in [
        "ai-route-badge-cloud",
        "ai-route-badge-local",
        "ai-route-badge-locked",
    ] {
        btn.remove_css_class(cls);
    }
    if info.consent_missing {
        btn.add_css_class("ai-route-badge-locked");
    } else if info.is_cloud {
        btn.add_css_class("ai-route-badge-cloud");
    } else {
        btn.add_css_class("ai-route-badge-local");
    }
}

/// Builds the shared TR/EN KVKK / Privacy & Usage consent card used in Blaze AI Motion,
/// Classic Omnibar AI pane, Circle to Search overlay, and standalone privacy modals.
pub fn build_ai_consent_gate_panel(
    mode: ConsentGateMode,
    on_accepted: Rc<dyn Fn(AiPrivacyConsentScope)>,
    on_cancel: Option<Rc<dyn Fn()>>,
) -> GtkBox {
    attach_shared_privacy_css();
    let compact = mode == ConsentGateMode::CompactInline;

    let card = GtkBox::new(Orientation::Vertical, if compact { 8 } else { 12 });
    card.add_css_class(if compact {
        "ai-consent-card-compact"
    } else {
        "ai-consent-card"
    });
    card.set_hexpand(true);
    card.set_vexpand(mode != ConsentGateMode::ReadOnlyViewer);

    // Header row
    let hdr = GtkBox::new(Orientation::Horizontal, 8);
    hdr.set_valign(Align::Center);
    hdr.append(&privacy_icon(
        &["security-high-symbolic", "dialog-information-symbolic"],
        if compact { 18 } else { 22 },
    ));
    let title_str = match mode {
        ConsentGateMode::UpgradeToCloud => t(
            "Bulut AI Veri Aktarımı Onayı (KVKK)",
            "Cloud AI Data Transfer Consent (KVKK)",
        ),
        ConsentGateMode::ReadOnlyViewer => t(
            "Blaze AI Gizlilik, KVKK ve Kullanım Aydınlatması",
            "Blaze AI Privacy, KVKK & Usage Notice",
        ),
        _ => t(
            "Blaze AI Gizlilik ve KVKK Aydınlatması",
            "Blaze AI Privacy & KVKK Notice",
        ),
    };
    let wrap_chars = if compact { 38 } else { 64 };
    let title_lbl = Label::new(Some(title_str));
    title_lbl.add_css_class(if compact {
        "ai-consent-title-compact"
    } else {
        "ai-consent-title"
    });
    title_lbl.set_hexpand(true);
    title_lbl.set_halign(Align::Start);
    title_lbl.set_wrap(true);
    title_lbl.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
    title_lbl.set_max_width_chars(if compact { 30 } else { 52 });
    title_lbl.set_xalign(0.0);
    hdr.append(&title_lbl);

    let ver_pill = Label::new(Some(&format!("v{}", CURRENT_AI_PRIVACY_CONSENT_VERSION)));
    ver_pill.add_css_class("ai-consent-version-pill");
    ver_pill.set_valign(Align::Center);
    hdr.append(&ver_pill);
    card.append(&hdr);

    let sub_str = match mode {
        ConsentGateMode::UpgradeToCloud => t(
            "Şu an Yalnızca Yerel (Ollama) gizlilik modundasınız. Bulut yapay zeka modellerini kullanmak için üçüncü taraf (yurt dışı) veri aktarımını açıkça onaylamanız gerekir.",
            "You are currently in Local-Only (Ollama) privacy mode. To use cloud AI models, explicit consent for third-party off-device data transfer is required.",
        ),
        ConsentGateMode::ReadOnlyViewer => t(
            "Blaze AI Motion ve Circle to Search için geçerli kişisel veri gizliliği, yurt dışı aktarım ve yapay zeka kullanım aydınlatma metni.",
            "Active personal data privacy, cross-border transfer, and AI usage disclosure for Blaze AI Motion and Circle to Search.",
        ),
        _ => t(
            "Blaze AI Motion ve Circle to Search'ü (yerel Ollama dahil) kullanmadan önce veri işleme, sıfır telemetri ve bulut aktarım ilkelerini tek seferlik onaylayın.",
            "Before using Blaze AI Motion or Circle to Search (including local Ollama), review and accept this one-time data privacy and AI usage notice.",
        ),
    };
    let sub_lbl = Label::new(Some(sub_str));
    sub_lbl.add_css_class("ai-consent-sub");
    sub_lbl.set_wrap(true);
    sub_lbl.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
    sub_lbl.set_max_width_chars(wrap_chars);
    sub_lbl.set_xalign(0.0);
    sub_lbl.set_halign(Align::Start);
    card.append(&sub_lbl);

    // Scrollable disclosure sections
    let scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Automatic)
        .propagate_natural_width(false)
        .vexpand(true)
        .min_content_height(if compact { 150 } else { 220 })
        .max_content_height(if compact { 230 } else { 340 })
        .build();
    let sections_box = GtkBox::new(Orientation::Vertical, 8);
    sections_box.set_margin_end(4);
    for sec in ai_privacy_notice_sections() {
        let s_card = GtkBox::new(Orientation::Vertical, 3);
        s_card.add_css_class("ai-consent-section");
        let st = Label::new(Some(sec.title));
        st.add_css_class("ai-consent-sec-title");
        st.set_halign(Align::Start);
        st.set_wrap(true);
        st.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
        st.set_max_width_chars(wrap_chars);
        st.set_xalign(0.0);
        let sb = Label::new(Some(sec.body));
        sb.add_css_class("ai-consent-sec-body");
        sb.set_halign(Align::Start);
        sb.set_wrap(true);
        sb.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
        sb.set_max_width_chars(wrap_chars);
        sb.set_xalign(0.0);
        s_card.append(&st);
        s_card.append(&sb);
        sections_box.append(&s_card);
    }
    scroll.set_child(Some(&sections_box));
    card.append(&scroll);

    card.append(&Separator::new(Orientation::Horizontal));

    if mode == ConsentGateMode::ReadOnlyViewer {
        let status_lbl = Label::new(Some(&format_consent_status_line(&SolarConfig::load().omnibar)));
        status_lbl.add_css_class("ai-consent-sub");
        status_lbl.set_halign(Align::Start);
        status_lbl.set_wrap(true);
        status_lbl.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
        status_lbl.set_max_width_chars(wrap_chars);
        status_lbl.set_xalign(0.0);
        card.append(&status_lbl);

        if let Some(cancel_cb) = on_cancel {
            let foot = GtkBox::new(Orientation::Horizontal, 8);
            foot.set_halign(Align::End);
            let close_btn = Button::with_label(t("Kapat", "Close"));
            close_btn.add_css_class("ai-consent-primary-btn");
            close_btn.connect_clicked(move |_| cancel_cb());
            foot.append(&close_btn);
            card.append(&foot);
        }
        return card;
    }

    // Explicit unchecked consent checkbox with wrapped GTK4 child Label
    let check_text = match mode {
        ConsentGateMode::UpgradeToCloud => t(
            "Aydınlatma metnini okudum; seçtiğim bulut yapay zeka sağlayıcısına (yurt dışı sunucular dahil) veri aktarımını açık rızamla onaylıyorum.",
            "I have read this notice and explicitly consent to transmitting my AI requests to my selected third-party cloud provider.",
        ),
        _ => t(
            "Yukarıdaki KVKK/Gizlilik aydınlatma metnini okudum; yerel kayıt, yapay zeka çıktılarını doğrulama sorumluluğu ve seçtiğim kapsamdaki veri işlemesini kendi tercihimle onaylıyorum.",
            "I have read the Privacy/KVKK notice above and accept local storage, AI output verification responsibility, and data handling for my selected scope.",
        ),
    };
    let chk_accept = CheckButton::new();
    chk_accept.add_css_class("ai-consent-check");
    let chk_lbl = Label::new(Some(check_text));
    chk_lbl.set_wrap(true);
    chk_lbl.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
    chk_lbl.set_max_width_chars(if compact { 36 } else { 62 });
    chk_lbl.set_xalign(0.0);
    chk_lbl.set_halign(Align::Start);
    chk_lbl.set_hexpand(true);
    chk_accept.set_child(Some(&chk_lbl));
    card.append(&chk_accept);

    // Action buttons
    let actions = GtkBox::new(
        if compact {
            Orientation::Vertical
        } else {
            Orientation::Horizontal
        },
        8,
    );
    if !compact {
        actions.set_halign(Align::End);
    }

    let cloud_btn = Button::with_label(t(
        "Bulut + Yerel AI'yi Onayla",
        "Accept Cloud + Local AI",
    ));
    cloud_btn.add_css_class("ai-consent-primary-btn");
    cloud_btn.set_sensitive(false);

    let local_btn = Button::with_label(t(
        "Yalnızca Yerel Modu Onayla (Ollama)",
        "Accept Local-Only Mode (Ollama)",
    ));
    local_btn.add_css_class("ai-consent-local-btn");
    local_btn.set_sensitive(false);

    {
        let cb_cloud = cloud_btn.clone();
        let cb_local = local_btn.clone();
        chk_accept.connect_toggled(move |chk| {
            let ok = chk.is_active();
            cb_cloud.set_sensitive(ok);
            cb_local.set_sensitive(ok);
        });
    }

    {
        let on_ok = on_accepted.clone();
        cloud_btn.connect_clicked(move |_| {
            if record_ai_privacy_consent(AiPrivacyConsentScope::CloudAndLocal).is_ok() {
                on_ok(AiPrivacyConsentScope::CloudAndLocal);
            }
        });
    }
    {
        let on_ok = on_accepted.clone();
        local_btn.connect_clicked(move |_| {
            if record_ai_privacy_consent(AiPrivacyConsentScope::LocalOnly).is_ok() {
                on_ok(AiPrivacyConsentScope::LocalOnly);
            }
        });
    }

    if let Some(cancel_cb) = on_cancel {
        let cancel_btn = Button::with_label(match mode {
            ConsentGateMode::UpgradeToCloud => t("Yerel Modda Kal", "Stay Local-Only"),
            _ => t("Şimdi Değil", "Not Now"),
        });
        cancel_btn.add_css_class("ai-consent-cancel-btn");
        cancel_btn.connect_clicked(move |_| cancel_cb());
        actions.append(&cancel_btn);
    }
    if mode != ConsentGateMode::UpgradeToCloud {
        actions.append(&local_btn);
    }
    actions.append(&cloud_btn);
    card.append(&actions);

    card
}

/// Opens a standalone modal window showing the full KVKK/Privacy notice (either read-only,
/// initial consent, or Cloud upgrade).
pub fn open_ai_privacy_notice_modal(
    parent: Option<&Window>,
    mode: ConsentGateMode,
    on_changed: Option<Rc<dyn Fn()>>,
) {
    attach_shared_privacy_css();
    let mut builder = Window::builder()
        .title(t(
            "Blaze AI · Gizlilik ve KVKK Aydınlatması",
            "Blaze AI · Privacy & KVKK Notice",
        ))
        .modal(true)
        .decorated(false)
        .default_width(680)
        .default_height(560)
        .resizable(true);
    if let Some(p) = parent {
        builder = builder.transient_for(p);
    }
    let modal = builder.build();
    modal.add_css_class("ai-consent-shell");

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

    let mw_ok = modal.downgrade();
    let on_ch_ok = on_changed.clone();
    let on_accepted: Rc<dyn Fn(AiPrivacyConsentScope)> = Rc::new(move |_| {
        if let Some(ref cb) = on_ch_ok {
            cb();
        }
        if let Some(w) = mw_ok.upgrade() {
            w.close();
        }
    });

    let mw_cancel = modal.downgrade();
    let on_cancel: Rc<dyn Fn()> = Rc::new(move || {
        if let Some(w) = mw_cancel.upgrade() {
            w.close();
        }
    });

    let wrap = GtkBox::new(Orientation::Vertical, 0);
    wrap.set_margin_top(12);
    wrap.set_margin_bottom(12);
    wrap.set_margin_start(12);
    wrap.set_margin_end(12);
    wrap.append(&build_ai_consent_gate_panel(
        mode,
        on_accepted,
        Some(on_cancel),
    ));
    modal.set_child(Some(&wrap));
    modal.present();
}

#[cfg(test)]
mod tests {
    use super::*;
    use solar_common::ImageBackendPref;
    use tempfile::TempDir;

    #[test]
    fn consent_verdict_enforces_missing_outdated_local_only_and_cloud_rules() {
        let mut cfg = OmnibarConfig::default();
        assert_eq!(check_ai_request_consent(&cfg), AiConsentVerdict::MissingConsent);
        assert!(ensure_ai_request_allowed(&cfg).is_err());

        // Outdated version with scope set must be flagged as OutdatedConsent
        cfg.ai_privacy_consent_scope = AiPrivacyConsentScope::CloudAndLocal;
        cfg.ai_privacy_consent_version = 0;
        assert_eq!(
            check_ai_request_consent(&cfg),
            AiConsentVerdict::OutdatedConsent {
                accepted: 0,
                required: CURRENT_AI_PRIVACY_CONSENT_VERSION,
            }
        );
        assert!(ensure_ai_request_allowed(&cfg).is_err());

        // LocalOnly allows local Ollama (loopback)
        cfg.grant_ai_privacy_consent(AiPrivacyConsentScope::LocalOnly, "2026-12-05T17:20:00Z");
        assert_eq!(check_ai_request_consent(&cfg), AiConsentVerdict::Allowed);
        assert!(ensure_ai_request_allowed(&cfg).is_ok());
        assert!(ensure_cloud_feature_allowed(&cfg, "Web araştırması", "Web research").is_err());

        // LocalOnly blocks Gemini even if provider is switched later
        cfg.ai_provider = BlazeAiProvider::Gemini;
        assert!(matches!(
            check_ai_request_consent(&cfg),
            AiConsentVerdict::CloudConsentRequired { .. }
        ));
        assert!(ensure_ai_request_allowed(&cfg).is_err());

        // LocalOnly blocks non-loopback Ollama server
        cfg.ai_provider = BlazeAiProvider::Ollama;
        cfg.ai_custom_base_url = "http://192.168.1.90:11434".to_string();
        assert!(matches!(
            check_ai_request_consent(&cfg),
            AiConsentVerdict::CloudConsentRequired { .. }
        ));

        // LocalOnly allows loopback OpenAI-compatible server
        cfg.ai_provider = BlazeAiProvider::OpenAiCompatible;
        cfg.ai_custom_base_url = "http://127.0.0.1:8080/v1".to_string();
        assert_eq!(check_ai_request_consent(&cfg), AiConsentVerdict::Allowed);

        // CloudAndLocal allows Gemini and cloud features
        cfg.grant_ai_privacy_consent(AiPrivacyConsentScope::CloudAndLocal, "2026-12-05T17:21:00Z");
        cfg.ai_provider = BlazeAiProvider::Gemini;
        assert_eq!(check_ai_request_consent(&cfg), AiConsentVerdict::Allowed);
        assert!(ensure_ai_request_allowed(&cfg).is_ok());
        assert!(ensure_cloud_feature_allowed(&cfg, "Web araştırması", "Web research").is_ok());
    }

    #[test]
    fn gemini_stt_fallback_key_is_redacted_unless_cloud_consent_granted() {
        let mut secrets = BlazeAiSecrets::default();
        secrets.set_key_for(BlazeAiProvider::Gemini, "AIza-fake-test-key");

        let mut cfg = OmnibarConfig::default();
        assert!(effective_gemini_stt_key(&cfg, &secrets).is_empty());

        cfg.grant_ai_privacy_consent(AiPrivacyConsentScope::LocalOnly, "2026-12-05T17:20:00Z");
        assert!(effective_gemini_stt_key(&cfg, &secrets).is_empty());

        cfg.grant_ai_privacy_consent(AiPrivacyConsentScope::CloudAndLocal, "2026-12-05T17:21:00Z");
        assert_eq!(effective_gemini_stt_key(&cfg, &secrets), "AIza-fake-test-key");
    }

    #[test]
    fn route_badge_reflects_locked_local_and_cloud_states() {
        let mut cfg = OmnibarConfig::default();
        let locked = compute_route_badge_info(&cfg);
        assert!(locked.consent_missing);
        assert!(locked.is_cloud);
        assert!(!locked.short_label.is_empty());

        cfg.grant_ai_privacy_consent(AiPrivacyConsentScope::LocalOnly, "2026-12-05T17:20:00Z");
        let local = compute_route_badge_info(&cfg);
        assert!(!local.consent_missing);
        assert!(!local.is_cloud);
        assert!(
            local.short_label.contains("Ollama")
                || local.short_label.contains("Yerel")
                || local.short_label.contains("Local")
        );

        // LocalOnly with a Cloud provider selected must display a blocked/locked badge, NOT active cloud!
        cfg.ai_provider = BlazeAiProvider::Gemini;
        let blocked = compute_route_badge_info(&cfg);
        assert!(blocked.consent_missing);
        assert!(blocked.is_cloud);
        assert!(
            blocked.short_label.contains("Engelli") || blocked.short_label.contains("Blocked"),
            "Unexpected badge for LocalOnly + Cloud mismatch: {}",
            blocked.short_label
        );
        assert!(ensure_provider_probe_allowed(&cfg, BlazeAiProvider::Gemini, "").is_err());
        assert!(ensure_provider_probe_allowed(
            &cfg,
            BlazeAiProvider::Ollama,
            "http://192.168.1.90:11434"
        )
        .is_err());
        assert!(ensure_provider_probe_allowed(
            &cfg,
            BlazeAiProvider::Ollama,
            "http://127.0.0.1:11434"
        )
        .is_ok());

        cfg.grant_ai_privacy_consent(AiPrivacyConsentScope::CloudAndLocal, "2026-12-05T17:21:00Z");
        cfg.ai_provider = BlazeAiProvider::Gemini;
        let cloud = compute_route_badge_info(&cfg);
        assert!(!cloud.consent_missing);
        assert!(cloud.is_cloud);
        assert!(cloud.short_label.contains("Gemini"));
        assert!(ensure_provider_probe_allowed(&cfg, BlazeAiProvider::Gemini, "").is_ok());
    }

    #[test]
    fn purge_all_local_ai_data_wipes_personal_data_and_preserves_models_and_optional_secrets() {
        let tmp = TempDir::new().unwrap();
        let data_dir = tmp.path().join("blazeai");
        let mut store = LocalMemoryStore::open_in_dir(data_dir.clone(), true);
        store.add_memory_fact("User prefers Rust").unwrap();
        let brain = BrainStore::open_in_dir(data_dir.join("brain"));
        brain
            .record_task_summary("Private Task", "Sensitive detail")
            .unwrap();
        fs::write(brain.knowledge_dir().join("notes.md"), "Secret note").unwrap();
        fs::create_dir_all(data_dir.join("brain/characters/persephone/skills")).unwrap();
        fs::write(
            data_dir.join("brain/characters/persephone/growth.md"),
            "Private growth",
        )
        .unwrap();
        // Extra brain/* folders (wiki, raw, state, plans, commands) MUST also be wiped
        for rel in [
            "brain/raw/capture.md",
            "brain/wiki/concepts/secret.md",
            "brain/wiki/index.md",
            "brain/state/ctx.json",
            "brain/plans/plan1.md",
            "brain/commands/custom.md",
        ] {
            let full = data_dir.join(rel);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(&full, "personal").unwrap();
        }
        fs::create_dir_all(data_dir.join("generated_images")).unwrap();
        fs::write(data_dir.join("generated_images/img_1.png"), b"png").unwrap();
        fs::create_dir_all(data_dir.join("chrome-profile/Default")).unwrap();
        fs::write(data_dir.join("chrome-profile/Default/Cookies"), b"cookie").unwrap();

        // Offline downloaded models MUST be preserved!
        fs::create_dir_all(data_dir.join("ollama-models")).unwrap();
        fs::write(data_dir.join("ollama-models/weights.gguf"), b"weights").unwrap();
        fs::create_dir_all(data_dir.join("voice")).unwrap();
        fs::write(data_dir.join("voice/ggml-base.bin"), b"whisper").unwrap();

        let secrets_path = tmp.path().join("blazeai_secrets.json");
        fs::write(&secrets_path, r#"{"gemini_key":"secret"}"#).unwrap();

        // First purge WITHOUT secrets wipe
        let rep = purge_all_local_ai_data_in_dir(&data_dir, Some(&mut store), None).unwrap();
        assert!(rep.removed_entries >= 4);
        assert!(!rep.removed_secrets);
        assert!(store.memory_facts.is_empty());
        assert!(store.messages.is_empty());
        assert!(!data_dir.join("generated_images/img_1.png").exists());
        assert!(!data_dir.join("chrome-profile/Default/Cookies").exists());
        assert!(!data_dir.join("brain/characters/persephone/growth.md").exists());
        assert!(!data_dir.join("brain/knowledge/notes.md").exists());
        for rel in [
            "brain/raw/capture.md",
            "brain/wiki/concepts/secret.md",
            "brain/wiki/index.md",
            "brain/state/ctx.json",
            "brain/plans/plan1.md",
            "brain/commands/custom.md",
        ] {
            assert!(!data_dir.join(rel).exists(), "{} must be wiped", rel);
        }
        // Preserved caches and untouched secrets
        assert!(data_dir.join("ollama-models/weights.gguf").exists());
        assert!(data_dir.join("voice/ggml-base.bin").exists());
        assert!(secrets_path.exists());

        // Second purge WITH explicit secrets wipe
        let rep2 = purge_all_local_ai_data_in_dir(&data_dir, None, Some(&secrets_path)).unwrap();
        assert!(rep2.removed_secrets);
        assert!(!secrets_path.exists());

        // Symlinked brain/ directory MUST be refused without deleting external files
        let external_dir = tmp.path().join("outside_secret");
        fs::create_dir_all(&external_dir).unwrap();
        let victim = external_dir.join("important.txt");
        fs::write(&victim, "keep me").unwrap();
        let symlink_root = tmp.path().join("blazeai_symlink_test");
        fs::create_dir_all(&symlink_root).unwrap();
        std::os::unix::fs::symlink(&external_dir, symlink_root.join("brain")).unwrap();
        assert!(purge_all_local_ai_data_in_dir(&symlink_root, None, None).is_err());
        assert!(victim.exists(), "External symlink target file must NOT be deleted!");
    }

    #[test]
    fn privacy_notice_and_status_json_contain_required_kvkk_fields() {
        let sections = ai_privacy_notice_sections();
        assert_eq!(sections.len(), 5);
        for s in &sections {
            assert!(!s.title.trim().is_empty());
            assert!(!s.body.trim().is_empty());
        }

        let tmp = TempDir::new().unwrap();
        let mut cfg = OmnibarConfig::default();
        cfg.ai_image_backend = ImageBackendPref::AutoHybrid;
        let json_str = format_ai_privacy_status_json_for(&cfg, tmp.path());
        let val: serde_json::Value = serde_json::from_str(&json_str).unwrap();
        assert_eq!(val["consent_version"], 0);
        assert_eq!(val["required_version"], CURRENT_AI_PRIVACY_CONSENT_VERSION);
        assert_eq!(val["consent_scope"], "none");
        assert_eq!(val["has_valid_consent"], false);
        assert_eq!(val["allows_cloud"], false);
        assert_eq!(val["is_cloud_route"], true);
    }

    #[test]
    fn cyber_mode_strictly_blocks_cloud_llms_and_spoofed_loopback_hosts() {
        assert!(ensure_cyber_local_llm_only(BlazeAiProvider::Ollama, "http://127.0.0.1:11434").is_ok());
        assert!(ensure_cyber_local_llm_only(BlazeAiProvider::Ollama, "").is_ok());
        assert!(ensure_cyber_local_llm_only(BlazeAiProvider::Ollama, "http://192.168.1.90:11434").is_err());
        assert!(ensure_cyber_local_llm_only(BlazeAiProvider::OpenAiCompatible, "http://localhost:8081/v1").is_ok());
        assert!(ensure_cyber_local_llm_only(BlazeAiProvider::OpenAiCompatible, "http://[::1]:8081/v1").is_ok());
        assert!(ensure_cyber_local_llm_only(BlazeAiProvider::OpenAiCompatible, "").is_err());
        assert!(ensure_cyber_local_llm_only(BlazeAiProvider::Gemini, "").is_err());
        assert!(ensure_cyber_local_llm_only(BlazeAiProvider::OpenAi, "").is_err());
        assert!(ensure_cyber_local_llm_only(BlazeAiProvider::Anthropic, "").is_err());
        // Review Focus #1: spoofed loopback & LAN IPs must fail
        assert!(ensure_cyber_local_llm_only(BlazeAiProvider::OpenAiCompatible, "http://127.0.0.1.attacker.tld/v1").is_err());
        assert!(ensure_cyber_local_llm_only(BlazeAiProvider::OpenAiCompatible, "http://192.168.1.5:8081/v1").is_err());
        assert!(!is_strict_loopback_url("http://127.0.0.2:11434"));
        assert!(!is_strict_loopback_url("http://localhost.evil.com/v1"));
        assert!(!is_strict_loopback_url("http://user@127.0.0.1:11434"));
        assert!(!is_strict_loopback_url("ftp://127.0.0.1:11434"));
        assert!(is_strict_loopback_url("https://localhost:8443/v1?x=1"));
        assert!(is_strict_loopback_url("http://[::1]/v1"));
    }

    #[test]
    fn cyber_mode_enforces_local_only_in_ensure_ai_request_allowed_even_with_cloud_consent() {
        let mut cfg = OmnibarConfig::default();
        cfg.grant_ai_privacy_consent(AiPrivacyConsentScope::CloudAndLocal, "2026-12-17T12:00:00Z");
        cfg.cyber_security.enabled = true;

        cfg.ai_provider = BlazeAiProvider::Gemini;
        assert!(ensure_ai_request_allowed(&cfg).is_err());

        cfg.ai_provider = BlazeAiProvider::OpenAiCompatible;
        cfg.ai_custom_base_url = "https://openrouter.ai/api/v1".to_string();
        assert!(ensure_ai_request_allowed(&cfg).is_err());

        cfg.ai_custom_base_url = "http://127.0.0.1:8081/v1".to_string();
        assert!(ensure_ai_request_allowed(&cfg).is_ok());

        cfg.ai_provider = BlazeAiProvider::Ollama;
        cfg.ai_custom_base_url.clear();
        assert!(ensure_ai_request_allowed(&cfg).is_ok());
    }

    #[test]
    fn cyber_web_intel_respects_dedicated_consent_independently_of_local_only_llm_scope() {
        let mut cfg = OmnibarConfig::default();
        assert!(ensure_cyber_web_intel_allowed(&cfg).is_err());

        cfg.grant_ai_privacy_consent(AiPrivacyConsentScope::LocalOnly, "2026-12-17T12:00:00Z");
        cfg.cyber_security.enabled = false;
        cfg.cyber_security.web_intel_enabled = true;
        assert!(ensure_cyber_web_intel_allowed(&cfg).is_err());

        cfg.cyber_security.enabled = true;
        cfg.cyber_security.web_intel_enabled = true;
        assert!(ensure_cyber_web_intel_allowed(&cfg).is_ok());

        cfg.cyber_security.web_intel_enabled = false;
        assert!(ensure_cyber_web_intel_allowed(&cfg).is_err());
    }

    #[test]
    fn cyber_mode_enforces_local_only_across_all_sibling_gates_even_with_cloud_consent() {
        let mut cfg = OmnibarConfig::default();
        cfg.grant_ai_privacy_consent(AiPrivacyConsentScope::CloudAndLocal, "2026-12-17T12:00:00Z");
        cfg.cyber_security.enabled = true;
        cfg.ai_provider = BlazeAiProvider::Gemini;

        let mut secrets = BlazeAiSecrets::default();
        secrets.set_key_for(BlazeAiProvider::Gemini, "AIza-fake-test-key");

        // 1. ensure_provider_probe_allowed blocks cloud & remote URLs, allows strict loopback
        assert!(ensure_provider_probe_allowed(&cfg, BlazeAiProvider::Gemini, "").is_err());
        assert!(ensure_provider_probe_allowed(&cfg, BlazeAiProvider::OpenAi, "").is_err());
        assert!(ensure_provider_probe_allowed(&cfg, BlazeAiProvider::Anthropic, "").is_err());
        assert!(ensure_provider_probe_allowed(
            &cfg,
            BlazeAiProvider::OpenAiCompatible,
            "https://openrouter.ai/api/v1"
        )
        .is_err());
        assert!(ensure_provider_probe_allowed(
            &cfg,
            BlazeAiProvider::Ollama,
            "http://192.168.1.90:11434"
        )
        .is_err());
        assert!(ensure_provider_probe_allowed(&cfg, BlazeAiProvider::Ollama, "").is_ok());
        assert!(ensure_provider_probe_allowed(
            &cfg,
            BlazeAiProvider::OpenAiCompatible,
            "http://127.0.0.1:8081/v1"
        )
        .is_ok());

        // 2. ensure_cloud_feature_allowed blocks cloud features even with CloudAndLocal consent
        assert!(ensure_cloud_feature_allowed(&cfg, "Web araştırması", "Web research").is_err());

        // 3. effective_gemini_stt_key returns empty string in Cyber Mode
        assert!(effective_gemini_stt_key(&cfg, &secrets).is_empty());

        // 4. check_ai_request_consent & compute_route_badge_info report blocked/locked, not Cloud
        assert!(matches!(
            check_ai_request_consent(&cfg),
            AiConsentVerdict::CloudConsentRequired { .. }
        ));
        let badge = compute_route_badge_info(&cfg);
        assert!(badge.consent_missing);
        assert!(
            badge.short_label.contains("Engelli") || badge.short_label.contains("Blocked"),
            "Expected blocked/locked badge in Cyber Mode for cloud provider, got: {}",
            badge.short_label
        );
        assert!(
            !badge.short_label.starts_with("Cloud") && !badge.short_label.starts_with("Bulut ·"),
            "Badge must not report active Cloud route in Cyber Mode: {}",
            badge.short_label
        );

        // Non-loopback OpenAiCompatible also shows blocked/locked badge in Cyber Mode
        cfg.ai_provider = BlazeAiProvider::OpenAiCompatible;
        cfg.ai_custom_base_url = "http://192.168.1.50:8081/v1".to_string();
        let remote_badge = compute_route_badge_info(&cfg);
        assert!(remote_badge.consent_missing);
        assert!(
            remote_badge.short_label.contains("Engelli")
                || remote_badge.short_label.contains("Blocked")
        );

        // Switching to strict loopback Ollama restores Allowed + Local badge
        cfg.ai_provider = BlazeAiProvider::Ollama;
        cfg.ai_custom_base_url.clear();
        assert_eq!(check_ai_request_consent(&cfg), AiConsentVerdict::Allowed);
        let local_badge = compute_route_badge_info(&cfg);
        assert!(!local_badge.consent_missing);
        assert!(!local_badge.is_cloud);
    }
}
