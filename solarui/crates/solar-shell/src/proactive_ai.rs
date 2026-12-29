//! Context-Aware Proactive AI Startup Greeting Engine (`proactive_ai.rs`).
//!
//! Strictly opt-in (`cfg.omnibar.proactive_ai.enabled`, default `false`).
//! Respects KVKK local AI consent, live ISO suppression, local quiet hours, and
//! cooldown limits via a deterministic `ProactiveGate`. Creates a standalone
//! background `LocalMemoryStore` session and shows a clickable D-Bus notification
//! (`Open Chat` -> `blaze-ai-motion --session <id>`, `Mute` -> disables proactive_ai).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::{Local, Timelike};
use serde::{Deserialize, Serialize};
use solar_common::config::{CompanionCharacter, OmnibarConfig, ProactiveAiConfig};
use solar_common::i18n::t;
use solar_common::SolarConfig;

use crate::ai_digest::{blazeos_state_dir, send_dbus_notification};
use crate::blazeai::{
    read_private_file, write_private_atomic, ChatMessage, LocalMemoryStore,
};
use crate::brain_store::BrainStore;
use crate::character_brain::CharacterBrainStore;
use crate::sysdebug::redact_sensitive_diagnostics;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProactiveDecision {
    Allow,
    SkipDisabled,
    SkipLiveIso,
    SkipNoConsent,
    SkipQuietHours,
    SkipCooldown { remaining_secs: u64 },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProactiveState {
    #[serde(default)]
    pub last_sent_unix: Option<u64>,
    #[serde(default)]
    pub last_session_id: String,
    #[serde(default)]
    pub last_character: String,
}

#[derive(Debug, Clone)]
pub struct ProactiveOutcome {
    pub session_id: String,
    pub character: String,
    pub message: String,
    pub action_taken: String,
}

pub fn proactive_state_path() -> PathBuf {
    blazeos_state_dir().join("proactive_ai_state.json")
}

pub fn load_proactive_state_from(path: &Path) -> ProactiveState {
    read_private_file(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<ProactiveState>(&raw).ok())
        .unwrap_or_default()
}

pub fn save_proactive_state_to(path: &Path, state: &ProactiveState) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(state).map_err(|e| format!("encode proactive state: {e}"))?;
    write_private_atomic(path, &bytes).map_err(|e| format!("write proactive state: {e}"))
}

pub fn is_in_quiet_hours(local_hour: u8, start: u8, end: u8) -> bool {
    let h = local_hour % 24;
    let s = start.min(23);
    let e = end.min(23);
    if s == e {
        return false;
    }
    if s > e {
        // Wraps across midnight, e.g. 23..8 -> 23, 0, 1, ..., 7
        h >= s || h < e
    } else {
        // Daytime or same-night window, e.g. 1..6 -> 1, 2, 3, 4, 5
        h >= s && h < e
    }
}

/// Pure, deterministic gate evaluated before preparing or displaying any proactive greeting.
pub fn evaluate_gate(
    cfg: &ProactiveAiConfig,
    allows_local_ai: bool,
    is_live_iso: bool,
    local_hour: u8,
    now_unix: u64,
    last_sent_unix: Option<u64>,
) -> ProactiveDecision {
    if !cfg.enabled {
        return ProactiveDecision::SkipDisabled;
    }
    if is_live_iso {
        return ProactiveDecision::SkipLiveIso;
    }
    if !allows_local_ai {
        return ProactiveDecision::SkipNoConsent;
    }
    if is_in_quiet_hours(
        local_hour,
        cfg.effective_quiet_start_hour(),
        cfg.effective_quiet_end_hour(),
    ) {
        return ProactiveDecision::SkipQuietHours;
    }
    if let Some(prev) = last_sent_unix {
        let cooldown_secs = (cfg.effective_min_cooldown_hours() as u64) * 3600;
        let elapsed = now_unix.saturating_sub(prev);
        if elapsed < cooldown_secs {
            return ProactiveDecision::SkipCooldown {
                remaining_secs: cooldown_secs - elapsed,
            };
        }
    }
    ProactiveDecision::Allow
}

#[derive(Debug, Clone, Default)]
pub struct MemoryContextSignals {
    pub has_dev_context: bool,
    pub topic_hint: Option<String>,
}

pub fn extract_memory_signals(snippets: &[String]) -> MemoryContextSignals {
    let mut signals = MemoryContextSignals::default();
    let dev_keywords = [
        "rust", "cargo", "git", "python", "kotlin", "docker", "podman", "rpm", "debug", "kod",
        "code", "compiler", "systemctl", "kernel", "niri",
    ];
    for raw in snippets {
        let clean = redact_sensitive_diagnostics(raw);
        let lower = clean.to_ascii_lowercase();
        if dev_keywords.iter().any(|kw| lower.contains(kw)) {
            signals.has_dev_context = true;
            if signals.topic_hint.is_none() {
                let first_line = clean.lines().next().unwrap_or("").trim();
                if !first_line.is_empty() {
                    signals.topic_hint = Some(first_line.chars().take(72).collect());
                }
            }
        }
    }
    signals
}

