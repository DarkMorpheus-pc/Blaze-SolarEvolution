//! Shared persistent state, atomic recovery markers, storm-guard ledger, and
//! diagnostic report helpers for Blaze Freeze-Guard (`blaze-freeze-guard`,
//! `solar-session`, and `solar-shell`).
//!
//! INVARIANT (BlazeOS Principle #7): Freeze-Guard NEVER modifies `/boot`, bootloader
//! counters, or Btrfs root rollback state (`root_rollback_triggered` is always `false`).

use crate::paths::get_blaze_user_state_dir;
use crate::persistence::{atomic_write, open_lock};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Error, ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_STORED_FREEZE_REPORTS: usize = 20;
pub const STORM_WINDOW_SECS: i64 = 600;
pub const PENDING_REVIVAL_MAX_AGE_SECS: i64 = 30;

#[derive(Debug, Clone)]
pub struct FreezeGuardPaths {
    pub state_dir: PathBuf,
    pub reports_dir: PathBuf,
    pub pending_path: PathBuf,
    pub storm_state_path: PathBuf,
    pub lock_path: PathBuf,
}

impl FreezeGuardPaths {
    pub fn from_env() -> Self {
        Self::from_state_dir(get_blaze_user_state_dir())
    }

    pub fn from_state_dir(state_dir: PathBuf) -> Self {
        Self {
            reports_dir: state_dir.join("freeze-reports"),
            pending_path: state_dir.join("freeze-recovery-pending.json"),
            storm_state_path: state_dir.join("freeze-guard-state.json"),
            lock_path: state_dir.join(".freeze-guard.lock"),
            state_dir,
        }
    }

    pub fn ensure_dirs(&self) -> Result<()> {
        fs::create_dir_all(&self.state_dir)?;
        fs::create_dir_all(&self.reports_dir)?;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FreezeRecoveryKind {
    Stage1GameKilled,
    Stage2CompositorRestarted,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FreezeRecoveryPending {
    pub schema_version: u32,
    pub kind: FreezeRecoveryKind,
    pub created_at_epoch_secs: i64,
    pub created_at_rfc3339: String,
    /// Exact PID of the wedged `niri` process terminated by Stage 2 (verified by `solar-session`).
    pub killed_niri_pid: u32,
    pub reason: String,
    pub killed_game_name: Option<String>,
    pub gpu_hint: Option<String>,
    pub report_path: Option<String>,
    /// Set to `true` atomically by `solar-session` once it revives `niri` for this marker.
    pub revival_consumed: bool,
    /// Remains `true` until `solar-shell autostart` displays the post-recovery notification.
    pub notice_pending: bool,
    /// Always `false` — Session/App recovery NEVER touches root rollback counters.
    pub root_rollback_triggered: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct FreezeStormState {
    pub schema_version: u32,
    pub restart_timestamps_epoch: Vec<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FreezeReport {
    pub schema_version: u32,
    pub id: String,
    pub timestamp_utc: String,
    pub stage: FreezeRecoveryKind,
    pub reason: String,
    pub niri_pid: Option<u32>,
    pub last_focused_app: Option<String>,
    pub last_focused_title: Option<String>,
    pub killed_game: Option<String>,
    pub mem_available_mib: u64,
    pub psi_cpu: Option<String>,
    pub psi_memory: Option<String>,
    pub psi_io: Option<String>,
    pub gpu_kernel_lines: Vec<String>,
    pub active_game_pids: Vec<String>,
    pub root_rollback_triggered: bool,
}

pub fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn reject_if_symlink(path: &Path) -> Result<()> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                format!("Refusing symlinked Freeze-Guard state file: {}", path.display()),
            ));
        }
    }
    Ok(())
}

fn to_io_err<E: std::fmt::Display>(e: E) -> io::Error {
    Error::new(ErrorKind::InvalidData, e.to_string())
}

