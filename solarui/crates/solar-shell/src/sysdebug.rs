// ==============================================================================
// Blaze AI Motion — OS-Native System Debugging Engine (Blaze SysDoctor)
// - Deterministic, read-only probe runner using direct fixed-argv Command::new
//   (ZERO sh -c, ZERO shell interpolation)
// - 16 KiB output cap + 15s hard timeout per probe
// - Mandatory redaction of Bearer tokens, API keys, passwords, shadow hashes,
//   and PEM private keys before any output reaches UI or LLM prompts
// - Generates approval-gated SysRepairProposal cards (never auto-executed)
// ==============================================================================

use serde::{Deserialize, Serialize};
use solar_common::{t, ui_lang};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const MAX_PROBE_OUTPUT_BYTES: usize = 16 * 1024;
pub const DEFAULT_PROBE_TIMEOUT_SECS: u64 = 15;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SysDebugProbe {
    Doctor,
    BootState,
    Generations,
    FailedUnits,
    JournalErrors,
    Coredumps,
    SelinuxAvc,
    NiriState,
    StorageBtrfs,
    SecuritySentinel,
    FullReport,
}

impl SysDebugProbe {
    pub const ALL_INDIVIDUAL: [SysDebugProbe; 10] = [
        SysDebugProbe::Doctor,
        SysDebugProbe::BootState,
        SysDebugProbe::Generations,
        SysDebugProbe::FailedUnits,
        SysDebugProbe::JournalErrors,
        SysDebugProbe::Coredumps,
        SysDebugProbe::SelinuxAvc,
        SysDebugProbe::NiriState,
        SysDebugProbe::StorageBtrfs,
        SysDebugProbe::SecuritySentinel,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            SysDebugProbe::Doctor => "doctor",
            SysDebugProbe::BootState => "boot_state",
            SysDebugProbe::Generations => "generations",
            SysDebugProbe::FailedUnits => "failed_units",
            SysDebugProbe::JournalErrors => "journal_errors",
            SysDebugProbe::Coredumps => "coredumps",
            SysDebugProbe::SelinuxAvc => "selinux_avc",
            SysDebugProbe::NiriState => "niri_state",
            SysDebugProbe::StorageBtrfs => "storage_btrfs",
            SysDebugProbe::SecuritySentinel => "security_sentinel",
            SysDebugProbe::FullReport => "full_report",
        }
    }

    pub fn localized_title(&self) -> &'static str {
        match self {
            SysDebugProbe::Doctor => t("Blaze Doctor Tanı", "Blaze Doctor Check"),
            SysDebugProbe::BootState => t("Önyükleme & Rollback Durumu", "Boot & Rollback State"),
            SysDebugProbe::Generations => t("Sistem Nesilleri (Generations)", "System Generations"),
            SysDebugProbe::FailedUnits => t("Hatalı Systemd Birimleri", "Failed Systemd Units"),
            SysDebugProbe::JournalErrors => t("Çekirdek & Sistem Hataları (p3)", "System Journal Errors (p3)"),
            SysDebugProbe::Coredumps => t("Uygulama Çökmeleri (Coredump)", "Application Coredumps"),
            SysDebugProbe::SelinuxAvc => t("SELinux AVC Engelleri", "SELinux AVC Denials"),
            SysDebugProbe::NiriState => t("Niri Dizgici & Wayland Durumu", "Niri Compositor & Wayland"),
            SysDebugProbe::StorageBtrfs => t("Disk & Btrfs Kapasitesi", "Storage & Btrfs Usage"),
            SysDebugProbe::SecuritySentinel => t("Blaze Sentinel Güvenlik", "Blaze Sentinel Security"),
            SysDebugProbe::FullReport => t("Tam Sistem Raporu", "Full System Report"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SysRepairProposal {
    pub id: String,
    pub title: String,
    pub description: String,
    pub command: String,
    pub requires_polkit: bool,
    pub recommends_snapshot: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SysDebugProbeResult {
    pub probe: String,
    pub title: String,
    /// `"ok"` | `"warn"` | `"error"` | `"unavailable"`
    pub status: String,
    pub exit_code: i32,
    pub summary: String,
    pub output: String,
    pub duration_ms: u64,
    pub repair_suggestions: Vec<SysRepairProposal>,
}

/// Parses Turkish/English probe aliases cleanly into a `SysDebugProbe`.
pub fn parse_probe_name(raw: &str) -> Option<SysDebugProbe> {
    let norm = crate::brain_store::normalize_turkish(raw.trim());
    match norm.as_str() {
        "doctor" | "blaze-doctor" | "doktor" | "tani" => Some(SysDebugProbe::Doctor),
        "boot" | "boot_state" | "boot-state" | "bootctl" | "onyukleme" | "rollback" => {
            Some(SysDebugProbe::BootState)
        }
        "generations" | "gen" | "nesiller" | "nesil" | "snapshot" | "snapshots" => {
            Some(SysDebugProbe::Generations)
        }
        "failed" | "failed_units" | "failed-units" | "systemd" | "units" | "servisler" => {
            Some(SysDebugProbe::FailedUnits)
        }
        "journal" | "journal_errors" | "journal-errors" | "logs" | "gunluk" | "hatalar" => {
            Some(SysDebugProbe::JournalErrors)
        }
        "coredump" | "coredumps" | "crash" | "crashes" | "cokme" | "cokmeler" => {
            Some(SysDebugProbe::Coredumps)
        }
        "selinux" | "avc" | "selinux_avc" | "selinux-avc" | "audit" => {
            Some(SysDebugProbe::SelinuxAvc)
        }
        "niri" | "niri_state" | "niri-state" | "wayland" | "compositor" | "dizgici" => {
            Some(SysDebugProbe::NiriState)
        }
        "storage" | "storage_btrfs" | "storage-btrfs" | "btrfs" | "disk" | "depolama" => {
            Some(SysDebugProbe::StorageBtrfs)
        }
        "sentinel" | "security" | "security_sentinel" | "security-sentinel" | "guvenlik" => {
            Some(SysDebugProbe::SecuritySentinel)
        }
        "full" | "full_report" | "full-report" | "all" | "report" | "hepsi" | "rapor" | "tam" => {
            Some(SysDebugProbe::FullReport)
        }
        _ => None,
    }
}

/// Truncates a string to at most `max_bytes` along valid UTF-8 character boundaries.
pub fn truncate_utf8_capped(input: &str, max_bytes: usize) -> (String, bool) {
    if input.len() <= max_bytes {
        return (input.to_string(), false);
    }
    let mut cut = max_bytes;
    while cut > 0 && !input.is_char_boundary(cut) {
        cut -= 1;
    }
    let mut out = input[..cut].to_string();
    out.push_str("\n... [output truncated at 16 KiB limit]");
    (out, true)
}

/// Validates that a systemd unit name contains only safe characters (prevents command injection
/// when constructing a guided repair suggestion from probe output).
pub fn is_valid_systemd_unit_name(unit: &str) -> bool {
    let u = unit.trim();
    if u.is_empty() || u.len() > 160 || u.starts_with('-') {
        return false;
    }
    u.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'@' | b'.' | b'_' | b'-' | b':'))
}

fn is_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'+' | b'/' | b'=' | b'~')
}

