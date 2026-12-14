//! Bounded diagnostic freeze report collector (survives `kernel.dmesg_restrict = 1` cleanly).

use crate::detector::{extract_gpu_hang_lines, FocusedWindowSnapshot};
use crate::proc_inspector::scan_active_game_processes;
use chrono::Utc;
use solar_common::freeze_guard::{FreezeRecoveryKind, FreezeReport};
use std::fs;
use std::process::Command;

fn read_mem_available_mib() -> u64 {
    let Ok(txt) = fs::read_to_string("/proc/meminfo") else {
        return 0;
    };
    for line in txt.lines() {
        if let Some(rest) = line.strip_prefix("MemAvailable:") {
            let kb = rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            return kb / 1024;
        }
    }
    0
}

fn read_psi_line(path: &str) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| s.lines().next().map(|l| l.trim().to_string()))
}

/// Best-effort kernel GPU ring/Xid log capture via bounded `journalctl -k -n 40`.
/// Gracefully reports `["restricted"]` when `kernel.dmesg_restrict = 1` denies unprivileged reads.
pub fn collect_best_effort_gpu_logs() -> Vec<String> {
    let out = Command::new("/usr/bin/journalctl")
        .args(["-k", "-n", "40", "--no-pager", "-o", "cat"])
        .output();
    match out {
        Ok(o) if o.status.success() => {
            let txt = String::from_utf8_lossy(&o.stdout);
            extract_gpu_hang_lines(&txt)
        }
        _ => vec!["kernel-log:restricted-or-unavailable".to_string()],
    }
}

pub fn build_freeze_report(
    stage: FreezeRecoveryKind,
    reason: &str,
    niri_pid: Option<u32>,
    last_focused: Option<&FocusedWindowSnapshot>,
    killed_game: Option<String>,
) -> FreezeReport {
    let now = Utc::now();
    let active_game_pids = scan_active_game_processes()
        .into_iter()
        .take(12)
        .map(|p| format!("{}:{}", p.pid, p.comm))
        .collect();

    FreezeReport {
        schema_version: 1,
        id: now.format("%Y%m%dT%H%M%SZ").to_string(),
        timestamp_utc: now.to_rfc3339(),
        stage,
        reason: reason.to_string(),
        niri_pid,
        last_focused_app: last_focused.and_then(|f| f.app_id.clone()),
        last_focused_title: last_focused.and_then(|f| f.title.clone()),
        killed_game,
        mem_available_mib: read_mem_available_mib(),
        psi_cpu: read_psi_line("/proc/pressure/cpu"),
        psi_memory: read_psi_line("/proc/pressure/memory"),
        psi_io: read_psi_line("/proc/pressure/io"),
        gpu_kernel_lines: collect_best_effort_gpu_logs(),
        active_game_pids,
        root_rollback_triggered: false,
    }
}
