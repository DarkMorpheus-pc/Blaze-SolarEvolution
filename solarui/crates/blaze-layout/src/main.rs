//! `blaze-layout` CLI binary for persistent Btrfs state layout inspection, migration, and revert.

use std::env;
use std::path::PathBuf;
use std::process;

use serde::Serialize;

use blaze_layout::compat::check_persistent_compat;
use blaze_layout::engine::{
    inspect_status, migrate_to_v2, revert_to_v1, run_preflight, LayoutOptions, MigrationContext,
};
use blaze_layout::error::{
    LayoutError, EXIT_COMPAT_DRIFT, EXIT_DOMAIN_ERR, EXIT_OK, EXIT_PERMISSION_DENIED,
    EXIT_UNSUPPORTED_FS, EXIT_USAGE,
};
use blaze_layout::targets::rollback_boundary_report;

struct GlobalOpts {
    base: LayoutOptions,
    json: bool,
    args: Vec<String>,
}

fn print_usage() {
    eprintln!(
        "Usage: blaze-layout [--target-root <PATH>] [--gen-root <PATH>] [--json] <COMMAND> [ARGS]

Commands:
  status
  preflight [--strict-fs] [--allow-unsupported-fs] [--min-free-bytes <N>] [--min-meta-bytes <N>]
  migrate [--context <offline-update|postinstall|manual>] [--strict-fs] [--allow-unsupported-fs] [--min-free-bytes <N>] [--min-meta-bytes <N>]
  revert [--keep-subvolumes]
  check-compat
  boundary"
    );
}