fn is_shadow_hash_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'$' | b'.' | b'/' | b'-' | b'_' | b'+' | b'=')
}

fn redact_prefixed_tokens_with(
    text: &str,
    prefixes: &[&str],
    replacement: &str,
    char_pred: fn(u8) -> bool,
) -> String {
    let mut current = text.to_string();
    for &pref in prefixes {
        let mut out = String::with_capacity(current.len());
        let bytes = current.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if current[i..].starts_with(pref) {
                let mut end = i + pref.len();
                while end < bytes.len() && char_pred(bytes[end]) {
                    end += 1;
                }
                // Only redact when there is actual secret payload after the prefix
                if end > i + pref.len() + 3 {
                    out.push_str(replacement);
                    i = end;
                    continue;
                }
            }
            if let Some(ch) = current[i..].chars().next() {
                out.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
        }
        current = out;
    }
    current
}

/// Redacts sensitive credentials, Bearer tokens, API keys, password assignments, shadow hashes,
/// and PEM private key blocks from OS diagnostic output before UI display or LLM ingestion.
pub fn redact_sensitive_diagnostics(input: &str) -> String {
    // 1. Strip multi-line PEM private key blocks
    let mut after_pem = String::with_capacity(input.len());
    let mut in_private_key = false;
    for line in input.lines() {
        let upper = line.to_ascii_uppercase();
        if upper.contains("-----BEGIN ") && upper.contains("PRIVATE KEY-----") {
            in_private_key = true;
            after_pem.push_str("[REDACTED_PRIVATE_KEY]\n");
            continue;
        }
        if in_private_key {
            if upper.contains("-----END ") && upper.contains("PRIVATE KEY-----") {
                in_private_key = false;
            }
            continue;
        }
        after_pem.push_str(line);
        after_pem.push('\n');
    }
    if !input.ends_with('\n') && after_pem.ends_with('\n') {
        after_pem.pop();
    }

    // 2. Redact Bearer / Authorization tokens (case-insensitive "bearer ")
    let mut after_bearer = String::with_capacity(after_pem.len());
    let lower_pem = after_pem.to_ascii_lowercase();
    let bytes = after_pem.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if lower_pem[i..].starts_with("bearer ") || lower_pem[i..].starts_with("bearer\t") {
            after_bearer.push_str("Bearer ");
            i += 7;
            while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
                i += 1;
            }
            let start_tok = i;
            while i < bytes.len() && is_token_char(bytes[i]) {
                i += 1;
            }
            if i > start_tok {
                after_bearer.push_str("[REDACTED]");
            }
            continue;
        }
        if let Some(ch) = after_pem[i..].chars().next() {
            after_bearer.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    // 3. Redact known provider API token prefixes & Linux shadow crypt hashes
    let known_prefixes = [
        "github_pat_",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "AIzaSy",
        "sk-ant-",
        "sk-proj-",
        "sk-live-",
        "sk-or-",
        "sk-",
        "figd_",
        "xoxb-",
        "xoxp-",
        "AKIA",
        "eyJ",
    ];
    let after_known =
        redact_prefixed_tokens_with(&after_bearer, &known_prefixes, "[REDACTED_TOKEN]", is_token_char);

    // 4. Redact Linux crypt shadow hashes ($6$, $y$, $5$, $2b$, $2a$)
    let hash_prefixes = ["$6$", "$y$", "$5$", "$2b$", "$2a$"];
    let after_hashes = redact_prefixed_tokens_with(
        &after_known,
        &hash_prefixes,
        "[REDACTED_HASH]",
        is_shadow_hash_char,
    );

    // 5. Redact sensitive key=value / key: value fields line-by-line
    const SENSITIVE_KEYS: &[&str] = &[
        "access_token",
        "refresh_token",
        "api_key",
        "apikey",
        "client_secret",
        "password",
        "passwd",
        "secret_key",
        "auth_token",
        "token",
    ];
    let mut final_out = String::with_capacity(after_hashes.len());
    for (idx, line) in after_hashes.lines().enumerate() {
        if idx > 0 {
            final_out.push('\n');
        }
        let mut work = line.to_string();
        for &key in SENSITIVE_KEYS {
            work = redact_kv_key(&work, key);
        }
        final_out.push_str(&work);
    }
    if after_hashes.ends_with('\n') {
        final_out.push('\n');
    }
    final_out
}

fn redact_kv_key(line: &str, key: &str) -> String {
    let lower = line.to_ascii_lowercase();
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if lower[i..].starts_with(key) {
            let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric() && bytes[i - 1] != b'_';
            let after_key = i + key.len();
            if prev_ok && after_key < bytes.len() {
                let mut sep_idx = after_key;
                // Allow optional quotes around JSON keys like "access_token": "..."
                if bytes.get(sep_idx) == Some(&b'"') {
                    sep_idx += 1;
                }
                while sep_idx < bytes.len() && bytes[sep_idx] == b' ' {
                    sep_idx += 1;
                }
                if matches!(bytes.get(sep_idx), Some(b'=') | Some(b':')) {
                    let mut val_start = sep_idx + 1;
                    while val_start < bytes.len() && bytes[val_start] == b' ' {
                        val_start += 1;
                    }
                    let quoted = matches!(bytes.get(val_start), Some(b'"') | Some(b'\''));
                    let quote_ch = if quoted { bytes[val_start] } else { 0 };
                    if quoted {
                        val_start += 1;
                    }
                    let mut val_end = val_start;
                    if quoted {
                        while val_end < bytes.len() && bytes[val_end] != quote_ch {
                            val_end += 1;
                        }
                    } else {
                        while val_end < bytes.len()
                            && !bytes[val_end].is_ascii_whitespace()
                            && !matches!(bytes[val_end], b',' | b';' | b'&' | b'"' | b'\'' | b'}' | b')')
                        {
                            val_end += 1;
                        }
                    }
                    if val_end > val_start && &line[val_start..val_end] != "[REDACTED]" {
                        out.push_str(&line[i..val_start]);
                        out.push_str("[REDACTED]");
                        i = val_end;
                        continue;
                    }
                }
            }
        }
        if let Some(ch) = line[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn resolve_system_binary(candidates: &[&str]) -> Option<String> {
    for &c in candidates {
        if Path::new(c).is_file() {
            return Some(c.to_string());
        }
    }
    None
}

/// Runs a fixed binary with fixed arguments (NEVER through a shell), enforcing wall-clock timeout
/// and bounded output reading. Returns `(exit_code, redacted_output, timed_out)`.
fn run_fixed_command(bin: &str, args: &[&str], timeout_secs: u64) -> (i32, String, bool) {
    let mut child = match Command::new(bin)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            return (-1, format!("spawn error ({}): {}", bin, e), false);
        }
    };

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let cap = MAX_PROBE_OUTPUT_BYTES + 2048;

    let out_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut s) = stdout {
            let _ = s.by_ref().take(cap as u64).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).to_string()
    });
    let err_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut s) = stderr {
            let _ = s.by_ref().take(cap as u64).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).to_string()
    });

    let start = Instant::now();
    let timeout = Duration::from_secs(timeout_secs.max(1));
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    timed_out = true;
                    let _ = child.kill();
                    break child.wait().ok();
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => break None,
        }
    };

    let out_txt = out_handle.join().unwrap_or_default();
    let err_txt = err_handle.join().unwrap_or_default();
    let mut combined = out_txt;
    if !err_txt.trim().is_empty() {
        if !combined.is_empty() && !combined.ends_with('\n') {
            combined.push('\n');
        }
        combined.push_str(&err_txt);
    }

    let redacted = redact_sensitive_diagnostics(&combined);
    let (capped, _) = truncate_utf8_capped(redacted.trim(), MAX_PROBE_OUTPUT_BYTES);
    let code = status.and_then(|s| s.code()).unwrap_or(-1);
    (code, capped, timed_out)
}

