//! Deterministic CLI entrypoint for `/usr/bin/blaze-doctor`.

use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{self, Command};
use std::str::FromStr;

use blaze_diag::audit::{read_audit_history, validate_op_id, verify_audit_chain};
use blaze_diag::catalog::{explain_rule, list_rules};
use blaze_diag::checks::run_diagnostics;
use blaze_diag::context::{is_live_root, DiagContext};
use blaze_diag::error::{
    DoctorError, EXIT_AUDIT_TAMPER_OR_ROLLBACK_ERR, EXIT_FINDINGS_FAIL, EXIT_OK,
    EXIT_PERMISSION_DENIED, EXIT_USAGE_OR_VALIDATION,
};
use blaze_diag::fix::{apply_fixes, requires_system_privilege, undo_operation};
use blaze_diag::model::{DiagCategory, Lang};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Subcmd {
    Check {
        categories: Vec<DiagCategory>,
        strict: bool,
    },
    Explain {
        check_id: Option<String>,
        list: bool,
    },
    Fix {
        check_id: Option<String>,
        all_safe: bool,
        dry_run: bool,
        polkit: bool,
        _yes: bool,
    },
    Undo {
        op_id: String,
        dry_run: bool,
        polkit: bool,
        _yes: bool,
    },
    VerifyAudit {
        user_scope: bool,
    },
    History {
        user_scope: bool,
    },
}

#[derive(Debug)]
struct CliArgs {
    json: bool,
    lang: Lang,
    target_root: PathBuf,
    boot_root: Option<PathBuf>,
    esp_root: Option<PathBuf>,
    gen_root: Option<PathBuf>,
    state_dir: Option<PathBuf>,
    user_config_root: Option<PathBuf>,
    user_state_dir: Option<PathBuf>,
    proc_root: PathBuf,
    sys_root: Option<PathBuf>,
    cmd: Subcmd,
}

fn print_help() {
    println!(
        "\
blaze-doctor - Deterministic zero-AI diagnostic and reversible repair CLI for BlazeOS

USAGE:
  blaze-doctor [GLOBAL OPTIONS] <COMMAND> [OPTIONS]

COMMANDS:
  check [--category <cat[,cat...]>] [--strict]
      Run read-only deterministic checks across v1 rule categories:
      generations, storage, boot, drivers, bootloader, services, packages, session, hardware
  explain [<check-id> | --list]
      Show offline rule threshold, impact, and remediation details (no network, no AI)
  fix (<check-id> | --all-safe) [--dry-run] [--polkit] [--yes]
      Apply whitelisted reversible autofixes with SHA-256 pre-image backups
  undo <op-id> [--dry-run] [--polkit] [--yes]
      Verify SHA-256 audit ledger and restore pre-image state for <op-id>
  verify-audit [--user]
      Verify SHA-256 hash chain integrity of /var/lib/blaze/doctor/events.jsonl
  history [--user]
      Show recorded fix/undo operations from the hash-chained audit ledger

GLOBAL OPTIONS:
  --json                       Emit machine-readable JSON output
  --lang <tr|en>               Output language for offline explanations and summaries
  --target-root <PATH>         Alternate system root (default: /)
  --boot-root <PATH>           Alternate /boot path
  --esp-root <PATH>            Alternate EFI System Partition path
  --gen-root <PATH>            Alternate generation registry directory
  --state-dir <PATH>           Alternate doctor audit ledger directory
  --user-config-root <PATH>    Alternate XDG config root
  --user-state-dir <PATH>      Alternate per-user BlazeOS state directory
  --proc-root <PATH>           Alternate /proc root (for offline testing)
  --sys-root <PATH>            Alternate /sys root (for offline hardware testing)
  -h, --help                   Show this help message
  -V, --version                Show version"
    );
}

