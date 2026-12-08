//! Data models, schema v1 validation, and status state machine for system generations.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::error::RegistryError;

/// Current persisted schema version for `registry.json` and `manifest.json`.
pub const SCHEMA_VERSION: u32 = 1;

/// Maximum allowed length for a generation identifier.
pub const MAX_ID_LEN: usize = 128;

/// Lifecycle state of a BlazeOS system generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GenerationStatus {
    Staging,
    PendingTxn,
    Trial,
    Good,
    Bad,
    RolledBack,
}

impl GenerationStatus {
    /// Returns `true` if transitioning from `self` to `target` is valid.
    pub fn can_transition_to(self, target: Self) -> bool {
        matches!(
            (self, target),
            (Self::Staging, Self::PendingTxn | Self::Bad)
                | (Self::PendingTxn, Self::Trial | Self::Bad)
                | (Self::Trial, Self::Good | Self::Bad)
                | (Self::Good, Self::RolledBack)
        )
    }

    /// Returns `true` for active or in-progress states protected from garbage collection.
    pub fn is_in_flight(self) -> bool {
        matches!(self, Self::Staging | Self::PendingTxn | Self::Trial)
    }
}

impl fmt::Display for GenerationStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Self::Staging => "staging",
            Self::PendingTxn => "pending_txn",
            Self::Trial => "trial",
            Self::Good => "good",
            Self::Bad => "bad",
            Self::RolledBack => "rolled_back",
        };
        f.write_str(s)
    }
}

impl FromStr for GenerationStatus {
    type Err = RegistryError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "staging" => Ok(Self::Staging),
            "pending_txn" | "pending-txn" => Ok(Self::PendingTxn),
            "trial" => Ok(Self::Trial),
            "good" => Ok(Self::Good),
            "bad" => Ok(Self::Bad),
            "rolled_back" | "rolled-back" => Ok(Self::RolledBack),
            other => Err(RegistryError::Validation(format!(
                "unknown generation status: {other}"
            ))),
        }
    }
}

/// Origin reason for creating a generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GenerationReason {
    DnfOfflineUpgrade,
    DnfUpgrade,
    Manual,
    AiAction,
    Migration,
    Initial,
    Recovery,
}

impl fmt::Display for GenerationReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Self::DnfOfflineUpgrade => "dnf-offline-upgrade",
            Self::DnfUpgrade => "dnf-upgrade",
            Self::Manual => "manual",
            Self::AiAction => "ai-action",
            Self::Migration => "migration",
            Self::Initial => "initial",
            Self::Recovery => "recovery",
        };
        f.write_str(s)
    }
}

impl FromStr for GenerationReason {
    type Err = RegistryError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "dnf-offline-upgrade" => Ok(Self::DnfOfflineUpgrade),
            "dnf-upgrade" => Ok(Self::DnfUpgrade),
            "manual" => Ok(Self::Manual),
            "ai-action" => Ok(Self::AiAction),
            "migration" => Ok(Self::Migration),
            "initial" => Ok(Self::Initial),
            "recovery" => Ok(Self::Recovery),
            other => Err(RegistryError::Validation(format!(
                "unknown generation reason: {other}"
            ))),
        }
    }
}

/// Pinned kernel and initramfs artifact metadata for a generation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KernelArtifact {
    pub version: String,
    pub vmlinuz_path: String,
    pub vmlinuz_sha256: String,
    pub initramfs_path: String,
    pub initramfs_sha256: String,
    pub bls_entry_id: String,
}

/// Complete manifest stored in `<root>/<id>/manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub schema_version: u32,
    pub id: String,
    pub layout_version: u32,
    pub created_at: String,
    pub parent_id: Option<String>,
    pub reason: GenerationReason,
    pub status: GenerationStatus,
    pub boot_attempts: u32,
    pub max_boot_attempts: u32,
    pub pinned: bool,
    pub root_snapshot: String,
    pub excluded_subvolumes: Vec<String>,
    pub artifacts: Vec<KernelArtifact>,
    pub active_kernel: Option<String>,
    pub package_set_sha256: Option<String>,
    pub blaze_packages: BTreeMap<String, String>,
    pub ai_transaction_id: Option<String>,
    pub notes: Option<String>,
}

/// Summary record mirrored in `registry.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenerationSummary {
    pub id: String,
    pub status: GenerationStatus,
    pub layout_version: u32,
    pub created_at: String,
    pub pinned: bool,
    pub boot_attempts: u32,
    pub max_boot_attempts: u32,
}

impl From<&Manifest> for GenerationSummary {
    fn from(m: &Manifest) -> Self {
        Self {
            id: m.id.clone(),
            status: m.status,
            layout_version: m.layout_version,
            created_at: m.created_at.clone(),
            pinned: m.pinned,
            boot_attempts: m.boot_attempts,
            max_boot_attempts: m.max_boot_attempts,
        }
    }
}

/// Global generation index stored in `<root>/registry.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryIndex {
    pub schema_version: u32,
    pub layout_version: u32,
    pub active_good_id: Option<String>,
    pub current_boot_id: Option<String>,
    pub last_rollback_at: Option<String>,
    pub generations: Vec<GenerationSummary>,
}