fn unavailable_result(probe: SysDebugProbe, bin_name: &str, elapsed_ms: u64) -> SysDebugProbeResult {
    SysDebugProbeResult {
        probe: probe.as_str().to_string(),
        title: probe.localized_title().to_string(),
        status: "unavailable".to_string(),
        exit_code: 127,
        summary: if ui_lang().is_en() {
            format!("{} is not installed on this system", bin_name)
        } else {
            format!("{} bu sistemde kurulu değil", bin_name)
        },
        output: String::new(),
        duration_ms: elapsed_ms,
        repair_suggestions: Vec::new(),
    }
}

/// Extracts safe, validated failed-unit repair suggestions from `systemctl --failed --plain` output.
pub fn extract_failed_unit_repairs(raw_output: &str, is_user_bus: bool) -> Vec<SysRepairProposal> {
    let mut proposals = Vec::new();
    for line in raw_output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("UNIT ")
            || trimmed.contains("loaded units listed")
            || trimmed.starts_with("0 loaded")
        {
            continue;
        }
        let unit = trimmed
            .trim_start_matches(['*', '●', '×', ' '])
            .split_whitespace()
            .next()
            .unwrap_or("");
        if !is_valid_systemd_unit_name(unit) || !unit.contains('.') {
            continue;
        }
        let (cmd, requires_polkit, id_prefix) = if is_user_bus {
            (format!("systemctl --user restart {}", unit), false, "restart-user-unit")
        } else {
            (format!("pkexec systemctl restart {}", unit), true, "restart-sys-unit")
        };
        if proposals.len() >= 4 {
            break;
        }
        proposals.push(SysRepairProposal {
            id: format!("{}-{}", id_prefix, unit),
            title: if ui_lang().is_en() {
                format!("Restart failed unit: {}", unit)
            } else {
                format!("Hatalı servisi yeniden başlat: {}", unit)
            },
            description: if ui_lang().is_en() {
                format!("Restarts '{}' after inspecting its journal errors.", unit)
            } else {
                format!("'{}' birimini günlük hatalarını inceledikten sonra yeniden başlatır.", unit)
            },
            command: cmd,
            requires_polkit,
            recommends_snapshot: false,
        });
    }
    proposals
}

fn run_doctor_probe() -> SysDebugProbeResult {
    let start = Instant::now();
    let Some(bin) = resolve_system_binary(&["/usr/bin/blaze-doctor", "/usr/local/bin/blaze-doctor"])
    else {
        return unavailable_result(SysDebugProbe::Doctor, "blaze-doctor", start.elapsed().as_millis() as u64);
    };
    let lang = if ui_lang().is_en() { "en" } else { "tr" };
    let (rc, out, timed_out) = run_fixed_command(
        &bin,
        &["--json", "--lang", lang, "check"],
        DEFAULT_PROBE_TIMEOUT_SECS,
    );
    let elapsed = start.elapsed().as_millis() as u64;
    if timed_out {
        return SysDebugProbeResult {
            probe: SysDebugProbe::Doctor.as_str().to_string(),
            title: SysDebugProbe::Doctor.localized_title().to_string(),
            status: "warn".to_string(),
            exit_code: rc,
            summary: t("blaze-doctor zaman aşımına uğradı", "blaze-doctor timed out").to_string(),
            output: out,
            duration_ms: elapsed,
            repair_suggestions: Vec::new(),
        };
    }

    let mut status = if rc == 0 { "ok" } else { "warn" }.to_string();
    let mut summary = if rc == 0 {
        t("Tüm deterministik kontroller temiz", "All deterministic checks passed").to_string()
    } else {
        t("Blaze Doctor uyarı veya hata tespit etti", "Blaze Doctor detected warnings or errors").to_string()
    };
    let mut repairs = Vec::new();

    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&out) {
        let mut parsed_counts: Option<(usize, usize, usize, usize)> = None;
        if let Some(sum_obj) = val.get("summary").and_then(|v| v.as_object()) {
            let ok_c = sum_obj.get("ok").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let warn_c = sum_obj.get("warn").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let fail_c = sum_obj.get("fail").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let safe_fix = sum_obj
                .get("safe_autofix_available")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize;
            parsed_counts = Some((ok_c, warn_c, fail_c, safe_fix));
        } else if let Some(arr) = val
            .get("checks")
            .or_else(|| val.get("results"))
            .and_then(|v| v.as_array())
        {
            let mut fail_cnt = 0usize;
            let mut warn_cnt = 0usize;
            let mut ok_cnt = 0usize;
            for item in arr {
                let st = item
                    .get("status")
                    .or_else(|| item.get("severity"))
                    .and_then(|s| s.as_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if matches!(st.as_str(), "fail" | "failed" | "error" | "critical") {
                    fail_cnt += 1;
                } else if matches!(st.as_str(), "warn" | "warning" | "degraded") {
                    warn_cnt += 1;
                } else {
                    ok_cnt += 1;
                }
            }
            parsed_counts = Some((ok_cnt, warn_cnt, fail_cnt, usize::from(fail_cnt > 0 || warn_cnt > 0)));
        }

        if let Some((ok_cnt, warn_cnt, fail_cnt, safe_fix)) = parsed_counts {
            if fail_cnt > 0 {
                status = "error".to_string();
            } else if warn_cnt > 0 {
                status = "warn".to_string();
            } else {
                status = "ok".to_string();
            }
            summary = if ui_lang().is_en() {
                format!("{} OK · {} warn · {} fail", ok_cnt, warn_cnt, fail_cnt)
            } else {
                format!("{} tamam · {} uyarı · {} hata", ok_cnt, warn_cnt, fail_cnt)
            };
            if fail_cnt > 0 || warn_cnt > 0 {
                repairs.push(SysRepairProposal {
                    id: "doctor-dry-run".to_string(),
                    title: t("Blaze Doctor güvenli onarım önizlemesi", "Preview Blaze Doctor safe fixes").to_string(),
                    description: t(
                        "Değişiklik yapmadan önce önerilen geri alınabilir düzeltmeleri kuru çalıştırmayla listeler.",
                        "Lists reversible autofixes via dry-run without modifying system state.",
                    )
                    .to_string(),
                    command: "blaze-doctor fix --all-safe --dry-run".to_string(),
                    requires_polkit: false,
                    recommends_snapshot: false,
                });
                if safe_fix > 0 {
                    repairs.push(SysRepairProposal {
                        id: "doctor-apply-safe".to_string(),
                        title: t("Blaze Doctor güvenli düzeltmeleri uygula", "Apply Blaze Doctor safe autofixes").to_string(),
                        description: t(
                            "SHA-256 yedek alarak güvenli onarımları Polkit onayıyla uygular (undo ile geri alınabilir).",
                            "Applies whitelisted reversible autofixes with SHA-256 backups via Polkit.",
                        )
                        .to_string(),
                        command: "pkexec blaze-doctor fix --all-safe --polkit --yes".to_string(),
                        requires_polkit: true,
                        recommends_snapshot: true,
                    });
                }
            }
        }
    }

    SysDebugProbeResult {
        probe: SysDebugProbe::Doctor.as_str().to_string(),
        title: SysDebugProbe::Doctor.localized_title().to_string(),
        status,
        exit_code: rc,
        summary,
        output: out,
        duration_ms: elapsed,
        repair_suggestions: repairs,
    }
}

