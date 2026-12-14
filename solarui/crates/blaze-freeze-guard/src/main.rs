//! `/usr/bin/blaze-freeze-guard` — Independent Game & Compositor Hard-Freeze Recovery Daemon & CLI.

use anyhow::{bail, Result};
use blaze_freeze_guard::detector::{FreezeDetector, GuardAction, ProbeSample};
use blaze_freeze_guard::diagnostics::build_freeze_report;
use blaze_freeze_guard::ipc_probe::{
    discover_active_niri_socket, is_session_locked_now, probe_niri_ipc, spawn_logind_sleep_watcher,
};
use blaze_freeze_guard::proc_inspector::{
    find_user_niri_pid, scan_active_game_processes, terminate_hung_game_processes,
    terminate_wedged_niri,
};
use chrono::Utc;
use solar_common::freeze_guard::{
    dismiss_pending_notice, is_storm_guard_tripped, list_recent_reports, load_pending_notice,
    now_unix_secs, recent_restarts_in_window, write_freeze_report, write_pending_recovery,
    FreezeGuardPaths, FreezeRecoveryKind, FreezeRecoveryPending,
};
use solar_common::SolarConfig;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{info, warn};

fn send_desktop_toast(title: &str, body: &str, critical: bool) {
    let urgency = if critical { "critical" } else { "normal" };
    let _ = Command::new("/usr/bin/notify-send")
        .args([
            "-a",
            "Blaze Freeze-Guard",
            "-u",
            urgency,
            "-i",
            "dialog-warning-symbolic",
            title,
            body,
        ])
        .spawn();
}

fn live_iso_monitoring_allowed(cfg: &solar_common::FreezeGuardConfig) -> bool {
    if !SolarConfig::is_live_iso_boot() {
        return true;
    }
    if std::env::var("BLAZE_FREEZE_GUARD_ALLOW_LIVE")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
    {
        return true;
    }
    !cfg.ignore_on_live_iso
}

