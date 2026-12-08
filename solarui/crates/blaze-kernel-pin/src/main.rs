//! `blaze-kernel-pin` CLI entrypoint for `/boot` pinning, driver gate, dracut sync, and GC.

use std::env;
use std::path::PathBuf;
use std::process;

use serde::Serialize;

use blaze_generations::gc::GcPolicy;
use blaze_kernel_pin::archive::{
    gc_prune, pin_generation, pin_retained_pre_transaction, verify_or_repair_pinned, PinOptions,
};
use blaze_kernel_pin::budget::check_boot_budget;
use blaze_kernel_pin::dracut::dracut_sync;
use blaze_kernel_pin::driver_gate::{run_driver_gate, DriverGateConfig};
use blaze_kernel_pin::error::{
    PinError, EXIT_BOOT_SPACE_LOW, EXIT_DOMAIN_ERR, EXIT_DRIVER_GATE_BLOCKED,
    EXIT_INTEGRITY_MISMATCH, EXIT_OK, EXIT_PERMISSION_DENIED, EXIT_USAGE,
};

struct GlobalOpts {
    pin: PinOptions,
    json: bool,
    args: Vec<String>,
}

fn print_usage() {
    eprintln!(
        "Usage: blaze-kernel-pin [--target-root <PATH>] [--boot-root <PATH>] [--gen-root <PATH>] [--state-dir <PATH>] [--json] <COMMAND> [ARGS]

Commands:
  preflight [--floor-bytes <N>] [--estimated-new-bytes <N>]
  pre-transaction [--running-kernel <VER>]
  post-transaction --gen <ID> --kernel <VER> [--copy]
  pin --gen <ID> --kernel <VER> [--copy]
  verify --gen <ID>
  driver-gate --new-kernel <VER> [--prev-kernel <VER>] [--gen <ID>] [--critical <KMOD>]
  dracut-sync [--force] [--extra-arg <ARG>]
  gc [--keep-good <N>] [--keep-failed <N>] [--dry-run]"
    );
}

fn parse_global_opts(raw: Vec<String>) -> Result<GlobalOpts, String> {
    let mut pin = PinOptions::default();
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
                let val = raw.get(i + 1).ok_or("--target-root requires a path")?;
                pin.target_root = PathBuf::from(val);
                i += 2;
            }
            "--boot-root" => {
                let val = raw.get(i + 1).ok_or("--boot-root requires a path")?;
                pin.boot_root = PathBuf::from(val);
                i += 2;
            }
            "--gen-root" => {
                let val = raw.get(i + 1).ok_or("--gen-root requires a path")?;
                pin.gen_root = Some(PathBuf::from(val));
                i += 2;
            }
            "--state-dir" => {
                let val = raw.get(i + 1).ok_or("--state-dir requires a path")?;
                pin.state_dir = PathBuf::from(val);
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
        pin,
        json,
        args: rest,
    })
}

fn map_pin_err(err: PinError) -> (i32, String) {
    let code = match err {
        PinError::PermissionDenied(_) => EXIT_PERMISSION_DENIED,
        PinError::InsufficientBootSpace { .. } => EXIT_BOOT_SPACE_LOW,
        PinError::IntegrityMismatch { .. } => EXIT_INTEGRITY_MISMATCH,
        PinError::DriverGateBlocked { .. } => EXIT_DRIVER_GATE_BLOCKED,
        _ => EXIT_DOMAIN_ERR,
    };
    (code, err.to_string())
}

fn print_output<T: Serialize>(json_mode: bool, value: &T, human: &str) {
    if json_mode {
        match serde_json::to_string_pretty(value) {
            Ok(s) => println!("{s}"),
            Err(err) => eprintln!("JSON serialization error: {err}"),
        }
    } else {
        println!("{human}");
    }
}

fn require_val<'a>(tail: &'a [String], idx: usize, flag: &str) -> Result<&'a str, (i32, String)> {
    tail.get(idx)
        .map(String::as_str)
        .ok_or_else(|| (EXIT_USAGE, format!("{flag} requires a value")))
}

