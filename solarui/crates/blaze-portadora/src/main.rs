//! `/usr/bin/portadora` — Standalone CLI & machine-readable `--json` API for Portadora AUR Bridge.

use anyhow::{bail, Result};
use blaze_portadora::aur::search_aur;
use blaze_portadora::cil::{
    load_registry, remove_installed_package, run_doctor, InstallOptions, PortadoraPaths,
};
use blaze_portadora::ir::{validate_pkg_name, AiMode, RequestedStrategy};
use blaze_portadora::rpm_spec::generate_fedora_rpm_spec;
use blaze_portadora::{audit_and_install_package, inspect_or_audit_package};
use std::path::PathBuf;
use std::process::Command;

fn print_usage() {
    println!(
        "Portadora AUR Bridge & Rootless CIL (Blaze SolarEvolution 5.10.1 / Fedora 45)\n\n\
         Usage:\n\
           portadora search <query> [--limit N] [--json]\n\
           portadora inspect <pkg> [--local-snapshot DIR] [--ai off|assisted|advanced] [--json]\n\
           portadora audit <pkg> [--local-snapshot DIR] [--ai off|assisted|advanced] [--json]\n\
           portadora install <pkg> [--strategy auto|native|arch-oci] [--ai off|assisted|advanced] [--allow-needs-review] [--allow-live-ram] [--local-snapshot DIR] [--json]\n\
           portadora list [--json]\n\
           portadora run <pkg> [-- <args...>]\n\
           portadora remove <pkg> [--json]\n\
           portadora emit-spec <pkg> [--local-snapshot DIR] [--out FILE]\n\
           portadora doctor [--json]"
    );
}

fn flag_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].as_str())
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn positional_arg(args: &[String], idx_after_cmd: usize) -> Option<&str> {
    let mut seen = 0usize;
    let mut i = 2usize;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--" {
            break;
        }
        if matches!(
            a,
            "--limit" | "--ai" | "--strategy" | "--local-snapshot" | "--out"
        ) {
            i += 2;
            continue;
        }
        if a.starts_with('-') {
            i += 1;
            continue;
        }
        if seen == idx_after_cmd {
            return Some(a);
        }
        seen += 1;
        i += 1;
    }
    None
}

