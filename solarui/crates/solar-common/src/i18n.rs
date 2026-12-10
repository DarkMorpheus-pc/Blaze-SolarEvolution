use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU8, Ordering};

/// User-selected UI language preference persisted in `SolarConfig`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum UiLanguagePref {
    /// Follow system locale (`LC_ALL` / `LC_MESSAGES` / `LANG`).
    #[default]
    Auto,
    /// Force Turkish (`tr`).
    Tr,
    /// Force English (`en`).
    En,
}

impl UiLanguagePref {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Tr => "tr",
            Self::En => "en",
        }
    }

    pub fn from_str_loose(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "tr" | "tr_tr" | "turkish" | "türkçe" | "turkce" => Self::Tr,
            "en" | "en_us" | "en_gb" | "english" | "ingilizce" => Self::En,
            _ => Self::Auto,
        }
    }
}

/// Resolved active UI language (`Tr` or `En`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiLang {
    Tr,
    En,
}

const LANG_UNSET: u8 = 0;
const LANG_TR: u8 = 1;
const LANG_EN: u8 = 2;

static ACTIVE_LANG: AtomicU8 = AtomicU8::new(LANG_UNSET);

impl UiLang {
    /// Detect language solely from environment variables (`SOLARUI_LANG`, then `LC_ALL`/`LC_MESSAGES`/`LANG`).
    pub fn detect_from_env() -> Self {
        if let Ok(explicit) = std::env::var("SOLARUI_LANG") {
            let lower = explicit.trim().to_ascii_lowercase();
            if lower.starts_with("tr") {
                return Self::Tr;
            }
            if lower.starts_with("en") {
                return Self::En;
            }
        }
        Self::detect_locale_env_only()
    }

    fn detect_locale_env_only() -> Self {
        for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(v) = std::env::var(var) {
                let lower = v.trim().to_ascii_lowercase();
                if lower.is_empty() || lower == "c" || lower == "c.utf-8" || lower == "c.utf8" || lower == "posix" {
                    continue;
                }
                if lower.starts_with("tr") {
                    return Self::Tr;
                }
                return Self::En;
            }
        }
        // Preserve Turkish default when no locale env var is present (e.g. headless unit tests).
        Self::Tr
    }

    /// Resolve active language from explicit env override -> `SolarConfig.ui_language` -> system locale.
    pub fn resolve(pref: UiLanguagePref) -> Self {
        if let Ok(explicit) = std::env::var("SOLARUI_LANG") {
            let lower = explicit.trim().to_ascii_lowercase();
            if lower.starts_with("tr") {
                return Self::Tr;
            }
            if lower.starts_with("en") {
                return Self::En;
            }
        }
        match pref {
            UiLanguagePref::Tr => Self::Tr,
            UiLanguagePref::En => Self::En,
            UiLanguagePref::Auto => Self::detect_locale_env_only(),
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Tr => "tr",
            Self::En => "en",
        }
    }

    pub fn is_en(self) -> bool {
        matches!(self, Self::En)
    }

    pub fn is_tr(self) -> bool {
        matches!(self, Self::Tr)
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::Tr => Self::En,
            Self::En => Self::Tr,
        }
    }

    #[inline]
    pub fn pick<'a>(self, tr: &'a str, en: &'a str) -> &'a str {
        match self {
            Self::Tr => tr,
            Self::En => en,
        }
    }
}

fn to_code(lang: UiLang) -> u8 {
    match lang {
        UiLang::Tr => LANG_TR,
        UiLang::En => LANG_EN,
    }
}

/// Returns the active resolved UI language (cached atomically; initialized from `SolarConfig` + env).
#[inline]
pub fn ui_lang() -> UiLang {
    match ACTIVE_LANG.load(Ordering::Acquire) {
        LANG_TR => UiLang::Tr,
        LANG_EN => UiLang::En,
        _ => {
            let pref = crate::SolarConfig::load().ui_language;
            let resolved = UiLang::resolve(pref);
            match ACTIVE_LANG.compare_exchange(
                LANG_UNSET,
                to_code(resolved),
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => resolved,
                Err(LANG_EN) => UiLang::En,
                Err(LANG_TR) => UiLang::Tr,
                Err(_) => resolved,
            }
        }
    }
}

/// Re-reads `SolarConfig` and environment variables to refresh the cached active UI language.
pub fn refresh_ui_lang() -> UiLang {
    let pref = crate::SolarConfig::load().ui_language;
    let resolved = UiLang::resolve(pref);
    ACTIVE_LANG.store(to_code(resolved), Ordering::Release);
    resolved
}

/// Updates the active in-process UI language immediately (without touching disk).
pub fn set_active_ui_lang(lang: UiLang) {
    ACTIVE_LANG.store(to_code(lang), Ordering::Release);
}

/// Persists the chosen `UiLanguagePref` into `SolarConfig` and immediately updates the active language.
pub fn save_ui_language_pref(pref: UiLanguagePref) -> std::io::Result<UiLang> {
    crate::SolarConfig::update(|cfg| {
        cfg.ui_language = pref;
    })?;
    let resolved = UiLang::resolve(pref);
    ACTIVE_LANG.store(to_code(resolved), Ordering::Release);
    Ok(resolved)
}

/// Concise bilingual string picker backed by the active `ui_lang()`.
#[inline]
pub fn t<'a>(tr: &'a str, en: &'a str) -> &'a str {
    ui_lang().pick(tr, en)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_lang_pref_parses_and_resolves_cleanly() {
        assert_eq!(UiLanguagePref::from_str_loose("en"), UiLanguagePref::En);
        assert_eq!(UiLanguagePref::from_str_loose("en_US.UTF-8"), UiLanguagePref::Auto);
        assert_eq!(UiLanguagePref::from_str_loose("English"), UiLanguagePref::En);
        assert_eq!(UiLanguagePref::from_str_loose("Türkçe"), UiLanguagePref::Tr);
        assert_eq!(UiLanguagePref::from_str_loose("auto"), UiLanguagePref::Auto);
        assert_eq!(UiLang::Tr.pick("Merhaba", "Hello"), "Merhaba");
        assert_eq!(UiLang::En.pick("Merhaba", "Hello"), "Hello");
        assert_eq!(UiLang::Tr.toggle(), UiLang::En);
        assert_eq!(UiLang::En.toggle(), UiLang::Tr);
    }

    #[test]
    fn active_ui_lang_switches_dynamically() {
        let prev = ui_lang();
        set_active_ui_lang(UiLang::En);
        assert_eq!(t("Ayarlar", "Settings"), "Settings");
        assert!(ui_lang().is_en());
        set_active_ui_lang(UiLang::Tr);
        assert_eq!(t("Ayarlar", "Settings"), "Ayarlar");
        assert!(ui_lang().is_tr());
        set_active_ui_lang(prev);
    }
}