fn run_boot_state_probe() -> SysDebugProbeResult {
    let start = Instant::now();
    let Some(bin) = resolve_system_binary(&["/usr/bin/blaze-bootctl", "/usr/local/bin/blaze-bootctl"])
    else {
        return unavailable_result(SysDebugProbe::BootState, "blaze-bootctl", start.elapsed().as_millis() as u64);
    };
    let (rc, out, timed_out) = run_fixed_command(&bin, &["--json", "status"], DEFAULT_PROBE_TIMEOUT_SECS);
    let elapsed = start.elapsed().as_millis() as u64;
    let lower_out = out.to_ascii_lowercase();
    let perm_denied = lower_out.contains("permission denied") || lower_out.contains("os error 13");
    let mut status = if !timed_out && rc == 0 {
        "ok"
    } else if perm_denied {
        "ok"
    } else {
        "warn"
    }
    .to_string();
    let mut summary = if rc == 0 {
        t("Önyükleme ve nesil durumu okundu", "Boot & rollback state read cleanly").to_string()
    } else if perm_denied {
        t(
            "/var/lib/blaze korumalı · yönetici izni ile sorgulanabilir",
            "/var/lib/blaze protected · inspect via pkexec",
        )
        .to_string()
    } else {
        t("Önyükleme durumu okunamadı veya uyarı var", "Boot state returned warnings").to_string()
    };
    let mut repairs = Vec::new();
    if perm_denied {
        repairs.push(SysRepairProposal {
            id: "boot-status-admin".to_string(),
            title: t("Önyükleme & nesil durumunu yetkili görüntüle", "Inspect boot & rollback state (Polkit)").to_string(),
            description: t(
                "Salt-okunur blaze-bootctl status çıktısını Polkit onayıyla terminalde gösterir.",
                "Displays read-only blaze-bootctl status output via Polkit in terminal.",
            )
            .to_string(),
            command: "pkexec blaze-bootctl status".to_string(),
            requires_polkit: true,
            recommends_snapshot: false,
        });
    }
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&out) {
        let state = val
            .get("boot_state")
            .or_else(|| val.get("state"))
            .and_then(|v| v.as_str())
            .unwrap_or("unknown");
        let active_gen = val
            .get("active_generation")
            .or_else(|| val.get("current_generation"))
            .and_then(|v| v.as_str())
            .unwrap_or("-");
        let bl = val
            .get("bootloader")
            .and_then(|v| v.as_str())
            .unwrap_or("auto");
        summary = format!("{} | gen: {} | loader: {}", state, active_gen, bl);
        let lower_st = state.to_ascii_lowercase();
        if lower_st.contains("bad") || lower_st.contains("rollback") || lower_st.contains("fail") {
            status = "error".to_string();
            repairs.push(SysRepairProposal {
                id: "boot-sync-entries".to_string(),
                title: t("Önyükleme girdilerini eşitle", "Sync bootloader entries").to_string(),
                description: t(
                    "GRUB/Limine nesil girdilerini güvenli şekilde yeniden doğrular.",
                    "Reconciles GRUB/Limine generation entries safely.",
                )
                .to_string(),
                command: "pkexec blaze-bootctl sync-boot-entries".to_string(),
                requires_polkit: true,
                recommends_snapshot: true,
            });
        } else if lower_st.contains("trial") || lower_st.contains("pending") {
            status = "warn".to_string();
        }
    }
    SysDebugProbeResult {
        probe: SysDebugProbe::BootState.as_str().to_string(),
        title: SysDebugProbe::BootState.localized_title().to_string(),
        status,
        exit_code: rc,
        summary,
        output: out,
        duration_ms: elapsed,
        repair_suggestions: repairs,
    }
}

fn run_generations_probe() -> SysDebugProbeResult {
    let start = Instant::now();
    let Some(bin) = resolve_system_binary(&["/usr/bin/blaze-gen", "/usr/local/bin/blaze-gen"])
    else {
        return unavailable_result(SysDebugProbe::Generations, "blaze-gen", start.elapsed().as_millis() as u64);
    };
    let (rc, out, timed_out) = run_fixed_command(&bin, &["--json", "list"], DEFAULT_PROBE_TIMEOUT_SECS);
    let elapsed = start.elapsed().as_millis() as u64;
    let lower_out = out.to_ascii_lowercase();
    let perm_denied = lower_out.contains("permission denied") || lower_out.contains("os error 13");
    let status = if (!timed_out && rc == 0) || perm_denied {
        "ok"
    } else {
        "warn"
    }
    .to_string();
    let summary = if let Ok(val) = serde_json::from_str::<serde_json::Value>(&out) {
        let count = val
            .as_array()
            .map(|a| a.len())
            .or_else(|| val.get("generations").and_then(|g| g.as_array()).map(|a| a.len()))
            .unwrap_or(0);
        if ui_lang().is_en() {
            format!("{} recorded system generations", count)
        } else {
            format!("{} kayıtlı sistem nesli", count)
        }
    } else if rc == 0 {
        t("Nesil listesi alındı", "Generation list retrieved").to_string()
    } else if perm_denied {
        t(
            "Nesil defteri korumalı · pkexec blaze-gen list ile görüntülenebilir",
            "Generation ledger protected · inspect via pkexec blaze-gen list",
        )
        .to_string()
    } else {
        t("Nesil deposu henüz başlatılmamış veya erişilemiyor", "Generation registry unavailable").to_string()
    };
    SysDebugProbeResult {
        probe: SysDebugProbe::Generations.as_str().to_string(),
        title: SysDebugProbe::Generations.localized_title().to_string(),
        status,
        exit_code: rc,
        summary,
        output: out,
        duration_ms: elapsed,
        repair_suggestions: Vec::new(),
    }
}

