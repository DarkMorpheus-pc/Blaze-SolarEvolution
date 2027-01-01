//! Safe `/proc` game-process classifier and surgical terminator for Blaze Freeze-Guard.
//!
//! Safety guarantees:
//! - Strict denylist forbidding termination of desktop compositors, shells, XWayland bridge
//!   (`xwayland-satellite`), browsers, terminals, editors, `steam` client UI, and system daemons.
//! - Verifies `/proc/<pid>/stat` field 22 (`starttime`) right before sending `SIGTERM`/`SIGKILL`
//!   to eliminate PID-reuse race conditions.
//! - NEVER sends `kill(-pgid, ...)` if `pgid` equals the desktop/session PGID.
//! - Terminates `wineserver` directly by matching `comm == "wineserver"` + matching `WINEPREFIX`
//!   in `/proc/<pid>/environ` rather than invoking mismatched host `/usr/bin/wineserver -k`.

use std::fs;
use std::path::Path;
use std::thread;
use std::time::Duration;

/// Processes that Freeze-Guard MUST NEVER classify or terminate as a game.
const STRICT_NON_GAME_DENYLIST: &[&str] = &[
    "niri",
    "quickshell",
    "noctalia",
    "solar-shell",
    "solar-session",
    "solar-core",
    "solar-settings",
    "solar-lock",
    "blaze-freeze-guard",
    "xwayland-satellite",
    "Xwayland",
    "steam",
    "steamwebhelper",
    "steam-runtime-launcher-service",
    "firefox",
    "chrome",
    "chromium",
    "brave",
    "vivaldi",
    "code",
    "codium",
    "cursor",
    "zed",
    "kitty",
    "alacritty",
    "ptyxis",
    "gnome-terminal",
    "konsole",
    "foot",
    "wezterm-gui",
    "nautilus",
    "dolphin",
    "systemd",
    "dbus-daemon",
    "dbus-broker",
    "pipewire",
    "wireplumber",
    "sddm",
    "gdm",
    "polkitd",
    "anaconda",
    "liveinst",
    "qemu-system-x86_64",
    "qemu-system-x86",
    "qemu-system-aarch64",
    "qemu-system-aar",
    "bsmd",
    "bsm-compositor",
    "bsm",
    "reims-ctl",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcCandidate {
    pub pid: u32,
    pub ppid: u32,
    pub pgid: i32,
    pub sid: i32,
    pub starttime: u64,
    pub comm: String,
    pub cmdline: String,
    pub wineprefix: Option<String>,
}

/// Parses `(ppid, pgid, sid, starttime)` from `/proc/<pid>/stat` safely handling spaces/parens in `comm`.
pub fn parse_proc_stat_fields(stat_content: &str) -> Option<(u32, i32, i32, u64)> {
    let close_paren = stat_content.rfind(')')?;
    let after = stat_content.get(close_paren + 2..)?;
    let fields: Vec<&str> = after.split_whitespace().collect();
    // After `(comm) `, index 0 is state (field 3), 1 is ppid (field 4), 2 is pgrp (field 5),
    // 3 is session (field 6), and 19 is starttime (field 22).
    if fields.len() <= 19 {
        return None;
    }
    let ppid = fields[1].parse::<u32>().ok()?;
    let pgid = fields[2].parse::<i32>().ok()?;
    let sid = fields[3].parse::<i32>().ok()?;
    let starttime = fields[19].parse::<u64>().ok()?;
    Some((ppid, pgid, sid, starttime))
}

pub fn extract_wineprefix_from_environ_bytes(raw: &[u8]) -> Option<String> {
    for entry in raw.split(|&b| b == 0) {
        if let Some(val) = entry.strip_prefix(b"WINEPREFIX=") {
            if let Ok(s) = std::str::from_utf8(val) {
                let t = s.trim();
                if !t.is_empty() {
                    return Some(t.to_string());
                }
            }
        }
    }
    None
}

/// Extracts basename from `argv[0]` or `/proc/<pid>/exe` (both Unix `/` and Windows `\`).
fn extract_exe_basename(path_or_argv0: &str) -> String {
    let first = path_or_argv0.split_whitespace().next().unwrap_or("").trim();
    let base = first
        .rsplit(|c| c == '/' || c == '\\')
        .next()
        .unwrap_or(first);
    base.trim_end_matches(" (deleted)").to_string()
}

/// Pure classifier determining whether a process is a safe-to-kill Wine/Proton/Steam/Gamescope game.
/// Evaluates full `argv[0]` / `/proc/<pid>/exe` basenames in addition to `/proc/<pid>/comm`
/// because Linux truncates `/proc/<pid>/comm` to 15 bytes (`TASK_COMM_LEN = 16`).
pub fn is_classified_game_process(comm: &str, cmdline: &str) -> bool {
    is_classified_game_process_with_exe(comm, cmdline, None)
}

pub fn is_classified_game_process_with_exe(
    comm: &str,
    cmdline: &str,
    exe_path: Option<&str>,
) -> bool {
    let c_lower = comm.trim().to_ascii_lowercase();
    let argv0_base = extract_exe_basename(cmdline).to_ascii_lowercase();
    let exe_base = exe_path
        .map(extract_exe_basename)
        .unwrap_or_default()
        .to_ascii_lowercase();

    // Check full names AND 15-char truncated `comm` prefixes against strict non-game denylist
    for &denied in STRICT_NON_GAME_DENYLIST {
        let d_lower = denied.to_ascii_lowercase();
        let d_trunc15: String = d_lower.chars().take(15).collect();
        if c_lower == d_lower
            || argv0_base == d_lower
            || exe_base == d_lower
            || (!d_trunc15.is_empty()
                && d_lower.len() > 15
                && c_lower == d_trunc15
                && (argv0_base.is_empty() || argv0_base == d_lower || exe_base == d_lower))
        {
            return false;
        }
    }

    let cmd_lower = cmdline.to_ascii_lowercase();
    if c_lower == "steam"
        || argv0_base == "steam"
        || exe_base == "steam"
        || c_lower.starts_with("steamwebhelper")
        || argv0_base.starts_with("steamwebhelper")
        || exe_base.starts_with("steamwebhelper")
        || argv0_base == "steam-runtime-launcher-service"
        || exe_base == "steam-runtime-launcher-service"
    {
        return false;
    }

    if c_lower.ends_with(".exe")
        || argv0_base.ends_with(".exe")
        || exe_base.ends_with(".exe")
        || c_lower == "wine64-preloader"
        || argv0_base == "wine64-preloader"
        || exe_base == "wine64-preloader"
        || c_lower == "wine-preloader"
        || argv0_base == "wine-preloader"
        || exe_base == "wine-preloader"
        || c_lower == "gamescope"
        || argv0_base == "gamescope"
        || exe_base == "gamescope"
        || ((c_lower == "reaper" || argv0_base == "reaper" || exe_base == "reaper")
            && (cmd_lower.contains("steamlaunch") || cmd_lower.contains("steam")))
    {
        return true;
    }
    if cmd_lower.contains(".exe")
        && (cmd_lower.contains("proton")
            || cmd_lower.contains("steamapps/common")
            || cmd_lower.contains("wine")
            || cmd_lower.contains("compatdata"))
    {
        return true;
    }
    false
}

/// Checks if a Wayland/X11 window app_id or title looks like a Wine/Proton/Steam game.
pub fn is_game_window_hint(app_id: Option<&str>, title: Option<&str>) -> bool {
    let a = app_id.unwrap_or("").to_ascii_lowercase();
    let t = title.unwrap_or("").to_ascii_lowercase();
    if a.starts_with("steam_app_")
        || a == "gamescope"
        || a.ends_with(".exe")
        || a.contains("lutris")
    {
        return true;
    }
    if t.ends_with(".exe") {
        return true;
    }
    false
}

fn read_proc_candidate(pid: u32, read_environ: bool) -> Option<ProcCandidate> {
    let base = Path::new("/proc").join(pid.to_string());
    let stat = fs::read_to_string(base.join("stat")).ok()?;
    let (ppid, pgid, sid, starttime) = parse_proc_stat_fields(&stat)?;
    let comm = fs::read_to_string(base.join("comm"))
        .ok()?
        .trim()
        .to_string();
    let raw_cmd = fs::read(base.join("cmdline")).unwrap_or_default();
    let cmdline = raw_cmd
        .split(|&b| b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).to_string())
        .collect::<Vec<_>>()
        .join(" ");
    let wineprefix = if read_environ {
        fs::read(base.join("environ"))
            .ok()
            .and_then(|b| extract_wineprefix_from_environ_bytes(&b))
    } else {
        None
    };
    Some(ProcCandidate {
        pid,
        ppid,
        pgid,
        sid,
        starttime,
        comm,
        cmdline,
        wineprefix,
    })
}