fn load_storm_state_unlocked(paths: &FreezeGuardPaths) -> Result<FreezeStormState> {
    if !paths.storm_state_path.exists() {
        return Ok(FreezeStormState {
            schema_version: 1,
            restart_timestamps_epoch: Vec::new(),
        });
    }
    reject_if_symlink(&paths.storm_state_path)?;
    let raw = fs::read_to_string(&paths.storm_state_path)?;
    let mut st: FreezeStormState = serde_json::from_str(&raw).unwrap_or_default();
    if st.schema_version == 0 {
        st.schema_version = 1;
    }
    Ok(st)
}

fn save_storm_state_unlocked(paths: &FreezeGuardPaths, st: &FreezeStormState) -> Result<()> {
    reject_if_symlink(&paths.storm_state_path)?;
    let payload = serde_json::to_vec_pretty(st).map_err(to_io_err)?;
    atomic_write(&paths.storm_state_path, &payload)?;
    Ok(())
}

/// Counts compositor restarts inside the sliding 10-minute window ending at `now_epoch_secs`.
pub fn recent_restarts_in_window(paths: &FreezeGuardPaths, now_epoch_secs: i64) -> usize {
    let Ok(st) = load_storm_state_unlocked(paths) else {
        return 0;
    };
    st.restart_timestamps_epoch
        .into_iter()
        .filter(|&ts| ts <= now_epoch_secs + 5 && now_epoch_secs - ts <= STORM_WINDOW_SECS)
        .count()
}

pub fn is_storm_guard_tripped(
    paths: &FreezeGuardPaths,
    now_epoch_secs: i64,
    max_restarts_per_10m: u32,
) -> bool {
    recent_restarts_in_window(paths, now_epoch_secs) >= max_restarts_per_10m as usize
}

/// Writes `freeze-recovery-pending.json` atomically BEFORE Stage 2 terminates a deadlocked `niri`.
pub fn write_pending_recovery(
    paths: &FreezeGuardPaths,
    pending: &FreezeRecoveryPending,
) -> Result<()> {
    paths.ensure_dirs()?;
    let _lock = open_lock(&paths.lock_path)?;
    _lock.lock()?;
    reject_if_symlink(&paths.pending_path)?;
    let payload = serde_json::to_vec_pretty(pending).map_err(to_io_err)?;
    atomic_write(&paths.pending_path, &payload)?;
    Ok(())
}

/// Atomically verifies & consumes a pending Stage 2 revival marker inside `solar-session`.
///
/// Checks ALL invariants:
/// 1. Regular file (no symlink), valid JSON.
/// 2. `kind == Stage2CompositorRestarted` and `!revival_consumed`.
/// 3. `killed_niri_pid == exited_niri_pid` (prevents stale/unrelated marker reuse).
/// 4. Age within `0..=30s` (tolerating up to 5s clock skew).
/// 5. Enforces `max_restarts_per_10m` directly against `freeze-guard-state.json`.
///
/// On approval: records the restart timestamp in `freeze-guard-state.json` AND rewrites
/// `freeze-recovery-pending.json` with `revival_consumed = true` (preserving `notice_pending = true`
/// so `solar-shell autostart` can notify the user after Niri comes back).
pub fn consume_pending_revival_if_valid(
    paths: &FreezeGuardPaths,
    exited_niri_pid: u32,
    now_epoch_secs: i64,
    max_restarts_per_10m: u32,
) -> Result<Option<FreezeRecoveryPending>> {
    if !paths.pending_path.exists() {
        return Ok(None);
    }
    paths.ensure_dirs()?;
    let _lock = open_lock(&paths.lock_path)?;
    _lock.lock()?;
    reject_if_symlink(&paths.pending_path)?;

    let raw = fs::read_to_string(&paths.pending_path)?;
    let mut marker: FreezeRecoveryPending = match serde_json::from_str(&raw) {
        Ok(m) => m,
        Err(_) => return Ok(None),
    };

    if marker.kind != FreezeRecoveryKind::Stage2CompositorRestarted || marker.revival_consumed {
        return Ok(None);
    }
    if marker.killed_niri_pid != exited_niri_pid {
        return Ok(None);
    }
    let age = now_epoch_secs - marker.created_at_epoch_secs;
    if age < -5 || age > PENDING_REVIVAL_MAX_AGE_SECS {
        return Ok(None);
    }

    // Authoritative storm-guard check inside solar-session
    let mut storm = load_storm_state_unlocked(paths)?;
    storm
        .restart_timestamps_epoch
        .retain(|&ts| ts <= now_epoch_secs + 5 && now_epoch_secs - ts <= STORM_WINDOW_SECS);
    if storm.restart_timestamps_epoch.len() >= max_restarts_per_10m.max(1) as usize {
        return Ok(None);
    }
    storm.restart_timestamps_epoch.push(now_epoch_secs);
    save_storm_state_unlocked(paths, &storm)?;

    marker.revival_consumed = true;
    marker.root_rollback_triggered = false;
    let payload = serde_json::to_vec_pretty(&marker).map_err(to_io_err)?;
    atomic_write(&paths.pending_path, &payload)?;
    Ok(Some(marker))
}

