//! `blaze-bootctl` CLI entrypoint for the BlazeOS boot state machine and transactional updates.

use std::env;
use std::path::PathBuf;
use std::process;

use blaze_boot_state::adapter::BootloaderKind;
use blaze_boot_state::btrfs_ops::SwapMode;
use blaze_boot_state::error::{BootStateError, EXIT_HEALTH_CHECK_FAILED, EXIT_OK, EXIT_USAGE};
use blaze_boot_state::health::HealthRunOptions;
use blaze_boot_state::machine::{
    bless_boot, create_manual_generation, gc_all, inspect_boot_status, manual_rollback, mark_good,
    reconcile_boot, run_system_health, sync_boot_entries, sync_grub_config, sync_limine_config,
    txn_abort, txn_begin, txn_commit, BlessBootParams, BlessOutcome, BootStateOptions,
    BtrfsRootBackend, ReconcileOutcome, ReconcileParams, TxnBeginParams, TxnCommitParams,
};
use blaze_generations::gc::GcPolicy;
use blaze_generations::manifest::GenerationReason;
use blaze_layout::engine::is_live_system_root;
use serde::Serialize;

struct GlobalOpts {
    boot: BootStateOptions,
    json: bool,
    args: Vec<String>,
}

fn print_usage() {
    eprintln!(
        "Usage: blaze-bootctl [--target-root <PATH>] [--boot-root <PATH>] [--esp-root <PATH>] [--gen-root <PATH>] [--blaze-state-dir <PATH>] [--grubenv <PATH>] [--btrfs-device <DEV>] [--bootloader <auto|grub|limine>] [--json] <COMMAND> [ARGS]

Commands:
  status
  txn-begin [--id <ID>] [--reason <REASON>] [--tries <N>] [--no-auto-migrate] [--strict-btrfs] [--estimated-kernel-bytes <N>]
  txn-commit [--gen <ID>] [--kernel <VER>] [--no-driver-gate] [--force-driver-gate] [--critical <KMOD>]
  txn-abort [--gen <ID>] [--restore-root] [--reason <TEXT>]
  reconcile-boot [--no-consume-try] [--no-root-swap] [--fail <REASON>] [--once-per-boot] [--reboot-if-snapshot-boot] [--explicit-rollback]
  mark-good [--gen <ID>] [--prune-leftovers] [--gc]
  rollback --to <ID|SNAP> [--reason <TEXT>]
  promote --to <ID|SNAP> [--reason <TEXT>]
  snapshot-create [--reason <REASON>] [--note <TEXT>]
  sync-boot-entries
  grub-sync [--force-mkconfig] [--no-mkconfig]
  limine-sync
  health-check [--health-dir <PATH>] [--etc-health-dir <PATH>] [--timeout-secs <N>] [--required-only] [--no-save]
  bless-boot [--health-dir <PATH>] [--etc-health-dir <PATH>] [--timeout-secs <N>] [--prune-leftovers] [--gc] [--auto-reboot] [--no-clear-triggers]
  gc [--keep-good <N>] [--keep-failed <N>] [--dry-run]"
    );
}

