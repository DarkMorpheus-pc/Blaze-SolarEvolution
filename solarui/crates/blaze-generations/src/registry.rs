//! Locking, atomic persistence, corrupt JSON quarantine, and `GenerationStore` API.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::io::AsRawFd;
use std::path::{Component, Path, PathBuf};

use chrono::Utc;
use serde::Serialize;
use tempfile::NamedTempFile;

use crate::error::RegistryError;
use crate::events::{
    commit_prepared_event, prepare_event, verify_events_chain, EventKind, NewEvent,
};
use crate::gc::{plan_gc, GcPlan, GcPolicy};
use crate::manifest::{
    validate_gen_id, GenerationReason, GenerationStatus, GenerationSummary, KernelArtifact,
    Manifest, RegistryIndex, SCHEMA_VERSION,
};

/// Default system-wide generation registry location.
pub const DEFAULT_ROOT: &str = "/var/lib/blaze/generations";

/// Environment variable overriding `DEFAULT_ROOT` when `--root` is omitted.
pub const ENV_GEN_ROOT: &str = "BLAZE_GEN_ROOT";

const REGISTRY_FILE: &str = "registry.json";
const MANIFEST_FILE: &str = "manifest.json";
const EVENTS_FILE: &str = "events.jsonl";
const LOCK_FILE: &str = ".lock";

/// Input specification for registering a new `staging` generation.
#[derive(Debug, Clone)]
pub struct CreateGenerationParams {
    pub id: String,
    pub parent_id: Option<String>,
    pub layout_version: Option<u32>,
    pub reason: GenerationReason,
    pub max_boot_attempts: u32,
    pub root_snapshot: String,
    pub excluded_subvolumes: Vec<String>,
    pub artifacts: Vec<KernelArtifact>,
    pub active_kernel: Option<String>,
    pub package_set_sha256: Option<String>,
    pub blaze_packages: BTreeMap<String, String>,
    pub ai_transaction_id: Option<String>,
    pub notes: Option<String>,
}

/// Resolves the registry root path (`cli_root` > `BLAZE_GEN_ROOT` > `DEFAULT_ROOT`).
pub fn resolve_root(cli_root: Option<&Path>) -> PathBuf {
    if let Some(path) = cli_root {
        return path.to_path_buf();
    }
    if let Some(env_val) = std::env::var_os(ENV_GEN_ROOT) {
        if !env_val.is_empty() {
            return PathBuf::from(env_val);
        }
    }
    PathBuf::from(DEFAULT_ROOT)
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// Checks whether `root` points to the privileged system default registry path.
pub fn is_system_default_root(root: &Path) -> bool {
    let default = Path::new(DEFAULT_ROOT);
    if normalize_lexical(root) == default {
        return true;
    }
    if let (Ok(canon_root), Ok(canon_default)) = (fs::canonicalize(root), fs::canonicalize(default)) {
        return canon_root == canon_default;
    }
    false
}

/// Verifies write permission for a given caller EUID against `root`.
pub fn ensure_write_allowed_for_euid(root: &Path, euid: u32) -> Result<(), RegistryError> {
    if is_system_default_root(root) && euid != 0 {
        return Err(RegistryError::PermissionDenied(root.to_path_buf()));
    }
    Ok(())
}

fn ensure_write_allowed(root: &Path) -> Result<(), RegistryError> {
    let euid = unsafe { libc::geteuid() };
    ensure_write_allowed_for_euid(root, euid)
}

struct AdvisoryLock {
    _file: Option<File>,
}

impl AdvisoryLock {
    fn acquire_exclusive(root: &Path) -> Result<Self, RegistryError> {
        fs::create_dir_all(root)?;
        let lock_path = root.join(LOCK_FILE);
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(&lock_path)?;
        Self::flock_fd(&file, libc::LOCK_EX)?;
        Ok(Self { _file: Some(file) })
    }

    fn acquire_shared(root: &Path) -> Result<Self, RegistryError> {
        let lock_path = root.join(LOCK_FILE);
        if !lock_path.exists() {
            return Ok(Self { _file: None });
        }
        let file = OpenOptions::new().read(true).open(&lock_path)?;
        Self::flock_fd(&file, libc::LOCK_SH)?;
        Ok(Self { _file: Some(file) })
    }

    fn flock_fd(file: &File, op: libc::c_int) -> Result<(), RegistryError> {
        let fd = file.as_raw_fd();
        loop {
            let rc = unsafe { libc::flock(fd, op) };
            if rc == 0 {
                return Ok(());
            }
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() != Some(libc::EINTR) {
                return Err(RegistryError::Io(err));
            }
        }
    }
}

fn sync_dir(dir: &Path) -> Result<(), RegistryError> {
    let handle = File::open(dir)?;
    handle.sync_all()?;
    Ok(())
}

fn atomic_write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), RegistryError> {
    let parent = path.parent().ok_or_else(|| {
        RegistryError::Validation(format!("path has no parent directory: {}", path.display()))
    })?;
    fs::create_dir_all(parent)?;

    let json = serde_json::to_vec_pretty(value)
        .map_err(|err| RegistryError::Validation(format!("serialize JSON: {err}")))?;

    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(&json)?;
    tmp.write_all(b"\n")?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|err| RegistryError::Io(err.error))?;
    sync_dir(parent)?;
    Ok(())
}