fn main() {
    if let Err(err) = run() {
        eprintln!("portadora error: {err:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 || has_flag(&args, "--help") || has_flag(&args, "-h") {
        print_usage();
        return Ok(());
    }

    let cmd = args[1].as_str();
    let json_mode = has_flag(&args, "--json");
    let ai_mode = match flag_value(&args, "--ai") {
        Some(v) => AiMode::parse(v).map_err(|e| anyhow::anyhow!(e))?,
        None => AiMode::Off,
    };
    let strategy = match flag_value(&args, "--strategy") {
        Some(v) => RequestedStrategy::parse(v).map_err(|e| anyhow::anyhow!(e))?,
        None => RequestedStrategy::Auto,
    };
    let local_snapshot = flag_value(&args, "--local-snapshot").map(PathBuf::from);
    let paths = PortadoraPaths::from_env()?;

    match cmd {
        "doctor" => {
            let rep = run_doctor(&paths);
            if json_mode {
                println!("{}", serde_json::to_string_pretty(&rep)?);
            } else {
                println!(
                    "Portadora Doctor — root={} live_iso={} mem={} MiB",
                    rep.root_dir, rep.is_live_iso, rep.mem_available_mib
                );
                for c in &rep.checks {
                    println!("  [{}] {:<26} {}", if c.ok { "OK" } else { "WARN" }, c.name, c.detail);
                }
            }
            if !rep.overall_ok {
                std::process::exit(2);
            }
            Ok(())
        }
        "search" => {
            let Some(query) = positional_arg(&args, 0) else {
                bail!("Missing search query");
            };
            let limit = flag_value(&args, "--limit")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(25);
            paths.ensure_dirs()?;
            let hits = search_aur(query, &paths.cache_dir, limit)?;
            if json_mode {
                println!("{}", serde_json::to_string_pretty(&hits)?);
            } else if hits.is_empty() {
                println!("No AUR packages matched '{query}'.");
            } else {
                for h in hits {
                    println!(
                        "{:<32} {:<16} votes={:<5} {}",
                        h.name, h.version, h.num_votes, h.description
                    );
                }
            }
            Ok(())
        }
        "inspect" | "audit" => {
            let Some(pkg) = positional_arg(&args, 0) else {
                bail!("Missing package name");
            };
            validate_pkg_name(pkg).map_err(|e| anyhow::anyhow!(e))?;
            let (_, rep) = inspect_or_audit_package(
                &paths,
                pkg,
                local_snapshot.as_deref(),
                true,
                ai_mode,
            )?;
            if json_mode {
                println!("{}", serde_json::to_string_pretty(&rep)?);
            } else {
                println!(
                    "Package: {} ({})\nScore: {}/100  Verdict: {}  Strategy: {}\nBuild: {}  Critical: {}  High: {}  Warn: {}",
                    rep.ir.pkgname,
                    rep.ir.full_version(),
                    rep.score,
                    rep.verdict.label_tr(),
                    rep.recommended_strategy.label_tr(),
                    rep.ir.build_system.label_tr(),
                    rep.security.critical_count,
                    rep.security.high_count,
                    rep.security.warn_count
                );
                for f in &rep.security.findings {
                    println!("  - [{:?}] {}: {}", f.severity, f.code, f.message);
                }
                if let Some(ref ai) = rep.ai_note {
                    println!("\nAI Advisor ({:?}):\n{}\n({})", ai.mode, ai.summary, ai.authority_disclaimer);
                }
            }
            Ok(())
        }
        "emit-spec" => {
            let Some(pkg) = positional_arg(&args, 0) else {
                bail!("Missing package name");
            };
            validate_pkg_name(pkg).map_err(|e| anyhow::anyhow!(e))?;
            let (_, rep) = inspect_or_audit_package(
                &paths,
                pkg,
                local_snapshot.as_deref(),
                true,
                AiMode::Off,
            )?;
            let spec = generate_fedora_rpm_spec(&rep.ir, &rep.dependencies)?;
            if let Some(out_path) = flag_value(&args, "--out") {
                solar_common::persistence::atomic_write(
                    std::path::Path::new(out_path),
                    spec.as_bytes(),
                )?;
                println!("Wrote Fedora 45 RPM spec to {out_path}");
            } else {
                print!("{spec}");
            }
            Ok(())
        }
        "install" => {
            let Some(pkg) = positional_arg(&args, 0) else {
                bail!("Missing package name");
            };
            validate_pkg_name(pkg).map_err(|e| anyhow::anyhow!(e))?;
            let opts = InstallOptions {
                requested_strategy: strategy,
                allow_needs_review: has_flag(&args, "--allow-needs-review"),
                allow_live_ram: has_flag(&args, "--allow-live-ram"),
                local_snapshot_dir: local_snapshot,
            };
            let (rep, rec) = audit_and_install_package(&paths, pkg, ai_mode, &opts)?;
            if json_mode {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "record": rec,
                        "report": rep
                    }))?
                );
            } else {
                println!(
                    "Installed {} ({}) via {} (score {}/100)\nRoot: {}\nLaunchers: {}",
                    rec.pkgname,
                    rec.version,
                    rec.strategy.label_tr(),
                    rec.portability_score,
                    rec.install_root,
                    rec.launchers.join(", ")
                );
            }
            Ok(())
        }
        "list" => {
            let reg = load_registry(&paths)?;
            if json_mode {
                println!("{}", serde_json::to_string_pretty(&reg)?);
            } else if reg.packages.is_empty() {
                println!("No Portadora packages installed.");
            } else {
                for rec in reg.packages.values() {
                    println!(
                        "{:<30} {:<16} {:<24} score={}/100",
                        rec.pkgname,
                        rec.version,
                        rec.strategy.label_tr(),
                        rec.portability_score
                    );
                }
            }
            Ok(())
        }
        "run" => {
            let Some(pkg) = positional_arg(&args, 0) else {
                bail!("Missing package name");
            };
            let clean = validate_pkg_name(pkg).map_err(|e| anyhow::anyhow!(e))?;
            let reg = load_registry(&paths)?;
            let rec = reg
                .packages
                .get(clean)
                .ok_or_else(|| anyhow::anyhow!("Package '{clean}' is not installed in Portadora"))?;
            let launcher = rec
                .launchers
                .first()
                .ok_or_else(|| anyhow::anyhow!("Package '{clean}' has no executable launcher"))?;
            let passthrough: Vec<&String> = args
                .iter()
                .skip_while(|a| a.as_str() != "--")
                .skip(1)
                .collect();
            let status = Command::new(launcher).args(passthrough).status()?;
            if !status.success() {
                std::process::exit(status.code().unwrap_or(1));
            }
            Ok(())
        }
        "remove" => {
            let Some(pkg) = positional_arg(&args, 0) else {
                bail!("Missing package name");
            };
            let removed = remove_installed_package(&paths, pkg)?;
            if json_mode {
                println!("{}", serde_json::json!({ "package": pkg, "removed": removed }));
            } else if removed {
                println!("Removed Portadora package '{pkg}'.");
            } else {
                println!("Package '{pkg}' is not installed.");
            }
            Ok(())
        }
        other => {
            bail!("Unknown subcommand '{other}'. Run `portadora --help`.");
        }
    }
}
