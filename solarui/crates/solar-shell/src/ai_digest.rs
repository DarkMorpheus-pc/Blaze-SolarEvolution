//! Periodic Read-Only AI Digest Engine (`ai_digest.rs`).
//!
//! Collects read-only summaries from user-opted sources (Gmail REST / notification filter,
//! Calendar `.ics` feeds or Google Calendar REST, LinkedIn notifications), redacts secrets
//! via `sysdebug::redact_sensitive_diagnostics`, synthesizes a compact character digest,
//! stores a standalone session in `LocalMemoryStore` without clobbering active chats,
//! notifies the desktop, and pushes encrypted `FireBondMessage::AiDigest` payloads to
//! paired mobile devices via `blaze-firebond`.

use std::fs;
use std::io::Write;
use std::net::{TcpStream, ToSocketAddrs};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use blaze_firebond::protocol::{trust_store_path, AiDigestItem, FireBondMessage, TrustStore};
use blaze_firebond::relay::{
    push_message_to_peer, DeliverOutcome, DigestDeliveryLog, DigestLogEntry, FireBondAppConfig,
};
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use solar_common::config::{BlazeAiProvider, OmnibarConfig};
use solar_common::i18n::t;
use solar_common::SolarConfig;

use crate::blazeai::{
    read_private_file, send_chat_completion_with_session, write_private_atomic, BlazeAiSecrets,
    ChatCompletionOutcome, ChatMessage, LocalMemoryStore, MemoryFact,
};
use crate::mcp_vault::McpVault;
use crate::sysdebug::redact_sensitive_diagnostics;

const MAX_DIGEST_HISTORY: usize = 50;
const CALENDAR_HORIZON_HOURS: i64 = 48;
const MAX_ICS_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarEventItem {
    pub summary: String,
    pub starts_rfc3339: String,
    pub location: String,
    pub is_all_day: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DigestHistoryEntry {
    pub digest_id: String,
    pub session_id: String,
    pub generated_at_rfc3339: String,
    pub generated_at_unix: u64,
    pub character: String,
    pub title: String,
    pub summary: String,
    pub item_count: usize,
    pub items: Vec<AiDigestItem>,
    pub firebond_outcomes: Vec<DeliverOutcome>,
    #[serde(default)]
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DigestState {
    #[serde(default)]
    pub last_run_unix: u64,
    #[serde(default)]
    pub last_digest_id: String,
    #[serde(default)]
    pub last_status: String,
}

#[derive(Debug, Clone)]
pub struct DigestRunOutcome {
    pub entry: DigestHistoryEntry,
    pub desktop_notified: bool,
}

pub fn blazeos_state_dir() -> PathBuf {
    if let Ok(explicit) = std::env::var("BLAZEOS_STATE_DIR") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(xdg_state) = std::env::var("XDG_STATE_HOME") {
        let trimmed = xdg_state.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("blazeos");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let trimmed = home.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join(".local/state/blazeos");
        }
    }
    PathBuf::from("/tmp/blazeos-state")
}

pub fn digest_state_path() -> PathBuf {
    blazeos_state_dir().join("ai_digest_state.json")
}

pub fn digest_history_path() -> PathBuf {
    blazeos_state_dir().join("ai_digest_history.json")
}

pub fn load_digest_state_from(path: &Path) -> DigestState {
    read_private_file(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<DigestState>(&raw).ok())
        .unwrap_or_default()
}

pub fn save_digest_state_to(path: &Path, state: &DigestState) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(state).map_err(|e| format!("encode state failed: {e}"))?;
    write_private_atomic(path, &bytes).map_err(|e| format!("write digest state failed: {e}"))
}

pub fn load_digest_history_from(path: &Path) -> Vec<DigestHistoryEntry> {
    read_private_file(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<DigestHistoryEntry>>(&raw).ok())
        .unwrap_or_default()
}

pub fn load_digest_history() -> Vec<DigestHistoryEntry> {
    load_digest_history_from(&digest_history_path())
}

pub fn append_digest_history_to(path: &Path, entry: DigestHistoryEntry) -> Result<(), String> {
    let mut history = load_digest_history_from(path);
    history.retain(|e| e.digest_id != entry.digest_id);
    history.insert(0, entry);
    history.truncate(MAX_DIGEST_HISTORY);
    let bytes =
        serde_json::to_vec_pretty(&history).map_err(|e| format!("encode history failed: {e}"))?;
    write_private_atomic(path, &bytes).map_err(|e| format!("write digest history failed: {e}"))
}

/// Validates outbound `.ics` / API URLs strictly: HTTPS everywhere, or exact loopback HTTP only for local tests.
pub fn validate_outbound_feed_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Empty feed URL".to_string());
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || c == '"' || c == '\\' || c.is_whitespace())
    {
        return Err("Feed URL contains invalid control or quote characters".to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("https://") {
        let rest = &trimmed["https://".len()..];
        let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        if authority.is_empty() || authority.contains('@') {
            return Err("HTTPS URL missing valid authority".to_string());
        }
        let host = authority
            .split(':')
            .next()
            .unwrap_or("")
            .trim_matches(['[', ']'])
            .to_ascii_lowercase();
        if matches!(host.as_str(), "localhost" | "0.0.0.0" | "::1")
            || host.starts_with("127.")
            || host.starts_with("169.254.")
            || host.starts_with("10.")
            || host.starts_with("192.168.")
        {
            return Err("HTTPS feed URL must not target loopback or link-local/private hosts".to_string());
        }
        return Ok(trimmed.to_string());
    }
    if lower.starts_with("http://") && solar_common::config::is_loopback_http_url(trimmed) {
        return Ok(trimmed.to_string());
    }
    Err("Only https:// URLs (or exact loopback http:// for local tests) are permitted".to_string())
}

fn curl_quote_value(s: &str) -> Result<String, String> {
    if s.chars().any(|c| c.is_control()) {
        return Err("Value contains invalid control characters".to_string());
    }
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            _ => out.push(ch),
        }
    }
    out.push('"');
    Ok(out)
}