impl RegistryIndex {
    /// Creates an empty schema v1 registry index for `layout_version`.
    pub fn new(layout_version: u32) -> Result<Self, RegistryError> {
        if layout_version < 1 {
            return Err(RegistryError::Validation(
                "layout_version must be >= 1".into(),
            ));
        }
        Ok(Self {
            schema_version: SCHEMA_VERSION,
            layout_version,
            active_good_id: None,
            current_boot_id: None,
            last_rollback_at: None,
            generations: Vec::new(),
        })
    }

    /// Validates `registry.json` invariants.
    pub fn validate(&self) -> Result<(), RegistryError> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(RegistryError::Validation(format!(
                "unsupported registry schema_version: {}",
                self.schema_version
            )));
        }
        if self.layout_version < 1 {
            return Err(RegistryError::Validation(
                "registry layout_version must be >= 1".into(),
            ));
        }
        if let Some(ref ts) = self.last_rollback_at {
            validate_rfc3339(ts)?;
        }
        if let Some(ref active) = self.active_good_id {
            validate_gen_id(active)?;
        }
        if let Some(ref current) = self.current_boot_id {
            validate_gen_id(current)?;
        }
        for summary in &self.generations {
            validate_gen_id(&summary.id)?;
            validate_rfc3339(&summary.created_at)?;
            if summary.layout_version < 1 {
                return Err(RegistryError::Validation(format!(
                    "generation {} has invalid layout_version 0",
                    summary.id
                )));
            }
            if summary.max_boot_attempts < 1 {
                return Err(RegistryError::Validation(format!(
                    "generation {} must have max_boot_attempts >= 1",
                    summary.id
                )));
            }
        }
        Ok(())
    }

    /// Inserts or replaces a summary entry in `generations`.
    pub fn upsert_summary(&mut self, summary: GenerationSummary) {
        if let Some(existing) = self.generations.iter_mut().find(|g| g.id == summary.id) {
            *existing = summary;
        } else {
            self.generations.push(summary);
        }
    }
}

/// Validates a generation identifier against path-traversal and charset rules.
pub fn validate_gen_id(id: &str) -> Result<(), RegistryError> {
    if id.is_empty() || id.len() > MAX_ID_LEN {
        return Err(RegistryError::Validation(format!(
            "generation id must be 1..={MAX_ID_LEN} bytes"
        )));
    }
    if id == "." || id == ".." || id.contains("..") || id.contains('/') || id.contains('\\') {
        return Err(RegistryError::Validation(format!(
            "generation id contains forbidden path tokens: {id}"
        )));
    }
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(RegistryError::Validation(format!(
            "generation id contains invalid characters (allowed [A-Za-z0-9._-]): {id}"
        )));
    }
    Ok(())
}

/// Validates that `ts` is a valid RFC 3339 UTC timestamp string.
pub fn validate_rfc3339(ts: &str) -> Result<DateTime<Utc>, RegistryError> {
    DateTime::parse_from_rfc3339(ts)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|err| RegistryError::Validation(format!("invalid RFC 3339 timestamp '{ts}': {err}")))
}

impl Manifest {
    /// Validates all schema and consistency invariants on the manifest.
    pub fn validate(&self) -> Result<(), RegistryError> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(RegistryError::Validation(format!(
                "unsupported manifest schema_version: {}",
                self.schema_version
            )));
        }
        validate_gen_id(&self.id)?;
        if self.layout_version < 1 {
            return Err(RegistryError::Validation(
                "layout_version must be >= 1".into(),
            ));
        }
        validate_rfc3339(&self.created_at)?;
        if let Some(ref parent) = self.parent_id {
            validate_gen_id(parent)?;
            if parent == &self.id {
                return Err(RegistryError::Validation(
                    "parent_id cannot reference the generation itself".into(),
                ));
            }
        }
        if self.max_boot_attempts < 1 {
            return Err(RegistryError::Validation(
                "max_boot_attempts must be >= 1".into(),
            ));
        }
        if self.root_snapshot.trim().is_empty() || self.root_snapshot.contains('\0') {
            return Err(RegistryError::Validation(
                "root_snapshot must be a non-empty valid path".into(),
            ));
        }
        for art in &self.artifacts {
            if art.version.trim().is_empty()
                || art.vmlinuz_path.trim().is_empty()
                || art.initramfs_path.trim().is_empty()
                || art.bls_entry_id.trim().is_empty()
                || art.vmlinuz_path.contains('\0')
                || art.initramfs_path.contains('\0')
            {
                return Err(RegistryError::Validation(
                    "kernel artifact entry contains empty or invalid fields".into(),
                ));
            }
        }
        if let Some(ref active) = self.active_kernel {
            if active.trim().is_empty() {
                return Err(RegistryError::Validation(
                    "active_kernel cannot be empty whitespace when set".into(),
                ));
            }
            if self.status == GenerationStatus::Trial
                && !self.artifacts.iter().any(|art| art.version == *active)
            {
                return Err(RegistryError::Validation(format!(
                    "trial generation {} active_kernel '{}' missing from artifacts",
                    self.id, active
                )));
            }
        }
        if self.status == GenerationStatus::Trial && self.boot_attempts > self.max_boot_attempts {
            return Err(RegistryError::Validation(format!(
                "generation {} boot_attempts ({}) exceeds max_boot_attempts ({})",
                self.id, self.boot_attempts, self.max_boot_attempts
            )));
        }
        Ok(())
    }
}
