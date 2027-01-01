//! `/usr/bin/bsm` — CLI & machine-readable `--json` interface for BSM (Portadora macOS).
//!
//! Strictly rootless (`ROOT_EXECUTION_BLOCKED` on `euid == 0`).

use anyhow::{bail, Result};
use blaze_bsm::apps::{install_package_file, sync_desktop_entries, AppRegistry};
use blaze_bsm::daemon::daemon_call;
use blaze_bsm::host_probe::run_host_doctor;
use blaze_bsm::provisioner::{
    ensure_runtime_password, save_runtime_password, start_setup, ProvSnapshot, SetupOptions,
};
use blaze_bsm::runtime_host::RuntimeHost;
use blaze_bsm::toolchain::{
    inspect_toolchain, install_prebuilt_toolchain, stage_patched_source_build,
};
use blaze_bsm::{require_non_root, BsmConfig, BsmPaths, GraphicsMode, BSM_VERSION};
use serde_json::{json, Value};
use std::path::PathBuf;

fn print_usage() {
    println!(
        "BSM — Blaze Subsystem for macOS (Portadora macOS v{BSM_VERSION})\n\n\
         Usage:\n\
           bsm doctor [--json]\n\
           bsm status [--json]\n\
           bsm toolchain status [--json]\n\
           bsm toolchain install [--json]\n\
           bsm toolchain build-patched [--json]\n\
           bsm setup [--macos VER] [--installer-img PATH] [--storage-dir DIR] [--json]\n\
           bsm start [--json]\n\
           bsm stop [--force] [--json]\n\
           bsm pause [--json]\n\
           bsm resume [--json]\n\
           bsm eject [--json]\n\
           bsm optimize [--json]\n\
           bsm fullscreen [--dry-run]\n\
           bsm apps list [--json]\n\
           bsm apps sync [--json]\n\
           bsm apps install <file> [--json]\n\
           bsm apps launch <bundle_id_or_name> [--json]\n\
           bsm config get [--json]\n\
           bsm config set [--cpus N] [--memory-mib N] [--resolution WxH] [--graphics reims-vgpu|vmware-svga] [--ctrl-as-command true|false] [--webdav true|false] [--json]\n\
           bsm password show [--json]\n\
           bsm password set <new_password> [--json]\n\
           bsm snapshot <label> [--json]\n\
           bsm webdav [status|reload] [--json]\n\
           bsm daemon stop [--json]"
    );
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn flag_val<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    let mut i = 1;
    while i < args.len() {
        if args[i] == flag {
            return args.get(i + 1).map(String::as_str);
        }
        i += 1;
    }
    None
}

fn emit(val: &Value, json_mode: bool) {
    if json_mode {
        println!("{}", serde_json::to_string_pretty(val).unwrap_or_default());
    } else {
        println!("{}", serde_json::to_string_pretty(val).unwrap_or_default());
    }
}