fn quarantine_corrupt_file(path: &Path, message: String) -> RegistryError {
    let stamp = Utc::now().format("%Y%m%dT%H%M%S%6fZ");
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("unknown.json");
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let mut target = parent.join(format!("{file_name}.corrupt-{stamp}"));

    if target.exists() {
        target = parent.join(format!("{file_name}.corrupt-{stamp}.bak"));
    }

    if let Err(rename_err) = fs::rename(path, &target) {
        return RegistryError::Io(rename_err);
    }
    let _ = sync_dir(parent);

    RegistryError::CorruptFile {
        path: path.to_path_buf(),
        quarantined_to: target,
        message,
    }
}

/// File-backed store for BlazeOS system generations.
#[derive(Debug, Clone)]
pub struct GenerationStore {
    root: PathBuf,
}

impl GenerationStore {
    /// Creates a store handle bound to `root`.
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// Returns the store root directory.
    pub fn root(&self) -> &Path {
        &self.root
    }

    fn registry_path(&self) -> PathBuf {
        self.root.join(REGISTRY_FILE)
    }

    fn manifest_path(&self, id: &str) -> PathBuf {
        self.root.join(id).join(MANIFEST_FILE)
    }

    fn events_path(&self) -> PathBuf {
        self.root.join(EVENTS_FILE)
    }

    /// Initializes the registry directory and `registry.json` if not yet present.
    pub fn init(&self, layout_version: u32) -> Result<RegistryIndex, RegistryError> {
        ensure_write_allowed(&self.root)?;
        let _lock = AdvisoryLock::acquire_exclusive(&self.root)?;

        let reg_path = self.registry_path();
        if reg_path.exists() {
            return self.read_and_validate_index();
        }

        let index = RegistryIndex::new(layout_version)?;
        atomic_write_json(&reg_path, &index)?;
        Ok(index)
    }

    fn read_and_validate_index(&self) -> Result<RegistryIndex, RegistryError> {
        let reg_path = self.registry_path();
        if !reg_path.exists() {
            return Err(RegistryError::NotFound(format!(
                "{} does not exist (run init first)",
                reg_path.display()
            )));
        }
        let bytes = fs::read(&reg_path)?;
        let index: RegistryIndex = match serde_json::from_slice(&bytes) {
            Ok(parsed) => parsed,
            Err(err) => {
                return Err(quarantine_corrupt_file(
                    &reg_path,
                    format!("JSON parse failed: {err}"),
                ));
            }
        };
        if let Err(err) = index.validate() {
            return Err(quarantine_corrupt_file(&reg_path, err.to_string()));
        }
        Ok(index)
    }

