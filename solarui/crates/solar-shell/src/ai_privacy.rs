// ==============================================================================
// Blaze AI Motion & Circle to Search — Shared KVKK / Privacy Consent Engine,
// Local Data Purge, Cloud/Local Route Badges, and Reusable GTK4 Gate Widgets
// ==============================================================================

use crate::blazeai::{BlazeAiSecrets, LocalMemoryStore};
use crate::brain_store::BrainStore;
use crate::settings_v2::dot_matrix::{dot_matrix_solar_emblem, dot_matrix_wordmark};
use crate::settings_v2::theme::effective_pack_appearance;
use crate::studio_views::provider_display_name;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, CheckButton, CssProvider, EventControllerKey, Image as GtkImage,
    Label, Orientation, PolicyType, ScrolledWindow, Switch, Window, WindowHandle,
};
use solar_common::{
    resolve_theme_tokens, t, ui_lang, AiPrivacyConsentScope, BlazeAiProvider,
    BlazeAppearanceConfig, BlazeThemePreset, OmnibarConfig, SolarConfig,
    CURRENT_AI_PRIVACY_CONSENT_VERSION,
};
use std::cell::{Cell, RefCell};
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

/// Static Blaze Kinetic (Dark Carbon) baseline CSS kept exported for diagnostics & tests.
/// Runtime GTK4 windows dynamically load `generate_ai_privacy_kinetic_css()` matching the active
/// Light / Dark / OLED / Glass theme polarity.
pub const AI_PRIVACY_SHARED_CSS: &str = r#"
.ai-consent-shell {
    background-color: #060606;
    color: #f5f5f5;
    font-family: 'Geist', 'DM Sans', 'Adwaita Sans', 'Noto Sans', sans-serif;
}
.ai-consent-card {
    background-color: #111111;
    border: 1px solid rgba(255, 255, 255, 0.085);
    border-radius: 22px;
    padding: 20px 22px;
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.06), 0 22px 54px rgba(0, 0, 0, 0.65);
}
.ai-consent-card-compact {
    background-color: #111111;
    border: 1px solid rgba(255, 255, 255, 0.085);
    border-radius: 16px;
    padding: 14px 16px;
}
.ai-consent-title {
    font-family: 'Noto Serif', 'Bitstream Charter', 'Liberation Serif', Georgia, serif;
    font-size: 20px;
    font-weight: 400;
    letter-spacing: -0.3px;
    color: #f5f5f5;
}
.ai-consent-title-compact {
    font-family: 'Noto Serif', 'Bitstream Charter', 'Liberation Serif', Georgia, serif;
    font-size: 15.5px;
    font-weight: 400;
    color: #f5f5f5;
}
.ai-consent-version-pill {
    font-family: 'JetBrains Mono', 'Adwaita Mono', monospace;
    background-color: rgba(255, 255, 255, 0.06);
    color: #d4d4d4;
    border: 1px solid rgba(255, 255, 255, 0.11);
    border-radius: 999px;
    padding: 3px 10px;
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.6px;
}
.ai-consent-sub {
    font-size: 12.5px;
    color: #9a9a9a;
}
.ai-consent-section {
    background-color: #171717;
    border: 1px solid rgba(255, 255, 255, 0.065);
    border-radius: 14px;
    padding: 11px 14px;
}
.ai-consent-sec-title {
    font-size: 12.5px;
    font-weight: 600;
    color: #f5f5f5;
}
.ai-consent-sec-body {
    font-size: 12px;
    color: #9a9a9a;
}
.ai-consent-check {
    font-size: 12.5px;
    font-weight: 500;
    color: #f5f5f5;
}
.ai-consent-primary-btn {
    background-image: none;
    background-color: #e02626;
    color: #ffffff;
    border: none;
    border-radius: 999px;
    padding: 9px 20px;
    min-height: 36px;
    font-size: 12.5px;
    font-weight: 600;
}
.ai-consent-primary-btn:disabled {
    background-color: rgba(255, 255, 255, 0.08);
    color: rgba(255, 255, 255, 0.36);
}
.ai-consent-local-btn {
    background-image: none;
    background-color: #f5f5f5;
    color: #080808;
    border: none;
    border-radius: 999px;
    padding: 9px 18px;
    min-height: 36px;
    font-size: 12.5px;
    font-weight: 600;
}
.ai-consent-cancel-btn {
    background-image: none;
    background-color: #1e1e1e;
    color: #d4d4d4;
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 999px;
    padding: 9px 16px;
    min-height: 36px;
    font-size: 12.5px;
    font-weight: 500;
}
.ai-route-badge {
    font-family: 'JetBrains Mono', 'Adwaita Mono', monospace;
    border-radius: 999px;
    padding: 3px 11px;
    min-height: 24px;
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.35px;
}
.ai-route-badge-cloud {
    background-color: rgba(224, 38, 38, 0.14);
    color: #ff8a8a;
    border: 1px solid rgba(224, 38, 38, 0.38);
}
.ai-route-badge-local {
    background-color: rgba(255, 255, 255, 0.08);
    color: #f5f5f5;
    border: 1px solid rgba(255, 255, 255, 0.18);
}
.ai-route-badge-locked {
    background-color: rgba(224, 38, 38, 0.16);
    color: #ff6b6b;
    border: 1px solid rgba(224, 38, 38, 0.44);
}
"#;