/// Loads `freeze-recovery-pending.json` if `notice_pending == true`.
pub fn load_pending_notice(paths: &FreezeGuardPaths) -> Result<Option<FreezeRecoveryPending>> {
    if !paths.pending_path.exists() {
        return Ok(None);
    }
    reject_if_symlink(&paths.pending_path)?;
    let raw = fs::read_to_string(&paths.pending_path)?;
    let marker: FreezeRecoveryPending = serde_json::from_str(&raw).map_err(to_io_err)?;
    if marker.notice_pending {
        Ok(Some(marker))
    } else {
        Ok(None)
    }
}

/// Marks the post-recovery desktop notification as shown (`notice_pending = false`).
pub fn dismiss_pending_notice(paths: &FreezeGuardPaths) -> Result<bool> {
    if !paths.pending_path.exists() {
        return Ok(false);
    }
    paths.ensure_dirs()?;
    let _lock = open_lock(&paths.lock_path)?;
    _lock.lock()?;
    reject_if_symlink(&paths.pending_path)?;
    let raw = fs::read_to_string(&paths.pending_path)?;
    let mut marker: FreezeRecoveryPending = serde_json::from_str(&raw).map_err(to_io_err)?;
    if !marker.notice_pending {
        return Ok(false);
    }
    marker.notice_pending = false;
    let payload = serde_json::to_vec_pretty(&marker).map_err(to_io_err)?;
    atomic_write(&paths.pending_path, &payload)?;
    Ok(true)
}

/// Writes a bounded diagnostic freeze report JSON and prunes older reports to keep the newest 20.
pub fn write_freeze_report(paths: &FreezeGuardPaths, report: &FreezeReport) -> Result<PathBuf> {
    paths.ensure_dirs()?;
    let safe_id: String = report
        .id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .take(64)
        .collect();
    let filename = if safe_id.is_empty() {
        format!("freeze-{}.json", now_unix_secs())
    } else {
        format!("freeze-{safe_id}.json")
    };
    let dest = paths.reports_dir.join(filename);
    reject_if_symlink(&dest)?;
    let payload = serde_json::to_vec_pretty(report).map_err(to_io_err)?;
    atomic_write(&dest, &payload)?;

    // Prune older reports beyond MAX_STORED_FREEZE_REPORTS
    if let Ok(entries) = fs::read_dir(&paths.reports_dir) {
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|ext| ext == "json"))
            .collect();
        files.sort();
        if files.len() > MAX_STORED_FREEZE_REPORTS {
            let excess = files.len() - MAX_STORED_FREEZE_REPORTS;
            for old in files.into_iter().take(excess) {
                let _ = fs::remove_file(old);
            }
        }
    }

    Ok(dest)
}