fn run_cli() -> Result<(), (i32, String)> {
    let raw: Vec<String> = env::args().skip(1).collect();
    let opts = parse_global_opts(raw).map_err(|m| (EXIT_USAGE, m))?;
    if opts.args.is_empty() {
        print_usage();
        return Err((EXIT_USAGE, "missing subcommand".into()));
    }

    let sub = opts.args[0].as_str();
    let tail = &opts.args[1..];

    match sub {
        "preflight" => {
            let mut floor_bytes: Option<u64> = None;
            let mut est_bytes: Option<u64> = None;
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--floor-bytes" => {
                        let v = require_val(tail, i + 1, "--floor-bytes")?;
                        floor_bytes = Some(
                            v.parse()
                                .map_err(|_| (EXIT_USAGE, "invalid --floor-bytes".into()))?,
                        );
                        i += 2;
                    }
                    "--estimated-new-bytes" => {
                        let v = require_val(tail, i + 1, "--estimated-new-bytes")?;
                        est_bytes = Some(
                            v.parse()
                                .map_err(|_| (EXIT_USAGE, "invalid --estimated-new-bytes".into()))?,
                        );
                        i += 2;
                    }
                    other => return Err((EXIT_USAGE, format!("unknown argument: {other}"))),
                }
            }
            let report =
                check_boot_budget(&opts.pin.boot_root, floor_bytes, est_bytes).map_err(map_pin_err)?;
            let human = format!(
                "/boot budget OK (required={} MiB, available={} MiB)",
                report.required_mib, report.available_mib
            );
            print_output(opts.json, &report, &human);
        }
        "pre-transaction" => {
            let mut running_kernel: Option<String> = None;
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--running-kernel" => {
                        running_kernel = Some(require_val(tail, i + 1, "--running-kernel")?.to_owned());
                        i += 2;
                    }
                    other => return Err((EXIT_USAGE, format!("unknown argument: {other}"))),
                }
            }
            let report =
                pin_retained_pre_transaction(&opts.pin, running_kernel.as_deref())
                    .map_err(map_pin_err)?;
            let human = format!(
                "pinned={} verified={} repaired={} skipped={}",
                report.pinned_generations.len(),
                report.verified_generations.len(),
                report.repaired_generations.len(),
                report.skipped_generations.len()
            );
            print_output(opts.json, &report, &human);
        }
        "pin" | "post-transaction" => {
            let mut gen_id: Option<String> = None;
            let mut kver: Option<String> = None;
            let mut force_copy = false;
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--gen" => {
                        gen_id = Some(require_val(tail, i + 1, "--gen")?.to_owned());
                        i += 2;
                    }
                    "--kernel" => {
                        kver = Some(require_val(tail, i + 1, "--kernel")?.to_owned());
                        i += 2;
                    }
                    "--copy" => {
                        force_copy = true;
                        i += 1;
                    }
                    other => return Err((EXIT_USAGE, format!("unknown argument: {other}"))),
                }
            }
            let gen_id = gen_id.ok_or((EXIT_USAGE, "requires --gen <ID>".into()))?;
            let kver = kver.ok_or((EXIT_USAGE, "requires --kernel <VER>".into()))?;
            let rec = pin_generation(&opts.pin, &gen_id, &kver, force_copy).map_err(map_pin_err)?;
            let human = format!(
                "Pinned {} ({}) via {:?}/{:?}",
                rec.generation_id, rec.kernel_version, rec.vmlinuz.mode, rec.initramfs.mode
            );
            print_output(opts.json, &rec, &human);
        }
        "verify" => {
            let mut gen_id: Option<String> = None;
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--gen" => {
                        gen_id = Some(require_val(tail, i + 1, "--gen")?.to_owned());
                        i += 2;
                    }
                    other if !other.starts_with('-') && gen_id.is_none() => {
                        gen_id = Some(other.to_owned());
                        i += 1;
                    }
                    other => return Err((EXIT_USAGE, format!("unknown argument: {other}"))),
                }
            }
            let gen_id = gen_id.ok_or((EXIT_USAGE, "usage: verify --gen <ID>".into()))?;
            let report = verify_or_repair_pinned(&opts.pin, &gen_id).map_err(map_pin_err)?;
            let human = format!(
                "{} ({}): {:?}",
                report.generation_id, report.kernel_version, report.outcome
            );
            print_output(opts.json, &report, &human);
        }
        "driver-gate" => {
            let mut new_kver: Option<String> = None;
            let mut prev_kver: Option<String> = None;
            let mut gen_id: Option<String> = None;
            let mut critical_overrides = Vec::new();
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--new-kernel" => {
                        new_kver = Some(require_val(tail, i + 1, "--new-kernel")?.to_owned());
                        i += 2;
                    }
                    "--prev-kernel" => {
                        prev_kver = Some(require_val(tail, i + 1, "--prev-kernel")?.to_owned());
                        i += 2;
                    }
                    "--gen" => {
                        gen_id = Some(require_val(tail, i + 1, "--gen")?.to_owned());
                        i += 2;
                    }
                    "--critical" => {
                        critical_overrides
                            .push(require_val(tail, i + 1, "--critical")?.to_owned());
                        i += 2;
                    }
                    other => return Err((EXIT_USAGE, format!("unknown argument: {other}"))),
                }
            }
            let new_kver = new_kver.ok_or((EXIT_USAGE, "driver-gate requires --new-kernel".into()))?;
            let mut cfg = DriverGateConfig::from_env(new_kver, prev_kver, gen_id);
            cfg.critical_overrides = critical_overrides;
            let report = run_driver_gate(&opts.pin, &cfg).map_err(map_pin_err)?;
            let human = format!(
                "driver-gate ok kernel={} optional_failures={}",
                report.new_kernel,
                report.optional_failures.len()
            );
            print_output(opts.json, &report, &human);
        }
        "dracut-sync" => {
            let mut force = false;
            let mut extra_args = Vec::new();
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--force" => {
                        force = true;
                        i += 1;
                    }
                    "--extra-arg" => {
                        extra_args.push(require_val(tail, i + 1, "--extra-arg")?.to_owned());
                        i += 2;
                    }
                    other => return Err((EXIT_USAGE, format!("unknown argument: {other}"))),
                }
            }
            let report = dracut_sync(&opts.pin, force, None, &extra_args).map_err(map_pin_err)?;
            let human = format!(
                "rebuilt={} skipped={} input_sha256={}",
                report.rebuilt_kernels.len(),
                report.skipped_kernels.len(),
                report.input_sha256
            );
            print_output(opts.json, &report, &human);
        }
        "gc" => {
            let mut policy = GcPolicy::default();
            let mut dry_run = false;
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--keep-good" => {
                        let v = require_val(tail, i + 1, "--keep-good")?;
                        policy.keep_good = v
                            .parse()
                            .map_err(|_| (EXIT_USAGE, "invalid --keep-good".into()))?;
                        i += 2;
                    }
                    "--keep-failed" => {
                        let v = require_val(tail, i + 1, "--keep-failed")?;
                        policy.keep_failed = v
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
            let report = gc_prune(&opts.pin, policy, dry_run).map_err(map_pin_err)?;
            let human = format!(
                "deleted={} orphans={} kept={} reclaimed_est={} B",
                report.deleted_generations.len(),
                report.orphan_archives_deleted.len(),
                report.kept_generations.len(),
                report.estimated_reclaim_bytes
            );
            print_output(opts.json, &report, &human);
        }
        other => return Err((EXIT_USAGE, format!("unknown subcommand: {other}"))),
    }

    Ok(())
}

fn main() {
    if let Err((code, msg)) = run_cli() {
        eprintln!("blaze-kernel-pin error: {msg}");
        process::exit(code);
    }
}
