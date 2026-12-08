//! Locked migration state, SHA-256 hash-chained `events.jsonl`, and atomic pre-image backups.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

use blaze_generations::events::GENESIS_HASH;
use blaze_generations::hash::sha256_bytes;
use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use solar_common::persistence::{atomic_write, open_lock};

use crate::error::MigrateError;

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MigrationScope {
    System,
    User,
}

impl MigrationScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EventAction {
    Applied,
    Skipped,
    RolledBack,
    UserReset,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedStepRecord {
    pub step_id: String,
    pub step_number: u32,
    pub description: String,
    pub applied_at: String,
    pub files_touched: Vec<String>,
    pub has_backup: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationState {
    pub schema_version: u32,
    pub scope: MigrationScope,
    pub applied_steps: BTreeMap<String, AppliedStepRecord>,
}

impl MigrationState {
    pub fn empty(scope: MigrationScope) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            scope,
            applied_steps: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupFileEntry {
    pub rel_path: String,
    pub existed: bool,
    pub mode: u32,
    pub sha256: Option<String>,
    pub backup_file: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupManifest {
    pub schema_version: u32,
    pub step_id: String,
    pub scope: MigrationScope,
    pub created_at: String,
    pub entries: Vec<BackupFileEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalMigrationEvent {
    pub seq: u64,
    pub timestamp: String,
    pub scope: MigrationScope,
    pub action: EventAction,
    pub step_id: String,
    pub files_changed: Vec<String>,
    pub detail: Option<String>,
    pub prev_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationEvent {
    pub seq: u64,
    pub timestamp: String,
    pub scope: MigrationScope,
    pub action: EventAction,
    pub step_id: String,
    pub files_changed: Vec<String>,
    pub detail: Option<String>,
    pub prev_hash: String,
    pub hash: String,
}

impl MigrationEvent {
    fn canonical_body(&self) -> CanonicalMigrationEvent {
        CanonicalMigrationEvent {
            seq: self.seq,
            timestamp: self.timestamp.clone(),
            scope: self.scope,
            action: self.action,
            step_id: self.step_id.clone(),
            files_changed: self.files_changed.clone(),
            detail: self.detail.clone(),
            prev_hash: self.prev_hash.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifyEventsReport {
    pub valid: bool,
    pub event_count: usize,
    pub last_seq: u64,
    pub last_hash: String,
}

pub fn sha256_hex(bytes: &[u8]) -> Result<String, MigrateError> {
    sha256_bytes(bytes).map_err(|e| MigrateError::Io(std::io::Error::other(e.to_string())))
}

pub fn now_iso8601() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

pub fn ensure_dir_mode(dir: &Path, mode: u32) -> Result<(), MigrateError> {
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(mode))?;
    Ok(())
}

/// Validates `rel` contains only normal components and resolves inside `root` without symlinks.
pub fn safe_join_regular(root: &Path, rel: &Path) -> Result<PathBuf, MigrateError> {
    if rel.is_absolute() {
        return Err(MigrateError::UnsafePath(format!(
            "relative target path expected, got absolute {}",
            rel.display()
        )));
    }
    let mut joined = root.to_path_buf();
    for comp in rel.components() {
        match comp {
            Component::Normal(part) => {
                joined.push(part);
                if let Ok(meta) = fs::symlink_metadata(&joined) {
                    if meta.file_type().is_symlink() {
                        return Err(MigrateError::UnsafePath(format!(
                            "refusing symlink path component {}",
                            joined.display()
                        )));
                    }
                }
            }
            Component::CurDir => {}
            _ => {
                return Err(MigrateError::UnsafePath(format!(
                    "unsafe path component in {}",
                    rel.display()
                )))
            }
        }
    }
    Ok(joined)
}

pub fn load_state_from_dir(scope: MigrationScope, state_dir: &Path) -> Result<MigrationState, MigrateError> {
    let path = state_dir.join("state.json");
    if !path.exists() {
        return Ok(MigrationState::empty(scope));
    }
    let raw = fs::read_to_string(&path)?;
    let state: MigrationState = serde_json::from_str(&raw)?;
    if state.scope != scope {
        return Err(MigrateError::InvalidInput(format!(
            "ledger scope mismatch: expected {:?}, found {:?}",
            scope, state.scope
        )));
    }
    Ok(state)
}

pub fn verify_events_in_dir(state_dir: &Path) -> Result<VerifyEventsReport, MigrateError> {
    let path = state_dir.join("events.jsonl");
    if !path.exists() {
        return Ok(VerifyEventsReport {
            valid: true,
            event_count: 0,
            last_seq: 0,
            last_hash: GENESIS_HASH.to_string(),
        });
    }

    let file = File::open(&path)?;
    let reader = BufReader::new(file);
    let mut expected_seq = 1u64;
    let mut expected_prev = GENESIS_HASH.to_string();
    let mut count = 0usize;

    for (idx, line_res) in reader.lines().enumerate() {
        let line = line_res?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let event: MigrationEvent = serde_json::from_str(trimmed).map_err(|err| {
            MigrateError::AuditTampered(format!("line {}: invalid JSON: {err}", idx + 1))
        })?;
        if event.seq != expected_seq {
            return Err(MigrateError::AuditTampered(format!(
                "line {}: expected seq {expected_seq}, got {}",
                idx + 1,
                event.seq
            )));
        }
        if event.prev_hash != expected_prev {
            return Err(MigrateError::AuditTampered(format!(
                "line {}: prev_hash mismatch at seq {}",
                idx + 1,
                event.seq
            )));
        }
        let canonical_bytes = serde_json::to_vec(&event.canonical_body())?;
        let computed = sha256_hex(&canonical_bytes)?;
        if event.hash != computed {
            return Err(MigrateError::AuditTampered(format!(
                "line {}: hash mismatch at seq {}",
                idx + 1,
                event.seq
            )));
        }
        expected_prev = event.hash;
        expected_seq += 1;
        count += 1;
    }

    Ok(VerifyEventsReport {
        valid: true,
        event_count: count,
        last_seq: expected_seq - 1,
        last_hash: expected_prev,
    })
}

pub struct LedgerStore {
    pub scope: MigrationScope,
    pub state_dir: PathBuf,
    lock_file: File,
}

impl LedgerStore {
    pub fn open(scope: MigrationScope, state_dir: PathBuf) -> Result<Self, MigrateError> {
        let dir_mode = match scope {
            MigrationScope::System => 0o755,
            MigrationScope::User => 0o700,
        };
        ensure_dir_mode(&state_dir, dir_mode)?;
        let backups_dir = state_dir.join("backups");
        ensure_dir_mode(&backups_dir, 0o700)?;

        let lock_path = state_dir.join("migrations.lock");
        let lock_file = open_lock(&lock_path)?;
        lock_file.lock()?;

        Ok(Self {
            scope,
            state_dir,
            lock_file,
        })
    }

    pub fn state_path(&self) -> PathBuf {
        self.state_dir.join("state.json")
    }

    pub fn events_path(&self) -> PathBuf {
        self.state_dir.join("events.jsonl")
    }

    pub fn step_backup_dir(&self, step_id: &str) -> PathBuf {
        self.state_dir.join("backups").join(step_id)
    }

    pub fn load_state(&self) -> Result<MigrationState, MigrateError> {
        load_state_from_dir(self.scope, &self.state_dir)
    }

    pub fn save_state(&self, state: &MigrationState) -> Result<(), MigrateError> {
        let _ = &self.lock_file;
        let mut bytes = serde_json::to_vec_pretty(state)?;
        bytes.push(b'\n');
        atomic_write(&self.state_path(), &bytes)?;
        Ok(())
    }

    pub fn verify_events(&self) -> Result<VerifyEventsReport, MigrateError> {
        verify_events_in_dir(&self.state_dir)
    }

    pub fn append_event(
        &self,
        action: EventAction,
        step_id: &str,
        files_changed: Vec<String>,
        detail: Option<String>,
    ) -> Result<MigrationEvent, MigrateError> {
        let verified = self.verify_events()?;
        let body = CanonicalMigrationEvent {
            seq: verified.last_seq + 1,
            timestamp: now_iso8601(),
            scope: self.scope,
            action,
            step_id: step_id.to_string(),
            files_changed,
            detail,
            prev_hash: verified.last_hash,
        };
        let canonical_bytes = serde_json::to_vec(&body)?;
        let hash = sha256_hex(&canonical_bytes)?;
        let full = MigrationEvent {
            seq: body.seq,
            timestamp: body.timestamp,
            scope: body.scope,
            action: body.action,
            step_id: body.step_id,
            files_changed: body.files_changed,
            detail: body.detail,
            prev_hash: body.prev_hash,
            hash,
        };

        let line = serde_json::to_string(&full)? + "\n";
        let path = self.events_path();
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(&path)?;
        f.write_all(line.as_bytes())?;
        f.sync_all()?;
        Ok(full)
    }

    /// Captures SHA-256 pre-image backups before modifying or deleting files in `targets`.
    pub fn record_preimage_backup(
        &self,
        step_id: &str,
        root: &Path,
        rel_targets: &[PathBuf],
    ) -> Result<BackupManifest, MigrateError> {
        let step_dir = self.step_backup_dir(step_id);
        let files_dir = step_dir.join("files");
        if step_dir.exists() {
            fs::remove_dir_all(&step_dir)?;
        }
        ensure_dir_mode(&step_dir, 0o700)?;
        ensure_dir_mode(&files_dir, 0o700)?;

        let mut entries = Vec::with_capacity(rel_targets.len());
        for (idx, rel) in rel_targets.iter().enumerate() {
            let full_path = safe_join_regular(root, rel)?;
            let rel_str = rel.to_string_lossy().to_string();
            match fs::symlink_metadata(&full_path) {
                Ok(meta) => {
                    if !meta.file_type().is_file() {
                        return Err(MigrateError::UnsafePath(format!(
                            "expected regular file at {}",
                            full_path.display()
                        )));
                    }
                    let mode = meta.permissions().mode() & 0o7777;
                    let bytes = fs::read(&full_path)?;
                    let sha = sha256_hex(&bytes)?;
                    let bak_rel = format!("files/{idx:02}.bak");
                    let bak_abs = step_dir.join(&bak_rel);
                    atomic_write(&bak_abs, &bytes)?;
                    fs::set_permissions(&bak_abs, fs::Permissions::from_mode(0o600))?;
                    entries.push(BackupFileEntry {
                        rel_path: rel_str,
                        existed: true,
                        mode,
                        sha256: Some(sha),
                        backup_file: Some(bak_rel),
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    entries.push(BackupFileEntry {
                        rel_path: rel_str,
                        existed: false,
                        mode: 0o644,
                        sha256: None,
                        backup_file: None,
                    });
                }
                Err(e) => return Err(MigrateError::Io(e)),
            }
        }

        let manifest = BackupManifest {
            schema_version: SCHEMA_VERSION,
            step_id: step_id.to_string(),
            scope: self.scope,
            created_at: now_iso8601(),
            entries,
        };
        let mut manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
        manifest_bytes.push(b'\n');
        let manifest_path = step_dir.join("backup-manifest.json");
        atomic_write(&manifest_path, &manifest_bytes)?;
        fs::set_permissions(&manifest_path, fs::Permissions::from_mode(0o600))?;
        Ok(manifest)
    }

    /// Verifies and restores pre-image files for `step_id` back under `root`.
    pub fn restore_backup(&self, step_id: &str, root: &Path) -> Result<Vec<String>, MigrateError> {
        let step_dir = self.step_backup_dir(step_id);
        let manifest_path = step_dir.join("backup-manifest.json");
        let raw = fs::read_to_string(&manifest_path).map_err(|err| {
            MigrateError::BackupIntegrity(format!(
                "missing backup manifest for {step_id}: {err}"
            ))
        })?;
        let manifest: BackupManifest = serde_json::from_str(&raw)?;
        let mut restored_files = Vec::new();

        // First pass: verify all backup blobs before touching target files.
        let mut verified_blobs = Vec::with_capacity(manifest.entries.len());
        for entry in &manifest.entries {
            let rel = Path::new(&entry.rel_path);
            let target_abs = safe_join_regular(root, rel)?;
            if entry.existed {
                let bak_rel = entry.backup_file.as_deref().ok_or_else(|| {
                    MigrateError::BackupIntegrity(format!(
                        "{step_id}: missing backup_file for {}",
                        entry.rel_path
                    ))
                })?;
                let expected_sha = entry.sha256.as_deref().ok_or_else(|| {
                    MigrateError::BackupIntegrity(format!(
                        "{step_id}: missing sha256 for {}",
                        entry.rel_path
                    ))
                })?;
                let bak_abs = safe_join_regular(&step_dir, Path::new(bak_rel))?;
                let bytes = fs::read(&bak_abs)?;
                let actual_sha = sha256_hex(&bytes)?;
                if actual_sha != expected_sha {
                    return Err(MigrateError::BackupIntegrity(format!(
                        "{step_id}: SHA-256 mismatch for {}: expected {expected_sha}, got {actual_sha}",
                        entry.rel_path
                    )));
                }
                verified_blobs.push((target_abs, entry.clone(), Some(bytes)));
            } else {
                verified_blobs.push((target_abs, entry.clone(), None));
            }
        }

        // Second pass: restore verified content atomically.
        for (target_abs, entry, bytes_opt) in verified_blobs {
            match bytes_opt {
                Some(bytes) => {
                    atomic_write(&target_abs, &bytes)?;
                    fs::set_permissions(&target_abs, fs::Permissions::from_mode(entry.mode))?;
                }
                None => match fs::symlink_metadata(&target_abs) {
                    Ok(meta) if meta.file_type().is_file() => fs::remove_file(&target_abs)?,
                    _ => {}
                },
            }
            restored_files.push(entry.rel_path);
        }

        Ok(restored_files)
    }
}
