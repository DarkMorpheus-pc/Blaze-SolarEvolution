//! `blaze-config-migrate` CLI for layered inspection and reversible system/user config migrations.

use std::env;
use std::path::PathBuf;
use std::process;

use serde::Serialize;

use blaze_config_migrate::engine::{
    apply, plan, reset_user, rollback_step, rollback_to, status, verify_events, MigrateOptions,
};
use blaze_config_migrate::error::{MigrateError, EXIT_OK, EXIT_USAGE};
use blaze_config_migrate::ledger::MigrationScope;
use solar_common::layered::{inspect_layers, LayeredConfigPaths};

struct GlobalOpts {
    migrate: MigrateOptions,
    explicit_scope: Option<MigrationScope>,
    json: bool,
    args: Vec<String>,
}

fn print_usage() {
    eprintln!(
        "Usage: blaze-config-migrate [--scope <system|user>] [--target-root <PATH>] [--user-config-root <PATH>] [--state-dir <PATH>] [--json] <COMMAND> [ARGS]

Commands:
  status
  plan
  apply [--up-to <STEP>] [--dry-run]
  rollback (--to <STEP|0> | --step <STEP>) [--dry-run]
  verify-events
  layers
  reset-user [--dry-run]"
    );
}

fn parse_global(raw: Vec<String>) -> Result<GlobalOpts, String> {
    let mut migrate = MigrateOptions::system_default();
    let mut explicit_scope: Option<MigrationScope> = None;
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
            "--scope" => {
                let val = raw.get(i + 1).ok_or("--scope requires system|user")?;
                let parsed = match val.trim().to_ascii_lowercase().as_str() {
                    "system" => MigrationScope::System,
                    "user" => MigrationScope::User,
                    other => return Err(format!("invalid scope '{other}' (expected system|user)")),
                };
                migrate.scope = parsed;
                explicit_scope = Some(parsed);
                i += 2;
            }
            "--target-root" => {
                let val = raw.get(i + 1).ok_or("--target-root requires a path")?;
                migrate.target_root = PathBuf::from(val);
                i += 2;
            }
            "--user-config-root" => {
                let val = raw.get(i + 1).ok_or("--user-config-root requires a path")?;
                migrate.user_config_root = Some(PathBuf::from(val));
                i += 2;
            }
            "--state-dir" => {
                let val = raw.get(i + 1).ok_or("--state-dir requires a path")?;
                migrate.state_dir = Some(PathBuf::from(val));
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
        migrate,
        explicit_scope,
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

fn map_err(err: MigrateError) -> (i32, String) {
    let code = err.exit_code();
    (code, err.to_string())
}

fn run() -> Result<(), (i32, String)> {
    let raw: Vec<String> = env::args().skip(1).collect();
    let opts = parse_global(raw).map_err(|m| (EXIT_USAGE, m))?;
    if opts.args.is_empty() {
        print_usage();
        return Err((EXIT_USAGE, "missing subcommand".to_string()));
    }

    let sub = opts.args[0].as_str();
    let tail = &opts.args[1..];

    match sub {
        "status" => {
            if !tail.is_empty() {
                return Err((EXIT_USAGE, "status takes no positional arguments".into()));
            }
            let st = status(&opts.migrate).map_err(map_err)?;
            let human = format!(
                "scope={} applied={} pending={} events_valid={} event_count={}",
                st.scope.as_str(),
                st.applied_steps.len(),
                st.pending_steps.len(),
                st.events_valid,
                st.event_count
            );
            print_output(opts.json, &st, &human);
            Ok(())
        }
        "plan" => {
            if !tail.is_empty() {
                return Err((EXIT_USAGE, "plan takes no positional arguments".into()));
            }
            let pl = plan(&opts.migrate).map_err(map_err)?;
            let lines: Vec<String> = pl
                .iter()
                .map(|p| format!("{:04} {} [{:?}] - {}", p.step_number, p.step_id, p.state, p.summary))
                .collect();
            print_output(opts.json, &pl, &lines.join("\n"));
            Ok(())
        }
        "apply" => {
            let mut up_to: Option<String> = None;
            let mut dry_run = false;
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--up-to" => {
                        let v = tail.get(i + 1).ok_or((EXIT_USAGE, "--up-to requires a step".into()))?;
                        up_to = Some(v.clone());
                        i += 2;
                    }
                    "--dry-run" => {
                        dry_run = true;
                        i += 1;
                    }
                    other => return Err((EXIT_USAGE, format!("unknown flag for apply: {other}"))),
                }
            }
            let rep = apply(&opts.migrate, up_to.as_deref(), dry_run).map_err(map_err)?;
            let human = format!(
                "scope={} dry_run={} applied={} skipped={} already_recorded={}",
                rep.scope.as_str(),
                rep.dry_run,
                rep.applied.len(),
                rep.skipped_satisfied.len(),
                rep.already_recorded.len()
            );
            print_output(opts.json, &rep, &human);
            Ok(())
        }
        "rollback" => {
            let mut to_val: Option<String> = None;
            let mut step_val: Option<String> = None;
            let mut dry_run = false;
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--to" => {
                        let v = tail.get(i + 1).ok_or((EXIT_USAGE, "--to requires a step or 0".into()))?;
                        to_val = Some(v.clone());
                        i += 2;
                    }
                    "--step" => {
                        let v = tail.get(i + 1).ok_or((EXIT_USAGE, "--step requires a step".into()))?;
                        step_val = Some(v.clone());
                        i += 2;
                    }
                    "--dry-run" => {
                        dry_run = true;
                        i += 1;
                    }
                    other => return Err((EXIT_USAGE, format!("unknown flag for rollback: {other}"))),
                }
            }
            let rep = match (to_val, step_val) {
                (Some(t), None) => rollback_to(&opts.migrate, &t, dry_run).map_err(map_err)?,
                (None, Some(s)) => rollback_step(&opts.migrate, &s, dry_run).map_err(map_err)?,
                _ => {
                    return Err((
                        EXIT_USAGE,
                        "rollback requires exactly one of --to <STEP|0> or --step <STEP>".into(),
                    ))
                }
            };
            let human = format!(
                "scope={} dry_run={} rolled_back={} files_restored={}",
                rep.scope.as_str(),
                rep.dry_run,
                rep.rolled_back.join(","),
                rep.files_restored.join(",")
            );
            print_output(opts.json, &rep, &human);
            Ok(())
        }
        "verify-events" => {
            if !tail.is_empty() {
                return Err((EXIT_USAGE, "verify-events takes no positional arguments".into()));
            }
            let v = verify_events(&opts.migrate).map_err(map_err)?;
            let human = format!(
                "valid={} event_count={} last_seq={}",
                v.valid, v.event_count, v.last_seq
            );
            print_output(opts.json, &v, &human);
            Ok(())
        }
        "layers" => {
            if !tail.is_empty() {
                return Err((EXIT_USAGE, "layers takes no positional arguments".into()));
            }
            let paths = if opts.migrate.target_root != PathBuf::from("/")
                || opts.migrate.user_config_root.is_some()
            {
                LayeredConfigPaths::with_roots(
                    &opts.migrate.target_root,
                    &opts.migrate.resolve_user_config_root(),
                )
            } else {
                LayeredConfigPaths::from_env()
            };
            let report = inspect_layers(&paths).map_err(|e| map_err(MigrateError::Io(e)))?;
            let human = format!(
                "vendor_files={} system_files={} user_files={} active_shell={}",
                report.vendor_files.len(),
                report.system_files.len(),
                report.user_files.len(),
                report.effective_config.shell.engine.as_str()
            );
            print_output(opts.json, &report, &human);
            Ok(())
        }
        "reset-user" => {
            if opts.explicit_scope == Some(MigrationScope::System) {
                return Err((
                    EXIT_USAGE,
                    "reset-user operates only on user scope (omit --scope or pass --scope user)".into(),
                ));
            }
            let mut user_opts = opts.migrate;
            user_opts.scope = MigrationScope::User;
            let dry_run = tail.iter().any(|a| a == "--dry-run");
            let unknown = tail.iter().find(|a| a.as_str() != "--dry-run");
            if let Some(u) = unknown {
                return Err((EXIT_USAGE, format!("unknown flag for reset-user: {u}")));
            }
            let files = reset_user(&user_opts, dry_run).map_err(map_err)?;
            let human = format!("reset-user dry_run={dry_run} files={}", files.join(","));
            print_output(opts.json, &serde_json::json!({ "dry_run": dry_run, "files": files }), &human);
            Ok(())
        }
        other => Err((EXIT_USAGE, format!("unknown command '{other}'"))),
    }
}

fn main() {
    if let Err((code, msg)) = run() {
        eprintln!("blaze-config-migrate error: {msg}");
        process::exit(code);
    }
}