fn parse_global_opts(raw: Vec<String>) -> Result<GlobalOpts, String> {
    let mut base = LayoutOptions::default();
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
                base.target_root = PathBuf::from(val);
                i += 2;
            }
            "--gen-root" => {
                let val = raw.get(i + 1).ok_or("--gen-root requires a path")?;
                base.gen_root = Some(PathBuf::from(val));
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

    Ok(GlobalOpts { base, json, args: rest })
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

fn parse_preflight_or_migrate_flags(
    opts: &mut LayoutOptions,
    tail: &[String],
    allow_context: bool,
) -> Result<(), (i32, String)> {
    let mut i = 0usize;
    while i < tail.len() {
        match tail[i].as_str() {
            "--allow-unsupported-fs" => {
                opts.allow_unsupported_fs = true;
                i += 1;
            }
            "--strict-fs" => {
                opts.allow_unsupported_fs = false;
                i += 1;
            }
            "--min-free-bytes" => {
                let val = tail
                    .get(i + 1)
                    .ok_or((EXIT_USAGE, "--min-free-bytes requires N".into()))?;
                opts.min_data_headroom_bytes = val
                    .parse()
                    .map_err(|_| (EXIT_USAGE, "invalid --min-free-bytes".into()))?;
                i += 2;
            }
            "--min-meta-bytes" => {
                let val = tail
                    .get(i + 1)
                    .ok_or((EXIT_USAGE, "--min-meta-bytes requires N".into()))?;
                opts.min_metadata_free_bytes = val
                    .parse()
                    .map_err(|_| (EXIT_USAGE, "invalid --min-meta-bytes".into()))?;
                i += 2;
            }
            "--context" if allow_context => {
                let val = tail
                    .get(i + 1)
                    .ok_or((EXIT_USAGE, "--context requires a value".into()))?;
                opts.context = val
                    .parse::<MigrationContext>()
                    .map_err(|e| (EXIT_USAGE, e.to_string()))?;
                i += 2;
            }
            other => {
                return Err((EXIT_USAGE, format!("unknown argument: {other}")));
            }
        }
    }
    Ok(())
}

fn map_layout_err(err: LayoutError) -> (i32, String) {
    let code = match err {
        LayoutError::PermissionDenied(_) => EXIT_PERMISSION_DENIED,
        LayoutError::UnsupportedFilesystem(_) => EXIT_UNSUPPORTED_FS,
        LayoutError::CompatibilityDrift(_) => EXIT_COMPAT_DRIFT,
        _ => EXIT_DOMAIN_ERR,
    };
    (code, err.to_string())
}

fn run_cli() -> Result<(), (i32, String)> {
    let raw: Vec<String> = env::args().skip(1).collect();
    let mut global = parse_global_opts(raw).map_err(|msg| (EXIT_USAGE, msg))?;
    if global.args.is_empty() {
        print_usage();
        return Err((EXIT_USAGE, "missing subcommand".into()));
    }

    let sub = global.args[0].as_str();
    let tail = &global.args[1..];

    match sub {
        "status" => {
            if !tail.is_empty() {
                return Err((EXIT_USAGE, "usage: status".into()));
            }
            let report = inspect_status(&global.base).map_err(map_layout_err)?;
            let human = format!(
                "root={} fstype={} layout_version={:?} auto_rollback_supported={} all_v2_mounted={} fstab_v2_valid={}",
                report.target_root,
                report.root_fstype,
                report.layout_version,
                report.auto_rollback_supported,
                report.all_v2_mounted,
                report.fstab_v2_valid
            );
            print_output(global.json, &report, &human);
        }
        "preflight" => {
            parse_preflight_or_migrate_flags(&mut global.base, tail, false)?;
            let report = run_preflight(&global.base).map_err(map_layout_err)?;
            let human = format!(
                "supported={} already_v2={} fstype={} issues={}",
                report.supported,
                report.already_v2,
                report.root_fstype,
                report.issues.len()
            );
            print_output(global.json, &report, &human);
        }
        "migrate" => {
            parse_preflight_or_migrate_flags(&mut global.base, tail, true)?;
            let report = migrate_to_v2(&global.base).map_err(map_layout_err)?;
            let human = format!(
                "outcome={:?} layout_version={:?} auto_rollback_supported={} migrated={} skipped={}",
                report.outcome,
                report.layout_version,
                report.auto_rollback_supported,
                report.migrated_subvolumes.join(","),
                report.skipped_subvolumes.join(",")
            );
            print_output(global.json, &report, &human);
        }
        "revert" => {
            let mut keep_subvolumes = false;
            for arg in tail {
                if arg == "--keep-subvolumes" {
                    keep_subvolumes = true;
                } else {
                    return Err((EXIT_USAGE, format!("unknown argument for revert: {arg}")));
                }
            }
            let report = revert_to_v1(&global.base, keep_subvolumes).map_err(map_layout_err)?;
            let human = format!(
                "reverted={} deleted={} layout_version={:?}",
                report.reverted_subvolumes.join(","),
                report.deleted_subvolumes.join(","),
                report.layout_version
            );
            print_output(global.json, &report, &human);
        }
        "check-compat" => {
            if !tail.is_empty() {
                return Err((EXIT_USAGE, "usage: check-compat".into()));
            }
            let report = check_persistent_compat(&global.base.target_root).map_err(map_layout_err)?;
            let lines: Vec<String> = report
                .findings
                .iter()
                .map(|f| format!("{}: {:?} - {}", f.component, f.severity, f.summary))
                .collect();
            print_output(global.json, &report, &lines.join("\n"));
            if report.blocking_drift_detected {
                return Err((
                    EXIT_COMPAT_DRIFT,
                    "blocking persistent-data compatibility drift detected".into(),
                ));
            }
        }
        "boundary" => {
            if !tail.is_empty() {
                return Err((EXIT_USAGE, "usage: boundary".into()));
            }
            let report = rollback_boundary_report();
            let human = format!(
                "included=[{}] excluded=[{}]",
                report.included_in_root_rollback.join(", "),
                report.excluded_persistent_paths.join(", ")
            );
            print_output(global.json, &report, &human);
        }
        other => {
            return Err((EXIT_USAGE, format!("unknown subcommand: {other}")));
        }
    }

    Ok(())
}

fn main() {
    if let Err((code, msg)) = run_cli() {
        eprintln!("blaze-layout error: {msg}");
        process::exit(code);
    }
}