fn parse_args() -> Result<Option<CliArgs>, DoctorError> {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.is_empty() || raw.iter().any(|a| a == "-h" || a == "--help") {
        print_help();
        return Ok(None);
    }
    if raw.iter().any(|a| a == "-V" || a == "--version") {
        println!("blaze-doctor {}", env!("CARGO_PKG_VERSION"));
        return Ok(None);
    }

    let mut json = false;
    let mut lang_opt: Option<String> = None;
    let mut target_root = PathBuf::from("/");
    let mut boot_root = None;
    let mut esp_root = None;
    let mut gen_root = None;
    let mut state_dir = None;
    let mut user_config_root = None;
    let mut user_state_dir = None;
    let mut proc_root = PathBuf::from("/proc");
    let mut sys_root = None;

    let mut positionals: Vec<String> = Vec::new();
    let mut categories: Vec<DiagCategory> = Vec::new();
    let mut strict = false;
    let mut list = false;
    let mut all_safe = false;
    let mut dry_run = false;
    let mut polkit = false;
    let mut yes = false;
    let mut user_scope = false;

    let mut i = 0usize;
    while i < raw.len() {
        let arg = &raw[i];
        let next_val = |idx: &mut usize, flag: &str| -> Result<String, DoctorError> {
            *idx += 1;
            raw.get(*idx)
                .cloned()
                .ok_or_else(|| DoctorError::Validation(format!("missing value for {flag}")))
        };

        match arg.as_str() {
            "--json" => json = true,
            "--strict" => strict = true,
            "--list" => list = true,
            "--all-safe" => all_safe = true,
            "--dry-run" => dry_run = true,
            "--polkit" => polkit = true,
            "--yes" | "-y" => yes = true,
            "--user" => user_scope = true,
            "--lang" => lang_opt = Some(next_val(&mut i, "--lang")?),
            "--target-root" => target_root = PathBuf::from(next_val(&mut i, "--target-root")?),
            "--boot-root" => boot_root = Some(PathBuf::from(next_val(&mut i, "--boot-root")?)),
            "--esp-root" => esp_root = Some(PathBuf::from(next_val(&mut i, "--esp-root")?)),
            "--gen-root" => gen_root = Some(PathBuf::from(next_val(&mut i, "--gen-root")?)),
            "--state-dir" => state_dir = Some(PathBuf::from(next_val(&mut i, "--state-dir")?)),
            "--user-config-root" => {
                user_config_root = Some(PathBuf::from(next_val(&mut i, "--user-config-root")?));
            }
            "--user-state-dir" => {
                user_state_dir = Some(PathBuf::from(next_val(&mut i, "--user-state-dir")?));
            }
            "--proc-root" => proc_root = PathBuf::from(next_val(&mut i, "--proc-root")?),
            "--sys-root" => sys_root = Some(PathBuf::from(next_val(&mut i, "--sys-root")?)),
            "--category" => {
                let val = next_val(&mut i, "--category")?;
                for part in val.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    categories.push(DiagCategory::from_str(part)?);
                }
            }
            other if other.starts_with('-') => {
                return Err(DoctorError::Validation(format!("unknown flag '{other}'")));
            }
            pos => positionals.push(pos.to_owned()),
        }
        i += 1;
    }

    let lang = Lang::from_env_or_str(lang_opt.as_deref())?;
    let sub = positionals
        .first()
        .map(String::as_str)
        .ok_or_else(|| DoctorError::Validation("missing subcommand (try --help)".into()))?;

    let cmd = match sub {
        "check" => {
            if positionals.len() > 1 {
                return Err(DoctorError::Validation(format!(
                    "unexpected argument '{}' for `check`",
                    positionals[1]
                )));
            }
            Subcmd::Check { categories, strict }
        }
        "explain" => {
            if positionals.len() > 2 {
                return Err(DoctorError::Validation(
                    "too many arguments for `explain`".into(),
                ));
            }
            let check_id = positionals.get(1).cloned();
            if check_id.is_none() && !list {
                return Err(DoctorError::Validation(
                    "usage: blaze-doctor explain (<check-id> | --list)".into(),
                ));
            }
            Subcmd::Explain { check_id, list }
        }
        "fix" => {
            if positionals.len() > 2 {
                return Err(DoctorError::Validation("too many arguments for `fix`".into()));
            }
            let check_id = positionals.get(1).cloned();
            if all_safe && check_id.is_some() {
                return Err(DoctorError::Validation(
                    "pass either <check-id> or --all-safe, not both".into(),
                ));
            }
            if !all_safe && check_id.is_none() {
                return Err(DoctorError::Validation(
                    "usage: blaze-doctor fix (<check-id> | --all-safe) [--dry-run] [--polkit] [--yes]".into(),
                ));
            }
            Subcmd::Fix {
                check_id,
                all_safe,
                dry_run,
                polkit,
                _yes: yes,
            }
        }
        "undo" => {
            let op_id = positionals.get(1).cloned().ok_or_else(|| {
                DoctorError::Validation("usage: blaze-doctor undo <op-id> [--dry-run] [--polkit] [--yes]".into())
            })?;
            if positionals.len() > 2 {
                return Err(DoctorError::Validation("too many arguments for `undo`".into()));
            }
            Subcmd::Undo {
                op_id,
                dry_run,
                polkit,
                _yes: yes,
            }
        }
        "verify-audit" => Subcmd::VerifyAudit { user_scope },
        "history" => Subcmd::History { user_scope },
        other => {
            return Err(DoctorError::Validation(format!(
                "unknown subcommand '{other}' (try --help)"
            )));
        }
    };

    Ok(Some(CliArgs {
        json,
        lang,
        target_root,
        boot_root,
        esp_root,
        gen_root,
        state_dir,
        user_config_root,
        user_state_dir,
        proc_root,
        sys_root,
        cmd,
    }))
}