    fn read_and_validate_manifest(&self, id: &str) -> Result<Manifest, RegistryError> {
        validate_gen_id(id)?;
        let path = self.manifest_path(id);
        if !path.exists() {
            return Err(RegistryError::NotFound(format!("generation '{id}'")));
        }
        let bytes = fs::read(&path)?;
        let manifest: Manifest = match serde_json::from_slice(&bytes) {
            Ok(parsed) => parsed,
            Err(err) => {
                return Err(quarantine_corrupt_file(
                    &path,
                    format!("JSON parse failed: {err}"),
                ));
            }
        };
        if let Err(err) = manifest.validate() {
            return Err(quarantine_corrupt_file(&path, err.to_string()));
        }
        if manifest.id != id {
            return Err(quarantine_corrupt_file(
                &path,
                format!(
                    "manifest id '{}' does not match directory '{}'",
                    manifest.id, id
                ),
            ));
        }
        Ok(manifest)
    }

    /// Loads and validates `registry.json`.
    pub fn load_index(&self) -> Result<RegistryIndex, RegistryError> {
        let _lock = AdvisoryLock::acquire_shared(&self.root)?;
        self.read_and_validate_index()
    }

    /// Loads and validates `<root>/<id>/manifest.json`.
    pub fn load_manifest(&self, id: &str) -> Result<Manifest, RegistryError> {
        let _lock = AdvisoryLock::acquire_shared(&self.root)?;
        self.read_and_validate_manifest(id)
    }

    /// Creates a new generation in `staging` status and appends a `create` event.
    pub fn create_generation(
        &self,
        params: CreateGenerationParams,
    ) -> Result<Manifest, RegistryError> {
        ensure_write_allowed(&self.root)?;
        let _lock = AdvisoryLock::acquire_exclusive(&self.root)?;

        let mut index = self.read_and_validate_index()?;
        validate_gen_id(&params.id)?;
        if self.manifest_path(&params.id).exists()
            || index.generations.iter().any(|g| g.id == params.id)
        {
            return Err(RegistryError::AlreadyExists(params.id));
        }

        let manifest = Manifest {
            schema_version: SCHEMA_VERSION,
            id: params.id.clone(),
            layout_version: params.layout_version.unwrap_or(index.layout_version),
            created_at: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            parent_id: params.parent_id,
            reason: params.reason,
            status: GenerationStatus::Staging,
            boot_attempts: 0,
            max_boot_attempts: params.max_boot_attempts,
            pinned: false,
            root_snapshot: params.root_snapshot,
            excluded_subvolumes: params.excluded_subvolumes,
            artifacts: params.artifacts,
            active_kernel: params.active_kernel,
            package_set_sha256: params.package_set_sha256,
            blaze_packages: params.blaze_packages,
            ai_transaction_id: params.ai_transaction_id,
            notes: params.notes,
        };
        manifest.validate()?;

        let reason_str = manifest.reason.to_string();
        let prepared = prepare_event(
            &self.events_path(),
            NewEvent {
                kind: EventKind::Create,
                generation_id: Some(&manifest.id),
                from_status: None,
                to_status: Some(manifest.status),
                from_generation_id: None,
                to_generation_id: None,
                detail: Some(&reason_str),
            },
        )?;

        atomic_write_json(&self.manifest_path(&manifest.id), &manifest)?;
        index.upsert_summary(GenerationSummary::from(&manifest));
        atomic_write_json(&self.registry_path(), &index)?;
        commit_prepared_event(&self.events_path(), prepared)?;

        Ok(manifest)
    }