fn run_failed_units_probe() -> SysDebugProbeResult {
    let start = Instant::now();
    let Some(bin) = resolve_system_binary(&["/usr/bin/systemctl"]) else {
        return unavailable_result(SysDebugProbe::FailedUnits, "systemctl", start.elapsed().as_millis() as u64);
    };
    let (rc_sys, out_sys, _) = run_fixed_command(
        &bin,
        &["--failed", "--no-pager", "--plain", "--no-legend"],
        DEFAULT_PROBE_TIMEOUT_SECS,
    );
    let (rc_usr, out_usr, _) = run_fixed_command(
        &bin,
        &["--user", "--failed", "--no-pager", "--plain", "--no-legend"],
        DEFAULT_PROBE_TIMEOUT_SECS,
    );
    let elapsed = start.elapsed().as_millis() as u64;

    let sys_lines: Vec<&str> = out_sys.lines().filter(|l| !l.trim().is_empty()).collect();
    let usr_lines: Vec<&str> = out_usr.lines().filter(|l| !l.trim().is_empty()).collect();
    let total_failed = sys_lines.len() + usr_lines.len();

    let mut repairs = extract_failed_unit_repairs(&out_sys, false);
    repairs.extend(extract_failed_unit_repairs(&out_usr, true));

    let combined = format!(
        "=== System Units ({}) ===\n{}\n\n=== User Units ({}) ===\n{}",
        sys_lines.len(),
        if out_sys.trim().is_empty() { "(none)" } else { out_sys.trim() },
        usr_lines.len(),
        if out_usr.trim().is_empty() { "(none)" } else { out_usr.trim() },
    );

    let (status, summary) = if total_failed == 0 {
        (
            "ok".to_string(),
            t("Hatalı systemd servisi yok", "Zero failed systemd units").to_string(),
        )
    } else {
        (
            "error".to_string(),
            if ui_lang().is_en() {
                format!("{} failed unit(s) ({} system, {} user)", total_failed, sys_lines.len(), usr_lines.len())
            } else {
                format!("{} hatalı birim ({} sistem, {} kullanıcı)", total_failed, sys_lines.len(), usr_lines.len())
            },
        )
    };

    SysDebugProbeResult {
        probe: SysDebugProbe::FailedUnits.as_str().to_string(),
        title: SysDebugProbe::FailedUnits.localized_title().to_string(),
        status,
        exit_code: if rc_sys != 0 { rc_sys } else { rc_usr },
        summary,
        output: truncate_utf8_capped(&combined, MAX_PROBE_OUTPUT_BYTES).0,
        duration_ms: elapsed,
        repair_suggestions: repairs,
    }
}

fn run_journal_errors_probe() -> SysDebugProbeResult {
    let start = Instant::now();
    let Some(bin) = resolve_system_binary(&["/usr/bin/journalctl"]) else {
        return unavailable_result(SysDebugProbe::JournalErrors, "journalctl", start.elapsed().as_millis() as u64);
    };
    let (rc, out, timed_out) = run_fixed_command(
        &bin,
        &["-p", "3", "-b", "--no-pager", "-n", "45"],
        DEFAULT_PROBE_TIMEOUT_SECS,
    );
    let elapsed = start.elapsed().as_millis() as u64;
    let err_lines: Vec<&str> = out
        .lines()
        .filter(|l| {
            let t = l.trim();
            !t.is_empty() && !t.starts_with("-- ") && !t.starts_with("Hint:")
        })
        .collect();
    let (status, summary) = if timed_out {
        ("warn".to_string(), t("journalctl zaman aşımına uğradı", "journalctl timed out").to_string())
    } else if err_lines.is_empty() {
        ("ok".to_string(), t("Bu açılışta p3 hata kaydı yok", "No priority-3 errors in current boot").to_string())
    } else {
        (
            "warn".to_string(),
            if ui_lang().is_en() {
                format!("{} priority-3 error line(s) in current boot", err_lines.len())
            } else {
                format!("Bu açılışta {} kritik günlük satırı", err_lines.len())
            },
        )
    };
    SysDebugProbeResult {
        probe: SysDebugProbe::JournalErrors.as_str().to_string(),
        title: SysDebugProbe::JournalErrors.localized_title().to_string(),
        status,
        exit_code: rc,
        summary,
        output: out,
        duration_ms: elapsed,
        repair_suggestions: Vec::new(),
    }
}

fn run_coredumps_probe() -> SysDebugProbeResult {
    let start = Instant::now();
    let Some(bin) = resolve_system_binary(&["/usr/bin/coredumpctl"]) else {
        return unavailable_result(SysDebugProbe::Coredumps, "coredumpctl", start.elapsed().as_millis() as u64);
    };
    let (rc, out, timed_out) = run_fixed_command(
        &bin,
        &["list", "--no-pager", "-n", "12"],
        DEFAULT_PROBE_TIMEOUT_SECS,
    );
    let elapsed = start.elapsed().as_millis() as u64;
    let lower = out.to_ascii_lowercase();
    let no_dumps = lower.contains("no coredumps found") || out.trim().is_empty();
    let dump_rows = if no_dumps {
        0
    } else {
        out.lines().skip(1).filter(|l| !l.trim().is_empty()).count()
    };
    let (status, summary) = if timed_out {
        ("warn".to_string(), t("coredumpctl zaman aşımına uğradı", "coredumpctl timed out").to_string())
    } else if dump_rows == 0 {
        ("ok".to_string(), t("Kayıtlı uygulama çökmesi yok", "No recorded application coredumps").to_string())
    } else {
        (
            "warn".to_string(),
            if ui_lang().is_en() {
                format!("{} recent coredump(s) recorded", dump_rows)
            } else {
                format!("{} yakın zamanlı çökme (coredump) kaydı", dump_rows)
            },
        )
    };
    SysDebugProbeResult {
        probe: SysDebugProbe::Coredumps.as_str().to_string(),
        title: SysDebugProbe::Coredumps.localized_title().to_string(),
        status,
        exit_code: if no_dumps { 0 } else { rc },
        summary,
        output: out,
        duration_ms: elapsed,
        repair_suggestions: Vec::new(),
    }
}

