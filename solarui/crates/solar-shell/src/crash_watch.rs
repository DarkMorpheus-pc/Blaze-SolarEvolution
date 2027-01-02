//! Proactive Userspace Process Crash (`systemd-coredump`) & Kernel/Systemd OOM (`oom-kill`)
//! Guardian (`solar-shell crash-watch`).
//!
//! Zero extra binary footprint (~2-4 MiB resident inside `solar-shell`), storm-deduplicated,
//! stores bounded structured history under `$XDG_STATE_HOME/solarui/crash-watch/events.jsonl`
//! (`0700` dir, `0600` file), and notifies the user cleanly in TR/EN.

use anyhow::Result;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use solar_common::{t, SolarConfig};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tracing::{info, warn};

const MAX_STORED_EVENTS: usize = 25;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrashEventRecord {
    pub timestamp_utc: String,
    /// "coredump" | "oom"
    pub kind: String,
    pub process_name: String,
    pub pid: u32,
    pub signal_or_reason: String,
    pub unit: String,
    pub summary: String,
}

pub fn crash_watch_dir() -> PathBuf {
    if let Ok(state) = std::env::var("XDG_STATE_HOME") {
        let trimmed = state.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("solarui").join("crash-watch");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let trimmed = home.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed)
                .join(".local")
                .join("state")
                .join("solarui")
                .join("crash-watch");
        }
    }
    let uid = unsafe { libc::geteuid() };
    PathBuf::from(format!("/run/user/{uid}/solarui-crash-watch"))
}

pub fn crash_events_path() -> PathBuf {
    crash_watch_dir().join("events.jsonl")
}

pub fn load_recent_crash_events(limit: usize) -> Vec<CrashEventRecord> {
    load_recent_crash_events_from(&crash_events_path(), limit)
}

fn read_regular_nofollow(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() {
        return None;
    }
    let mut f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .ok()?;
    let mut buf = String::new();
    f.read_to_string(&mut buf).ok()?;
    Some(buf)
}

pub fn load_recent_crash_events_from(path: &Path, limit: usize) -> Vec<CrashEventRecord> {
    let Some(raw) = read_regular_nofollow(path) else {
        return Vec::new();
    };
    let mut parsed: Vec<CrashEventRecord> = raw
        .lines()
        .filter_map(|l| serde_json::from_str::<CrashEventRecord>(l).ok())
        .collect();
    parsed.reverse();
    parsed.truncate(limit);
    parsed
}

pub fn append_crash_event_to(path: &Path, ev: &CrashEventRecord) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
        if fs::symlink_metadata(parent)?.file_type().is_symlink() {
            anyhow::bail!("refusing symlinked crash-watch state directory");
        }
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
    }
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            anyhow::bail!("refusing symlinked crash-watch events file");
        }
    }
    let mut existing: Vec<CrashEventRecord> = read_regular_nofollow(path)
        .map(|s| {
            s.lines()
                .filter_map(|l| serde_json::from_str::<CrashEventRecord>(l).ok())
                .collect()
        })
        .unwrap_or_default();
    existing.push(ev.clone());
    if existing.len() > MAX_STORED_EVENTS {
        let drop_n = existing.len() - MAX_STORED_EVENTS;
        existing.drain(0..drop_n);
    }
    let tmp = path.with_extension(format!("jsonl.tmp.{}", std::process::id()));
    let _ = fs::remove_file(&tmp);
    {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .custom_flags(libc::O_NOFOLLOW)
            .mode(0o600)
            .open(&tmp)?;
        for item in &existing {
            let line = serde_json::to_string(item)?;
            writeln!(f, "{line}")?;
        }
        f.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

fn val_as_string(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Array(arr)) => {
            let bytes: Option<Vec<u8>> = arr
                .iter()
                .map(|x| x.as_u64().and_then(|u| u8::try_from(u).ok()))
                .collect();
            bytes
                .map(|b| String::from_utf8_lossy(&b).trim().to_string())
                .unwrap_or_default()
        }
        _ => String::new(),
    }
}

