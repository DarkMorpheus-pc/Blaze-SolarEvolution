//! Whitelisted, Polkit/root-gated, atomic, pre-image-backed, and hash-chained remediations
//! (`blaze-doctor fix` and `blaze-doctor undo`).

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use blaze_boot_state::adapter::{BootTxnFlag, BootloaderAdapter};
use blaze_boot_state::btrfs_ops::{short_snapshot_name, sync_snapshot_bls_entries};
use blaze_boot_state::machine::{sync_boot_entries, BtrfsRootBackend};
use blaze_config_migrate::{apply as apply_migrations, plan as plan_migrations, rollback_step, MigrationScope, PlannedStepState};
use blaze_generations::manifest::GenerationStatus;
use blaze_generations::registry::GenerationStore;
use blaze_kernel_pin::archive::{archive_root, verify_or_repair_pinned, ArtifactsRecord};
use serde::{Deserialize, Serialize};

use crate::audit::{
    guard_path_under_anchor, now_utc_iso, restore_backup_files_and_modes, validate_op_id,
    BackupBuilder, BackupItem, DoctorEventAction, DoctorLedger, OperationManifest,
    AUDIT_SCHEMA_VERSION,
};
use crate::catalog::lookup_remediation_id;
use crate::checks::run_diagnostics;
use crate::context::{is_live_root, DiagContext};
use crate::error::DoctorError;
use crate::model::{CheckFinding, DiagCategory, Severity};