    /// Transitions generation `id` to `target_status`, enforcing state-machine rules.
    pub fn transition(
        &self,
        id: &str,
        target_status: GenerationStatus,
        detail: Option<&str>,
    ) -> Result<Manifest, RegistryError> {
        ensure_write_allowed(&self.root)?;
        let _lock = AdvisoryLock::acquire_exclusive(&self.root)?;

        let mut index = self.read_and_validate_index()?;
        let mut manifest = self.read_and_validate_manifest(id)?;

        let from = manifest.status;
        if !from.can_transition_to(target_status) {
            return Err(RegistryError::InvalidTransition {
                from,
                to: target_status,
            });
        }

        manifest.status = target_status;
        manifest.validate()?;

        if target_status == GenerationStatus::Good {
            index.active_good_id = Some(manifest.id.clone());
            index.current_boot_id = Some(manifest.id.clone());
        }

        let prepared = prepare_event(
            &self.events_path(),
            NewEvent {
                kind: EventKind::Transition,
                generation_id: Some(id),
                from_status: Some(from),
                to_status: Some(target_status),
                from_generation_id: None,
                to_generation_id: None,
                detail,
            },
        )?;

        atomic_write_json(&self.manifest_path(id), &manifest)?;
        index.upsert_summary(GenerationSummary::from(&manifest));
        atomic_write_json(&self.registry_path(), &index)?;
        commit_prepared_event(&self.events_path(), prepared)?;

        Ok(manifest)
    }

    /// Records a boot attempt on a `trial` generation.
    pub fn record_boot_attempt(&self, id: &str) -> Result<Manifest, RegistryError> {
        ensure_write_allowed(&self.root)?;
        let _lock = AdvisoryLock::acquire_exclusive(&self.root)?;

        let mut index = self.read_and_validate_index()?;
        let mut manifest = self.read_and_validate_manifest(id)?;
        if manifest.status != GenerationStatus::Trial {
            return Err(RegistryError::Validation(format!(
                "can only record boot attempt on trial generation (status is {})",
                manifest.status
            )));
        }
        if manifest.boot_attempts >= manifest.max_boot_attempts {
            return Err(RegistryError::Validation(format!(
                "generation {} already reached max_boot_attempts ({})",
                id, manifest.max_boot_attempts
            )));
        }

        manifest.boot_attempts += 1;
        manifest.validate()?;
        index.current_boot_id = Some(id.to_owned());
        index.upsert_summary(GenerationSummary::from(&manifest));

        atomic_write_json(&self.manifest_path(id), &manifest)?;
        atomic_write_json(&self.registry_path(), &index)?;
        Ok(manifest)
    }

    /// Records a rollback from `from_id` to `to_id`.
    ///
    /// - `to_id` must be `good` and share `registry.layout_version`.
    /// - `from_id` transitions to `rolled_back` if it was `good`, or `bad` if `staging`/`pending_txn`/`trial`.
    pub fn record_rollback(
        &self,
        from_id: &str,
        to_id: &str,
        reason: Option<&str>,
    ) -> Result<(Manifest, Manifest), RegistryError> {
        ensure_write_allowed(&self.root)?;
        let _lock = AdvisoryLock::acquire_exclusive(&self.root)?;

        if from_id == to_id {
            return Err(RegistryError::Validation(
                "rollback source and target generation cannot be identical".into(),
            ));
        }

        let mut index = self.read_and_validate_index()?;
        let mut from_manifest = self.read_and_validate_manifest(from_id)?;
        let to_manifest = self.read_and_validate_manifest(to_id)?;

        if to_manifest.status != GenerationStatus::Good {
            return Err(RegistryError::Validation(format!(
                "rollback target '{to_id}' must have status 'good', found '{}'",
                to_manifest.status
            )));
        }
        if to_manifest.layout_version != index.layout_version {
            return Err(RegistryError::Validation(format!(
                "rollback target '{to_id}' layout_version {} is incompatible with active layout_version {}",
                to_manifest.layout_version, index.layout_version
            )));
        }

        let previous_from_status = from_manifest.status;
        let target_from_status = match previous_from_status {
            GenerationStatus::Good => GenerationStatus::RolledBack,
            GenerationStatus::Staging | GenerationStatus::PendingTxn | GenerationStatus::Trial => {
                GenerationStatus::Bad
            }
            terminal @ (GenerationStatus::Bad | GenerationStatus::RolledBack) => {
                return Err(RegistryError::InvalidTransition {
                    from: terminal,
                    to: GenerationStatus::RolledBack,
                });
            }
        };

        from_manifest.status = target_from_status;
        from_manifest.validate()?;

        let prepared = prepare_event(
            &self.events_path(),
            NewEvent {
                kind: EventKind::Rollback,
                generation_id: Some(from_id),
                from_status: Some(previous_from_status),
                to_status: Some(target_from_status),
                from_generation_id: Some(from_id),
                to_generation_id: Some(to_id),
                detail: reason,
            },
        )?;

        let now = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        index.active_good_id = Some(to_id.to_owned());
        index.current_boot_id = Some(to_id.to_owned());
        index.last_rollback_at = Some(now);
        index.upsert_summary(GenerationSummary::from(&from_manifest));

        atomic_write_json(&self.manifest_path(from_id), &from_manifest)?;
        atomic_write_json(&self.registry_path(), &index)?;
        commit_prepared_event(&self.events_path(), prepared)?;

        Ok((from_manifest, to_manifest))
    }