pub fn collect_redacted_memory_snippets(cfg: &OmnibarConfig) -> Vec<String> {
    let mut snippets = Vec::new();
    let mem = LocalMemoryStore::load(false);
    for fact in mem.memory_facts.iter().take(12) {
        snippets.push(redact_sensitive_diagnostics(&fact.text));
    }
    for meta in mem.session_index.sessions.iter().take(6) {
        if !meta.title.trim().is_empty() {
            snippets.push(redact_sensitive_diagnostics(&meta.title));
        }
    }
    let brain = BrainStore::open_default();
    for b in brain.read_memory_bullets().into_iter().take(10) {
        snippets.push(redact_sensitive_diagnostics(&b));
    }
    let char_brain = CharacterBrainStore::open_default();
    let slug = CharacterBrainStore::character_slug(cfg);
    for (k, v) in char_brain.read_growth_entries(&slug).into_iter().take(8) {
        snippets.push(redact_sensitive_diagnostics(&format!("{k}: {v}")));
    }
    snippets
}

/// Composes a character-appropriate startup check-in using verified memory context (never fabricated).
pub fn compose_proactive_greeting(
    cfg: &OmnibarConfig,
    signals: &MemoryContextSignals,
) -> String {
    let name = cfg.effective_companion_name();
    let humor = cfg.proactive_ai.humor_enabled;

    let body = if signals.has_dev_context && humor {
        match cfg.active_character() {
            Some(CompanionCharacter::Stolas) => t(
                "Selamlar! Bugün için bir planın var mı? Kodlarda hata çıkarsa sinirlenip `sudo rm -rf` çekmeye çalışma, önce bana sor.",
                "Greetings! Got a plan for today? If the build yells at you, don't reach for `sudo rm -rf` — ask me first.",
            )
            .to_string(),
            Some(CompanionCharacter::Koz) => t(
                "Köz hazır. Derleyicide kırmızı satır görürsen klavyeyi ısırmadan önce logu buraya at, birlikte sökelim.",
                "Köz ready. If the compiler throws red lines, drop the log here before smashing the keyboard.",
            )
            .to_string(),
            Some(CompanionCharacter::Persephone) => t(
                "Hoş geldin! Bugün hangi projeyi ayağa kaldırıyoruz? Terminalde kritik bir komut çalıştırmadan önce bana danışmayı unutma.",
                "Welcome back! What are we building today? Sanity-check risky terminal commands with me first.",
            )
            .to_string(),
            Some(CompanionCharacter::Solar) => t(
                "Derin bir nefes al, kodlar aceleye gelmez. Bugünkü hedefine sakin adımlarla ilerleyelim; takıldığın yerde yanındayım.",
                "Take a calm breath—good code never rushes. Let's move through today's goal step by step; I'm right here.",
            )
            .to_string(),
            Some(CompanionCharacter::Kivilcim) => t(
                "Kıvılcım hazır. Hata çıktısını veya dosyayı doğrudan at, bekletmeden çözelim.",
                "Kıvılcım ready. Drop the error log or file path directly and let's fix it fast.",
            )
            .to_string(),
            Some(CompanionCharacter::Sis) => t(
                "Sis yayında! Bugün derleyiciyle şakalaşacak mıyız yoksa doğrudan üretime mi çıkıyoruz? Anlat bakalım!",
                "Sis online! Are we trading jokes with the compiler today or shipping straight to prod? Hit me!",
            )
            .to_string(),
            None => t(
                "Hoş geldin! Bugün ne üzerinde çalışıyoruz? Yardım gerekirse buradayım.",
                "Welcome back! What are we working on today? I'm here whenever you need a hand.",
            )
            .to_string(),
        }
    } else {
        match cfg.active_character() {
            Some(CompanionCharacter::Stolas) => t(
                "Selamlar! Bugün bir planın var mı? Bir şeye ihtiyacın olursa tek tıkla buradayım.",
                "Greetings! Have plans for today? Whenever you need a hand, I'm one click away.",
            )
            .to_string(),
            Some(CompanionCharacter::Koz) => t(
                "Selam! Sistem sakin görünüyor. Bugünkü hedefin ne? Başlamaya hazırım.",
                "Hey! System looks steady. What's on today's agenda? Ready whenever you are.",
            )
            .to_string(),
            Some(CompanionCharacter::Persephone) => t(
                "Merhaba! Keyfin nasıl? Sohbet etmek ya da birlikte bir işe koyulmak istersen buradayım.",
                "Hey there! How are you doing? Here whenever you want to chat or tackle something together.",
            )
            .to_string(),
            Some(CompanionCharacter::Solar) => t(
                "Merhaba, günün huzurlu geçsin. Sakin bir odak ya da moral desteği aradığında buradayım.",
                "Hello—wishing you a peaceful day. Whenever you need steady focus or encouragement, I'm here.",
            )
            .to_string(),
            Some(CompanionCharacter::Kivilcim) => t(
                "Hazırım. Ne yapıyoruz? Kısa söyle, hızlıca halledelim.",
                "Ready. What's the task? Keep it brief and let's get it done.",
            )
            .to_string(),
            Some(CompanionCharacter::Sis) => t(
                "Selam! Ortam biraz fazla ciddi duruyor, iki espriyle güne enerji katalım mı?",
                "Hey! Things look a bit too serious around here—ready to add some humor to the day?",
            )
            .to_string(),
            None => t(
                "Merhaba! Bugün sana nasıl yardımcı olabilirim?",
                "Hello! What would you like to tackle today?",
            )
            .to_string(),
        }
    };

    if let Some(topic) = &signals.topic_hint {
        format!(
            "{name}: {body}\n\n({}: {})",
            t("Son odak", "Recent context"),
            redact_sensitive_diagnostics(topic)
        )
    } else {
        format!("{name}: {body}")
    }
}