pub const SAFELISTED_FIX_IDS: [&str; 6] = [
    "GEN-002",
    "BOOT-001",
    "BLDR-001",
    "PKG-002",
    "PKG-003",
    "SES-001",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedFixItem {
    pub op_id: Option<String>,
    pub check_id: String,
    pub remediation_id: String,
    pub dry_run: bool,
    pub status: String,
    pub detail: String,
    pub files_touched: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixReport {
    pub dry_run: bool,
    pub target_root: String,
    pub actor_uid: u32,
    pub auth_method: String,
    pub applied: Vec<AppliedFixItem>,
    pub skipped_non_autofix: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoReport {
    pub op_id: String,
    pub dry_run: bool,
    pub check_id: String,
    pub remediation_id: String,
    pub actor_uid: u32,
    pub auth_method: String,
    pub files_restored: Vec<String>,
    pub migrations_rolled_back: Vec<String>,
}

/// Resolves `(actor_uid, auth_method)` honoring `PKEXEC_UID` and `SUDO_UID` only when `euid == 0`.
pub fn resolve_actor_identity(is_user_scope: bool, target_root: &Path) -> (u32, String) {
    let euid = unsafe { libc::geteuid() };
    if euid == 0 {
        if let Ok(raw) = std::env::var("PKEXEC_UID") {
            if let Ok(uid) = raw.trim().parse::<u32>() {
                return (uid, "polkit_pkexec".into());
            }
        }
        if let Ok(raw) = std::env::var("SUDO_UID") {
            if let Ok(uid) = raw.trim().parse::<u32>() {
                return (uid, "sudo".into());
            }
        }
    }
    if !is_live_root(target_root) {
        return (euid, "synthetic_root".into());
    }
    if is_user_scope && euid != 0 {
        (euid, "user_owned".into())
    } else if euid == 0 {
        (0, "root_direct".into())
    } else {
        (euid, "unprivileged".into())
    }
}

/// Returns `true` when real execution of the target fix requires system `root` / Polkit on live `/`.
pub fn requires_system_privilege(
    ctx: &DiagContext,
    check_id: Option<&str>,
    all_safe: bool,
) -> bool {
    if !is_live_root(&ctx.target_root) {
        return false;
    }
    let euid = unsafe { libc::geteuid() };
    if euid == 0 {
        return false;
    }
    if all_safe {
        return true;
    }
    match check_id.map(|s| s.trim().to_ascii_uppercase()) {
        Some(ref id) if id == "SES-001" => false,
        Some(_) => true,
        None => false,
    }
}

fn ensure_system_fix_authorized(ctx: &DiagContext, check_id: &str) -> Result<(), DoctorError> {
    if !is_live_root(&ctx.target_root) {
        return Ok(());
    }
    let euid = unsafe { libc::geteuid() };
    if euid != 0 {
        return Err(DoctorError::PermissionDenied(format!(
            "fixing system check '{check_id}' on live '/' requires administrator privileges (run with `--polkit` or `pkexec blaze-doctor fix {check_id}`)"
        )));
    }
    Ok(())
}

fn ensure_user_ses_authorized(ctx: &DiagContext) -> Result<(), DoctorError> {
    let euid = unsafe { libc::geteuid() };
    if !is_live_root(&ctx.target_root) || euid == 0 {
        return Ok(());
    }
    let Some(state_dir) = ctx.resolve_user_state_dir() else {
        return Err(DoctorError::PermissionDenied(
            "no user state directory resolved for SES-001".into(),
        ));
    };
    if state_dir.exists() {
        let meta = fs::symlink_metadata(&state_dir)?;
        if meta.uid() != euid {
            return Err(DoctorError::PermissionDenied(format!(
                "user state dir {} is owned by uid {}, expected {euid}",
                state_dir.display(),
                meta.uid()
            )));
        }
    }
    Ok(())
}

fn category_for_check_id(id: &str) -> Option<DiagCategory> {
    if id.starts_with("GEN-") {
        Some(DiagCategory::Generations)
    } else if id.starts_with("STOR-") {
        Some(DiagCategory::Storage)
    } else if id.starts_with("BOOT-") {
        Some(DiagCategory::Boot)
    } else if id.starts_with("DRV-") {
        Some(DiagCategory::Drivers)
    } else if id.starts_with("BLDR-") {
        Some(DiagCategory::Bootloader)
    } else if id.starts_with("SVC-") {
        Some(DiagCategory::Services)
    } else if id.starts_with("PKG-") {
        Some(DiagCategory::Packages)
    } else if id.starts_with("SES-") {
        Some(DiagCategory::Session)
    } else {
        None
    }
}

/// Executes `blaze-doctor fix` for a single `check_id` or `--all-safe`.
pub fn apply_fixes(
    ctx: &DiagContext,
    check_id: Option<&str>,
    all_safe: bool,
    dry_run: bool,
) -> Result<FixReport, DoctorError> {
    if !all_safe && check_id.is_none() {
        return Err(DoctorError::Validation(
            "either <check-id> or --all-safe must be specified".into(),
        ));
    }

    let requested_id = check_id.map(|s| s.trim().to_ascii_uppercase());
    let category_filter = requested_id
        .as_deref()
        .and_then(category_for_check_id)
        .map(|cat| [cat]);
    if let Some(ref id) = requested_id {
        let rem = lookup_remediation_id(id)?;
        if rem.is_none() {
            return Err(DoctorError::NotSafeAutofix(id.clone()));
        }
        if !dry_run {
            if id == "SES-001" {
                ensure_user_ses_authorized(ctx)?;
            } else {
                ensure_system_fix_authorized(ctx, id)?;
            }
        }
    }

    let report = run_diagnostics(ctx, category_filter.as_ref().map(|c| c.as_slice()));
    let mut targets: Vec<&CheckFinding> = Vec::new();
    let mut skipped_non_autofix = Vec::new();

    if let Some(ref id) = requested_id {
        if let Some(f) = report.findings.iter().find(|f| f.check_id == *id) {
            if f.safe_autofix && f.remediation_id.is_some() {
                targets.push(f);
            } else if matches!(f.severity, Severity::Ok | Severity::Info | Severity::Skip) {
                let (actor_uid, auth_method) = resolve_actor_identity(id == "SES-001", &ctx.target_root);
                return Ok(FixReport {
                    dry_run,
                    target_root: ctx.target_root.display().to_string(),
                    actor_uid,
                    auth_method,
                    applied: vec![AppliedFixItem {
                        op_id: None,
                        check_id: id.clone(),
                        remediation_id: lookup_remediation_id(id)?.unwrap_or("").to_owned(),
                        dry_run,
                        status: "noop_already_healthy".into(),
                        detail: f.summary.clone(),
                        files_touched: Vec::new(),
                    }],
                    skipped_non_autofix,
                });
            } else {
                return Err(DoctorError::NotSafeAutofix(format!(
                    "{id} has unsafe/non-autofixable condition ({})",
                    f.summary
                )));
            }
        }
    } else {
        let euid = unsafe { libc::geteuid() };
        for f in &report.findings {
            if !matches!(f.severity, Severity::Warn | Severity::Fail) {
                continue;
            }
            if !f.safe_autofix || f.remediation_id.is_none() {
                skipped_non_autofix.push(f.check_id.clone());
                continue;
            }
            // As root without explicit --user-state-dir, do not touch user homes during --all-safe.
            if f.check_id == "SES-001" && euid == 0 && ctx.user_state_dir.is_none() {
                skipped_non_autofix.push(f.check_id.clone());
                continue;
            }
            if !dry_run {
                if f.check_id == "SES-001" {
                    ensure_user_ses_authorized(ctx)?;
                } else {
                    ensure_system_fix_authorized(ctx, &f.check_id)?;
                }
            }
            targets.push(f);
        }
    }

    let is_user_only = targets.iter().all(|f| f.check_id == "SES-001") && !targets.is_empty();
    let (actor_uid, auth_method) = resolve_actor_identity(is_user_only, &ctx.target_root);

    let mut applied = Vec::new();
    for f in targets {
        let rem_id = f.remediation_id.clone().unwrap_or_default();
        if dry_run {
            let files = preview_remediation_files(ctx, &f.check_id);
            applied.push(AppliedFixItem {
                op_id: None,
                check_id: f.check_id.clone(),
                remediation_id: rem_id,
                dry_run: true,
                status: "would_apply".into(),
                detail: f.summary.clone(),
                files_touched: files,
            });
            continue;
        }

        let item = execute_single_remediation(ctx, &f.check_id, &rem_id, actor_uid, &auth_method)?;
        applied.push(item);
    }

    Ok(FixReport {
        dry_run,
        target_root: ctx.target_root.display().to_string(),
        actor_uid,
        auth_method,
        applied,
        skipped_non_autofix,
    })
}

fn preview_remediation_files(ctx: &DiagContext, check_id: &str) -> Vec<String> {
    match check_id {
        "GEN-002" => vec![ctx
            .resolve_blaze_state_dir()
            .join("active-transaction.json")
            .display()
            .to_string()],
        "BOOT-001" => vec![archive_root(&ctx.resolve_boot_root()).display().to_string()],
        "BLDR-001" => vec![
            ctx.target_root
                .join("etc/grub.d/08_fallback_counting")
                .display()
                .to_string(),
            ctx.resolve_boot_root()
                .join("loader/entries")
                .display()
                .to_string(),
        ],
        "PKG-002" => vec![ctx.target_root.join("system-update").display().to_string()],
        "PKG-003" => {
            if let Ok(steps) = plan_migrations(&ctx.system_migrate_options()) {
                steps
                    .into_iter()
                    .filter(|s| s.state == PlannedStepState::PendingMutation)
                    .flat_map(|s| s.files)
                    .collect()
            } else {
                Vec::new()
            }
        }
        "SES-001" => ctx
            .resolve_user_state_dir()
            .map(|p| vec![p.join("last_good_config").display().to_string()])
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn execute_single_remediation(
    ctx: &DiagContext,
    check_id: &str,
    remediation_id: &str,
    actor_uid: u32,
    auth_method: &str,
) -> Result<AppliedFixItem, DoctorError> {
    let ledger_dir = if check_id == "SES-001" {
        ctx.resolve_user_doctor_dir()
    } else {
        ctx.resolve_system_doctor_dir()
    };
    let ledger = DoctorLedger::open_exclusive(&ledger_dir)?;
    let op_id = ledger.generate_op_id(check_id);
    let op_dir = ledger.op_dir(&op_id)?;

    let mut builder = BackupBuilder::new(op_dir.clone())?;
    prepare_preimage_backup(ctx, check_id, &mut builder)?;

    let result = match check_id {
        "GEN-002" => apply_gen_002(ctx),
        "BOOT-001" => apply_boot_001(ctx),
        "BLDR-001" => apply_bldr_001(ctx, &mut builder),
        "PKG-002" => apply_pkg_002(ctx),
        "PKG-003" => apply_pkg_003(ctx, &mut builder),
        "SES-001" => apply_ses_001(ctx),
        other => Err(DoctorError::NotSafeAutofix(other.to_owned())),
    };

    let items = builder.into_items();
    let files_touched = collect_touched_paths(&items);
    let manifest = OperationManifest {
        schema_version: AUDIT_SCHEMA_VERSION,
        op_id: op_id.clone(),
        check_id: check_id.to_owned(),
        remediation_id: remediation_id.to_owned(),
        created_at: now_utc_iso(),
        actor_uid,
        auth_method: auth_method.to_owned(),
        undone: false,
        undone_at: None,
        items,
    };

    match result {
        Ok(detail) => {
            ledger.save_manifest(&manifest)?;
            ledger.append_event(
                &op_id,
                DoctorEventAction::FixApplied,
                check_id,
                remediation_id,
                actor_uid,
                auth_method,
                files_touched.clone(),
                Some(detail.clone()),
            )?;
            Ok(AppliedFixItem {
                op_id: Some(op_id),
                check_id: check_id.to_owned(),
                remediation_id: remediation_id.to_owned(),
                dry_run: false,
                status: "applied".into(),
                detail,
                files_touched,
            })
        }
        Err(err) => {
            let mut mig_rb_ok = true;
            for item in &manifest.items {
                if let BackupItem::ConfigMigration { scope, applied_steps } = item {
                    let mut mig_opts = ctx.system_migrate_options();
                    mig_opts.scope = *scope;
                    for step_id in applied_steps.iter().rev() {
                        if rollback_step(&mig_opts, step_id, false).is_err() {
                            mig_rb_ok = false;
                        }
                    }
                }
            }
            let files_rb_ok = restore_backup_files_and_modes(&manifest, &op_dir, None).is_ok();
            let rb_ok = mig_rb_ok && files_rb_ok;
            let _ = ledger.save_manifest(&OperationManifest {
                undone: rb_ok,
                undone_at: rb_ok.then(now_utc_iso),
                ..manifest
            });
            let _ = ledger.append_event(
                &op_id,
                DoctorEventAction::FixFailedRolledBack,
                check_id,
                remediation_id,
                actor_uid,
                auth_method,
                files_touched,
                Some(format!("error={err}; auto_rollback={rb_ok}")),
            );
            Err(DoctorError::RemediationFailed {
                check_id: check_id.to_owned(),
                reason: err.to_string(),
                rolled_back: rb_ok,
            })
        }
    }
}

fn collect_touched_paths(items: &[BackupItem]) -> Vec<String> {
    let mut set = BTreeSet::new();
    for item in items {
        match item {
            BackupItem::RegularFile { abs_path, .. }
            | BackupItem::Symlink { abs_path, .. }
            | BackupItem::ModeOnly { abs_path, .. } => {
                set.insert(abs_path.clone());
            }
            BackupItem::ConfigMigration { applied_steps, .. } => {
                for s in applied_steps {
                    set.insert(format!("migration:{s}"));
                }
            }
        }
    }
    set.into_iter().collect()
}

fn prepare_preimage_backup(
    ctx: &DiagContext,
    check_id: &str,
    builder: &mut BackupBuilder,
) -> Result<(), DoctorError> {
    match check_id {
        "GEN-002" => {
            let state_dir = ctx.resolve_blaze_state_dir();
            builder.backup_regular_file(&state_dir, &state_dir.join("active-transaction.json"))?;
        }
        "BOOT-001" => {
            let boot_root = ctx.resolve_boot_root();
            let gen_root = ctx.resolve_gen_root();
            let arch = archive_root(&boot_root);
            let store = GenerationStore::new(gen_root);
            if let Ok(index) = store.load_index() {
                for g in index.generations {
                    if let Ok(m) = store.load_manifest(&g.id) {
                        if matches!(m.status, GenerationStatus::Good | GenerationStatus::Trial) {
                            let gd = arch.join(&m.id);
                            if gd.is_dir() {
                                let rec_path = gd.join("artifacts.json");
                                if let Ok(raw) = fs::read(&rec_path) {
                                    if let Ok(rec) = serde_json::from_slice::<ArtifactsRecord>(&raw) {
                                        builder.backup_regular_file(&arch, &gd.join(&rec.vmlinuz.filename))?;
                                        builder.backup_regular_file(&arch, &gd.join(&rec.initramfs.filename))?;
                                    }
                                }
                                builder.backup_regular_file(&arch, &gd.join("boot-entry.conf"))?;
                                builder.backup_regular_file(&arch, &rec_path)?;
                                if let Ok(rd) = fs::read_dir(&gd) {
                                    for entry in rd.flatten() {
                                        let p = entry.path();
                                        if p.is_file() {
                                            builder.backup_regular_file(&arch, &p)?;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        "BLDR-001" => {
            let hook = ctx.target_root.join("etc/grub.d/08_fallback_counting");
            if hook.is_file() {
                builder.backup_mode_only(&ctx.target_root, &hook)?;
            }
            let boot_root = ctx.resolve_boot_root();
            let entries_dir = boot_root.join("loader/entries");
            let gen_root = ctx.resolve_gen_root();
            let store = GenerationStore::new(gen_root);
            if let Ok(idx) = store.load_index() {
                for g in idx.generations {
                    if let Ok(m) = store.load_manifest(&g.id) {
                        if m.status == GenerationStatus::Good {
                            let short = short_snapshot_name(&m.root_snapshot);
                            if let Ok(rd) = fs::read_dir(&entries_dir) {
                                for e in rd.flatten() {
                                    let p = e.path();
                                    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                                    if name.contains("blaze-snap-") && name.ends_with(".conf") {
                                        builder.backup_regular_file(&boot_root, &p)?;
                                    }
                                }
                            }
                            let fallback_path = entries_dir.join(format!("blaze-snap-{short}.conf"));
                            builder.backup_regular_file(&boot_root, &fallback_path)?;
                        }
                    }
                }
            }
        }
        "PKG-002" => {
            builder.backup_symlink(&ctx.target_root, &ctx.target_root.join("system-update"))?;
        }
        "PKG-003" => {}
        "SES-001" => {
            if let Some(paths) = ctx.session_health_paths() {
                for dir in [&paths.last_good_dir, &paths.broken_dir] {
                    if dir.is_dir() {
                        builder.backup_mode_only(&paths.state_dir, dir)?;
                        if let Ok(rd) = fs::read_dir(dir) {
                            for entry in rd.flatten() {
                                let p = entry.path();
                                if fs::symlink_metadata(&p)
                                    .map(|m| m.file_type().is_file())
                                    .unwrap_or(false)
                                {
                                    builder.backup_mode_only(&paths.state_dir, &p)?;
                                }
                            }
                        }
                    }
                }
            }
        }
        other => return Err(DoctorError::NotSafeAutofix(other.to_owned())),
    }
    Ok(())
}

fn apply_gen_002(ctx: &DiagContext) -> Result<String, DoctorError> {
    let gen_root = ctx.resolve_gen_root();
    if gen_root.join("registry.json").exists() {
        let store = GenerationStore::new(gen_root);
        let index = store
            .load_index()
            .map_err(|e| DoctorError::Validation(e.to_string()))?;
        for g in index.generations {
            if let Ok(m) = store.load_manifest(&g.id) {
                if matches!(
                    m.status,
                    GenerationStatus::Staging | GenerationStatus::PendingTxn | GenerationStatus::Trial
                ) {
                    return Err(DoctorError::Validation(format!(
                        "refusing removal: generation '{}' is in status '{}'",
                        m.id, m.status
                    )));
                }
            }
        }
    }
    let adapter_state = ctx
        .boot_state_options()
        .composite_adapter()
        .load_state()
        .map_err(|e| DoctorError::Validation(e.to_string()))?;
    if adapter_state.blaze_txn != BootTxnFlag::Idle {
        return Err(DoctorError::Validation(format!(
            "refusing removal: bootloader blaze_txn is '{}'",
            adapter_state.blaze_txn.as_str()
        )));
    }
    let state_dir = ctx.resolve_blaze_state_dir();
    let active_txn = state_dir.join("active-transaction.json");
    guard_path_under_anchor(&state_dir, &active_txn, false)?;
    if active_txn.exists() {
        fs::remove_file(&active_txn)?;
    }
    Ok("removed orphaned active-transaction.json".into())
}

fn apply_boot_001(ctx: &DiagContext) -> Result<String, DoctorError> {
    let pin_opts = ctx.pin_options();
    let store = GenerationStore::new(ctx.resolve_gen_root());
    let index = store
        .load_index()
        .map_err(|e| DoctorError::Validation(e.to_string()))?;
    let mut repaired = Vec::new();
    for g in index.generations {
        if let Ok(m) = store.load_manifest(&g.id) {
            if matches!(m.status, GenerationStatus::Good | GenerationStatus::Trial) {
                let rep = verify_or_repair_pinned(&pin_opts, &m.id)
                    .map_err(|e| DoctorError::Validation(e.to_string()))?;
                repaired.push(format!("{}:{:?}", m.id, rep.outcome));
            }
        }
    }
    Ok(format!("verified/repaired pinned archives: {}", repaired.join(", ")))
}

fn apply_bldr_001(ctx: &DiagContext, builder: &mut BackupBuilder) -> Result<String, DoctorError> {
    let mut actions: Vec<&'static str> = Vec::new();
    let hook = ctx.target_root.join("etc/grub.d/08_fallback_counting");
    if hook.is_file() {
        guard_path_under_anchor(&ctx.target_root, &hook, false)?;
        let mode = fs::metadata(&hook)?.permissions().mode() & 0o777;
        if (mode & 0o111) != 0 {
            fs::set_permissions(&hook, fs::Permissions::from_mode(0o644))?;
            actions.push("08_fallback_counting->0644");
        }
    }
    let boot_opts = ctx.boot_state_options();
    match sync_boot_entries(&boot_opts, &BtrfsRootBackend) {
        Ok(()) => actions.push("sync-boot-entries"),
        Err(_) => {
            let gen_root = ctx.resolve_gen_root();
            if gen_root.join("registry.json").is_file() {
                let store = GenerationStore::new(gen_root);
                sync_snapshot_bls_entries(
                    &ctx.target_root,
                    &ctx.resolve_boot_root(),
                    None,
                    &store,
                )
                .map_err(|e| DoctorError::Validation(e.to_string()))?;
                actions.push("sync-snapshot-bls-entries");
            }
        }
    }
    let boot_root = ctx.resolve_boot_root();
    let entries_dir = boot_root.join("loader/entries");
    if let Ok(rd) = fs::read_dir(&entries_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.contains("blaze-snap-") && name.ends_with(".conf") {
                builder.record_new_regular_file_if_untracked(&boot_root, &p);
            }
        }
    }
    Ok(actions.join(", "))
}

fn apply_pkg_002(ctx: &DiagContext) -> Result<String, DoctorError> {
    let sys_update = ctx.target_root.join("system-update");
    guard_path_under_anchor(&ctx.target_root, &sys_update, true)?;
    let meta = fs::symlink_metadata(&sys_update)?;
    if !meta.file_type().is_symlink() {
        return Err(DoctorError::Validation(
            "/system-update is not a symlink; refusing automatic removal".into(),
        ));
    }
    fs::remove_file(&sys_update)?;
    Ok("removed dangling /system-update symlink".into())
}

fn apply_pkg_003(ctx: &DiagContext, builder: &mut BackupBuilder) -> Result<String, DoctorError> {
    let mig_opts = ctx.system_migrate_options();
    let pre_applied: BTreeSet<String> = blaze_config_migrate::status(&mig_opts)
        .map(|st| st.applied_steps.into_iter().map(|s| s.step_id).collect())
        .unwrap_or_default();

    match apply_migrations(&mig_opts, None, false) {
        Ok(rep) => {
            builder.push_config_migrations(MigrationScope::System, rep.applied.clone());
            Ok(format!(
                "applied {} migration step(s): {}",
                rep.applied.len(),
                rep.applied.join(", ")
            ))
        }
        Err(err) => {
            if let Ok(st) = blaze_config_migrate::status(&mig_opts) {
                let newly_applied: Vec<String> = st
                    .applied_steps
                    .into_iter()
                    .map(|s| s.step_id)
                    .filter(|id| !pre_applied.contains(id))
                    .collect();
                builder.push_config_migrations(MigrationScope::System, newly_applied);
            }
            Err(DoctorError::Validation(err.to_string()))
        }
    }
}

fn apply_ses_001(ctx: &DiagContext) -> Result<String, DoctorError> {
    let paths = ctx.session_health_paths().ok_or_else(|| {
        DoctorError::Validation("no user state directory resolved for SES-001".into())
    })?;
    let mut updated = 0usize;
    for dir in [&paths.last_good_dir, &paths.broken_dir] {
        if !dir.is_dir() {
            continue;
        }
        guard_path_under_anchor(&paths.state_dir, dir, false)?;
        let cur_mode = fs::symlink_metadata(dir)?.permissions().mode() & 0o777;
        if cur_mode != 0o700 {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
            updated += 1;
        }
        for entry in fs::read_dir(dir)?.flatten() {
            let p = entry.path();
            let meta = fs::symlink_metadata(&p)?;
            if meta.file_type().is_symlink() {
                return Err(DoctorError::Validation(format!(
                    "symlink forbidden inside {}",
                    dir.display()
                )));
            }
            if meta.file_type().is_file() {
                let fmode = meta.permissions().mode() & 0o777;
                if (fmode & 0o077) != 0 {
                    fs::set_permissions(&p, fs::Permissions::from_mode(0o600))?;
                    updated += 1;
                }
            }
        }
    }
    Ok(format!("tightened {updated} session state path(s) to 0700/0600"))
}

fn resolve_ledger_for_op(ctx: &DiagContext, op_id: &str) -> Result<PathBuf, DoctorError> {
    let sys_dir = ctx.resolve_system_doctor_dir();
    let sys_manifest = sys_dir.join("operations").join(op_id).join("manifest.json");
    if sys_manifest.is_file() {
        return Ok(sys_dir);
    }
    let user_dir = ctx.resolve_user_doctor_dir();
    if user_dir != sys_dir {
        let user_manifest = user_dir.join("operations").join(op_id).join("manifest.json");
        if user_manifest.is_file() {
            return Ok(user_dir);
        }
    }
    Err(DoctorError::UnknownOperationId(op_id.to_owned()))
}

/// Reverses a recorded `blaze-doctor fix` operation atomically and logs `FixUndone` to `events.jsonl`.
pub fn undo_operation(ctx: &DiagContext, op_id: &str, dry_run: bool) -> Result<UndoReport, DoctorError> {
    let trimmed = op_id.trim();
    validate_op_id(trimmed)?;
    let ledger_dir = resolve_ledger_for_op(ctx, trimmed)?;
    let user_scope = ledger_dir != ctx.resolve_system_doctor_dir();
    let (actor_uid, auth_method) = resolve_actor_identity(user_scope, &ctx.target_root);

    if dry_run {
        crate::audit::verify_audit_chain(&ledger_dir)?;
        let manifest_path = ledger_dir.join("operations").join(trimmed).join("manifest.json");
        let manifest: OperationManifest = serde_json::from_slice(&fs::read(manifest_path)?)?;
        if manifest.undone {
            return Err(DoctorError::Validation(format!(
                "operation '{trimmed}' has already been undone"
            )));
        }
        let migs = manifest
            .items
            .iter()
            .filter_map(|i| match i {
                BackupItem::ConfigMigration { applied_steps, .. } => Some(applied_steps.clone()),
                _ => None,
            })
            .flatten()
            .collect();
        return Ok(UndoReport {
            op_id: manifest.op_id.clone(),
            dry_run: true,
            check_id: manifest.check_id.clone(),
            remediation_id: manifest.remediation_id.clone(),
            actor_uid,
            auth_method,
            files_restored: collect_touched_paths(&manifest.items),
            migrations_rolled_back: migs,
        });
    }

    if user_scope {
        ensure_user_ses_authorized(ctx)?;
    } else {
        ensure_system_fix_authorized(ctx, trimmed)?;
    }

    let ledger = DoctorLedger::open_exclusive(&ledger_dir)?;
    let mut manifest = ledger.load_manifest(trimmed)?;
    if manifest.undone {
        return Err(DoctorError::Validation(format!(
            "operation '{trimmed}' has already been undone"
        )));
    }
    let op_dir = ledger.op_dir(trimmed)?;

    let mut migrations_rolled_back = Vec::new();
    for item in &manifest.items {
        if let BackupItem::ConfigMigration { scope, applied_steps } = item {
            let mut mig_opts = ctx.system_migrate_options();
            mig_opts.scope = *scope;
            for step_id in applied_steps.iter().rev() {
                rollback_step(&mig_opts, step_id, false)
                    .map_err(|e| DoctorError::Validation(e.to_string()))?;
                migrations_rolled_back.push(step_id.clone());
            }
        }
    }

    let files_restored = restore_backup_files_and_modes(&manifest, &op_dir, None)?;
    manifest.undone = true;
    manifest.undone_at = Some(now_utc_iso());
    ledger.save_manifest(&manifest)?;

    let mut all_touched = files_restored.clone();
    for m in &migrations_rolled_back {
        all_touched.push(format!("migration:{m}"));
    }

    ledger.append_event(
        &manifest.op_id,
        DoctorEventAction::FixUndone,
        &manifest.check_id,
        &manifest.remediation_id,
        actor_uid,
        &auth_method,
        all_touched,
        Some("pre-image state restored cleanly".into()),
    )?;

    Ok(UndoReport {
        op_id: manifest.op_id,
        dry_run: false,
        check_id: manifest.check_id,
        remediation_id: manifest.remediation_id,
        actor_uid,
        auth_method,
        files_restored,
        migrations_rolled_back,
    })
}
