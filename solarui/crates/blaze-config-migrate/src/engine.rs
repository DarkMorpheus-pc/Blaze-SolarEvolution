//! Migration execution, rollback, user-delta reset, and status reporting engine.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use solar_common::config::SolarConfig;
use solar_common::layered::LayeredConfigPaths;
use solar_common::paths::{get_blaze_user_state_dir, get_solar_config_dir};

use crate::error::MigrateError;
use crate::ledger::{
    load_state_from_dir, now_iso8601, verify_events_in_dir, AppliedStepRecord, EventAction,
    LedgerStore, MigrationScope, VerifyEventsReport,
};
use crate::steps_system::{all_system_steps, execute_mutations, MigrationStepDef, StepCheck};
use crate::steps_user::all_user_steps;

#[derive(Debug, Clone)]
pub struct MigrateOptions {
    pub scope: MigrationScope,
    pub target_root: PathBuf,
    pub user_config_root: Option<PathBuf>,
    pub state_dir: Option<PathBuf>,
}

impl MigrateOptions {
    pub fn system_default() -> Self {
        Self {
            scope: MigrationScope::System,
            target_root: PathBuf::from("/"),
            user_config_root: None,
            state_dir: None,
        }
    }

    pub fn user_default() -> Self {
        Self {
            scope: MigrationScope::User,
            target_root: PathBuf::from("/"),
            user_config_root: None,
            state_dir: None,
        }
    }