fn read_proc_exe_target(pid: u32) -> Option<String> {
    fs::read_link(Path::new("/proc").join(pid.to_string()).join("exe"))
        .ok()
        .map(|p| p.to_string_lossy().to_string())
}

fn current_uid() -> u32 {
    unsafe { libc::geteuid() }
}

fn proc_owned_by_uid(pid: u32, uid: u32) -> bool {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(Path::new("/proc").join(pid.to_string()))
        .map(|m| m.uid() == uid)
        .unwrap_or(false)
}

/// Scans `/proc` for active user-owned Wine/Proton/Steam/Gamescope game processes.
/// Reads `/proc/<pid>/environ` lazily (only when `include_wineprefix == true`) to minimize idle I/O.
pub fn scan_active_game_processes() -> Vec<ProcCandidate> {
    scan_active_game_processes_opts(false)
}

fn scan_active_game_processes_opts(include_wineprefix: bool) -> Vec<ProcCandidate> {
    let my_uid = current_uid();
    let my_pid = std::process::id();
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir("/proc") else {
        return out;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Ok(pid) = name.to_string_lossy().parse::<u32>() else {
            continue;
        };
        if pid == my_pid || !proc_owned_by_uid(pid, my_uid) {
            continue;
        }
        if let Some(mut cand) = read_proc_candidate(pid, false) {
            let exe = read_proc_exe_target(pid);
            if is_classified_game_process_with_exe(&cand.comm, &cand.cmdline, exe.as_deref()) {
                if include_wineprefix {
                    cand.wineprefix = fs::read(Path::new("/proc").join(pid.to_string()).join("environ"))
                        .ok()
                        .and_then(|b| extract_wineprefix_from_environ_bytes(&b));
                }
                out.push(cand);
            }
        }
    }
    out
}