fn run_selinux_avc_probe() -> SysDebugProbeResult {
    let start = Instant::now();
    let getenforce_bin = resolve_system_binary(&["/usr/sbin/getenforce", "/usr/bin/getenforce"]);
    let mode_txt = getenforce_bin
        .as_deref()
        .map(|b| run_fixed_command(b, &[], 5).1)
        .unwrap_or_else(|| "Unknown".to_string());

    let Some(ausearch_bin) = resolve_system_binary(&["/usr/sbin/ausearch", "/usr/bin/ausearch"]) else {
        let elapsed = start.elapsed().as_millis() as u64;
        return SysDebugProbeResult {
            probe: SysDebugProbe::SelinuxAvc.as_str().to_string(),
            title: SysDebugProbe::SelinuxAvc.localized_title().to_string(),
            status: "ok".to_string(),
            exit_code: 0,
            summary: format!("SELinux: {}", mode_txt.trim()),
            output: format!("getenforce: {}", mode_txt.trim()),
            duration_ms: elapsed,
            repair_suggestions: Vec::new(),
        };
    };

    let (rc, out, _) = run_fixed_command(
        &ausearch_bin,
        &["-m", "avc", "-ts", "recent"],
        DEFAULT_PROBE_TIMEOUT_SECS,
    );
    let elapsed = start.elapsed().as_millis() as u64;
    let lower = out.to_ascii_lowercase();
    let (status, summary) = if lower.contains("no matches") || (rc == 1 && !lower.contains("avc:  denied")) {
        (
            "ok".to_string(),
            if ui_lang().is_en() {
                format!("SELinux {} · no recent AVC denials", mode_txt.trim())
            } else {
                format!("SELinux {} · yakın zamanlı AVC engeli yok", mode_txt.trim())
            },
        )
    } else if lower.contains("permission denied") || lower.contains("error opening") {
        (
            "ok".to_string(),
            if ui_lang().is_en() {
                format!("SELinux {} · audit log requires root", mode_txt.trim())
            } else {
                format!("SELinux {} · audit günlüğü yönetici yetkisi gerektirir", mode_txt.trim())
            },
        )
    } else {
        let denials = out.lines().filter(|l| l.contains("avc:  denied")).count();
        (
            if denials > 0 { "warn" } else { "ok" }.to_string(),
            if ui_lang().is_en() {
                format!("SELinux {} · {} recent AVC denial(s)", mode_txt.trim(), denials)
            } else {
                format!("SELinux {} · {} yakın zamanlı AVC engeli", mode_txt.trim(), denials)
            },
        )
    };
    let combined = format!("SELinux Mode: {}\n{}", mode_txt.trim(), out);
    SysDebugProbeResult {
        probe: SysDebugProbe::SelinuxAvc.as_str().to_string(),
        title: SysDebugProbe::SelinuxAvc.localized_title().to_string(),
        status,
        exit_code: rc,
        summary,
        output: truncate_utf8_capped(&combined, MAX_PROBE_OUTPUT_BYTES).0,
        duration_ms: elapsed,
        repair_suggestions: Vec::new(),
    }
}

fn run_niri_state_probe() -> SysDebugProbeResult {
    let start = Instant::now();
    let Some(bin) = resolve_system_binary(&["/usr/bin/niri", "/usr/local/bin/niri"]) else {
        return unavailable_result(SysDebugProbe::NiriState, "niri", start.elapsed().as_millis() as u64);
    };
    let (rc_val, out_val, _) = run_fixed_command(&bin, &["validate"], DEFAULT_PROBE_TIMEOUT_SECS);
    let (rc_ws, out_ws, _) = run_fixed_command(&bin, &["msg", "workspaces"], 5);
    let (rc_win, out_win, _) = run_fixed_command(&bin, &["msg", "windows"], 5);
    let elapsed = start.elapsed().as_millis() as u64;

    let mut repairs = Vec::new();
    let (status, summary) = if rc_val != 0 {
        repairs.push(SysRepairProposal {
            id: "niri-reconcile".to_string(),
            title: t("SolarUI kabuk ve Niri durumunu onar", "Reconcile SolarUI shell & Niri state").to_string(),
            description: t(
                "Kabuk denetleyicisi ile Niri yapılandırmasını doğrular.",
                "Validates and reconciles active shell state with Niri.",
            )
            .to_string(),
            command: "solar-shell supervisor reconcile".to_string(),
            requires_polkit: false,
            recommends_snapshot: false,
        });
        (
            "error".to_string(),
            t("Niri yapılandırma doğrulaması başarısız (niri validate)", "Niri config validation failed").to_string(),
        )
    } else if rc_ws == 0 {
        let win_cnt = out_win.lines().filter(|l| l.starts_with("Window ID ")).count();
        (
            "ok".to_string(),
            if ui_lang().is_en() {
                format!("Niri config valid · {} open window(s)", win_cnt)
            } else {
                format!("Niri yapılandırması geçerli · {} açık pencere", win_cnt)
            },
        )
    } else {
        (
            "ok".to_string(),
            t("Niri yapılandırması geçerli (oturum dışı)", "Niri config valid (no active socket)").to_string(),
        )
    };

    let combined = format!(
        "=== niri validate (rc={}) ===\n{}\n\n=== workspaces (rc={}) ===\n{}\n\n=== windows (rc={}) ===\n{}",
        rc_val,
        if out_val.is_empty() { "OK" } else { &out_val },
        rc_ws,
        out_ws,
        rc_win,
        out_win
    );

    SysDebugProbeResult {
        probe: SysDebugProbe::NiriState.as_str().to_string(),
        title: SysDebugProbe::NiriState.localized_title().to_string(),
        status,
        exit_code: rc_val,
        summary,
        output: truncate_utf8_capped(&combined, MAX_PROBE_OUTPUT_BYTES).0,
        duration_ms: elapsed,
        repair_suggestions: repairs,
    }
}

fn run_storage_btrfs_probe() -> SysDebugProbeResult {
    let start = Instant::now();
    let Some(df_bin) = resolve_system_binary(&["/usr/bin/df"]) else {
        return unavailable_result(SysDebugProbe::StorageBtrfs, "df", start.elapsed().as_millis() as u64);
    };
    let (rc_df, out_df, _) = run_fixed_command(
        &df_bin,
        &["-hT", "/", "/boot"],
        DEFAULT_PROBE_TIMEOUT_SECS,
    );
    let btrfs_txt = resolve_system_binary(&["/usr/sbin/btrfs", "/usr/bin/btrfs"])
        .map(|b| run_fixed_command(&b, &["filesystem", "df", "/"], 8).1)
        .unwrap_or_default();
    let elapsed = start.elapsed().as_millis() as u64;

    // Detect >= 90% usage on / or /boot
    let mut high_usage = false;
    for line in out_df.lines().skip(1) {
        for tok in line.split_whitespace() {
            if let Some(pct_str) = tok.strip_suffix('%') {
                if let Ok(pct) = pct_str.parse::<u32>() {
                    if pct >= 90 {
                        high_usage = true;
                    }
                }
            }
        }
    }

    let mut repairs = Vec::new();
    let (status, summary) = if high_usage {
        repairs.push(SysRepairProposal {
            id: "btrfs-gc-dry-run".to_string(),
            title: t("Eski nesil temizleme önizlemesi (GC dry-run)", "Preview old generation cleanup (GC dry-run)").to_string(),
            description: t(
                "4 GOOD nesil ve aktif nesil korunarak silinebilecek eski snapshot alanını hesaplar.",
                "Calculates reclaimable snapshot space while keeping 4 GOOD generations and active boot.",
            )
            .to_string(),
            command: "blaze-bootctl gc --dry-run".to_string(),
            requires_polkit: false,
            recommends_snapshot: false,
        });
        (
            "warn".to_string(),
            t("Disk doluluğu %90 üzerinde (/ veya /boot)", "Disk usage >= 90% on / or /boot").to_string(),
        )
    } else {
        (
            "ok".to_string(),
            t("/ ve /boot depolama kapasitesi sağlıklı", "/ and /boot storage capacity healthy").to_string(),
        )
    };

    let combined = if btrfs_txt.trim().is_empty() {
        out_df
    } else {
        format!("{}\n\n=== btrfs filesystem df / ===\n{}", out_df, btrfs_txt)
    };

    SysDebugProbeResult {
        probe: SysDebugProbe::StorageBtrfs.as_str().to_string(),
        title: SysDebugProbe::StorageBtrfs.localized_title().to_string(),
        status,
        exit_code: rc_df,
        summary,
        output: truncate_utf8_capped(&combined, MAX_PROBE_OUTPUT_BYTES).0,
        duration_ms: elapsed,
        repair_suggestions: repairs,
    }
}

