//! Pure garbage-collection planner (`gc_plan`) for BlazeOS generations.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::manifest::{GenerationStatus, GenerationSummary, RegistryIndex};

/// Default count of `GOOD` generations retained (includes active `GOOD`).
pub const DEFAULT_KEEP_GOOD: usize = 4;

/// Default count of failed/abandoned (`BAD` / `ROLLED_BACK`) generations retained for diagnostics.
pub const DEFAULT_KEEP_FAILED: usize = 2;

/// Retention policy passed to `plan_gc`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GcPolicy {
    pub keep_good: usize,
    pub keep_failed: usize,
}

impl Default for GcPolicy {
    fn default() -> Self {
        Self {
            keep_good: DEFAULT_KEEP_GOOD,
            keep_failed: DEFAULT_KEEP_FAILED,
        }
    }
}

/// Classification entry inside a `GcPlan`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GcDecision {
    pub id: String,
    pub status: GenerationStatus,
    pub layout_version: u32,
    pub created_at: String,
    pub reason: String,
}

/// Pure, side-effect-free garbage-collection plan computed from a `RegistryIndex`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GcPlan {
    pub keep_good_budget: usize,
    pub keep_failed_budget: usize,
    pub keep: Vec<GcDecision>,
    pub delete: Vec<GcDecision>,
    pub skipped_legacy: Vec<GcDecision>,
}

fn to_decision(summary: &GenerationSummary, reason: &str) -> GcDecision {
    GcDecision {
        id: summary.id.clone(),
        status: summary.status,
        layout_version: summary.layout_version,
        created_at: summary.created_at.clone(),
        reason: reason.to_owned(),
    }
}

fn sort_newest_first(items: &mut Vec<&GenerationSummary>) {
    items.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.id.cmp(&a.id))
    });
}

/// Computes a pure garbage-collection plan without mutating disk state.
///
/// Rules:
/// - Pre-migration (`layout_version < registry.layout_version`) entries go to `skipped_legacy`.
/// - `staging`, `pending_txn`, and `trial` are always kept and never count against `keep_good`.
/// - `active_good_id` and `current_boot_id` are always protected and count inside `keep_good`.
/// - `pinned` entries are always protected from deletion.
pub fn plan_gc(index: &RegistryIndex, policy: &GcPolicy) -> GcPlan {
    let mut keep = Vec::new();
    let mut delete = Vec::new();
    let mut skipped_legacy = Vec::new();

    let mut good_entries: Vec<&GenerationSummary> = Vec::new();
    let mut failed_entries: Vec<&GenerationSummary> = Vec::new();

    for entry in &index.generations {
        if entry.layout_version < index.layout_version {
            let reason = if entry.pinned {
                "pre-migration-layout-pinned"
            } else {
                "pre-migration-layout"
            };
            skipped_legacy.push(to_decision(entry, reason));
            continue;
        }

        if entry.status.is_in_flight() {
            keep.push(to_decision(entry, "active-or-pending"));
        } else if entry.status == GenerationStatus::Good {
            good_entries.push(entry);
        } else {
            failed_entries.push(entry);
        }
    }

    sort_newest_first(&mut good_entries);
    let mut kept_good_ids: HashSet<&str> = HashSet::new();
    let mut good_count = 0usize;

    // Protect active_good_id and current_boot_id first so they count inside keep_good.
    for entry in &good_entries {
        let is_active = index.active_good_id.as_deref() == Some(entry.id.as_str());
        let is_current = index.current_boot_id.as_deref() == Some(entry.id.as_str());
        if is_active || is_current {
            let reason = if is_active {
                "active-good"
            } else {
                "current-boot"
            };
            keep.push(to_decision(entry, reason));
            kept_good_ids.insert(entry.id.as_str());
            good_count += 1;
        }
    }

    for entry in &good_entries {
        if kept_good_ids.contains(entry.id.as_str()) {
            continue;
        }
        if good_count < policy.keep_good {
            keep.push(to_decision(entry, "within-keep-good-quota"));
            good_count += 1;
        } else if entry.pinned {
            keep.push(to_decision(entry, "pinned"));
        } else {
            delete.push(to_decision(entry, "exceeds-keep-good-quota"));
        }
    }

    sort_newest_first(&mut failed_entries);
    let mut failed_count = 0usize;
    for entry in failed_entries {
        let is_current = index.current_boot_id.as_deref() == Some(entry.id.as_str());
        if is_current {
            keep.push(to_decision(entry, "current-boot"));
        } else if failed_count < policy.keep_failed {
            keep.push(to_decision(entry, "within-keep-failed-quota"));
            failed_count += 1;
        } else if entry.pinned {
            keep.push(to_decision(entry, "pinned"));
        } else {
            delete.push(to_decision(entry, "exceeds-keep-failed-quota"));
        }
    }

    GcPlan {
        keep_good_budget: policy.keep_good,
        keep_failed_budget: policy.keep_failed,
        keep,
        delete,
        skipped_legacy,
    }
}