fn parse_global_opts(raw: Vec<String>) -> Result<GlobalOpts, String> {
    let mut boot = BootStateOptions::default();
    let mut json = false;
    let mut rest = Vec::new();
    let mut i = 0usize;

    while i < raw.len() {
        let arg = &raw[i];
        match arg.as_str() {
            "--json" => {
                json = true;
                i += 1;
            }
            "--target-root" => {
                let v = raw.get(i + 1).ok_or("--target-root requires a path")?;
                boot.target_root = PathBuf::from(v);
                i += 2;
            }
            "--boot-root" => {
                let v = raw.get(i + 1).ok_or("--boot-root requires a path")?;
                boot.boot_root = PathBuf::from(v);
                i += 2;
            }
            "--esp-root" => {
                let v = raw.get(i + 1).ok_or("--esp-root requires a path")?;
                boot.esp_root = Some(PathBuf::from(v));
                i += 2;
            }
            "--bootloader" => {
                let v = raw
                    .get(i + 1)
                    .ok_or("--bootloader requires auto|grub|limine")?;
                boot.bootloader_override = match v.trim().to_ascii_lowercase().as_str() {
                    "auto" => None,
                    "grub" | "grub2" => Some(BootloaderKind::Grub),
                    "limine" | "limine_degraded" => Some(BootloaderKind::LimineDegraded),
                    "file" | "file_only" => Some(BootloaderKind::FileOnly),
                    other => {
                        return Err(format!(
                            "invalid --bootloader '{other}' (expected auto|grub|limine)"
                        ))
                    }
                };
                i += 2;
            }
            "--gen-root" => {
                let v = raw.get(i + 1).ok_or("--gen-root requires a path")?;
                boot.gen_root = Some(PathBuf::from(v));
                i += 2;
            }
            "--blaze-state-dir" => {
                let v = raw.get(i + 1).ok_or("--blaze-state-dir requires a path")?;
                boot.blaze_state_dir = Some(PathBuf::from(v));
                i += 2;
            }
            "--dracut-state-dir" => {
                let v = raw.get(i + 1).ok_or("--dracut-state-dir requires a path")?;
                boot.dracut_state_dir = PathBuf::from(v);
                i += 2;
            }
            "--grubenv" => {
                let v = raw.get(i + 1).ok_or("--grubenv requires a path")?;
                boot.grubenv_path = Some(PathBuf::from(v));
                i += 2;
            }
            "--btrfs-device" => {
                let v = raw.get(i + 1).ok_or("--btrfs-device requires a device path")?;
                boot.btrfs_device = Some(v.clone());
                i += 2;
            }
            "-h" | "--help" if rest.is_empty() => {
                print_usage();
                process::exit(EXIT_OK);
            }
            _ => {
                rest.push(arg.clone());
                i += 1;
            }
        }
    }

    Ok(GlobalOpts {
        boot,
        json,
        args: rest,
    })
}

fn require_val<'a>(tail: &'a [String], idx: usize, flag: &str) -> Result<&'a str, (i32, String)> {
    tail.get(idx)
        .map(String::as_str)
        .ok_or_else(|| (EXIT_USAGE, format!("{flag} requires a value")))
}

fn map_err(err: BootStateError) -> (i32, String) {
    let code = err.exit_code();
    (code, err.to_string())
}

fn print_output<T: Serialize>(json_mode: bool, value: &T, human: &str) {
    if json_mode {
        match serde_json::to_string_pretty(value) {
            Ok(s) => println!("{s}"),
            Err(err) => eprintln!("JSON serialization error: {err}"),
        }
    } else if !human.is_empty() {
        println!("{human}");
    }
}

fn cmdline_requests_rollback(cmdline: &str) -> bool {
    cmdline.split_whitespace().any(|tok| tok == "blaze.rollback=1")
}

fn proc_cmdline_requests_rollback() -> bool {
    std::fs::read_to_string("/proc/cmdline")
        .map(|s| cmdline_requests_rollback(&s))
        .unwrap_or(false)
}

fn notify_plymouth(msg: &str) {
    if std::path::Path::new("/usr/bin/plymouth").is_file() {
        let _ = process::Command::new("/usr/bin/plymouth")
            .args(["display-message", &format!("--text={msg}")])
            .stdin(process::Stdio::null())
            .stdout(process::Stdio::null())
            .stderr(process::Stdio::null())
            .status();
    }
}

fn trigger_clean_reboot() {
    unsafe {
        libc::sync();
    }
    // Early boot (`Before=sysinit.target`) runs before `dbus.socket`, where plain
    // `systemctl --no-block reboot` probes logind over D-Bus and prints a bus error.
    if std::path::Path::new("/run/dbus/system_bus_socket").exists() {
        let sys_ok = process::Command::new("/usr/bin/systemctl")
            .args(["--no-block", "--ignore-inhibitors", "reboot"])
            .status()
            .is_ok_and(|s| s.success());
        if sys_ok {
            return;
        }
    }
    let unit_ok = process::Command::new("/usr/bin/systemctl")
        .args([
            "--no-block",
            "start",
            "--job-mode=replace-irreversibly",
            "reboot.target",
        ])
        .status()
        .is_ok_and(|s| s.success());
    if unit_ok {
        return;
    }
    let reb_ok = process::Command::new("/usr/sbin/reboot")
        .status()
        .is_ok_and(|s| s.success());
    if !reb_ok {
        let _ = process::Command::new("/usr/bin/systemctl")
            .args(["--no-block", "--force", "reboot"])
            .status();
    }
}

