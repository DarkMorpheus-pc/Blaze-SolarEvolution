//! Append-only SHA-256 hash-chained audit ledger (`events.jsonl`), locked operation records,
//! component-by-component symlink guards, and atomic pre-image backup/restore.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{symlink, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::path::{Component, Path, PathBuf};

use blaze_config_migrate::MigrationScope;
use blaze_generations::events::GENESIS_HASH;
use blaze_generations::hash::sha256_bytes;
use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use solar_common::persistence::{atomic_write, open_lock};

use crate::error::DoctorError;

pub const AUDIT_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DoctorEventAction {
    FixApplied,
    FixFailedRolledBack,
    FixUndone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BackupItem {
    RegularFile {
        anchor_root: String,
        abs_path: String,
        existed: bool,
        mode: u32,
        sha256: Option<String>,
        blob_file: Option<String>,
    },
    Symlink {
        anchor_root: String,
        abs_path: String,
        existed: bool,
        link_target: Option<String>,
    },
    ModeOnly {
        anchor_root: String,
        abs_path: String,
        previous_mode: u32,
    },
    ConfigMigration {
        scope: MigrationScope,
        applied_steps: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationManifest {
    pub schema_version: u32,
    pub op_id: String,
    pub check_id: String,
    pub remediation_id: String,
    pub created_at: String,
    pub actor_uid: u32,
    pub auth_method: String,
    pub undone: bool,
    pub undone_at: Option<String>,
    pub items: Vec<BackupItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalDoctorEvent {
    pub seq: u64,
    pub timestamp: String,
    pub op_id: String,
    pub action: DoctorEventAction,
    pub check_id: String,
    pub remediation_id: String,
    pub actor_uid: u32,
    pub auth_method: String,
    pub files_touched: Vec<String>,
    pub detail: Option<String>,
    pub prev_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorAuditEvent {
    pub seq: u64,
    pub timestamp: String,
    pub op_id: String,
    pub action: DoctorEventAction,
    pub check_id: String,
    pub remediation_id: String,
    pub actor_uid: u32,
    pub auth_method: String,
    pub files_touched: Vec<String>,
    pub detail: Option<String>,
    pub prev_hash: String,
    pub hash: String,
}

impl DoctorAuditEvent {
    fn canonical_body(&self) -> CanonicalDoctorEvent {
        CanonicalDoctorEvent {
            seq: self.seq,
            timestamp: self.timestamp.clone(),
            op_id: self.op_id.clone(),
            action: self.action,
            check_id: self.check_id.clone(),
            remediation_id: self.remediation_id.clone(),
            actor_uid: self.actor_uid,
            auth_method: self.auth_method.clone(),
            files_touched: self.files_touched.clone(),
            detail: self.detail.clone(),
            prev_hash: self.prev_hash.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditVerifyReport {
    pub doctor_dir: String,
    pub valid: bool,
    pub event_count: usize,
    pub last_seq: u64,
    pub last_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryReport {
    pub doctor_dir: String,
    pub audit_valid: bool,
    pub events: Vec<DoctorAuditEvent>,
}

pub fn sha256_hex(bytes: &[u8]) -> Result<String, DoctorError> {
    sha256_bytes(bytes).map_err(|e| DoctorError::Io(std::io::Error::other(e.to_string())))
}

pub fn now_utc_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// Validates every component between `anchor` and `target` without following any intermediate symlink.
/// If `allow_leaf_symlink` is false, also rejects a symlink at the final leaf path.
pub fn guard_path_under_anchor(
    anchor: &Path,
    target: &Path,
    allow_leaf_symlink: bool,
) -> Result<(), DoctorError> {
    let rel = target.strip_prefix(anchor).map_err(|_| {
        DoctorError::Validation(format!(
            "target path {} escapes expected anchor {}",
            target.display(),
            anchor.display()
        ))
    })?;
    let comps: Vec<Component<'_>> = rel.components().collect();
    let mut cur = anchor.to_path_buf();
    for (idx, comp) in comps.iter().enumerate() {
        let is_last = idx + 1 == comps.len();
        match comp {
            Component::Normal(seg) => {
                cur.push(seg);
                match fs::symlink_metadata(&cur) {
                    Ok(meta) => {
                        if meta.file_type().is_symlink() && !(is_last && allow_leaf_symlink) {
                            return Err(DoctorError::Validation(format!(
                                "refusing to traverse or mutate symlink path {}",
                                cur.display()
                            )));
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(DoctorError::Io(e)),
                }
            }
            Component::CurDir => {}
            _ => {
                return Err(DoctorError::Validation(format!(
                    "unsafe path component in {}",
                    target.display()
                )));
            }
        }
    }
    Ok(())
}

/// Ensures directory exists with strict private `0700` permissions (never following symlinks).
pub fn ensure_private_dir(dir: &Path) -> Result<(), DoctorError> {
    if let Ok(meta) = fs::symlink_metadata(dir) {
        if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
            return Err(DoctorError::Validation(format!(
                "refusing non-directory or symlink ledger dir {}",
                dir.display()
            )));
        }
    }
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

/// Atomically writes a private `0600` file via temp+sync+rename.
pub fn atomic_write_private(path: &Path, bytes: &[u8]) -> Result<(), DoctorError> {
    let parent = path
        .parent()
        .ok_or_else(|| DoctorError::Validation(format!("missing parent for {}", path.display())))?;
    ensure_private_dir(parent)?;
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(DoctorError::Validation(format!(
                "refusing to overwrite symlink {}",
                path.display()
            )));
        }
    }
    atomic_write(path, bytes)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(())
}

pub fn validate_op_id(op_id: &str) -> Result<(), DoctorError> {
    if op_id.is_empty()
        || op_id.len() > 96
        || !op_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(DoctorError::Validation(format!("invalid operation id '{op_id}'")));
    }
    Ok(())
}

fn parse_events_readonly(
    events_path: &Path,
) -> Result<(Vec<DoctorAuditEvent>, u64, String), DoctorError> {
    let meta = match fs::symlink_metadata(events_path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok((Vec::new(), 0, GENESIS_HASH.to_owned()));
        }
        Err(e) => return Err(DoctorError::Io(e)),
    };
    if !meta.file_type().is_file() {
        return Err(DoctorError::AuditIntegrity(format!(
            "{} is not a regular file",
            events_path.display()
        )));
    }
    let file = File::open(events_path)?;
    let reader = BufReader::new(file);
    let mut events = Vec::new();
    let mut expected_seq = 1u64;
    let mut expected_prev = GENESIS_HASH.to_owned();

    for (idx, line_res) in reader.lines().enumerate() {
        let line_no = idx + 1;
        let line = line_res?;
        if line.trim().is_empty() {
            return Err(DoctorError::AuditIntegrity(format!(
                "unexpected blank line at {}:{}",
                events_path.display(),
                line_no
            )));
        }
        let ev: DoctorAuditEvent = serde_json::from_str(&line).map_err(|e| {
            DoctorError::AuditIntegrity(format!(
                "malformed JSON event at {}:{}: {e}",
                events_path.display(),
                line_no
            ))
        })?;
        if ev.seq != expected_seq {
            return Err(DoctorError::AuditIntegrity(format!(
                "sequence gap at line {line_no}: expected {}, found {}",
                expected_seq, ev.seq
            )));
        }
        if ev.prev_hash != expected_prev {
            return Err(DoctorError::AuditIntegrity(format!(
                "prev_hash mismatch at seq {}: expected {expected_prev}, found {}",
                ev.seq, ev.prev_hash
            )));
        }
        let body = ev.canonical_body();
        let canonical = serde_json::to_vec(&body)?;
        let expected_hash = sha256_hex(&canonical)?;
        if ev.hash != expected_hash {
            return Err(DoctorError::AuditIntegrity(format!(
                "hash mismatch at seq {}: expected {expected_hash}, found {}",
                ev.seq, ev.hash
            )));
        }
        expected_prev = ev.hash.clone();
        expected_seq += 1;
        events.push(ev);
    }

    let last_seq = events.last().map(|e| e.seq).unwrap_or(0);
    Ok((events, last_seq, expected_prev))
}

/// Verifies the append-only SHA-256 hash chain of `<doctor_dir>/events.jsonl` in read-only mode.
pub fn verify_audit_chain(doctor_dir: &Path) -> Result<AuditVerifyReport, DoctorError> {
    let events_path = doctor_dir.join("events.jsonl");
    let (events, last_seq, last_hash) = parse_events_readonly(&events_path)?;
    Ok(AuditVerifyReport {
        doctor_dir: doctor_dir.display().to_string(),
        valid: true,
        event_count: events.len(),
        last_seq,
        last_hash,
    })
}

/// Reads `<doctor_dir>/events.jsonl` in lockless read-only mode after verifying its hash chain.
pub fn read_audit_history(doctor_dir: &Path) -> Result<HistoryReport, DoctorError> {
    let events_path = doctor_dir.join("events.jsonl");
    let (events, _, _) = parse_events_readonly(&events_path)?;
    Ok(HistoryReport {
        doctor_dir: doctor_dir.display().to_string(),
        audit_valid: true,
        events,
    })
}

/// Exclusive `flock`-protected ledger handle for mutating `fix` and `undo` operations.
pub struct DoctorLedger {
    dir: PathBuf,
    _lock: File,
}

impl DoctorLedger {
    pub fn open_exclusive(dir: &Path) -> Result<Self, DoctorError> {
        ensure_private_dir(dir)?;
        ensure_private_dir(&dir.join("operations"))?;
        let lock_path = dir.join("doctor.lock");
        let lock = open_lock(&lock_path)?;
        fs::set_permissions(&lock_path, fs::Permissions::from_mode(0o600))?;
        let fd = lock.as_raw_fd();
        loop {
            let rc = unsafe { libc::flock(fd, libc::LOCK_EX) };
            if rc == 0 {
                break;
            }
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() != Some(libc::EINTR) {
                return Err(DoctorError::Io(err));
            }
        }
        // Fail fast if existing audit chain was tampered with before writing anything new.
        let _ = parse_events_readonly(&dir.join("events.jsonl"))?;
        Ok(Self {
            dir: dir.to_path_buf(),
            _lock: lock,
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn op_dir(&self, op_id: &str) -> Result<PathBuf, DoctorError> {
        validate_op_id(op_id)?;
        Ok(self.dir.join("operations").join(op_id))
    }

    pub fn generate_op_id(&self, check_id: &str) -> String {
        let slug = check_id.to_ascii_lowercase().replace('-', "");
        let stamp = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
        let base = format!("op-{stamp}-{slug}");
        let ops_root = self.dir.join("operations");
        if !ops_root.join(&base).exists() {
            return base;
        }
        for n in 1..=999 {
            let cand = format!("{base}-{n}");
            if !ops_root.join(&cand).exists() {
                return cand;
            }
        }
        format!("{base}-{}", std::process::id())
    }

    pub fn save_manifest(&self, manifest: &OperationManifest) -> Result<(), DoctorError> {
        let op_dir = self.op_dir(&manifest.op_id)?;
        ensure_private_dir(&op_dir)?;
        let bytes = serde_json::to_vec_pretty(manifest)?;
        let mut out = bytes;
        out.push(b'\n');
        atomic_write_private(&op_dir.join("manifest.json"), &out)
    }

    pub fn load_manifest(&self, op_id: &str) -> Result<OperationManifest, DoctorError> {
        let op_dir = self.op_dir(op_id)?;
        let path = op_dir.join("manifest.json");
        if !path.is_file() {
            return Err(DoctorError::UnknownOperationId(op_id.to_owned()));
        }
        let raw = fs::read(&path)?;
        Ok(serde_json::from_slice(&raw)?)
    }

    pub fn append_event(
        &self,
        op_id: &str,
        action: DoctorEventAction,
        check_id: &str,
        remediation_id: &str,
        actor_uid: u32,
        auth_method: &str,
        files_touched: Vec<String>,
        detail: Option<String>,
    ) -> Result<DoctorAuditEvent, DoctorError> {
        let events_path = self.dir.join("events.jsonl");
        let (_, last_seq, prev_hash) = parse_events_readonly(&events_path)?;
        let seq = last_seq + 1;
        let timestamp = now_utc_iso();
        let body = CanonicalDoctorEvent {
            seq,
            timestamp: timestamp.clone(),
            op_id: op_id.to_owned(),
            action,
            check_id: check_id.to_owned(),
            remediation_id: remediation_id.to_owned(),
            actor_uid,
            auth_method: auth_method.to_owned(),
            files_touched: files_touched.clone(),
            detail: detail.clone(),
            prev_hash: prev_hash.clone(),
        };
        let canonical = serde_json::to_vec(&body)?;
        let hash = sha256_hex(&canonical)?;
        let full = DoctorAuditEvent {
            seq,
            timestamp,
            op_id: op_id.to_owned(),
            action,
            check_id: check_id.to_owned(),
            remediation_id: remediation_id.to_owned(),
            actor_uid,
            auth_method: auth_method.to_owned(),
            files_touched,
            detail,
            prev_hash,
            hash,
        };
        let mut line = serde_json::to_string(&full)?;
        line.push('\n');

        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&events_path)?;
        if !file.metadata()?.file_type().is_file() {
            return Err(DoctorError::AuditIntegrity(format!(
                "{} is not a regular file",
                events_path.display()
            )));
        }
        fs::set_permissions(&events_path, fs::Permissions::from_mode(0o600))?;
        file.write_all(line.as_bytes())?;
        file.sync_all()?;
        if let Some(parent) = events_path.parent() {
            if let Ok(d) = File::open(parent) {
                let _ = d.sync_all();
            }
        }
        Ok(full)
    }
}

/// Captures pre-image backups inside `<op_dir>/blobs/` before mutation begins.
pub struct BackupBuilder {
    op_dir: PathBuf,
    blobs_dir: PathBuf,
    next_blob_idx: usize,
    items: Vec<BackupItem>,
}

impl BackupBuilder {
    pub fn new(op_dir: PathBuf) -> Result<Self, DoctorError> {
        ensure_private_dir(&op_dir)?;
        let blobs_dir = op_dir.join("blobs");
        ensure_private_dir(&blobs_dir)?;
        Ok(Self {
            op_dir,
            blobs_dir,
            next_blob_idx: 0,
            items: Vec::new(),
        })
    }

    pub fn op_dir(&self) -> &Path {
        &self.op_dir
    }

    pub fn backup_regular_file(&mut self, anchor: &Path, target: &Path) -> Result<(), DoctorError> {
        guard_path_under_anchor(anchor, target, false)?;
        let abs = target.to_string_lossy().into_owned();
        let anchor_str = anchor.to_string_lossy().into_owned();
        if self
            .items
            .iter()
            .any(|i| matches!(i, BackupItem::RegularFile { abs_path, .. } if abs_path == &abs))
        {
            return Ok(());
        }
        match fs::symlink_metadata(target) {
            Ok(meta) => {
                if !meta.file_type().is_file() {
                    return Err(DoctorError::Validation(format!(
                        "expected regular file for backup at {}",
                        target.display()
                    )));
                }
                let mode = meta.permissions().mode() & 0o7777;
                let bytes = fs::read(target)?;
                let sha = sha256_hex(&bytes)?;
                self.next_blob_idx += 1;
                let blob_name = format!("{:04}.bak", self.next_blob_idx);
                atomic_write_private(&self.blobs_dir.join(&blob_name), &bytes)?;
                self.items.push(BackupItem::RegularFile {
                    anchor_root: anchor_str,
                    abs_path: abs,
                    existed: true,
                    mode,
                    sha256: Some(sha),
                    blob_file: Some(blob_name),
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.items.push(BackupItem::RegularFile {
                    anchor_root: anchor_str,
                    abs_path: abs,
                    existed: false,
                    mode: 0o644,
                    sha256: None,
                    blob_file: None,
                });
            }
            Err(e) => return Err(DoctorError::Io(e)),
        }
        Ok(())
    }

    pub fn record_new_regular_file_if_untracked(&mut self, anchor: &Path, target: &Path) {
        let abs = target.to_string_lossy().into_owned();
        if self
            .items
            .iter()
            .any(|i| matches!(i, BackupItem::RegularFile { abs_path, .. } if abs_path == &abs))
        {
            return;
        }
        self.items.push(BackupItem::RegularFile {
            anchor_root: anchor.to_string_lossy().into_owned(),
            abs_path: abs,
            existed: false,
            mode: 0o644,
            sha256: None,
            blob_file: None,
        });
    }

    pub fn backup_symlink(&mut self, anchor: &Path, target: &Path) -> Result<(), DoctorError> {
        guard_path_under_anchor(anchor, target, true)?;
        let abs = target.to_string_lossy().into_owned();
        let anchor_str = anchor.to_string_lossy().into_owned();
        match fs::symlink_metadata(target) {
            Ok(meta) if meta.file_type().is_symlink() => {
                let link_target = fs::read_link(target)?.to_string_lossy().into_owned();
                self.items.push(BackupItem::Symlink {
                    anchor_root: anchor_str,
                    abs_path: abs,
                    existed: true,
                    link_target: Some(link_target),
                });
                Ok(())
            }
            Ok(_) => Err(DoctorError::Validation(format!(
                "expected symlink at {}",
                target.display()
            ))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.items.push(BackupItem::Symlink {
                    anchor_root: anchor_str,
                    abs_path: abs,
                    existed: false,
                    link_target: None,
                });
                Ok(())
            }
            Err(e) => Err(DoctorError::Io(e)),
        }
    }

    pub fn backup_mode_only(&mut self, anchor: &Path, target: &Path) -> Result<(), DoctorError> {
        guard_path_under_anchor(anchor, target, false)?;
        let meta = fs::symlink_metadata(target)?;
        let mode = meta.permissions().mode() & 0o7777;
        self.items.push(BackupItem::ModeOnly {
            anchor_root: anchor.to_string_lossy().into_owned(),
            abs_path: target.to_string_lossy().into_owned(),
            previous_mode: mode,
        });
        Ok(())
    }

    pub fn push_config_migrations(&mut self, scope: MigrationScope, applied_steps: Vec<String>) {
        if !applied_steps.is_empty() {
            self.items.push(BackupItem::ConfigMigration {
                scope,
                applied_steps,
            });
        }
    }

    pub fn into_items(self) -> Vec<BackupItem> {
        self.items
    }
}

/// Restores all backed-up pre-image files, modes, and symlinks atomically after verifying SHA-256 digests.
pub fn restore_backup_files_and_modes(
    manifest: &OperationManifest,
    op_dir: &Path,
    owner_preserve_map: Option<&BTreeMap<String, (u32, u32)>>,
) -> Result<Vec<String>, DoctorError> {
    let blobs_dir = op_dir.join("blobs");
    let mut restored = Vec::new();

    for item in manifest.items.iter().rev() {
        match item {
            BackupItem::RegularFile {
                anchor_root,
                abs_path,
                existed,
                mode,
                sha256,
                blob_file,
            } => {
                let p = Path::new(abs_path);
                guard_path_under_anchor(Path::new(anchor_root), p, false)?;
                if *existed {
                    let blob_name = blob_file.as_deref().ok_or_else(|| {
                        DoctorError::AuditIntegrity(format!("missing blob reference for {abs_path}"))
                    })?;
                    if blob_name.is_empty() || blob_name.contains('/') || blob_name.contains('\\') {
                        return Err(DoctorError::AuditIntegrity(format!(
                            "invalid backup blob filename '{blob_name}'"
                        )));
                    }
                    let blob_path = blobs_dir.join(blob_name);
                    guard_path_under_anchor(&blobs_dir, &blob_path, false)?;
                    let bytes = fs::read(&blob_path)?;
                    if let Some(expected_sha) = sha256 {
                        let got = sha256_hex(&bytes)?;
                        if &got != expected_sha {
                            return Err(DoctorError::AuditIntegrity(format!(
                                "backup blob {blob_name} SHA-256 mismatch (expected {expected_sha}, got {got})"
                            )));
                        }
                    }
                    if let Some(parent) = p.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    if let Ok(meta) = fs::symlink_metadata(p) {
                        if meta.file_type().is_symlink() {
                            return Err(DoctorError::Validation(format!(
                                "refusing to overwrite symlink during restore: {}",
                                p.display()
                            )));
                        }
                    }
                    atomic_write(p, &bytes)?;
                    fs::set_permissions(p, fs::Permissions::from_mode(*mode))?;
                    if let Some((uid, gid)) = owner_preserve_map.and_then(|m| m.get(abs_path)) {
                        let _ = std::os::unix::fs::chown(p, Some(*uid), Some(*gid));
                    }
                } else if fs::symlink_metadata(p).is_ok() {
                    let meta = fs::symlink_metadata(p)?;
                    if meta.file_type().is_symlink() {
                        return Err(DoctorError::Validation(format!(
                            "refusing to delete symlink not originally a regular file: {}",
                            p.display()
                        )));
                    }
                    fs::remove_file(p)?;
                }
                restored.push(abs_path.clone());
            }
            BackupItem::Symlink {
                anchor_root,
                abs_path,
                existed,
                link_target,
            } => {
                let p = Path::new(abs_path);
                guard_path_under_anchor(Path::new(anchor_root), p, true)?;
                if let Ok(meta) = fs::symlink_metadata(p) {
                    if meta.file_type().is_symlink() {
                        fs::remove_file(p)?;
                    } else if *existed {
                        return Err(DoctorError::Validation(format!(
                            "cannot restore symlink over non-symlink {}",
                            p.display()
                        )));
                    }
                }
                if *existed {
                    let target = link_target.as_deref().ok_or_else(|| {
                        DoctorError::AuditIntegrity(format!("missing link_target for {abs_path}"))
                    })?;
                    symlink(target, p)?;
                }
                restored.push(abs_path.clone());
            }
            BackupItem::ModeOnly {
                anchor_root,
                abs_path,
                previous_mode,
            } => {
                let p = Path::new(abs_path);
                guard_path_under_anchor(Path::new(anchor_root), p, false)?;
                if let Ok(meta) = fs::symlink_metadata(p) {
                    if meta.file_type().is_symlink() {
                        return Err(DoctorError::Validation(format!(
                            "refusing to chmod symlink during undo: {}",
                            p.display()
                        )));
                    }
                    fs::set_permissions(p, fs::Permissions::from_mode(*previous_mode))?;
                    let _ = meta.uid();
                }
                restored.push(abs_path.clone());
            }
            BackupItem::ConfigMigration { .. } => {}
        }
    }

    Ok(restored)
}