fn main() {
    if let Err(msg) = require_non_root() {
        eprintln!("{msg}");
        std::process::exit(1);
    }
    if let Err(e) = run() {
        let json_mode = std::env::args().any(|a| a == "--json");
        if json_mode {
            println!("{}", json!({ "ok": false, "error": format!("{e:#}") }));
        } else {
            eprintln!("bsm error: {e:#}");
        }
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let json_mode = has_flag(&args, "--json");
    let cmd = args.get(1).map(String::as_str).unwrap_or("help");
    if matches!(cmd, "help" | "-h" | "--help") {
        print_usage();
        return Ok(());
    }

    let paths = BsmPaths::from_env()?;
    let mut cfg = BsmConfig::load(&paths);

    match cmd {
        "doctor" => {
            let report = run_host_doctor(&paths);
            if json_mode {
                emit(&serde_json::to_value(report)?, true);
            } else {
                println!(
                    "BSM Host Doctor — Overall: {:?} (Kernel {}, SELinux {}, RAM {:.1} GiB, Free {:.1} GiB{})",
                    report.overall_status,
                    report.kernel_version,
                    report.selinux_mode,
                    report.host_ram_mib as f64 / 1024.0,
                    report.storage_free_gib,
                    if report.storage_is_btrfs { " Btrfs" } else { "" }
                );
                for c in &report.checks {
                    println!("  [{:?}] {}: {}", c.status, c.label, c.detail);
                }
                for r in &report.recommendations {
                    println!("  -> {r}");
                }
            }
        }
        "status" => {
            if let Ok(resp) = daemon_call(&paths, "status", json!({})) {
                emit(&serde_json::to_value(resp)?, json_mode);
            } else {
                let host = RuntimeHost::new(paths.clone(), &cfg.vm_name);
                let out = json!({
                    "version": BSM_VERSION,
                    "daemon_running": false,
                    "runtime": host.status(&cfg),
                    "toolchain": inspect_toolchain(&paths),
                    "setup": ProvSnapshot::load(&paths),
                    "config": cfg,
                });
                emit(&out, json_mode);
            }
        }
        "toolchain" => {
            let sub = args.get(2).map(String::as_str).unwrap_or("status");
            match sub {
                "status" => emit(&serde_json::to_value(inspect_toolchain(&paths))?, json_mode),
                "install" => {
                    let mut logs = Vec::new();
                    let tc = install_prebuilt_toolchain(&paths, |m| {
                        if !json_mode {
                            println!("==> {m}");
                        }
                        logs.push(m.to_string());
                    })?;
                    emit(&json!({ "ok": true, "toolchain": tc, "log": logs }), json_mode);
                }
                "build-patched" => {
                    let script = stage_patched_source_build(&paths)?;
                    emit(
                        &json!({
                            "ok": true,
                            "script": script.display().to_string(),
                            "hint": format!("Run: bash {}", script.display())
                        }),
                        json_mode,
                    );
                }
                other => bail!("unknown toolchain subcommand: '{other}'"),
            }
        }
        "setup" => {
            let opts = SetupOptions {
                macos_version: flag_val(&args, "--macos").map(String::from),
                offline_installer_img: flag_val(&args, "--installer-img").map(PathBuf::from),
                storage_dir: flag_val(&args, "--storage-dir").map(PathBuf::from),
            };
            let snap = start_setup(&paths, &mut cfg, &opts)?;
            emit(&serde_json::to_value(snap)?, json_mode);
        }
        "start" => {
            let host = RuntimeHost::new(paths.clone(), &cfg.vm_name);
            let st = host.ensure_running(&mut cfg)?;
            emit(&serde_json::to_value(st)?, json_mode);
        }
        "stop" => {
            let force = has_flag(&args, "--force");
            if let Ok(resp) = daemon_call(&paths, "vm_stop", json!({ "force": force })) {
                emit(&serde_json::to_value(resp)?, json_mode);
            } else {
                RuntimeHost::new(paths.clone(), &cfg.vm_name).stop(force)?;
                emit(&json!({ "ok": true, "stopped": true, "force": force }), json_mode);
            }
        }
        "pause" => {
            RuntimeHost::new(paths.clone(), &cfg.vm_name).pause()?;
            emit(&json!({ "ok": true, "paused": true }), json_mode);
        }
        "resume" => {
            RuntimeHost::new(paths.clone(), &cfg.vm_name).resume()?;
            emit(&json!({ "ok": true, "resumed": true }), json_mode);
        }
        "eject" => {
            let msg = RuntimeHost::new(paths.clone(), &cfg.vm_name).eject_installer()?;
            emit(&json!({ "ok": true, "message": msg }), json_mode);
        }
        "optimize" => {
            let host_ram_mib = std::fs::read_to_string("/proc/meminfo")
                .map(|s| blaze_bsm::host_probe::parse_meminfo_total_mib(&s))
                .unwrap_or(16_384);
            let applied = RuntimeHost::new(paths.clone(), &cfg.vm_name)
                .apply_max_performance_preset(&mut cfg, host_ram_mib)?;
            emit(
                &json!({
                    "ok": true,
                    "applied": applied,
                    "config": cfg,
                    "note": "Changes take effect cleanly on the next VM start."
                }),
                json_mode,
            );
        }
        "fullscreen" => {
            let dry_run = has_flag(&args, "--dry-run");
            let sibling = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.join("solar-shell")))
                .filter(|p| p.is_file());
            let bin = sibling.unwrap_or_else(|| PathBuf::from("/usr/bin/solar-shell"));
            let mut cmd = std::process::Command::new(bin);
            cmd.arg("bsm-fullscreen");
            if dry_run {
                cmd.arg("--dry-run");
            }
            let status = cmd.status()?;
            if !status.success() {
                bail!("bsm-fullscreen exited with {status}");
            }
        }
        "apps" => {
            let sub = args.get(2).map(String::as_str).unwrap_or("list");
            match sub {
                "list" => {
                    let apps = AppRegistry::load(&paths).merged_catalog();
                    if json_mode {
                        emit(&serde_json::to_value(apps)?, true);
                    } else {
                        for a in apps {
                            let tag = if a.is_system { "system" } else { "installed" };
                            println!("  [{tag}] {} ({})", a.name, a.bundle_id);
                        }
                    }
                }
                "sync" => {
                    let apps = AppRegistry::load(&paths).merged_catalog();
                    let (written, pruned) = sync_desktop_entries(
                        &paths.user_applications_dir(),
                        &paths.icons_dir,
                        "/usr/bin/bsmlaunch",
                        &apps,
                    )?;
                    emit(
                        &json!({ "ok": true, "written": written, "pruned": pruned }),
                        json_mode,
                    );
                }
                "install" => {
                    let file = args
                        .get(3)
                        .map(PathBuf::from)
                        .ok_or_else(|| anyhow::anyhow!("missing installer path"))?;
                    let out = install_package_file(&paths, cfg.ssh_port, &file)?;
                    emit(&json!({ "ok": true, "output": out }), json_mode);
                }
                "launch" => {
                    let app = args
                        .get(3)
                        .ok_or_else(|| anyhow::anyhow!("missing bundle_id or app name"))?;
                    let resp = daemon_call(&paths, "launch_app", json!({ "app": app }))?;
                    emit(&serde_json::to_value(resp)?, json_mode);
                }
                other => bail!("unknown apps subcommand: '{other}'"),
            }
        }
        "config" => {
            let sub = args.get(2).map(String::as_str).unwrap_or("get");
            match sub {
                "get" => emit(&serde_json::to_value(&cfg)?, json_mode),
                "set" => {
                    let mut rpc_args = serde_json::Map::new();
                    if let Some(v) = flag_val(&args, "--cpus") {
                        let cpus = v.parse::<u32>()?.clamp(1, 64);
                        cfg.cpus = cpus;
                        rpc_args.insert("cpus".into(), json!(cpus));
                    }
                    if let Some(v) = flag_val(&args, "--memory-mib") {
                        let mem = v.parse::<u64>()?.max(2048);
                        cfg.memory_mib = mem;
                        rpc_args.insert("memory_mib".into(), json!(mem));
                    }
                    if let Some(v) = flag_val(&args, "--resolution") {
                        blaze_bsm::validate_resolution(v)?;
                        cfg.display_resolution = v.to_string();
                        rpc_args.insert("display_resolution".into(), json!(v));
                    }
                    let mut pending_graphics: Option<GraphicsMode> = None;
                    if let Some(v) = flag_val(&args, "--graphics") {
                        let mode = GraphicsMode::parse(v)
                            .ok_or_else(|| anyhow::anyhow!("invalid graphics mode: {v}"))?;
                        pending_graphics = Some(mode);
                        rpc_args.insert("graphics_mode".into(), json!(v));
                    }
                    if let Some(v) = flag_val(&args, "--ctrl-as-command") {
                        let val: bool = v.parse()?;
                        cfg.ctrl_as_command = val;
                        rpc_args.insert("ctrl_as_command".into(), json!(val));
                    }
                    if let Some(v) = flag_val(&args, "--webdav") {
                        let val: bool = v.parse()?;
                        cfg.webdav_enabled = val;
                        rpc_args.insert("webdav_enabled".into(), json!(val));
                    }
                    match daemon_call(&paths, "set_config", Value::Object(rpc_args)) {
                        Ok(resp) if resp.ok => emit(&resp.data, json_mode),
                        Ok(resp) => bail!(
                            "{}",
                            resp.error.unwrap_or_else(|| "daemon set_config failed".into())
                        ),
                        Err(_) => {
                            if let Some(mode) = pending_graphics {
                                RuntimeHost::new(paths.clone(), &cfg.vm_name)
                                    .set_graphics(&mut cfg, mode)?;
                            }
                            cfg.save(&paths)?;
                            emit(&serde_json::to_value(&cfg)?, json_mode);
                        }
                    }
                }
                other => bail!("unknown config subcommand: '{other}'"),
            }
        }
        "password" => {
            let sub = args.get(2).map(String::as_str).unwrap_or("show");
            match sub {
                "show" => {
                    let pw = ensure_runtime_password(&paths)?;
                    if json_mode {
                        emit(&json!({ "password": pw }), true);
                    } else {
                        println!("{pw}");
                    }
                }
                "set" => {
                    let pw = args
                        .get(3)
                        .ok_or_else(|| anyhow::anyhow!("missing new password"))?;
                    save_runtime_password(&paths, pw)?;
                    emit(&json!({ "ok": true, "saved": true }), json_mode);
                }
                other => bail!("unknown password subcommand: '{other}'"),
            }
        }
        "snapshot" => {
            let label = args.get(2).map(String::as_str).unwrap_or("manual");
            let dest = RuntimeHost::new(paths.clone(), &cfg.vm_name).create_btrfs_snapshot(label)?;
            emit(
                &json!({ "ok": true, "snapshot": dest.display().to_string() }),
                json_mode,
            );
        }
        "webdav" => {
            let sub = args.get(2).map(String::as_str).unwrap_or("status");
            match sub {
                "reload" => match daemon_call(&paths, "webdav_reload", json!({})) {
                    Ok(resp) if resp.ok => emit(&serde_json::to_value(resp)?, json_mode),
                    Ok(resp) => bail!(
                        "{}",
                        resp.error.unwrap_or_else(|| "webdav_reload failed".into())
                    ),
                    Err(_) => {
                        emit(
                            &json!({
                                "enabled": cfg.webdav_enabled,
                                "daemon_running": false,
                                "shared_folders": cfg.shared_folders,
                            }),
                            json_mode,
                        );
                    }
                },
                "status" | "--json" => {
                    if let Ok(resp) = daemon_call(&paths, "webdav_status", json!({})) {
                        emit(&serde_json::to_value(resp)?, json_mode);
                    } else {
                        emit(
                            &json!({
                                "enabled": cfg.webdav_enabled,
                                "daemon_running": false,
                                "shared_folders": cfg.shared_folders,
                            }),
                            json_mode,
                        );
                    }
                }
                other => bail!("unknown webdav subcommand: '{other}'"),
            }
        }
        "daemon" => {
            let sub = args.get(2).map(String::as_str).unwrap_or("status");
            match sub {
                "stop" => {
                    let resp = daemon_call(&paths, "shutdown_daemon", json!({}))?;
                    emit(&serde_json::to_value(resp)?, json_mode);
                }
                _ => {
                    let resp = daemon_call(&paths, "ping", json!({}))?;
                    emit(&serde_json::to_value(resp)?, json_mode);
                }
            }
        }
        other => bail!("unknown command '{other}' (run `bsm help`)"),
    }
    Ok(())
}
