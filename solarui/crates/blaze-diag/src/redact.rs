//! Deterministic secret, token, and shadow-hash redaction for diagnostic evidence and audit logs.

use std::sync::OnceLock;

use regex::Regex;

fn bearer_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\bBearer\s+[A-Za-z0-9._~+/=-]{6,}").expect("valid regex"))
}

fn token_prefix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"\b(?:sk-[A-Za-z0-9_-]{12,}|AIza[0-9A-Za-z_-]{20,}|gh[pousr]_[A-Za-z0-9]{20,})")
            .expect("valid regex")
    })
}

fn shadow_hash_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\$(?:y|6|5|2b|2a)\$[^\s:]+").expect("valid regex"))
}

fn kv_secret_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?i)\b([A-Za-z0-9_]*(?:api[_-]?key|secret|token|password))\s*([:=])\s*(?:"[^"]*"|'[^']*'|\S+)"#,
        )
        .expect("valid regex")
    })
}

/// Redacts sensitive credential material from diagnostic evidence strings before output or logging.
pub fn redact_evidence(input: &str) -> String {
    let s = bearer_re().replace_all(input, "Bearer [REDACTED]");
    let s = token_prefix_re().replace_all(&s, "[REDACTED_KEY]");
    let s = shadow_hash_re().replace_all(&s, "[REDACTED_HASH]");
    let s = kv_secret_re().replace_all(&s, "$1$2[REDACTED]");
    s.into_owned()
}

/// Applies `redact_evidence` across an entire evidence vector.
pub fn redact_list(items: Vec<String>) -> Vec<String> {
    items.into_iter().map(|s| redact_evidence(&s)).collect()
}
