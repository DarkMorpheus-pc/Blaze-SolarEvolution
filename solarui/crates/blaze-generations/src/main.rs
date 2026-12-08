//! `blaze-gen` CLI entrypoint for inspecting and mutating the BlazeOS generation registry.

use std::collections::BTreeMap;
use std::env;
use std::path::PathBuf;
use std::process;

use serde::Serialize;

use blaze_generations::error::{RegistryError, EXIT_PERMISSION_DENIED};
use blaze_generations::gc::GcPolicy;
use blaze_generations::manifest::{GenerationReason, GenerationStatus};
use blaze_generations::registry::{resolve_root, CreateGenerationParams, GenerationStore};

const EXIT_OK: i32 = 0;
const EXIT_DOMAIN_ERR: i32 = 1;
const EXIT_USAGE: i32 = 2;

struct GlobalOpts {
    root: PathBuf,
    json: bool,
    args: Vec<String>,
}

fn print_usage() {
    eprintln!(
        "Usage: blaze-gen [--root <PATH>] [--json] <COMMAND> [ARGS]

Commands:
  init [--layout-version <N>]
  list
  show <id>
  create --id <id> --reason <reason> --snapshot <path> [--parent <id>] [--layout-version <N>] [--max-attempts <N>] [--kernel <ver>]
  transition <id> <status> [--detail <text>]
  rollback --from <id> --to <id> [--reason <text>]
  pin <id>
  unpin <id>
  gc-plan [--keep-good <N>] [--keep-failed <N>]
  set-layout-version <N>
  verify-events
  eligible-rollback"
    );
}

fn parse_global_opts(raw: Vec<String>) -> Result<GlobalOpts, String> {
    let mut cli_root: Option<PathBuf> = None;
    let mut json = false;
    let mut rest = Vec::new();

    let mut i = 0;
    while i < raw.len() {
        let arg = &raw[i];
        if rest.is_empty() {
            match arg.as_str() {
                "--json" => {
                    json = true;
                    i += 1;
                    continue;
                }
                "--root" => {
                    let val = raw.get(i + 1).ok_or("--root requires a path argument")?;
                    cli_root = Some(PathBuf::from(val));
                    i += 2;
                    continue;
                }
                "-h" | "--help" => {
                    print_usage();
                    process::exit(EXIT_OK);
                }
                _ => {}
            }
        }
        rest.push(arg.clone());
        i += 1;
    }

    Ok(GlobalOpts {
        root: resolve_root(cli_root.as_deref()),
        json,
        args: rest,
    })
}

fn print_output<T: Serialize>(json_mode: bool, value: &T, human: &str) {
    if json_mode {
        match serde_json::to_string_pretty(value) {
            Ok(s) => println!("{s}"),
            Err(err) => eprintln!("JSON output error: {err}"),
        }
    } else {
        println!("{human}");
    }
}