/// Generates authentic Blaze Kinetic (Nothing OS 5.0 90/8/2 zero-blue monochrome + Blaze Ember)
/// GTK4 CSS for the KVKK/Privacy consent modal, inline panels, and data-route badges, honoring
/// Dark / Pure OLED / Warm Carbon / Light Porcelain / Frosted Glass polarity automatically.
pub fn generate_ai_privacy_kinetic_css(appearance: &BlazeAppearanceConfig) -> String {
    let eff = effective_pack_appearance(appearance);
    let tokens = resolve_theme_tokens(&eff);
    let (ar, ag, ab) = tokens.accent_rgb;
    let is_light = tokens.is_light;
    let is_glass = tokens.is_glass;
    let accent_hex = &tokens.accent_hex;
    let accent_fg = tokens.accent_fg;

    let (
        shell_bg,
        card_bg,
        card_border,
        card_shadow,
        tile_bg,
        tile_hover_bg,
        tile_border,
        recessed_bg,
        hairline,
        fg_primary,
        fg_secondary,
        fg_muted,
        stark_bg,
        stark_fg,
        sw_off_bg,
        sw_off_thumb,
        sw_on_bg,
        sw_on_thumb,
        chk_bg,
        chk_border,
        badge_local_bg,
        badge_local_fg,
        badge_local_border,
    ) = if is_light {
        let is_warm = tokens.preset == BlazeThemePreset::WarmPaperLight;
        (
            if is_glass {
                "rgba(240, 240, 240, 0.88)"
            } else if is_warm {
                "#f2efe9"
            } else {
                "#f0f0f0"
            },
            if is_glass { "rgba(255, 255, 255, 0.86)" } else { "#ffffff" },
            "rgba(0, 0, 0, 0.08)",
            "0 20px 48px rgba(0, 0, 0, 0.14), inset 0 1px 0 rgba(255, 255, 255, 0.92)",
            if is_warm { "#f7f4ee" } else { "#f5f5f5" },
            if is_warm { "#ede8df" } else { "#ececec" },
            "rgba(0, 0, 0, 0.075)",
            if is_warm { "#e8e3da" } else { "#e9e9e9" },
            "rgba(0, 0, 0, 0.07)",
            "#111111",
            "#5a5a5a",
            "#828282",
            "#111111",
            "#ffffff",
            "#c6c6c6",
            "#ffffff",
            "#141414",
            "#ffffff",
            "#ffffff",
            "rgba(0, 0, 0, 0.28)",
            "rgba(17, 17, 17, 0.08)",
            "#111111",
            "rgba(17, 17, 17, 0.20)",
        )
    } else {
        let is_oled = tokens.preset == BlazeThemePreset::PureOled;
        let is_warm = tokens.preset == BlazeThemePreset::WarmCarbon;
        (
            if is_glass {
                "rgba(8, 8, 8, 0.88)"
            } else if is_oled {
                "#000000"
            } else if is_warm {
                "#0d0c0b"
            } else {
                "#060606"
            },
            if is_glass {
                "rgba(18, 18, 18, 0.92)"
            } else if is_oled {
                "#0e0e0e"
            } else if is_warm {
                "#171513"
            } else {
                "#121212"
            },
            "rgba(255, 255, 255, 0.085)",
            "inset 0 1px 0 rgba(255, 255, 255, 0.06), 0 22px 54px rgba(0, 0, 0, 0.68)",
            if is_warm { "#1e1c19" } else { "#181818" },
            if is_warm { "#262320" } else { "#202020" },
            "rgba(255, 255, 255, 0.07)",
            if is_warm { "#24211e" } else { "#1d1d1d" },
            "rgba(255, 255, 255, 0.07)",
            "#f5f5f5",
            "#9e9e9e",
            "#707070",
            "#f5f5f5",
            "#080808",
            "#383838",
            "#e8e8e8",
            "#f5f5f5",
            "#0a0a0a",
            "#1a1a1a",
            "rgba(255, 255, 255, 0.26)",
            "rgba(255, 255, 255, 0.09)",
            "#f5f5f5",
            "rgba(255, 255, 255, 0.20)",
        )
    };

    let disabled_btn_bg = if is_light {
        "rgba(0, 0, 0, 0.07)"
    } else {
        "rgba(255, 255, 255, 0.07)"
    };
    let disabled_btn_fg = if is_light {
        "rgba(0, 0, 0, 0.34)"
    } else {
        "rgba(255, 255, 255, 0.34)"
    };
    let ember_soft = format!(
        "rgba({ar}, {ag}, {ab}, {:.2})",
        if is_light { 0.10 } else { 0.16 }
    );
    let ember_soft_hover = format!(
        "rgba({ar}, {ag}, {ab}, {:.2})",
        if is_light { 0.16 } else { 0.24 }
    );
    let ember_border = format!(
        "rgba({ar}, {ag}, {ab}, {:.2})",
        if is_light { 0.34 } else { 0.44 }
    );

    format!(
        r#"
.ai-consent-shell {{
    background-color: {shell_bg};
    color: {fg_primary};
    font-family: 'Geist', 'DM Sans', 'Google Sans Flex', 'Adwaita Sans', 'Noto Sans', sans-serif;
}}
.ai-consent-card {{
    background-color: {card_bg};
    border: 1px solid {card_border};
    border-radius: 22px;
    padding: 20px 22px;
    box-shadow: {card_shadow};
    color: {fg_primary};
}}
.ai-consent-card-compact {{
    background-color: {card_bg};
    border: 1px solid {card_border};
    border-radius: 16px;
    padding: 14px 16px;
    color: {fg_primary};
}}
.ai-consent-title {{
    font-family: 'Noto Serif', 'Bitstream Charter', 'Liberation Serif', Georgia, serif;
    font-size: 21px;
    font-weight: 400;
    letter-spacing: -0.35px;
    color: {fg_primary};
}}
.ai-consent-title-compact {{
    font-family: 'Noto Serif', 'Bitstream Charter', 'Liberation Serif', Georgia, serif;
    font-size: 16px;
    font-weight: 400;
    letter-spacing: -0.2px;
    color: {fg_primary};
}}
.ai-consent-version-pill {{
    font-family: 'JetBrains Mono', 'Adwaita Mono', monospace;
    font-feature-settings: "tnum" 1;
    background-color: {recessed_bg};
    color: {fg_secondary};
    border: 1px solid {tile_border};
    border-radius: 999px;
    padding: 3px 10px;
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.7px;
}}
.ai-kvkk-status-pill {{
    font-family: 'JetBrains Mono', 'Adwaita Mono', monospace;
    font-feature-settings: "tnum" 1;
    background-color: {ember_soft};
    color: {accent_hex};
    border: 1px solid {ember_border};
    border-radius: 999px;
    padding: 3px 10px;
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.5px;
}}
.ai-kvkk-status-pill-ok {{
    background-color: {badge_local_bg};
    color: {badge_local_fg};
    border-color: {badge_local_border};
}}
.ai-consent-sub {{
    font-size: 12.5px;
    color: {fg_secondary};
}}
.ai-kvkk-spec-strip {{
    background-color: {tile_bg};
    border: 1px solid {tile_border};
    border-radius: 14px;
    padding: 8px 12px;
}}
.ai-kvkk-spec-k {{
    font-family: 'JetBrains Mono', 'Adwaita Mono', monospace;
    font-size: 9.5px;
    font-weight: 600;
    letter-spacing: 0.85px;
    color: {fg_muted};
}}
.ai-kvkk-spec-v {{
    font-family: 'JetBrains Mono', 'Adwaita Mono', monospace;
    font-feature-settings: "tnum" 1;
    font-size: 11.5px;
    font-weight: 600;
    color: {fg_primary};
}}
.ai-kvkk-spec-divider {{
    background-color: {hairline};
    min-width: 1px;
    margin: 2px 4px;
}}
button.ai-kvkk-scope-card {{
    background-image: none;
    background-color: {tile_bg};
    border: 1.5px solid {tile_border};
    border-radius: 16px;
    padding: 11px 13px;
    color: {fg_primary};
    box-shadow: none;
    transition: background-color 140ms ease, border-color 140ms ease, box-shadow 140ms ease;
}}
button.ai-kvkk-scope-card:hover {{
    background-color: {tile_hover_bg};
}}
button.ai-kvkk-scope-card.ai-kvkk-scope-active {{
    border: 1.5px solid {stark_bg};
    box-shadow: 0 0 0 2px rgba({ar}, {ag}, {ab}, 0.16);
}}
.ai-kvkk-scope-well {{
    background-color: {recessed_bg};
    border-radius: 10px;
    min-width: 30px;
    min-height: 30px;
    color: {fg_primary};
}}
.ai-kvkk-scope-tag {{
    font-family: 'JetBrains Mono', 'Adwaita Mono', monospace;
    font-size: 9.5px;
    font-weight: 700;
    letter-spacing: 0.65px;
    padding: 2px 7px;
    border-radius: 999px;
    background-color: {recessed_bg};
    color: {fg_secondary};
}}
button.ai-kvkk-scope-card.ai-kvkk-scope-active .ai-kvkk-scope-tag {{
    background-color: {ember_soft};
    color: {accent_hex};
}}
.ai-kvkk-scope-title {{
    font-size: 13px;
    font-weight: 600;
    color: {fg_primary};
}}
.ai-kvkk-scope-desc {{
    font-size: 11.5px;
    color: {fg_secondary};
}}
.ai-kvkk-led {{
    min-width: 8px;
    min-height: 8px;
    border-radius: 999px;
    background-color: transparent;
    border: 1.5px solid {fg_muted};
}}
button.ai-kvkk-scope-card.ai-kvkk-scope-active .ai-kvkk-led {{
    background-color: {accent_hex};
    border-color: {accent_hex};
}}
.ai-consent-section {{
    background-color: {tile_bg};
    border: 1px solid {tile_border};
    border-radius: 14px;
    padding: 10px 13px;
}}
.ai-kvkk-clause-num {{
    font-family: 'JetBrains Mono', 'Adwaita Mono', monospace;
    font-feature-settings: "tnum" 1;
    font-size: 10px;
    font-weight: 700;
    color: {accent_hex};
    background-color: {ember_soft};
    border-radius: 6px;
    padding: 1px 6px;
}}
.ai-consent-sec-title {{
    font-size: 12.5px;
    font-weight: 600;
    color: {fg_primary};
}}
.ai-consent-sec-body {{
    font-size: 11.8px;
    color: {fg_secondary};
}}
.ai-kvkk-prefs-bar {{
    background-color: {tile_bg};
    border: 1px solid {tile_border};
    border-radius: 14px;
    padding: 8px 12px;
}}
.ai-kvkk-pref-lbl {{
    font-size: 12px;
    font-weight: 500;
    color: {fg_primary};
}}
.ai-kvkk-pref-sub {{
    font-family: 'JetBrains Mono', 'Adwaita Mono', monospace;
    font-size: 10px;
    color: {fg_muted};
}}
switch.ai-kvkk-switch {{
    background-image: none;
    background-color: {sw_off_bg};
    border: none;
    border-radius: 999px;
    min-width: 42px;
    min-height: 22px;
    padding: 0;
}}
switch.ai-kvkk-switch:checked {{
    background-color: {sw_on_bg};
}}
switch.ai-kvkk-switch > slider {{
    background-image: none;
    background-color: {sw_off_thumb};
    border: none;
    border-radius: 999px;
    min-width: 16px;
    min-height: 16px;
    margin: 3px;
}}
switch.ai-kvkk-switch:checked > slider {{
    background-color: {sw_on_thumb};
}}
.ai-kvkk-check-box {{
    background-color: {tile_bg};
    border: 1px solid {tile_border};
    border-radius: 14px;
    padding: 9px 12px;
}}
.ai-consent-check {{
    font-size: 12px;
    font-weight: 500;
    color: {fg_primary};
}}
checkbutton.ai-consent-check > check {{
    background-image: none;
    background-color: {chk_bg};
    border: 1.5px solid {chk_border};
    border-radius: 6px;
    min-width: 18px;
    min-height: 18px;
}}
checkbutton.ai-consent-check > check:checked {{
    background-color: {accent_hex};
    border-color: {accent_hex};
    color: {accent_fg};
}}
.ai-kvkk-hairline {{
    background-color: {hairline};
    min-height: 1px;
}}
button.ai-consent-primary-btn {{
    background-image: none;
    background-color: {accent_hex};
    color: {accent_fg};
    border: none;
    border-radius: 999px;
    padding: 9px 20px;
    min-height: 36px;
    font-size: 12.5px;
    font-weight: 600;
    box-shadow: 0 4px 14px rgba({ar}, {ag}, {ab}, 0.28);
    transition: opacity 140ms ease, background-color 140ms ease;
}}
button.ai-consent-primary-btn:hover {{
    opacity: 0.92;
}}
button.ai-consent-primary-btn:disabled {{
    background-color: {disabled_btn_bg};
    color: {disabled_btn_fg};
    box-shadow: none;
    opacity: 1.0;
}}
button.ai-consent-local-btn {{
    background-image: none;
    background-color: {stark_bg};
    color: {stark_fg};
    border: none;
    border-radius: 999px;
    padding: 9px 18px;
    min-height: 36px;
    font-size: 12.5px;
    font-weight: 600;
    transition: opacity 140ms ease;
}}
button.ai-consent-local-btn:hover {{
    opacity: 0.90;
}}
button.ai-consent-local-btn:disabled {{
    background-color: {disabled_btn_bg};
    color: {disabled_btn_fg};
    opacity: 1.0;
}}
button.ai-consent-cancel-btn {{
    background-image: none;
    background-color: {recessed_bg};
    color: {fg_primary};
    border: 1px solid {tile_border};
    border-radius: 999px;
    padding: 9px 16px;
    min-height: 36px;
    font-size: 12.5px;
    font-weight: 500;
    transition: background-color 140ms ease;
}}
button.ai-consent-cancel-btn:hover {{
    background-color: {tile_hover_bg};
}}
button.ai-kvkk-danger-btn {{
    background-image: none;
    background-color: {ember_soft};
    color: {accent_hex};
    border: 1px solid {ember_border};
    border-radius: 999px;
    padding: 7px 14px;
    min-height: 32px;
    font-size: 12px;
    font-weight: 600;
}}
button.ai-kvkk-danger-btn:hover {{
    background-color: {ember_soft_hover};
}}
button.ai-kvkk-danger-btn:disabled {{
    background-color: {disabled_btn_bg};
    color: {disabled_btn_fg};
    border-color: transparent;
}}
.ai-route-badge {{
    font-family: 'JetBrains Mono', 'Adwaita Mono', monospace;
    font-feature-settings: "tnum" 1;
    border-radius: 999px;
    padding: 3px 10px;
    min-height: 24px;
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.3px;
    transition: all 140ms ease;
}}
.ai-route-badge-cloud {{
    background-color: {ember_soft};
    color: {accent_hex};
    border: 1px solid {ember_border};
}}
.ai-route-badge-cloud:hover {{
    background-color: {ember_soft_hover};
}}
.ai-route-badge-local {{
    background-color: {badge_local_bg};
    color: {badge_local_fg};
    border: 1px solid {badge_local_border};
}}
.ai-route-badge-local:hover {{
    background-color: {tile_hover_bg};
}}
.ai-route-badge-locked {{
    background-color: {ember_soft};
    color: {accent_hex};
    border: 1px solid {ember_border};
}}
.ai-route-badge-locked:hover {{
    background-color: {ember_soft_hover};
}}
"#
    )
}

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

