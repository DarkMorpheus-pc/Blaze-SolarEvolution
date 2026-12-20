//! `/usr/bin/bsmd` — Foreground/systemd-user daemon for BSM (Portadora macOS).

use blaze_bsm::daemon::run_daemon;
use blaze_bsm::{require_non_root, BsmPaths};

#[tokio::main]
async fn main() {
    if let Err(msg) = require_non_root() {
        eprintln!("{msg}");
        std::process::exit(1);
    }
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let paths = match BsmPaths::from_env() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("bsmd path error: {e:#}");
            std::process::exit(1);
        }
    };
    if let Err(e) = run_daemon(paths).await {
        eprintln!("bsmd error: {e:#}");
        std::process::exit(1);
    }
}