fn run(raw: Vec<String>) -> Result<(), (i32, String)> {
    let opts = parse_global_opts(raw).map_err(|e| (EXIT_USAGE, e))?;
    let Some((cmd, tail)) = opts.args.split_first() else {
        print_usage();
        return Err((EXIT_USAGE, "missing command".into()));
    };
    let backend = BtrfsRootBackend;

    match cmd.as_str() {
        "status" => {
            if !tail.is_empty() {
                return Err((EXIT_USAGE, "usage: status".into()));
            }
            let rep = inspect_boot_status(&opts.boot, &backend).map_err(map_err)?;
            let human = format!(
                "adapter={:?} btrfs={} layout={} active_good={} blaze_txn={} boot_tries={} bere={}",
                rep.adapter_kind,
                rep.btrfs_supported,
                rep.layout_version,
                rep.active_good_id.as_deref().unwrap_or("none"),
                rep.adapter_state.blaze_txn.as_str(),
                rep.adapter_state.boot_tries,
                rep.adapter_state.bere_escalation,
            );
            print_output(opts.json, &rep, &human);
        }
        "txn-begin" => {
            let mut params = TxnBeginParams::default();
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--id" => {
                        params.gen_id = Some(require_val(tail, i + 1, "--id")?.to_owned());
                        i += 2;
                    }
                    "--reason" => {
                        let raw_r = require_val(tail, i + 1, "--reason")?;
                        params.reason = raw_r.parse().map_err(|e| (EXIT_USAGE, format!("{e}")))?;
                        i += 2;
                    }
                    "--tries" => {
                        params.max_boot_attempts = require_val(tail, i + 1, "--tries")?
                            .parse()
                            .map_err(|_| (EXIT_USAGE, "invalid --tries integer".into()))?;
                        i += 2;
                    }
                    "--no-auto-migrate" => {
                        params.auto_migrate_v2 = false;
                        i += 1;
                    }
                    "--strict-btrfs" => {
                        params.strict_btrfs = true;
                        i += 1;
                    }
                    "--estimated-kernel-bytes" => {
                        params.estimated_new_kernel_bytes = Some(
                            require_val(tail, i + 1, "--estimated-kernel-bytes")?
                                .parse()
                                .map_err(|_| (EXIT_USAGE, "invalid --estimated-kernel-bytes".into()))?,
                        );
                        i += 2;
                    }
                    other => return Err((EXIT_USAGE, format!("unknown argument: {other}"))),
                }
            }
            let rep = txn_begin(&opts.boot, &backend, &params).map_err(map_err)?;
            let human = format!(
                "outcome={:?} gen={} parent={} migrated_v2={}",
                rep.outcome,
                rep.generation_id.as_deref().unwrap_or("none"),
                rep.parent_good_id.as_deref().unwrap_or("none"),
                rep.layout_migrated_v2,
            );
            print_output(opts.json, &rep, &human);
        }
        "txn-commit" => {
            let mut params = TxnCommitParams::default();
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--gen" => {
                        params.gen_id = Some(require_val(tail, i + 1, "--gen")?.to_owned());
                        i += 2;
                    }
                    "--kernel" => {
                        params.kernel = Some(require_val(tail, i + 1, "--kernel")?.to_owned());
                        i += 2;
                    }
                    "--no-driver-gate" => {
                        params.run_driver_gate = false;
                        i += 1;
                    }
                    "--force-driver-gate" => {
                        params.force_driver_gate = true;
                        i += 1;
                    }
                    "--critical" => {
                        params.driver_gate_critical.push(
                            require_val(tail, i + 1, "--critical")?.to_owned(),
                        );
                        i += 2;
                    }
                    other => return Err((EXIT_USAGE, format!("unknown argument: {other}"))),
                }
            }
            let rep = txn_commit(&opts.boot, &backend, &params).map_err(map_err)?;
            let human = format!(
                "committed={} kernel={} status={} boot_tries={}",
                rep.generation_id, rep.kernel_version, rep.status, rep.adapter_state.boot_tries
            );
            print_output(opts.json, &rep, &human);
        }
        "txn-abort" => {
            let mut gen_id = None;
            let mut restore_root = false;
            let mut reason = String::from("transaction aborted");
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--gen" => {
                        gen_id = Some(require_val(tail, i + 1, "--gen")?.to_owned());
                        i += 2;
                    }
                    "--restore-root" => {
                        restore_root = true;
                        i += 1;
                    }
                    "--reason" => {
                        reason = require_val(tail, i + 1, "--reason")?.to_owned();
                        i += 2;
                    }
                    other => return Err((EXIT_USAGE, format!("unknown argument: {other}"))),
                }
            }
            let rep = txn_abort(&opts.boot, &backend, gen_id.as_deref(), restore_root, &reason)
                .map_err(map_err)?;
            let human = format!(
                "aborted={} restored_to={} kernel={}",
                rep.from_generation_id.as_deref().unwrap_or("none"),
                rep.to_generation_id,
                rep.restored_kernel.as_deref().unwrap_or("none")
            );
            print_output(opts.json, &rep, &human);
        }
        "reconcile-boot" => {
            let mut params = ReconcileParams::default();
            let mut reboot_if_snapshot = false;
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--no-consume-try" => {
                        params.consume_try = false;
                        i += 1;
                    }
                    "--no-root-swap" => {
                        params.perform_root_swap = false;
                        i += 1;
                    }
                    "--once-per-boot" => {
                        params.once_per_boot = true;
                        i += 1;
                    }
                    "--reboot-if-snapshot-boot" => {
                        reboot_if_snapshot = true;
                        i += 1;
                    }
                    "--explicit-rollback" => {
                        params.explicit_rollback_requested = true;
                        i += 1;
                    }
                    "--fail" => {
                        params.force_fail_reason =
                            Some(require_val(tail, i + 1, "--fail")?.to_owned());
                        i += 2;
                    }
                    other => return Err((EXIT_USAGE, format!("unknown argument: {other}"))),
                }
            }
            if !params.explicit_rollback_requested
                && is_live_system_root(&opts.boot.target_root)
                && proc_cmdline_requests_rollback()
            {
                params.explicit_rollback_requested = true;
            }
            let rep = reconcile_boot(&opts.boot, &backend, &params).map_err(map_err)?;
            let human = format!(
                "outcome={:?} active={} rolled_back_from={} boot_tries={} snapshot_boot={} reboot={}",
                rep.outcome,
                rep.active_generation_id.as_deref().unwrap_or("none"),
                rep.rolled_back_from.as_deref().unwrap_or("none"),
                rep.adapter_state.boot_tries,
                rep.booted_from_snapshot,
                rep.reboot_recommended,
            );
            print_output(opts.json, &rep, &human);
            let in_container = std::path::Path::new("/.dockerenv").exists()
                || std::path::Path::new("/run/.containerenv").exists();
            let in_live_iso = std::path::Path::new("/run/initramfs/live").exists()
                || std::path::Path::new("/dev/mapper/live-base").exists();
            if is_live_system_root(&opts.boot.target_root) && !in_container && !in_live_iso {
                match rep.outcome {
                    ReconcileOutcome::RolledBackPowerCut
                    | ReconcileOutcome::RolledBackTrialExhausted
                    | ReconcileOutcome::RolledBackHealthFailed
                    | ReconcileOutcome::RolledBackManualRequest => {
                        notify_plymouth(
                            "Güncelleme başarısız oldu veya iptal edildi; önceki çalışan sürüme dönülüyor…",
                        );
                    }
                    ReconcileOutcome::OfflineUpdateCancelled => {
                        notify_plymouth(
                            "Bekleyen güncelleme iptal edildi; mevcut sistem açılıyor…",
                        );
                    }
                    _ => {}
                }
                if (reboot_if_snapshot || params.explicit_rollback_requested)
                    && rep.reboot_recommended
                {
                    trigger_clean_reboot();
                }
            }
        }
        "mark-good" => {
            let mut gen_id = None;
            let mut prune_leftovers = false;
            let mut run_gc = false;
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--gen" => {
                        gen_id = Some(require_val(tail, i + 1, "--gen")?.to_owned());
                        i += 2;
                    }
                    "--prune-leftovers" => {
                        prune_leftovers = true;
                        i += 1;
                    }
                    "--gc" => {
                        run_gc = true;
                        i += 1;
                    }
                    other => return Err((EXIT_USAGE, format!("unknown argument: {other}"))),
                }
            }
            let rep = mark_good(
                &opts.boot,
                &backend,
                gen_id.as_deref(),
                prune_leftovers,
                run_gc,
            )
            .map_err(map_err)?;
            let human = format!(
                "good={} prev_status={} leftovers_removed={}",
                rep.generation_id,
                rep.previous_status,
                rep.removed_leftovers.len()
            );
            print_output(opts.json, &rep, &human);
        }
        "rollback" | "promote" => {
            let mode = if cmd == "promote" {
                SwapMode::Promote
            } else {
                SwapMode::Restore
            };
            let mut to = None;
            let mut reason = if cmd == "promote" {
                String::from("manual snapshot promote")
            } else {
                String::from("manual rollback")
            };
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--to" => {
                        to = Some(require_val(tail, i + 1, "--to")?.to_owned());
                        i += 2;
                    }
                    "--reason" => {
                        reason = require_val(tail, i + 1, "--reason")?.to_owned();
                        i += 2;
                    }
                    other => return Err((EXIT_USAGE, format!("unknown argument: {other}"))),
                }
            }
            let target = to.ok_or((EXIT_USAGE, "usage: --to <ID|SNAP>".into()))?;
            let rep = manual_rollback(&opts.boot, &backend, &target, mode, &reason).map_err(map_err)?;
            let human = format!(
                "from={} to={} leftover={} kernel={}",
                rep.from_generation_id.as_deref().unwrap_or("none"),
                rep.to_generation_id,
                rep.leftover_subvolume.as_deref().unwrap_or("none"),
                rep.restored_kernel.as_deref().unwrap_or("none")
            );
            print_output(opts.json, &rep, &human);
        }
        "snapshot-create" => {
            let mut reason = GenerationReason::Manual;
            let mut note = None;
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--reason" => {
                        reason = require_val(tail, i + 1, "--reason")?
                            .parse()
                            .map_err(|e| (EXIT_USAGE, format!("{e}")))?;
                        i += 2;
                    }
                    "--note" => {
                        note = Some(require_val(tail, i + 1, "--note")?.to_owned());
                        i += 2;
                    }
                    other => return Err((EXIT_USAGE, format!("unknown argument: {other}"))),
                }
            }
            let manifest = create_manual_generation(&opts.boot, &backend, reason, note.as_deref())
                .map_err(map_err)?;
            let human = format!("created={} snapshot={}", manifest.id, manifest.root_snapshot);
            print_output(opts.json, &manifest, &human);
        }
        "sync-boot-entries" => {
            if !tail.is_empty() {
                return Err((EXIT_USAGE, "usage: sync-boot-entries".into()));
            }
            sync_boot_entries(&opts.boot, &backend).map_err(map_err)?;
            print_output(opts.json, &serde_json::json!({"synced": true}), "synced=true");
        }
        "grub-sync" => {
            let mut force_mkconfig = false;
            let mut skip_mkconfig = false;
            for arg in tail {
                match arg.as_str() {
                    "--force-mkconfig" => force_mkconfig = true,
                    "--no-mkconfig" => skip_mkconfig = true,
                    other => return Err((EXIT_USAGE, format!("unknown argument: {other}"))),
                }
            }
            if force_mkconfig && skip_mkconfig {
                return Err((
                    EXIT_USAGE,
                    "--force-mkconfig and --no-mkconfig are mutually exclusive".into(),
                ));
            }
            let rep = sync_grub_config(&opts.boot, &backend, force_mkconfig, skip_mkconfig)
                .map_err(map_err)?;
            let human = format!(
                "boot_fs={} save_env={} mkconfig={} sha256={}",
                rep.support.boot_fstype,
                rep.support.grub_save_env_supported,
                rep.mkconfig_regenerated,
                &rep.grub_scripts_sha256[..12.min(rep.grub_scripts_sha256.len())],
            );
            print_output(opts.json, &rep, &human);
        }
        "limine-sync" => {
            if !tail.is_empty() {
                return Err((EXIT_USAGE, "usage: limine-sync".into()));
            }
            let rep = sync_limine_config(&opts.boot, &backend).map_err(map_err)?;
            let human = format!(
                "esp_fs={} degraded={} default_entry={} reason={} slots={} snapshots={} bere_entry={}",
                rep.support.esp_fstype,
                rep.support.degraded_mode,
                rep.default_entry,
                rep.default_reason,
                rep.synced_slots.len(),
                rep.snapshot_entries_count,
                rep.bere_entry_index,
            );
            print_output(opts.json, &rep, &human);
        }
        "health-check" => {
            let mut run_opts = HealthRunOptions::default();
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--health-dir" => {
                        run_opts.usr_health_dir =
                            Some(PathBuf::from(require_val(tail, i + 1, "--health-dir")?));
                        i += 2;
                    }
                    "--etc-health-dir" => {
                        run_opts.etc_health_dir =
                            Some(PathBuf::from(require_val(tail, i + 1, "--etc-health-dir")?));
                        i += 2;
                    }
                    "--timeout-secs" => {
                        let secs = require_val(tail, i + 1, "--timeout-secs")?
                            .parse::<u64>()
                            .ok()
                            .filter(|&v| v > 0)
                            .ok_or_else(|| (EXIT_USAGE, "invalid --timeout-secs integer".into()))?;
                        run_opts.required_timeout_secs = secs;
                        run_opts.wanted_timeout_secs = secs;
                        i += 2;
                    }
                    "--required-only" => {
                        run_opts.run_wanted = false;
                        i += 1;
                    }
                    "--no-save" => {
                        run_opts.persist_report = false;
                        i += 1;
                    }
                    other => return Err((EXIT_USAGE, format!("unknown argument: {other}"))),
                }
            }
            let rep = run_system_health(&opts.boot, &run_opts).map_err(map_err)?;
            let human = format!(
                "required_passed={} checks={} failed_required={} wanted_warnings={}",
                rep.required_passed,
                rep.checks.len(),
                if rep.failed_required.is_empty() {
                    "none".to_owned()
                } else {
                    rep.failed_required.join(",")
                },
                rep.wanted_warnings,
            );
            print_output(opts.json, &rep, &human);
            if !rep.required_passed {
                return Err((
                    EXIT_HEALTH_CHECK_FAILED,
                    format!(
                        "required health checks failed: {}",
                        rep.failed_required.join(", ")
                    ),
                ));
            }
        }
        "bless-boot" => {
            let mut params = BlessBootParams {
                health: HealthRunOptions::default(),
                prune_leftovers: false,
                run_gc: false,
                auto_reboot_on_trial_failure: false,
                clear_legacy_triggers: true,
            };
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--health-dir" => {
                        params.health.usr_health_dir =
                            Some(PathBuf::from(require_val(tail, i + 1, "--health-dir")?));
                        i += 2;
                    }
                    "--etc-health-dir" => {
                        params.health.etc_health_dir =
                            Some(PathBuf::from(require_val(tail, i + 1, "--etc-health-dir")?));
                        i += 2;
                    }
                    "--timeout-secs" => {
                        let secs = require_val(tail, i + 1, "--timeout-secs")?
                            .parse::<u64>()
                            .ok()
                            .filter(|&v| v > 0)
                            .ok_or_else(|| (EXIT_USAGE, "invalid --timeout-secs integer".into()))?;
                        params.health.required_timeout_secs = secs;
                        params.health.wanted_timeout_secs = secs;
                        i += 2;
                    }
                    "--prune-leftovers" => {
                        params.prune_leftovers = true;
                        i += 1;
                    }
                    "--gc" => {
                        params.run_gc = true;
                        i += 1;
                    }
                    "--auto-reboot" => {
                        params.auto_reboot_on_trial_failure = true;
                        i += 1;
                    }
                    "--no-clear-triggers" => {
                        params.clear_legacy_triggers = false;
                        i += 1;
                    }
                    other => return Err((EXIT_USAGE, format!("unknown argument: {other}"))),
                }
            }
            let rep = bless_boot(&opts.boot, &backend, &params).map_err(map_err)?;
            let human = format!(
                "outcome={:?} required_passed={} gen={} reboot_scheduled={} wanted_warnings={}",
                rep.outcome,
                rep.health.required_passed,
                rep.health.generation_id.as_deref().unwrap_or("none"),
                rep.reboot_scheduled,
                rep.health.wanted_warnings,
            );
            print_output(opts.json, &rep, &human);
            if rep.outcome == BlessOutcome::FailedRequiredChecks {
                let in_container = std::path::Path::new("/.dockerenv").exists()
                    || std::path::Path::new("/run/.containerenv").exists();
                let in_live_iso = std::path::Path::new("/run/initramfs/live").exists()
                    || std::path::Path::new("/dev/mapper/live-base").exists();
                if rep.reboot_scheduled
                    && is_live_system_root(&opts.boot.target_root)
                    && !in_container
                    && !in_live_iso
                {
                    trigger_clean_reboot();
                }
                return Err((
                    EXIT_HEALTH_CHECK_FAILED,
                    format!(
                        "system health gate blocked mark-good: {}",
                        rep.health.failed_required.join(", ")
                    ),
                ));
            }
        }
        "gc" => {
            let mut policy = GcPolicy::default();
            let mut dry_run = false;
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--keep-good" => {
                        policy.keep_good = require_val(tail, i + 1, "--keep-good")?
                            .parse()
                            .map_err(|_| (EXIT_USAGE, "invalid --keep-good".into()))?;
                        i += 2;
                    }
                    "--keep-failed" => {
                        policy.keep_failed = require_val(tail, i + 1, "--keep-failed")?
                            .parse()
                            .map_err(|_| (EXIT_USAGE, "invalid --keep-failed".into()))?;
                        i += 2;
                    }
                    "--dry-run" => {
                        dry_run = true;
                        i += 1;
                    }
                    other => return Err((EXIT_USAGE, format!("unknown argument: {other}"))),
                }
            }
            let rep = gc_all(&opts.boot, &backend, policy, dry_run).map_err(map_err)?;
            let human = format!(
                "deleted={} kept={} estimated_reclaim_bytes={}",
                rep.deleted_generations.len(),
                rep.kept_generations.len(),
                rep.estimated_reclaim_bytes
            );
            print_output(opts.json, &rep, &human);
        }
        other => return Err((EXIT_USAGE, format!("unknown command: {other}"))),
    }

    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if let Err((code, msg)) = run(args) {
        eprintln!("blaze-bootctl error: {msg}");
        process::exit(code);
    }
}

#[cfg(test)]
mod tests {
    use super::cmdline_requests_rollback;

    #[test]
    fn cmdline_rollback_token_parsing_is_exact() {
        assert!(cmdline_requests_rollback(
            "BOOT_IMAGE=/vmlinuz root=UUID=123 ro quiet blaze.rollback=1 systemd.unit=multi-user.target"
        ));
        assert!(cmdline_requests_rollback("blaze.rollback=1"));
        assert!(!cmdline_requests_rollback("blaze.rollback=0"));
        assert!(!cmdline_requests_rollback("foo=blaze.rollback=1"));
        assert!(!cmdline_requests_rollback("blaze.rollback=10"));
        assert!(!cmdline_requests_rollback("ro quiet rhgb"));
    }
}