async fn run_daemon() -> Result<()> {
    let paths = FreezeGuardPaths::from_env();
    let _ = paths.ensure_dirs();

    let sleeping = Arc::new(AtomicBool::new(false));
    spawn_logind_sleep_watcher(sleeping.clone());

    let boot_instant = Instant::now();
    let mut cfg = SolarConfig::load().freeze_guard;
    let mut detector = FreezeDetector::new(cfg.clone(), 0);
    let mut tick_count: u64 = 0;

    info!(
        "Blaze Freeze-Guard daemon started (enabled={}, game_kill={}s, compositor_restart={}s, max_restarts={}/10m, live_iso={})",
        cfg.enabled,
        cfg.effective_game_kill_secs(),
        cfg.effective_compositor_restart_secs(),
        cfg.effective_max_restarts(),
        SolarConfig::is_live_iso_boot()
    );

    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        tick_count = tick_count.wrapping_add(1);

        // Reload config every 5 ticks so live SolarUI Settings toggles take effect immediately
        if tick_count % 5 == 0 {
            cfg = SolarConfig::load().freeze_guard;
            detector.update_config(cfg.clone());
        }

        if !cfg.enabled || !live_iso_monitoring_allowed(&cfg) {
            continue;
        }

        let mono_secs = boot_instant.elapsed().as_secs();
        let wall_secs = now_unix_secs();
        let niri_pid = find_user_niri_pid();
        let sock_opt = discover_active_niri_socket();
        let compositor_present = niri_pid.is_some() && sock_opt.is_some();

        let (ipc_ok, focused) = if let Some(ref sock) = sock_opt {
            let sock_clone = sock.clone();
            tokio::task::spawn_blocking(move || probe_niri_ipc(&sock_clone))
                .await
                .unwrap_or((false, None))
        } else {
            (false, None)
        };

        let has_active_game = if !ipc_ok {
            !scan_active_game_processes().is_empty()
        } else {
            focused.as_ref().is_some_and(|f| f.is_game)
        };

        let storm_tripped = is_storm_guard_tripped(&paths, wall_secs, cfg.effective_max_restarts());

        let sample = ProbeSample {
            mono_secs,
            wall_epoch_secs: wall_secs,
            preparing_for_sleep: sleeping.load(Ordering::Relaxed),
            session_locked: is_session_locked_now(!ipc_ok || tick_count % 5 == 0),
            compositor_present,
            ipc_ok,
            focused_window: focused,
            has_active_game,
            storm_guard_tripped: storm_tripped,
        };

        match detector.step(&sample) {
            GuardAction::None => {}
            GuardAction::Stage1KillHungGame { stall_secs, reason } => {
                warn!("Stage 1 triggered after {stall_secs}s: {reason}");
                let pref_pid = detector.last_focused().and_then(|f| f.pid);
                let killed = tokio::task::spawn_blocking(move || {
                    terminate_hung_game_processes(pref_pid)
                })
                .await
                .ok()
                .flatten();

                detector.note_stage1_completed(boot_instant.elapsed().as_secs());

                if let Some(game_name) = killed {
                    let rep = build_freeze_report(
                        FreezeRecoveryKind::Stage1GameKilled,
                        &reason,
                        niri_pid,
                        detector.last_focused(),
                        Some(game_name.clone()),
                    );
                    let _ = write_freeze_report(&paths, &rep);
                    send_desktop_toast(
                        "Blaze Freeze-Guard — Oyun Kapatıldı",
                        &format!("{game_name} yanıt vermediği için kapatıldı; masaüstü kurtarıldı."),
                        false,
                    );
                }
            }
            GuardAction::Stage2RestartCompositor { stall_secs, reason } => {
                warn!("Stage 2 triggered after {stall_secs}s: {reason}");
                let Some(target_niri_pid) = niri_pid else {
                    continue;
                };
                let last_foc = detector.last_focused().cloned();
                let killed_game_hint = last_foc
                    .as_ref()
                    .and_then(|f| f.title.clone().or_else(|| f.app_id.clone()));

                let rep = build_freeze_report(
                    FreezeRecoveryKind::Stage2CompositorRestarted,
                    &reason,
                    Some(target_niri_pid),
                    last_foc.as_ref(),
                    killed_game_hint.clone(),
                );
                let gpu_hint = rep.gpu_kernel_lines.first().cloned();
                let report_path = write_freeze_report(&paths, &rep)
                    .ok()
                    .map(|p| p.display().to_string());

                let pending = FreezeRecoveryPending {
                    schema_version: 1,
                    kind: FreezeRecoveryKind::Stage2CompositorRestarted,
                    created_at_epoch_secs: now_unix_secs(),
                    created_at_rfc3339: Utc::now().to_rfc3339(),
                    killed_niri_pid: target_niri_pid,
                    reason: reason.clone(),
                    killed_game_name: killed_game_hint,
                    gpu_hint,
                    report_path,
                    revival_consumed: false,
                    notice_pending: true,
                    root_rollback_triggered: false,
                };
                if let Err(e) = write_pending_recovery(&paths, &pending) {
                    warn!("Failed to write freeze-recovery-pending.json: {e}");
                    continue;
                }

                // Terminate wedged Niri so `solar-session` revives it cleanly in-place!
                let _ = tokio::task::spawn_blocking(move || terminate_wedged_niri(target_niri_pid))
                    .await;
                detector.reset_after_recovery(boot_instant.elapsed().as_secs());
            }
            GuardAction::StormGuardSuppressed { stall_secs, reason } => {
                warn!("Storm Guard suppressed restart after {stall_secs}s: {reason}");
            }
        }
    }
}