/// Lists the newest `limit` freeze diagnostic reports (newest first).
pub fn list_recent_reports(paths: &FreezeGuardPaths, limit: usize) -> Vec<FreezeReport> {
    let Ok(entries) = fs::read_dir(&paths.reports_dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "json"))
        .collect();
    files.sort();
    files.reverse();

    let mut out = Vec::new();
    for p in files.into_iter().take(limit) {
        if reject_if_symlink(&p).is_err() {
            continue;
        }
        if let Ok(raw) = fs::read_to_string(&p) {
            if let Ok(rep) = serde_json::from_str::<FreezeReport>(&raw) {
                out.push(rep);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revival_marker_verifies_pid_consumes_atomically_and_enforces_storm_guard() {
        let tmp = tempfile::TempDir::new().unwrap();
        let paths = FreezeGuardPaths::from_state_dir(tmp.path().join("blazeos"));
        let now = 1_700_000_100i64;

        let make_marker = |pid: u32, ts: i64| FreezeRecoveryPending {
            schema_version: 1,
            kind: FreezeRecoveryKind::Stage2CompositorRestarted,
            created_at_epoch_secs: ts,
            created_at_rfc3339: "2026-12-14T21:00:00Z".to_string(),
            killed_niri_pid: pid,
            reason: "Niri IPC wedged for 9s".to_string(),
            killed_game_name: Some("ForzaHorizon4.exe".to_string()),
            gpu_hint: Some("amdgpu ring timeout".to_string()),
            report_path: None,
            revival_consumed: false,
            notice_pending: true,
            root_rollback_triggered: false,
        };

        // Wrong PID must be ignored
        write_pending_recovery(&paths, &make_marker(4242, now - 2)).unwrap();
        assert!(consume_pending_revival_if_valid(&paths, 9999, now, 2)
            .unwrap()
            .is_none());

        // Matching PID consumes revival once while leaving notice_pending=true
        let consumed = consume_pending_revival_if_valid(&paths, 4242, now, 2)
            .unwrap()
            .expect("expected approved revival");
        assert!(consumed.revival_consumed);
        assert!(consumed.notice_pending);
        assert!(!consumed.root_rollback_triggered);

        // Second attempt on same consumed marker is rejected!
        assert!(consume_pending_revival_if_valid(&paths, 4242, now + 1, 2)
            .unwrap()
            .is_none());

        // Notice is readable & dismissible
        assert!(load_pending_notice(&paths).unwrap().is_some());
        assert!(dismiss_pending_notice(&paths).unwrap());
        assert!(load_pending_notice(&paths).unwrap().is_none());

        // Second fresh revival within 10m succeeds; third hits storm guard!
        write_pending_recovery(&paths, &make_marker(5001, now + 10)).unwrap();
        assert!(consume_pending_revival_if_valid(&paths, 5001, now + 12, 2)
            .unwrap()
            .is_some());
        assert!(is_storm_guard_tripped(&paths, now + 15, 2));

        write_pending_recovery(&paths, &make_marker(5002, now + 20)).unwrap();
        assert!(consume_pending_revival_if_valid(&paths, 5002, now + 22, 2)
            .unwrap()
            .is_none());
    }

    #[test]
    fn prunes_freeze_reports_to_max_20() {
        let tmp = tempfile::TempDir::new().unwrap();
        let paths = FreezeGuardPaths::from_state_dir(tmp.path().join("blazeos"));
        for i in 0..25 {
            let rep = FreezeReport {
                schema_version: 1,
                id: format!("20261214T2100{:02}Z", i),
                timestamp_utc: "2026-12-14T21:00:00Z".to_string(),
                stage: FreezeRecoveryKind::Stage1GameKilled,
                reason: "Test freeze".to_string(),
                niri_pid: Some(1000 + i),
                last_focused_app: Some("steam_app_1293830".to_string()),
                last_focused_title: Some("Forza Horizon 4".to_string()),
                killed_game: Some("ForzaHorizon4.exe".to_string()),
                mem_available_mib: 8192,
                psi_cpu: None,
                psi_memory: None,
                psi_io: None,
                gpu_kernel_lines: vec![],
                active_game_pids: vec![],
                root_rollback_triggered: false,
            };
            write_freeze_report(&paths, &rep).unwrap();
        }
        let recent = list_recent_reports(&paths, 50);
        assert_eq!(recent.len(), MAX_STORED_FREEZE_REPORTS);
        assert_eq!(recent[0].id, "20261214T210024Z");
    }
}
