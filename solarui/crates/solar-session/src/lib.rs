//! Supervised compositor runner and Tier 2 Session Health enforcement for `solar-session`.

use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Once;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use solar_common::session_health::{
    handle_early_compositor_crash, promote_to_last_good, PreparedSessionConfig, SessionHealthPaths,
};
use tracing::{error, info, warn};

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
        ACTIVE_CHILD_PID.store(child.id() as libc::pid_t, Ordering::Relaxed);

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
}
