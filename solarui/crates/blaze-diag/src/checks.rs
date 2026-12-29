//! Deterministic, strictly read-only, zero-AI rule evaluators across all 9 `v1` categories.

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use blaze_boot_state::adapter::{
    inspect_grub_support, parse_grubenv_block, BootAdapterState, BootTxnFlag, BootloaderAdapter,
    BootloaderKind, GrubenvAdapter,
};
use blaze_boot_state::btrfs_ops::short_snapshot_name;
use blaze_boot_state::health::{
    discover_tier_scripts, execute_health_checks, HealthCheckStatus, HealthRunOptions, HealthTier,
};
use blaze_boot_state::limine::{
    inspect_limine_support, LIMINE_DEGRADED_NOTICE_EN, LIMINE_DEGRADED_NOTICE_TR,
};
use blaze_config_migrate::{
    plan as plan_migrations, verify_events as verify_migration_events, MigrateError,
    PlannedStepState,
};
use blaze_generations::events::verify_events_chain;
use blaze_generations::manifest::{validate_gen_id, GenerationStatus, Manifest, RegistryIndex};
use blaze_kernel_pin::archive::{archive_root, sha256_file, ArtifactsRecord};
use blaze_kernel_pin::budget::{
    estimate_new_kernel_bytes, evaluate_boot_budget, statvfs_bavail_bytes as boot_bavail_bytes,
    DEFAULT_BOOT_FLOOR_BYTES,
};
use blaze_kernel_pin::driver_gate::{
    discover_critical_akmod_configs, discover_installed_akmods, has_nvidia_pci_device,
};
use blaze_layout::fstab::verify_fstab_v2_clean;
use blaze_layout::immutable::read_layout_version;
use blaze_layout::mountinfo::{
    classify_target_mount, extract_named_root_subvol, find_covering_mount, parse_mountinfo,
    TargetMountStatus,
};
use blaze_layout::space::{
    evaluate_space_budget, read_btrfs_space_snapshot, resolve_btrfs_fsuuid,
    statvfs_bavail_bytes as layout_bavail_bytes, DEFAULT_MIN_DATA_HEADROOM_BYTES,
    DEFAULT_MIN_METADATA_FREE_BYTES,
};
use blaze_layout::targets::{PERSISTENT_TARGETS, TARGET_LAYOUT_VERSION};
use chrono::{SecondsFormat, Utc};
use solar_common::layered::inspect_layers;
use solar_common::session_health::{sha256_hex, LastGoodMetadata, SessionRecoveryRecord};
use walkdir::WalkDir;

use crate::catalog::explain_rule;
use crate::context::{is_live_root, DiagContext};
use crate::model::{
    CheckFinding, DiagCategory, DiagnosticReport, DiagnosticSummary, Lang, Severity,
    DIAG_SCHEMA_VERSION, ENGINE_IDENTIFIER,
};

const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * 1024 * 1024;
const CRITICAL_SYSTEMD_UNITS: &[&str] = &[
    "sddm.service",
    "dbus-broker.service",
    "dbus.service",
    "polkit.service",
    "systemd-journald.service",
    "NetworkManager.service",
    "blaze-sentinel.service",
    "akrepd.service",
];
const CRITICAL_RPMS: &[&str] = &[
    "blaze-release",
    "blaze-recovery",
    "blaze-tools",
    "solarui",
    "solarui-config",
    "blaze-sentinel",
    "blaze-akrep-daemon",
];

fn title_for(check_id: &str, lang: Lang, fallback: &str) -> String {
    explain_rule(check_id, lang)
        .map(|e| e.title)
        .unwrap_or_else(|_| fallback.to_owned())
}

/// Strictly read-only registry + manifest loader that never quarantines or renames corrupt files.
fn load_registry_index_and_manifests(
    gen_root: &Path,
) -> Result<(RegistryIndex, Vec<Manifest>, Vec<String>), String> {
    let reg_path = gen_root.join("registry.json");
    let raw = fs::read(&reg_path).map_err(|e| e.to_string())?;
    let index: RegistryIndex = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    index.validate().map_err(|e| e.to_string())?;

    let mut manifests = Vec::new();
    let mut missing = Vec::new();
    for g in &index.generations {
        if let Err(e) = validate_gen_id(&g.id) {
            missing.push(format!("{}: {e}", g.id));
            continue;
        }
        let m_path = gen_root.join(&g.id).join("manifest.json");
        match fs::read(&m_path)
            .map_err(|e| e.to_string())
            .and_then(|b| serde_json::from_slice::<Manifest>(&b).map_err(|e| e.to_string()))
            .and_then(|m| {
                m.validate().map_err(|e| e.to_string())?;
                if m.id != g.id {
                    return Err(format!("manifest id '{}' != '{}'", m.id, g.id));
                }
                Ok(m)
            }) {
            Ok(m) => manifests.push(m),
            Err(e) => missing.push(format!("{}: {e}", g.id)),
        }
    }
    Ok((index, manifests, missing))
}

/// Strictly read-only loader for `boot-state.json` + `grubenv` without quarantining corrupt files.
fn load_boot_adapter_state_readonly(boot_root: &Path) -> Result<BootAdapterState, String> {
    let state_path = boot_root.join("blaze-generations/boot-state.json");
    let mut state = if state_path.is_file() {
        let raw = fs::read(&state_path).map_err(|e| e.to_string())?;
        let parsed: BootAdapterState =
            serde_json::from_slice(&raw).map_err(|e| format!("boot-state.json parse: {e}"))?;
        parsed
            .validate()
            .map_err(|e| format!("boot-state.json invalid: {e}"))?;
        parsed
    } else {
        BootAdapterState::default()
    };

    let grubenv_path = boot_root.join("grub2/grubenv");
    if grubenv_path.is_file() {
        let bytes = fs::read(&grubenv_path).map_err(|e| e.to_string())?;
        let vars = parse_grubenv_block(&bytes).map_err(|e| format!("grubenv: {e}"))?;
        GrubenvAdapter::apply_vars_to_state(&vars, &mut state);
        state
            .validate()
            .map_err(|e| format!("boot-state after grubenv invalid: {e}"))?;
    }
    Ok(state)
}

/// Runs all deterministic diagnostic rules (or the filtered category subset) in strictly read-only mode.
pub fn run_diagnostics(ctx: &DiagContext, categories: Option<&[DiagCategory]>) -> DiagnosticReport {
    let selected: Vec<DiagCategory> = match categories {
        Some(list) if !list.is_empty() => {
            let mut uniq = BTreeSet::new();
            for c in list {
                uniq.insert(*c);
            }
            uniq.into_iter().collect()
        }
        _ => DiagCategory::ALL.to_vec(),
    };

    let mut findings = Vec::new();
    let mut hardware_telemetry = None;
    for &cat in &selected {
        match cat {
            DiagCategory::Generations => {
                findings.push(check_gen_001(ctx).sanitized());
                findings.push(check_gen_002(ctx).sanitized());
            }
            DiagCategory::Storage => {
                findings.push(check_stor_001(ctx).sanitized());
                findings.push(check_stor_002(ctx).sanitized());
            }
            DiagCategory::Boot => {
                findings.push(check_boot_001(ctx).sanitized());
                findings.push(check_boot_002(ctx).sanitized());
            }
            DiagCategory::Drivers => {
                findings.push(check_drv_001(ctx).sanitized());
            }
            DiagCategory::Bootloader => {
                findings.push(check_bldr_001(ctx).sanitized());
            }
            DiagCategory::Services => {
                findings.push(check_svc_001(ctx).sanitized());
                findings.push(check_svc_002(ctx).sanitized());
            }
            DiagCategory::Packages => {
                findings.push(check_pkg_001(ctx).sanitized());
                findings.push(check_pkg_002(ctx).sanitized());
                findings.push(check_pkg_003(ctx).sanitized());
            }
            DiagCategory::Session => {
                findings.push(check_ses_001(ctx).sanitized());
                findings.push(check_ses_002(ctx).sanitized());
            }
            DiagCategory::Hardware => {
                let (hw_findings, hw_telemetry) = crate::hardware::evaluate_hardware_category(ctx);
                findings.extend(hw_findings);
                hardware_telemetry = Some(hw_telemetry);
            }
        }
    }

    let summary = DiagnosticSummary::from_findings(&findings);
    DiagnosticReport {
        schema_version: DIAG_SCHEMA_VERSION,
        generated_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
        engine: ENGINE_IDENTIFIER.to_owned(),
        ai_used: false,
        target_root: ctx.target_root.display().to_string(),
        lang: ctx.lang.code().to_owned(),
        categories_checked: selected,
        summary,
        findings,
        hardware: hardware_telemetry,
    }
}