fn fetch_url_with_auth_stdin(url: &str, bearer_token: Option<&str>) -> Result<String, String> {
    let clean_url = validate_outbound_feed_url(url)?;
    let quoted_url = curl_quote_value(&clean_url)?;

    let mut config_script = format!("url = {}\n", quoted_url);
    if let Some(tok) = bearer_token.map(str::trim).filter(|t| !t.is_empty()) {
        if tok.chars().any(|c| c.is_control() || c == '\\' || c == '"') {
            return Err("Token contains invalid control, backslash, or quote characters".to_string());
        }
        let quoted_hdr = curl_quote_value(&format!("Authorization: Bearer {tok}"))?;
        config_script.push_str(&format!("header = {}\n", quoted_hdr));
    }

    let mut child = Command::new("curl")
        .args(["-fsSL", "--max-time", "15", "--connect-timeout", "6", "--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to spawn curl: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(config_script.as_bytes())
            .map_err(|e| format!("Failed to write curl config to stdin: {e}"))?;
    }

    let output = child
        .wait_with_output()
        .map_err(|e| format!("curl wait failed: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("HTTP request failed: {}", redact_sensitive_diagnostics(stderr.trim())));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

fn unfold_ics_lines(ics_text: &str) -> Vec<String> {
    let normalized = ics_text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = Vec::new();
    for raw_line in normalized.split('\n') {
        if (raw_line.starts_with(' ') || raw_line.starts_with('\t')) && !lines.is_empty() {
            if let Some(last) = lines.last_mut() {
                last.push_str(&raw_line[1..]);
            }
        } else {
            lines.push(raw_line.to_string());
        }
    }
    lines
}

fn unescape_ics_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') | Some('N') => out.push(' '),
                Some('\\') => out.push('\\'),
                Some(',') => out.push(','),
                Some(';') => out.push(';'),
                Some(other) => {
                    out.push(other);
                }
                None => break,
            }
        } else {
            out.push(c);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_ics_dtstart(value: &str) -> Option<(DateTime<Utc>, bool)> {
    let trimmed = value.trim();
    if trimmed.len() == 8 && trimmed.bytes().all(|b| b.is_ascii_digit()) {
        let d = NaiveDate::parse_from_str(trimmed, "%Y%m%d").ok()?;
        let dt = d.and_hms_opt(0, 0, 0)?;
        return Some((Utc.from_utc_datetime(&dt), true));
    }
    if trimmed.ends_with('Z') && trimmed.len() >= 16 {
        let core = trimmed.trim_end_matches('Z');
        let dt = NaiveDateTime::parse_from_str(core, "%Y%m%dT%H%M%S").ok()?;
        return Some((Utc.from_utc_datetime(&dt), false));
    }
    if trimmed.len() >= 15 {
        let dt = NaiveDateTime::parse_from_str(&trimmed[..15], "%Y%m%dT%H%M%S").ok()?;
        let local_dt = Local
            .from_local_datetime(&dt)
            .single()
            .or_else(|| Local.from_local_datetime(&dt).earliest())?;
        return Some((local_dt.with_timezone(&Utc), false));
    }
    None
}

/// Pure-Rust RFC 5545 `.ics` VEVENT parser supporting folded lines, UTC/local times, and horizon filtering.
pub fn parse_ics_events(
    ics_text: &str,
    now_utc: DateTime<Utc>,
    horizon_hours: i64,
) -> Vec<CalendarEventItem> {
    let window_start = now_utc - chrono::Duration::hours(1);
    let window_end = now_utc + chrono::Duration::hours(horizon_hours.max(1));

    let mut events: Vec<(DateTime<Utc>, CalendarEventItem)> = Vec::new();
    let mut in_event = false;
    let mut cur_summary = String::new();
    let mut cur_location = String::new();
    let mut cur_start: Option<(DateTime<Utc>, bool)> = None;

    for line in unfold_ics_lines(ics_text) {
        let upper = line.trim();
        if upper.eq_ignore_ascii_case("BEGIN:VEVENT") {
            in_event = true;
            cur_summary.clear();
            cur_location.clear();
            cur_start = None;
            continue;
        }
        if upper.eq_ignore_ascii_case("END:VEVENT") {
            if in_event {
                if let Some((dt, all_day)) = cur_start.take() {
                    if dt >= window_start && dt <= window_end {
                        let summary = if cur_summary.is_empty() {
                            "(Untitled event)".to_string()
                        } else {
                            cur_summary.clone()
                        };
                        events.push((
                            dt,
                            CalendarEventItem {
                                summary,
                                starts_rfc3339: dt.to_rfc3339(),
                                location: cur_location.clone(),
                                is_all_day: all_day,
                            },
                        ));
                    }
                }
            }
            in_event = false;
            continue;
        }
        if !in_event {
            continue;
        }
        let Some((key_raw, val_raw)) = upper.split_once(':') else {
            continue;
        };
        let key_name = key_raw.split(';').next().unwrap_or("").trim();
        if key_name.eq_ignore_ascii_case("SUMMARY") {
            cur_summary = unescape_ics_text(val_raw);
        } else if key_name.eq_ignore_ascii_case("LOCATION") {
            cur_location = unescape_ics_text(val_raw);
        } else if key_name.eq_ignore_ascii_case("DTSTART") {
            cur_start = parse_ics_dtstart(val_raw);
        }
    }

    events.sort_by_key(|(dt, _)| *dt);
    events.into_iter().map(|(_, item)| item).collect()
}

fn header_value(payload: &serde_json::Value, name: &str) -> String {
    payload
        .get("payload")
        .and_then(|p| p.get("headers"))
        .and_then(|h| h.as_array())
        .and_then(|arr| {
            arr.iter().find(|item| {
                item.get("name")
                    .and_then(|n| n.as_str())
                    .map(|n| n.eq_ignore_ascii_case(name))
                    .unwrap_or(false)
            })
        })
        .and_then(|item| item.get("value"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn collect_gmail_query(
    token: &str,
    query: &str,
    source_label: &str,
    max_results: usize,
) -> Result<Vec<AiDigestItem>, String> {
    let encoded_q: String = query
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b':' => {
                (b as char).to_string()
            }
            b' ' => "+".to_string(),
            other => format!("%{:02X}", other),
        })
        .collect();
    let list_url = format!(
        "https://gmail.googleapis.com/gmail/v1/users/me/messages?maxResults={}&q={}",
        max_results.clamp(1, 15),
        encoded_q
    );
    let raw = fetch_url_with_auth_stdin(&list_url, Some(token))?;
    let val: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid Gmail JSON: {e}"))?;
    let Some(msgs) = val.get("messages").and_then(|m| m.as_array()) else {
        return Ok(Vec::new());
    };

    let mut items = Vec::new();
    for m in msgs.iter().take(max_results.clamp(1, 15)) {
        let Some(id) = m.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        if !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
            continue;
        }
        let msg_url = format!(
            "https://gmail.googleapis.com/gmail/v1/users/me/messages/{id}?format=metadata&metadataHeaders=Subject&metadataHeaders=From&metadataHeaders=Date"
        );
        if let Ok(msg_raw) = fetch_url_with_auth_stdin(&msg_url, Some(token)) {
            if let Ok(msg_val) = serde_json::from_str::<serde_json::Value>(&msg_raw) {
                let subject = header_value(&msg_val, "Subject");
                let from = header_value(&msg_val, "From");
                let date = header_value(&msg_val, "Date");
                let snippet = msg_val
                    .get("snippet")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                let title = if subject.is_empty() {
                    "(Konu yok / No Subject)".to_string()
                } else {
                    subject
                };
                let detail = if from.is_empty() {
                    snippet.to_string()
                } else if snippet.is_empty() {
                    from
                } else {
                    format!("{from} — {snippet}")
                };
                items.push(AiDigestItem {
                    source: source_label.to_string(),
                    title: redact_sensitive_diagnostics(&title),
                    detail: redact_sensitive_diagnostics(&detail),
                    timestamp: date,
                    priority: "normal".to_string(),
                });
            }
        }
    }
    Ok(items)
}

fn collect_calendar_items(
    cfg: &OmnibarConfig,
    vault: &McpVault,
) -> (Vec<AiDigestItem>, Option<String>) {
    let mut items = Vec::new();
    let ics_url = cfg.ai_digest.calendar_ics_url.trim();
    if !ics_url.is_empty() {
        match fetch_url_with_auth_stdin(ics_url, None) {
            Ok(ics_raw) => {
                let parsed = parse_ics_events(&ics_raw, Utc::now(), CALENDAR_HORIZON_HOURS);
                for ev in parsed.into_iter().take(10) {
                    items.push(AiDigestItem {
                        source: "calendar".to_string(),
                        title: redact_sensitive_diagnostics(&ev.summary),
                        detail: redact_sensitive_diagnostics(&ev.location),
                        timestamp: ev.starts_rfc3339,
                        priority: "normal".to_string(),
                    });
                }
                return (items, None);
            }
            Err(e) => return (items, Some(format!("Calendar .ics: {e}"))),
        }
    }

    if let Ok(Some(tok)) = vault.load_token("gcal_caldav") {
        let now_iso = Utc::now().to_rfc3339();
        let max_iso = (Utc::now() + chrono::Duration::hours(CALENDAR_HORIZON_HOURS)).to_rfc3339();
        let url = format!(
            "https://www.googleapis.com/calendar/v3/calendars/primary/events?maxResults=10&singleEvents=true&orderBy=startTime&timeMin={}&timeMax={}",
            now_iso.replace('+', "%2B"),
            max_iso.replace('+', "%2B"),
        );
        match fetch_url_with_auth_stdin(&url, Some(&tok.access_token)) {
            Ok(raw) => {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                    if let Some(arr) = val.get("items").and_then(|v| v.as_array()) {
                        for ev in arr {
                            let summary = ev
                                .get("summary")
                                .and_then(|v| v.as_str())
                                .unwrap_or("(Event)")
                                .to_string();
                            let location = ev
                                .get("location")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string();
                            let start = ev
                                .get("start")
                                .and_then(|s| s.get("dateTime").or_else(|| s.get("date")))
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string();
                            items.push(AiDigestItem {
                                source: "calendar".to_string(),
                                title: redact_sensitive_diagnostics(&summary),
                                detail: redact_sensitive_diagnostics(&location),
                                timestamp: start,
                                priority: "normal".to_string(),
                            });
                        }
                    }
                }
                return (items, None);
            }
            Err(e) => return (items, Some(format!("Google Calendar API: {e}"))),
        }
    }

    (
        items,
        Some(
            t(
                "Takvim etkinleştirildi ama .ics URL veya Google Calendar OAuth belirteci ayarlanmadı.",
                "Calendar enabled, but no .ics URL or Google Calendar OAuth token is configured.",
            )
            .to_string(),
        ),
    )
}

fn parse_endpoint_host_port(raw_url: &str, default_port: u16) -> Option<(String, u16)> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (scheme_port, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (443u16, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (80u16, r)
    } else {
        (default_port, trimmed)
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    if let Some(after_bracket) = authority.strip_prefix('[') {
        let (host, tail) = after_bracket.split_once(']')?;
        let port = if let Some(p_str) = tail.strip_prefix(':') {
            p_str.parse::<u16>().ok()?
        } else {
            scheme_port
        };
        return Some((host.to_string(), port));
    }
    if let Some((host, p_str)) = authority.rsplit_once(':') {
        if let Ok(port) = p_str.parse::<u16>() {
            return Some((host.to_string(), port));
        }
    }
    Some((authority.to_string(), scheme_port))
}

fn ai_endpoint_is_reachable(cfg: &OmnibarConfig) -> bool {
    let base_url = cfg.effective_ai_base_url();
    let is_local_provider = matches!(
        cfg.ai_provider,
        BlazeAiProvider::Ollama | BlazeAiProvider::OpenAiCompatible
    );
    if !is_local_provider {
        return true;
    }
    let default_port = if cfg.ai_provider == BlazeAiProvider::Ollama {
        11434
    } else {
        443
    };
    let Some((host, port)) = parse_endpoint_host_port(&base_url, default_port) else {
        return false;
    };
    if cfg.ai_provider == BlazeAiProvider::OpenAiCompatible
        && !matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1")
    {
        return true;
    }
    let Ok(addrs) = (host.as_str(), port).to_socket_addrs() else {
        return false;
    };
    for addr in addrs {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(250)).is_ok() {
            return true;
        }
    }
    false
}

fn format_deterministic_digest(items: &[AiDigestItem], character_name: &str, notes: &[String]) -> String {
    if items.is_empty() {
        let base = t(
            "Yeni ileti veya yaklaşan etkinlik bulunmadı.",
            "No new messages or upcoming events found.",
        )
        .to_string();
        if notes.is_empty() {
            return format!("[{character_name}] {base}");
        }
        return format!("[{character_name}] {base}\n\n• {}", notes.join("\n• "));
    }

    let mut lines = vec![format!(
        "[{character_name}] {} ({} {}):",
        t("Periyodik Bağlı Hesap Özeti", "Periodic Connected Accounts Digest"),
        items.len(),
        t("öğe", "items")
    )];
    for item in items.iter().take(12) {
        let src_badge = match item.source.as_str() {
            "gmail" => "Gmail",
            "calendar" => "Takvim/Calendar",
            "linkedin" => "LinkedIn",
            other => other,
        };
        if item.detail.is_empty() {
            lines.push(format!("• [{src_badge}] {}", item.title));
        } else {
            let truncated: String = item.detail.chars().take(140).collect();
            lines.push(format!("• [{src_badge}] {} — {}", item.title, truncated));
        }
    }
    if !notes.is_empty() {
        lines.push(String::new());
        for note in notes {
            lines.push(format!("• {note}"));
        }
    }
    lines.join("\n")
}

fn synthesize_digest_summary(
    cfg: &OmnibarConfig,
    items: &[AiDigestItem],
    notes: &[String],
) -> String {
    let character_name = cfg.effective_companion_name();
    let baseline = format_deterministic_digest(items, &character_name, notes);
    if items.is_empty() || !cfg.allows_local_ai() || !ai_endpoint_is_reachable(cfg) {
        return redact_sensitive_diagnostics(&baseline);
    }

    let prompt = format!(
        "Summarize these redacted read-only account items concisely in the active user language in max 6 bullet points. Never invent events.\n\n{}",
        baseline
    );
    let secrets = BlazeAiSecrets::load();
    let facts: Vec<MemoryFact> = Vec::new();
    match send_chat_completion_with_session(
        cfg,
        &secrets,
        &facts,
        &[],
        &prompt,
        &[],
        false,
        "ai-digest",
        None,
    ) {
        Ok(ChatCompletionOutcome::Reply { cleaned_text, .. })
            if !cleaned_text.trim().is_empty() =>
        {
            redact_sensitive_diagnostics(cleaned_text.trim())
        }
        _ => redact_sensitive_diagnostics(&baseline),
    }
}

pub(crate) fn send_dbus_notification(
    title: &str,
    body: &str,
    session_id: Option<&str>,
    allow_mute: bool,
    watch_secs: u64,
    nonblocking: bool,
) -> String {
    let title_owned = title.to_string();
    let body_owned = body.chars().take(280).collect::<String>();
    let sess = session_id.map(str::to_string);

    let run_worker = move || -> String {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return "rt-error".to_string();
        };
        rt.block_on(async move {
            let Ok(conn) = zbus::Connection::session().await else {
                let ok = Command::new("notify-send")
                    .args(["-a", "Blaze AI Motion", "--", &title_owned, &body_owned])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                return if ok { "notify-send" } else { "notify-failed" }.to_string();
            };

            let open_label = t("Sohbeti Aç", "Open Chat");
            let mute_label = t("Sustur", "Mute");
            let mut actions: Vec<&str> = Vec::new();
            if sess.is_some() {
                actions.push("open");
                actions.push(open_label);
            }
            if allow_mute {
                actions.push("mute");
                actions.push(mute_label);
            }
            let hints: std::collections::HashMap<&str, zbus::zvariant::Value<'_>> =
                std::collections::HashMap::new();
            let reply = conn
                .call_method(
                    Some("org.freedesktop.Notifications"),
                    "/org/freedesktop/Notifications",
                    Some("org.freedesktop.Notifications"),
                    "Notify",
                    &(
                        "Blaze AI Motion",
                        0u32,
                        "blaze-ai-motion",
                        title_owned.as_str(),
                        body_owned.as_str(),
                        actions,
                        hints,
                        if allow_mute { 12_000i32 } else { 9000i32 },
                    ),
                )
                .await;

            let Ok(msg) = reply else {
                return "notify-failed".to_string();
            };
            let Ok(nid) = msg.body().deserialize::<u32>() else {
                return "sent".to_string();
            };
            if watch_secs == 0 || (sess.is_none() && !allow_mute) {
                return "sent".to_string();
            }

            if let Ok(proxy) = zbus::Proxy::new(
                &conn,
                "org.freedesktop.Notifications",
                "/org/freedesktop/Notifications",
                "org.freedesktop.Notifications",
            )
            .await
            {
                if let Ok(mut stream) = proxy.receive_signal("ActionInvoked").await {
                    use zbus::export::futures_core::Stream;
                    let deadline = tokio::time::sleep(Duration::from_secs(watch_secs));
                    tokio::pin!(deadline);
                    loop {
                        tokio::select! {
                            _ = &mut deadline => return "sent-timeout".to_string(),
                            res = std::future::poll_fn(|cx| std::pin::Pin::new(&mut stream).poll_next(cx)) => {
                                let Some(sig) = res else { break };
                                if let Ok((sig_id, action_key)) = sig.body().deserialize::<(u32, String)>() {
                                    if sig_id != nid {
                                        continue;
                                    }
                                    if action_key == "open" {
                                        if let Some(ref sid) = sess {
                                            let _ = Command::new("solar-shell")
                                                .args(["ai-motion", "--session", sid])
                                                .stdin(Stdio::null())
                                                .stdout(Stdio::null())
                                                .stderr(Stdio::null())
                                                .spawn();
                                        }
                                        return "action-open".to_string();
                                    } else if allow_mute && action_key == "mute" {
                                        let _ = SolarConfig::update(|c| c.omnibar.proactive_ai.enabled = false);
                                        return "action-mute".to_string();
                                    }
                                }
                            }
                        }
                    }
                }
            }
            "sent".to_string()
        })
    };

    if nonblocking {
        std::thread::spawn(move || {
            let _ = run_worker();
        });
        "sent-async".to_string()
    } else {
        run_worker()
    }
}

pub(crate) fn send_desktop_notification_nonblocking(
    title: &str,
    body: &str,
    session_id: Option<&str>,
) -> bool {
    let status = send_dbus_notification(title, body, session_id, false, 45, true);
    status != "notify-failed" && status != "rt-error"
}

fn push_digest_to_firebond_peers(
    cfg: &OmnibarConfig,
    digest_id: &str,
    character: &str,
    title: &str,
    summary: &str,
    items: &[AiDigestItem],
    generated_at_rfc3339: &str,
) -> Vec<DeliverOutcome> {
    let store_path = trust_store_path();
    if !store_path.exists() {
        return Vec::new();
    }
    let host = fs::read_to_string("/etc/hostname")
        .unwrap_or_else(|_| "blazeos".to_string())
        .trim()
        .to_string();
    let Ok(store) = TrustStore::load_or_create_at(&store_path, &host) else {
        return Vec::new();
    };
    let fb_cfg = FireBondAppConfig::load();
    let target_filter = cfg.ai_digest.target_firebond_peer_id.trim();

    let peers: Vec<_> = store
        .peers
        .values()
        .filter(|p| !p.revoked && (target_filter.is_empty() || p.peer_id == target_filter))
        .cloned()
        .collect();
    if peers.is_empty() {
        return Vec::new();
    }

    let msg = FireBondMessage::AiDigest {
        digest_id: digest_id.to_string(),
        character: character.to_string(),
        title: title.to_string(),
        summary: summary.to_string(),
        items: items.to_vec(),
        generated_at_rfc3339: generated_at_rfc3339.to_string(),
        unread: true,
    };

    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return Vec::new();
    };

    let mut outcomes = Vec::new();
    let mut delivery_log = DigestDeliveryLog::load();
    for peer in peers {
        let out = rt.block_on(push_message_to_peer(&store, &peer, &msg, &fb_cfg));
        let _ = delivery_log.append_and_save(DigestLogEntry {
            digest_id: digest_id.to_string(),
            peer_id: out.peer_id.clone(),
            peer_name: out.peer_name.clone(),
            character: character.to_string(),
            title: title.to_string(),
            summary: summary.to_string(),
            items: items.to_vec(),
            generated_at_rfc3339: generated_at_rfc3339.to_string(),
            delivered_at_rfc3339: Utc::now().to_rfc3339(),
            route: if out.delivered {
                out.route.clone()
            } else {
                format!("Failed ({})", out.route)
            },
            direction: "outbound".to_string(),
        });
        outcomes.push(out);
    }
    outcomes
}