fn run_cli() -> Result<(), (i32, String)> {
    let raw: Vec<String> = env::args().skip(1).collect();
    let opts = parse_global_opts(raw).map_err(|msg| (EXIT_USAGE, msg))?;
    if opts.args.is_empty() {
        print_usage();
        return Err((EXIT_USAGE, "missing subcommand".into()));
    }

    let store = GenerationStore::new(opts.root);
    let sub = opts.args[0].as_str();
    let tail = &opts.args[1..];

    let map_err = |err: RegistryError| -> (i32, String) {
        let code = match err {
            RegistryError::PermissionDenied(_) => EXIT_PERMISSION_DENIED,
            _ => EXIT_DOMAIN_ERR,
        };
        (code, err.to_string())
    };

    match sub {
        "init" => {
            let mut layout_version = 2u32;
            let mut i = 0;
            while i < tail.len() {
                if tail[i] == "--layout-version" {
                    let v = tail.get(i + 1).ok_or((EXIT_USAGE, "--layout-version requires N".into()))?;
                    layout_version = v.parse().map_err(|_| (EXIT_USAGE, "invalid layout-version".into()))?;
                    i += 2;
                } else {
                    return Err((EXIT_USAGE, format!("unexpected arg for init: {}", tail[i])));
                }
            }
            let idx = store.init(layout_version).map_err(map_err)?;
            print_output(
                opts.json,
                &idx,
                &format!("Initialized registry (layout_version={})", idx.layout_version),
            );
        }
        "list" => {
            if !tail.is_empty() {
                return Err((EXIT_USAGE, "usage: list".into()));
            }
            let idx = store.load_index().map_err(map_err)?;
            let mut lines = vec![format!(
                "layout_version={} active_good={} total={}",
                idx.layout_version,
                idx.active_good_id.as_deref().unwrap_or("none"),
                idx.generations.len()
            )];
            for g in &idx.generations {
                lines.push(format!(
                    "{}\t{}\tlayout={}\tpinned={}\tcreated={}",
                    g.id, g.status, g.layout_version, g.pinned, g.created_at
                ));
            }
            print_output(opts.json, &idx, &lines.join("\n"));
        }
        "show" => {
            if tail.len() != 1 {
                return Err((EXIT_USAGE, "usage: show <id>".into()));
            }
            let m = store.load_manifest(&tail[0]).map_err(map_err)?;
            let human = serde_json::to_string_pretty(&m).unwrap_or_default();
            print_output(opts.json, &m, &human);
        }
        "create" => {
            let mut id: Option<String> = None;
            let mut parent_id: Option<String> = None;
            let mut layout_version: Option<u32> = None;
            let mut reason: Option<GenerationReason> = None;
            let mut snapshot: Option<String> = None;
            let mut max_attempts: u32 = 2;
            let mut active_kernel: Option<String> = None;

            let mut i = 0;
            while i < tail.len() {
                let flag = tail[i].as_str();
                let val = tail
                    .get(i + 1)
                    .ok_or_else(|| (EXIT_USAGE, format!("{flag} requires a value")))?;
                match flag {
                    "--id" => id = Some(val.clone()),
                    "--parent" => parent_id = Some(val.clone()),
                    "--layout-version" => {
                        layout_version = Some(
                            val.parse()
                                .map_err(|_| (EXIT_USAGE, "invalid --layout-version".into()))?,
                        )
                    }
                    "--reason" => {
                        reason = Some(val.parse().map_err(|e: RegistryError| (EXIT_USAGE, e.to_string()))?);
                    }
                    "--snapshot" => snapshot = Some(val.clone()),
                    "--max-attempts" => {
                        max_attempts = val
                            .parse()
                            .map_err(|_| (EXIT_USAGE, "invalid --max-attempts".into()))?;
                    }
                    "--kernel" => active_kernel = Some(val.clone()),
                    _ => return Err((EXIT_USAGE, format!("unknown flag: {flag}"))),
                }
                i += 2;
            }

            let params = CreateGenerationParams {
                id: id.ok_or((EXIT_USAGE, "create requires --id".into()))?,
                parent_id,
                layout_version,
                reason: reason.ok_or((EXIT_USAGE, "create requires --reason".into()))?,
                max_boot_attempts: max_attempts,
                root_snapshot: snapshot.ok_or((EXIT_USAGE, "create requires --snapshot".into()))?,
                excluded_subvolumes: vec![
                    "/home".into(),
                    "/var/log".into(),
                    "/var/lib/blaze".into(),
                    "/var/lib/flatpak".into(),
                    "/var/lib/containers".into(),
                    "/var/lib/libvirt".into(),
                ],
                artifacts: Vec::new(),
                active_kernel,
                package_set_sha256: None,
                blaze_packages: BTreeMap::new(),
                ai_transaction_id: None,
                notes: None,
            };
            let m = store.create_generation(params).map_err(map_err)?;
            print_output(opts.json, &m, &format!("Created generation {} ({})", m.id, m.status));
        }
        "transition" => {
            if tail.len() < 2 {
                return Err((EXIT_USAGE, "usage: transition <id> <status> [--detail <text>]".into()));
            }
            let id = &tail[0];
            let target: GenerationStatus = tail[1]
                .parse()
                .map_err(|e: RegistryError| (EXIT_USAGE, e.to_string()))?;
            let mut detail: Option<&str> = None;
            if tail.len() == 4 && tail[2] == "--detail" {
                detail = Some(tail[3].as_str());
            } else if tail.len() != 2 {
                return Err((EXIT_USAGE, "unexpected arguments to transition".into()));
            }
            let m = store.transition(id, target, detail).map_err(map_err)?;
            print_output(opts.json, &m, &format!("{} -> {}", m.id, m.status));
        }
        "rollback" => {
            let mut from_id: Option<String> = None;
            let mut to_id: Option<String> = None;
            let mut reason: Option<String> = None;
            let mut i = 0;
            while i < tail.len() {
                let flag = tail[i].as_str();
                let val = tail
                    .get(i + 1)
                    .ok_or_else(|| (EXIT_USAGE, format!("{flag} requires a value")))?;
                match flag {
                    "--from" => from_id = Some(val.clone()),
                    "--to" => to_id = Some(val.clone()),
                    "--reason" => reason = Some(val.clone()),
                    _ => return Err((EXIT_USAGE, format!("unknown flag: {flag}"))),
                }
                i += 2;
            }
            let from_id = from_id.ok_or((EXIT_USAGE, "rollback requires --from".into()))?;
            let to_id = to_id.ok_or((EXIT_USAGE, "rollback requires --to".into()))?;
            let (from_m, to_m) = store
                .record_rollback(&from_id, &to_id, reason.as_deref())
                .map_err(map_err)?;
            #[derive(Serialize)]
            struct RollbackOut<'a> {
                from: &'a blaze_generations::manifest::Manifest,
                to: &'a blaze_generations::manifest::Manifest,
            }
            print_output(
                opts.json,
                &RollbackOut {
                    from: &from_m,
                    to: &to_m,
                },
                &format!("Rolled back {} ({}) -> {} ({})", from_m.id, from_m.status, to_m.id, to_m.status),
            );
        }
        "pin" => {
            if tail.len() != 1 {
                return Err((EXIT_USAGE, "usage: pin <id>".into()));
            }
            let m = store.set_pinned(&tail[0], true).map_err(map_err)?;
            print_output(opts.json, &m, &format!("Pinned {}", m.id));
        }
        "unpin" => {
            if tail.len() != 1 {
                return Err((EXIT_USAGE, "usage: unpin <id>".into()));
            }
            let m = store.set_pinned(&tail[0], false).map_err(map_err)?;
            print_output(opts.json, &m, &format!("Unpinned {}", m.id));
        }
        "gc-plan" => {
            let mut policy = GcPolicy::default();
            let mut i = 0;
            while i < tail.len() {
                let flag = tail[i].as_str();
                let val = tail
                    .get(i + 1)
                    .ok_or_else(|| (EXIT_USAGE, format!("{flag} requires N")))?;
                match flag {
                    "--keep-good" => {
                        policy.keep_good = val
                            .parse()
                            .map_err(|_| (EXIT_USAGE, "invalid --keep-good".into()))?
                    }
                    "--keep-failed" => {
                        policy.keep_failed = val
                            .parse()
                            .map_err(|_| (EXIT_USAGE, "invalid --keep-failed".into()))?
                    }
                    _ => return Err((EXIT_USAGE, format!("unknown flag: {flag}"))),
                }
                i += 2;
            }
            let plan = store.gc_plan(policy).map_err(map_err)?;
            let summary = format!(
                "keep={} delete={} skipped_legacy={}",
                plan.keep.len(),
                plan.delete.len(),
                plan.skipped_legacy.len()
            );
            print_output(opts.json, &plan, &summary);
        }
        "set-layout-version" => {
            if tail.len() != 1 {
                return Err((EXIT_USAGE, "usage: set-layout-version <N>".into()));
            }
            let ver: u32 = tail[0].parse().map_err(|_| (EXIT_USAGE, "invalid version".into()))?;
            let idx = store.set_layout_version(ver).map_err(map_err)?;
            print_output(
                opts.json,
                &idx,
                &format!("Updated registry layout_version={}", idx.layout_version),
            );
        }
        "verify-events" => {
            if !tail.is_empty() {
                return Err((EXIT_USAGE, "usage: verify-events".into()));
            }
            let count = store.verify_events().map_err(map_err)?;
            #[derive(Serialize)]
            struct VerifyOut {
                verified_events: u64,
            }
            print_output(
                opts.json,
                &VerifyOut {
                    verified_events: count,
                },
                &format!("Verified {count} event(s) in chain"),
            );
        }
        "eligible-rollback" => {
            if !tail.is_empty() {
                return Err((EXIT_USAGE, "usage: eligible-rollback".into()));
            }
            let targets = store.eligible_rollback_targets().map_err(map_err)?;
            let names: Vec<&str> = targets.iter().map(|g| g.id.as_str()).collect();
            print_output(opts.json, &targets, &names.join("\n"));
        }
        other => {
            return Err((EXIT_USAGE, format!("unknown command: {other}")));
        }
    }

    Ok(())
}

fn main() {
    if let Err((code, msg)) = run_cli() {
        eprintln!("blaze-gen error: {msg}");
        process::exit(code);
    }
}