pub(crate) fn check_gen_001(ctx: &DiagContext) -> CheckFinding {
    let lang = ctx.lang;
    let title = title_for("GEN-001", lang, "Generation registry and hash-chain integrity");
    let gen_root = ctx.resolve_gen_root();
    let reg_path = gen_root.join("registry.json");

    if !reg_path.exists() {
        return CheckFinding {
            check_id: "GEN-001".into(),
            category: DiagCategory::Generations,
            severity: Severity::Info,
            title,
            summary: lang.pick(
                "Nesil defteri henuz baslatilmamis (ilk guncelleme oncesi normal durum).",
                "Generation registry is not initialized yet (expected before first transaction).",
            ),
            root_cause: None,
            evidence: vec![format!("missing={}", reg_path.display())],
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    }

    let mut problems = Vec::new();
    let mut evidence = vec![format!("gen_root={}", gen_root.display())];

    match load_registry_index_and_manifests(&gen_root) {
        Ok((index, manifests, manifest_errs)) => {
            evidence.push(format!(
                "layout_version={}, generations={}",
                index.layout_version,
                index.generations.len()
            ));
            if let Some(ref good_id) = index.active_good_id {
                evidence.push(format!("active_good_id={good_id}"));
                match manifests.iter().find(|m| &m.id == good_id) {
                    Some(m) if m.status != GenerationStatus::Good => {
                        problems.push(format!(
                            "active_good_id '{good_id}' has status '{}' instead of 'good'",
                            m.status
                        ));
                    }
                    None => {
                        problems.push(format!(
                            "active_good_id '{good_id}' manifest could not be loaded"
                        ));
                    }
                    Some(_) => {}
                }
            }
            for e in manifest_errs {
                problems.push(format!("manifest error: {e}"));
            }
        }
        Err(err) => problems.push(format!("registry.json error: {err}")),
    }

    let events_path = gen_root.join("events.jsonl");
    match verify_events_chain(&events_path) {
        Ok((count, last_hash)) => {
            evidence.push(format!("events_count={count}, last_hash={last_hash}"));
        }
        Err(err) => problems.push(format!("events.jsonl hash-chain error: {err}")),
    }

    if problems.is_empty() {
        CheckFinding {
            check_id: "GEN-001".into(),
            category: DiagCategory::Generations,
            severity: Severity::Ok,
            title,
            summary: lang.pick(
                "Nesil defteri ve SHA-256 olay zinciri dogrulandi.",
                "Generation registry and SHA-256 event hash chain verified cleanly.",
            ),
            root_cause: None,
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        }
    } else {
        let joined = problems.join("; ");
        evidence.extend(problems);
        CheckFinding {
            check_id: "GEN-001".into(),
            category: DiagCategory::Generations,
            severity: Severity::Fail,
            title,
            summary: lang.pick(
                "Nesil defteri veya SHA-256 olay zincirinde bozulma tespit edildi.",
                "Corruption detected in generation registry or SHA-256 event chain.",
            ),
            root_cause: Some(joined),
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: vec![lang.pick(
                "`blaze-gen status` ve `blaze-gen verify-events` ile bozuk kayitlari inceleyin.",
                "Inspect broken records with `blaze-gen status` and `blaze-gen verify-events`.",
            )],
        }
    }
}

pub(crate) fn check_gen_002(ctx: &DiagContext) -> CheckFinding {
    let lang = ctx.lang;
    let title = title_for(
        "GEN-002",
        lang,
        "Transaction flags and layout_version consistency",
    );
    let gen_root = ctx.resolve_gen_root();
    let state_dir = ctx.resolve_blaze_state_dir();
    let active_txn_path = state_dir.join("active-transaction.json");
    let sys_update_link = ctx.target_root.join("system-update");
    let disk_layout = read_layout_version(&ctx.target_root).ok().flatten();

    let mut evidence = vec![format!(
        "disk_layout_version={}",
        disk_layout
            .map(|v| v.to_string())
            .unwrap_or_else(|| "unset".into())
    )];

    let mut has_in_flight_gen = false;
    let mut stuck_issues = Vec::new();
    let mut layout_mismatch = Vec::new();

    if gen_root.join("registry.json").exists() {
        if let Ok((index, manifests, _)) = load_registry_index_and_manifests(&gen_root) {
            if let Some(dver) = disk_layout {
                if index.layout_version != dver {
                    layout_mismatch.push(format!(
                        "registry.layout_version={} != /etc/blazeos/layout_version={dver}",
                        index.layout_version
                    ));
                }
            }
            for m in &manifests {
                match m.status {
                    GenerationStatus::Staging | GenerationStatus::PendingTxn => {
                        has_in_flight_gen = true;
                        stuck_issues.push(format!("generation '{}' is in status '{}'", m.id, m.status));
                    }
                    GenerationStatus::Trial => {
                        has_in_flight_gen = true;
                        if m.boot_attempts >= m.max_boot_attempts {
                            stuck_issues.push(format!(
                                "trial generation '{}' exhausted boot attempts ({}/{})",
                                m.id, m.boot_attempts, m.max_boot_attempts
                            ));
                        }
                    }
                    GenerationStatus::Good if Some(&m.id) == index.active_good_id.as_ref() => {
                        if let Some(dver) = disk_layout {
                            if m.layout_version != dver {
                                layout_mismatch.push(format!(
                                    "active_good '{}' layout_version={} != disk={dver}",
                                    m.id, m.layout_version
                                ));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    let adapter_state = load_boot_adapter_state_readonly(&ctx.resolve_boot_root())
        .unwrap_or_else(|_| BootAdapterState::default());
    evidence.push(format!(
        "bootloader_txn={}, boot_tries={}, bere_escalation={}",
        adapter_state.blaze_txn.as_str(),
        adapter_state.boot_tries,
        adapter_state.bere_escalation
    ));

    let active_txn_exists = fs::symlink_metadata(&active_txn_path).is_ok();
    let sys_update_exists = fs::symlink_metadata(&sys_update_link).is_ok();
    evidence.push(format!("active_transaction_json={active_txn_exists}"));

    if !layout_mismatch.is_empty() {
        evidence.extend(layout_mismatch.clone());
        return CheckFinding {
            check_id: "GEN-002".into(),
            category: DiagCategory::Generations,
            severity: Severity::Fail,
            title,
            summary: lang.pick(
                "Sistem layout_version ile aktif nesil defteri arasinda uyumsuzluk tespit edildi.",
                "Mismatch between /etc/blazeos/layout_version and generation registry.",
            ),
            root_cause: Some(layout_mismatch.join("; ")),
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: vec![lang.pick(
                "`blaze-layout status` ve `blaze-bootctl status` ile depolama/nesil durumunu dogrulayin.",
                "Run `blaze-layout status` and `blaze-bootctl status` to inspect layout parity.",
            )],
        };
    }

    if active_txn_exists
        && !has_in_flight_gen
        && adapter_state.blaze_txn == BootTxnFlag::Idle
        && !sys_update_exists
    {
        return CheckFinding {
            check_id: "GEN-002".into(),
            category: DiagCategory::Generations,
            severity: Severity::Warn,
            title,
            summary: lang.pick(
                "Nesil defteri ve bootloader idle olmasina ragmen yetim active-transaction.json artigi bulundu.",
                "Orphaned active-transaction.json marker remains while registry and bootloader are idle.",
            ),
            root_cause: Some(format!("stale marker at {}", active_txn_path.display())),
            evidence,
            remediation_id: Some("fix.clear_stale_active_txn".into()),
            safe_autofix: true,
            manual_steps: vec![lang.pick(
                "Guvenli otomatik onarim icin `blaze-doctor fix GEN-002` calistirabilirsiniz.",
                "Run `blaze-doctor fix GEN-002` to back up and remove the orphaned marker safely.",
            )],
        };
    }

    if !stuck_issues.is_empty() || adapter_state.blaze_txn == BootTxnFlag::Pending {
        if adapter_state.blaze_txn == BootTxnFlag::Pending {
            stuck_issues.push("bootloader blaze_txn=pending".into());
        }
        evidence.extend(stuck_issues.clone());
        return CheckFinding {
            check_id: "GEN-002".into(),
            category: DiagCategory::Generations,
            severity: Severity::Warn,
            title,
            summary: lang.pick(
                "Tamamlanmamis veya deneme asamasinda bekleyen sistem nesli/islem bayragi tespit edildi.",
                "In-flight or un-reconciled transaction/trial flags detected.",
            ),
            root_cause: Some(stuck_issues.join("; ")),
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: vec![lang.pick(
                "`blaze-bootctl status` ile aktif islemi kontrol edip gerekirse `blaze-bootctl reconcile-boot` calistirin.",
                "Inspect with `blaze-bootctl status` and run `blaze-bootctl reconcile-boot` if recovery is required.",
            )],
        };
    }

    CheckFinding {
        check_id: "GEN-002".into(),
        category: DiagCategory::Generations,
        severity: Severity::Ok,
        title,
        summary: lang.pick(
            "Islem bayraklari temiz ve layout_version tutarli.",
            "Transaction flags are clean and layout_version is consistent.",
        ),
        root_cause: None,
        evidence,
        remediation_id: None,
        safe_autofix: false,
        manual_steps: Vec::new(),
    }
}

pub(crate) fn check_stor_001(ctx: &DiagContext) -> CheckFinding {
    let lang = ctx.lang;
    let title = title_for(
        "STOR-001",
        lang,
        "Btrfs persistent subvolume layout and fstab guard",
    );

    let mountinfo_path = ctx.resolve_mountinfo_path();
    let mountinfo_raw = match fs::read_to_string(&mountinfo_path) {
        Ok(raw) => raw,
        Err(err) => {
            return CheckFinding {
                check_id: "STOR-001".into(),
                category: DiagCategory::Storage,
                severity: Severity::Skip,
                title,
                summary: lang.pick(
                    "mountinfo okunamadigi icin alt hacim denetimi atlandi.",
                    "Skipped Btrfs layout check because mountinfo could not be read.",
                ),
                root_cause: Some(err.to_string()),
                evidence: vec![format!("mountinfo={}", mountinfo_path.display())],
                remediation_id: None,
                safe_autofix: false,
                manual_steps: Vec::new(),
            };
        }
    };

    let entries = match parse_mountinfo(&mountinfo_raw) {
        Ok(v) => v,
        Err(err) => {
            return CheckFinding {
                check_id: "STOR-001".into(),
                category: DiagCategory::Storage,
                severity: Severity::Fail,
                title,
                summary: lang.pick(
                    "mountinfo icerigi ayristirilamadi.",
                    "Failed to parse mountinfo contents.",
                ),
                root_cause: Some(err.to_string()),
                evidence: vec![format!("mountinfo={}", mountinfo_path.display())],
                remediation_id: None,
                safe_autofix: false,
                manual_steps: Vec::new(),
            };
        }
    };

    let target_lookup = fs::canonicalize(&ctx.target_root).unwrap_or_else(|_| ctx.target_root.clone());
    let Some(root_entry) = find_covering_mount(&entries, &target_lookup) else {
        return CheckFinding {
            check_id: "STOR-001".into(),
            category: DiagCategory::Storage,
            severity: Severity::Skip,
            title,
            summary: lang.pick(
                "Hedef koku kapsayan mount kaydi bulunamadi.",
                "Could not locate mount entry covering target root.",
            ),
            root_cause: None,
            evidence: vec![format!("target_root={}", ctx.target_root.display())],
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    };

    let mut evidence = vec![
        format!("root_fstype={}", root_entry.fstype),
        format!("root_mount_point={}", root_entry.mount_point),
    ];

    if root_entry.fstype != "btrfs" {
        return CheckFinding {
            check_id: "STOR-001".into(),
            category: DiagCategory::Storage,
            severity: Severity::Info,
            title,
            summary: lang.pick(
                "Kok dosya sistemi Btrfs degil; mimari kural geregi otomatik kok rollback devre disidir.",
                "Root filesystem is not Btrfs; automatic root rollback remains disabled by design.",
            ),
            root_cause: None,
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    }

    let root_subvol = match extract_named_root_subvol(root_entry) {
        Ok(sv) => {
            evidence.push(format!("root_subvol={sv}"));
            sv
        }
        Err(err) => {
            return CheckFinding {
                check_id: "STOR-001".into(),
                category: DiagCategory::Storage,
                severity: Severity::Fail,
                title,
                summary: lang.pick(
                    "Btrfs kok dosya sistemi adlandirilmis bir alt hacim uzerinde degil.",
                    "Btrfs root is not mounted on a named subvolume.",
                ),
                root_cause: Some(err.to_string()),
                evidence,
                remediation_id: None,
                safe_autofix: false,
                manual_steps: vec![lang.pick(
                    "`blaze-layout status` ile Btrfs alt hacim duzenini kontrol edin.",
                    "Check Btrfs subvolume layout with `blaze-layout status`.",
                )],
            };
        }
    };
    let _ = root_subvol;

    let layout_ver = read_layout_version(&ctx.target_root).ok().flatten();
    evidence.push(format!(
        "layout_version={}",
        layout_ver
            .map(|v| v.to_string())
            .unwrap_or_else(|| "unset".into())
    ));

    let fstab_path = ctx.target_root.join("etc/fstab");
    let fstab_text = fs::read_to_string(&fstab_path).unwrap_or_default();
    let fstab_res = verify_fstab_v2_clean(&fstab_text);

    let statuses: Vec<TargetMountStatus> = PERSISTENT_TARGETS
        .iter()
        .map(|spec| {
            classify_target_mount(
                &entries,
                &ctx.target_root,
                spec,
                Some(&root_entry.mount_source),
            )
        })
        .collect();

    let mut unmounted = Vec::new();
    let mut unexpected = Vec::new();
    for (spec, st) in PERSISTENT_TARGETS.iter().zip(statuses.iter()) {
        match st {
            TargetMountStatus::MountedExpectedSubvol { subvol, .. } => {
                evidence.push(format!("{}=mounted({subvol})", spec.abs_mount_str()));
            }
            TargetMountStatus::UnmountedOnRoot { .. } => {
                unmounted.push(spec.abs_mount_str());
                evidence.push(format!("{}=unmounted_on_root", spec.abs_mount_str()));
            }
            TargetMountStatus::UnexpectedMount {
                fstype,
                root,
                mount_source,
                ..
            } => {
                let desc = format!(
                    "{}=unexpected(fstype={fstype}, root={root}, src={mount_source})",
                    spec.abs_mount_str()
                );
                unexpected.push(desc.clone());
                evidence.push(desc);
            }
        }
    }

    if let Err(err) = &fstab_res {
        let msg = err.to_string();
        if msg.contains("nofail") {
            return CheckFinding {
                check_id: "STOR-001".into(),
                category: DiagCategory::Storage,
                severity: Severity::Fail,
                title,
                summary: lang.pick(
                    "/etc/fstab icinde kalici Btrfs alt hacimlerinde yasakli `nofail` secenegi bulundu.",
                    "Forbidden `nofail` option detected on persistent subvolumes in /etc/fstab.",
                ),
                root_cause: Some(msg),
                evidence,
                remediation_id: None,
                safe_autofix: false,
                manual_steps: vec![lang.pick(
                    "/etc/fstab icindeki /var/log ve /var/lib/* alt hacim satirlarindan `nofail` secenegini kaldirin.",
                    "Remove `nofail` from persistent subvolume mounts in /etc/fstab (`blaze-layout migrate --context manual`).",
                )],
            };
        }
    }

    if layout_ver == Some(TARGET_LAYOUT_VERSION)
        && unmounted.is_empty()
        && unexpected.is_empty()
        && fstab_res.is_ok()
    {
        return CheckFinding {
            check_id: "STOR-001".into(),
            category: DiagCategory::Storage,
            severity: Severity::Ok,
            title,
            summary: lang.pick(
                "layout_version=2 tum kalici Btrfs alt hacimleri ve fstab kurallari saglikli.",
                "All layout_version=2 persistent Btrfs subvolumes and fstab invariants verified.",
            ),
            root_cause: None,
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    }

    if layout_ver.unwrap_or(1) < TARGET_LAYOUT_VERSION && unexpected.is_empty() {
        return CheckFinding {
            check_id: "STOR-001".into(),
            category: DiagCategory::Storage,
            severity: Severity::Warn,
            title,
            summary: lang.pick(
                "Sistem henuz layout_version=2 kalici alt hacim duzenine gecmemis.",
                "Btrfs system has not migrated to layout_version=2 persistent subvolumes yet.",
            ),
            root_cause: Some(format!("unmounted on root: {}", unmounted.join(", "))),
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: vec![lang.pick(
                "`blaze-layout preflight` ve ardindan cevrimdisi `blaze-layout migrate` calistirin.",
                "Run `blaze-layout preflight` and then offline `blaze-layout migrate`.",
            )],
        };
    }

    let mut reasons = Vec::new();
    if let Err(err) = fstab_res {
        reasons.push(format!("fstab: {err}"));
    }
    if !unmounted.is_empty() {
        reasons.push(format!("unmounted: {}", unmounted.join(", ")));
    }
    if !unexpected.is_empty() {
        reasons.push(format!("unexpected mounts: {}", unexpected.join(", ")));
    }

    CheckFinding {
        check_id: "STOR-001".into(),
        category: DiagCategory::Storage,
        severity: Severity::Fail,
        title,
        summary: lang.pick(
            "layout_version=2 kalici alt hacim baglantisi veya /etc/fstab butunlugu bozuk.",
            "Persistent layout_version=2 mount or /etc/fstab integrity failure detected.",
        ),
        root_cause: Some(reasons.join("; ")),
        evidence,
        remediation_id: None,
        safe_autofix: false,
        manual_steps: vec![lang.pick(
            "`blaze-layout status` ve `findmnt` ile /var/log ve /var/lib/blaze baglantilarini onarin.",
            "Inspect `blaze-layout status` and `findmnt` to restore required persistent subvolume mounts.",
        )],
    }
}

pub(crate) fn check_stor_002(ctx: &DiagContext) -> CheckFinding {
    let lang = ctx.lang;
    let title = title_for(
        "STOR-002",
        lang,
        "Storage data and Btrfs metadata space reserves",
    );

    let mountinfo_raw = fs::read_to_string(ctx.resolve_mountinfo_path()).ok();
    let target_lookup = fs::canonicalize(&ctx.target_root).unwrap_or_else(|_| ctx.target_root.clone());
    let fstab_text = fs::read_to_string(ctx.target_root.join("etc/fstab")).unwrap_or_default();

    let btrfs_source = mountinfo_raw
        .as_deref()
        .and_then(|raw| parse_mountinfo(raw).ok())
        .and_then(|entries| {
            find_covering_mount(&entries, &target_lookup)
                .filter(|e| e.fstype == "btrfs")
                .map(|e| e.mount_source.clone())
        });

    if let Some(src) = btrfs_source {
        let uuid_hint = fstab_text.lines().find_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                return None;
            }
            let cols: Vec<&str> = trimmed.split_whitespace().collect();
            if cols.len() >= 2 && cols[1] == "/" {
                cols[0].strip_prefix("UUID=").map(str::to_owned)
            } else {
                None
            }
        });

        if let Ok(uuid) = resolve_btrfs_fsuuid(&src, uuid_hint.as_deref()) {
            if let Ok(snap) = read_btrfs_space_snapshot(&ctx.target_root, &uuid) {
                match evaluate_space_budget(
                    &snap,
                    0,
                    DEFAULT_MIN_DATA_HEADROOM_BYTES,
                    DEFAULT_MIN_METADATA_FREE_BYTES,
                ) {
                    Ok(rep) => {
                        return CheckFinding {
                            check_id: "STOR-002".into(),
                            category: DiagCategory::Storage,
                            severity: Severity::Ok,
                            title,
                            summary: lang.pick(
                                "Btrfs veri (>= 5 GiB) ve metadata (>= 256 MiB) bos alan rezervleri yeterli.",
                                "Btrfs data (>= 5 GiB) and metadata (>= 256 MiB) free space reserves are healthy.",
                            ),
                            root_cause: None,
                            evidence: vec![
                                format!("fsuuid={uuid}"),
                                format!("effective_data_free_mib={}", rep.effective_data_free_bytes / MIB),
                                format!(
                                    "effective_metadata_free_mib={}",
                                    rep.effective_metadata_free_bytes / MIB
                                ),
                            ],
                            remediation_id: None,
                            safe_autofix: false,
                            manual_steps: Vec::new(),
                        };
                    }
                    Err(err) => {
                        return CheckFinding {
                            check_id: "STOR-002".into(),
                            category: DiagCategory::Storage,
                            severity: Severity::Fail,
                            title,
                            summary: lang.pick(
                                "Btrfs veri veya metadata alan rezervi guvenlik esiginin altinda.",
                                "Btrfs data or metadata free space is below the safety reserve floor.",
                            ),
                            root_cause: Some(err.to_string()),
                            evidence: vec![
                                format!("fsuuid={uuid}"),
                                format!("statvfs_bavail_mib={}", snap.statvfs_bavail_bytes / MIB),
                            ],
                            remediation_id: None,
                            safe_autofix: false,
                            manual_steps: vec![lang.pick(
                                "Eski nesilleri `blaze-bootctl gc` ile temizleyin veya diskte yer acin.",
                                "Run `blaze-bootctl gc` or free disk space before the next update.",
                            )],
                        };
                    }
                }
            }
        }
    }

    match layout_bavail_bytes(&ctx.target_root) {
        Ok(bavail) => {
            let gib = bavail / GIB;
            let mib = bavail / MIB;
            let evidence = vec![
                format!("path={}", ctx.target_root.display()),
                format!("available_mib={mib}"),
                format!("floor_mib={}", DEFAULT_MIN_DATA_HEADROOM_BYTES / MIB),
            ];
            if bavail < DEFAULT_MIN_DATA_HEADROOM_BYTES {
                CheckFinding {
                    check_id: "STOR-002".into(),
                    category: DiagCategory::Storage,
                    severity: Severity::Fail,
                    title,
                    summary: lang.pick(
                        "Kok dosya sistemi bos alani 5 GiB guvenlik tabaninin altinda.",
                        "Root filesystem available space is below the 5 GiB safety floor.",
                    ),
                    root_cause: Some(format!("available={mib} MiB < required=5120 MiB")),
                    evidence,
                    remediation_id: None,
                    safe_autofix: false,
                    manual_steps: vec![lang.pick(
                        "`blaze-bootctl gc` veya onbellek temizligi ile en az 5 GiB alan acin.",
                        "Free at least 5 GiB via `blaze-bootctl gc` or package cache cleanup.",
                    )],
                }
            } else {
                CheckFinding {
                    check_id: "STOR-002".into(),
                    category: DiagCategory::Storage,
                    severity: Severity::Ok,
                    title,
                    summary: lang.pick(
                        "Depolama bos alani 5 GiB rezervin uzerinde.",
                        "Available storage space meets the 5 GiB reserve floor.",
                    ),
                    root_cause: None,
                    evidence: {
                        let mut ev = evidence;
                        ev.push(format!("available_gib={gib}"));
                        ev
                    },
                    remediation_id: None,
                    safe_autofix: false,
                    manual_steps: Vec::new(),
                }
            }
        }
        Err(err) => CheckFinding {
            check_id: "STOR-002".into(),
            category: DiagCategory::Storage,
            severity: Severity::Skip,
            title,
            summary: lang.pick(
                "Hedef kok dosya sistemi kapasitesi sorgulanamadi.",
                "Could not statvfs target root capacity.",
            ),
            root_cause: Some(err.to_string()),
            evidence: vec![format!("path={}", ctx.target_root.display())],
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        },
    }
}

fn find_clean_donor_readonly(
    ctx: &DiagContext,
    boot_root: &Path,
    skip_gen_id: &str,
    kver: &str,
    filename: &str,
    expected_sha: &str,
    is_vmlinuz: bool,
) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    let direct_boot = boot_root.join(filename);
    if direct_boot.is_file() {
        candidates.push(direct_boot);
    }
    if is_vmlinuz {
        candidates.push(ctx.target_root.join(format!("lib/modules/{kver}/vmlinuz")));
        candidates.push(ctx.target_root.join(format!("usr/lib/modules/{kver}/vmlinuz")));
    }
    let arch = archive_root(boot_root);
    if let Ok(rd) = fs::read_dir(&arch) {
        for entry in rd.flatten() {
            if entry.file_name().to_str() == Some(skip_gen_id) {
                continue;
            }
            candidates.push(entry.path().join(filename));
        }
    }
    candidates
        .into_iter()
        .find(|p| p.is_file() && sha256_file(p).ok().as_deref() == Some(expected_sha))
}

pub(crate) fn check_boot_001(ctx: &DiagContext) -> CheckFinding {
    let lang = ctx.lang;
    let title = title_for(
        "BOOT-001",
        lang,
        "Pinned kernel archive SHA-256 and inode parity",
    );
    let gen_root = ctx.resolve_gen_root();
    let boot_root = ctx.resolve_boot_root();

    if !gen_root.join("registry.json").exists() {
        return CheckFinding {
            check_id: "BOOT-001".into(),
            category: DiagCategory::Boot,
            severity: Severity::Info,
            title,
            summary: lang.pick(
                "Nesil defteri bulunmadigi icin arsivli cekirdek denetimi gerekli degil.",
                "No generation registry present; pinned kernel archive verification skipped.",
            ),
            root_cause: None,
            evidence: vec![format!("boot_root={}", boot_root.display())],
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    }

    let Ok((_index, manifests, _)) = load_registry_index_and_manifests(&gen_root) else {
        return CheckFinding {
            check_id: "BOOT-001".into(),
            category: DiagCategory::Boot,
            severity: Severity::Fail,
            title,
            summary: lang.pick(
                "Nesil defteri okunamadigi icin arsivlenmis cekirdekler dogrulanamadi.",
                "Cannot verify pinned kernel archives because generation registry failed to load.",
            ),
            root_cause: Some("registry load failed".into()),
            evidence: vec![format!("gen_root={}", gen_root.display())],
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    };

    let retained: Vec<&Manifest> = manifests
        .iter()
        .filter(|m| matches!(m.status, GenerationStatus::Good | GenerationStatus::Trial))
        .collect();

    if retained.is_empty() {
        return CheckFinding {
            check_id: "BOOT-001".into(),
            category: DiagCategory::Boot,
            severity: Severity::Info,
            title,
            summary: lang.pick(
                "Aktif GOOD veya TRIAL nesli bulunmuyor.",
                "No retained GOOD or TRIAL generations require pinned kernel verification.",
            ),
            root_cause: None,
            evidence: Vec::new(),
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    }

    let arch = archive_root(&boot_root);
    let mut corrupt_no_donor = Vec::new();
    let mut repairable_with_donor = Vec::new();
    let mut metadata_drift = Vec::new();
    let mut evidence = Vec::new();

    for m in retained {
        let gen_dir = arch.join(&m.id);
        let rec_path = gen_dir.join("artifacts.json");
        let entry_path = gen_dir.join("boot-entry.conf");
        if !rec_path.is_file() || !entry_path.is_file() {
            corrupt_no_donor.push(format!(
                "{}: missing artifacts.json or boot-entry.conf under {}",
                m.id,
                gen_dir.display()
            ));
            continue;
        }
        let Ok(raw) = fs::read(&rec_path) else {
            corrupt_no_donor.push(format!("{}: cannot read artifacts.json", m.id));
            continue;
        };
        let Ok(rec) = serde_json::from_slice::<ArtifactsRecord>(&raw) else {
            corrupt_no_donor.push(format!("{}: invalid artifacts.json JSON", m.id));
            continue;
        };

        for (file_rec, is_vmlinuz) in [(&rec.vmlinuz, true), (&rec.initramfs, false)] {
            let art_path = gen_dir.join(&file_rec.filename);
            match fs::symlink_metadata(&art_path) {
                Ok(meta) if meta.file_type().is_file() => match sha256_file(&art_path) {
                    Ok(actual_sha) if actual_sha == file_rec.sha256 => {
                        if meta.dev() != file_rec.dev
                            || meta.ino() != file_rec.ino
                            || meta.len() != file_rec.size
                        {
                            metadata_drift.push(format!(
                                "{}/{} inode/size drifted ({}:{} -> {}:{})",
                                m.id,
                                file_rec.filename,
                                file_rec.dev,
                                file_rec.ino,
                                meta.dev(),
                                meta.ino()
                            ));
                        } else {
                            evidence.push(format!("{}/{}=ok", m.id, file_rec.filename));
                        }
                    }
                    Ok(actual_sha) => {
                        if let Some(donor) = find_clean_donor_readonly(
                            ctx,
                            &boot_root,
                            &m.id,
                            &rec.kernel_version,
                            &file_rec.filename,
                            &file_rec.sha256,
                            is_vmlinuz,
                        ) {
                            repairable_with_donor.push(format!(
                                "{}/{} sha256 mismatch (got {}, donor={})",
                                m.id,
                                file_rec.filename,
                                actual_sha,
                                donor.display()
                            ));
                        } else {
                            corrupt_no_donor.push(format!(
                                "{}/{} sha256 mismatch and no clean donor matches {}",
                                m.id, file_rec.filename, file_rec.sha256
                            ));
                        }
                    }
                    Err(e) => {
                        corrupt_no_donor.push(format!("{}/{}: {e}", m.id, file_rec.filename));
                    }
                },
                _ => {
                    if let Some(donor) = find_clean_donor_readonly(
                        ctx,
                        &boot_root,
                        &m.id,
                        &rec.kernel_version,
                        &file_rec.filename,
                        &file_rec.sha256,
                        is_vmlinuz,
                    ) {
                        repairable_with_donor.push(format!(
                            "{}/{} missing, donor={}",
                            m.id,
                            file_rec.filename,
                            donor.display()
                        ));
                    } else {
                        corrupt_no_donor.push(format!(
                            "{}/{} missing and no clean donor found",
                            m.id, file_rec.filename
                        ));
                    }
                }
            }
        }
    }

    if !corrupt_no_donor.is_empty() {
        evidence.extend(corrupt_no_donor.clone());
        return CheckFinding {
            check_id: "BOOT-001".into(),
            category: DiagCategory::Boot,
            severity: Severity::Fail,
            title,
            summary: lang.pick(
                "Arsivlenmis cekirdek dosyalarinda temiz donor bulunmayan bozulma var.",
                "Pinned kernel artifacts failed verification and lack a matching clean donor.",
            ),
            root_cause: Some(corrupt_no_donor.join("; ")),
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: vec![lang.pick(
                "Cekirdek paketini `dnf5 reinstall kernel-core` ile yenileyip `blaze-kernel-pin` ile arsivleyin.",
                "Reinstall the affected kernel package and re-pin artifacts via `blaze-kernel-pin`.",
            )],
        };
    }

    if !repairable_with_donor.is_empty() {
        evidence.extend(repairable_with_donor.clone());
        return CheckFinding {
            check_id: "BOOT-001".into(),
            category: DiagCategory::Boot,
            severity: Severity::Fail,
            title,
            summary: lang.pick(
                "Arsivlenmis cekirdek dosyasi bozulmus ancak SHA-256 eslesen temiz donor ile onarilabilir.",
                "Pinned kernel artifact tampered/missing; SHA-256 verified clean donor is available.",
            ),
            root_cause: Some(repairable_with_donor.join("; ")),
            evidence,
            remediation_id: Some("fix.repair_pinned_boot_artifacts".into()),
            safe_autofix: true,
            manual_steps: vec![lang.pick(
                "Temiz kopyayla geri yuklemek icin `blaze-doctor fix BOOT-001` calistirin.",
                "Run `blaze-doctor fix BOOT-001` to restore pinned artifacts from the verified donor.",
            )],
        };
    }

    if !metadata_drift.is_empty() {
        evidence.extend(metadata_drift.clone());
        return CheckFinding {
            check_id: "BOOT-001".into(),
            category: DiagCategory::Boot,
            severity: Severity::Warn,
            title,
            summary: lang.pick(
                "Arsivlenmis cekirdek SHA-256 dogru ancak inode/metadata kaydi guncellenmeli.",
                "Pinned artifact SHA-256 matches, but recorded inode metadata drifted.",
            ),
            root_cause: Some(metadata_drift.join("; ")),
            evidence,
            remediation_id: Some("fix.repair_pinned_boot_artifacts".into()),
            safe_autofix: true,
            manual_steps: Vec::new(),
        };
    }

    CheckFinding {
        check_id: "BOOT-001".into(),
        category: DiagCategory::Boot,
        severity: Severity::Ok,
        title,
        summary: lang.pick(
            "Tum arsivlenmis cekirdek ve initramfs dosyalari SHA-256 ve inode bazinda dogrulandi.",
            "All retained pinned kernel and initramfs artifacts match expected SHA-256 and inode state.",
        ),
        root_cause: None,
        evidence,
        remediation_id: None,
        safe_autofix: false,
        manual_steps: Vec::new(),
    }
}

pub(crate) fn check_boot_002(ctx: &DiagContext) -> CheckFinding {
    let lang = ctx.lang;
    let title = title_for("BOOT-002", lang, "/boot BLS entry validity and 250 MiB space floor");
    let boot_root = ctx.resolve_boot_root();

    if !boot_root.is_dir() {
        return CheckFinding {
            check_id: "BOOT-002".into(),
            category: DiagCategory::Boot,
            severity: Severity::Skip,
            title,
            summary: lang.pick(
                "/boot dizini bulunamadi; kontroller atlandi.",
                "/boot directory not present; boot space and BLS checks skipped.",
            ),
            root_cause: None,
            evidence: vec![format!("boot_root={}", boot_root.display())],
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    }

    let mut bls_errors = Vec::new();
    let mut bls_checked = 0usize;
    let entries_dir = boot_root.join("loader/entries");
    if entries_dir.is_dir() {
        if let Ok(rd) = fs::read_dir(&entries_dir) {
            let mut paths: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("conf"))
                .collect();
            paths.sort();

            for path in paths {
                let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if fname.contains("rescue") {
                    continue;
                }
                let Ok(meta) = fs::symlink_metadata(&path) else {
                    continue;
                };
                if !meta.file_type().is_file() {
                    bls_errors.push(format!("{fname}: non-regular BLS entry"));
                    continue;
                }
                let Ok(content) = fs::read_to_string(&path) else {
                    bls_errors.push(format!("{fname}: unreadable"));
                    continue;
                };
                bls_checked += 1;
                let mut linux_val = None;
                let mut has_options = false;
                let mut initrd_tokens = Vec::new();
                for raw in content.lines() {
                    let trimmed = raw.trim();
                    if let Some(rest) = trimmed.strip_prefix("linux") {
                        if rest.chars().next().is_some_and(char::is_whitespace) {
                            linux_val = Some(rest.trim().to_owned());
                        }
                    } else if trimmed.starts_with("options")
                        && trimmed["options".len()..].chars().next().is_some_and(char::is_whitespace)
                    {
                        has_options = true;
                    } else if let Some(rest) = trimmed.strip_prefix("initrd") {
                        if rest.chars().next().is_some_and(char::is_whitespace) {
                            initrd_tokens.extend(rest.split_whitespace().map(str::to_owned));
                        }
                    }
                }
                let resolve_boot_rel = |val: &str| -> PathBuf {
                    let rel = val.trim_start_matches('/');
                    let stripped = rel.strip_prefix("boot/").unwrap_or(rel);
                    boot_root.join(stripped)
                };
                match linux_val {
                    Some(v) if !v.is_empty() => {
                        let target = resolve_boot_rel(&v);
                        if !target.is_file() {
                            bls_errors.push(format!("{fname}: missing linux target {}", target.display()));
                        }
                    }
                    _ => bls_errors.push(format!("{fname}: missing `linux` key")),
                }
                if !has_options {
                    bls_errors.push(format!("{fname}: missing `options` key"));
                }
                for tok in initrd_tokens {
                    let target = resolve_boot_rel(&tok);
                    if !target.is_file() {
                        bls_errors.push(format!("{fname}: missing initrd target {}", target.display()));
                    }
                }
            }
        }
    }

    let bavail = boot_bavail_bytes(&boot_root).ok();
    let est_new = estimate_new_kernel_bytes(&boot_root);
    let mut evidence = vec![
        format!("boot_root={}", boot_root.display()),
        format!("bls_entries_checked={bls_checked}"),
        format!("estimated_next_kernel_mib={}", est_new / MIB),
        format!("floor_mib={}", DEFAULT_BOOT_FLOOR_BYTES / MIB),
    ];
    if let Some(b) = bavail {
        evidence.push(format!("available_mib={}", b / MIB));
    }

    if !bls_errors.is_empty() {
        evidence.extend(bls_errors.clone());
        return CheckFinding {
            check_id: "BOOT-002".into(),
            category: DiagCategory::Boot,
            severity: Severity::Fail,
            title,
            summary: lang.pick(
                "/boot/loader/entries icinde eksik dosya isaret eden kirik BLS girdileri var.",
                "Invalid or broken BLS entries referencing missing targets under /boot.",
            ),
            root_cause: Some(bls_errors.join("; ")),
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: vec![lang.pick(
                "`blaze-bootctl sync-boot-entries` veya `kernel-install` ile bozuk BLS girdilerini yenileyin.",
                "Regenerate snapshot BLS entries via `blaze-bootctl sync-boot-entries` or check `/boot` files.",
            )],
        };
    }

    if let Some(b) = bavail {
        if b < DEFAULT_BOOT_FLOOR_BYTES {
            return CheckFinding {
                check_id: "BOOT-002".into(),
                category: DiagCategory::Boot,
                severity: Severity::Fail,
                title,
                summary: lang.pick(
                    "/boot bos alani 250 MiB guvenlik tabaninin altinda.",
                    "/boot available space is below the 250 MiB safety floor.",
                ),
                root_cause: Some(format!("available={} MiB < 250 MiB", b / MIB)),
                evidence,
                remediation_id: None,
                safe_autofix: false,
                manual_steps: vec![lang.pick(
                    "`blaze-bootctl gc` ile eski arsivleri temizleyin.",
                    "Reclaim `/boot` space with `blaze-bootctl gc`.",
                )],
            };
        }
        if evaluate_boot_budget(&boot_root, b, DEFAULT_BOOT_FLOOR_BYTES, est_new).is_err() {
            return CheckFinding {
                check_id: "BOOT-002".into(),
                category: DiagCategory::Boot,
                severity: Severity::Warn,
                title,
                summary: lang.pick(
                    "/boot 250 MiB tabanini koruyor ancak bir sonraki cekirdek guncellemesi icin alan yetersiz.",
                    "/boot meets the 250 MiB floor, but headroom for the next kernel upgrade is tight.",
                ),
                root_cause: Some(format!(
                    "available={} MiB < required_for_upgrade={} MiB",
                    b / MIB,
                    (DEFAULT_BOOT_FLOOR_BYTES + est_new).div_ceil(MIB)
                )),
                evidence,
                remediation_id: None,
                safe_autofix: false,
                manual_steps: vec![lang.pick(
                    "Guncelleme oncesi `blaze-bootctl gc` calistirmaniz onerilir.",
                    "Run `blaze-bootctl gc` before the next kernel update.",
                )],
            };
        }
    }

    CheckFinding {
        check_id: "BOOT-002".into(),
        category: DiagCategory::Boot,
        severity: Severity::Ok,
        title,
        summary: lang.pick(
            "/boot BLS girdileri gecerli ve 250 MiB + cekirdek butcesi saglaniyor.",
            "/boot BLS entries are valid and 250 MiB + next-kernel budget is satisfied.",
        ),
        root_cause: None,
        evidence,
        remediation_id: None,
        safe_autofix: false,
        manual_steps: Vec::new(),
    }
}

fn find_built_module_readonly(target_root: &Path, kver: &str, kmod: &str) -> Option<PathBuf> {
    let prefix = if kmod.eq_ignore_ascii_case("nvidia") {
        "nvidia.ko".to_owned()
    } else if kmod.eq_ignore_ascii_case("VirtualBox") {
        "vboxdrv.ko".to_owned()
    } else {
        format!("{}.ko", kmod.to_ascii_lowercase())
    };
    for mod_base in [
        target_root.join(format!("lib/modules/{kver}")),
        target_root.join(format!("usr/lib/modules/{kver}")),
    ] {
        if !mod_base.is_dir() {
            continue;
        }
        for entry in WalkDir::new(&mod_base).follow_links(false).into_iter().flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            let Some(name) = entry.file_name().to_str() else {
                continue;
            };
            if name == prefix || name.starts_with(&format!("{prefix}.")) {
                return Some(entry.path().to_path_buf());
            }
        }
    }
    None
}

fn detect_secure_boot_readonly(efivars_dir: &Path) -> Option<bool> {
    let sb_var = efivars_dir.join("SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c");
    let raw = fs::read(sb_var).ok()?;
    if raw.len() < 5 {
        return None;
    }
    if raw[4] != 1 {
        return Some(false);
    }
    // Respect MokSBStateRT==1 (shim validation disabled by user).
    let mok_sb = efivars_dir.join("MokSBStateRT-605dab50-e046-4300-abb6-3dd810dd8b23");
    if let Ok(mraw) = fs::read(mok_sb) {
        if mraw.len() >= 5 && mraw[4] == 1 {
            return Some(false);
        }
    }
    Some(true)
}

pub(crate) fn check_drv_001(ctx: &DiagContext) -> CheckFinding {
    let lang = ctx.lang;
    let title = title_for(
        "DRV-001",
        lang,
        "Critical akmods kernel modules and Secure Boot MOK state",
    );

    let alert_path = ctx.resolve_blaze_state_dir().join("driver-gate-alert.json");
    let installed_akmods = discover_installed_akmods(&ctx.target_root);
    let mut critical: BTreeSet<String> = discover_critical_akmod_configs(&ctx.target_root)
        .into_iter()
        .collect();
    let nvidia_gpu = has_nvidia_pci_device(&ctx.pci_devices_dir);
    if nvidia_gpu && installed_akmods.iter().any(|k| k.eq_ignore_ascii_case("nvidia")) {
        critical.insert("nvidia".into());
    }
    for k in &installed_akmods {
        if k.eq_ignore_ascii_case("zfs") {
            critical.insert(k.clone());
        }
    }

    let target_kernel = ctx.resolve_running_kernel().or_else(|| {
        for base in [
            ctx.target_root.join("usr/lib/modules"),
            ctx.target_root.join("lib/modules"),
        ] {
            if let Ok(rd) = fs::read_dir(&base) {
                let mut vers: Vec<String> = rd
                    .flatten()
                    .filter(|e| e.path().is_dir())
                    .filter_map(|e| e.file_name().to_str().map(str::to_owned))
                    .collect();
                vers.sort();
                if let Some(last) = vers.pop() {
                    return Some(last);
                }
            }
        }
        None
    });

    let mut evidence = vec![
        format!("nvidia_pci_present={nvidia_gpu}"),
        format!("installed_akmods={}", installed_akmods.join(",")),
        format!(
            "critical_akmods={}",
            critical.iter().cloned().collect::<Vec<_>>().join(",")
        ),
    ];
    if let Some(ref kv) = target_kernel {
        evidence.push(format!("checked_kernel={kv}"));
    }

    let mut failures = Vec::new();
    if alert_path.is_file() {
        let preview = fs::read_to_string(&alert_path)
            .unwrap_or_else(|_| "driver-gate alert recorded".into());
        failures.push(format!(
            "driver-gate alert file present ({}): {}",
            alert_path.display(),
            preview.lines().take(3).collect::<Vec<_>>().join(" ")
        ));
    }

    if let Some(ref kver) = target_kernel {
        for kmod in &critical {
            match find_built_module_readonly(&ctx.target_root, kver, kmod) {
                Some(p) => evidence.push(format!("module_{kmod}={}", p.display())),
                None => failures.push(format!(
                    "critical kmod '{kmod}' missing compiled module under kernel '{kver}'"
                )),
            }
        }
    }

    if !critical.is_empty() && detect_secure_boot_readonly(&ctx.efivars_dir) == Some(true) {
        evidence.push("secure_boot=enabled".into());
        let cert = [
            ctx.target_root.join("etc/pki/akmods/certs/public_key.der"),
            ctx.target_root.join("etc/pki/akmods/certs/public_key.pem"),
        ]
        .into_iter()
        .find(|p| p.is_file());
        match cert {
            None => failures.push(
                "Secure Boot enabled with critical akmods, but akmods MOK public key is missing"
                    .into(),
            ),
            Some(cert_path) => {
                let cert_str = cert_path.to_string_lossy().into_owned();
                if let Ok(out) = ctx.runner.run("mokutil", &["--test-key", &cert_str]) {
                    let combined = format!("{}\n{}", out.stdout, out.stderr);
                    if combined.contains("not enrolled") || !combined.contains("enrolled") {
                        failures.push(format!(
                            "Secure Boot enabled and akmods MOK key {} is not enrolled",
                            cert_path.display()
                        ));
                    } else {
                        evidence.push("mok_key=enrolled".into());
                    }
                }
            }
        }
    }

    if !failures.is_empty() {
        evidence.extend(failures.clone());
        return CheckFinding {
            check_id: "DRV-001".into(),
            category: DiagCategory::Drivers,
            severity: Severity::Fail,
            title,
            summary: lang.pick(
                "Kritik akmods cekirdek modulu eksik veya Secure Boot MOK anahtari yuklu degil.",
                "Missing critical akmods kernel module or unenrolled Secure Boot MOK key.",
            ),
            root_cause: Some(failures.join("; ")),
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: vec![lang.pick(
                "`blaze-kernel-pin driver-gate --kernel <kver>` veya `akmods --kernels <kver>` ile surucuyu derleyin.",
                "Inspect and rebuild with `blaze-kernel-pin driver-gate --kernel <kver>` or `mokutil --import`.",
            )],
        };
    }

    if critical.is_empty() && installed_akmods.is_empty() {
        return CheckFinding {
            check_id: "DRV-001".into(),
            category: DiagCategory::Drivers,
            severity: Severity::Ok,
            title,
            summary: lang.pick(
                "Ek kritik akmods surucu bagimliligi tespit edilmedi.",
                "No failing or missing critical akmods drivers detected.",
            ),
            root_cause: None,
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    }

    CheckFinding {
        check_id: "DRV-001".into(),
        category: DiagCategory::Drivers,
        severity: Severity::Ok,
        title,
        summary: lang.pick(
            "Tum kritik akmods modulleri hedef cekirdek icin mevcut ve dogrulandi.",
            "All critical akmods kernel modules are built and verified for target kernel.",
        ),
        root_cause: None,
        evidence,
        remediation_id: None,
        safe_autofix: false,
        manual_steps: Vec::new(),
    }
}

pub(crate) fn check_bldr_001(ctx: &DiagContext) -> CheckFinding {
    let lang = ctx.lang;
    let title = title_for(
        "BLDR-001",
        lang,
        "GRUB / Limine consistency and fallback script hygiene",
    );
    let boot_opts = ctx.boot_state_options();
    let boot_root = ctx.resolve_boot_root();
    let esp_root = ctx.resolve_esp_root();
    let adapter = boot_opts.composite_adapter();

    let adapter_state = match load_boot_adapter_state_readonly(&boot_root) {
        Ok(s) => s,
        Err(err) => {
            return CheckFinding {
                check_id: "BLDR-001".into(),
                category: DiagCategory::Bootloader,
                severity: Severity::Fail,
                title,
                summary: lang.pick(
                    "Onyukleyici durum dosyasi (boot-state.json / grubenv) okunamadi veya bozuk.",
                    "Bootloader state (boot-state.json / grubenv) is unreadable or corrupt.",
                ),
                root_cause: Some(err.to_string()),
                evidence: vec![format!("boot_root={}", boot_root.display())],
                remediation_id: None,
                safe_autofix: false,
                manual_steps: vec![lang.pick(
                    "`blaze-bootctl status` ile onyukleyici durumunu inceleyin.",
                    "Inspect bootloader state with `blaze-bootctl status`.",
                )],
            };
        }
    };

    let grub_info = inspect_grub_support(&ctx.target_root, &boot_root, None).ok();
    let limine_info = inspect_limine_support(&ctx.target_root, &boot_root, &esp_root).ok();

    let mut evidence = vec![
        format!("adapter_kind={:?}", adapter.kind()),
        format!("blaze_txn={}", adapter_state.blaze_txn.as_str()),
        format!("boot_tries={}", adapter_state.boot_tries),
        format!("bere_escalation={}", adapter_state.bere_escalation),
    ];

    let mut hard_failures = Vec::new();
    let grubenv_path = boot_root.join("grub2/grubenv");
    if grubenv_path.is_file() {
        match fs::read(&grubenv_path).map_err(|e| e.to_string()).and_then(|bytes| {
            parse_grubenv_block(&bytes).map_err(|e| e.to_string())
        }) {
            Ok(_) => evidence.push("grubenv=valid_1024b".into()),
            Err(err) => hard_failures.push(format!("grubenv integrity error: {err}")),
        }
    }
    if adapter_state.bere_escalation {
        hard_failures.push("bere_escalation=true (T9 boot loop guard triggered)".into());
    }

    if matches!(adapter.kind(), BootloaderKind::LimineDegraded) {
        evidence.push(lang.pick(LIMINE_DEGRADED_NOTICE_TR, LIMINE_DEGRADED_NOTICE_EN));
        if let Some(ref li) = limine_info {
            if !li.limine_conf_present {
                hard_failures.push("Limine adapter selected but limine.conf is missing".into());
            }
        }
    }

    if !hard_failures.is_empty() {
        evidence.extend(hard_failures.clone());
        return CheckFinding {
            check_id: "BLDR-001".into(),
            category: DiagCategory::Bootloader,
            severity: Severity::Fail,
            title,
            summary: lang.pick(
                "GRUB grubenv butunlugu, Limine yapilandirmasi veya BERE eskalasyon alarmi tespit edildi.",
                "Bootloader grubenv integrity, Limine config, or BERE escalation failure detected.",
            ),
            root_cause: Some(hard_failures.join("; ")),
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: vec![lang.pick(
                "`blaze-bootctl status` calistirin; grubenv bozuksa `blaze-bootctl grub-sync` ile onarin.",
                "Run `blaze-bootctl status`; repair grubenv/sync with `blaze-bootctl grub-sync` or `limine-sync`.",
            )],
        };
    }

    let mut fixable_warnings = Vec::new();
    let hook_09_berp = ctx.target_root.join("etc/grub.d/09_berp");
    if let Some(ref gi) = grub_info {
        if !gi.fallback_counting_neutralized && hook_09_berp.is_file() {
            fixable_warnings.push(
                "etc/grub.d/08_fallback_counting is executable while 09_berp is active".into(),
            );
        }
    }

    let gen_root = ctx.resolve_gen_root();
    if gen_root.join("registry.json").exists() {
        if let Ok((_idx, manifests, _)) = load_registry_index_and_manifests(&gen_root) {
            let entries_dir = boot_root.join("loader/entries");
            let existing_entries: Vec<String> = fs::read_dir(&entries_dir)
                .ok()
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| e.file_name().to_str().map(str::to_owned))
                .collect();
            for m in manifests.iter().filter(|m| m.status == GenerationStatus::Good) {
                let short = short_snapshot_name(&m.root_snapshot);
                let expected_suffix = format!("blaze-snap-{}.conf", short);
                let expected_id_suffix = format!("blaze-snap-{}.conf", m.id);
                if !existing_entries.is_empty()
                    && !existing_entries
                        .iter()
                        .any(|n| n.ends_with(&expected_suffix) || n.ends_with(&expected_id_suffix))
                {
                    fixable_warnings.push(format!(
                        "missing snapshot BLS entry for GOOD generation '{}'",
                        m.id
                    ));
                }
            }
        }
    }

    if !fixable_warnings.is_empty() {
        evidence.extend(fixable_warnings.clone());
        return CheckFinding {
            check_id: "BLDR-001".into(),
            category: DiagCategory::Bootloader,
            severity: Severity::Warn,
            title,
            summary: lang.pick(
                "Onyukleyici kanca izinleri veya snapshot BLS girdileri guncellenmeli.",
                "Bootloader fallback hook permissions or snapshot BLS entries need synchronization.",
            ),
            root_cause: Some(fixable_warnings.join("; ")),
            evidence,
            remediation_id: Some("fix.sync_bootloader_state".into()),
            safe_autofix: true,
            manual_steps: vec![lang.pick(
                "Guvenli duzeltme icin `blaze-doctor fix BLDR-001` calistirin.",
                "Run `blaze-doctor fix BLDR-001` to neutralize 08_fallback_counting and sync BLS entries.",
            )],
        };
    }

    CheckFinding {
        check_id: "BLDR-001".into(),
        category: DiagCategory::Bootloader,
        severity: Severity::Ok,
        title,
        summary: lang.pick(
            "Onyukleyici durumu, 1024 bayt grubenv/Limine ve kanca hijyeni dogrulandi.",
            "Bootloader state, grubenv/Limine integrity, and fallback script hygiene verified.",
        ),
        root_cause: None,
        evidence,
        remediation_id: None,
        safe_autofix: false,
        manual_steps: Vec::new(),
    }
}

pub(crate) fn check_svc_001(ctx: &DiagContext) -> CheckFinding {
    let lang = ctx.lang;
    let title = title_for("SVC-001", lang, "Failed systemd system units");

    let has_systemd_runtime = Path::new("/run/systemd/system").is_dir();
    if !is_live_root(&ctx.target_root) {
        return CheckFinding {
            check_id: "SVC-001".into(),
            category: DiagCategory::Services,
            severity: Severity::Skip,
            title,
            summary: lang.pick(
                "Cevrimdisi `--target-root` modunda canli systemd birimleri atlandi.",
                "Skipped live systemd unit query in offline --target-root mode.",
            ),
            root_cause: None,
            evidence: vec![format!("target_root={}", ctx.target_root.display())],
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    }

    if !has_systemd_runtime {
        // Still allow explicit mock runner in tests if systemctl is provided and returns cleanly,
        // otherwise report Skip when PID 1 is not systemd (e.g. inside container).
        match ctx
            .runner
            .run("systemctl", &["--failed", "--no-legend", "--no-pager", "--plain"])
        {
            Ok(out) if out.status_code == 0 => {
                return evaluate_systemctl_failed_output(lang, title, &out.stdout);
            }
            _ => {
                return CheckFinding {
                    check_id: "SVC-001".into(),
                    category: DiagCategory::Services,
                    severity: Severity::Skip,
                    title,
                    summary: lang.pick(
                        "Konteyner veya systemd olmayan ortamda aktif birim taramasi atlandi.",
                        "Active systemd manager not detected (/run/systemd/system absent); skipped.",
                    ),
                    root_cause: None,
                    evidence: vec!["systemd_runtime=false".into()],
                    remediation_id: None,
                    safe_autofix: false,
                    manual_steps: Vec::new(),
                };
            }
        }
    }

    match ctx
        .runner
        .run("systemctl", &["--failed", "--no-legend", "--no-pager", "--plain"])
    {
        Ok(out) if out.status_code == 0 => evaluate_systemctl_failed_output(lang, title, &out.stdout),
        Ok(out) => CheckFinding {
            check_id: "SVC-001".into(),
            category: DiagCategory::Services,
            severity: Severity::Warn,
            title,
            summary: lang.pick(
                "`systemctl --failed` sorgusu hata kodu dondurdu.",
                "`systemctl --failed` exited with non-zero status.",
            ),
            root_cause: Some(out.stderr.trim().to_owned()),
            evidence: vec![format!("status_code={}", out.status_code)],
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        },
        Err(err) => CheckFinding {
            check_id: "SVC-001".into(),
            category: DiagCategory::Services,
            severity: Severity::Skip,
            title,
            summary: lang.pick(
                "`systemctl` calistirilamadi; denetim atlandi.",
                "Could not invoke `systemctl`; service unit check skipped.",
            ),
            root_cause: Some(err.to_string()),
            evidence: Vec::new(),
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        },
    }
}

fn evaluate_systemctl_failed_output(lang: Lang, title: String, stdout: &str) -> CheckFinding {
    let failed_lines: Vec<String> = stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect();
    if failed_lines.is_empty() {
        return CheckFinding {
            check_id: "SVC-001".into(),
            category: DiagCategory::Services,
            severity: Severity::Ok,
            title,
            summary: lang.pick(
                "Basarisiz systemd sistem birimi bulunmuyor.",
                "Zero failed systemd system units detected.",
            ),
            root_cause: None,
            evidence: vec!["failed_units=0".into()],
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    }

    let unit_names: Vec<String> = failed_lines
        .iter()
        .filter_map(|l| l.split_whitespace().next())
        .map(str::to_owned)
        .collect();
    let has_critical = unit_names
        .iter()
        .any(|u| CRITICAL_SYSTEMD_UNITS.iter().any(|c| c == u));
    let severity = if has_critical {
        Severity::Fail
    } else {
        Severity::Warn
    };

    CheckFinding {
        check_id: "SVC-001".into(),
        category: DiagCategory::Services,
        severity,
        title,
        summary: lang.pick(
            "Basarisiz durumda systemd sistem birimleri tespit edildi.",
            "Failed systemd system units detected.",
        ),
        root_cause: Some(format!("failed units: {}", unit_names.join(", "))),
        evidence: failed_lines,
        remediation_id: None,
        safe_autofix: false,
        manual_steps: vec![lang.pick(
            "`systemctl status <birim>` ve `journalctl -u <birim> -b` ciktilarini kontrol edin.",
            "Inspect `systemctl status <unit>` and `journalctl -u <unit> -b`.",
        )],
    }
}

pub(crate) fn check_svc_002(ctx: &DiagContext) -> CheckFinding {
    let lang = ctx.lang;
    let title = title_for("SVC-002", lang, "Tier 1 System Health required gate");
    let usr_dir = ctx.target_root.join("usr/lib/blaze/health-check");
    let etc_dir = ctx.target_root.join("etc/blaze/health-check");

    let discovered = match discover_tier_scripts(&usr_dir, &etc_dir, "required.d") {
        Ok(d) => d,
        Err(err) => {
            return CheckFinding {
                check_id: "SVC-002".into(),
                category: DiagCategory::Services,
                severity: Severity::Fail,
                title,
                summary: lang.pick(
                    "Tier 1 saglik betikleri kesfedilemedi.",
                    "Failed to discover Tier 1 required health-check scripts.",
                ),
                root_cause: Some(err.to_string()),
                evidence: Vec::new(),
                remediation_id: None,
                safe_autofix: false,
                manual_steps: Vec::new(),
            };
        }
    };

    if discovered.is_empty() {
        return CheckFinding {
            check_id: "SVC-002".into(),
            category: DiagCategory::Services,
            severity: Severity::Info,
            title,
            summary: lang.pick(
                "Tanimli Tier 1 required.d saglik betigi bulunamadi.",
                "No Tier 1 required.d health-check scripts found under target root.",
            ),
            root_cause: None,
            evidence: vec![format!("usr_dir={}", usr_dir.display())],
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    }

    let can_execute_live = (is_live_root(&ctx.target_root) && Path::new("/run/systemd/system").is_dir())
        || ctx.execute_offline_health_scripts;

    if can_execute_live {
        let mut h_opts = HealthRunOptions::default();
        h_opts.run_wanted = false;
        h_opts.persist_report = false;
        h_opts.required_timeout_secs = 15;
        let boot_opts = ctx.boot_state_options();
        match execute_health_checks(&boot_opts, &h_opts, None) {
            Ok(report) => {
                let mut evidence: Vec<String> = report
                    .checks
                    .iter()
                    .map(|c| {
                        format!(
                            "{}={:?} ({}ms)",
                            c.name, c.status, c.duration_ms
                        )
                    })
                    .collect();
                if report.required_passed {
                    return CheckFinding {
                        check_id: "SVC-002".into(),
                        category: DiagCategory::Services,
                        severity: Severity::Ok,
                        title,
                        summary: lang.pick(
                            "Tum zorunlu Tier 1 System Health betikleri gecti.",
                            "All Tier 1 System Health required scripts passed.",
                        ),
                        root_cause: None,
                        evidence,
                        remediation_id: None,
                        safe_autofix: false,
                        manual_steps: Vec::new(),
                    };
                }
                for item in &report.checks {
                    if matches!(item.status, HealthCheckStatus::Failed | HealthCheckStatus::TimedOut)
                        && item.tier == HealthTier::Required
                        && !item.output.trim().is_empty()
                    {
                        evidence.push(format!("{} output: {}", item.name, item.output.trim()));
                    }
                }
                return CheckFinding {
                    check_id: "SVC-002".into(),
                    category: DiagCategory::Services,
                    severity: Severity::Fail,
                    title,
                    summary: lang.pick(
                        "En az bir zorunlu Tier 1 System Health kontrolu basarisiz oldu.",
                        "One or more Tier 1 System Health required scripts failed.",
                    ),
                    root_cause: Some(format!(
                        "failed_required: {}",
                        report.failed_required.join(", ")
                    )),
                    evidence,
                    remediation_id: None,
                    safe_autofix: false,
                    manual_steps: vec![lang.pick(
                        "`/usr/libexec/blazeos-system-health --required-only --dry-run` ile detaylari inceleyin.",
                        "Inspect details with `/usr/libexec/blazeos-system-health --required-only --dry-run`.",
                    )],
                };
            }
            Err(err) => {
                return CheckFinding {
                    check_id: "SVC-002".into(),
                    category: DiagCategory::Services,
                    severity: Severity::Fail,
                    title,
                    summary: lang.pick(
                        "Tier 1 saglik kapisi calistirilamadi.",
                        "Failed executing Tier 1 System Health checks.",
                    ),
                    root_cause: Some(err.to_string()),
                    evidence: Vec::new(),
                    remediation_id: None,
                    safe_autofix: false,
                    manual_steps: Vec::new(),
                };
            }
        }
    }

    let mut non_exec = Vec::new();
    let mut evidence = Vec::new();
    for (name, path) in &discovered {
        let mode = fs::metadata(path).map(|m| m.permissions().mode()).unwrap_or(0);
        if (mode & 0o111) == 0 {
            non_exec.push(format!("{name} ({})", path.display()));
        } else {
            evidence.push(format!("{name}=executable"));
        }
    }
    if !non_exec.is_empty() {
        evidence.extend(non_exec.clone());
        return CheckFinding {
            check_id: "SVC-002".into(),
            category: DiagCategory::Services,
            severity: Severity::Warn,
            title,
            summary: lang.pick(
                "Calistirilabilir olmayan Tier 1 saglik kapisi betikleri tespit edildi.",
                "Discovered Tier 1 required health-check scripts without executable permission.",
            ),
            root_cause: Some(non_exec.join("; ")),
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    }

    CheckFinding {
        check_id: "SVC-002".into(),
        category: DiagCategory::Services,
        severity: Severity::Info,
        title,
        summary: lang.pick(
            "Offline/konteyner modunda required.d betikleri mevcut ve calistirilabilir gorunuyor.",
            "Required Tier 1 health-check scripts verified executable (runtime execution skipped offline).",
        ),
        root_cause: None,
        evidence,
        remediation_id: None,
        safe_autofix: false,
        manual_steps: Vec::new(),
    }
}

pub(crate) fn check_pkg_001(ctx: &DiagContext) -> CheckFinding {
    let lang = ctx.lang;
    let title = title_for("PKG-001", lang, "First-party critical package rpm -V integrity");

    let live = is_live_root(&ctx.target_root);
    let has_rpmdb = live
        || ctx.target_root.join("usr/lib/sysimage/rpm").is_dir()
        || ctx.target_root.join("var/lib/rpm").is_dir();

    if !has_rpmdb {
        return CheckFinding {
            check_id: "PKG-001".into(),
            category: DiagCategory::Packages,
            severity: Severity::Skip,
            title,
            summary: lang.pick(
                "Hedef kokte RPM veritabani yok; `rpm -V` denetimi atlandi.",
                "No RPM database under target root; `rpm -V` package check skipped.",
            ),
            root_cause: None,
            evidence: vec![format!("target_root={}", ctx.target_root.display())],
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    }

    let root_str = ctx.target_root.to_string_lossy().into_owned();
    let mut installed = Vec::new();
    for pkg in CRITICAL_RPMS {
        let res = if live {
            ctx.runner.run("rpm", &["-q", pkg])
        } else {
            ctx.runner.run("rpm", &["--root", &root_str, "-q", pkg])
        };
        if let Ok(out) = res {
            if out.status_code == 0 {
                installed.push(*pkg);
            }
        }
    }

    if installed.is_empty() {
        return CheckFinding {
            check_id: "PKG-001".into(),
            category: DiagCategory::Packages,
            severity: Severity::Info,
            title,
            summary: lang.pick(
                "Kurulu birinci taraf BlazeOS kritik paketi saptanmadi.",
                "No installed BlazeOS first-party packages matched for verification.",
            ),
            root_cause: None,
            evidence: Vec::new(),
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    }

    let is_live_iso = ctx.target_root.join("run/initramfs/live").exists()
        || Path::new("/run/initramfs/live").exists()
        || fs::read_to_string(ctx.target_root.join("proc/cmdline"))
            .map(|c| c.contains("rd.live.image"))
            .unwrap_or(false);

    let mut binary_drift = Vec::new();
    let mut config_drift = Vec::new();
    let mut evidence = vec![format!("checked_packages={}", installed.join(","))];

    for pkg in &installed {
        let res = if live {
            ctx.runner.run("rpm", &["-V", pkg])
        } else {
            ctx.runner.run("rpm", &["--root", &root_str, "-V", pkg])
        };
        let Ok(out) = res else {
            continue;
        };
        if out.status_code == 0 && out.stdout.trim().is_empty() {
            continue;
        }
        for line in out.stdout.lines().map(str::trim).filter(|l| !l.is_empty()) {
            // Standard `rpm -V` line format: `<flags_9>  [c|d|g|l|r] <path>` or `missing     <path>`.
            let cols: Vec<&str> = line.split_whitespace().collect();
            let flags = cols.first().copied().unwrap_or("");
            let is_config_marker = cols.get(1).copied() == Some("c");
            let file_path = cols.last().copied().unwrap_or("");
            let is_postinstall_removed_liveinst = !is_live_iso
                && *pkg == "solarui-config"
                && flags == "missing"
                && matches!(
                    file_path,
                    "/etc/skel/Desktop/liveinst.desktop"
                        | "/usr/share/applications/liveinst.desktop"
                        | "/etc/systemd/system/multi-user.target.wants/blazeos-postinstall.service"
                );
            if is_postinstall_removed_liveinst {
                evidence.push(format!("postinstall_cleaned={file_path}"));
                continue;
            }
            if is_config_marker {
                config_drift.push(format!("{pkg}: {line}"));
            } else if flags.contains('?') && flags.contains("missing") {
                binary_drift.push(format!("{pkg}: {line}"));
            } else {
                binary_drift.push(format!("{pkg}: {line}"));
            }
        }
    }

    if !binary_drift.is_empty() {
        evidence.extend(binary_drift.clone());
        return CheckFinding {
            check_id: "PKG-001".into(),
            category: DiagCategory::Packages,
            severity: Severity::Fail,
            title,
            summary: lang.pick(
                "Kritik birinci taraf paketlerde `%config` disi dosya/ikili sapmasi tespit edildi.",
                "Non-config package binary/unit drift detected by `rpm -V`.",
            ),
            root_cause: Some(format!("{} drifted file(s)", binary_drift.len())),
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: vec![lang.pick(
                "Sapma gosteren paketleri `dnf5 reinstall <paket>` ile onarin.",
                "Restore altered package files via `dnf5 reinstall <package>`.",
            )],
        };
    }

    if !config_drift.is_empty() {
        evidence.extend(config_drift);
        return CheckFinding {
            check_id: "PKG-001".into(),
            category: DiagCategory::Packages,
            severity: Severity::Info,
            title,
            summary: lang.pick(
                "Ikili paket dosyalari temiz; yalnizca `%config` yapilandirmalarinda yerel ozellestirme goruldu.",
                "Package binaries verified cleanly; only `%config` files show local overrides.",
            ),
            root_cause: None,
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    }

    CheckFinding {
        check_id: "PKG-001".into(),
        category: DiagCategory::Packages,
        severity: Severity::Ok,
        title,
        summary: lang.pick(
            "Tum birinci taraf kritik paketler `rpm -V` dogrulamasindan temiz gecti.",
            "All checked first-party packages passed `rpm -V` cleanly.",
        ),
        root_cause: None,
        evidence,
        remediation_id: None,
        safe_autofix: false,
        manual_steps: Vec::new(),
    }
}

pub(crate) fn check_pkg_002(ctx: &DiagContext) -> CheckFinding {
    let lang = ctx.lang;
    let title = title_for(
        "PKG-002",
        lang,
        "Stale or dangling DNF5 offline /system-update symlink",
    );

    let sys_update = ctx.target_root.join("system-update");
    let dnf5_state = ctx
        .target_root
        .join("usr/lib/sysimage/libdnf5/offline/offline-transaction-state.toml");
    let dnf4_state = ctx.target_root.join("var/lib/dnf/system-upgrade.json");

    let Ok(meta) = fs::symlink_metadata(&sys_update) else {
        return CheckFinding {
            check_id: "PKG-002".into(),
            category: DiagCategory::Packages,
            severity: Severity::Ok,
            title,
            summary: lang.pick(
                "Yarim kalmis veya asili `/system-update` baglantisi bulunmuyor.",
                "No pending or dangling `/system-update` symlink present.",
            ),
            root_cause: None,
            evidence: vec!["system_update=absent".into()],
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    };

    let target_exists = sys_update.exists();
    let link_target = if meta.file_type().is_symlink() {
        fs::read_link(&sys_update)
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "<unreadable>".into())
    } else {
        "<non-symlink>".into()
    };
    let has_valid_offline_state = dnf5_state.is_file() || dnf4_state.is_file();

    let evidence = vec![
        format!("system_update={}", sys_update.display()),
        format!("is_symlink={}", meta.file_type().is_symlink()),
        format!("link_target={link_target}"),
        format!("target_exists={target_exists}"),
        format!("offline_state_present={has_valid_offline_state}"),
    ];

    if target_exists && has_valid_offline_state {
        return CheckFinding {
            check_id: "PKG-002".into(),
            category: DiagCategory::Packages,
            severity: Severity::Info,
            title,
            summary: lang.pick(
                "Bir sonraki acilis icin hazirlanmis gecerli bir DNF5 cevrimdisi guncellemesi var.",
                "Valid DNF5 offline update transaction is staged for next boot.",
            ),
            root_cause: None,
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    }

    if meta.file_type().is_symlink() {
        return CheckFinding {
            check_id: "PKG-002".into(),
            category: DiagCategory::Packages,
            severity: Severity::Warn,
            title,
            summary: lang.pick(
                "Gecerli DNF5 islem kaydi olmayan kirik/yetim `/system-update` sembolik baglantisi bulundu.",
                "Orphaned or dangling `/system-update` symlink detected without valid offline transaction state.",
            ),
            root_cause: Some(format!("stale symlink -> {link_target}")),
            evidence,
            remediation_id: Some("fix.clear_stale_system_update_link".into()),
            safe_autofix: true,
            manual_steps: vec![lang.pick(
                "`blaze-doctor fix PKG-002` ile kirik baglantiyi geri alinabilir sekilde temizleyin.",
                "Run `blaze-doctor fix PKG-002` to safely remove the dangling `/system-update` symlink.",
            )],
        };
    }

    CheckFinding {
        check_id: "PKG-002".into(),
        category: DiagCategory::Packages,
        severity: Severity::Warn,
        title,
        summary: lang.pick(
            "Beklenmeyen sembolik-olmayan `/system-update` dosyasi veya dizini bulundu.",
            "Unexpected non-symlink `/system-update` entry present without offline transaction metadata.",
        ),
        root_cause: Some("non-symlink /system-update without offline state".into()),
        evidence,
        remediation_id: None,
        safe_autofix: false,
        manual_steps: vec![lang.pick(
            "`ls -ld /system-update` ile icerigi kontrol edip gereksizse manuel kaldirin.",
            "Inspect `/system-update` manually and remove if obsolete.",
        )],
    }
}

pub(crate) fn check_pkg_003(ctx: &DiagContext) -> CheckFinding {
    let lang = ctx.lang;
    let title = title_for(
        "PKG-003",
        lang,
        "Layered config syntax and pending configuration migrations",
    );

    let layer_paths = ctx.layered_config_paths();
    let mut layer_errors = Vec::new();
    let mut evidence = Vec::new();
    match inspect_layers(&layer_paths) {
        Ok(rep) => {
            let count = rep.vendor_files.len() + rep.system_files.len() + rep.user_files.len();
            evidence.push(format!("layered_files_checked={count}"));
        }
        Err(err) => layer_errors.push(format!("layer validation error: {err}")),
    }

    let mig_opts = ctx.system_migrate_options();
    let events_res = verify_migration_events(&mig_opts);
    let plan_res = plan_migrations(&mig_opts);

    let is_root = unsafe { libc::geteuid() == 0 };
    if let Err(err) = &events_res {
        let is_perm_denied = matches!(err, MigrateError::PermissionDenied(_))
            || matches!(err, MigrateError::Io(ioe) if ioe.kind() == std::io::ErrorKind::PermissionDenied);
        if is_perm_denied && !is_root {
            evidence.push("migration_events=unprivileged_skipped (requires root)".into());
        } else {
            layer_errors.push(format!("migration events.jsonl error: {err}"));
        }
    } else if let Ok(ref ev) = events_res {
        evidence.push(format!(
            "migration_events={}, valid={}",
            ev.event_count, ev.valid
        ));
    }

    if !layer_errors.is_empty() {
        evidence.extend(layer_errors.clone());
        return CheckFinding {
            check_id: "PKG-003".into(),
            category: DiagCategory::Packages,
            severity: Severity::Fail,
            title,
            summary: lang.pick(
                "Katmanli TOML yapilandirmasinda veya goc denetim defterinde hata bulundu.",
                "Syntax error in layered configuration or broken migration audit chain detected.",
            ),
            root_cause: Some(layer_errors.join("; ")),
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: vec![lang.pick(
                "`blaze-config-migrate layers --json` ve `blaze-config-migrate --scope system verify-events` calistirin.",
                "Run `blaze-config-migrate layers --json` and `blaze-config-migrate --scope system verify-events`.",
            )],
        };
    }

    if let Ok(steps) = plan_res {
        let pending: Vec<String> = steps
            .into_iter()
            .filter(|s| s.state == PlannedStepState::PendingMutation)
            .map(|s| s.step_id)
            .collect();
        if !pending.is_empty() {
            evidence.push(format!("pending_migrations={}", pending.join(",")));
            return CheckFinding {
                check_id: "PKG-003".into(),
                category: DiagCategory::Packages,
                severity: Severity::Warn,
                title,
                summary: lang.pick(
                    "Sistem icin uygulanmayi bekleyen numarali yapilandirma goc adimlari var.",
                    "Pending numbered system configuration migrations are waiting to be applied.",
                ),
                root_cause: Some(format!("pending steps: {}", pending.join(", "))),
                evidence,
                remediation_id: Some("fix.apply_pending_config_migrations".into()),
                safe_autofix: true,
                manual_steps: vec![lang.pick(
                    "`blaze-doctor fix PKG-003` veya `blaze-config-migrate --scope system apply` ile uygulayin.",
                    "Run `blaze-doctor fix PKG-003` or `blaze-config-migrate --scope system apply`.",
                )],
            };
        }
    }

    CheckFinding {
        check_id: "PKG-003".into(),
        category: DiagCategory::Packages,
        severity: Severity::Ok,
        title,
        summary: lang.pick(
            "3 katmanli yapilandirma sozdizimi temiz ve bekleyen sistem gocu yok.",
            "Three-tier layered configs parse cleanly and no system migrations are pending.",
        ),
        root_cause: None,
        evidence,
        remediation_id: None,
        safe_autofix: false,
        manual_steps: Vec::new(),
    }
}

pub(crate) fn check_ses_001(ctx: &DiagContext) -> CheckFinding {
    let lang = ctx.lang;
    let title = title_for(
        "SES-001",
        lang,
        "Per-user last_good_config permissions and checksum integrity",
    );

    let Some(paths) = ctx.session_health_paths() else {
        return CheckFinding {
            check_id: "SES-001".into(),
            category: DiagCategory::Session,
            severity: Severity::Skip,
            title,
            summary: lang.pick(
                "Root oturumunda kullanici ev dizinleri taranmadigi icin oturum kurali atlandi.",
                "Skipped per-user session health check when no explicit user state dir is active.",
            ),
            root_cause: None,
            evidence: vec!["reason=no_user_scope".into()],
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    };

    if !paths.state_dir.exists() && !paths.last_good_dir.exists() && !paths.broken_dir.exists() {
        return CheckFinding {
            check_id: "SES-001".into(),
            category: DiagCategory::Session,
            severity: Severity::Info,
            title,
            summary: lang.pick(
                "Kullanici oturum durumu henuz olusturulmamis.",
                "Per-user session health directory has not been initialized yet.",
            ),
            root_cause: None,
            evidence: vec![format!("state_dir={}", paths.state_dir.display())],
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    }

    let mut evidence = vec![format!("user_state_dir={}", paths.state_dir.display())];
    let mut integrity_errors = Vec::new();
    let mut mode_issues = Vec::new();
    let mut pending_recovery = None;

    for dir in [&paths.last_good_dir, &paths.broken_dir] {
        let Ok(meta) = fs::symlink_metadata(dir) else {
            continue;
        };
        if !meta.file_type().is_dir() {
            integrity_errors.push(format!("{} is not a regular directory (symlink/other rejected)", dir.display()));
            continue;
        }
        let mode = meta.permissions().mode() & 0o777;
        if mode != 0o700 {
            mode_issues.push(format!("{} mode={mode:04o} (expected 0700)", dir.display()));
        }
        if let Ok(rd) = fs::read_dir(dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                let Ok(fmeta) = fs::symlink_metadata(&p) else {
                    continue;
                };
                if fmeta.file_type().is_symlink() {
                    integrity_errors.push(format!("symlink forbidden inside session state: {}", p.display()));
                    continue;
                }
                if fmeta.file_type().is_file() {
                    let fmode = fmeta.permissions().mode() & 0o777;
                    if (fmode & 0o077) != 0 {
                        mode_issues.push(format!("{} mode={fmode:04o} (group/other readable)", p.display()));
                    }
                }
            }
        }
    }

    let meta_path = paths.last_good_metadata_path();
    if meta_path.exists() {
        let ok_reg = fs::symlink_metadata(&meta_path)
            .map(|m| m.file_type().is_file())
            .unwrap_or(false);
        if !ok_reg {
            integrity_errors.push("last_good_config/metadata.json is not a regular file".into());
        } else {
            match fs::read(&meta_path)
                .map_err(|e| e.to_string())
                .and_then(|b| serde_json::from_slice::<LastGoodMetadata>(&b).map_err(|e| e.to_string()))
            {
                Ok(lg) => {
                    let kdl_path = paths.last_good_niri_kdl();
                    match fs::read(&kdl_path) {
                        Ok(bytes) => {
                            let got = sha256_hex(&bytes);
                            if got != lg.niri_kdl_sha256 {
                                integrity_errors.push(format!(
                                    "last_good_config/niri.kdl SHA-256 mismatch (expected {}, got {got})",
                                    lg.niri_kdl_sha256
                                ));
                            } else {
                                evidence.push("last_good_niri_kdl=sha256_ok".into());
                            }
                        }
                        Err(e) => integrity_errors.push(format!("missing last_good niri.kdl: {e}")),
                    }
                    if let Some(expected_toml) = lg.config_toml_sha256 {
                        let toml_path = paths.last_good_config_toml();
                        match fs::read(&toml_path) {
                            Ok(bytes) => {
                                let got = sha256_hex(&bytes);
                                if got != expected_toml {
                                    integrity_errors.push(format!(
                                        "last_good_config/config.toml SHA-256 mismatch (expected {expected_toml}, got {got})"
                                    ));
                                }
                            }
                            Err(e) => {
                                integrity_errors.push(format!("missing last_good config.toml: {e}"))
                            }
                        }
                    }
                }
                Err(err) => integrity_errors.push(format!("invalid metadata.json: {err}")),
            }
        }
    }

    if paths.recovery_state_path.is_file() {
        if let Ok(raw) = fs::read(&paths.recovery_state_path) {
            if let Ok(rec) = serde_json::from_slice::<SessionRecoveryRecord>(&raw) {
                if rec.pending_notice {
                    pending_recovery = Some(format!(
                        "last fallback={:?} at {} ({})",
                        rec.fallback_source, rec.occurred_at, rec.validation_error
                    ));
                }
            }
        }
    }

    if !integrity_errors.is_empty() {
        evidence.extend(integrity_errors.clone());
        return CheckFinding {
            check_id: "SES-001".into(),
            category: DiagCategory::Session,
            severity: Severity::Fail,
            title,
            summary: lang.pick(
                "Kullanici `last_good_config` checksum dogrulamasi basarisiz veya sembolik bag bulundu.",
                "User `last_good_config` checksum verification failed or unexpected symlink present.",
            ),
            root_cause: Some(integrity_errors.join("; ")),
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: vec![lang.pick(
                "`niri validate` ve `solar-session` ile `last_good_config` kaydini yenileyin.",
                "Validate your session config and re-promote `last_good_config` via `solar-session`.",
            )],
        };
    }

    if !mode_issues.is_empty() {
        evidence.extend(mode_issues.clone());
        return CheckFinding {
            check_id: "SES-001".into(),
            category: DiagCategory::Session,
            severity: Severity::Warn,
            title,
            summary: lang.pick(
                "Kullanici `last_good_config` / `broken_config` izinleri 0700/0600'dan daha gevsek.",
                "User `last_good_config` / `broken_config` permissions are more permissive than 0700/0600.",
            ),
            root_cause: Some(mode_issues.join("; ")),
            evidence,
            remediation_id: Some("fix.repair_session_state_permissions".into()),
            safe_autofix: true,
            manual_steps: vec![lang.pick(
                "Izinleri 0700/0600 olarak sikilastirmak icin `blaze-doctor fix SES-001` calistirin.",
                "Run `blaze-doctor fix SES-001` to tighten directory/file modes back to 0700/0600.",
            )],
        };
    }

    if let Some(note) = pending_recovery {
        evidence.push(note.clone());
        return CheckFinding {
            check_id: "SES-001".into(),
            category: DiagCategory::Session,
            severity: Severity::Info,
            title,
            summary: lang.pick(
                "Oturum kurtarma bildirimi mevcut; kullanici `last_good_config` izinleri ve ozeti gecerli.",
                "Session recovery event recorded; `last_good_config` permissions and digests verified.",
            ),
            root_cause: Some(note),
            evidence,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    }

    CheckFinding {
        check_id: "SES-001".into(),
        category: DiagCategory::Session,
        severity: Severity::Ok,
        title,
        summary: lang.pick(
            "Kullanici `last_good_config` izinleri (0700/0600) ve SHA-256 ozetleri dogrulandi.",
            "User `last_good_config` permissions (0700/0600) and SHA-256 digests verified.",
        ),
        root_cause: None,
        evidence,
        remediation_id: None,
        safe_autofix: false,
        manual_steps: Vec::new(),
    }
}

#[derive(Debug, Clone)]
struct ZombieProc {
    pid: u32,
    ppid: u32,
    comm: String,
    age_secs: Option<u64>,
}

/// Parses a single `/proc/<pid>/stat` line safely even when `comm` contains spaces or ')'.
fn parse_proc_stat_zombie(
    stat_text: &str,
    uptime_secs: Option<f64>,
    clk_tck: f64,
) -> Option<ZombieProc> {
    let open_idx = stat_text.find('(')?;
    let close_idx = stat_text.rfind(')')?;
    if close_idx <= open_idx {
        return None;
    }
    let pid = stat_text[..open_idx].trim().parse::<u32>().ok()?;
    let comm = stat_text[open_idx + 1..close_idx].to_owned();
    let after = stat_text[close_idx + 1..].trim_start();
    let fields: Vec<&str> = after.split_whitespace().collect();
    // After `) `, fields[0] = state (field 3), fields[1] = ppid (field 4), fields[19] = starttime (field 22).
    let state = *fields.first()?;
    if state != "Z" {
        return None;
    }
    let ppid = fields.get(1)?.parse::<u32>().ok()?;
    let start_ticks = fields.get(19).and_then(|s| s.parse::<u64>().ok());
    let age_secs = match (uptime_secs, start_ticks) {
        (Some(up), Some(st)) if clk_tck > 0.0 => {
            let start_s = (st as f64) / clk_tck;
            Some(up.saturating_sub_nonneg(start_s))
        }
        _ => None,
    };
    Some(ZombieProc {
        pid,
        ppid,
        comm,
        age_secs,
    })
}

trait SaturatingSubNonNeg {
    fn saturating_sub_nonneg(self, rhs: f64) -> u64;
}

impl SaturatingSubNonNeg for f64 {
    fn saturating_sub_nonneg(self, rhs: f64) -> u64 {
        let diff = self - rhs;
        if diff.is_finite() && diff > 0.0 {
            diff.floor() as u64
        } else {
            0
        }
    }
}

pub(crate) fn check_ses_002(ctx: &DiagContext) -> CheckFinding {
    let lang = ctx.lang;
    let title = title_for("SES-002", lang, "Long-lived <defunct> zombie process scan");

    if !ctx.proc_root.is_dir() {
        return CheckFinding {
            check_id: "SES-002".into(),
            category: DiagCategory::Session,
            severity: Severity::Skip,
            title,
            summary: lang.pick(
                "/proc dizini erisilebilir olmadigindan zombi surec taramasi atlandi.",
                "Skipped zombie process scan because /proc root is unavailable.",
            ),
            root_cause: None,
            evidence: vec![format!("proc_root={}", ctx.proc_root.display())],
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    }

    let uptime_secs = fs::read_to_string(ctx.proc_root.join("uptime"))
        .ok()
        .and_then(|raw| raw.split_whitespace().next()?.parse::<f64>().ok());
    let clk_tck_raw = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    let clk_tck = if clk_tck_raw > 0 {
        clk_tck_raw as f64
    } else {
        100.0
    };

    let Ok(rd) = fs::read_dir(&ctx.proc_root) else {
        return CheckFinding {
            check_id: "SES-002".into(),
            category: DiagCategory::Session,
            severity: Severity::Skip,
            title,
            summary: lang.pick(
                "/proc altindaki PID girdileri okunamadi.",
                "Could not enumerate PID entries under /proc.",
            ),
            root_cause: None,
            evidence: Vec::new(),
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    };

    let mut transient = Vec::new();
    let mut long_lived = Vec::new();
    for entry in rd.flatten() {
        let fname = entry.file_name();
        let Some(name_str) = fname.to_str() else {
            continue;
        };
        if !name_str.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(stat_raw) = fs::read_to_string(entry.path().join("stat")) else {
            continue;
        };
        let Some(z) = parse_proc_stat_zombie(&stat_raw, uptime_secs, clk_tck) else {
            continue;
        };
        let line = match z.age_secs {
            Some(age) => format!("pid={} ppid={} comm={} age={}s", z.pid, z.ppid, z.comm, age),
            None => format!("pid={} ppid={} comm={}", z.pid, z.ppid, z.comm),
        };
        if matches!(z.age_secs, Some(age) if age < 5) {
            transient.push(line);
        } else {
            long_lived.push(line);
        }
    }

    if long_lived.is_empty() && transient.is_empty() {
        return CheckFinding {
            check_id: "SES-002".into(),
            category: DiagCategory::Session,
            severity: Severity::Ok,
            title,
            summary: lang.pick(
                "<defunct> zombi surec bulunmuyor.",
                "Zero <defunct> zombie processes detected.",
            ),
            root_cause: None,
            evidence: vec!["zombies=0".into()],
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    }

    if long_lived.is_empty() {
        return CheckFinding {
            check_id: "SES-002".into(),
            category: DiagCategory::Session,
            severity: Severity::Info,
            title,
            summary: lang.pick(
                "Yalnizca yeni sonlanmis kisa omurlu (< 5s) zombi surec goruldu.",
                "Only transient (< 5s) exiting zombie process observed.",
            ),
            root_cause: None,
            evidence: transient,
            remediation_id: None,
            safe_autofix: false,
            manual_steps: Vec::new(),
        };
    }

    let severity = if long_lived.len() >= 20 {
        Severity::Fail
    } else {
        Severity::Warn
    };
    let count = long_lived.len();
    CheckFinding {
        check_id: "SES-002".into(),
        category: DiagCategory::Session,
        severity,
        title,
        summary: lang.pick(
            &format!("{count} adet uzun omurlu <defunct> zombi surec tespit edildi."),
            &format!("Detected {count} long-lived <defunct> zombie process(es)."),
        ),
        root_cause: Some(format!("long_lived_zombies={count}")),
        evidence: long_lived,
        remediation_id: None,
        safe_autofix: false,
        manual_steps: vec![lang.pick(
            "Raporlanan `ppid` ebeveyn surecini inceleyip temiz yeniden baslatin.",
            "Inspect the reported `ppid` parent process cleanly; `blaze-doctor` will not kill arbitrary processes.",
        )],
    }
}