/// Finds the active user-owned `niri` compositor PID (if running).
pub fn find_user_niri_pid() -> Option<u32> {
    let my_uid = current_uid();
    let entries = fs::read_dir("/proc").ok()?;
    for entry in entries.flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        if !proc_owned_by_uid(pid, my_uid) {
            continue;
        }
        if let Ok(comm) = fs::read_to_string(entry.path().join("comm")) {
            if comm.trim() == "niri" {
                let raw_cmd = fs::read(entry.path().join("cmdline")).unwrap_or_default();
                let args: Vec<String> = raw_cmd
                    .split(|&b| b == 0)
                    .filter(|s| !s.is_empty())
                    .map(|s| String::from_utf8_lossy(s).to_string())
                    .collect();
                if args.get(1).is_some_and(|a| matches!(a.as_str(), "msg" | "validate" | "migrate")) {
                    continue;
                }
                return Some(pid);
            }
        }
    }
    None
}

/// Verifies target PID still has the exact same `starttime` before delivering a signal.
fn verify_and_signal(pid: u32, expected_starttime: u64, sig: libc::c_int) -> bool {
    let Some(cur) = read_proc_candidate(pid, false) else {
        return false;
    };
    if cur.starttime != expected_starttime {
        return false;
    }
    unsafe { libc::kill(pid as libc::pid_t, sig) == 0 }
}

/// Finds `wineserver` processes matching a specific `WINEPREFIX` owned by the current user.
fn find_matching_wineservers(prefix: &str) -> Vec<(u32, u64)> {
    let my_uid = current_uid();
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir("/proc") else {
        return out;
    };
    for entry in entries.flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        if !proc_owned_by_uid(pid, my_uid) {
            continue;
        }
        if let Some(cand) = read_proc_candidate(pid, true) {
            if cand.comm == "wineserver" && cand.wineprefix.as_deref() == Some(prefix) {
                out.push((cand.pid, cand.starttime));
            }
        }
    }
    out
}

/// Surgically terminates ONLY confirmed game processes (never desktop/shell/xwayland-satellite/Steam UI).
/// Returns the display name of the primary terminated game if any were killed.
pub fn terminate_hung_game_processes(preferred_pid: Option<u32>) -> Option<String> {
    let games = scan_active_game_processes_opts(true);
    if games.is_empty() {
        return None;
    }

    // Prefer the cached focused game PID if it's in the safe classified set; otherwise terminate active game targets
    let targets: Vec<ProcCandidate> = if let Some(pref) = preferred_pid {
        let matched: Vec<ProcCandidate> = games
            .iter()
            .filter(|g| g.pid == pref || g.ppid == pref)
            .cloned()
            .collect();
        if matched.is_empty() {
            games
        } else {
            matched
        }
    } else {
        games
    };

    let primary_name = targets
        .first()
        .map(|t| {
            let b = extract_exe_basename(&t.cmdline);
            if b.is_empty() { t.comm.clone() } else { b }
        })
        .unwrap_or_else(|| "Wine/Proton Game".to_string());

    let my_pgid = unsafe { libc::getpgrp() };
    let niri_pgid = find_user_niri_pid()
        .and_then(|p| read_proc_candidate(p, false))
        .map(|c| c.pgid);

    let mut prefixes = Vec::new();
    for t in &targets {
        if let Some(ref p) = t.wineprefix {
            if !prefixes.contains(p) {
                prefixes.push(p.clone());
            }
        }
        // Only signal PGID if the game owns its own isolated process group separate from desktop/session!
        if t.pgid == t.pid as i32
            && t.pgid != my_pgid
            && Some(t.pgid) != niri_pgid
            && t.pgid != t.sid
        {
            if verify_and_signal(t.pid, t.starttime, libc::SIGTERM) {
                unsafe {
                    libc::kill(-t.pgid, libc::SIGTERM);
                }
            }
        } else {
            let _ = verify_and_signal(t.pid, t.starttime, libc::SIGTERM);
        }
    }

    thread::sleep(Duration::from_secs(2));

    for t in &targets {
        let _ = verify_and_signal(t.pid, t.starttime, libc::SIGKILL);
    }

    // Terminate matching Wine prefix `wineserver` directly by PID + starttime
    for prefix in &prefixes {
        for (ws_pid, ws_start) in find_matching_wineservers(prefix) {
            let _ = verify_and_signal(ws_pid, ws_start, libc::SIGTERM);
        }
    }
    if !prefixes.is_empty() {
        thread::sleep(Duration::from_millis(300));
        for prefix in &prefixes {
            for (ws_pid, ws_start) in find_matching_wineservers(prefix) {
                let _ = verify_and_signal(ws_pid, ws_start, libc::SIGKILL);
            }
        }
    }

    Some(primary_name)
}

