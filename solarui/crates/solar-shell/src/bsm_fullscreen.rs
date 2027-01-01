//! Tam macOS Modu (`solar-shell bsm-fullscreen` / `blaze-bsm-fullscreen`).
//!
//! Temporarily suspends active BlazeOS desktop shells (Noctalia, Caelestia, end4-pC,
//! ii-p3drovfx, We10X) and their background Python/clipboard helpers — exact mirror of
//! GameZone standalone mode — maximizes macOS `reims-vgpu` in true Niri fullscreen, and
//! cleanly restores the previous shell engine once the VM stops or the session exits.
//!
//! Safety invariants:
//! - Strictly rootless (`ROOT_EXECUTION_BLOCKED` on `euid == 0`).
//! - Never touches `niri`, `pipewire`, `blaze-freeze-guard`, or running `qemu-system-x86_64`.
//! - Supports `--dry-run` returning a live JSON report with zero side effects.

use crate::providers::ShellProvider;
use crate::{engine, live_companion, providers, supervisor, switcher};
use anyhow::{Context, Result};
use blaze_bsm::runtime_host::RuntimeHost;
use blaze_bsm::{require_non_root, BsmConfig, BsmPaths};
use serde::Serialize;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tracing::{info, warn};

#[derive(Debug, Serialize)]
struct FullscreenDryRunReport {
    mode: &'static str,
    dry_run: bool,
    active_shell: String,
    restore_shell: String,
    reclaimable_rss_mib: u64,
    shell_processes: Vec<ShellProcInfo>,
    vm_state: String,
    vm_pid: Option<u32>,
    vm_rss_mib: u64,
    installer_attached: bool,
    dedicated_fullscreen_cfg: bool,
    actions: Vec<&'static str>,
}

#[derive(Debug, Serialize)]
struct ShellProcInfo {
    pid: u32,
    rss_mib: u64,
    name: String,
}

fn is_shell_or_helper_cmdline(cmd: &str) -> Option<&'static str> {
    let lower = cmd.to_ascii_lowercase();
    if lower.contains("qemu-system-") || lower.contains("bsm-fullscreen") || lower.contains("niri --session") {
        return None;
    }
    if lower.contains("quickshell") && (lower.contains("ii-p3drovfx") || lower.contains("caelestia") || lower.contains("end4") || lower.contains("we10x") || lower.contains("quickshell/ii")) {
        return Some("quickshell-desktop-shell");
    }
    if lower.contains("noctalia") && !lower.contains("solar-shell") {
        return Some("noctalia");
    }
    if lower.contains("solarui-layer") && !lower.contains(" msg ") && !lower.contains(" ctl ") {
        return Some("solarui-layer");
    }
    if lower.contains("privacy_probe.py") {
        return Some("privacy_probe.py");
    }
    if lower.contains("jobview_monitor.py") {
        return Some("jobview_monitor.py");
    }
    if lower.contains("ai_status_monitor.py") {
        return Some("ai_status_monitor.py");
    }
    if lower.contains("wl-paste") && lower.contains("cliphist") {
        return Some("wl-paste/cliphist");
    }
    None
}

fn scan_reclaimable_shell_procs() -> (Vec<ShellProcInfo>, u64) {
    let mut procs = Vec::new();
    let mut total_kib = 0u64;
    let Ok(entries) = fs::read_dir("/proc") else {
        return (procs, 0);
    };
    for entry in entries.flatten() {
        let fname = entry.file_name();
        let Some(pid_str) = fname.to_str() else { continue };
        if !pid_str.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(pid) = pid_str.parse::<u32>() else { continue };
        let Ok(raw_cmd) = fs::read(entry.path().join("cmdline")) else { continue };
        let cmdline = String::from_utf8_lossy(&raw_cmd).replace('\0', " ");
        let Some(label) = is_shell_or_helper_cmdline(&cmdline) else { continue };
        let rss_kib = fs::read_to_string(entry.path().join("status"))
            .ok()
            .and_then(|st| {
                st.lines().find_map(|l| {
                    l.strip_prefix("VmRSS:")
                        .and_then(|r| r.split_whitespace().next())
                        .and_then(|n| n.parse::<u64>().ok())
                })
            })
            .unwrap_or(0);
        total_kib = total_kib.saturating_add(rss_kib);
        procs.push(ShellProcInfo {
            pid,
            rss_mib: rss_kib / 1024,
            name: label.to_string(),
        });
    }
    procs.sort_by(|a, b| b.rss_mib.cmp(&a.rss_mib));
    (procs, total_kib / 1024)
}