/// Parses a single `journalctl -o json` line into a `CrashEventRecord` if it represents
/// an application/daemon coredump or a kernel / `systemd-oomd` out-of-memory kill.
pub fn parse_journal_json_line(line: &str) -> Option<CrashEventRecord> {
    let trimmed = line.trim();
    if trimmed.is_empty() || !trimmed.starts_with('{') {
        return None;
    }
    let obj: Value = serde_json::from_str(trimmed).ok()?;
    let ident = val_as_string(obj.get("SYSLOG_IDENTIFIER"));
    let transport = val_as_string(obj.get("_TRANSPORT"));
    let msg = val_as_string(obj.get("MESSAGE"));
    let ts = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();

    if ident == "systemd-coredump" {
        let comm = {
            let c = val_as_string(obj.get("COREDUMP_COMM"));
            if !c.is_empty() {
                c
            } else {
                extract_coredump_comm_from_msg(&msg)?
            }
        };
        let pid_str = val_as_string(obj.get("COREDUMP_PID"));
        let pid = pid_str.parse::<u32>().unwrap_or(0);
        let sig_name = {
            let s = val_as_string(obj.get("COREDUMP_SIGNAL_NAME"));
            if !s.is_empty() {
                s
            } else {
                let n = val_as_string(obj.get("COREDUMP_SIGNAL"));
                if !n.is_empty() {
                    format!("SIG{n}")
                } else {
                    "SIGSEGV".to_string()
                }
            }
        };
        let unit = {
            let u = val_as_string(obj.get("COREDUMP_USER_UNIT"));
            if !u.is_empty() {
                u
            } else {
                val_as_string(obj.get("COREDUMP_UNIT"))
            }
        };
        let summary = format!("{comm} beklenmedik biçimde sonlandı ({sig_name})");
        return Some(CrashEventRecord {
            timestamp_utc: ts,
            kind: "coredump".to_string(),
            process_name: comm,
            pid,
            signal_or_reason: sig_name,
            unit,
            summary,
        });
    }

    // Kernel OOM killer or systemd-oomd kill event
    if (transport == "kernel" || ident == "kernel")
        && (msg.contains("Out of memory: Killed process ") || msg.contains("oom-kill:"))
    {
        let (pid, comm) = extract_kernel_oom_target(&msg).unwrap_or((0, "process".to_string()));
        let summary = format!("Bellek taşması (OOM) nedeniyle {comm} sonlandırıldı");
        return Some(CrashEventRecord {
            timestamp_utc: ts,
            kind: "oom".to_string(),
            process_name: comm,
            pid,
            signal_or_reason: "kernel-oom".to_string(),
            unit: "kernel".to_string(),
            summary,
        });
    }

    if ident == "systemd-oomd" && (msg.contains("Killed ") || msg.contains(" due to memory ")) {
        let target = msg
            .split_whitespace()
            .nth(1)
            .unwrap_or("cgroup")
            .trim_matches(|c| c == '\'' || c == '"' || c == ',')
            .to_string();
        let summary = format!("systemd-oomd bellek baskısı nedeniyle {target} birimini durdurdu");
        return Some(CrashEventRecord {
            timestamp_utc: ts,
            kind: "oom".to_string(),
            process_name: target.clone(),
            pid: 0,
            signal_or_reason: "systemd-oomd".to_string(),
            unit: target,
            summary,
        });
    }

    None
}

fn extract_coredump_comm_from_msg(msg: &str) -> Option<String> {
    // Example: "Process 12345 (foo-app) of user 1000 dumped core."
    let idx = msg.find("Process ")?;
    let after = &msg[idx + 8..];
    let open = after.find('(')?;
    let close = after[open + 1..].find(')')?;
    let comm = after[open + 1..open + 1 + close].trim();
    if comm.is_empty() {
        None
    } else {
        Some(comm.to_string())
    }
}

fn extract_kernel_oom_target(msg: &str) -> Option<(u32, String)> {
    // Example: "Out of memory: Killed process 4812 (chromium) total-vm:..."
    if let Some(idx) = msg.find("Killed process ") {
        let rest = &msg[idx + 15..];
        let pid_part = rest.split_whitespace().next().unwrap_or("0");
        let pid = pid_part.parse::<u32>().unwrap_or(0);
        if let Some(open) = rest.find('(') {
            if let Some(close) = rest[open + 1..].find(')') {
                let comm = rest[open + 1..open + 1 + close].trim().to_string();
                if !comm.is_empty() {
                    return Some((pid, comm));
                }
            }
        }
        return Some((pid, "process".to_string()));
    }
    None
}