/// Runs one periodic digest collection, synthesis, background session creation, desktop notice,
/// and FireBond encrypted phone delivery cycle. Strictly honors the KVKK local AI consent gate.
pub fn run_digest_once(cfg: &SolarConfig, manual_trigger: bool) -> Result<DigestRunOutcome, String> {
    if !cfg.omnibar.allows_local_ai() {
        return Err(t(
            "KVKK Yerel Yapay Zeka onayı kapalı; AI Özet çalıştırılamaz.",
            "KVKK Local AI consent is disabled; cannot run AI Digest.",
        )
        .to_string());
    }
    if !manual_trigger && !cfg.omnibar.ai_digest.enabled {
        return Err("AI Digest is disabled in configuration".to_string());
    }

    let now_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let generated_at_rfc3339 = Local::now().to_rfc3339();
    let digest_id = format!("digest-{now_unix}");
    let character = cfg.omnibar.effective_companion_name();

    let vault = McpVault::open_default();
    let mut items: Vec<AiDigestItem> = Vec::new();
    let mut notes: Vec<String> = Vec::new();

    if cfg.omnibar.ai_digest.gmail_enabled {
        if let Ok(Some(tok)) = vault.load_token("gmail") {
            match collect_gmail_query(&tok.access_token, "newer_than:1d", "gmail", 8) {
                Ok(mut gmail_items) => items.append(&mut gmail_items),
                Err(e) => notes.push(format!("Gmail: {e}")),
            }
        } else {
            notes.push(
                t(
                    "Gmail seçili ancak Eklentiler/Kasa içinde 'gmail' OAuth belirteci bulunamadı.",
                    "Gmail enabled, but no 'gmail' OAuth token is saved in Plugins/Vault.",
                )
                .to_string(),
            );
        }
    }

    if cfg.omnibar.ai_digest.calendar_enabled {
        let (mut cal_items, cal_note) = collect_calendar_items(&cfg.omnibar, &vault);
        items.append(&mut cal_items);
        if let Some(n) = cal_note {
            notes.push(n);
        }
    }

    if cfg.omnibar.ai_digest.linkedin_enabled {
        if let Ok(Some(tok)) = vault.load_token("gmail") {
            match collect_gmail_query(&tok.access_token, "from:linkedin.com newer_than:1d", "linkedin", 6) {
                Ok(mut li_items) => items.append(&mut li_items),
                Err(e) => notes.push(format!("LinkedIn filter: {e}")),
            }
        } else if let Ok(Some(li_tok)) = vault.load_token("linkedin") {
            match fetch_url_with_auth_stdin("https://api.linkedin.com/v2/me", Some(&li_tok.access_token)) {
                Ok(profile_json) => {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&profile_json) {
                        let first = v
                            .get("localizedFirstName")
                            .and_then(|s| s.as_str())
                            .unwrap_or("LinkedIn");
                        items.push(AiDigestItem {
                            source: "linkedin".to_string(),
                            title: format!("LinkedIn profil oturumu aktif ({first})"),
                            detail: "Salt-okunur OAuth doğrulandı (gelen kutusu bildirimi için Gmail filtresi önerilir)."
                                .to_string(),
                            timestamp: generated_at_rfc3339.clone(),
                            priority: "low".to_string(),
                        });
                    }
                }
                Err(e) => notes.push(format!("LinkedIn API: {e}")),
            }
        } else {
            notes.push(
                t(
                    "LinkedIn seçili ancak salt-okunur OAuth veya Gmail bildirim filtresi belirteci yok.",
                    "LinkedIn enabled, but no read-only OAuth or Gmail notification filter token exists.",
                )
                .to_string(),
            );
        }
    }

    let summary = synthesize_digest_summary(&cfg.omnibar, &items, &notes);
    let title = format!(
        "{} — {}",
        character,
        t("Bağlı Hesap Özeti", "Connected Accounts Digest")
    );

    let mut mem = LocalMemoryStore::load(cfg.omnibar.ai_persist_chat);
    let chat_msg = ChatMessage::new_assistant_note(
        &character,
        cfg.omnibar.active_character(),
        "ai-digest",
        summary.clone(),
    );
    let session_id = mem
        .create_background_session(&digest_id, &title, &character, chat_msg)
        .unwrap_or_else(|_| digest_id.clone());

    let firebond_outcomes = if cfg.omnibar.ai_digest.push_to_firebond && (!items.is_empty() || manual_trigger) {
        push_digest_to_firebond_peers(
            &cfg.omnibar,
            &digest_id,
            &character,
            &title,
            &summary,
            &items,
            &generated_at_rfc3339,
        )
    } else {
        Vec::new()
    };

    let desktop_notified = if cfg.omnibar.ai_digest.desktop_notify && (!items.is_empty() || manual_trigger) {
        send_desktop_notification_nonblocking(&title, &summary, Some(&session_id))
    } else {
        false
    };

    let entry = DigestHistoryEntry {
        digest_id: digest_id.clone(),
        session_id,
        generated_at_rfc3339,
        generated_at_unix: now_unix,
        character,
        title,
        summary,
        item_count: items.len(),
        items,
        firebond_outcomes,
        notes,
    };
    let _ = append_digest_history_to(&digest_history_path(), entry.clone());
    let _ = save_digest_state_to(
        &digest_state_path(),
        &DigestState {
            last_run_unix: now_unix,
            last_digest_id: digest_id,
            last_status: format!("ok: {} items", entry.item_count),
        },
    );

    Ok(DigestRunOutcome {
        entry,
        desktop_notified,
    })
}

