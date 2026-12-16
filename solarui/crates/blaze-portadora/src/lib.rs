//! Portadora AUR Bridge & Rootless Compatibility Isolation Layer (Fedora 45 Edition).
//!
//! Public library API consumed by both `/usr/bin/portadora` CLI and `solar-shell portadora` GUI.

pub mod ai_advisor;
pub mod aur;
pub mod build_intel;
pub mod cil;
pub mod deps;
pub mod elf;
pub mod ir;
pub mod parser;
pub mod rpm_build;
pub mod rpm_spec;
pub mod security;
pub mod tar_safe;

use crate::ai_advisor::consult_ai_advisor;
use crate::aur::fetch_and_extract_snapshot;
use crate::cil::{install_audited_package, InstallOptions, PortadoraPaths};
use crate::deps::resolve_package_dependencies;
use crate::ir::{AiMode, PortabilityReport, PortadoraRecord, RpmVerificationReport};
use crate::parser::load_recipe_dir;
use crate::rpm_build::{build_and_verify_fedora_rpm, RpmBuildOptions};
use crate::security::{evaluate_portability, run_security_audit};
use anyhow::Result;
use solar_common::SolarConfig;
use std::path::{Path, PathBuf};

/// Audits a local snapshot directory (containing `.SRCINFO` / `PKGBUILD`) end-to-end.
pub fn audit_snapshot_dir(
    snapshot_dir: &Path,
    probe_live_dnf5: bool,
    ai_mode: AiMode,
) -> Result<PortabilityReport> {
    let (ir, pkgbuild, install_body) = load_recipe_dir(snapshot_dir)?;
    let security = run_security_audit(&ir, pkgbuild.as_deref(), install_body.as_deref());
    let dependencies = resolve_package_dependencies(&ir, probe_live_dnf5);
    let mut report = evaluate_portability(&ir, security, dependencies, Vec::new());

    if ai_mode != AiMode::Off {
        let cfg = SolarConfig::load();
        if let Ok(note) = consult_ai_advisor(ai_mode, &cfg.omnibar, &report) {
            report.ai_note = note;
        }
    }
    Ok(report)
}

/// Downloads an AUR snapshot (or uses an explicit local directory) and produces a full `PortabilityReport`.
pub fn inspect_or_audit_package(
    paths: &PortadoraPaths,
    pkgname: &str,
    local_snapshot_dir: Option<&Path>,
    probe_live_dnf5: bool,
    ai_mode: AiMode,
) -> Result<(PathBuf, PortabilityReport)> {
    let snap_dir = if let Some(local) = local_snapshot_dir {
        local.to_path_buf()
    } else {
        paths.ensure_dirs()?;
        fetch_and_extract_snapshot(pkgname, &paths.cache_dir)?
    };
    let report = audit_snapshot_dir(&snap_dir, probe_live_dnf5, ai_mode)?;
    Ok((snap_dir, report))
}

/// High-level audited install workflow used by both CLI and GTK4 GUI.
pub fn audit_and_install_package(
    paths: &PortadoraPaths,
    pkgname: &str,
    ai_mode: AiMode,
    opts: &InstallOptions,
) -> Result<(PortabilityReport, PortadoraRecord)> {
    crate::ir::require_non_root().map_err(|e| anyhow::anyhow!(e))?;
    let (snap_dir, report) = inspect_or_audit_package(
        paths,
        pkgname,
        opts.local_snapshot_dir.as_deref(),
        true,
        ai_mode,
    )?;
    let record = install_audited_package(paths, &report, &snap_dir, opts)?;
    Ok((report, record))
}

/// High-level audited Fedora 45 `.rpm` build and verification workflow used by CLI and GTK4 GUI.
pub fn audit_and_build_fedora_rpm(
    paths: &PortadoraPaths,
    pkgname: &str,
    ai_mode: AiMode,
    opts: &RpmBuildOptions,
) -> Result<(PortabilityReport, RpmVerificationReport)> {
    crate::ir::require_non_root().map_err(|e| anyhow::anyhow!(e))?;
    let (snap_dir, report) = inspect_or_audit_package(
        paths,
        pkgname,
        opts.local_snapshot_dir.as_deref(),
        true,
        ai_mode,
    )?;
    let rpm_report = build_and_verify_fedora_rpm(paths, &report, &snap_dir, opts)?;
    Ok((report, rpm_report))
}