    /// Sets or clears the `pinned` flag on generation `id`.
    pub fn set_pinned(&self, id: &str, pinned: bool) -> Result<Manifest, RegistryError> {
        ensure_write_allowed(&self.root)?;
        let _lock = AdvisoryLock::acquire_exclusive(&self.root)?;

        let mut index = self.read_and_validate_index()?;
        let mut manifest = self.read_and_validate_manifest(id)?;
        manifest.pinned = pinned;
        manifest.validate()?;

        let prepared = prepare_event(
            &self.events_path(),
            NewEvent {
                kind: if pinned {
                    EventKind::Pin
                } else {
                    EventKind::Unpin
                },
                generation_id: Some(id),
                from_status: Some(manifest.status),
                to_status: Some(manifest.status),
                from_generation_id: None,
                to_generation_id: None,
                detail: None,
            },
        )?;

        index.upsert_summary(GenerationSummary::from(&manifest));
        atomic_write_json(&self.manifest_path(id), &manifest)?;
        atomic_write_json(&self.registry_path(), &index)?;
        commit_prepared_event(&self.events_path(), prepared)?;

        Ok(manifest)
    }

    /// Updates `registry.layout_version` and logs a `layout_change` event.
    pub fn set_layout_version(&self, new_layout_version: u32) -> Result<RegistryIndex, RegistryError> {
        ensure_write_allowed(&self.root)?;
        if new_layout_version < 1 {
            return Err(RegistryError::Validation(
                "layout_version must be >= 1".into(),
            ));
        }
        let _lock = AdvisoryLock::acquire_exclusive(&self.root)?;

        let mut index = self.read_and_validate_index()?;
        let old = index.layout_version;
        index.layout_version = new_layout_version;
        index.validate()?;

        let detail = format!("{old}->{new_layout_version}");
        let prepared = prepare_event(
            &self.events_path(),
            NewEvent {
                kind: EventKind::LayoutChange,
                generation_id: None,
                from_status: None,
                to_status: None,
                from_generation_id: None,
                to_generation_id: None,
                detail: Some(&detail),
            },
        )?;

        atomic_write_json(&self.registry_path(), &index)?;
        commit_prepared_event(&self.events_path(), prepared)?;

        Ok(index)
    }