pub fn run_ai_digest_daemon() -> Result<(), String> {
    let mut cfg = SolarConfig::load();
    if !cfg.omnibar.ai_digest.enabled || !cfg.omnibar.allows_local_ai() {
        return Ok(());
    }

    loop {
        cfg = SolarConfig::load();
        if !cfg.omnibar.ai_digest.enabled || !cfg.omnibar.allows_local_ai() {
            return Ok(());
        }
        let interval = cfg.omnibar.ai_digest.interval.interval_secs();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let state = load_digest_state_from(&digest_state_path());
        if state.last_run_unix == 0 || now.saturating_sub(state.last_run_unix) >= interval {
            let _ = run_digest_once(&cfg, false);
        }
        std::thread::sleep(Duration::from_secs(60));
    }
}

pub fn run_ai_digest_cli(args: &[String]) -> Result<(), String> {
    let sub_args: &[String] = if args.get(1).map(String::as_str) == Some("ai-digest") {
        &args[2..]
    } else if args.first().map(String::as_str) == Some("ai-digest") {
        &args[1..]
    } else {
        args
    };
    let sub = sub_args.first().map(String::as_str).unwrap_or("status");
    match sub {
        "status" => {
            let cfg = SolarConfig::load();
            let state = load_digest_state_from(&digest_state_path());
            let history = load_digest_history();
            println!(
                "AI Digest enabled={} local_ai_consent={} interval={} sources(gmail={}, calendar={}, linkedin={}) firebond_push={} history_count={} last_run_unix={}",
                cfg.omnibar.ai_digest.enabled,
                cfg.omnibar.allows_local_ai(),
                cfg.omnibar.ai_digest.interval.as_str(),
                cfg.omnibar.ai_digest.gmail_enabled,
                cfg.omnibar.ai_digest.calendar_enabled,
                cfg.omnibar.ai_digest.linkedin_enabled,
                cfg.omnibar.ai_digest.push_to_firebond,
                history.len(),
                state.last_run_unix
            );
            Ok(())
        }
        "run-now" => {
            let cfg = SolarConfig::load();
            let out = run_digest_once(&cfg, true)?;
            println!(
                "Digest {} created ({} items, session={}, desktop_notified={}, firebond_deliveries={})",
                out.entry.digest_id,
                out.entry.item_count,
                out.entry.session_id,
                out.desktop_notified,
                out.entry.firebond_outcomes.len()
            );
            println!("{}", out.entry.summary);
            Ok(())
        }
        "daemon" => run_ai_digest_daemon(),
        "history" => {
            let history = load_digest_history();
            if history.is_empty() {
                println!("No AI digest history entries yet.");
            } else {
                for h in history.iter().take(10) {
                    println!(
                        "{} | {} | items={} | fb={}",
                        h.generated_at_rfc3339,
                        h.title,
                        h.item_count,
                        h.firebond_outcomes.len()
                    );
                }
            }
            Ok(())
        }
        "parse-ics" => {
            let path = sub_args
                .get(1)
                .ok_or_else(|| "Usage: solar-shell ai-digest parse-ics <file.ics>".to_string())?;
            let p = Path::new(path);
            let file = fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(p)
                .map_err(|e| format!("Failed to open regular/non-symlink ICS path {path}: {e}"))?;
            let fmeta = file
                .metadata()
                .map_err(|e| format!("Failed to fstat {path}: {e}"))?;
            if !fmeta.is_file() {
                return Err(format!("Refusing non-regular ICS path: {path}"));
            }
            let mut buf = Vec::new();
            std::io::Read::read_to_end(
                &mut std::io::Read::take(file, (MAX_ICS_BYTES as u64) + 1),
                &mut buf,
            )
            .map_err(|e| format!("Failed to read {path}: {e}"))?;
            if buf.len() > MAX_ICS_BYTES {
                return Err(format!(
                    "ICS file exceeds maximum allowed size ({MAX_ICS_BYTES} bytes): {path}"
                ));
            }
            let raw = String::from_utf8(buf)
                .map_err(|e| format!("ICS file is not valid UTF-8 ({path}): {e}"))?;
            let events = parse_ics_events(&raw, Utc::now(), CALENDAR_HORIZON_HOURS);
            println!("Found {} upcoming events within {}h:", events.len(), CALENDAR_HORIZON_HOURS);
            for ev in events {
                println!("  {} | {} | {}", ev.starts_rfc3339, ev.summary, ev.location);
            }
            Ok(())
        }
        other => Err(format!(
            "Unknown ai-digest subcommand '{other}' (expected status|run-now|daemon|history|parse-ics)"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ics_events_handles_folded_lines_and_horizon() {
        let now = Utc.with_ymd_and_hms(2026, 12, 13, 12, 0, 0).unwrap();
        let ics = concat!(
            "BEGIN:VCALENDAR\r\n",
            "VERSION:2.0\r\n",
            "BEGIN:VEVENT\r\n",
            "SUMMARY:BlazeOS 5.09 Release \r\n",
            " Review Meeting\\, Team\r\n",
            "DTSTART:20261213T163000Z\r\n",
            "LOCATION:Jitsi Room\\; Online\r\n",
            "END:VEVENT\r\n",
            "BEGIN:VEVENT\r\n",
            "SUMMARY:Too Far Future Event\r\n",
            "DTSTART:20261225T100000Z\r\n",
            "END:VEVENT\r\n",
            "BEGIN:VEVENT\r\n",
            "SUMMARY:All Day Prep\r\n",
            "DTSTART;VALUE=DATE:20261214\r\n",
            "END:VEVENT\r\n",
            "END:VCALENDAR\r\n"
        );

        let events = parse_ics_events(ics, now, 48);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].summary, "BlazeOS 5.09 Release Review Meeting, Team");
        assert_eq!(events[0].location, "Jitsi Room; Online");
        assert!(!events[0].is_all_day);
        assert_eq!(events[1].summary, "All Day Prep");
        assert!(events[1].is_all_day);
    }

    #[test]
    fn outbound_url_validation_rejects_file_and_control_chars() {
        assert!(validate_outbound_feed_url("https://calendar.example.com/u/feed.ics").is_ok());
        assert!(validate_outbound_feed_url("http://127.0.0.1:8080/feed.ics").is_ok());
        assert!(validate_outbound_feed_url("http://localhost:8080/feed.ics").is_ok());
        assert!(validate_outbound_feed_url("http://[::1]:8080/feed.ics").is_ok());
        assert!(validate_outbound_feed_url("http://localhost.evil.com/feed.ics").is_err());
        assert!(validate_outbound_feed_url("http://127.0.0.1.evil.com/feed.ics").is_err());
        assert!(validate_outbound_feed_url("http://user@localhost/feed.ics").is_err());
        assert!(validate_outbound_feed_url("https://user@calendar.example.com/feed.ics").is_err());
        assert!(validate_outbound_feed_url("file:///etc/passwd").is_err());
        assert!(validate_outbound_feed_url("http://example.com/insecure.ics").is_err());
        assert!(validate_outbound_feed_url("https://evil.com/x\nheader=foo").is_err());
        assert!(fetch_url_with_auth_stdin("https://calendar.example.com/feed.ics", Some("tok\\evil")).is_err());
    }

    #[test]
    fn kvkk_gate_blocks_digest_when_local_ai_disabled() {
        let mut cfg = SolarConfig::default();
        cfg.omnibar.ai_digest.enabled = true;
        cfg.omnibar.ai_privacy_consent_version = 0;
        let err = run_digest_once(&cfg, true).unwrap_err();
        assert!(err.contains("KVKK"));
    }

    #[test]
    fn deterministic_digest_and_secret_redaction_never_leaks_tokens() {
        let synthetic_tok = concat!("ghp_", "1234567890abcdef1234567890abcdef1234");
        let items = vec![AiDigestItem {
            source: "gmail".to_string(),
            title: "Build Alert".to_string(),
            detail: format!("Use {synthetic_tok} for repo sync"),
            timestamp: "2026-12-13T12:00:00Z".to_string(),
            priority: "normal".to_string(),
        }];
        let redacted_items: Vec<AiDigestItem> = items
            .into_iter()
            .map(|mut i| {
                i.detail = redact_sensitive_diagnostics(&i.detail);
                i
            })
            .collect();
        let text = format_deterministic_digest(&redacted_items, "Stolas", &[]);
        assert!(!text.contains(synthetic_tok));
        assert!(text.contains("REDACTED"));
    }

    #[test]
    fn state_and_history_persist_with_0600_roundtrip() {
        use std::os::unix::fs::PermissionsExt;
        let uniq = format!(
            "blaze-digest-test-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(uniq);
        let state_path = dir.join("ai_digest_state.json");
        let hist_path = dir.join("ai_digest_history.json");

        save_digest_state_to(
            &state_path,
            &DigestState {
                last_run_unix: 1_797_000_000,
                last_digest_id: "digest-1".into(),
                last_status: "ok".into(),
            },
        )
        .unwrap();
        let loaded_state = load_digest_state_from(&state_path);
        assert_eq!(loaded_state.last_run_unix, 1_797_000_000);
        let mode = fs::metadata(&state_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        append_digest_history_to(
            &hist_path,
            DigestHistoryEntry {
                digest_id: "digest-1".into(),
                session_id: "digest-1".into(),
                generated_at_rfc3339: "2026-12-13T12:00:00Z".into(),
                generated_at_unix: 1_797_000_000,
                character: "Stolas".into(),
                title: "Stolas — Digest".into(),
                summary: "All good".into(),
                item_count: 1,
                items: Vec::new(),
                firebond_outcomes: Vec::new(),
                notes: Vec::new(),
            },
        )
        .unwrap();
        let hist = load_digest_history_from(&hist_path);
        assert_eq!(hist.len(), 1);
        assert_eq!(hist[0].digest_id, "digest-1");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cli_dispatches_full_argv_and_rejects_symlink_ics() {
        let argv_status = vec![
            "solar-shell".to_string(),
            "ai-digest".to_string(),
            "status".to_string(),
        ];
        assert!(run_ai_digest_cli(&argv_status).is_ok());

        let argv_bad = vec![
            "solar-shell".to_string(),
            "ai-digest".to_string(),
            "invalid-subcmd".to_string(),
        ];
        assert!(run_ai_digest_cli(&argv_bad).is_err());

        let uniq = format!(
            "blaze-ics-cli-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(uniq);
        fs::create_dir_all(&dir).unwrap();
        let real = dir.join("cal.ics");
        let link = dir.join("link.ics");
        fs::write(&real, "BEGIN:VCALENDAR\nEND:VCALENDAR\n").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let argv_ok = vec![
            "solar-shell".to_string(),
            "ai-digest".to_string(),
            "parse-ics".to_string(),
            real.to_string_lossy().to_string(),
        ];
        assert!(run_ai_digest_cli(&argv_ok).is_ok());

        let argv_sym = vec![
            "solar-shell".to_string(),
            "ai-digest".to_string(),
            "parse-ics".to_string(),
            link.to_string_lossy().to_string(),
        ];
        let err = run_ai_digest_cli(&argv_sym).unwrap_err();
        assert!(err.contains("symlink") || err.contains("non-regular"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ai_endpoint_probe_uses_effective_base_url() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut cfg = OmnibarConfig::default();
        cfg.ai_provider = BlazeAiProvider::Ollama;
        cfg.ai_custom_base_url = format!("http://127.0.0.1:{port}");
        assert!(ai_endpoint_is_reachable(&cfg));
        drop(listener);
        assert!(!ai_endpoint_is_reachable(&cfg));
    }
}