/// Terminates the wedged `niri` process (`SIGTERM` -> 2s -> `SIGKILL`) with `starttime` check.
pub fn terminate_wedged_niri(niri_pid: u32) -> bool {
    let Some(cand) = read_proc_candidate(niri_pid, false) else {
        return false;
    };
    if cand.comm != "niri" {
        return false;
    }
    let _ = verify_and_signal(niri_pid, cand.starttime, libc::SIGTERM);
    for _ in 0..20 {
        thread::sleep(Duration::from_millis(100));
        if read_proc_candidate(niri_pid, false)
            .map_or(true, |c| c.starttime != cand.starttime)
        {
            return true;
        }
    }
    verify_and_signal(niri_pid, cand.starttime, libc::SIGKILL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_games_and_strictly_protects_desktop_browsers_editors_and_xwayland() {
        assert!(is_classified_game_process(
            "ForzaHorizon4.e",
            "Z:\\steamapps\\common\\ForzaHorizon4\\ForzaHorizon4.exe"
        ));
        assert!(is_classified_game_process(
            "wine64-preloader",
            "/proton/files/bin/wine64-preloader Game.exe"
        ));
        assert!(is_classified_game_process("reaper", "reaper SteamLaunch AppId=1293830"));
        assert!(is_classified_game_process("gamescope", "gamescope -f -- %command%"));

        // Strict denylist — NEVER killed (including Linux 15-byte truncated `comm` names)!
        for protected in [
            ("niri", "niri --session"),
            ("quickshell", "quickshell -p /usr/share/quickshell/noctalia"),
            ("noctalia", "noctalia"),
            ("solar-shell", "solar-shell autostart"),
            ("xwayland-satell", "/usr/bin/xwayland-satellite :0"),
            ("blaze-freeze-gu", "/usr/bin/blaze-freeze-guard daemon"),
            (
                "steam-runtime-l",
                "/usr/lib/steam/steam-runtime-launcher-service --compatdata ForzaHorizon4.exe",
            ),
            ("firefox", "/usr/lib64/firefox/firefox"),
            ("code", "/usr/share/code/code"),
            ("steam", "/usr/lib/steam/steam"),
            ("steamwebhelper", "steamwebhelper"),
            ("kitty", "kitty"),
            ("qemu-system-x86", "/usr/bin/qemu-system-x86_64 -accel kvm"),
            ("bsmd", "/usr/bin/bsmd"),
            ("bsm-compositor", "/usr/bin/bsm-compositor"),
            ("reims-ctl", "reims-ctl start bsm-default"),
        ] {
            assert!(
                !is_classified_game_process(protected.0, protected.1),
                "MUST NOT classify '{}' as a game!",
                protected.0
            );
        }
    }

    #[test]
    fn parses_proc_stat_with_spaces_and_parens_in_comm() {
        let stat = "12345 (Forza (FH4) 4.exe) S 1000 12345 999 0 -1 4194304 1 2 3 4 5 6 7 8 20 0 1 0 987654321 100 200";
        let (ppid, pgid, sid, starttime) = parse_proc_stat_fields(stat).unwrap();
        assert_eq!(ppid, 1000);
        assert_eq!(pgid, 12345);
        assert_eq!(sid, 999);
        assert_eq!(starttime, 987654321);
    }

    #[test]
    fn extracts_wineprefix_from_environ() {
        let env = b"PATH=/usr/bin\0WINEPREFIX=/tmp/pfx/1293830/pfx\0HOME=/tmp\0";
        assert_eq!(
            extract_wineprefix_from_environ_bytes(env).as_deref(),
            Some("/tmp/pfx/1293830/pfx")
        );
    }
}
