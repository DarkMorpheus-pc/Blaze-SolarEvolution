//! Supervised compositor runner and Tier 2 Session Health enforcement for `solar-session`.

use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Once;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use solar_common::freeze_guard::{
    consume_pending_revival_if_valid, now_unix_secs, FreezeGuardPaths,
};
use solar_common::session_health::{
    handle_early_compositor_crash, promote_to_last_good, PreparedSessionConfig, SessionHealthPaths,
};
use solar_common::SolarConfig;
use std::os::unix::net::UnixStream;
use tracing::{error, info, warn};

fn find_live_niri_socket_from_runtime_dir() -> Option<std::path::PathBuf> {
    let runtime_dir = std::env::var("XDG_RUNTIME_DIR").ok()?;
    let entries = std::fs::read_dir(&runtime_dir).ok()?;
    let mut candidates: Vec<(std::time::SystemTime, std::path::PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name();
            let s = name.to_string_lossy();
            if s.starts_with("niri.") && s.ends_with(".sock") {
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
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    candidates
        .into_iter()
        .map(|(_, p)| p)
        .find(|p| UnixStream::connect(p).is_ok())
}

/// Cleans dead stale Niri/Wayland sockets in `$XDG_RUNTIME_DIR` and terminates lingering
/// old session helper processes before respawning `niri --session` after a Stage 2 freeze kill.
fn cleanup_stale_session_artifacts_before_revival(niri_bin: &Path) {
    // Only touch live user runtime sockets & desktop helpers for real `niri` runs
    // (never disrupt host desktop when unit tests execute a mock-niri script).
    let is_real_niri = niri_bin
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n == "niri");
    if !is_real_niri {
        return;
    }

    if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
        if let Ok(entries) = std::fs::read_dir(&runtime_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name_str = name.to_string_lossy();
                let path = entry.path();
                if name_str.starts_with("niri.") && name_str.ends_with(".sock") {
                    if UnixStream::connect(&path).is_err() {
                        let _ = std::fs::remove_file(&path);
                    }
                } else if name_str.starts_with("wayland-") && !name_str.ends_with(".lock") {
                    if UnixStream::connect(&path).is_err() {
                        let _ = std::fs::remove_file(&path);
                        let lock = Path::new(&runtime_dir).join(format!("{name_str}.lock"));
                        let _ = std::fs::remove_file(lock);
                    }
                }
            }
        }
    }

    let uid = unsafe { libc::geteuid() }.to_string();
    for pattern in [
        "solar-shell autostart",
        "solar-shell magic-pointer-daemon",
        "wl-paste --watch cliphist",
    ] {
        let _ = Command::new("/usr/bin/pkill")
            .args(["-u", &uid, "-f", pattern])
            .status();
    }
}

static SIGNAL_SETUP: Once = Once::new();
static ACTIVE_CHILD_PID: AtomicI32 = AtomicI32::new(0);
static FORWARDED_SIGNAL: AtomicI32 = AtomicI32::new(0);

extern "C" fn handle_term_signal(sig: libc::c_int) {
    FORWARDED_SIGNAL.store(sig, Ordering::Relaxed);
    let child_pid = ACTIVE_CHILD_PID.load(Ordering::Relaxed);
    if child_pid > 0 {
        unsafe {
            libc::kill(child_pid as libc::pid_t, sig);
        }
    }
}

fn install_signal_forwarders() {
    SIGNAL_SETUP.call_once(|| unsafe {
        for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            libc::signal(
                sig,
                handle_term_signal as *const () as usize as libc::sighandler_t,
            );
        }
    });
}

