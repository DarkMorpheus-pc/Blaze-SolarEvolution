//! `/usr/bin/bsmlaunch` — Desktop shortcut launcher for macOS apps via `bsmd`.

use blaze_bsm::daemon::daemon_call;
use blaze_bsm::{require_non_root, BsmPaths};
use serde_json::json;
use std::process::{Command, Stdio};
use std::time::Duration;

fn main() {
    if let Err(msg) = require_non_root() {
        eprintln!("{msg}");
        std::process::exit(1);
    }
    let Some(app) = std::env::args().nth(1) else {
        eprintln!("Usage: bsmlaunch <bundle_id_or_app_name>");
        std::process::exit(2);
    };
    let paths = match BsmPaths::from_env() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("bsmlaunch error: {e:#}");
            std::process::exit(1);
        }
    };

    if daemon_call(&paths, "ping", json!({})).is_err() {
        let bsmd_bin = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("bsmd")))
            .filter(|p| p.is_file())
            .unwrap_or_else(|| std::path::PathBuf::from("bsmd"));
        let _ = Command::new(bsmd_bin)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        for _ in 0..30 {
            if daemon_call(&paths, "ping", json!({})).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    match daemon_call(&paths, "launch_app", json!({ "app": app })) {
        Ok(resp) if resp.ok => {}
        Ok(resp) => {
            eprintln!(
                "bsmlaunch failed: {}",
                resp.error.unwrap_or_else(|| "unknown error".into())
            );
            std::process::exit(1);
        }
        Err(e) => {
            eprintln!("bsmlaunch cannot reach bsmd: {e:#}");
            std::process::exit(1);
        }
    }
}