fn run_security_sentinel_probe() -> SysDebugProbeResult {
    let start = Instant::now();
    let Some(bin) = resolve_system_binary(&["/usr/bin/blaze-sentinel", "/usr/local/bin/blaze-sentinel"])
    else {
        return unavailable_result(SysDebugProbe::SecuritySentinel, "blaze-sentinel", start.elapsed().as_millis() as u64);
    };
    let (rc, out, timed_out) = run_fixed_command(&bin, &["status", "--json"], DEFAULT_PROBE_TIMEOUT_SECS);
    let elapsed = start.elapsed().as_millis() as u64;
    let status = if !timed_out && rc == 0 { "ok" } else { "warn" }.to_string();
    let summary = if let Ok(val) = serde_json::from_str::<serde_json::Value>(&out) {
        if let Some(score) = val.get("score").or_else(|| val.get("posture_score")).and_then(|v| v.as_u64()) {
            if ui_lang().is_en() {
                format!("Security posture score: {}", score)
            } else {
                format!("Güvenlik duruş puanı: {}", score)
            }
        } else if let Some(st) = val.get("status").and_then(|v| v.as_str()) {
            format!("Sentinel: {}", st)
        } else {
            t("Blaze Sentinel güvenlik raporu hazır", "Blaze Sentinel posture report ready").to_string()
        }
    } else if rc == 0 {
        t("Blaze Sentinel güvenlik kontrolü tamamlandı", "Blaze Sentinel check completed").to_string()
    } else {
        t("Blaze Sentinel uyarı döndürdü", "Blaze Sentinel returned warnings").to_string()
    };
    SysDebugProbeResult {
        probe: SysDebugProbe::SecuritySentinel.as_str().to_string(),
        title: SysDebugProbe::SecuritySentinel.localized_title().to_string(),
        status,
        exit_code: rc,
        summary,
        output: out,
        duration_ms: elapsed,
        repair_suggestions: Vec::new(),
    }
}

/// Runs a single deterministic OS diagnostic probe.
pub fn run_probe(probe: SysDebugProbe) -> SysDebugProbeResult {
    match probe {
        SysDebugProbe::Doctor => run_doctor_probe(),
        SysDebugProbe::BootState => run_boot_state_probe(),
        SysDebugProbe::Generations => run_generations_probe(),
        SysDebugProbe::FailedUnits => run_failed_units_probe(),
        SysDebugProbe::JournalErrors => run_journal_errors_probe(),
        SysDebugProbe::Coredumps => run_coredumps_probe(),
        SysDebugProbe::SelinuxAvc => run_selinux_avc_probe(),
        SysDebugProbe::NiriState => run_niri_state_probe(),
        SysDebugProbe::StorageBtrfs => run_storage_btrfs_probe(),
        SysDebugProbe::SecuritySentinel => run_security_sentinel_probe(),
        SysDebugProbe::FullReport => {
            let start = Instant::now();
            let all = run_full_sysdoctor_snapshot();
            let errs = all.iter().filter(|r| r.status == "error").count();
            let warns = all.iter().filter(|r| r.status == "warn").count();
            let oks = all.iter().filter(|r| r.status == "ok").count();
            let repairs: Vec<SysRepairProposal> = all
                .iter()
                .flat_map(|r| r.repair_suggestions.clone())
                .collect();
            let formatted = format_sysdoctor_for_prompt(&all);
            SysDebugProbeResult {
                probe: SysDebugProbe::FullReport.as_str().to_string(),
                title: SysDebugProbe::FullReport.localized_title().to_string(),
                status: if errs > 0 {
                    "error"
                } else if warns > 0 {
                    "warn"
                } else {
                    "ok"
                }
                .to_string(),
                exit_code: if errs > 0 { 1 } else { 0 },
                summary: if ui_lang().is_en() {
                    format!("{} OK · {} warn · {} error", oks, warns, errs)
                } else {
                    format!("{} sağlıklı · {} uyarı · {} hata", oks, warns, errs)
                },
                output: truncate_utf8_capped(&formatted, MAX_PROBE_OUTPUT_BYTES).0,
                duration_ms: start.elapsed().as_millis() as u64,
                repair_suggestions: repairs,
            }
        }
    }
}

/// Runs all 10 individual OS probes concurrently so the full SysDoctor snapshot completes fast.
pub fn run_full_sysdoctor_snapshot() -> Vec<SysDebugProbeResult> {
    std::thread::scope(|s| {
        let handles: Vec<_> = SysDebugProbe::ALL_INDIVIDUAL
            .iter()
            .copied()
            .map(|p| s.spawn(move || run_probe(p)))
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join().unwrap_or_else(|_| SysDebugProbeResult {
                    probe: "internal".to_string(),
                    title: "Probe Thread".to_string(),
                    status: "error".to_string(),
                    exit_code: -1,
                    summary: "Probe thread panicked".to_string(),
                    output: String::new(),
                    duration_ms: 0,
                    repair_suggestions: Vec::new(),
                })
            })
            .collect()
    })
}

/// Formats SysDoctor scan results cleanly for LLM analysis (Persephone / Stolas / Köz).
pub fn format_sysdoctor_for_prompt(results: &[SysDebugProbeResult]) -> String {
    let mut out = String::new();
    out.push_str("=== BLAZE SYSDOCTOR DIAGNOSTIC SNAPSHOT ===\n");
    for r in results {
        out.push_str(&format!(
            "\n[{}] {} (status={}, rc={}, {}ms)\nSummary: {}\n",
            r.probe, r.title, r.status, r.exit_code, r.duration_ms, r.summary
        ));
        if !r.output.trim().is_empty() && r.status != "ok" {
            let preview: String = r.output.chars().take(1200).collect();
            out.push_str(&preview);
            out.push('\n');
        } else if !r.output.trim().is_empty()
            && matches!(
                r.probe.as_str(),
                "boot_state" | "storage_btrfs" | "security_sentinel"
            )
        {
            let preview: String = r.output.chars().take(600).collect();
            out.push_str(&preview);
            out.push('\n');
        }
        if !r.repair_suggestions.is_empty() {
            out.push_str("Guided Repairs (approval required):\n");
            for rep in &r.repair_suggestions {
                out.push_str(&format!("  - {}: `{}`\n", rep.title, rep.command));
            }
        }
    }
    out
}