/// Runs the Wayland compositor under a bounded startup stability window (`crash_window`).
/// - Survives `crash_window` -> promotes current validated configs into `last_good_config/`.
/// - Exits non-zero inside `crash_window` -> triggers Tier 2 fallback & retries once in-session
///   without touching root bootloader state, unless already running stock system defaults
///   (letting `solar-session-wrapper` invoke software rendering fallback).
pub fn run_supervised_compositor(
    niri_bin: &Path,
    paths: &SessionHealthPaths,
    initial_prepared: PreparedSessionConfig,
    crash_window: Duration,
    extra_args: &[String],
) -> Result<i32> {
    install_signal_forwarders();
    FORWARDED_SIGNAL.store(0, Ordering::Relaxed);

    let mut prepared = initial_prepared;
    let mut retried = false;

    loop {
        let mut cmd = Command::new(niri_bin);
        cmd.arg("--session")
            .arg("-c")
            .arg(&prepared.niri_config_path)
            .args(extra_args);

        let mut child = cmd
            .spawn()
            .with_context(|| format!("failed to spawn {}", niri_bin.display()))?;
        let child_pid = child.id();
        ACTIVE_CHILD_PID.store(child_pid as libc::pid_t, Ordering::Relaxed);

        let start = Instant::now();
        let mut promoted = false;

        let exit_code = loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    ACTIVE_CHILD_PID.store(0, Ordering::Relaxed);
                    let code = status
                        .code()
                        .or_else(|| status.signal().map(|s| 128 + s))
                        .unwrap_or(1);
                    break (status.success(), code);
                }
                Ok(None) => {
                    if !promoted && start.elapsed() >= crash_window {
                        promoted = true;
                        match promote_to_last_good(paths) {
                            Ok(true) => info!(
                                "Tier 2 Session Health: promoted validated config to {}",
                                paths.last_good_dir.display()
                            ),
                            Ok(false) => {}
                            Err(err) => warn!(
                                "Tier 2 Session Health: failed to promote last_good_config: {}",
                                err
                            ),
                        }
                        if !prepared.used_fallback && !retried {
                            let _ = solar_common::session_health::dismiss_recovery_notice(paths);
                        }
                    }
                    thread::sleep(Duration::from_millis(25));
                }
                Err(err) => {
                    ACTIVE_CHILD_PID.store(0, Ordering::Relaxed);
                    error!("error waiting on compositor process: {}", err);
                    break (false, 1);
                }
            }
        };

        let (success, code) = exit_code;
        if success || FORWARDED_SIGNAL.load(Ordering::Relaxed) != 0 {
            return Ok(code);
        }

        // Blaze Freeze-Guard Stage 2 in-session revival (applies even AFTER `crash_window` / `promoted == true`,
        // bounded by `max_restarts_per_10m` storm guard and strict `killed_niri_pid == child_pid` check).
        // NEVER touches root rollback counters or falls through to software-rendering fallback.
        let fg_paths = FreezeGuardPaths::from_state_dir(paths.state_dir.clone());
        let max_restarts = SolarConfig::load().freeze_guard.effective_max_restarts();
        if let Ok(Some(marker)) =
            consume_pending_revival_if_valid(&fg_paths, child_pid, now_unix_secs(), max_restarts)
        {
            warn!(
                "Blaze Freeze-Guard Stage 2 revival approved for wedged Niri PID {} (reason: {}); cleaning stale sockets and respawning in-session",
                child_pid, marker.reason
            );
            cleanup_stale_session_artifacts_before_revival(niri_bin);
            // Re-apply configured display scale/modes once revived Niri binds its live socket
            if niri_bin
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n == "niri")
            {
                let cfg = SolarConfig::load();
                let global_scale = cfg.display.scale;
                let custom_outputs = cfg.display.outputs.clone();
                if (global_scale - 1.0).abs() > 0.001 || !custom_outputs.is_empty() {
                    thread::spawn(move || {
                        for _ in 0..40 {
                            thread::sleep(Duration::from_millis(200));
                            let Some(live_sock) = find_live_niri_socket_from_runtime_dir() else {
                                continue;
                            };
                            let Ok(out) = Command::new("niri")
                                .env("NIRI_SOCKET", &live_sock)
                                .args(["msg", "--json", "outputs"])
                                .output()
                            else {
                                continue;
                            };
                            if !out.status.success() {
                                continue;
                            }
                            let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout)
                            else {
                                continue;
                            };
                            let Some(obj) = val.as_object() else {
                                continue;
                            };
                            let global_scale_str = format!("{:.2}", global_scale);
                            for output_name in obj.keys() {
                                if let Some(m) =
                                    custom_outputs.iter().find(|o| o.name == *output_name)
                                {
                                    if let Some(ref mode_str) = m.mode {
                                        let subcmd = if m.custom_mode {
                                            "custom-mode"
                                        } else {
                                            "mode"
                                        };
                                        let _ = Command::new("niri")
                                            .env("NIRI_SOCKET", &live_sock)
                                            .args(["msg", "output", output_name, subcmd, mode_str])
                                            .status();
                                    }
                                }
                                let scale_to_apply = custom_outputs
                                    .iter()
                                    .find(|o| o.name == *output_name)
                                    .map(|m| format!("{:.2}", m.scale))
                                    .unwrap_or_else(|| global_scale_str.clone());
                                let _ = Command::new("niri")
                                    .env("NIRI_SOCKET", &live_sock)
                                    .args(["msg", "output", output_name, "scale", &scale_to_apply])
                                    .status();
                            }
                            break;
                        }
                    });
                }
            }
            thread::sleep(Duration::from_millis(250));
            continue;
        }

        if !promoted && !retried && start.elapsed() < crash_window {
            let reason = format!("exit code {code}");
            if let Some(next_prepared) = handle_early_compositor_crash(paths, &prepared, &reason) {
                warn!(
                    "Compositor exited early ({}) inside {:?}; retrying once with recovered config {:?}",
                    reason, crash_window, next_prepared.niri_config_path
                );
                prepared = next_prepared;
                retried = true;
                continue;
            }
        }

        return Ok(code);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use solar_common::session_health::{
        load_recovery_state, reconcile_and_validate_session_configs, SessionRecoveryReason,
    };
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use tempfile::TempDir;

    fn write_exec(path: &Path, body: &str) {
        fs::write(path, body).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn setup_paths(tmp: &TempDir, script_body: &str) -> (SessionHealthPaths, PathBuf) {
        let root = tmp.path();
        let sys_niri = root.join("etc/solarui/niri.kdl");
        fs::create_dir_all(sys_niri.parent().unwrap()).unwrap();
        fs::write(&sys_niri, "// stock system default\n").unwrap();

        let niri_bin = root.join("mock-niri");
        write_exec(&niri_bin, script_body);

        let paths = SessionHealthPaths {
            user_solar_dir: root.join("home/.config/solarui"),
            user_niri_dir: root.join("home/.config/niri"),
            state_dir: root.join("home/.local/state/blazeos"),
            last_good_dir: root.join("home/.local/state/blazeos/last_good_config"),
            broken_dir: root.join("home/.local/state/blazeos/broken_config"),
            recovery_state_path: root.join("home/.local/state/blazeos/session-recovery.json"),
            system_niri_paths: vec![sys_niri],
            niri_bin: niri_bin.clone(),
        };
        (paths, niri_bin)
    }

    #[test]
    fn healthy_compositor_surviving_window_promotes_last_good() {
        let tmp = TempDir::new().unwrap();
        let (paths, niri_bin) = setup_paths(
            &tmp,
            "#!/bin/sh\nif [ \"$1\" = validate ]; then exit 0; fi\nsleep 0.25\nexit 0\n",
        );
        fs::create_dir_all(&paths.user_solar_dir).unwrap();
        fs::write(paths.user_niri_kdl(), "// custom healthy\n").unwrap();

        let prep = reconcile_and_validate_session_configs(&paths);
        let code = run_supervised_compositor(
            &niri_bin,
            &paths,
            prep,
            Duration::from_millis(80),
            &[],
        )
        .unwrap();
        assert_eq!(code, 0);
        assert!(paths.last_good_niri_kdl().is_file());
        assert!(fs::read_to_string(paths.last_good_niri_kdl())
            .unwrap()
            .contains("custom healthy"));
    }

    #[test]
    fn early_crash_with_custom_config_recovers_and_retries_in_session() {
        let tmp = TempDir::new().unwrap();
        let (paths, niri_bin) = setup_paths(
            &tmp,
            r#"#!/bin/sh
if [ "$1" = "validate" ]; then exit 0; fi
cfg="$3"
if grep -q "crash-trigger" "$cfg"; then
    exit 1
fi
sleep 0.15
exit 0
"#,
        );
        fs::create_dir_all(&paths.user_solar_dir).unwrap();
        fs::write(paths.user_niri_kdl(), "// crash-trigger custom config\n").unwrap();

        let prep = reconcile_and_validate_session_configs(&paths);
        let code = run_supervised_compositor(
            &niri_bin,
            &paths,
            prep,
            Duration::from_millis(80),
            &[],
        )
        .unwrap();
        assert_eq!(code, 0);
        let rec = load_recovery_state(&paths).unwrap().unwrap();
        assert_eq!(rec.reason, SessionRecoveryReason::EarlyCompositorCrash);
        assert!(!rec.root_rollback_triggered);
        assert!(rec.pending_notice);
        assert!(fs::read_to_string(paths.user_niri_kdl())
            .unwrap()
            .contains("stock system default"));
    }

    #[test]
    fn early_crash_with_stock_config_propagates_nonzero_exit_for_wrapper() {
        let tmp = TempDir::new().unwrap();
        let (paths, niri_bin) = setup_paths(
            &tmp,
            "#!/bin/sh\nif [ \"$1\" = validate ]; then exit 0; fi\nexit 1\n",
        );
        let prep = reconcile_and_validate_session_configs(&paths);
        let code = run_supervised_compositor(
            &niri_bin,
            &paths,
            prep,
            Duration::from_millis(500),
            &[],
        )
        .unwrap();
        assert_eq!(code, 1);
        assert!(load_recovery_state(&paths).unwrap().is_none());
    }

    #[test]
    fn clean_zero_exit_within_window_does_not_trigger_recovery() {
        let tmp = TempDir::new().unwrap();
        let (paths, niri_bin) = setup_paths(
            &tmp,
            "#!/bin/sh\nif [ \"$1\" = validate ]; then exit 0; fi\nexit 0\n",
        );
        fs::create_dir_all(&paths.user_solar_dir).unwrap();
        fs::write(paths.user_niri_kdl(), "// quick clean logout\n").unwrap();

        let prep = reconcile_and_validate_session_configs(&paths);
        let code = run_supervised_compositor(
            &niri_bin,
            &paths,
            prep,
            Duration::from_millis(500),
            &[],
        )
        .unwrap();
        assert_eq!(code, 0);
        assert!(load_recovery_state(&paths).unwrap().is_none());
        assert!(!paths.last_good_niri_kdl().exists());
    }

    #[test]
    fn stage2_freeze_guard_marker_revives_compositor_after_crash_window_without_root_rollback() {
        let tmp = TempDir::new().unwrap();
        let state_dir = tmp.path().join("home/.local/state/blazeos");
        let counter_file = tmp.path().join("runs.txt");
        let pending_file = state_dir.join("freeze-recovery-pending.json");

        let script = format!(
            r#"#!/bin/sh
if [ "$1" = "validate" ]; then exit 0; fi
count=0
if [ -f "{counter}" ]; then count=$(cat "{counter}"); fi
count=$((count + 1))
echo "$count" > "{counter}"
if [ "$count" -eq 1 ]; then
    sleep 0.12
    mkdir -p "{sdir}"
    now=$(date +%s)
    cat > "{pending}" <<EOF
{{"schema_version":1,"kind":"stage2_compositor_restarted","created_at_epoch_secs":$now,"created_at_rfc3339":"2026-12-14T21:00:00Z","killed_niri_pid":$$,"reason":"Forza Horizon 4 GPU hang","killed_game_name":"ForzaHorizon4.exe","gpu_hint":"amdgpu ring timeout","report_path":null,"revival_consumed":false,"notice_pending":true,"root_rollback_triggered":false}}
EOF
    exit 137
fi
sleep 0.10
exit 0
"#,
            counter = counter_file.display(),
            sdir = state_dir.display(),
            pending = pending_file.display(),
        );

        let (paths, niri_bin) = setup_paths(&tmp, &script);
        let prep = reconcile_and_validate_session_configs(&paths);
        let code = run_supervised_compositor(
            &niri_bin,
            &paths,
            prep,
            Duration::from_millis(50),
            &[],
        )
        .unwrap();

        assert_eq!(code, 0);
        assert_eq!(fs::read_to_string(&counter_file).unwrap().trim(), "2");
        assert!(
            load_recovery_state(&paths).unwrap().is_none(),
            "Freeze-Guard revival must not quarantine healthy user config as broken"
        );
        let fg_paths = FreezeGuardPaths::from_state_dir(state_dir);
        let notice = solar_common::freeze_guard::load_pending_notice(&fg_paths)
            .unwrap()
            .expect("post-recovery toast notice must remain pending for solar-shell autostart");
        assert!(notice.revival_consumed);
        assert!(notice.notice_pending);
        assert!(!notice.root_rollback_triggered);
    }
}