fn notify_user(ev: &CrashEventRecord) {
    let (title, body, urgency) = if ev.kind == "oom" {
        (
            t(
                "SolarUI Bellek Koruması (OOM)",
                "SolarUI Memory Protection (OOM)",
            ),
            format!(
                "{} (PID {}). {}",
                ev.process_name,
                ev.pid,
                t(
                    "Sistem donmasını önlemek için aşırı bellek kullanan süreç durduruldu.",
                    "High-memory process was stopped to prevent desktop freeze."
                )
            ),
            "critical",
        )
    } else {
        (
            t("Uygulama Çökmesi Algılandı", "Application Crash Detected"),
            format!(
                "{} ({}) — {}",
                ev.process_name,
                ev.signal_or_reason,
                t(
                    "Olay Sistem Sağlığı günlüğüne kaydedildi.",
                    "Incident logged in System Health."
                )
            ),
            "normal",
        )
    };

    let _ = Command::new("/usr/bin/notify-send")
        .args([
            "-a",
            "SolarUI Crash Watch",
            "-u",
            urgency,
            "-i",
            "dialog-warning-symbolic",
            title,
            &body,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

pub fn run_daemon_blocking() -> Result<()> {
    info!("SolarUI Crash & OOM Watch daemon started");
    let mut last_seen: HashMap<(String, String), Instant> = HashMap::new();
    let events_file = crash_events_path();

    loop {
        let cfg = SolarConfig::load().crash_watch;
        if !cfg.enabled {
            std::thread::sleep(Duration::from_secs(5));
            continue;
        }

        let mut child = match Command::new("/usr/bin/journalctl")
            .args(["-f", "-n", "0", "-o", "json"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                warn!("journalctl spawn failed in crash-watch: {e}");
                std::thread::sleep(Duration::from_secs(10));
                continue;
            }
        };

        if let Some(stdout) = child.stdout.take() {
            let reader = BufReader::new(stdout);
            for line_res in reader.lines() {
                let Ok(line) = line_res else { break };
                let Some(ev) = parse_journal_json_line(&line) else {
                    continue;
                };
                // Ignore self to prevent recursive alerts
                if ev.process_name == "solar-crash-wat" {
                    continue;
                }
                let live_cfg = SolarConfig::load().crash_watch;
                if !live_cfg.enabled {
                    continue;
                }
                if ev.kind == "coredump" && !live_cfg.notify_coredump {
                    continue;
                }
                if ev.kind == "oom" && !live_cfg.notify_oom {
                    continue;
                }

                let key = (ev.kind.clone(), ev.process_name.clone());
                let dedup = Duration::from_secs(live_cfg.dedup_window_secs.clamp(5, 600));
                let now = Instant::now();
                if let Some(prev) = last_seen.get(&key) {
                    if now.duration_since(*prev) < dedup {
                        continue;
                    }
                }
                last_seen.insert(key, now);
                let _ = append_crash_event_to(&events_file, &ev);
                notify_user(&ev);
            }
        }
        let _ = child.wait();
        std::thread::sleep(Duration::from_secs(3));
    }
}

pub async fn run_cli(args: &[String]) -> Result<()> {
    let sub = args.first().map(|s| s.as_str()).unwrap_or("status");
    let json_mode = args.iter().any(|a| a == "--json");
    match sub {
        "daemon" => tokio::task::spawn_blocking(run_daemon_blocking).await?,
        "status" => {
            let cfg = SolarConfig::load().crash_watch;
            let events = load_recent_crash_events(5);
            if json_mode {
                let payload = serde_json::json!({
                    "enabled": cfg.enabled,
                    "notify_coredump": cfg.notify_coredump,
                    "notify_oom": cfg.notify_oom,
                    "dedup_window_secs": cfg.dedup_window_secs,
                    "recent_incidents": events.len(),
                    "events_path": crash_events_path().display().to_string(),
                });
                println!("{}", serde_json::to_string_pretty(&payload)?);
            } else {
                println!(
                    "SolarUI Crash Watch: enabled={} (coredump={}, oom={}, recent={})",
                    cfg.enabled,
                    cfg.notify_coredump,
                    cfg.notify_oom,
                    events.len()
                );
            }
            Ok(())
        }
        "list" => {
            let events = load_recent_crash_events(MAX_STORED_EVENTS);
            if json_mode {
                println!("{}", serde_json::to_string_pretty(&events)?);
            } else if events.is_empty() {
                println!("Kayitli cokme veya OOM olayi yok.");
            } else {
                for ev in events {
                    println!(
                        "{} [{}] {} (pid={}, {})",
                        ev.timestamp_utc, ev.kind, ev.process_name, ev.pid, ev.signal_or_reason
                    );
                }
            }
            Ok(())
        }
        "clear" => {
            let p = crash_events_path();
            if p.exists() {
                let _ = fs::remove_file(p);
            }
            if json_mode {
                println!("{{\"cleared\":true}}");
            } else {
                println!("Crash Watch gecmisi temizlendi.");
            }
            Ok(())
        }
        _ => {
            println!("Usage: solar-shell crash-watch {{daemon|status|list|clear}} [--json]");
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn parses_systemd_coredump_journal_json() {
        let raw = r#"{"SYSLOG_IDENTIFIER":"systemd-coredump","COREDUMP_COMM":"dolphin","COREDUMP_PID":"9142","COREDUMP_SIGNAL_NAME":"SIGSEGV","COREDUMP_USER_UNIT":"app-dolphin.service","MESSAGE":"Process 9142 (dolphin) of user 1000 dumped core."}"#;
        let ev = parse_journal_json_line(raw).expect("should parse coredump");
        assert_eq!(ev.kind, "coredump");
        assert_eq!(ev.process_name, "dolphin");
        assert_eq!(ev.pid, 9142);
        assert_eq!(ev.signal_or_reason, "SIGSEGV");
        assert_eq!(ev.unit, "app-dolphin.service");
    }

    #[test]
    fn parses_kernel_oom_and_systemd_oomd_json() {
        let k_raw = r#"{"_TRANSPORT":"kernel","SYSLOG_IDENTIFIER":"kernel","MESSAGE":"Out of memory: Killed process 4812 (chromium) total-vm:12490000kB, anon-rss:4120000kB"}"#;
        let kev = parse_journal_json_line(k_raw).expect("should parse kernel oom");
        assert_eq!(kev.kind, "oom");
        assert_eq!(kev.process_name, "chromium");
        assert_eq!(kev.pid, 4812);

        let s_raw = r#"{"SYSLOG_IDENTIFIER":"systemd-oomd","MESSAGE":"Killed /user.slice/user-1000.slice/user@1000.service/app.slice/heavy.scope due to memory pressure"}"#;
        let sev = parse_journal_json_line(s_raw).expect("should parse systemd-oomd");
        assert_eq!(sev.kind, "oom");
        assert_eq!(sev.signal_or_reason, "systemd-oomd");
        assert!(sev.process_name.contains("heavy.scope"));
    }

    #[test]
    fn ignores_ordinary_journal_lines_and_caps_event_ring() {
        assert!(parse_journal_json_line(r#"{"SYSLOG_IDENTIFIER":"NetworkManager","MESSAGE":"link connected"}"#).is_none());

        let dir = TempDir::new().unwrap();
        let file = dir.path().join("events.jsonl");
        for i in 0..30u32 {
            let ev = CrashEventRecord {
                timestamp_utc: format!("2027-01-02T00:00:{i:02}Z"),
                kind: "coredump".to_string(),
                process_name: format!("app-{i}"),
                pid: 1000 + i,
                signal_or_reason: "SIGABRT".to_string(),
                unit: "user".to_string(),
                summary: "test".to_string(),
            };
            append_crash_event_to(&file, &ev).unwrap();
        }
        let recent = load_recent_crash_events_from(&file, 50);
        assert_eq!(recent.len(), MAX_STORED_EVENTS);
        assert_eq!(recent[0].process_name, "app-29");
    }
}