fn reexec_via_pkexec() -> Result<(), DoctorError> {
    let exe = "/usr/bin/blaze-doctor";
    let pkexec = "/usr/bin/pkexec";
    if !std::path::Path::new(pkexec).is_file() {
        return Err(DoctorError::PermissionDenied(
            "pkexec not found at /usr/bin/pkexec".into(),
        ));
    }
    let filtered_args: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| a != "--polkit")
        .collect();
    let err = Command::new(pkexec).arg(exe).args(&filtered_args).exec();
    Err(DoctorError::Io(err))
}

fn run(args: CliArgs) -> Result<i32, DoctorError> {
    let mut ctx = DiagContext::new(args.target_root, args.lang);
    ctx.boot_root = args.boot_root;
    ctx.esp_root = args.esp_root;
    ctx.gen_root = args.gen_root;
    ctx.doctor_state_dir = args.state_dir;
    ctx.user_config_root = args.user_config_root;
    ctx.user_state_dir = args.user_state_dir;
    ctx.proc_root = args.proc_root;
    if let Some(sr) = args.sys_root {
        ctx.sys_root = Some(sr);
        ctx.allow_offline_hardware_probes = true;
    }

    match args.cmd {
        Subcmd::Check { categories, strict } => {
            let filter = (!categories.is_empty()).then_some(categories.as_slice());
            let rep = run_diagnostics(&ctx, filter);
            if args.json {
                println!("{}", serde_json::to_string_pretty(&rep)?);
            } else {
                println!(
                    "blaze-doctor check ({}, ai_used={}) root={}",
                    rep.engine, rep.ai_used, rep.target_root
                );
                for f in &rep.findings {
                    let fix_tag = if f.safe_autofix { " [safe-autofix]" } else { "" };
                    println!(
                        "  [{}] {:<8} ({}){}: {}",
                        f.severity,
                        f.check_id,
                        f.category,
                        fix_tag,
                        f.summary
                    );
                    if let Some(ref rc) = f.root_cause {
                        println!("           cause: {rc}");
                    }
                    for step in &f.manual_steps {
                        println!("           action: {step}");
                    }
                }
                println!(
                    "Summary: total={} ok={} info={} skip={} warn={} fail={} safe_autofix={}",
                    rep.summary.total,
                    rep.summary.ok,
                    rep.summary.info,
                    rep.summary.skip,
                    rep.summary.warn,
                    rep.summary.fail,
                    rep.summary.safe_autofix_available
                );
            }
            if rep.summary.fail > 0 || (strict && rep.summary.warn > 0) {
                Ok(EXIT_FINDINGS_FAIL)
            } else {
                Ok(EXIT_OK)
            }
        }
        Subcmd::Explain { check_id, list } => {
            if list {
                let items = list_rules(ctx.lang);
                if args.json {
                    println!("{}", serde_json::to_string_pretty(&items)?);
                } else {
                    for e in items {
                        println!(
                            "{} [{}] (safe_autofix={}): {}",
                            e.check_id, e.category, e.safe_autofix, e.title
                        );
                    }
                }
            } else if let Some(id) = check_id {
                let exp = explain_rule(&id, ctx.lang)?;
                if args.json {
                    println!("{}", serde_json::to_string_pretty(&exp)?);
                } else {
                    println!("{} ({}) - {}", exp.check_id, exp.category, exp.title);
                    println!("Measures: {}", exp.what_it_measures);
                    for t in &exp.thresholds {
                        println!("  Threshold: {t}");
                    }
                    for imp in &exp.possible_impacts {
                        println!("  Impact: {imp}");
                    }
                    if let Some(ref rem) = exp.remediation_id {
                        println!("  Safe Autofix: {rem}");
                        if let Some(ref b) = exp.autofix_behavior {
                            println!("  Fix Behavior: {b}");
                        }
                        if let Some(ref u) = exp.undo_behavior {
                            println!("  Undo Behavior: {u}");
                        }
                    } else {
                        println!("  Safe Autofix: false (manual remediation only)");
                    }
                    for m in &exp.manual_guidance {
                        println!("  Guidance: {m}");
                    }
                }
            }
            Ok(EXIT_OK)
        }
        Subcmd::Fix {
            check_id,
            all_safe,
            dry_run,
            polkit,
            ..
        } => {
            if polkit && !dry_run && requires_system_privilege(&ctx, check_id.as_deref(), all_safe) {
                reexec_via_pkexec()?;
            }
            let rep = apply_fixes(&ctx, check_id.as_deref(), all_safe, dry_run)?;
            if args.json {
                println!("{}", serde_json::to_string_pretty(&rep)?);
            } else {
                println!(
                    "blaze-doctor fix (dry_run={}, actor_uid={}, auth={})",
                    rep.dry_run, rep.actor_uid, rep.auth_method
                );
                for item in &rep.applied {
                    println!(
                        "  {} [{}] {}: {}",
                        item.op_id.as_deref().unwrap_or("-"),
                        item.status,
                        item.check_id,
                        item.detail
                    );
                }
                if !rep.skipped_non_autofix.is_empty() {
                    println!("Skipped (non-autofix): {}", rep.skipped_non_autofix.join(", "));
                }
            }
            Ok(EXIT_OK)
        }
        Subcmd::Undo {
            op_id,
            dry_run,
            polkit,
            ..
        } => {
            validate_op_id(op_id.trim())?;
            if polkit && !dry_run && is_live_root(&ctx.target_root) {
                let euid = unsafe { libc::geteuid() };
                if euid != 0 {
                    let user_manifest = ctx
                        .resolve_user_doctor_dir()
                        .join("operations")
                        .join(op_id.trim())
                        .join("manifest.json");
                    if !user_manifest.is_file() {
                        reexec_via_pkexec()?;
                    }
                }
            }
            let rep = undo_operation(&ctx, &op_id, dry_run)?;
            if args.json {
                println!("{}", serde_json::to_string_pretty(&rep)?);
            } else {
                println!(
                    "blaze-doctor undo {} ({}, dry_run={}) restored {} file(s), rolled back {} migration(s)",
                    rep.op_id,
                    rep.check_id,
                    rep.dry_run,
                    rep.files_restored.len(),
                    rep.migrations_rolled_back.len()
                );
            }
            Ok(EXIT_OK)
        }
        Subcmd::VerifyAudit { user_scope } => {
            let dir = if user_scope {
                ctx.resolve_user_doctor_dir()
            } else {
                ctx.resolve_system_doctor_dir()
            };
            let rep = verify_audit_chain(&dir)?;
            if args.json {
                println!("{}", serde_json::to_string_pretty(&rep)?);
            } else {
                println!(
                    "Audit chain valid={} events={} last_seq={} last_hash={}",
                    rep.valid, rep.event_count, rep.last_seq, rep.last_hash
                );
            }
            Ok(if rep.valid {
                EXIT_OK
            } else {
                EXIT_AUDIT_TAMPER_OR_ROLLBACK_ERR
            })
        }
        Subcmd::History { user_scope } => {
            let dir = if user_scope {
                ctx.resolve_user_doctor_dir()
            } else {
                ctx.resolve_system_doctor_dir()
            };
            let rep = read_audit_history(&dir)?;
            if args.json {
                println!("{}", serde_json::to_string_pretty(&rep)?);
            } else {
                println!("History ({}, {} event(s)):", rep.doctor_dir, rep.events.len());
                for ev in &rep.events {
                    println!(
                        "  #{} {} {:?} {} op={} actor_uid={} ({})",
                        ev.seq, ev.timestamp, ev.action, ev.check_id, ev.op_id, ev.actor_uid, ev.auth_method
                    );
                }
            }
            Ok(EXIT_OK)
        }
    }
}

fn main() {
    let parsed = match parse_args() {
        Ok(Some(a)) => a,
        Ok(None) => process::exit(EXIT_OK),
        Err(err) => {
            eprintln!("error: {err}");
            process::exit(EXIT_USAGE_OR_VALIDATION);
        }
    };

    let want_json = parsed.json;
    match run(parsed) {
        Ok(code) => process::exit(code),
        Err(err) => {
            let code = err.exit_code();
            if want_json {
                let payload = serde_json::json!({
                    "error": err.to_string(),
                    "exit_code": code,
                    "permission_denied": code == EXIT_PERMISSION_DENIED,
                });
                eprintln!("{}", payload);
            } else {
                eprintln!("error: {err}");
            }
            process::exit(code);
        }
    }
}