    /// Returns all generations eligible for automatic rollback under the current `layout_version`.
    pub fn eligible_rollback_targets(&self) -> Result<Vec<GenerationSummary>, RegistryError> {
        let index = self.load_index()?;
        let mut out: Vec<GenerationSummary> = index
            .generations
            .into_iter()
            .filter(|g| {
                g.status == GenerationStatus::Good && g.layout_version == index.layout_version
            })
            .collect();
        out.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| b.id.cmp(&a.id))
        });
        Ok(out)
    }

    /// Updates a generation's `active_kernel`, pinned `artifacts`, and optional diagnostic `notes`.
    /// Keeps schema v1 and `events.jsonl` compatibility untouched.
    pub fn update_kernel_artifacts(
        &self,
        id: &str,
        active_kernel: Option<String>,
        artifacts: Vec<KernelArtifact>,
        append_note: Option<&str>,
    ) -> Result<Manifest, RegistryError> {
        ensure_write_allowed(&self.root)?;
        let _lock = AdvisoryLock::acquire_exclusive(&self.root)?;

        let mut index = self.read_and_validate_index()?;
        let mut manifest = self.read_and_validate_manifest(id)?;

        manifest.active_kernel = active_kernel;
        manifest.artifacts = artifacts;
        if let Some(note) = append_note.filter(|n| !n.trim().is_empty()) {
            manifest.notes = Some(match manifest.notes {
                Some(existing) if !existing.trim().is_empty() => format!("{existing}\n{note}"),
                _ => note.to_owned(),
            });
        }
        manifest.validate()?;

        atomic_write_json(&self.manifest_path(id), &manifest)?;
        index.upsert_summary(GenerationSummary::from(&manifest));
        atomic_write_json(&self.registry_path(), &index)?;
        Ok(manifest)
    }

    /// Deletes a pruned, unpinned, non-active, non-in-flight generation from index and disk.
    pub fn delete_generation(&self, id: &str) -> Result<(), RegistryError> {
        ensure_write_allowed(&self.root)?;
        let _lock = AdvisoryLock::acquire_exclusive(&self.root)?;
        validate_gen_id(id)?;

        let mut index = self.read_and_validate_index()?;
        let gen_dir = self.root.join(id);
        let summary_opt = index.generations.iter().find(|g| g.id == id).cloned();
        if summary_opt.is_none() && !gen_dir.exists() {
            return Err(RegistryError::NotFound(format!("generation '{id}'")));
        }

        if index.active_good_id.as_deref() == Some(id) {
            return Err(RegistryError::Validation(format!(
                "refusing to delete active_good_id generation '{id}'"
            )));
        }
        if index.current_boot_id.as_deref() == Some(id) {
            return Err(RegistryError::Validation(format!(
                "refusing to delete current_boot_id generation '{id}'"
            )));
        }

        let manifest_opt = if self.manifest_path(id).is_file() {
            Some(self.read_and_validate_manifest(id)?)
        } else {
            None
        };

        let is_pinned = summary_opt.as_ref().is_some_and(|s| s.pinned)
            || manifest_opt.as_ref().is_some_and(|m| m.pinned);
        if is_pinned {
            return Err(RegistryError::Validation(format!(
                "refusing to delete pinned generation '{id}'"
            )));
        }

        let in_flight = summary_opt
            .as_ref()
            .is_some_and(|s| s.status.is_in_flight())
            || manifest_opt
                .as_ref()
                .is_some_and(|m| m.status.is_in_flight());
        if in_flight {
            return Err(RegistryError::Validation(format!(
                "refusing to delete in-flight generation '{id}'"
            )));
        }

        index.generations.retain(|g| g.id != id);
        atomic_write_json(&self.registry_path(), &index)?;

        if gen_dir.exists() {
            fs::remove_dir_all(&gen_dir)?;
            sync_dir(&self.root)?;
        }
        Ok(())
    }

    /// Computes a pure `GcPlan` for the current registry state.
    pub fn gc_plan(&self, policy: GcPolicy) -> Result<GcPlan, RegistryError> {
        let index = self.load_index()?;
        Ok(plan_gc(&index, &policy))
    }

    /// Verifies the full SHA-256 hash chain in `events.jsonl`.
    pub fn verify_events(&self) -> Result<u64, RegistryError> {
        let _lock = AdvisoryLock::acquire_shared(&self.root)?;
        let (count, _) = verify_events_chain(&self.events_path())?;
        Ok(count)
    }
}