fn print_usage() {
    println!(
        "Blaze Freeze-Guard — Game & Compositor Hard-Freeze Recovery Watchdog\n\n\
         Usage:\n\
           blaze-freeze-guard daemon\n\
           blaze-freeze-guard status [--json]\n\
           blaze-freeze-guard reports [--limit N] [--json]\n\
           blaze-freeze-guard clear-notice [--json]\n\
           blaze-freeze-guard dry-run [--json]"
    );
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "blaze_freeze_guard=info".into()),
        )
        .init();

    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("status");
    let json_mode = args.iter().any(|a| a == "--json");
    let paths = FreezeGuardPaths::from_env();

    match cmd {
        "--help" | "-h" => {
            print_usage();
            Ok(())
        }
        "daemon" => run_daemon().await,
        "status" => {
            let cfg = SolarConfig::load().freeze_guard;
            let niri_pid = find_user_niri_pid();
            let sock = discover_active_niri_socket();
            let (ipc_ok, focused) = sock
                .as_deref()
                .map(probe_niri_ipc)
                .unwrap_or((false, None));
            let now = now_unix_secs();
            let recent_restarts = recent_restarts_in_window(&paths, now);
            let pending = load_pending_notice(&paths).ok().flatten();
            let reports_count = list_recent_reports(&paths, 20).len();
            let active_games: Vec<String> = scan_active_game_processes()
                .into_iter()
                .map(|p| format!("{}:{}", p.pid, p.comm))
                .collect();

            if json_mode {
                let payload = serde_json::json!({
                    "enabled": cfg.enabled,
                    "live_iso": SolarConfig::is_live_iso_boot(),
                    "monitoring_allowed_now": cfg.enabled && live_iso_monitoring_allowed(&cfg),
                    "game_kill_secs": cfg.effective_game_kill_secs(),
                    "compositor_restart_secs": cfg.effective_compositor_restart_secs(),
                    "allow_game_kill": cfg.allow_game_kill,
                    "allow_compositor_restart": cfg.allow_compositor_restart,
                    "max_restarts_per_10m": cfg.effective_max_restarts(),
                    "recent_restarts_10m": recent_restarts,
                    "niri_pid": niri_pid,
                    "niri_socket": sock.map(|p| p.display().to_string()),
                    "niri_ipc_ok": ipc_ok,
                    "last_focused_app": focused.as_ref().and_then(|f| f.app_id.clone()),
                    "active_games": active_games,
                    "pending_notice": pending.is_some(),
                    "reports_count": reports_count,
                });
                println!("{}", serde_json::to_string_pretty(&payload)?);
            } else {
                println!(
                    "Blaze Freeze-Guard: enabled={} live_iso={} ipc_ok={} niri_pid={:?} game_kill={}s restart={}s restarts_10m={}/{} reports={}",
                    cfg.enabled,
                    SolarConfig::is_live_iso_boot(),
                    ipc_ok,
                    niri_pid,
                    cfg.effective_game_kill_secs(),
                    cfg.effective_compositor_restart_secs(),
                    recent_restarts,
                    cfg.effective_max_restarts(),
                    reports_count
                );
            }
            Ok(())
        }
        "reports" => {
            let limit = args
                .windows(2)
                .find(|w| w[0] == "--limit")
                .and_then(|w| w[1].parse::<usize>().ok())
                .unwrap_or(10);
            let reports = list_recent_reports(&paths, limit);
            if json_mode {
                println!("{}", serde_json::to_string_pretty(&reports)?);
            } else if reports.is_empty() {
                println!("No freeze diagnostic reports recorded.");
            } else {
                for r in reports {
                    println!(
                        "{}  [{:?}]  {}  (game={:?}, mem={} MiB)",
                        r.timestamp_utc, r.stage, r.reason, r.killed_game, r.mem_available_mib
                    );
                }
            }
            Ok(())
        }
        "clear-notice" => {
            let cleared = dismiss_pending_notice(&paths)?;
            if json_mode {
                println!("{}", serde_json::json!({ "cleared": cleared }));
            } else {
                println!("cleared={cleared}");
            }
            Ok(())
        }
        "dry-run" => {
            let niri_pid = find_user_niri_pid();
            let rep = build_freeze_report(
                FreezeRecoveryKind::Stage1GameKilled,
                "Dry-run diagnostic capture (no processes terminated)",
                niri_pid,
                None,
                None,
            );
            if json_mode {
                println!("{}", serde_json::to_string_pretty(&rep)?);
            } else {
                println!(
                    "Dry-run OK: niri_pid={:?} mem={} MiB active_games={:?} gpu_lines={}",
                    rep.niri_pid,
                    rep.mem_available_mib,
                    rep.active_game_pids,
                    rep.gpu_kernel_lines.len()
                );
            }
            Ok(())
        }
        other => bail!("Unknown subcommand '{other}'. Run `blaze-freeze-guard --help`."),
    }
}