fn send_interactive_proactive_notification(
    title: &str,
    body: &str,
    session_id: &str,
    nonblocking: bool,
) -> String {
    send_dbus_notification(title, body, Some(session_id), true, 45, nonblocking)
}

pub fn run_proactive_once(manual_test: bool) -> Result<ProactiveOutcome, String> {
    let cfg = SolarConfig::load();
    if !cfg.omnibar.allows_local_ai() {
        return Err(t(
            "KVKK Yerel Yapay Zeka onayı kapalı; proaktif mesaj gönderilemez.",
            "KVKK Local AI consent is disabled; cannot send proactive greeting.",
        )
        .to_string());
    }

    let now_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let state = load_proactive_state_from(&proactive_state_path());

    if !manual_test {
        let local_hour = Local::now().hour() as u8;
        let is_live = SolarConfig::is_live_iso_boot();
        match evaluate_gate(
            &cfg.omnibar.proactive_ai,
            cfg.omnibar.allows_local_ai(),
            is_live,
            local_hour,
            now_unix,
            state.last_sent_unix,
        ) {
            ProactiveDecision::Allow => {}
            other => {
                return Err(format!("ProactiveGate skipped: {other:?}"));
            }
        }
    }

    let char_brain = CharacterBrainStore::open_default();
    let _ = char_brain.ensure_character_seeded(
        &CharacterBrainStore::character_slug(&cfg.omnibar),
        &cfg.omnibar.effective_companion_name(),
    );
    let snippets = collect_redacted_memory_snippets(&cfg.omnibar);
    let signals = extract_memory_signals(&snippets);
    let message = compose_proactive_greeting(&cfg.omnibar, &signals);
    let character = cfg.omnibar.effective_companion_name();
    let title = format!("Blaze AI Motion · {character}");
    let session_id = format!("proactive-{now_unix}");

    let mut mem = LocalMemoryStore::load(cfg.omnibar.ai_persist_chat);
    let chat_msg = ChatMessage::new_assistant_note(
        &character,
        cfg.omnibar.active_character(),
        "proactive-ai",
        message.clone(),
    );
    let saved_sid = mem
        .create_background_session(&session_id, &title, &character, chat_msg)
        .unwrap_or_else(|_| session_id.clone());

    let _ = save_proactive_state_to(
        &proactive_state_path(),
        &ProactiveState {
            last_sent_unix: Some(now_unix),
            last_session_id: saved_sid.clone(),
            last_character: character.clone(),
        },
    );

    let action_taken =
        send_interactive_proactive_notification(&title, &message, &saved_sid, manual_test);

    Ok(ProactiveOutcome {
        session_id: saved_sid,
        character,
        message,
        action_taken,
    })
}