/// Pure helper applying versioned KVKK consent alongside AI privacy preferences
/// (`ai_local_memory_enabled` and `ai_web_research_enabled`), strictly leaving non-AI
/// Omnibar launcher suggestions (`enable_web_search`) untouched.
pub fn apply_ai_privacy_consent_with_prefs(
    omnibar: &mut OmnibarConfig,
    scope: AiPrivacyConsentScope,
    accepted_at_iso: &str,
    local_memory_enabled: bool,
    ai_web_research_enabled: bool,
) {
    let effective_ai_web = match scope {
        AiPrivacyConsentScope::CloudAndLocal => ai_web_research_enabled,
        AiPrivacyConsentScope::LocalOnly | AiPrivacyConsentScope::None => false,
    };
    omnibar.grant_ai_privacy_consent(scope, accepted_at_iso);
    omnibar.ai_local_memory_enabled = local_memory_enabled;
    omnibar.ai_web_research_enabled = effective_ai_web;
}

/// Returns `true` ONLY when transitioning directly from a valid `CloudAndLocal` consent down
/// to `LocalOnly` (strictly reducing data transfer scope without needing new KVKK Art. 9 opt-in).
pub fn can_switch_scope_without_checkbox(
    current: &OmnibarConfig,
    target: AiPrivacyConsentScope,
) -> bool {
    current.has_valid_ai_consent()
        && current.ai_privacy_consent_scope == AiPrivacyConsentScope::CloudAndLocal
        && target == AiPrivacyConsentScope::LocalOnly
}

pub fn record_ai_privacy_consent_with_prefs(
    scope: AiPrivacyConsentScope,
    local_memory_enabled: bool,
    ai_web_research_enabled: bool,
) -> Result<SolarConfig, String> {
    let ts = chrono::Utc::now().to_rfc3339();
    SolarConfig::update(|c| {
        apply_ai_privacy_consent_with_prefs(
            &mut c.omnibar,
            scope,
            &ts,
            local_memory_enabled,
            ai_web_research_enabled,
        );
    })
    .map_err(|e| format!("{}", e))?;
    Ok(SolarConfig::load())
}