    pub fn resolve_user_config_root(&self) -> PathBuf {
        if let Some(ref p) = self.user_config_root {
            return p.clone();
        }
        get_solar_config_dir()
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("/tmp"))
    }

    pub fn resolve_mutation_root(&self) -> PathBuf {
        match self.scope {
            MigrationScope::System => self.target_root.clone(),
            MigrationScope::User => self.resolve_user_config_root(),
        }
    }

    pub fn resolve_state_dir(&self) -> PathBuf {
        if let Some(ref p) = self.state_dir {
            return p.clone();
        }
        match self.scope {
            MigrationScope::System => self.target_root.join("var/lib/blaze/migrations"),
            MigrationScope::User => get_blaze_user_state_dir().join("migrations"),
        }
    }

    pub fn resolve_user_state_dir(&self) -> PathBuf {
        self.state_dir
            .clone()
            .unwrap_or_else(|| get_blaze_user_state_dir().join("migrations"))
    }

    pub fn resolved_steps(&self) -> Vec<Box<dyn MigrationStepDef>> {
        match self.scope {
            MigrationScope::System => all_system_steps(),
            MigrationScope::User => all_user_steps(&self.target_root),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlannedStepState {
    AlreadyApplied,
    PendingMutation,
    AlreadySatisfied,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedStepInfo {
    pub step_id: String,
    pub step_number: u32,
    pub description: String,
    pub state: PlannedStepState,
    pub summary: String,
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusReport {
    pub schema_version: u32,
    pub scope: MigrationScope,
    pub state_dir: String,
    pub mutation_root: String,
    pub applied_steps: Vec<AppliedStepRecord>,
    pub pending_steps: Vec<PlannedStepInfo>,
    pub events_valid: bool,
    pub event_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplyReport {
    pub scope: MigrationScope,
    pub dry_run: bool,
    pub applied: Vec<String>,
    pub skipped_satisfied: Vec<String>,
    pub already_recorded: Vec<String>,
    pub files_modified: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RollbackReport {
    pub scope: MigrationScope,
    pub dry_run: bool,
    pub rolled_back: Vec<String>,
    pub files_restored: Vec<String>,
}

fn require_root_if_live_system(opts: &MigrateOptions) -> Result<(), MigrateError> {
    if opts.scope == MigrationScope::System {
        let canonical = std::fs::canonicalize(&opts.target_root)
            .unwrap_or_else(|_| opts.target_root.clone());
        if canonical == Path::new("/") {
            let euid = unsafe { libc::geteuid() };
            if euid != 0 {
                return Err(MigrateError::PermissionDenied(
                    "system-scope configuration migration requires root privileges (euid 0)"
                        .to_string(),
                ));
            }
        }
    }
    Ok(())
}

fn parse_step_selector(steps: &[Box<dyn MigrationStepDef>], raw: &str, allow_zero: bool) -> Result<u32, MigrateError> {
    let trimmed = raw.trim();
    if let Ok(num) = trimmed.parse::<u32>() {
        if !allow_zero && num == 0 {
            return Err(MigrateError::InvalidInput("step number 0 is only valid for --to".to_string()));
        }
        return Ok(num);
    }
    steps
        .iter()
        .find(|s| s.id() == trimmed)
        .map(|s| s.number())
        .ok_or_else(|| MigrateError::InvalidInput(format!("unknown migration step '{trimmed}'")))
}

pub fn plan(opts: &MigrateOptions) -> Result<Vec<PlannedStepInfo>, MigrateError> {
    let mutation_root = opts.resolve_mutation_root();
    let state_dir = opts.resolve_state_dir();
    let _ = verify_events_in_dir(&state_dir)?;
    let state = load_state_from_dir(opts.scope, &state_dir)?;
    let steps = opts.resolved_steps();

    let mut out = Vec::with_capacity(steps.len());
    for step in &steps {
        if let Some(rec) = state.applied_steps.get(step.id()) {
            out.push(PlannedStepInfo {
                step_id: step.id().to_string(),
                step_number: step.number(),
                description: step.description().to_string(),
                state: PlannedStepState::AlreadyApplied,
                summary: "Already recorded in state".to_string(),
                files: rec.files_touched.clone(),
            });
            continue;
        }
        match step.plan(&mutation_root)? {
            StepCheck::AlreadySatisfied => out.push(PlannedStepInfo {
                step_id: step.id().to_string(),
                step_number: step.number(),
                description: step.description().to_string(),
                state: PlannedStepState::AlreadySatisfied,
                summary: "Target files already compliant".to_string(),
                files: Vec::new(),
            }),
            StepCheck::NeedsApply { summary, mutations } => out.push(PlannedStepInfo {
                step_id: step.id().to_string(),
                step_number: step.number(),
                description: step.description().to_string(),
                state: PlannedStepState::PendingMutation,
                summary,
                files: mutations
                    .iter()
                    .map(|m| m.rel_path.to_string_lossy().to_string())
                    .collect(),
            }),
        }
    }
    Ok(out)
}

pub fn status(opts: &MigrateOptions) -> Result<StatusReport, MigrateError> {
    let state_dir = opts.resolve_state_dir();
    let mutation_root = opts.resolve_mutation_root();
    let verified = verify_events_in_dir(&state_dir)?;
    let state = load_state_from_dir(opts.scope, &state_dir)?;
    let steps = opts.resolved_steps();

    let mut pending = Vec::new();
    for step in &steps {
        if state.applied_steps.contains_key(step.id()) {
            continue;
        }
        match step.plan(&mutation_root)? {
            StepCheck::AlreadySatisfied => pending.push(PlannedStepInfo {
                step_id: step.id().to_string(),
                step_number: step.number(),
                description: step.description().to_string(),
                state: PlannedStepState::AlreadySatisfied,
                summary: "Target files already compliant".to_string(),
                files: Vec::new(),
            }),
            StepCheck::NeedsApply { summary, mutations } => pending.push(PlannedStepInfo {
                step_id: step.id().to_string(),
                step_number: step.number(),
                description: step.description().to_string(),
                state: PlannedStepState::PendingMutation,
                summary,
                files: mutations
                    .iter()
                    .map(|m| m.rel_path.to_string_lossy().to_string())
                    .collect(),
            }),
        }
    }

    let applied_steps = state.applied_steps.into_values().collect();
    Ok(StatusReport {
        schema_version: crate::ledger::SCHEMA_VERSION,
        scope: opts.scope,
        state_dir: state_dir.display().to_string(),
        mutation_root: mutation_root.display().to_string(),
        applied_steps,
        pending_steps: pending,
        events_valid: verified.valid,
        event_count: verified.event_count,
    })
}

pub fn apply(
    opts: &MigrateOptions,
    up_to: Option<&str>,
    dry_run: bool,
) -> Result<ApplyReport, MigrateError> {
    if !dry_run {
        require_root_if_live_system(opts)?;
    }

    let steps = opts.resolved_steps();
    let max_step = match up_to {
        Some(sel) => parse_step_selector(&steps, sel, false)?,
        None => u32::MAX,
    };

    let mutation_root = opts.resolve_mutation_root();
    let state_dir = opts.resolve_state_dir();
    let mut report = ApplyReport {
        scope: opts.scope,
        dry_run,
        applied: Vec::new(),
        skipped_satisfied: Vec::new(),
        already_recorded: Vec::new(),
        files_modified: Vec::new(),
    };

    if dry_run {
        let _ = verify_events_in_dir(&state_dir)?;
        let state = load_state_from_dir(opts.scope, &state_dir)?;
        for step in &steps {
            if step.number() > max_step {
                continue;
            }
            if state.applied_steps.contains_key(step.id()) {
                report.already_recorded.push(step.id().to_string());
                continue;
            }
            match step.plan(&mutation_root)? {
                StepCheck::AlreadySatisfied => report.skipped_satisfied.push(step.id().to_string()),
                StepCheck::NeedsApply { mutations, .. } => {
                    report.applied.push(step.id().to_string());
                    for m in mutations {
                        report.files_modified.push(m.rel_path.to_string_lossy().to_string());
                    }
                }
            }
        }
        return Ok(report);
    }

    let store = LedgerStore::open(opts.scope, state_dir)?;
    store.verify_events()?;
    let mut state = store.load_state()?;

    for step in &steps {
        if step.number() > max_step {
            continue;
        }
        if state.applied_steps.contains_key(step.id()) {
            report.already_recorded.push(step.id().to_string());
            continue;
        }

        match step.plan(&mutation_root)? {
            StepCheck::AlreadySatisfied => {
                report.skipped_satisfied.push(step.id().to_string());
                if !dry_run {
                    let rec = AppliedStepRecord {
                        step_id: step.id().to_string(),
                        step_number: step.number(),
                        description: step.description().to_string(),
                        applied_at: now_iso8601(),
                        files_touched: Vec::new(),
                        has_backup: false,
                    };
                    state.applied_steps.insert(step.id().to_string(), rec);
                    store.save_state(&state)?;
                    store.append_event(
                        EventAction::Skipped,
                        step.id(),
                        Vec::new(),
                        Some("already satisfied".to_string()),
                    )?;
                }
            }
            StepCheck::NeedsApply { summary, mutations } => {
                let rel_paths: Vec<PathBuf> =
                    mutations.iter().map(|m| m.rel_path.clone()).collect();
                if dry_run {
                    report.applied.push(step.id().to_string());
                    for p in &rel_paths {
                        report.files_modified.push(p.to_string_lossy().to_string());
                    }
                    continue;
                }

                // Mandatory pre-image backup BEFORE mutating target files.
                store.record_preimage_backup(step.id(), &mutation_root, &rel_paths)?;
                let changed = execute_mutations(&mutation_root, &mutations)?;
                step.post_apply_hook(&mutation_root)?;

                let rec = AppliedStepRecord {
                    step_id: step.id().to_string(),
                    step_number: step.number(),
                    description: step.description().to_string(),
                    applied_at: now_iso8601(),
                    files_touched: changed.clone(),
                    has_backup: true,
                };
                state.applied_steps.insert(step.id().to_string(), rec);
                store.save_state(&state)?;
                store.append_event(
                    EventAction::Applied,
                    step.id(),
                    changed.clone(),
                    Some(summary),
                )?;

                report.applied.push(step.id().to_string());
                report.files_modified.extend(changed);
            }
        }
    }

    Ok(report)
}

pub fn rollback_to(
    opts: &MigrateOptions,
    to_selector: &str,
    dry_run: bool,
) -> Result<RollbackReport, MigrateError> {
    if !dry_run {
        require_root_if_live_system(opts)?;
    }

    let steps = opts.resolved_steps();
    let keep_up_to = parse_step_selector(&steps, to_selector, true)?;
    let store = LedgerStore::open(opts.scope, opts.resolve_state_dir())?;
    store.verify_events()?;
    let state = store.load_state()?;

    let target_ids: Vec<String> = state
        .applied_steps
        .values()
        .filter(|rec| rec.step_number > keep_up_to)
        .map(|rec| rec.step_id.clone())
        .collect();

    rollback_selected_ids(opts, &store, &steps, &target_ids, dry_run)
}

pub fn rollback_step(
    opts: &MigrateOptions,
    step_selector: &str,
    dry_run: bool,
) -> Result<RollbackReport, MigrateError> {
    if !dry_run {
        require_root_if_live_system(opts)?;
    }
    let steps = opts.resolved_steps();
    let num = parse_step_selector(&steps, step_selector, false)?;
    let store = LedgerStore::open(opts.scope, opts.resolve_state_dir())?;
    store.verify_events()?;
    let state = store.load_state()?;

    let Some(rec) = state.applied_steps.values().find(|r| r.step_number == num) else {
        return Err(MigrateError::InvalidInput(format!(
            "migration step '{step_selector}' is not currently applied"
        )));
    };
    let target_ids = vec![rec.step_id.clone()];
    rollback_selected_ids(opts, &store, &steps, &target_ids, dry_run)
}

fn rollback_selected_ids(
    opts: &MigrateOptions,
    store: &LedgerStore,
    steps: &[Box<dyn MigrationStepDef>],
    target_ids: &[String],
    dry_run: bool,
) -> Result<RollbackReport, MigrateError> {
    let mutation_root = opts.resolve_mutation_root();
    let mut state = store.load_state()?;
    let id_set: BTreeSet<&str> = target_ids.iter().map(String::as_str).collect();

    let mut ordered: Vec<AppliedStepRecord> = state
        .applied_steps
        .values()
        .filter(|rec| id_set.contains(rec.step_id.as_str()))
        .cloned()
        .collect();
    ordered.sort_by(|a, b| b.step_number.cmp(&a.step_number));

    let mut report = RollbackReport {
        scope: opts.scope,
        dry_run,
        rolled_back: Vec::new(),
        files_restored: Vec::new(),
    };

    for rec in ordered {
        if dry_run {
            report.rolled_back.push(rec.step_id.clone());
            report.files_restored.extend(rec.files_touched.clone());
            continue;
        }

        let restored = if rec.has_backup {
            let files = store.restore_backup(&rec.step_id, &mutation_root)?;
            if let Some(step_def) = steps.iter().find(|s| s.id() == rec.step_id) {
                step_def.post_rollback_hook(&mutation_root)?;
            }
            files
        } else {
            Vec::new()
        };

        state.applied_steps.remove(&rec.step_id);
        store.save_state(&state)?;
        store.append_event(
            EventAction::RolledBack,
            &rec.step_id,
            restored.clone(),
            Some(if rec.has_backup {
                "restored pre-image backup".to_string()
            } else {
                "cleared skipped step record".to_string()
            }),
        )?;

        report.rolled_back.push(rec.step_id);
        report.files_restored.extend(restored);
    }

    Ok(report)
}

pub fn verify_events(opts: &MigrateOptions) -> Result<VerifyEventsReport, MigrateError> {
    verify_events_in_dir(&opts.resolve_state_dir())
}

/// Resets user configuration back to Layer 1+2 defaults with pre-image backup in the migration ledger.
pub fn reset_user(opts: &MigrateOptions, dry_run: bool) -> Result<Vec<String>, MigrateError> {
    let user_cfg_root = opts.resolve_user_config_root();
    let user_state_dir = opts.resolve_user_state_dir();
    let layered_paths = LayeredConfigPaths::with_roots(&opts.target_root, &user_cfg_root);
    let mut touched = Vec::new();
    if layered_paths.user_config_toml.exists() {
        touched.push("solarui/config.toml".to_string());
    }
    if dry_run {
        return Ok(touched);
    }

    let store = LedgerStore::open(MigrationScope::User, user_state_dir)?;
    store.verify_events()?;
    let backup_id = format!("user_reset_{}", chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0));
    let rels: Vec<PathBuf> = vec![PathBuf::from("solarui/config.toml")];
    store.record_preimage_backup(&backup_id, &user_cfg_root, &rels)?;
    SolarConfig::reset_user_layer(&layered_paths)?;
    store.append_event(
        EventAction::UserReset,
        &backup_id,
        vec!["solarui/config.toml".to_string()],
        Some("reset user Layer 3 overrides to system/vendor base".to_string()),
    )?;
    Ok(vec!["solarui/config.toml".to_string()])
}

/// Runs automatic idempotent user migrations at session startup for the active user.
pub fn run_default_user_migrations() -> Result<ApplyReport, MigrateError> {
    let opts = MigrateOptions::user_default();
    apply(&opts, None, false)
}