pub fn run_proactive_startup_cli(args: &[String]) -> Result<(), String> {
    let manual_now = args.iter().any(|a| a == "--now" || a == "--test");
    if !manual_now {
        let cfg = SolarConfig::load();
        if !cfg.omnibar.proactive_ai.enabled || !cfg.omnibar.allows_local_ai() {
            return Ok(());
        }
        let delay = cfg.omnibar.proactive_ai.effective_delay_secs();
        std::thread::sleep(Duration::from_secs(delay as u64));
    }

    match run_proactive_once(manual_now) {
        Ok(out) => {
            println!(
                "Proactive greeting ready (character={}, session={}, action={}): {}",
                out.character, out.session_id, out.action_taken, out.message
            );
            Ok(())
        }
        Err(msg) if !manual_now && msg.starts_with("ProactiveGate skipped:") => Ok(()),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proactive_gate_enforces_disabled_live_consent_quiet_hours_and_cooldown() {
        let mut cfg = ProactiveAiConfig::default();
        assert_eq!(
            evaluate_gate(&cfg, true, false, 14, 10_000, None),
            ProactiveDecision::SkipDisabled
        );

        cfg.enabled = true;
        assert_eq!(
            evaluate_gate(&cfg, true, true, 14, 10_000, None),
            ProactiveDecision::SkipLiveIso
        );
        assert_eq!(
            evaluate_gate(&cfg, false, false, 14, 10_000, None),
            ProactiveDecision::SkipNoConsent
        );

        // Midnight-wrapping quiet window (23..8)
        assert_eq!(
            evaluate_gate(&cfg, true, false, 23, 10_000, None),
            ProactiveDecision::SkipQuietHours
        );
        assert_eq!(
            evaluate_gate(&cfg, true, false, 3, 10_000, None),
            ProactiveDecision::SkipQuietHours
        );
        assert_eq!(
            evaluate_gate(&cfg, true, false, 8, 10_000, None),
            ProactiveDecision::Allow
        );

        // Same-day quiet window (1..6)
        let daytime_cfg = ProactiveAiConfig {
            enabled: true,
            delay_secs: 20,
            quiet_start_hour: 1,
            quiet_end_hour: 6,
            min_cooldown_hours: 6,
            humor_enabled: true,
        };
        assert_eq!(
            evaluate_gate(&daytime_cfg, true, false, 2, 10_000, None),
            ProactiveDecision::SkipQuietHours
        );
        assert_eq!(
            evaluate_gate(&daytime_cfg, true, false, 12, 10_000, None),
            ProactiveDecision::Allow
        );

        // Cooldown window (6 hours = 21600s)
        assert_eq!(
            evaluate_gate(&cfg, true, false, 14, 25_000, Some(20_000)),
            ProactiveDecision::SkipCooldown {
                remaining_secs: 16_600
            }
        );
        assert_eq!(
            evaluate_gate(&cfg, true, false, 14, 42_000, Some(20_000)),
            ProactiveDecision::Allow
        );
    }

    #[test]
    fn memory_signal_redacts_secrets_and_selects_character_voice() {
        let snippets = vec![
            "Working on rust cargo build with token ghp_secret1234567890abcdef1234567890".to_string(),
        ];
        let signals = extract_memory_signals(&snippets);
        assert!(signals.has_dev_context);
        let topic = signals.topic_hint.as_deref().unwrap_or("");
        assert!(!topic.contains("ghp_secret"));
        assert!(topic.contains("REDACTED"));

        let mut cfg = OmnibarConfig::default();
        cfg.companion_name = "Stolas".into();
        cfg.proactive_ai.humor_enabled = true;
        let msg = compose_proactive_greeting(&cfg, &signals);
        assert!(msg.contains("Stolas"));
        assert!(msg.contains("sudo rm -rf"));

        let mut cfg_k = OmnibarConfig::default();
        cfg_k.companion_name = "Köz".into();
        cfg_k.proactive_ai.humor_enabled = false;
        let msg_k = compose_proactive_greeting(&cfg_k, &MemoryContextSignals::default());
        assert!(msg_k.contains("Köz"));
        assert!(!msg_k.contains("sudo rm -rf"));

        let mut seen = std::collections::HashSet::new();
        for ch in CompanionCharacter::ALL {
            let mut c = OmnibarConfig::default();
            c.apply_character_preset(ch);
            c.proactive_ai.humor_enabled = false;
            let greeting = compose_proactive_greeting(&c, &MemoryContextSignals::default());
            let body = greeting.split_once(": ").map(|(_, b)| b).unwrap_or(&greeting);
            assert!(seen.insert(body.to_string()), "duplicate greeting for {ch:?}: {greeting}");
        }
    }

    #[test]
    fn proactive_state_persists_with_0600() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!(
            "blaze-proactive-test-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("proactive_ai_state.json");
        save_proactive_state_to(
            &path,
            &ProactiveState {
                last_sent_unix: Some(1_797_123_456),
                last_session_id: "proactive-1".into(),
                last_character: "Stolas".into(),
            },
        )
        .unwrap();
        let loaded = load_proactive_state_from(&path);
        assert_eq!(loaded.last_sent_unix, Some(1_797_123_456));
        assert_eq!(loaded.last_session_id, "proactive-1");
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
