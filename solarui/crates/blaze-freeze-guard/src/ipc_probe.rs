//! Dynamic Niri IPC probe (1.5 s bounded timeout), multi-signal lock detector,
//! and `logind` `PrepareForSleep` subscription for Blaze Freeze-Guard.

use crate::detector::FocusedWindowSnapshot;
use crate::proc_inspector::is_game_window_hint;
use niri_ipc::{Request, Response};
use solar_common::get_solar_runtime_dir;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

const IPC_TIMEOUT: Duration = Duration::from_millis(1500);

/// Dynamically discovers the active Niri IPC socket on every poll cycle
/// (never relies solely on startup `NIRI_SOCKET` env var).
pub fn discover_active_niri_socket() -> Option<PathBuf> {
    if let Ok(p) = solar_niri::find_niri_socket() {
        return Some(p);
    }
    if let Ok(rd) = std::env::var("XDG_RUNTIME_DIR") {
        // Fallback: check if any niri*.sock exists on disk (even if wedged and connect() blocks/fails)
        let dir = Path::new(&rd);
        if let Ok(entries) = fs::read_dir(dir) {
            let mut socks: Vec<(std::time::SystemTime, PathBuf)> = entries
                .flatten()
                .filter_map(|e| {
                    let n = e.file_name();
                    let s = n.to_string_lossy();
                    if s.starts_with("niri") && s.ends_with(".sock") {
                        let mt = e
                            .metadata()
                            .and_then(|m| m.modified())
                            .unwrap_or(std::time::UNIX_EPOCH);
                        Some((mt, e.path()))
                    } else {
                        None
                    }
                })
                .collect();
            socks.sort_by(|a, b| b.0.cmp(&a.0));
            if let Some((_, p)) = socks.into_iter().next() {
                return Some(p);
            }
        }
    }
    None
}

fn send_niri_request_bounded(sock_path: &Path, req: &Request) -> Option<Response> {
    let mut stream = UnixStream::connect(sock_path).ok()?;
    stream.set_read_timeout(Some(IPC_TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(IPC_TIMEOUT)).ok()?;

    let mut line = serde_json::to_string(req).ok()?;
    line.push('\n');
    stream.write_all(line.as_bytes()).ok()?;
    stream.flush().ok()?;

    let mut reader = BufReader::new(stream);
    let mut resp_line = String::new();
    let n = reader.read_line(&mut resp_line).ok()?;
    if n == 0 {
        return None;
    }
    let reply: Result<Response, String> = serde_json::from_str(&resp_line).ok()?;
    reply.ok()
}

/// Probes Niri IPC with a strict 1.5 s read/write timeout.
/// Returns `(ipc_ok, focused_window_snapshot)`.
pub fn probe_niri_ipc(sock_path: &Path) -> (bool, Option<FocusedWindowSnapshot>) {
    let Some(Response::Version(_)) = send_niri_request_bounded(sock_path, &Request::Version) else {
        return (false, None);
    };
    let focused = match send_niri_request_bounded(sock_path, &Request::FocusedWindow) {
        Some(Response::FocusedWindow(Some(w))) => {
            let is_game = is_game_window_hint(w.app_id.as_deref(), w.title.as_deref());
            Some(FocusedWindowSnapshot {
                pid: w.pid.and_then(|p| u32::try_from(p).ok()),
                app_id: w.app_id,
                title: w.title,
                is_game,
            })
        }
        _ => None,
    };
    (true, focused)
}

/// Pure classifier for active screen-locker processes owned by the user.
pub fn is_locker_process(comm: &str, cmdline: &str) -> bool {
    let c = comm.trim().to_ascii_lowercase();
    let cmd = cmdline.to_ascii_lowercase();
    if matches!(c.as_str(), "solar-lock" | "swaylock" | "gtklock" | "hyprlock") {
        return true;
    }
    if c == "quickshell" && (cmd.contains("blaze-lock") || cmd.contains("/lock/")) {
        return true;
    }
    false
}

fn has_active_user_locker_process() -> bool {
    use std::os::unix::fs::MetadataExt;
    let uid = unsafe { libc::geteuid() };
    let Ok(entries) = fs::read_dir("/proc") else {
        return false;
    };
    for entry in entries.flatten() {
        let Ok(_pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let p = entry.path();
        if fs::metadata(&p).map_or(true, |m| m.uid() != uid) {
            continue;
        }
        let Ok(comm) = fs::read_to_string(p.join("comm")) else {
            continue;
        };
        let c = comm.trim();
        if matches!(c, "solar-lock" | "swaylock" | "gtklock" | "hyprlock") {
            return true;
        }
        if c == "quickshell" {
            let raw_cmd = fs::read(p.join("cmdline")).unwrap_or_default();
            let cmd = raw_cmd
                .split(|&b| b == 0)
                .filter(|s| !s.is_empty())
                .map(|s| String::from_utf8_lossy(s).to_string())
                .collect::<Vec<_>>()
                .join(" ");
            if is_locker_process(c, &cmd) {
                return true;
            }
        }
    }
    false
}

/// Multi-signal lock-screen check:
/// 1. Patched Niri's `$XDG_RUNTIME_DIR/solar/niri-pointer-state.json` (`session_locked`)
/// 2. Active user-owned locker processes (`solar-lock`, `swaylock`, `gtklock`, `quickshell` lock)
/// 3. Optional `logind` `LockedHint=yes` check (checked only when `check_logind == true` to avoid 1 Hz subprocess churn)
pub fn is_session_locked_now(check_logind: bool) -> bool {
    let state_path = get_solar_runtime_dir().join("niri-pointer-state.json");
    if let Ok(raw) = fs::read_to_string(&state_path) {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
            if val
                .get("session_locked")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                return true;
            }
        }
    }

    if has_active_user_locker_process() {
        return true;
    }

    if check_logind {
        let sid = std::env::var("XDG_SESSION_ID")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                let uid = unsafe { libc::geteuid() }.to_string();
                let out = std::process::Command::new("/usr/bin/loginctl")
                    .args(["show-user", &uid, "-p", "Display", "--value"])
                    .output()
                    .ok()?;
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if s.is_empty() { None } else { Some(s) }
            });
        if let Some(sid) = sid {
            if let Ok(out) = std::process::Command::new("/usr/bin/loginctl")
                .args(["show-session", sid.trim(), "-p", "LockedHint", "--value"])
                .output()
            {
                if String::from_utf8_lossy(&out.stdout).trim() == "yes" {
                    return true;
                }
            }
        }
    }

    false
}

/// Spawns a background task subscribed to `org.freedesktop.login1.Manager.PrepareForSleep(bool)`
/// so suspend transitions suppress Freeze-Guard cleanly without relying on wall-clock delta alone.
pub fn spawn_logind_sleep_watcher(sleeping_flag: Arc<AtomicBool>) {
    tokio::spawn(async move {
        let Ok(conn) = zbus::Connection::system().await else {
            return;
        };
        let Ok(proxy) = zbus::Proxy::new(
            &conn,
            "org.freedesktop.login1",
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
        )
        .await
        else {
            return;
        };
        let Ok(mut stream) = proxy.receive_signal("PrepareForSleep").await else {
            return;
        };
        use futures_util::StreamExt;
        while let Some(msg) = stream.next().await {
            if let Ok(going_to_sleep) = msg.body().deserialize::<bool>() {
                sleeping_flag.store(going_to_sleep, Ordering::Relaxed);
            }
        }
    });
}