/// CLI entrypoint: `solar-shell sysdebug [report|probe <name>|list] [--json]`
pub fn run_sysdebug_cli(args: &[String]) -> Result<(), String> {
    let as_json = args.iter().any(|a| a == "--json");
    let positional: Vec<&str> = args
        .iter()
        .skip(2)
        .filter(|a| !a.starts_with('-'))
        .map(|s| s.as_str())
        .collect();

    match positional.first().copied().unwrap_or("report") {
        "list" => {
            if as_json {
                let names: Vec<&str> = SysDebugProbe::ALL_INDIVIDUAL
                    .iter()
                    .map(|p| p.as_str())
                    .collect();
                println!(
                    "{}",
                    serde_json::to_string_pretty(&names).unwrap_or_else(|_| "[]".to_string())
                );
            } else {
                for p in SysDebugProbe::ALL_INDIVIDUAL {
                    println!("{:<18} {}", p.as_str(), p.localized_title());
                }
            }
            Ok(())
        }
        "probe" => {
            let Some(name) = positional.get(1) else {
                return Err("Usage: solar-shell sysdebug probe <name> [--json]".to_string());
            };
            let Some(probe) = parse_probe_name(name) else {
                return Err(format!(
                    "Unknown sysdebug probe '{}'. Use `solar-shell sysdebug list`.",
                    name
                ));
            };
            let res = run_probe(probe);
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&res).map_err(|e| e.to_string())?
                );
            } else {
                println!(
                    "[{}] {} — {} (status={}, rc={}, {}ms)\n{}",
                    res.probe, res.title, res.summary, res.status, res.exit_code, res.duration_ms, res.output
                );
            }
            Ok(())
        }
        "report" | "full" => {
            let results = run_full_sysdoctor_snapshot();
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&results).map_err(|e| e.to_string())?
                );
            } else {
                println!("{}", format_sysdoctor_for_prompt(&results));
            }
            Ok(())
        }
        other => Err(format!(
            "Unknown sysdebug subcommand '{}'. Valid: report, probe <name>, list",
            other
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_probe_aliases_tr_and_en() {
        assert_eq!(parse_probe_name("doctor"), Some(SysDebugProbe::Doctor));
        assert_eq!(parse_probe_name("doktor"), Some(SysDebugProbe::Doctor));
        assert_eq!(parse_probe_name("onyukleme"), Some(SysDebugProbe::BootState));
        assert_eq!(parse_probe_name("nesiller"), Some(SysDebugProbe::Generations));
        assert_eq!(parse_probe_name("servisler"), Some(SysDebugProbe::FailedUnits));
        assert_eq!(parse_probe_name("gunluk"), Some(SysDebugProbe::JournalErrors));
        assert_eq!(parse_probe_name("cokmeler"), Some(SysDebugProbe::Coredumps));
        assert_eq!(parse_probe_name("avc"), Some(SysDebugProbe::SelinuxAvc));
        assert_eq!(parse_probe_name("niri"), Some(SysDebugProbe::NiriState));
        assert_eq!(parse_probe_name("btrfs"), Some(SysDebugProbe::StorageBtrfs));
        assert_eq!(parse_probe_name("guvenlik"), Some(SysDebugProbe::SecuritySentinel));
        assert_eq!(parse_probe_name("rapor"), Some(SysDebugProbe::FullReport));
        assert_eq!(parse_probe_name("nonexistent_probe"), None);
    }

    #[test]
    fn redacts_tokens_api_keys_passwords_hashes_and_pem_blocks() {
        let raw = "\
Authorization: Bearer secret_jwt_token_1234567890
github_pat_11ABCDE1234567890abcdef
ghp_99887766554433221100aabbccdd
AIzaSyD-1234567890abcdefXYZ
sk-ant-api03-abcdef1234567890
figd_secret_figma_token_999
\"access_token\": \"my_secret_oauth_token\"
password=SuperSecretPass!
root:$6$saltsalt$hashedpasswordvalue12345:19999:0:99999:7:::
-----BEGIN RSA PRIVATE KEY-----
MIIEpAIBAAKCAQEAsupersecretkeybytes
-----END RSA PRIVATE KEY-----
Normal safe log line: systemd started OK.";

        let clean = redact_sensitive_diagnostics(raw);
        assert!(!clean.contains("secret_jwt_token_1234567890"));
        assert!(!clean.contains("github_pat_11ABCDE"));
        assert!(!clean.contains("ghp_99887766"));
        assert!(!clean.contains("AIzaSyD-1234567890"));
        assert!(!clean.contains("sk-ant-api03"));
        assert!(!clean.contains("figd_secret_figma"));
        assert!(!clean.contains("my_secret_oauth_token"));
        assert!(!clean.contains("SuperSecretPass!"));
        assert!(!clean.contains("hashedpasswordvalue12345"));
        assert!(!clean.contains("supersecretkeybytes"));
        assert!(clean.contains("[REDACTED_PRIVATE_KEY]"));
        assert!(clean.contains("[REDACTED_TOKEN]"));
        assert!(clean.contains("[REDACTED_HASH]"));
        assert!(clean.contains("Normal safe log line: systemd started OK."));
    }

    #[test]
    fn utf8_truncation_handles_turkish_multibyte_boundaries() {
        let sample = "Şğüöçıİ ".repeat(3000);
        let (capped, truncated) = truncate_utf8_capped(&sample, 100);
        assert!(truncated);
        assert!(capped.contains("[output truncated"));
        assert!(std::str::from_utf8(capped.as_bytes()).is_ok());
    }

    #[test]
    fn systemd_unit_validation_blocks_shell_injection() {
        assert!(is_valid_systemd_unit_name("pipewire.service"));
        assert!(is_valid_systemd_unit_name("user@1000.service"));
        assert!(!is_valid_systemd_unit_name("foo.service; rm -rf /"));
        assert!(!is_valid_systemd_unit_name("$(whoami).service"));
        assert!(!is_valid_systemd_unit_name("--root=/etc"));

        let fake_failed = "\
* pipewire.service loaded failed failed PipeWire Multimedia Service
* bad;id.service loaded failed failed Injection Attempt
";
        let repairs = extract_failed_unit_repairs(fake_failed, true);
        assert_eq!(repairs.len(), 1);
        assert_eq!(repairs[0].command, "systemctl --user restart pipewire.service");
        assert!(!repairs[0].requires_polkit);
    }

    #[test]
    fn probe_result_json_roundtrip_works() {
        let res = SysDebugProbeResult {
            probe: "doctor".to_string(),
            title: "Blaze Doctor Check".to_string(),
            status: "ok".to_string(),
            exit_code: 0,
            summary: "9 OK".to_string(),
            output: "clean".to_string(),
            duration_ms: 42,
            repair_suggestions: vec![],
        };
        let json = serde_json::to_string(&res).expect("serialize");
        let back: SysDebugProbeResult = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(res, back);
    }
}