pub fn format_bytes_compact(bytes: u64) -> String {
    if bytes == 0 {
        "0 B".to_string()
    } else if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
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
                "Google Gemini, OpenAI, Anthropic, özel uzak API veya bulut ses/görsel/web araştırması kullanıldığında; yazdığınız metinler, etkinleştirdiyseniz Circle to Search ekran kırpmaları, çevrimdışı whisper-cpp yoksa ses kayıtları, yerel hafıza bağlamı ve ajan çıktıları doğrudan cihazınızdan seçtiğiniz üçüncü taraf sağlayıcıya (çoğunlukla yurt dışı sunuculara) iletilir ve o sağlayıcının gizlilik politikasına tabidir.",
                "When using Google Gemini, OpenAI, Anthropic, a custom remote API, or cloud voice/image/web research, your prompts, Circle to Search crops (if enabled by you), audio recordings (if offline whisper-cpp is absent), recalled memory context, and agent outputs are transmitted directly to your chosen third-party provider (typically hosted abroad) under that provider's privacy policy.",
            ),
        },
        PrivacyNoticeSection {
            title: t(
                "3. Tamamen Yerel Mod Seçeneği (Ollama + Çevrimdışı Ses)",
                "3. Strict Local-Only Mode (Ollama + Offline Speech)",
            ),
            body: t(
                "Hiçbir verinin cihazdan çıkmamasını isterseniz 'Yalnızca Yerel · Ollama' kapsamını seçebilirsiniz. Bu kapsamda bulut LLM çağrıları, Gemini ses dökümü yedeği, bulut görsel üretimi ve otomatik web araması arka uçta teknik olarak engellenir. Circle to Search stok olarak kapalı gelir; dilediğinizde SolarUI Ayarları > Circle to Search bölümünden açabilirsiniz.",
                "If you want zero AI data to leave your machine, choose 'Local-Only · Ollama'. In this scope, cloud LLM calls, Gemini audio fallback, cloud image synthesis, and automatic web search are hard-blocked in the backend. Circle to Search is disabled by default and can be enabled anytime in SolarUI Settings > Circle to Search.",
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
                "Verdiğiniz onayı dilediğiniz an bu pencereden, Blaze AI Motion Ayarları > Gizlilik & KVKK veya SolarUI Ayarları üzerinden geri çekebilir, yalnızca yerel moda düşürebilir ve tek tıkla tüm sohbet, hafıza, beyin notları, üretilen görseller ve izole tarayıcı profilini silebilirsiniz (indirilen Ollama/Whisper modelleri korunur; API anahtarları ayrı düğmeyle silinebilir).",
                "You can revoke consent at any time from this dialog, Blaze AI Motion Settings > Privacy & KVKK, or SolarUI Settings, downgrade to Local-Only mode, and wipe all chats, memory, brain notes, generated images, and the isolated browser profile in one click (downloaded Ollama/Whisper models are preserved; API keys can be deleted separately).",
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

/// Ensures dynamic Blaze Kinetic privacy CSS is attached and refreshed for the active display.
pub fn attach_shared_privacy_css() {
    thread_local! {
        static PROVIDER: RefCell<Option<CssProvider>> = const { RefCell::new(None) };
    }
    let appearance = SolarConfig::load().effective_appearance();
    let css = generate_ai_privacy_kinetic_css(&appearance);
    PROVIDER.with(|slot| {
        if let Some(display) = gdk::Display::default() {
            let mut guard = slot.borrow_mut();
            let provider = guard.get_or_insert_with(|| {
                let p = CssProvider::new();
                gtk4::style_context_add_provider_for_display(
                    &display,
                    &p,
                    gtk4::STYLE_PROVIDER_PRIORITY_USER + 14,
                );
                p
            });
            provider.load_from_string(&css);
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

fn build_spec_cell(key: &str, value: &str) -> (GtkBox, Label) {
    let cell = GtkBox::new(Orientation::Vertical, 1);
    cell.set_hexpand(true);
    let k = Label::new(Some(key));
    k.add_css_class("ai-kvkk-spec-k");
    k.set_halign(Align::Start);
    let v = Label::new(Some(value));
    v.add_css_class("ai-kvkk-spec-v");
    v.set_halign(Align::Start);
    cell.append(&k);
    cell.append(&v);
    (cell, v)
}

fn build_scope_choice_card(
    icon_names: &[&str],
    title: &str,
    tag: &str,
    desc: &str,
    compact: bool,
) -> Button {
    let btn = Button::new();
    btn.add_css_class("ai-kvkk-scope-card");
    btn.set_hexpand(true);

    let root = GtkBox::new(Orientation::Vertical, if compact { 5 } else { 7 });
    let top = GtkBox::new(Orientation::Horizontal, 8);
    top.set_valign(Align::Center);

    let well = GtkBox::new(Orientation::Horizontal, 0);
    well.add_css_class("ai-kvkk-scope-well");
    well.set_halign(Align::Center);
    well.set_valign(Align::Center);
    let ic = privacy_icon(icon_names, 15);
    ic.set_halign(Align::Center);
    ic.set_valign(Align::Center);
    ic.set_hexpand(true);
    well.append(&ic);
    top.append(&well);

    let title_lbl = Label::new(Some(title));
    title_lbl.add_css_class("ai-kvkk-scope-title");
    title_lbl.set_hexpand(true);
    title_lbl.set_halign(Align::Start);
    title_lbl.set_xalign(0.0);
    top.append(&title_lbl);

    let tag_lbl = Label::new(Some(tag));
    tag_lbl.add_css_class("ai-kvkk-scope-tag");
    tag_lbl.set_valign(Align::Center);
    top.append(&tag_lbl);

    let led = GtkBox::new(Orientation::Horizontal, 0);
    led.add_css_class("ai-kvkk-led");
    led.set_valign(Align::Center);
    top.append(&led);

    root.append(&top);

    let desc_lbl = Label::new(Some(desc));
    desc_lbl.add_css_class("ai-kvkk-scope-desc");
    desc_lbl.set_halign(Align::Start);
    desc_lbl.set_xalign(0.0);
    desc_lbl.set_wrap(true);
    desc_lbl.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
    desc_lbl.set_max_width_chars(if compact { 32 } else { 36 });
    root.append(&desc_lbl);

    btn.set_child(Some(&root));
    btn
}

/// Builds the shared TR/EN Blaze Kinetic KVKK / Privacy & Usage consent card used in
/// Blaze AI Motion, Classic Omnibar AI pane, Circle to Search overlay, SolarUI Settings,
/// and standalone privacy modals.
pub fn build_ai_consent_gate_panel(
    mode: ConsentGateMode,
    on_accepted: Rc<dyn Fn(AiPrivacyConsentScope)>,
    on_cancel: Option<Rc<dyn Fn()>>,
) -> GtkBox {
    build_ai_consent_gate_panel_inner(mode, on_accepted, on_cancel, None)
}

fn build_ai_consent_gate_panel_inner(
    mode: ConsentGateMode,
    on_accepted: Rc<dyn Fn(AiPrivacyConsentScope)>,
    on_cancel: Option<Rc<dyn Fn()>>,
    on_mutated: Option<Rc<dyn Fn()>>,
) -> GtkBox {
    attach_shared_privacy_css();
    let compact = mode == ConsentGateMode::CompactInline;
    let full_cfg = SolarConfig::load();
    let eff_app = effective_pack_appearance(&full_cfg.effective_appearance());
    let tokens = resolve_theme_tokens(&eff_app);
    let is_light = Rc::new(Cell::new(tokens.is_light));
    let accent_rgb = Rc::new(Cell::new(tokens.accent_rgb));

    let card = GtkBox::new(Orientation::Vertical, if compact { 8 } else { 12 });
    card.add_css_class(if compact {
        "ai-consent-card-compact"
    } else {
        "ai-consent-card"
    });
    card.set_hexpand(true);
    card.set_vexpand(mode != ConsentGateMode::ReadOnlyViewer);

    // 1. Blaze Kinetic Header (5x7 LED Solar Emblem + Dot-Matrix Kicker + Serif Title + Status)
    let hdr = GtkBox::new(Orientation::Horizontal, 12);
    hdr.set_valign(Align::Center);

    let emblem = dot_matrix_solar_emblem(if compact { 28 } else { 38 }, is_light.clone(), accent_rgb.clone());
    hdr.append(&emblem);

    let title_col = GtkBox::new(Orientation::Vertical, 2);
    title_col.set_hexpand(true);
    let kicker = dot_matrix_wordmark(
        "BLAZE AI · KVKK",
        if compact { 1.65 } else { 2.0 },
        is_light.clone(),
        accent_rgb.clone(),
        true,
    );
    title_col.append(&kicker);

    let title_str = match mode {
        ConsentGateMode::UpgradeToCloud => t(
            "Bulut AI Veri Aktarımı Onayı",
            "Cloud AI Data Transfer Consent",
        ),
        ConsentGateMode::ReadOnlyViewer => t(
            "Gizlilik, KVKK ve Veri Haklarınız",
            "Privacy, KVKK & Data Rights",
        ),
        _ => t(
            "Gizlilik ve KVKK Aydınlatması",
            "Privacy & KVKK Disclosure",
        ),
    };
    let wrap_chars = if compact { 38 } else { 66 };
    let title_lbl = Label::new(Some(title_str));
    title_lbl.add_css_class(if compact {
        "ai-consent-title-compact"
    } else {
        "ai-consent-title"
    });
    title_lbl.set_halign(Align::Start);
    title_lbl.set_wrap(true);
    title_lbl.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
    title_lbl.set_max_width_chars(if compact { 30 } else { 52 });
    title_lbl.set_xalign(0.0);
    title_col.append(&title_lbl);
    hdr.append(&title_col);

    let pills_box = GtkBox::new(Orientation::Horizontal, 6);
    pills_box.set_valign(Align::Start);
    let status_pill = Label::new(Some(match full_cfg.omnibar.ai_privacy_consent_scope {
        AiPrivacyConsentScope::LocalOnly if full_cfg.omnibar.has_valid_ai_consent() => {
            t("YEREL · 127.0.0.1", "LOCAL · 127.0.0.1")
        }
        AiPrivacyConsentScope::CloudAndLocal if full_cfg.omnibar.has_valid_ai_consent() => {
            t("BULUT + YEREL", "CLOUD + LOCAL")
        }
        _ => t("ONAY BEKLİYOR", "CONSENT NEEDED"),
    }));
    status_pill.add_css_class("ai-kvkk-status-pill");
    if full_cfg.omnibar.has_valid_ai_consent() {
        status_pill.add_css_class("ai-kvkk-status-pill-ok");
    }
    pills_box.append(&status_pill);

    let ver_pill = Label::new(Some(&format!("KVKK v{}", CURRENT_AI_PRIVACY_CONSENT_VERSION)));
    ver_pill.add_css_class("ai-consent-version-pill");
    pills_box.append(&ver_pill);
    hdr.append(&pills_box);
    let hdr_handle = WindowHandle::new();
    hdr_handle.set_child(Some(&hdr));
    card.append(&hdr_handle);

    let sub_str = match mode {
        ConsentGateMode::UpgradeToCloud => t(
            "Şu an Yalnızca Yerel (Ollama) gizlilik modundasınız. Bulut yapay zeka modellerini açmak için üçüncü taraf (yurt dışı) veri aktarımını açık rızanızla onaylayın.",
            "You are currently in Local-Only (Ollama) privacy mode. Explicitly consent to third-party off-device data transfer below to enable cloud AI models.",
        ),
        ConsentGateMode::ReadOnlyViewer => t(
            "Blaze AI Motion ve Circle to Search için geçerli gizlilik kapsamınızı, yerel veri boyutunuzu ve KVKK md. 11 haklarınızı buradan anında yönetebilirsiniz.",
            "Inspect your active privacy scope, local data footprint, and KVKK Art. 11 revocation/erasure controls for Blaze AI Motion and Circle to Search.",
        ),
        _ => t(
            "Blaze AI Motion'ı (yerel Ollama dahil) kullanmadan önce veri işleme kapsamınızı seçin. Telemetri sıfırdır; Circle to Search ise varsayılan olarak kapalı gelir.",
            "Choose your data handling scope before using Blaze AI Motion (including local Ollama). Telemetry is strictly zero, and Circle to Search stays disabled until you enable it.",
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

    // 2. Blaze Kinetic 3-Column Live Hardware Telemetry & Vault Spec Strip
    let data_bytes = personal_local_ai_data_bytes(&LocalMemoryStore::default_data_dir());
    let local_bytes_str = format!("{} · 0600", format_bytes_compact(data_bytes));
    let mp_status_str = if full_cfg.magic_pointer.enabled {
        t("Etkin (Ayarlarda)", "Enabled (Settings)")
    } else {
        t("Stok Kapalı", "Off by Default")
    };
    let spec_strip = GtkBox::new(Orientation::Horizontal, 10);
    spec_strip.add_css_class("ai-kvkk-spec-strip");
    let (c1, _) = build_spec_cell(t("TELEMETRİ", "TELEMETRY"), t("0 B · Sıfır İzleme", "0 B · Zero Tracking"));
    let d1 = GtkBox::new(Orientation::Vertical, 0);
    d1.add_css_class("ai-kvkk-spec-divider");
    let (c2, data_val_lbl) = build_spec_cell(t("YEREL KASA", "LOCAL VAULT"), &local_bytes_str);
    let d2 = GtkBox::new(Orientation::Vertical, 0);
    d2.add_css_class("ai-kvkk-spec-divider");
    let (c3, _) = build_spec_cell("CIRCLE TO SEARCH", mp_status_str);
    spec_strip.append(&c1);
    spec_strip.append(&d1);
    spec_strip.append(&c2);
    if !compact {
        spec_strip.append(&d2);
        spec_strip.append(&c3);
    }
    card.append(&spec_strip);

    // 3. Interactive Tactile Scope Selector Cards (Local-Only vs Cloud + Local)
    let initial_scope = match mode {
        ConsentGateMode::UpgradeToCloud => AiPrivacyConsentScope::CloudAndLocal,
        ConsentGateMode::ReadOnlyViewer => {
            if full_cfg.omnibar.has_valid_ai_consent() {
                full_cfg.omnibar.ai_privacy_consent_scope
            } else {
                AiPrivacyConsentScope::None
            }
        }
        _ => AiPrivacyConsentScope::LocalOnly,
    };
    let selected_scope = Rc::new(Cell::new(initial_scope));

    let scope_row = GtkBox::new(
        if compact {
            Orientation::Vertical
        } else {
            Orientation::Horizontal
        },
        8,
    );
    scope_row.set_homogeneous(!compact);

    let local_scope_btn = build_scope_choice_card(
        &["computer-symbolic", "security-high-symbolic"],
        t("Yalnızca Yerel (Ollama)", "Local-Only (Ollama)"),
        "127.0.0.1",
        t(
            "Veriler cihazdan çıkmaz. Bulut LLM, web araması ve bulut ses dökümü arka uçta engellenir.",
            "Zero off-device traffic. Cloud LLMs, web search, and cloud STT are hard-blocked in the backend.",
        ),
        compact,
    );
    let cloud_scope_btn = build_scope_choice_card(
        &["network-transmit-receive-symbolic", "globe-symbolic"],
        t("Bulut + Yerel AI", "Cloud + Local AI"),
        "KVKK MD. 9",
        t(
            "Gemini, OpenAI, Claude ve web araması etkinleşir; istekler seçtiğiniz sağlayıcıya iletilir.",
            "Enables Gemini, OpenAI, Claude, and web research; requests go directly to your chosen provider.",
        ),
        compact,
    );
    if mode == ConsentGateMode::UpgradeToCloud {
        local_scope_btn.set_sensitive(false);
    }
    scope_row.append(&local_scope_btn);
    scope_row.append(&cloud_scope_btn);
    card.append(&scope_row);

    // 4. Indexed 5-Clause KVKK Disclosure List
    let scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Automatic)
        .propagate_natural_width(false)
        .vexpand(true)
        .min_content_height(if compact { 125 } else { 175 })
        .max_content_height(if compact { 190 } else { 255 })
        .build();
    let sections_box = GtkBox::new(Orientation::Vertical, 7);
    sections_box.set_margin_end(4);
    let clause_tags = [
        t("01 · SIFIR TELEMETRİ", "01 · ZERO TELEMETRY"),
        t("02 · KVKK MD. 9 & 10", "02 · KVKK ART. 9 & 10"),
        t("03 · YEREL MOD", "03 · LOCAL MODE"),
        t("04 · HASSAS VERİ", "04 · SENSITIVE DATA"),
        t("05 · KVKK MD. 11", "05 · KVKK ART. 11"),
    ];
    for (idx, sec) in ai_privacy_notice_sections().into_iter().enumerate() {
        let s_card = GtkBox::new(Orientation::Vertical, 4);
        s_card.add_css_class("ai-consent-section");

        let s_hdr = GtkBox::new(Orientation::Horizontal, 8);
        s_hdr.set_valign(Align::Center);
        let num_lbl = Label::new(Some(clause_tags.get(idx).copied().unwrap_or("KVKK")));
        num_lbl.add_css_class("ai-kvkk-clause-num");
        num_lbl.set_valign(Align::Center);
        s_hdr.append(&num_lbl);

        let clean_title = sec
            .title
            .split_once(". ")
            .map(|(_, rest)| rest)
            .unwrap_or(sec.title);
        let st = Label::new(Some(clean_title));
        st.add_css_class("ai-consent-sec-title");
        st.set_halign(Align::Start);
        st.set_hexpand(true);
        st.set_wrap(true);
        st.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
        st.set_max_width_chars(if compact { 32 } else { 54 });
        st.set_xalign(0.0);
        s_hdr.append(&st);
        s_card.append(&s_hdr);

        let sb = Label::new(Some(sec.body));
        sb.add_css_class("ai-consent-sec-body");
        sb.set_halign(Align::Start);
        sb.set_wrap(true);
        sb.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
        sb.set_max_width_chars(wrap_chars);
        sb.set_xalign(0.0);
        s_card.append(&sb);
        sections_box.append(&s_card);
    }
    scroll.set_child(Some(&sections_box));
    card.append(&scroll);

    // 5. Inline Quick Privacy Controls (Local Memory & AI Cloud Web Research)
    let mem_pref = Rc::new(Cell::new(full_cfg.omnibar.ai_local_memory_enabled));
    let web_pref = Rc::new(Cell::new(full_cfg.omnibar.ai_web_research_enabled));
    let syncing_sw_web = Rc::new(Cell::new(false));
    let pending_upgrade: Rc<Cell<Option<AiPrivacyConsentScope>>> = Rc::new(Cell::new(None));
    let sw_web_opt: Option<Switch> = if !compact {
        let prefs_bar = GtkBox::new(Orientation::Horizontal, 14);
        prefs_bar.add_css_class("ai-kvkk-prefs-bar");

        let mem_box = GtkBox::new(Orientation::Horizontal, 8);
        mem_box.set_hexpand(true);
        let mem_txt = GtkBox::new(Orientation::Vertical, 0);
        mem_txt.set_hexpand(true);
        let ml = Label::new(Some(t("Yerel sohbet belleği", "Local chat memory")));
        ml.add_css_class("ai-kvkk-pref-lbl");
        ml.set_halign(Align::Start);
        let ms = Label::new(Some("~/.local/share/solarui/blazeai"));
        ms.add_css_class("ai-kvkk-pref-sub");
        ms.set_halign(Align::Start);
        mem_txt.append(&ml);
        mem_txt.append(&ms);
        let sw_mem = Switch::new();
        sw_mem.add_css_class("ai-kvkk-switch");
        sw_mem.set_valign(Align::Center);
        sw_mem.set_active(mem_pref.get());
        {
            let mp = mem_pref.clone();
            let is_manage = mode == ConsentGateMode::ReadOnlyViewer;
            let on_mut = on_mutated.clone();
            sw_mem.connect_active_notify(move |s| {
                let on = s.is_active();
                mp.set(on);
                if is_manage {
                    let _ = SolarConfig::update(|c| c.omnibar.ai_local_memory_enabled = on);
                    if let Some(ref cb) = on_mut {
                        cb();
                    }
                }
            });
        }
        mem_box.append(&mem_txt);
        mem_box.append(&sw_mem);

        let pdiv = GtkBox::new(Orientation::Vertical, 0);
        pdiv.add_css_class("ai-kvkk-spec-divider");

        let web_box = GtkBox::new(Orientation::Horizontal, 8);
        web_box.set_hexpand(true);
        let web_txt = GtkBox::new(Orientation::Vertical, 0);
        web_txt.set_hexpand(true);
        let wl = Label::new(Some(t("AI web araştırması", "AI web research")));
        wl.add_css_class("ai-kvkk-pref-lbl");
        wl.set_halign(Align::Start);
        let ws = Label::new(Some(t("Yalnızca Bulut kapsamında", "Cloud scope only")));
        ws.add_css_class("ai-kvkk-pref-sub");
        ws.set_halign(Align::Start);
        web_txt.append(&wl);
        web_txt.append(&ws);
        let sw_web = Switch::new();
        sw_web.add_css_class("ai-kvkk-switch");
        sw_web.set_valign(Align::Center);
        sw_web.set_active(
            web_pref.get() && initial_scope == AiPrivacyConsentScope::CloudAndLocal,
        );
        sw_web.set_sensitive(initial_scope == AiPrivacyConsentScope::CloudAndLocal);
        {
            let wp = web_pref.clone();
            let syncing_sw = syncing_sw_web.clone();
            let pu = pending_upgrade.clone();
            let is_manage = mode == ConsentGateMode::ReadOnlyViewer;
            let on_mut = on_mutated.clone();
            sw_web.connect_active_notify(move |s| {
                if syncing_sw.get() {
                    return;
                }
                let on = s.is_active();
                wp.set(on);
                if is_manage && pu.get().is_none() {
                    let _ = SolarConfig::update(|c| c.omnibar.ai_web_research_enabled = on);
                    if let Some(ref cb) = on_mut {
                        cb();
                    }
                }
            });
        }
        web_box.append(&web_txt);
        web_box.append(&sw_web);

        prefs_bar.append(&mem_box);
        prefs_bar.append(&pdiv);
        prefs_bar.append(&web_box);
        card.append(&prefs_bar);
        Some(sw_web)
    } else {
        None
    };

    let hairline = GtkBox::new(Orientation::Horizontal, 0);
    hairline.add_css_class("ai-kvkk-hairline");
    card.append(&hairline);

    // 6. ReadOnlyViewer / Interactive Rights Management Bar (KVKK Art. 9 & Art. 11 compliant)
    if mode == ConsentGateMode::ReadOnlyViewer {
        let status_lbl = Label::new(Some(&format_consent_status_line(&full_cfg.omnibar)));
        status_lbl.add_css_class("ai-consent-sub");
        status_lbl.set_halign(Align::Start);
        status_lbl.set_wrap(true);
        status_lbl.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
        status_lbl.set_max_width_chars(wrap_chars);
        status_lbl.set_xalign(0.0);
        card.append(&status_lbl);

        // Inline opt-in confirmation gate revealed whenever a scope change grants new consent
        // or upgrades to KVKK Art. 9 cross-border Cloud transfer (never 1-click!).
        let gate_box = GtkBox::new(Orientation::Vertical, 8);
        gate_box.add_css_class("ai-kvkk-check-box");
        gate_box.set_visible(false);

        let gate_chk = CheckButton::new();
        gate_chk.add_css_class("ai-consent-check");
        let gate_chk_lbl = Label::new(None);
        gate_chk_lbl.set_wrap(true);
        gate_chk_lbl.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
        gate_chk_lbl.set_max_width_chars(if compact { 36 } else { 60 });
        gate_chk_lbl.set_xalign(0.0);
        gate_chk_lbl.set_halign(Align::Start);
        gate_chk_lbl.set_hexpand(true);
        gate_chk.set_child(Some(&gate_chk_lbl));
        gate_box.append(&gate_chk);

        let gate_btns = GtkBox::new(Orientation::Horizontal, 8);
        gate_btns.set_halign(Align::End);
        let gate_cancel = Button::with_label(t("Vazgeç", "Cancel"));
        gate_cancel.add_css_class("ai-consent-cancel-btn");
        let gate_confirm = Button::with_label(t("Seçili Kapsamı Onayla", "Confirm Selected Scope"));
        gate_confirm.add_css_class("ai-consent-primary-btn");
        gate_confirm.set_sensitive(false);
        gate_btns.append(&gate_cancel);
        gate_btns.append(&gate_confirm);
        gate_box.append(&gate_btns);
        card.append(&gate_box);

        let foot = GtkBox::new(Orientation::Horizontal, 8);
        let btn_revoke = Button::with_label(t("Onayı Geri Çek", "Revoke Consent"));
        btn_revoke.add_css_class("ai-kvkk-danger-btn");
        btn_revoke.set_sensitive(full_cfg.omnibar.has_valid_ai_consent());

        let sync_manage_cards: Rc<dyn Fn(AiPrivacyConsentScope)> = {
            let lb = local_scope_btn.clone();
            let cb = cloud_scope_btn.clone();
            let sp = status_pill.clone();
            let sl = status_lbl.clone();
            let br = btn_revoke.clone();
            let sw_w = sw_web_opt.clone();
            let syncing_sw = syncing_sw_web.clone();
            let wp_sync = web_pref.clone();
            Rc::new(move |sc| {
                lb.remove_css_class("ai-kvkk-scope-active");
                cb.remove_css_class("ai-kvkk-scope-active");
                match sc {
                    AiPrivacyConsentScope::LocalOnly => lb.add_css_class("ai-kvkk-scope-active"),
                    AiPrivacyConsentScope::CloudAndLocal => cb.add_css_class("ai-kvkk-scope-active"),
                    AiPrivacyConsentScope::None => {}
                }
                let latest = SolarConfig::load().omnibar;
                if let Some(ref sw) = sw_w {
                    let allow_web = latest.allows_cloud_ai();
                    let desired = allow_web && latest.ai_web_research_enabled;
                    syncing_sw.set(true);
                    sw.set_sensitive(allow_web);
                    if sw.is_active() != desired {
                        sw.set_active(desired);
                    }
                    wp_sync.set(latest.ai_web_research_enabled);
                    syncing_sw.set(false);
                }
                sl.set_text(&format_consent_status_line(&latest));
                br.set_sensitive(latest.has_valid_ai_consent());
                match latest.ai_privacy_consent_scope {
                    AiPrivacyConsentScope::LocalOnly if latest.has_valid_ai_consent() => {
                        sp.set_text(t("YEREL · 127.0.0.1", "LOCAL · 127.0.0.1"));
                        sp.add_css_class("ai-kvkk-status-pill-ok");
                    }
                    AiPrivacyConsentScope::CloudAndLocal if latest.has_valid_ai_consent() => {
                        sp.set_text(t("BULUT + YEREL", "CLOUD + LOCAL"));
                        sp.add_css_class("ai-kvkk-status-pill-ok");
                    }
                    _ => {
                        sp.set_text(t("ONAY BEKLİYOR", "CONSENT NEEDED"));
                        sp.remove_css_class("ai-kvkk-status-pill-ok");
                    }
                }
            })
        };
        sync_manage_cards(initial_scope);

        {
            let gc = gate_confirm.clone();
            gate_chk.connect_toggled(move |chk| {
                gc.set_sensitive(chk.is_active());
            });
        }
        {
            let gb = gate_box.clone();
            let pu = pending_upgrade.clone();
            let gc = gate_chk.clone();
            let sc_c = selected_scope.clone();
            let sm = sync_manage_cards.clone();
            gate_cancel.connect_clicked(move |_| {
                pu.set(None);
                gc.set_active(false);
                gb.set_visible(false);
                sm(sc_c.get());
            });
        }
        {
            let pu = pending_upgrade.clone();
            let gb = gate_box.clone();
            let gc = gate_chk.clone();
            let sc_c = selected_scope.clone();
            let sm = sync_manage_cards.clone();
            let on_ok = on_accepted.clone();
            let on_mut = on_mutated.clone();
            let mp = mem_pref.clone();
            let wp = web_pref.clone();
            let sw_w = sw_web_opt.clone();
            gate_confirm.connect_clicked(move |_| {
                let Some(target) = pu.get() else {
                    return;
                };
                if !gc.is_active() {
                    return;
                }
                let chosen_web = sw_w.as_ref().map(|s| s.is_active()).unwrap_or(wp.get());
                if record_ai_privacy_consent_with_prefs(target, mp.get(), chosen_web).is_ok() {
                    sc_c.set(target);
                    pu.set(None);
                    gc.set_active(false);
                    gb.set_visible(false);
                    sm(target);
                    on_ok(target);
                    if let Some(ref cb) = on_mut {
                        cb();
                    }
                }
            });
        }

        let open_manage_gate: Rc<dyn Fn(AiPrivacyConsentScope)> = {
            let pu = pending_upgrade.clone();
            let gb = gate_box.clone();
            let gc = gate_chk.clone();
            let gcl = gate_chk_lbl.clone();
            let gbtn = gate_confirm.clone();
            let sw_w = sw_web_opt.clone();
            let syncing_sw = syncing_sw_web.clone();
            let wp = web_pref.clone();
            Rc::new(move |target| {
                pu.set(Some(target));
                gc.set_active(false);
                gbtn.set_sensitive(false);
                match target {
                    AiPrivacyConsentScope::CloudAndLocal => {
                        gcl.set_text(t(
                            "Aydınlatma metnini okudum; seçtiğim bulut yapay zeka sağlayıcısına (yurt dışı sunucular dahil) veri aktarımını açık rızamla onaylıyorum.",
                            "I have read this notice and explicitly consent to transmitting my AI requests to my selected third-party cloud provider.",
                        ));
                        gbtn.set_label(t("Bulut + Yerel AI'yı Onayla", "Accept Cloud + Local AI"));
                        gbtn.remove_css_class("ai-consent-local-btn");
                        gbtn.add_css_class("ai-consent-primary-btn");
                        if let Some(ref sw) = sw_w {
                            syncing_sw.set(true);
                            sw.set_sensitive(true);
                            sw.set_active(wp.get());
                            syncing_sw.set(false);
                        }
                    }
                    _ => {
                        gcl.set_text(t(
                            "KVKK/Gizlilik aydınlatmasını okudum; sıfır telemetri ve yerel kayıtla Yalnızca Yerel (Ollama) kapsamını onaylıyorum.",
                            "I have read the Privacy/KVKK notice and accept Local-Only (Ollama) mode with zero telemetry and local storage.",
                        ));
                        gbtn.set_label(t(
                            "Yalnızca Yerel Modu Onayla (Ollama)",
                            "Accept Local-Only Mode (Ollama)",
                        ));
                        gbtn.remove_css_class("ai-consent-primary-btn");
                        gbtn.add_css_class("ai-consent-local-btn");
                        if let Some(ref sw) = sw_w {
                            syncing_sw.set(true);
                            sw.set_active(false);
                            sw.set_sensitive(false);
                            syncing_sw.set(false);
                        }
                    }
                }
                gb.set_visible(true);
            })
        };

        {
            let sc_c = selected_scope.clone();
            let sm = sync_manage_cards.clone();
            let on_ok = on_accepted.clone();
            let on_mut = on_mutated.clone();
            let mp = mem_pref.clone();
            let og = open_manage_gate.clone();
            let gb = gate_box.clone();
            let pu = pending_upgrade.clone();
            local_scope_btn.connect_clicked(move |_| {
                let latest = SolarConfig::load().omnibar;
                if latest.has_valid_ai_consent()
                    && latest.ai_privacy_consent_scope == AiPrivacyConsentScope::LocalOnly
                {
                    pu.set(None);
                    gb.set_visible(false);
                    sm(AiPrivacyConsentScope::LocalOnly);
                    return;
                }
                if can_switch_scope_without_checkbox(&latest, AiPrivacyConsentScope::LocalOnly) {
                    if record_ai_privacy_consent_with_prefs(
                        AiPrivacyConsentScope::LocalOnly,
                        mp.get(),
                        false,
                    )
                    .is_ok()
                    {
                        sc_c.set(AiPrivacyConsentScope::LocalOnly);
                        pu.set(None);
                        gb.set_visible(false);
                        sm(AiPrivacyConsentScope::LocalOnly);
                        on_ok(AiPrivacyConsentScope::LocalOnly);
                        if let Some(ref cb) = on_mut {
                            cb();
                        }
                    }
                } else {
                    og(AiPrivacyConsentScope::LocalOnly);
                }
            });
        }
        {
            let og = open_manage_gate.clone();
            let gb = gate_box.clone();
            let pu = pending_upgrade.clone();
            cloud_scope_btn.connect_clicked(move |_| {
                let latest = SolarConfig::load().omnibar;
                if latest.has_valid_ai_consent()
                    && latest.ai_privacy_consent_scope == AiPrivacyConsentScope::CloudAndLocal
                {
                    pu.set(None);
                    gb.set_visible(false);
                    return;
                }
                og(AiPrivacyConsentScope::CloudAndLocal);
            });
        }

        {
            let sm = sync_manage_cards.clone();
            let on_mut = on_mutated.clone();
            let gb = gate_box.clone();
            let pu = pending_upgrade.clone();
            let sc_c = selected_scope.clone();
            btn_revoke.connect_clicked(move |_| {
                if revoke_ai_privacy_consent().is_ok() {
                    sc_c.set(AiPrivacyConsentScope::None);
                    pu.set(None);
                    gb.set_visible(false);
                    sm(AiPrivacyConsentScope::None);
                    if let Some(ref cb) = on_mut {
                        cb();
                    }
                }
            });
        }
        foot.append(&btn_revoke);

        let btn_wipe = Button::with_label(t("Yerel Verileri Sil", "Erase Local Data"));
        btn_wipe.add_css_class("ai-consent-cancel-btn");
        {
            let dv = data_val_lbl.clone();
            let sl = status_lbl.clone();
            let on_mut = on_mutated.clone();
            btn_wipe.connect_clicked(move |_| {
                match purge_all_local_ai_data(None, false) {
                    Ok(_) => {
                        let now_b = personal_local_ai_data_bytes(&LocalMemoryStore::default_data_dir());
                        dv.set_text(&format!("{} · 0600", format_bytes_compact(now_b)));
                        sl.set_text(t(
                            "Tüm yerel sohbet, hafıza ve beyin kayıtları temizlendi (indirilen modeller korundu).",
                            "All local chats, memory, and brain files erased (downloaded models preserved).",
                        ));
                        if let Some(ref cb) = on_mut {
                            cb();
                        }
                    }
                    Err(err) => sl.set_text(&err),
                }
            });
        }
        foot.append(&btn_wipe);

        let spacer = GtkBox::new(Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        foot.append(&spacer);

        if let Some(cancel_cb) = on_cancel {
            let close_btn = Button::with_label(t("Kapat", "Close"));
            close_btn.add_css_class("ai-consent-local-btn");
            close_btn.connect_clicked(move |_| cancel_cb());
            foot.append(&close_btn);
        }
        card.append(&foot);
        return card;
    }

    // 7. Explicit Unchecked Opt-In Checkbox + Dynamic Scope-Aware Primary Action Bar
    let chk_wrap = GtkBox::new(Orientation::Horizontal, 0);
    chk_wrap.add_css_class("ai-kvkk-check-box");

    let chk_accept = CheckButton::new();
    chk_accept.add_css_class("ai-consent-check");
    let chk_lbl = Label::new(None);
    chk_lbl.set_wrap(true);
    chk_lbl.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
    chk_lbl.set_max_width_chars(if compact { 36 } else { 62 });
    chk_lbl.set_xalign(0.0);
    chk_lbl.set_halign(Align::Start);
    chk_lbl.set_hexpand(true);
    chk_accept.set_child(Some(&chk_lbl));
    chk_wrap.append(&chk_accept);
    card.append(&chk_wrap);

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

    let confirm_btn = Button::new();
    confirm_btn.add_css_class("ai-consent-primary-btn");
    confirm_btn.set_sensitive(false);

    let sync_scope_ui: Rc<dyn Fn(AiPrivacyConsentScope)> = {
        let lb = local_scope_btn.clone();
        let cb = cloud_scope_btn.clone();
        let cl = chk_lbl.clone();
        let btn = confirm_btn.clone();
        let sw_w = sw_web_opt.clone();
        let syncing_sw = syncing_sw_web.clone();
        let wp_sync = web_pref.clone();
        Rc::new(move |sc| {
            lb.remove_css_class("ai-kvkk-scope-active");
            cb.remove_css_class("ai-kvkk-scope-active");
            match sc {
                AiPrivacyConsentScope::CloudAndLocal => {
                    cb.add_css_class("ai-kvkk-scope-active");
                    cl.set_text(t(
                        "KVKK/Gizlilik aydınlatmasını okudum; yerel kayıt, yapay zeka çıktılarını doğrulama sorumluluğu ve seçtiğim bulut sağlayıcıya (yurt dışı dahil) veri aktarımını açık rızamla onaylıyorum.",
                        "I have read the Privacy/KVKK notice and explicitly consent to local storage, AI verification responsibility, and data transfer to my chosen cloud provider.",
                    ));
                    btn.set_label(t("Bulut + Yerel AI'yı Onayla", "Accept Cloud + Local AI"));
                    btn.remove_css_class("ai-consent-local-btn");
                    btn.add_css_class("ai-consent-primary-btn");
                    if let Some(ref sw) = sw_w {
                        syncing_sw.set(true);
                        sw.set_sensitive(true);
                        sw.set_active(wp_sync.get());
                        syncing_sw.set(false);
                    }
                }
                _ => {
                    lb.add_css_class("ai-kvkk-scope-active");
                    cl.set_text(t(
                        "KVKK/Gizlilik aydınlatmasını okudum; sıfır telemetri, yerel kayıt ve yapay zeka çıktılarını doğrulama sorumluluğuyla Yalnızca Yerel (Ollama) kapsamını onaylıyorum.",
                        "I have read the Privacy/KVKK notice and accept Local-Only (Ollama) mode with zero telemetry, local storage, and AI output verification responsibility.",
                    ));
                    btn.set_label(t(
                        "Yalnızca Yerel Modu Onayla (Ollama)",
                        "Accept Local-Only Mode (Ollama)",
                    ));
                    btn.remove_css_class("ai-consent-primary-btn");
                    btn.add_css_class("ai-consent-local-btn");
                    if let Some(ref sw) = sw_w {
                        syncing_sw.set(true);
                        sw.set_active(false);
                        sw.set_sensitive(false);
                        syncing_sw.set(false);
                    }
                }
            }
        })
    };
    sync_scope_ui(initial_scope);

    {
        let sc = selected_scope.clone();
        let sync = sync_scope_ui.clone();
        let chk = chk_accept.clone();
        local_scope_btn.connect_clicked(move |_| {
            if sc.get() != AiPrivacyConsentScope::LocalOnly {
                chk.set_active(false);
            }
            sc.set(AiPrivacyConsentScope::LocalOnly);
            sync(AiPrivacyConsentScope::LocalOnly);
        });
    }
    {
        let sc = selected_scope.clone();
        let sync = sync_scope_ui.clone();
        let chk = chk_accept.clone();
        cloud_scope_btn.connect_clicked(move |_| {
            if sc.get() != AiPrivacyConsentScope::CloudAndLocal {
                chk.set_active(false);
            }
            sc.set(AiPrivacyConsentScope::CloudAndLocal);
            sync(AiPrivacyConsentScope::CloudAndLocal);
        });
    }
    {
        let cb = confirm_btn.clone();
        chk_accept.connect_toggled(move |chk| {
            cb.set_sensitive(chk.is_active());
        });
    }
    {
        let sc = selected_scope.clone();
        let mp = mem_pref.clone();
        let wp = web_pref.clone();
        let sw_w = sw_web_opt.clone();
        let on_ok = on_accepted.clone();
        confirm_btn.connect_clicked(move |_| {
            let chosen = sc.get();
            let chosen_web = sw_w.as_ref().map(|s| s.is_active()).unwrap_or(wp.get());
            if record_ai_privacy_consent_with_prefs(chosen, mp.get(), chosen_web).is_ok() {
                on_ok(chosen);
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
    actions.append(&confirm_btn);
    card.append(&actions);

    card
}

/// Opens a standalone Blaze Kinetic modal window showing the full KVKK/Privacy notice
/// (initial consent, Cloud upgrade, or active rights/data management).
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
        .default_width(720)
        .default_height(640)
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
    let keep_open_on_manage = mode == ConsentGateMode::ReadOnlyViewer;
    let on_accepted: Rc<dyn Fn(AiPrivacyConsentScope)> = Rc::new(move |_| {
        if let Some(ref cb) = on_ch_ok {
            cb();
        }
        if !keep_open_on_manage {
            if let Some(w) = mw_ok.upgrade() {
                w.close();
            }
        }
    });

    let mw_cancel = modal.downgrade();
    let on_cancel: Rc<dyn Fn()> = Rc::new(move || {
        if let Some(w) = mw_cancel.upgrade() {
            w.close();
        }
    });

    if let Some(ref on_ch_close) = on_changed {
        let cb = on_ch_close.clone();
        modal.connect_close_request(move |_| {
            cb();
            glib::Propagation::Proceed
        });
    }

    let wrap = GtkBox::new(Orientation::Vertical, 0);
    wrap.set_margin_top(12);
    wrap.set_margin_bottom(12);
    wrap.set_margin_start(12);
    wrap.set_margin_end(12);
    wrap.append(&build_ai_consent_gate_panel_inner(
        mode,
        on_accepted,
        Some(on_cancel),
        on_changed,
    ));
    modal.set_child(Some(&wrap));
    modal.present();
}

/// Launches the Blaze Kinetic KVKK modal as a standalone GTK4 application window
/// (`solar-shell ai-privacy-dialog [--mode full|upgrade|manage]`).
pub fn launch_ai_privacy_dialog_standalone(mode: ConsentGateMode) {
    let cfg = SolarConfig::load();
    solar_common::set_active_ui_lang(solar_common::UiLang::resolve(cfg.ui_language));
    let _ = gtk4::init();
    let app = gtk4::Application::builder()
        .application_id("tr.com.blazeos.AiPrivacyDialog")
        .flags(gtk4::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(move |app| {
        attach_shared_privacy_css();
        let win = gtk4::ApplicationWindow::builder()
            .application(app)
            .title(t(
                "Blaze AI · Gizlilik ve KVKK Aydınlatması",
                "Blaze AI · Privacy & KVKK Notice",
            ))
            .decorated(false)
            .default_width(720)
            .default_height(640)
            .resizable(true)
            .build();
        win.add_css_class("ai-consent-shell");

        let key_ctl = EventControllerKey::new();
        let w_esc = win.downgrade();
        key_ctl.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                if let Some(w) = w_esc.upgrade() {
                    w.close();
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        win.add_controller(key_ctl);

        let w_ok = win.downgrade();
        let keep_open = mode == ConsentGateMode::ReadOnlyViewer;
        let on_accepted: Rc<dyn Fn(AiPrivacyConsentScope)> = Rc::new(move |_| {
            if !keep_open {
                if let Some(w) = w_ok.upgrade() {
                    w.close();
                }
            }
        });
        let w_cancel = win.downgrade();
        let on_cancel: Rc<dyn Fn()> = Rc::new(move || {
            if let Some(w) = w_cancel.upgrade() {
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
        win.set_child(Some(&wrap));
        win.present();
    });
    app.run_with_args::<&str>(&[]);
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

    #[test]
    fn blaze_kinetic_kvkk_css_is_zero_blue_monochrome_and_theme_aware() {
        let mut dark = BlazeAppearanceConfig::default();
        dark.preset = BlazeThemePreset::AntigravityObsidian;
        let dark_css = generate_ai_privacy_kinetic_css(&dark);
        assert!(dark_css.contains("#060606"), "Kinetic dark canvas must be pure neutral #060606");
        assert!(dark_css.contains("#e02626"), "Kinetic dark accent must default to Blaze Ember #e02626");
        assert!(!dark_css.contains("rgba(15, 19, 28"), "Legacy dark-navy shell must be gone");
        assert!(!dark_css.contains("rgba(30, 41, 59"), "Legacy slate card must be gone");
        assert!(dark_css.contains("ai-kvkk-scope-card"));
        assert!(dark_css.contains("ai-kvkk-spec-strip"));

        let mut light = BlazeAppearanceConfig::default();
        light.preset = BlazeThemePreset::PorcelainLight;
        let light_css = generate_ai_privacy_kinetic_css(&light);
        assert!(light_css.contains("#f0f0f0"), "Kinetic light canvas must be #f0f0f0");
        assert!(light_css.contains("#ffffff"), "Kinetic light cards must be pure #ffffff");
        assert!(light_css.contains("#d71921"), "Kinetic light accent must track Blaze Ember #d71921");

        assert_eq!(format_bytes_compact(0), "0 B");
        assert_eq!(format_bytes_compact(512), "512 B");
        assert_eq!(format_bytes_compact(2048), "2.0 KB");
        assert_eq!(format_bytes_compact(3 * 1024 * 1024), "3.0 MB");
    }

    #[test]
    fn kvkk_prefs_wire_ai_web_research_without_clobbering_omnibar_search_and_enforce_opt_in_gate() {
        let mut cfg = OmnibarConfig::default();
        cfg.enable_web_search = true;
        cfg.ai_web_research_enabled = true;

        // From None -> neither LocalOnly nor CloudAndLocal can bypass explicit checkbox
        assert!(!can_switch_scope_without_checkbox(&cfg, AiPrivacyConsentScope::LocalOnly));
        assert!(!can_switch_scope_without_checkbox(&cfg, AiPrivacyConsentScope::CloudAndLocal));

        // Applying LocalOnly disables AI web research while preserving Omnibar launcher web search
        apply_ai_privacy_consent_with_prefs(
            &mut cfg,
            AiPrivacyConsentScope::LocalOnly,
            "2027-01-01T13:00:00Z",
            false,
            true,
        );
        assert_eq!(cfg.ai_privacy_consent_scope, AiPrivacyConsentScope::LocalOnly);
        assert!(!cfg.ai_local_memory_enabled);
        assert!(!cfg.ai_web_research_enabled, "LocalOnly must hard-disable AI web research");
        assert!(cfg.enable_web_search, "Non-AI Omnibar launcher web search must stay untouched");

        // Upgrading LocalOnly -> CloudAndLocal MUST require explicit KVKK Art. 9 checkbox
        assert!(!can_switch_scope_without_checkbox(&cfg, AiPrivacyConsentScope::CloudAndLocal));

        // CloudAndLocal honors ai_web_research_enabled opt-out without touching enable_web_search
        apply_ai_privacy_consent_with_prefs(
            &mut cfg,
            AiPrivacyConsentScope::CloudAndLocal,
            "2027-01-01T13:05:00Z",
            true,
            false,
        );
        assert!(cfg.allows_cloud_ai());
        assert!(cfg.ai_local_memory_enabled);
        assert!(!cfg.ai_web_research_enabled);
        assert!(cfg.enable_web_search);

        // Downgrading CloudAndLocal -> LocalOnly is the ONLY 1-click transition allowed
        assert!(can_switch_scope_without_checkbox(&cfg, AiPrivacyConsentScope::LocalOnly));
    }
}