fn is_pid_alive(pid: u32) -> bool {
    pid > 1 && Path::new(&format!("/proc/{pid}/stat")).exists()
}

fn find_reims_window_id() -> Option<(u64, bool)> {
    let out = Command::new("niri")
        .args(["msg", "--json", "windows"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let val: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    for w in val.as_array()? {
        if w["app_id"].as_str() == Some("reims-vgpu") {
            let id = w["id"].as_u64()?;
            let is_fs = w["is_fullscreen"].as_bool().unwrap_or(false)
                || (w["layout"]["window_size"][0].as_i64() == Some(1920)
                    && w["layout"]["window_size"][1].as_i64() == Some(1080)
                    && w["is_floating"].as_bool() == Some(false));
            return Some((id, is_fs));
        }
    }
    None
}

fn focus_and_fullscreen_reims_window(timeout: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if let Some((wid, already_fs)) = find_reims_window_id() {
            let _ = Command::new("niri")
                .args(["msg", "action", "focus-window", "--id", &wid.to_string()])
                .status();
            std::thread::sleep(Duration::from_millis(180));
            if !already_fs {
                let _ = Command::new("niri")
                    .args(["msg", "action", "fullscreen-window"])
                    .status();
            }
            return true;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    false
}

pub async fn run_bsm_fullscreen_session(dry_run: bool) -> Result<()> {
    if let Err(msg) = require_non_root() {
        anyhow::bail!("{msg}");
    }

    let paths = BsmPaths::from_env()?;
    let mut cfg = BsmConfig::load(&paths);
    let host = RuntimeHost::new(paths.clone(), &cfg.vm_name);
    let rt_status = host.status(&cfg);

    let sup = supervisor::SolarShellSupervisor::new();
    let desired = sup.load_desired_state().unwrap_or_default();
    let prev_engine = desired.desired_engine;
    let (shell_procs, reclaimable_rss_mib) = scan_reclaimable_shell_procs();

    if dry_run {
        let report = FullscreenDryRunReport {
            mode: "tam-macos-modu",
            dry_run: true,
            active_shell: prev_engine.as_str().to_string(),
            restore_shell: prev_engine.as_str().to_string(),
            reclaimable_rss_mib,
            shell_processes: shell_procs,
            vm_state: format!("{:?}", rt_status.state).to_ascii_lowercase(),
            vm_pid: rt_status.pid,
            vm_rss_mib: rt_status.rss_mib,
            installer_attached: host.has_installer_attached(),
            dedicated_fullscreen_cfg: cfg.dedicated_fullscreen,
            actions: vec![
                "write bsm-fullscreen-active.lock & bsm_prev_shell.txt",
                "stop active BlazeOS desktop shells & python/cliphist helpers (keeps niri, pipewire, blaze-freeze-guard)",
                "attach to running bsm-default VM or start it in borderless mode",
                "focus reims-vgpu window and toggle Niri true fullscreen",
                "wait until VM exits or SIGTERM/SIGINT, then restore previous BlazeOS shell & cliphist",
            ],
        };
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }

    // Detach from parent shell process group so stopping quickshell never kills this supervisor.
    unsafe {
        libc::setsid();
        libc::signal(libc::SIGHUP, libc::SIG_IGN);
    }

    let runtime_dir = solar_common::get_solar_runtime_dir();
    let _ = fs::create_dir_all(&runtime_dir);
    let my_pid = std::process::id();
    let prev_shell_file = runtime_dir.join("bsm_prev_shell.txt");
    let bsm_lock = runtime_dir.join("bsm-fullscreen-active.lock");
    let compat_gz_lock = runtime_dir.join("gamezone-active.lock");

    let _ = fs::write(&prev_shell_file, prev_engine.as_str());
    let _ = fs::write(&bsm_lock, my_pid.to_string());

    // Compatibility guard for older already-running `solar-shell autostart` watchdogs that only check
    // `gamezone-active.lock`. Never overwrite a lock owned by a live GameZone process.
    let mut wrote_compat_lock = false;
    let live_gz = fs::read_to_string(&compat_gz_lock)
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .is_some_and(is_pid_alive);
    if !live_gz {
        let _ = fs::write(&compat_gz_lock, my_pid.to_string());
        wrote_compat_lock = true;
    }

    info!(
        "Tam macOS Modu başlatıldı (pid={my_pid}). Önceki kabuk kaydedildi: {:?}. Arka plan kabukları durduruluyor (~{} MiB RAM açılacak)...",
        prev_engine, reclaimable_rss_mib
    );

    // Stop desktop shells & non-essential helpers (NEVER touch niri, pipewire, freeze-guard, qemu).
    live_companion::stop_live_companion_sync();
    let _ = providers::NoctaliaProvider::default().stop().await;
    let _ = providers::CaelestiaProvider::default().stop().await;
    let _ = providers::End4PcProvider::default().stop().await;
    let _ = providers::IiP3drovfxProvider::default().stop().await;
    let _ = providers::We10xProvider::default().stop().await;
    let _ = providers::SolarNativeProvider::default().stop().await;

    for pattern in [
        "(qs|quickshell).*caelestia",
        "(qs|quickshell).*end4",
        "(qs|quickshell).*ii-p3drovfx",
        "(qs|quickshell).*we10x",
        "privacy_probe\\.py",
        "jobview_monitor\\.py",
        "ai_status_monitor\\.py",
        "wl-paste --watch cliphist",
        "solar-shell (run|gui|taskbar|window)",
    ] {
        let _ = Command::new("pkill").args(["-TERM", "-f", pattern]).status();
    }
    let _ = Command::new("pkill").args(["-TERM", "-x", "noctalia"]).status();
    let _ = Command::new("pkill").args(["-TERM", "-x", "solarui-layer"]).status();

    // Ensure macOS VM is running (attaches cleanly without interrupting an already live VM).
    if host.verified_pid().is_none() {
        if let Err(err) = host
            .ensure_running(&mut cfg)
            .context("Tam macOS Modu için macOS VM başlatılamadı")
        {
            let _ = fs::remove_file(&bsm_lock);
            if wrote_compat_lock {
                if fs::read_to_string(&compat_gz_lock)
                    .ok()
                    .is_some_and(|s| s.trim() == my_pid.to_string())
                {
                    let _ = fs::remove_file(&compat_gz_lock);
                }
            }
            let _ = crate::switcher::switch_to_engine(prev_engine).await;
            return Err(err);
        }
    }

    if !focus_and_fullscreen_reims_window(Duration::from_secs(25)) {
        warn!("reims-vgpu penceresi 25 sn içinde bulunamadı; VM izlemeye devam ediliyor.");
    }

    // Wait cleanly until the VM exits OR user sends SIGINT/SIGTERM to exit Dedicated Mode.
    let mut sigterm =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
    loop {
        if host.verified_pid().is_none() {
            info!("macOS VM kapandı; BlazeOS masaüstü kabuğu geri yükleniyor...");
            break;
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(2)) => {}
            _ = tokio::signal::ctrl_c() => {
                info!("SIGINT alındı; Tam macOS Modu sonlandırılıyor (VM çalışıyorsa dokunulmuyor)...");
                break;
            }
            _ = async {
                if let Some(ref mut s) = sigterm {
                    let _ = s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {
                info!("SIGTERM alındı; Tam macOS Modu sonlandırılıyor...");
                break;
            }
        }
    }

    // Cleanly remove ONLY locks owned by this session.
    let _ = fs::remove_file(&bsm_lock);
    if wrote_compat_lock {
        if fs::read_to_string(&compat_gz_lock)
            .ok()
            .is_some_and(|s| s.trim() == my_pid.to_string())
        {
            let _ = fs::remove_file(&compat_gz_lock);
        }
    }

    let target_engine = fs::read_to_string(&prev_shell_file)
        .ok()
        .and_then(|s| s.trim().parse::<engine::ShellEngine>().ok())
        .or_else(|| sup.load_desired_state().ok().map(|d| d.desired_engine))
        .unwrap_or(prev_engine);

    info!("BlazeOS masaüstü kabuğu geri yükleniyor: {:?}...", target_engine);
    let sw = switcher::SolarShellSwitcher::new();
    if let Err(e) = sw.switch_engine(target_engine).await {
        warn!("Kabuk geri yükleme hatası ({e:#}); reconcile deneniyor...");
        let _ = sup.reconcile().await;
    }

    // Restart clipboard watcher detached so normal desktop copy/paste history resumes.
    let _ = Command::new("wl-paste")
        .args(["--watch", "cliphist", "store"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();

    Ok(())
}
