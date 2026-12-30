//! Bootloader-independent boot state machine, pre-update transaction coordinator,
//! power-cut recovery, trial boot counting, and T9 `BERE` loop escalation.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::path::{Component, Path, PathBuf};

use blaze_generations::error::RegistryError;
use blaze_generations::gc::GcPolicy;
use blaze_generations::manifest::{
    validate_gen_id, GenerationReason, GenerationStatus, Manifest, RegistryIndex,
};
use blaze_generations::registry::{resolve_root as resolve_default_gen_root, CreateGenerationParams, GenerationStore};
use blaze_kernel_pin::archive::{
    archive_root, gc_prune, pin_generation, pin_retained_pre_transaction, verify_or_repair_pinned,
    BootGcReport, PinOptions,
};
use blaze_kernel_pin::budget::{check_boot_budget, statvfs_bavail_bytes, DEFAULT_BOOT_FLOOR_BYTES};
use blaze_kernel_pin::driver_gate::{run_driver_gate, DriverGateConfig};
use blaze_layout::compat::check_persistent_compat;
use blaze_layout::engine::{is_live_system_root, migrate_to_v2, run_preflight, LayoutOptions, MigrationContext};
use blaze_layout::immutable::read_layout_version;
use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::adapter::{
    atomic_write_json, compute_grub_scripts_sha256, inspect_grub_support,
    neutralize_ostree_fallback_counting, run_atomic_grub_mkconfig, BootAdapterState, BootTxnFlag,
    BootloaderAdapter, BootloaderKind, CompositeBootAdapter, GrubSupportInfo,
};
use crate::btrfs_ops::{
    cleanup_approved_leftovers, create_readonly_snapshot, delete_snapshot_if_exists,
    detect_btrfs_root, load_leftover_ledger, record_leftover_subvol,
    resolve_active_bls_entry_id, restore_pinned_kernel_to_boot, scrub_offline_update_triggers,
    short_snapshot_name, snapshot_bls_entry_id, swap_root_subvolume, sync_snapshot_bls_entries,
    sync_snapshot_bls_entries_with_options, BtrfsRootInfo, LeftoverSubvolEntry, SwapMode,
};
use crate::error::BootStateError;
use crate::health::{
    execute_health_checks, persist_health_report, HealthRunOptions, SystemHealthReport,
};
use crate::limine::{
    inspect_limine_support, sync_limine_esp_and_config, sync_limine_esp_and_config_with_options,
    LimineSupportInfo, LimineSyncReport,
};

const ACTIVE_TXN_FILE: &str = "active-transaction.json";
const DRIVER_GATE_ALERT_FILE: &str = "driver-gate-alert.json";
const GRUB_SCRIPTS_HASH_FILE: &str = "grub-scripts.sha256";
const LIVE_RECONCILE_STAMP: &str = "/run/blaze/boot-reconciled";
const PENDING_REBOOT_AFTER_SWAP_REL: &str = "run/blaze/pending-reboot-after-swap";
const LOCK_FILE: &str = "boot-state.lock";
const DEFAULT_MAX_BOOT_ATTEMPTS: u32 = 2;

/// Global configuration paths for `blaze-bootctl` / `blaze_boot_state`.
#[derive(Debug, Clone)]
pub struct BootStateOptions {
    pub target_root: PathBuf,
    pub boot_root: PathBuf,
    pub esp_root: Option<PathBuf>,
    pub gen_root: Option<PathBuf>,
    pub blaze_state_dir: Option<PathBuf>,
    pub dracut_state_dir: PathBuf,
    pub grubenv_path: Option<PathBuf>,
    pub btrfs_device: Option<String>,
    pub bootloader_override: Option<BootloaderKind>,
}

impl Default for BootStateOptions {
    fn default() -> Self {
        Self {
            target_root: PathBuf::from("/"),
            boot_root: PathBuf::from("/boot"),
            esp_root: None,
            gen_root: None,
            blaze_state_dir: None,
            dracut_state_dir: PathBuf::from("/var/lib/blaze/dracut-state"),
            grubenv_path: None,
            btrfs_device: None,
            bootloader_override: None,
        }
    }
}

impl BootStateOptions {
    /// Resolves EFI System Partition root (`esp_root`, `BLAZE_ESP_ROOT`, `<boot_root>/efi`,
    /// or `<target_root>/boot/efi`).
    pub fn resolve_esp_root(&self) -> PathBuf {
        if let Some(ref custom) = self.esp_root {
            return custom.clone();
        }
        if let Some(env_esp) = std::env::var_os("BLAZE_ESP_ROOT").filter(|v| !v.is_empty()) {
            return PathBuf::from(env_esp);
        }
        let boot_efi = self.boot_root.join("efi");
        if boot_efi.is_dir() {
            return boot_efi;
        }
        if is_live_system_root(&self.target_root) {
            return boot_efi;
        }
        self.target_root.join("boot/efi")
    }

    /// Builds the composite bootloader adapter for these options.
    pub fn composite_adapter(&self) -> CompositeBootAdapter {
        CompositeBootAdapter::from_options(
            &self.target_root,
            &self.boot_root,
            &self.resolve_esp_root(),
            self.grubenv_path.as_deref(),
            self.bootloader_override,
        )
    }

    /// Resolves `/var/lib/blaze/generations` (honoring `gen_root` and `BLAZE_GEN_ROOT`).
    pub fn resolve_gen_root(&self) -> PathBuf {
        if let Some(ref custom) = self.gen_root {
            return custom.clone();
        }
        if is_live_system_root(&self.target_root) {
            return resolve_default_gen_root(None);
        }
        self.target_root.join("var/lib/blaze/generations")
    }

    /// Resolves `/var/lib/blaze`.
    pub fn resolve_blaze_state_dir(&self) -> PathBuf {
        if let Some(ref custom) = self.blaze_state_dir {
            return custom.clone();
        }
        self.target_root.join("var/lib/blaze")
    }

    /// Converts options to Stage 3 `PinOptions`.
    pub fn pin_options(&self) -> PinOptions {
        PinOptions {
            target_root: self.target_root.clone(),
            boot_root: self.boot_root.clone(),
            gen_root: Some(self.resolve_gen_root()),
            state_dir: self.dracut_state_dir.clone(),
        }
    }

    /// Converts options to Stage 2 `LayoutOptions`.
    pub fn layout_options(&self, strict_fs: bool, context: MigrationContext) -> LayoutOptions {
        LayoutOptions {
            target_root: self.target_root.clone(),
            gen_root: Some(self.resolve_gen_root()),
            allow_unsupported_fs: !strict_fs,
            context,
            ..LayoutOptions::default()
        }
    }
}

/// Active transaction journal persisted while an update is in `PENDING_TXN`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveTransactionRecord {
    pub schema_version: u32,
    pub generation_id: String,
    pub parent_good_id: String,
    pub pre_kernel: Option<String>,
    pub reason: GenerationReason,
    pub started_at: String,
}

/// Machine-readable status snapshot returned by `status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootStatusReport {
    pub adapter_kind: BootloaderKind,
    pub btrfs_supported: bool,
    pub root_device: Option<String>,
    pub root_subvol: Option<String>,
    pub layout_version: u32,
    pub active_good_id: Option<String>,
    pub current_boot_id: Option<String>,
    pub active_transaction: Option<ActiveTransactionRecord>,
    pub adapter_state: BootAdapterState,
    pub grub_support: GrubSupportInfo,
    pub limine_support: LimineSupportInfo,
    pub leftovers_pending: usize,
}

/// Output summary returned by `grub-sync`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrubSyncReport {
    pub support: GrubSupportInfo,
    pub fallback_counting_neutralized: bool,
    pub snapshot_entries_synced: bool,
    pub mkconfig_regenerated: bool,
    pub grub_scripts_sha256: String,
}

/// Options for `txn_begin`.
#[derive(Debug, Clone)]
pub struct TxnBeginParams {
    pub gen_id: Option<String>,
    pub reason: GenerationReason,
    pub max_boot_attempts: u32,
    pub auto_migrate_v2: bool,
    pub strict_btrfs: bool,
    pub estimated_new_kernel_bytes: Option<u64>,
}

impl Default for TxnBeginParams {
    fn default() -> Self {
        Self {
            gen_id: None,
            reason: GenerationReason::DnfOfflineUpgrade,
            max_boot_attempts: DEFAULT_MAX_BOOT_ATTEMPTS,
            auto_migrate_v2: true,
            strict_btrfs: false,
            estimated_new_kernel_bytes: None,
        }
    }
}

/// Outcome category for `txn_begin`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TxnBeginOutcome {
    Started,
    SkippedUnsupportedFs,
}

/// Output summary from `txn_begin`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TxnBeginReport {
    pub outcome: TxnBeginOutcome,
    pub generation_id: Option<String>,
    pub parent_good_id: Option<String>,
    pub layout_migrated_v2: bool,
    pub adapter_state: BootAdapterState,
}

/// Options for `txn_commit`.
#[derive(Debug, Clone)]
pub struct TxnCommitParams {
    pub gen_id: Option<String>,
    pub kernel: Option<String>,
    pub run_driver_gate: bool,
    pub force_driver_gate: bool,
    pub driver_gate_critical: Vec<String>,
}

impl Default for TxnCommitParams {
    fn default() -> Self {
        Self {
            gen_id: None,
            kernel: None,
            run_driver_gate: true,
            force_driver_gate: false,
            driver_gate_critical: Vec::new(),
        }
    }
}

/// Output summary from `txn_commit`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TxnCommitReport {
    pub generation_id: String,
    pub parent_good_id: String,
    pub kernel_version: String,
    pub root_snapshot: String,
    pub status: GenerationStatus,
    pub adapter_state: BootAdapterState,
}

/// Options for `reconcile_boot`.
#[derive(Debug, Clone)]
pub struct ReconcileParams {
    pub consume_try: bool,
    pub perform_root_swap: bool,
    pub force_fail_reason: Option<String>,
    pub once_per_boot: bool,
    pub explicit_rollback_requested: bool,
}

impl Default for ReconcileParams {
    fn default() -> Self {
        Self {
            consume_try: true,
            perform_root_swap: true,
            force_fail_reason: None,
            once_per_boot: false,
            explicit_rollback_requested: false,
        }
    }
}

/// Outcome category returned by `reconcile_boot`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReconcileOutcome {
    SteadyGood,
    SkippedUnsupportedFs,
    TrialAttemptRecorded,
    RolledBackPowerCut,
    RolledBackTrialExhausted,
    RolledBackHealthFailed,
    RolledBackManualRequest,
    OfflineUpdateCancelled,
}

/// Structured report returned by `reconcile_boot`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReconcileReport {
    pub outcome: ReconcileOutcome,
    pub active_generation_id: Option<String>,
    pub rolled_back_from: Option<String>,
    pub leftover_subvolume: Option<String>,
    pub restored_kernel: Option<String>,
    pub booted_from_snapshot: bool,
    pub reboot_recommended: bool,
    pub adapter_state: BootAdapterState,
}

/// Output summary from `mark_good`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkGoodReport {
    pub generation_id: String,
    pub previous_status: GenerationStatus,
    pub removed_leftovers: Vec<String>,
    pub gc_report: Option<BootGcReport>,
    pub adapter_state: BootAdapterState,
}

/// Options for Tier 1 `bless_boot` (`blazeos-system-health` / `blaze-boot-success.service`).
#[derive(Debug, Clone)]
pub struct BlessBootParams {
    pub health: HealthRunOptions,
    pub prune_leftovers: bool,
    pub run_gc: bool,
    pub auto_reboot_on_trial_failure: bool,
    pub clear_legacy_triggers: bool,
}

impl Default for BlessBootParams {
    fn default() -> Self {
        Self {
            health: HealthRunOptions::default(),
            prune_leftovers: true,
            run_gc: true,
            auto_reboot_on_trial_failure: true,
            clear_legacy_triggers: true,
        }
    }
}

/// Decision outcome returned by `bless_boot`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlessOutcome {
    MarkedGood,
    HealthyNoGenerationYet,
    FailedRequiredChecks,
}

/// Structured output returned by `bless_boot`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlessBootReport {
    pub outcome: BlessOutcome,
    pub health: SystemHealthReport,
    pub mark_good: Option<MarkGoodReport>,
    pub reboot_scheduled: bool,
    pub adapter_state: BootAdapterState,
}

/// Output summary from `rollback` / `promote`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RollbackReport {
    pub from_generation_id: Option<String>,
    pub to_generation_id: String,
    pub leftover_subvolume: Option<String>,
    pub restored_kernel: Option<String>,
    pub adapter_state: BootAdapterState,
}

/// Backend abstraction encapsulating Btrfs preflight/migration/snapshot/swap operations so unit tests
/// can exercise the entire state machine without kernel Btrfs mounts while runtime uses real Btrfs.
pub trait RootBackend {
    fn detect_root(&self, opts: &BootStateOptions) -> Result<Option<BtrfsRootInfo>, BootStateError>;
    fn check_preflight(&self, opts: &BootStateOptions, strict: bool) -> Result<(), BootStateError>;
    fn migrate_v2_if_needed(&self, opts: &BootStateOptions, strict: bool) -> Result<bool, BootStateError>;
    fn create_snapshot(&self, opts: &BootStateOptions, short_name: &str) -> Result<String, BootStateError>;
    fn delete_snapshot(&self, opts: &BootStateOptions, snap_ref: &str, active_subvol: Option<&str>) -> Result<bool, BootStateError>;
    fn swap_root(
        &self,
        info: &BtrfsRootInfo,
        snap_ref: &str,
        target_gen_id: &str,
        mode: SwapMode,
    ) -> Result<LeftoverSubvolEntry, BootStateError>;
    fn cleanup_leftovers(
        &self,
        opts: &BootStateOptions,
        info: &BtrfsRootInfo,
        store: &GenerationStore,
    ) -> Result<Vec<String>, BootStateError>;
}

/// Production Btrfs backend built on `blaze-layout` + `btrfs_ops`.
#[derive(Debug, Default, Clone, Copy)]
pub struct BtrfsRootBackend;

impl RootBackend for BtrfsRootBackend {
    fn detect_root(&self, opts: &BootStateOptions) -> Result<Option<BtrfsRootInfo>, BootStateError> {
        detect_btrfs_root(&opts.target_root, opts.btrfs_device.as_deref())
    }

    fn check_preflight(&self, opts: &BootStateOptions, strict: bool) -> Result<(), BootStateError> {
        let layout_opts = opts.layout_options(strict, MigrationContext::OfflineUpdate);
        let pre = run_preflight(&layout_opts)?;
        if pre.compat.blocking_drift_detected {
            let details: Vec<String> = pre
                .compat
                .findings
                .iter()
                .map(|f| format!("{}: {}", f.component, f.summary))
                .collect();
            return Err(BootStateError::IntegrityOrCompat(format!(
                "persistent compatibility blocker: {}",
                details.join("; ")
            )));
        }
        if !pre.issues.is_empty() {
            return Err(BootStateError::Validation(pre.issues.join("; ")));
        }
        Ok(())
    }

    fn migrate_v2_if_needed(&self, opts: &BootStateOptions, strict: bool) -> Result<bool, BootStateError> {
        let cur = read_layout_version(&opts.target_root)?;
        if cur == Some(2) {
            return Ok(false);
        }
        let layout_opts = opts.layout_options(strict, MigrationContext::OfflineUpdate);
        let rep = migrate_to_v2(&layout_opts)?;
        Ok(!rep.migrated_subvolumes.is_empty())
    }

    fn create_snapshot(&self, opts: &BootStateOptions, short_name: &str) -> Result<String, BootStateError> {
        create_readonly_snapshot(&opts.target_root, short_name)
    }

    fn delete_snapshot(
        &self,
        opts: &BootStateOptions,
        snap_ref: &str,
        active_subvol: Option<&str>,
    ) -> Result<bool, BootStateError> {
        delete_snapshot_if_exists(&opts.target_root, snap_ref, active_subvol)
    }

    fn swap_root(
        &self,
        info: &BtrfsRootInfo,
        snap_ref: &str,
        target_gen_id: &str,
        mode: SwapMode,
    ) -> Result<LeftoverSubvolEntry, BootStateError> {
        swap_root_subvolume(info, snap_ref, target_gen_id, mode)
    }

    fn cleanup_leftovers(
        &self,
        opts: &BootStateOptions,
        info: &BtrfsRootInfo,
        store: &GenerationStore,
    ) -> Result<Vec<String>, BootStateError> {
        cleanup_approved_leftovers(&opts.resolve_blaze_state_dir(), info, store)
    }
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

fn is_privileged_path(path: &Path, live_default: &Path) -> bool {
    normalize_lexical(path) == live_default
        || matches!(fs::canonicalize(path), Ok(c) if c == live_default)
}

/// Enforces `euid == 0` when mutating live `/`, `/boot`, or `/boot/grub2/grubenv`.
pub fn ensure_mutate_allowed_for_euid(opts: &BootStateOptions, euid: u32) -> Result<(), BootStateError> {
    if euid == 0 {
        return Ok(());
    }
    if is_live_system_root(&opts.target_root) || is_privileged_path(&opts.boot_root, Path::new("/boot"))
    {
        return Err(BootStateError::PermissionDenied(opts.target_root.clone()));
    }
    if let Some(ref grubenv) = opts.grubenv_path {
        if is_privileged_path(grubenv, Path::new("/boot/grub2/grubenv")) {
            return Err(BootStateError::PermissionDenied(grubenv.clone()));
        }
    }
    Ok(())
}

fn ensure_mutate_allowed(opts: &BootStateOptions) -> Result<(), BootStateError> {
    let euid = unsafe { libc::geteuid() };
    ensure_mutate_allowed_for_euid(opts, euid)
}

struct BootStateLock {
    _file: File,
}

impl BootStateLock {
    fn acquire_exclusive(opts: &BootStateOptions) -> Result<Self, BootStateError> {
        // On live systems with active systemd, keep the flock on tmpfs `/run/blaze`
        // so v1->v2 migration swapping `/var/lib/blaze` can never split the lock inode
        // or self-deadlock on resumed partial migrations.
        let lock_path =
            if is_live_system_root(&opts.target_root) && Path::new("/run/systemd/system").is_dir() {
                let run_dir = PathBuf::from("/run/blaze");
                fs::create_dir_all(&run_dir)?;
                run_dir.join(LOCK_FILE)
            } else {
                let dir = opts.resolve_blaze_state_dir();
                fs::create_dir_all(&dir)?;
                dir.join(LOCK_FILE)
            };
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&lock_path)?;
        let fd = file.as_raw_fd();
        loop {
            let rc = unsafe { libc::flock(fd, libc::LOCK_EX) };
            if rc == 0 {
                break;
            }
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() != Some(libc::EINTR) {
                return Err(BootStateError::Io(err));
            }
        }
        Ok(Self { _file: file })
    }
}

fn check_limine_esp_budget(
    opts: &BootStateOptions,
    kind: BootloaderKind,
    estimated_new_kernel_bytes: Option<u64>,
) -> Result<(), BootStateError> {
    if kind != BootloaderKind::LimineDegraded {
        return Ok(());
    }
    let esp_root = opts.resolve_esp_root();
    if !esp_root.is_dir() {
        return Ok(());
    }
    let Ok(avail) = statvfs_bavail_bytes(&esp_root) else {
        return Ok(());
    };
    let required = estimated_new_kernel_bytes.unwrap_or(64 * 1024 * 1024);
    if avail < required {
        return Err(BootStateError::SpaceLow(format!(
            "EFI System Partition {} lacks space for Limine kernel update (required {} bytes, available {} bytes)",
            esp_root.display(),
            required,
            avail
        )));
    }
    Ok(())
}

fn compare_version_tokens(a: &str, b: &str) -> std::cmp::Ordering {
    fn split_segments(s: &str) -> Vec<&str> {
        s.split(['.', '-', '_', '+']).collect()
    }
    let sa = split_segments(a);
    let sb = split_segments(b);
    for (ta, tb) in sa.iter().zip(sb.iter()) {
        let ord = match (ta.parse::<u64>(), tb.parse::<u64>()) {
            (Ok(na), Ok(nb)) => na.cmp(&nb),
            _ => ta.cmp(tb),
        };
        if ord != std::cmp::Ordering::Equal {
            return ord;
        }
    }
    sa.len().cmp(&sb.len()).then_with(|| a.cmp(b))
}

/// Resolves the newest usable kernel version whose `vmlinuz-<kver>` and `initramfs-<kver>.img`
/// exist under `boot_root` (preferring versions that also have modules under `target_root`).
pub fn detect_target_kernel(
    target_root: &Path,
    boot_root: &Path,
    preferred: Option<&str>,
) -> Result<String, BootStateError> {
    if let Some(kver) = preferred {
        let vml = boot_root.join(format!("vmlinuz-{kver}"));
        let initrd = boot_root.join(format!("initramfs-{kver}.img"));
        if vml.is_file() && initrd.is_file() {
            return Ok(kver.to_owned());
        }
        return Err(BootStateError::Validation(format!(
            "requested kernel '{kver}' missing vmlinuz or initramfs under {}",
            boot_root.display()
        )));
    }

    let mut candidates = Vec::new();
    if let Ok(rd) = fs::read_dir(boot_root) {
        for entry in rd.flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let Some(kver) = name.strip_prefix("vmlinuz-") else {
                continue;
            };
            if kver.is_empty() || kver.contains("rescue") {
                continue;
            }
            if boot_root.join(format!("initramfs-{kver}.img")).is_file() {
                let has_mods = target_root.join("usr/lib/modules").join(kver).is_dir()
                    || target_root.join("lib/modules").join(kver).is_dir();
                candidates.push((has_mods, kver.to_owned()));
            }
        }
    }

    candidates.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| compare_version_tokens(&a.1, &b.1))
    });

    candidates
        .pop()
        .map(|(_, k)| k)
        .ok_or_else(|| {
            BootStateError::Validation(format!(
                "no kernel + initramfs pair found under {}",
                boot_root.display()
            ))
        })
}

fn next_unique_gen_id(store: &GenerationStore, prefix: &str) -> Result<String, BootStateError> {
    let stamp = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let base = format!("{prefix}-{stamp}");
    let index = store.load_index()?;
    if !index.generations.iter().any(|g| g.id == base) {
        return Ok(base);
    }
    for n in 1..=999 {
        let cand = format!("{base}-{n}");
        if !index.generations.iter().any(|g| g.id == cand) {
            return Ok(cand);
        }
    }
    Err(BootStateError::Validation(format!(
        "exhausted generation ID space for prefix '{prefix}'"
    )))
}

fn load_active_txn(state_dir: &Path) -> Result<Option<ActiveTransactionRecord>, BootStateError> {
    let p = state_dir.join(ACTIVE_TXN_FILE);
    if !p.is_file() {
        return Ok(None);
    }
    let raw = fs::read(&p)?;
    serde_json::from_slice(&raw)
        .map(Some)
        .map_err(|e| BootStateError::Validation(format!("parse {}: {e}", p.display())))
}

fn save_active_txn(state_dir: &Path, rec: &ActiveTransactionRecord) -> Result<(), BootStateError> {
    atomic_write_json(&state_dir.join(ACTIVE_TXN_FILE), rec)
}

fn remove_active_txn(state_dir: &Path) {
    let _ = fs::remove_file(state_dir.join(ACTIVE_TXN_FILE));
}

fn sync_store_init_and_layout(
    store: &GenerationStore,
    target_root: &Path,
) -> Result<RegistryIndex, BootStateError> {
    let disk_layout = read_layout_version(target_root)?.unwrap_or(1).max(1);
    let reg_path = store.root().join("registry.json");
    if !reg_path.exists() {
        return Ok(store.init(disk_layout)?);
    }
    let idx = store.load_index()?;
    if idx.layout_version != disk_layout {
        return Ok(store.set_layout_version(disk_layout)?);
    }
    Ok(idx)
}

fn excluded_persistent_subvolumes() -> Vec<String> {
    vec![
        "/home".into(),
        "/var/log".into(),
        "/var/lib/blaze".into(),
        "/var/lib/flatpak".into(),
        "/var/lib/containers".into(),
        "/var/lib/libvirt".into(),
    ]
}

fn ensure_baseline_good(
    opts: &BootStateOptions,
    backend: &dyn RootBackend,
    store: &GenerationStore,
) -> Result<String, BootStateError> {
    let index = sync_store_init_and_layout(store, &opts.target_root)?;
    let pin_opts = opts.pin_options();

    if let Some(ref good_id) = index.active_good_id {
        if let Ok(m) = store.load_manifest(good_id) {
            if m.status == GenerationStatus::Good && m.layout_version == index.layout_version {
                let short = short_snapshot_name(&m.root_snapshot);
                if opts.target_root.join(".blaze-snapshots").join(short).is_dir() {
                    if verify_or_repair_pinned(&pin_opts, good_id).is_err() {
                        if let Some(ref kver) = m.active_kernel {
                            if opts.boot_root.join(format!("vmlinuz-{kver}")).is_file()
                                && opts.boot_root.join(format!("initramfs-{kver}.img")).is_file()
                            {
                                pin_generation(&pin_opts, good_id, kver, false)?;
                            }
                        }
                    }
                    return Ok(good_id.clone());
                }
            }
        }
    }

    let base_id = next_unique_gen_id(store, "gen-base")?;
    let snap_rel = backend.create_snapshot(opts, &base_id)?;
    let kver = detect_target_kernel(&opts.target_root, &opts.boot_root, None)?;

    store.create_generation(CreateGenerationParams {
        id: base_id.clone(),
        parent_id: None,
        layout_version: Some(index.layout_version),
        reason: GenerationReason::Initial,
        max_boot_attempts: DEFAULT_MAX_BOOT_ATTEMPTS,
        root_snapshot: snap_rel,
        excluded_subvolumes: excluded_persistent_subvolumes(),
        artifacts: Vec::new(),
        active_kernel: None,
        package_set_sha256: None,
        blaze_packages: BTreeMap::new(),
        ai_transaction_id: None,
        notes: Some("automatic baseline good generation".into()),
    })?;
    store.transition(&base_id, GenerationStatus::PendingTxn, Some("baseline init"))?;
    pin_generation(&pin_opts, &base_id, &kver, false)?;
    store.transition(&base_id, GenerationStatus::Trial, Some("baseline pin"))?;
    store.transition(&base_id, GenerationStatus::Good, Some("baseline healthy"))?;
    Ok(base_id)
}

fn find_eligible_fallback(
    store: &GenerationStore,
    preferred_id: Option<&str>,
    index: &RegistryIndex,
) -> Result<Option<String>, BootStateError> {
    if let Some(pid) = preferred_id {
        if let Ok(m) = store.load_manifest(pid) {
            if m.status == GenerationStatus::Good && m.layout_version == index.layout_version {
                return Ok(Some(pid.to_owned()));
            }
        }
    }
    let targets = store.eligible_rollback_targets()?;
    Ok(targets.into_iter().next().map(|g| g.id))
}

fn mark_generation_bad_without_fallback(
    store: &GenerationStore,
    manifest: &Manifest,
    reason: &str,
) -> Result<(), BootStateError> {
    match manifest.status {
        GenerationStatus::Staging | GenerationStatus::PendingTxn | GenerationStatus::Trial => {
            store.transition(&manifest.id, GenerationStatus::Bad, Some(reason))?;
        }
        GenerationStatus::Good => {
            store.transition(&manifest.id, GenerationStatus::RolledBack, Some(reason))?;
        }
        GenerationStatus::Bad | GenerationStatus::RolledBack => {}
    }
    Ok(())
}

fn sync_limine_if_active_locked(
    opts: &BootStateOptions,
    adapter: &CompositeBootAdapter,
    store: Option<&GenerationStore>,
    active_root_subvol: Option<&str>,
    state: &BootAdapterState,
) -> Result<(), BootStateError> {
    sync_limine_if_active_locked_with_probe(opts, adapter, store, active_root_subvol, state, false)
}

fn sync_limine_if_active_locked_with_probe(
    opts: &BootStateOptions,
    adapter: &CompositeBootAdapter,
    store: Option<&GenerationStore>,
    active_root_subvol: Option<&str>,
    state: &BootAdapterState,
    skip_snap_dir_probe: bool,
) -> Result<(), BootStateError> {
    if adapter.kind() != BootloaderKind::LimineDegraded {
        return Ok(());
    }
    let esp_root = opts.resolve_esp_root();
    if !esp_root.is_dir() {
        return Ok(());
    }
    sync_limine_esp_and_config_with_options(
        &opts.target_root,
        &opts.boot_root,
        &esp_root,
        store,
        active_root_subvol,
        state,
        skip_snap_dir_probe,
    )?;
    Ok(())
}

fn arm_bere_and_err(
    opts: &BootStateOptions,
    adapter: &CompositeBootAdapter,
    state: &mut BootAdapterState,
    state_dir: &Path,
    store: Option<&GenerationStore>,
    active_subvol: Option<&str>,
    reason: String,
) -> BootStateError {
    state.blaze_txn = BootTxnFlag::Idle;
    state.boot_tries = 0;
    state.blaze_fallback_kernel = None;
    state.blaze_boot_mode = None;
    state.boot_counter = 3;
    state.boot_success = 0;
    state.bere_escalation = true;
    let _ = adapter.save_state(state);
    let _ = sync_limine_if_active_locked(opts, adapter, store, active_subvol, state);
    remove_active_txn(state_dir);
    BootStateError::BereEscalation(reason)
}

fn validate_rollback_preconditions(
    store: &GenerationStore,
    from_id: Option<&str>,
    to_id: &str,
) -> Result<Manifest, BootStateError> {
    let index = store.load_index()?;
    let target_manifest = store.load_manifest(to_id)?;
    if target_manifest.status != GenerationStatus::Good {
        return Err(BootStateError::Validation(format!(
            "rollback target '{to_id}' must be 'good', got '{}'",
            target_manifest.status
        )));
    }
    if target_manifest.layout_version != index.layout_version {
        return Err(BootStateError::Validation(format!(
            "rollback target '{to_id}' layout_version {} mismatches registry layout_version {}",
            target_manifest.layout_version, index.layout_version
        )));
    }
    if let Some(fid) = from_id {
        if fid == to_id {
            return Err(BootStateError::Validation(format!(
                "cannot roll back generation '{to_id}' to itself"
            )));
        }
        let from_manifest = store.load_manifest(fid)?;
        if matches!(
            from_manifest.status,
            GenerationStatus::Bad | GenerationStatus::RolledBack
        ) {
            return Err(BootStateError::Registry(RegistryError::InvalidTransition {
                from: from_manifest.status,
                to: GenerationStatus::RolledBack,
            }));
        }
    }
    Ok(target_manifest)
}

fn execute_rollback_to_target(
    opts: &BootStateOptions,
    backend: &dyn RootBackend,
    adapter: &CompositeBootAdapter,
    store: &GenerationStore,
    from_id: &str,
    to_id: &str,
    reason: &str,
    perform_root_swap: bool,
    mode: SwapMode,
    arm_guard: bool,
    boot_counter_after: u32,
) -> Result<(Option<LeftoverSubvolEntry>, Option<String>, BootAdapterState), BootStateError> {
    let target_manifest = validate_rollback_preconditions(store, Some(from_id), to_id)?;
    let btrfs_info = backend.detect_root(opts)?;

    let mut leftover = None;
    let effective_subvol = if perform_root_swap {
        if let Some(ref info) = btrfs_info {
            let entry = backend.swap_root(info, &target_manifest.root_snapshot, to_id, mode)?;
            record_leftover_subvol(&opts.resolve_blaze_state_dir(), entry.clone())?;
            write_pending_reboot_after_swap(opts);
            leftover = Some(entry);
        }
        "root".to_owned()
    } else {
        btrfs_info
            .as_ref()
            .map(|i| i.root_subvol.clone())
            .unwrap_or_else(|| "root".to_owned())
    };

    let pin_opts = opts.pin_options();
    let restored_kver = if archive_root(&pin_opts.boot_root).join(to_id).join("artifacts.json").is_file()
    {
        Some(restore_pinned_kernel_to_boot(&pin_opts, to_id, &effective_subvol)?)
    } else {
        target_manifest.active_kernel.clone()
    };

    store.record_rollback(from_id, to_id, Some(reason))?;
    let skip_snap_dir_probe = leftover.is_some()
        || btrfs_info.as_ref().is_some_and(|i| {
            i.root_subvol.contains(".blaze-snapshots/") || i.root_subvol.contains(".snapshots/")
        });
    let _ = sync_snapshot_bls_entries_with_options(
        &opts.target_root,
        &opts.boot_root,
        Some(&effective_subvol),
        store,
        skip_snap_dir_probe,
    );

    let restored_entry = restored_kver
        .as_deref()
        .and_then(|kv| resolve_active_bls_entry_id(&opts.target_root, &opts.boot_root, kv));

    // Also scrub offline-update trigger files on the active target_root (defends non-swap
    // or already-writable root paths in addition to swap_root_subvolume's own scrubbing).
    let _ = scrub_offline_update_triggers(&opts.target_root);

    let mut next_state = BootAdapterState {
        schema_version: 1,
        blaze_txn: BootTxnFlag::Idle,
        boot_tries: 0,
        blaze_active_gen: Some(to_id.to_owned()),
        blaze_active_entry: restored_entry.clone(),
        blaze_fallback_gen: None,
        blaze_fallback_entry: None,
        blaze_fallback_kernel: None,
        blaze_boot_mode: None,
        boot_counter: boot_counter_after,
        boot_success: if arm_guard { 0 } else { 1 },
        bere_escalation: false,
        post_rollback_guard_gen: arm_guard.then(|| to_id.to_owned()),
        updated_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
    };
    adapter.save_state(&next_state)?;
    if let Some(ref e) = restored_entry {
        adapter.set_saved_entry(e)?;
    }
    next_state = adapter.load_state()?;
    sync_limine_if_active_locked_with_probe(
        opts,
        adapter,
        Some(store),
        Some(&effective_subvol),
        &next_state,
        skip_snap_dir_probe,
    )?;

    Ok((leftover, restored_kver, next_state))
}

/// Returns full current status without modifying `/boot`, Btrfs, or `GenerationStore`.
pub fn inspect_boot_status(
    opts: &BootStateOptions,
    backend: &dyn RootBackend,
) -> Result<BootStatusReport, BootStateError> {
    let adapter = opts.composite_adapter();
    let adapter_state = adapter.load_state()?;
    let grub_support =
        inspect_grub_support(&opts.target_root, &opts.boot_root, opts.grubenv_path.as_deref())?;
    let limine_support =
        inspect_limine_support(&opts.target_root, &opts.boot_root, &opts.resolve_esp_root())?;
    let info = backend.detect_root(opts)?;
    let store = GenerationStore::new(opts.resolve_gen_root());
    let index = if store.root().join("registry.json").is_file() {
        Some(store.load_index()?)
    } else {
        None
    };
    let state_dir = opts.resolve_blaze_state_dir();
    let leftovers = load_leftover_ledger(&state_dir)?;
    let active_txn = load_active_txn(&state_dir)?;
    let layout_version = read_layout_version(&opts.target_root)?
        .or_else(|| index.as_ref().map(|i| i.layout_version))
        .unwrap_or(1);

    Ok(BootStatusReport {
        adapter_kind: adapter.kind(),
        btrfs_supported: info.is_some(),
        root_device: info.as_ref().map(|i| i.device.clone()),
        root_subvol: info.map(|i| i.root_subvol),
        layout_version,
        active_good_id: index.as_ref().and_then(|i| i.active_good_id.clone()),
        current_boot_id: index.and_then(|i| i.current_boot_id),
        active_transaction: active_txn,
        adapter_state,
        grub_support,
        limine_support,
        leftovers_pending: leftovers.len(),
    })
}

/// Begins a boot-state-protected package or AI transaction (`STAGED -> PENDING_TXN`).
pub fn txn_begin(
    opts: &BootStateOptions,
    backend: &dyn RootBackend,
    params: &TxnBeginParams,
) -> Result<TxnBeginReport, BootStateError> {
    ensure_mutate_allowed(opts)?;
    let _lock = BootStateLock::acquire_exclusive(opts)?;
    ensure_no_pending_reboot_after_swap(opts)?;

    let adapter = opts.composite_adapter();
    let Some(info) = backend.detect_root(opts)? else {
        if params.strict_btrfs {
            return Err(BootStateError::UnsupportedFs("non-btrfs".into()));
        }
        return Ok(TxnBeginReport {
            outcome: TxnBeginOutcome::SkippedUnsupportedFs,
            generation_id: None,
            parent_good_id: None,
            layout_migrated_v2: false,
            adapter_state: adapter.load_state()?,
        });
    };

    backend.check_preflight(opts, params.strict_btrfs)?;
    check_boot_budget(
        &opts.boot_root,
        Some(DEFAULT_BOOT_FLOOR_BYTES),
        params.estimated_new_kernel_bytes,
    )?;
    check_limine_esp_budget(opts, adapter.kind(), params.estimated_new_kernel_bytes)?;
    let compat = check_persistent_compat(&opts.target_root)?;
    if compat.blocking_drift_detected {
        return Err(BootStateError::IntegrityOrCompat(
            "blocking persistent data compatibility drift detected".into(),
        ));
    }

    let layout_migrated_v2 = if params.auto_migrate_v2 {
        backend.migrate_v2_if_needed(opts, params.strict_btrfs)?
    } else {
        false
    };

    let state_dir = opts.resolve_blaze_state_dir();
    if let Some(existing) = load_active_txn(&state_dir)? {
        return Err(BootStateError::Validation(format!(
            "transaction '{}' is already in progress",
            existing.generation_id
        )));
    }

    let store = GenerationStore::new(opts.resolve_gen_root());
    let cur_index = sync_store_init_and_layout(&store, &opts.target_root)?;
    if let Some(in_flight) = cur_index
        .generations
        .iter()
        .find(|g| matches!(g.status, GenerationStatus::PendingTxn | GenerationStatus::Staging))
    {
        return Err(BootStateError::Validation(format!(
            "generation '{}' is still in status '{}' (run reconcile-boot or txn-abort first)",
            in_flight.id, in_flight.status
        )));
    }

    let prev_good_id = ensure_baseline_good(opts, backend, &store)?;
    let pin_opts = opts.pin_options();
    let pre_kernel = store
        .load_manifest(&prev_good_id)
        .ok()
        .and_then(|m| m.active_kernel)
        .filter(|kv| opts.boot_root.join(format!("vmlinuz-{kv}")).is_file())
        .or_else(|| detect_target_kernel(&opts.target_root, &opts.boot_root, None).ok());
    pin_retained_pre_transaction(&pin_opts, pre_kernel.as_deref())?;

    let new_gen_id = match &params.gen_id {
        Some(custom) => {
            validate_gen_id(custom)?;
            custom.clone()
        }
        None => next_unique_gen_id(&store, "gen")?,
    };

    let index_after_base = sync_store_init_and_layout(&store, &opts.target_root)?;
    let max_attempts = params.max_boot_attempts.max(1);
    store.create_generation(CreateGenerationParams {
        id: new_gen_id.clone(),
        parent_id: Some(prev_good_id.clone()),
        layout_version: Some(index_after_base.layout_version),
        reason: params.reason,
        max_boot_attempts: max_attempts,
        root_snapshot: format!(".blaze-snapshots/{new_gen_id}"),
        excluded_subvolumes: excluded_persistent_subvolumes(),
        artifacts: Vec::new(),
        active_kernel: None,
        package_set_sha256: None,
        blaze_packages: BTreeMap::new(),
        ai_transaction_id: None,
        notes: Some(format!("root={} parent={}", info.root_subvol, prev_good_id)),
    })?;

    // Ensure fallback snapshot BLS entry exists on /boot BEFORE writing blaze_txn=pending.
    sync_snapshot_bls_entries(&opts.target_root, &opts.boot_root, Some(&info.root_subvol), &store)?;
    let active_entry = pre_kernel
        .as_deref()
        .and_then(|kv| resolve_active_bls_entry_id(&opts.target_root, &opts.boot_root, kv));
    let fallback_entry = snapshot_bls_entry_id(&opts.target_root, &prev_good_id);

    // Persist power-cut detection flag to /boot BEFORE entering package mutation (`pending_txn`).
    let mut boot_state = adapter.load_state()?;
    boot_state.blaze_txn = BootTxnFlag::Pending;
    boot_state.boot_tries = 0;
    boot_state.blaze_active_gen = Some(new_gen_id.clone());
    boot_state.blaze_active_entry = active_entry;
    boot_state.blaze_fallback_gen = Some(prev_good_id.clone());
    boot_state.blaze_fallback_entry = Some(fallback_entry);
    boot_state.blaze_fallback_kernel = pre_kernel.clone();
    boot_state.blaze_boot_mode = None;
    boot_state.boot_success = 0;
    boot_state.bere_escalation = false;
    adapter.save_state(&boot_state)?;

    store.transition(
        &new_gen_id,
        GenerationStatus::PendingTxn,
        Some("blaze-bootctl txn-begin"),
    )?;

    save_active_txn(
        &state_dir,
        &ActiveTransactionRecord {
            schema_version: 1,
            generation_id: new_gen_id.clone(),
            parent_good_id: prev_good_id.clone(),
            pre_kernel,
            reason: params.reason,
            started_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
        },
    )?;

    sync_limine_if_active_locked(opts, &adapter, Some(&store), Some(&info.root_subvol), &boot_state)?;

    Ok(TxnBeginReport {
        outcome: TxnBeginOutcome::Started,
        generation_id: Some(new_gen_id),
        parent_good_id: Some(prev_good_id),
        layout_migrated_v2,
        adapter_state: adapter.load_state()?,
    })
}

/// Finalizes a successful transaction (`PENDING_TXN -> TRIAL(N)`), creating its Btrfs snapshot,
/// verifying kernel drivers (`akmods`/MOK), pinning artifacts, and arming `boot_tries`.
pub fn txn_commit(
    opts: &BootStateOptions,
    backend: &dyn RootBackend,
    params: &TxnCommitParams,
) -> Result<TxnCommitReport, BootStateError> {
    ensure_mutate_allowed(opts)?;
    let _lock = BootStateLock::acquire_exclusive(opts)?;
    ensure_no_pending_reboot_after_swap(opts)?;

    let store = GenerationStore::new(opts.resolve_gen_root());
    let state_dir = opts.resolve_blaze_state_dir();
    let active_rec = load_active_txn(&state_dir)?;
    let index = store.load_index()?;

    let gen_id = match (&params.gen_id, &active_rec) {
        (Some(id), _) => {
            validate_gen_id(id)?;
            id.clone()
        }
        (None, Some(rec)) => rec.generation_id.clone(),
        (None, None) => index
            .generations
            .iter()
            .find(|g| g.status == GenerationStatus::PendingTxn)
            .map(|g| g.id.clone())
            .ok_or_else(|| {
                BootStateError::Validation("no active pending_txn generation found for txn-commit".into())
            })?,
    };

    let manifest = store.load_manifest(&gen_id)?;
    if manifest.status != GenerationStatus::PendingTxn {
        return Err(BootStateError::Validation(format!(
            "generation '{}' has status '{}' (expected 'pending_txn')",
            gen_id, manifest.status
        )));
    }

    let parent_good_id = active_rec
        .as_ref()
        .filter(|r| r.generation_id == gen_id)
        .map(|r| r.parent_good_id.clone())
        .or(manifest.parent_id.clone())
        .or(index.active_good_id.clone())
        .ok_or_else(|| BootStateError::Validation("missing parent_good_id for txn-commit".into()))?;
    let pre_kernel = active_rec
        .as_ref()
        .and_then(|r| r.pre_kernel.clone())
        .or_else(|| store.load_manifest(&parent_good_id).ok().and_then(|m| m.active_kernel));

    let root_snapshot = backend.create_snapshot(opts, &gen_id)?;
    let target_kver = detect_target_kernel(&opts.target_root, &opts.boot_root, params.kernel.as_deref())?;
    let pin_opts = opts.pin_options();
    let adapter = opts.composite_adapter();
    let btrfs_info = backend.detect_root(opts)?;

    let kernel_changed = pre_kernel.as_deref() != Some(target_kver.as_str());
    if params.run_driver_gate && (kernel_changed || params.force_driver_gate) {
        let mut dg_cfg = DriverGateConfig::from_env(
            target_kver.clone(),
            pre_kernel.clone(),
            Some(gen_id.clone()),
        );
        for extra in &params.driver_gate_critical {
            if !extra.trim().is_empty() && !dg_cfg.critical_overrides.iter().any(|c| c.eq_ignore_ascii_case(extra)) {
                dg_cfg.critical_overrides.push(extra.trim().to_owned());
            }
        }
        if let Err(pin_err) = run_driver_gate(&pin_opts, &dg_cfg) {
            if let blaze_kernel_pin::error::PinError::DriverGateBlocked { kver, reason } = pin_err {
                let alert = serde_json::json!({
                    "generation_id": gen_id,
                    "failed_kernel": kver,
                    "held_kernel": pre_kernel,
                    "reason": reason,
                    "timestamp": Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
                });
                let _ = atomic_write_json(&state_dir.join(DRIVER_GATE_ALERT_FILE), &alert);
                let held_entry = pre_kernel
                    .as_deref()
                    .and_then(|kv| resolve_active_bls_entry_id(&opts.target_root, &opts.boot_root, kv));
                let held_state = BootAdapterState {
                    schema_version: 1,
                    blaze_txn: BootTxnFlag::Idle,
                    boot_tries: 0,
                    blaze_active_gen: Some(parent_good_id.clone()),
                    blaze_active_entry: held_entry.clone(),
                    blaze_fallback_gen: None,
                    blaze_fallback_entry: None,
                    blaze_fallback_kernel: None,
                    blaze_boot_mode: None,
                    boot_counter: 0,
                    boot_success: 1,
                    bere_escalation: false,
                    post_rollback_guard_gen: None,
                    updated_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
                };
                let _ = adapter.save_state(&held_state);
                if let Some(ref entry) = held_entry {
                    let _ = adapter.set_saved_entry(entry);
                }
                let _ = sync_limine_if_active_locked(
                    opts,
                    &adapter,
                    Some(&store),
                    btrfs_info.as_ref().map(|i| i.root_subvol.as_str()),
                    &held_state,
                );
                remove_active_txn(&state_dir);
                return Err(BootStateError::DriverGateBlocked { kver, reason });
            }
            return Err(pin_err.into());
        }
    }

    pin_generation(&pin_opts, &gen_id, &target_kver, false)?;
    if kernel_changed && adapter.kind() == BootloaderKind::LimineDegraded {
        let k_bytes = fs::metadata(opts.boot_root.join(format!("vmlinuz-{target_kver}")))
            .map(|m| m.len())
            .unwrap_or(0)
            .saturating_add(
                fs::metadata(opts.boot_root.join(format!("initramfs-{target_kver}.img")))
                    .map(|m| m.len())
                    .unwrap_or(0),
            );
        check_limine_esp_budget(opts, adapter.kind(), Some(k_bytes))?;
    }
    store.transition(&gen_id, GenerationStatus::Trial, Some("txn-commit"))?;

    let _ = sync_snapshot_bls_entries(
        &opts.target_root,
        &opts.boot_root,
        btrfs_info.as_ref().map(|i| i.root_subvol.as_str()),
        &store,
    );

    let active_entry = resolve_active_bls_entry_id(&opts.target_root, &opts.boot_root, &target_kver);
    let fallback_entry = snapshot_bls_entry_id(&opts.target_root, &parent_good_id);
    let trial_state = BootAdapterState {
        schema_version: 1,
        blaze_txn: BootTxnFlag::Done,
        boot_tries: manifest.max_boot_attempts,
        blaze_active_gen: Some(gen_id.clone()),
        blaze_active_entry: active_entry.clone(),
        blaze_fallback_gen: Some(parent_good_id.clone()),
        blaze_fallback_entry: Some(fallback_entry),
        blaze_fallback_kernel: pre_kernel.clone(),
        blaze_boot_mode: None,
        boot_counter: 0,
        boot_success: 0,
        bere_escalation: false,
        post_rollback_guard_gen: None,
        updated_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
    };
    adapter.save_state(&trial_state)?;
    if let Some(ref entry) = active_entry {
        adapter.set_saved_entry(entry)?;
    }
    sync_limine_if_active_locked(
        opts,
        &adapter,
        Some(&store),
        btrfs_info.as_ref().map(|i| i.root_subvol.as_str()),
        &trial_state,
    )?;
    remove_active_txn(&state_dir);

    Ok(TxnCommitReport {
        generation_id: gen_id,
        parent_good_id,
        kernel_version: target_kver,
        root_snapshot,
        status: GenerationStatus::Trial,
        adapter_state: adapter.load_state()?,
    })
}

/// Aborts a failing/cancelled `PENDING_TXN` generation cleanly and restores parent `GOOD` if requested.
pub fn txn_abort(
    opts: &BootStateOptions,
    backend: &dyn RootBackend,
    gen_id_override: Option<&str>,
    restore_root: bool,
    reason: &str,
) -> Result<RollbackReport, BootStateError> {
    ensure_mutate_allowed(opts)?;
    let _lock = BootStateLock::acquire_exclusive(opts)?;

    let store = GenerationStore::new(opts.resolve_gen_root());
    let state_dir = opts.resolve_blaze_state_dir();
    let adapter = opts.composite_adapter();
    let cur_state = adapter.load_state()?;
    let active_rec = load_active_txn(&state_dir)?;
    let index = store.load_index()?;
    let btrfs_info = backend.detect_root(opts)?;

    let from_id = gen_id_override
        .map(str::to_owned)
        .or_else(|| active_rec.as_ref().map(|r| r.generation_id.clone()))
        .or_else(|| {
            index
                .generations
                .iter()
                .find(|g| matches!(g.status, GenerationStatus::PendingTxn | GenerationStatus::Staging))
                .map(|g| g.id.clone())
        })
        .ok_or_else(|| BootStateError::Validation("no active pending_txn generation to abort".into()))?;

    let fallback_id = find_eligible_fallback(
        &store,
        active_rec
            .as_ref()
            .map(|r| r.parent_good_id.as_str())
            .or(cur_state.blaze_fallback_gen.as_deref()),
        &index,
    )?
    .ok_or_else(|| {
        let m = store.load_manifest(&from_id);
        let mut s = cur_state.clone();
        if let Ok(mf) = m {
            let _ = mark_generation_bad_without_fallback(&store, &mf, reason);
        }
        arm_bere_and_err(
            opts,
            &adapter,
            &mut s,
            &state_dir,
            Some(&store),
            btrfs_info.as_ref().map(|i| i.root_subvol.as_str()),
            "no eligible GOOD fallback target during txn-abort".into(),
        )
    })?;

    let (leftover, restored_kver, next_state) = execute_rollback_to_target(
        opts,
        backend,
        &adapter,
        &store,
        &from_id,
        &fallback_id,
        reason,
        restore_root,
        SwapMode::Restore,
        false,
        0,
    )?;
    remove_active_txn(&state_dir);

    Ok(RollbackReport {
        from_generation_id: Some(from_id),
        to_generation_id: fallback_id,
        leftover_subvolume: leftover.map(|l| l.subvol_name),
        restored_kernel: restored_kver,
        adapter_state: next_state,
    })
}

fn reconcile_stamp_path(opts: &BootStateOptions) -> Option<PathBuf> {
    is_live_system_root(&opts.target_root).then(|| PathBuf::from(LIVE_RECONCILE_STAMP))
}

fn write_live_reconcile_stamp(path: Option<&Path>) {
    let Some(p) = path else {
        return;
    };
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(p, b"1\n");
}

fn pending_reboot_marker_path(opts: &BootStateOptions) -> PathBuf {
    opts.target_root.join(PENDING_REBOOT_AFTER_SWAP_REL)
}

fn current_boot_id() -> Option<String> {
    fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn write_pending_reboot_after_swap(opts: &BootStateOptions) {
    // On live `/` under chroot-based tests without systemd PID 1, `/run` is not a
    // reboot-cleared tmpfs; only write on live root when systemd is active, or on
    // non-live temp target roots for deterministic unit/integration testing.
    if is_live_system_root(&opts.target_root) && !Path::new("/run/systemd/system").is_dir() {
        return;
    }
    let marker = pending_reboot_marker_path(opts);
    let body = current_boot_id()
        .map(|id| format!("{id}\n"))
        .unwrap_or_else(|| "1\n".to_owned());
    let _ = atomic_write_text(&marker, &body);
}

fn ensure_no_pending_reboot_after_swap(opts: &BootStateOptions) -> Result<(), BootStateError> {
    let marker = pending_reboot_marker_path(opts);
    if !marker.is_file() {
        return Ok(());
    }
    let recorded = fs::read_to_string(&marker).unwrap_or_default();
    let trimmed = recorded.trim();
    if is_live_system_root(&opts.target_root)
        && !trimmed.is_empty()
        && trimmed != "1"
    {
        if let Some(cur) = current_boot_id() {
            if cur != trimmed {
                // Stale marker from an earlier boot; remove and proceed cleanly.
                let _ = fs::remove_file(&marker);
                return Ok(());
            }
        }
    }
    Err(BootStateError::Validation(
        "root subvolume was swapped on this boot; reboot before mutating generations or running updates"
            .into(),
    ))
}

/// Evaluates boot-time state on startup: catches interrupted `PENDING_TXN` power cuts,
/// decrements `TRIAL(N)` boot counters or triggers rollback on exhaustion, and enforces T9 `BERE`.
pub fn reconcile_boot(
    opts: &BootStateOptions,
    backend: &dyn RootBackend,
    params: &ReconcileParams,
) -> Result<ReconcileReport, BootStateError> {
    ensure_mutate_allowed(opts)?;
    let _lock = BootStateLock::acquire_exclusive(opts)?;

    let adapter = opts.composite_adapter();
    let Some(btrfs_info) = backend.detect_root(opts)? else {
        let mut st = adapter.load_state()?;
        if params.explicit_rollback_requested {
            let _ = scrub_offline_update_triggers(&opts.target_root);
            st.blaze_txn = BootTxnFlag::Idle;
            st.boot_tries = 0;
            st.blaze_fallback_gen = None;
            st.blaze_fallback_entry = None;
            st.blaze_fallback_kernel = None;
            st.blaze_boot_mode = None;
            st.boot_counter = 0;
            st.boot_success = 1;
            st.bere_escalation = false;
            st.post_rollback_guard_gen = None;
            let _ = adapter.save_state(&st);
            return Ok(ReconcileReport {
                outcome: ReconcileOutcome::OfflineUpdateCancelled,
                active_generation_id: None,
                rolled_back_from: None,
                leftover_subvolume: None,
                restored_kernel: None,
                booted_from_snapshot: false,
                reboot_recommended: false,
                adapter_state: st,
            });
        }
        return Ok(ReconcileReport {
            outcome: ReconcileOutcome::SkippedUnsupportedFs,
            active_generation_id: None,
            rolled_back_from: None,
            leftover_subvolume: None,
            restored_kernel: None,
            booted_from_snapshot: false,
            reboot_recommended: false,
            adapter_state: st,
        });
    };

    let booted_from_snapshot = btrfs_info.root_subvol.contains(".blaze-snapshots/")
        || btrfs_info.root_subvol.contains(".snapshots/");
    let stamp_path = reconcile_stamp_path(opts);

    let store = GenerationStore::new(opts.resolve_gen_root());
    if !store.root().join("registry.json").is_file() {
        let mut st = adapter.load_state()?;
        if params.explicit_rollback_requested {
            let _ = scrub_offline_update_triggers(&opts.target_root);
            st.blaze_txn = BootTxnFlag::Idle;
            st.boot_tries = 0;
            st.blaze_fallback_gen = None;
            st.blaze_fallback_entry = None;
            st.blaze_fallback_kernel = None;
            st.blaze_boot_mode = None;
            st.boot_counter = 0;
            st.boot_success = 1;
            st.bere_escalation = false;
            st.post_rollback_guard_gen = None;
            let _ = adapter.save_state(&st);
            if !booted_from_snapshot {
                write_live_reconcile_stamp(stamp_path.as_deref());
            }
            return Ok(ReconcileReport {
                outcome: ReconcileOutcome::OfflineUpdateCancelled,
                active_generation_id: None,
                rolled_back_from: None,
                leftover_subvolume: None,
                restored_kernel: None,
                booted_from_snapshot,
                reboot_recommended: false,
                adapter_state: st,
            });
        }
        if !booted_from_snapshot {
            write_live_reconcile_stamp(stamp_path.as_deref());
        }
        return Ok(ReconcileReport {
            outcome: ReconcileOutcome::SteadyGood,
            active_generation_id: None,
            rolled_back_from: None,
            leftover_subvolume: None,
            restored_kernel: None,
            booted_from_snapshot,
            reboot_recommended: false,
            adapter_state: st,
        });
    }

    let state_dir = opts.resolve_blaze_state_dir();
    let index = store.load_index()?;
    let mut state = adapter.load_state()?;

    // 1. Interrupted update power-cut detection (`blaze_txn == Pending` or `pending_txn`/`staging` gen).
    let interrupted_id = index
        .generations
        .iter()
        .find(|g| g.status == GenerationStatus::PendingTxn)
        .or_else(|| {
            index
                .generations
                .iter()
                .find(|g| g.status == GenerationStatus::Staging)
        })
        .map(|g| g.id.clone());

    // 0. Explicit user rollback / cancel-update request from GRUB (`blaze.rollback=1`).
    if params.explicit_rollback_requested {
        let scrubbed = scrub_offline_update_triggers(&opts.target_root);

        let active_unsealed_id = interrupted_id
            .clone()
            .or_else(|| {
                state
                    .blaze_active_gen
                    .as_deref()
                    .and_then(|id| {
                        index
                            .generations
                            .iter()
                            .find(|g| g.id == id && g.status == GenerationStatus::Trial)
                            .map(|g| g.id.clone())
                    })
                    .or_else(|| {
                        index
                            .generations
                            .iter()
                            .find(|g| g.status == GenerationStatus::Trial)
                            .map(|g| g.id.clone())
                    })
            })
            .or_else(|| {
                (state.blaze_txn == BootTxnFlag::Pending)
                    .then(|| state.blaze_active_gen.clone())
                    .flatten()
            });

        if let Some(from_id) = active_unsealed_id {
            if let Some(fallback_id) = find_eligible_fallback(
                &store,
                state.blaze_fallback_gen.as_deref(),
                &index,
            )? {
                let (leftover, restored_kver, next_state) = execute_rollback_to_target(
                    opts,
                    backend,
                    &adapter,
                    &store,
                    &from_id,
                    &fallback_id,
                    "manual rollback requested via GRUB (blaze.rollback=1)",
                    params.perform_root_swap,
                    SwapMode::Restore,
                    false,
                    0,
                )?;
                remove_active_txn(&state_dir);
                let swapped = leftover.is_some();
                return Ok(ReconcileReport {
                    outcome: ReconcileOutcome::RolledBackManualRequest,
                    active_generation_id: Some(fallback_id),
                    rolled_back_from: Some(from_id),
                    leftover_subvolume: leftover.map(|l| l.subvol_name),
                    restored_kernel: restored_kver,
                    booted_from_snapshot,
                    reboot_recommended: params.perform_root_swap
                        && (booted_from_snapshot || swapped),
                    adapter_state: next_state,
                });
            }
        }

        if booted_from_snapshot {
            if let Some(target_good_id) = find_eligible_fallback(
                &store,
                state
                    .blaze_fallback_gen
                    .as_deref()
                    .or(index.active_good_id.as_deref()),
                &index,
            )? {
                let target_manifest =
                    validate_rollback_preconditions(&store, None, &target_good_id)?;
                let mut leftover = None;
                if params.perform_root_swap {
                    let entry = backend.swap_root(
                        &btrfs_info,
                        &target_manifest.root_snapshot,
                        &target_good_id,
                        SwapMode::Restore,
                    )?;
                    record_leftover_subvol(&state_dir, entry.clone())?;
                    write_pending_reboot_after_swap(opts);
                    leftover = Some(entry);
                }
                let pin_opts = opts.pin_options();
                let restored_kver = if archive_root(&pin_opts.boot_root)
                    .join(&target_good_id)
                    .join("artifacts.json")
                    .is_file()
                {
                    Some(restore_pinned_kernel_to_boot(&pin_opts, &target_good_id, "root")?)
                } else {
                    target_manifest.active_kernel.clone()
                };
                let _ = sync_snapshot_bls_entries_with_options(
                    &opts.target_root,
                    &opts.boot_root,
                    Some("root"),
                    &store,
                    true,
                );
                let restored_entry = restored_kver.as_deref().and_then(|kv| {
                    resolve_active_bls_entry_id(&opts.target_root, &opts.boot_root, kv)
                });
                let next_state = BootAdapterState {
                    schema_version: 1,
                    blaze_txn: BootTxnFlag::Idle,
                    boot_tries: 0,
                    blaze_active_gen: Some(target_good_id.clone()),
                    blaze_active_entry: restored_entry.clone(),
                    blaze_fallback_gen: None,
                    blaze_fallback_entry: None,
                    blaze_fallback_kernel: None,
                    blaze_boot_mode: None,
                    boot_counter: 0,
                    boot_success: 1,
                    bere_escalation: false,
                    post_rollback_guard_gen: None,
                    updated_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
                };
                adapter.save_state(&next_state)?;
                if let Some(ref e) = restored_entry {
                    adapter.set_saved_entry(e)?;
                }
                let reloaded = adapter.load_state()?;
                sync_limine_if_active_locked_with_probe(
                    opts,
                    &adapter,
                    Some(&store),
                    Some("root"),
                    &reloaded,
                    true,
                )?;
                remove_active_txn(&state_dir);
                return Ok(ReconcileReport {
                    outcome: ReconcileOutcome::RolledBackManualRequest,
                    active_generation_id: Some(target_good_id),
                    rolled_back_from: None,
                    leftover_subvolume: leftover.map(|l| l.subvol_name),
                    restored_kernel: restored_kver,
                    booted_from_snapshot,
                    reboot_recommended: params.perform_root_swap,
                    adapter_state: reloaded,
                });
            }
        }

        // If staged offline-update triggers were scrubbed on an already-healthy root,
        // treat this as an explicit update cancellation and keep the current GOOD generation.
        if !scrubbed.is_empty() {
            state.blaze_txn = BootTxnFlag::Idle;
            state.boot_tries = 0;
            state.blaze_fallback_gen = None;
            state.blaze_fallback_entry = None;
            state.blaze_fallback_kernel = None;
            state.blaze_boot_mode = None;
            state.boot_counter = 0;
            state.boot_success = 1;
            state.bere_escalation = false;
            state.post_rollback_guard_gen = None;
            adapter.save_state(&state)?;
            let reloaded = adapter.load_state()?;
            sync_limine_if_active_locked(
                opts,
                &adapter,
                Some(&store),
                Some(&btrfs_info.root_subvol),
                &reloaded,
            )?;
            remove_active_txn(&state_dir);
            write_live_reconcile_stamp(stamp_path.as_deref());
            return Ok(ReconcileReport {
                outcome: ReconcileOutcome::OfflineUpdateCancelled,
                active_generation_id: index.active_good_id,
                rolled_back_from: None,
                leftover_subvolume: None,
                restored_kernel: None,
                booted_from_snapshot,
                reboot_recommended: false,
                adapter_state: reloaded,
            });
        }

        // Otherwise, if an older eligible GOOD generation exists, roll back active GOOD -> previous GOOD.
        if let Some(cur_good) = index.active_good_id.clone() {
            let eligible = store.eligible_rollback_targets()?;
            let parent_pref = store
                .load_manifest(&cur_good)
                .ok()
                .and_then(|m| m.parent_id)
                .filter(|pid| pid != &cur_good && eligible.iter().any(|g| &g.id == pid));
            let prev_good = parent_pref
                .or_else(|| eligible.into_iter().find(|g| g.id != cur_good).map(|g| g.id));
            if let Some(fallback_id) = prev_good {
                let (leftover, restored_kver, next_state) = execute_rollback_to_target(
                    opts,
                    backend,
                    &adapter,
                    &store,
                    &cur_good,
                    &fallback_id,
                    "manual rollback from steady GOOD via GRUB (blaze.rollback=1)",
                    params.perform_root_swap,
                    SwapMode::Restore,
                    false,
                    0,
                )?;
                remove_active_txn(&state_dir);
                let swapped = leftover.is_some();
                return Ok(ReconcileReport {
                    outcome: ReconcileOutcome::RolledBackManualRequest,
                    active_generation_id: Some(fallback_id),
                    rolled_back_from: Some(cur_good),
                    leftover_subvolume: leftover.map(|l| l.subvol_name),
                    restored_kernel: restored_kver,
                    booted_from_snapshot,
                    reboot_recommended: params.perform_root_swap && swapped,
                    adapter_state: next_state,
                });
            }
        }

        // Only one GOOD generation and nothing pending -> clear counters and continue boot cleanly.
        state.blaze_txn = BootTxnFlag::Idle;
        state.boot_tries = 0;
        state.blaze_fallback_gen = None;
        state.blaze_fallback_entry = None;
        state.blaze_fallback_kernel = None;
        state.blaze_boot_mode = None;
        state.boot_counter = 0;
        state.boot_success = 1;
        state.bere_escalation = false;
        state.post_rollback_guard_gen = None;
        adapter.save_state(&state)?;
        let reloaded = adapter.load_state()?;
        sync_limine_if_active_locked(
            opts,
            &adapter,
            Some(&store),
            Some(&btrfs_info.root_subvol),
            &reloaded,
        )?;
        remove_active_txn(&state_dir);
        write_live_reconcile_stamp(stamp_path.as_deref());
        return Ok(ReconcileReport {
            outcome: ReconcileOutcome::OfflineUpdateCancelled,
            active_generation_id: index.active_good_id,
            rolled_back_from: None,
            leftover_subvolume: None,
            restored_kernel: None,
            booted_from_snapshot,
            reboot_recommended: false,
            adapter_state: reloaded,
        });
    }

    if params.once_per_boot
        && !params.explicit_rollback_requested
        && params.force_fail_reason.is_none()
        && state.blaze_txn != BootTxnFlag::Pending
        && interrupted_id.is_none()
        && !booted_from_snapshot
        && stamp_path.as_deref().is_some_and(Path::is_file)
    {
        if let Some(trial) = index.generations.iter().find(|g| g.status == GenerationStatus::Trial) {
            return Ok(ReconcileReport {
                outcome: ReconcileOutcome::TrialAttemptRecorded,
                active_generation_id: Some(trial.id.clone()),
                rolled_back_from: None,
                leftover_subvolume: None,
                restored_kernel: None,
                booted_from_snapshot: false,
                reboot_recommended: false,
                adapter_state: state,
            });
        }
        return Ok(ReconcileReport {
            outcome: ReconcileOutcome::SteadyGood,
            active_generation_id: index.active_good_id,
            rolled_back_from: None,
            leftover_subvolume: None,
            restored_kernel: None,
            booted_from_snapshot: false,
            reboot_recommended: false,
            adapter_state: state,
        });
    }

    if state.blaze_txn == BootTxnFlag::Pending || interrupted_id.is_some() {
        let from_id = interrupted_id
            .or_else(|| state.blaze_active_gen.clone())
            .ok_or_else(|| {
                BootStateError::Validation("blaze_txn=pending set without generation id".into())
            })?;
        let fallback_opt =
            find_eligible_fallback(&store, state.blaze_fallback_gen.as_deref(), &index)?;
        let Some(fallback_id) = fallback_opt else {
            if let Ok(m) = store.load_manifest(&from_id) {
                let _ = mark_generation_bad_without_fallback(
                    &store,
                    &m,
                    "power-cut recovery failed: no good fallback",
                );
            }
            return Err(arm_bere_and_err(
                opts,
                &adapter,
                &mut state,
                &state_dir,
                Some(&store),
                Some(&btrfs_info.root_subvol),
                "interrupted pending_txn with no eligible GOOD rollback target".into(),
            ));
        };

        let (leftover, restored_kver, next_state) = execute_rollback_to_target(
            opts,
            backend,
            &adapter,
            &store,
            &from_id,
            &fallback_id,
            "power-cut: interrupted pending_txn rolled back to previous GOOD",
            params.perform_root_swap,
            SwapMode::Restore,
            true,
            1,
        )?;
        remove_active_txn(&state_dir);
        let swapped = leftover.is_some();
        return Ok(ReconcileReport {
            outcome: ReconcileOutcome::RolledBackPowerCut,
            active_generation_id: Some(fallback_id),
            rolled_back_from: Some(from_id),
            leftover_subvolume: leftover.map(|l| l.subvol_name),
            restored_kernel: restored_kver,
            booted_from_snapshot,
            reboot_recommended: params.perform_root_swap && (booted_from_snapshot || swapped),
            adapter_state: next_state,
        });
    }

    // 2. T9 Loop-Breaker: second fault while post-rollback guard is still active -> arm BERE.
    if let Some(ref guarded_id) = state.post_rollback_guard_gen.clone() {
        if let Some(ref reason) = params.force_fail_reason {
            return Err(arm_bere_and_err(
                opts,
                &adapter,
                &mut state,
                &state_dir,
                Some(&store),
                Some(&btrfs_info.root_subvol),
                format!("post-rollback system '{guarded_id}' failed ({reason})"),
            ));
        }
        if state.boot_counter >= 3 {
            return Err(arm_bere_and_err(
                opts,
                &adapter,
                &mut state,
                &state_dir,
                Some(&store),
                Some(&btrfs_info.root_subvol),
                format!("post-rollback boot loop detected on '{guarded_id}' (boot_counter >= 3)"),
            ));
        }
        if params.consume_try {
            state.boot_counter = state.boot_counter.saturating_add(1);
            adapter.save_state(&state)?;
            state = adapter.load_state()?;
            if state.boot_counter >= 3 {
                sync_limine_if_active_locked(
                    opts,
                    &adapter,
                    Some(&store),
                    Some(&btrfs_info.root_subvol),
                    &state,
                )?;
            }
        }
        if !booted_from_snapshot {
            write_live_reconcile_stamp(stamp_path.as_deref());
        }
        return Ok(ReconcileReport {
            outcome: ReconcileOutcome::SteadyGood,
            active_generation_id: Some(guarded_id.clone()),
            rolled_back_from: None,
            leftover_subvolume: None,
            restored_kernel: None,
            booted_from_snapshot,
            reboot_recommended: false,
            adapter_state: state,
        });
    }

    // 3. Active TRIAL generation boot counting & exhaustion rollback.
    let trial_summary = state
        .blaze_active_gen
        .as_deref()
        .and_then(|id| index.generations.iter().find(|g| g.id == id && g.status == GenerationStatus::Trial))
        .or_else(|| index.generations.iter().find(|g| g.status == GenerationStatus::Trial));

    if let Some(ts) = trial_summary {
        let trial_id = ts.id.clone();
        let mut manifest = store.load_manifest(&trial_id)?;
        let grub_reported_exhausted =
            state.blaze_boot_mode.as_deref() == Some("fallback_exhausted") || booted_from_snapshot;

        // Reconcile any pre-boot GRUB decrements on `boot_tries` into GenerationStore.
        let mut preboot_consumed = false;
        let remaining_expected = manifest.max_boot_attempts.saturating_sub(manifest.boot_attempts);
        if state.boot_tries < remaining_expected {
            let missed = remaining_expected - state.boot_tries;
            for _ in 0..missed {
                if manifest.boot_attempts < manifest.max_boot_attempts {
                    manifest = store.record_boot_attempt(&trial_id)?;
                    preboot_consumed = true;
                }
            }
        }

        let rollback_reason: Option<(&str, ReconcileOutcome)> = if params.force_fail_reason.is_some()
        {
            Some((
                params.force_fail_reason.as_deref().unwrap_or("system health gate failed"),
                ReconcileOutcome::RolledBackHealthFailed,
            ))
        } else if grub_reported_exhausted
            || (!preboot_consumed
                && (state.boot_tries == 0 || manifest.boot_attempts >= manifest.max_boot_attempts))
        {
            Some((
                "trial boot attempts exhausted; rolled back to previous GOOD",
                ReconcileOutcome::RolledBackTrialExhausted,
            ))
        } else {
            None
        };

        if let Some((reason, outcome)) = rollback_reason {
            let fallback_opt =
                find_eligible_fallback(&store, state.blaze_fallback_gen.as_deref(), &index)?;
            let Some(fallback_id) = fallback_opt else {
                let _ = mark_generation_bad_without_fallback(&store, &manifest, reason);
                return Err(arm_bere_and_err(
                    opts,
                    &adapter,
                    &mut state,
                    &state_dir,
                    Some(&store),
                    Some(&btrfs_info.root_subvol),
                    format!("rollback of '{trial_id}' failed: no eligible GOOD generation"),
                ));
            };
            let (leftover, restored_kver, next_state) = execute_rollback_to_target(
                opts,
                backend,
                &adapter,
                &store,
                &trial_id,
                &fallback_id,
                reason,
                params.perform_root_swap,
                SwapMode::Restore,
                true,
                1,
            )?;
            remove_active_txn(&state_dir);
            let swapped = leftover.is_some();
            return Ok(ReconcileReport {
                outcome,
                active_generation_id: Some(fallback_id),
                rolled_back_from: Some(trial_id),
                leftover_subvolume: leftover.map(|l| l.subvol_name),
                restored_kernel: restored_kver,
                booted_from_snapshot,
                reboot_recommended: params.perform_root_swap && (booted_from_snapshot || swapped),
                adapter_state: next_state,
            });
        }

        if params.consume_try {
            if !preboot_consumed {
                store.record_boot_attempt(&trial_id)?;
                state.boot_tries = state.boot_tries.saturating_sub(1);
            }
            state.boot_counter = state.boot_counter.saturating_add(1);
            state.boot_success = 0;
            adapter.save_state(&state)?;
            state = adapter.load_state()?;
            if state.boot_tries == 0 {
                // On Limine (degraded), this is the final trial attempt: pre-arm fallback
                // snapshot in `limine.conf` so an unhandled crash before `mark-good` recovers.
                sync_limine_if_active_locked(
                    opts,
                    &adapter,
                    Some(&store),
                    Some(&btrfs_info.root_subvol),
                    &state,
                )?;
            }
            if !booted_from_snapshot {
                write_live_reconcile_stamp(stamp_path.as_deref());
            }
            return Ok(ReconcileReport {
                outcome: ReconcileOutcome::TrialAttemptRecorded,
                active_generation_id: Some(trial_id),
                rolled_back_from: None,
                leftover_subvolume: None,
                restored_kernel: None,
                booted_from_snapshot,
                reboot_recommended: false,
                adapter_state: state,
            });
        }

        if !booted_from_snapshot {
            write_live_reconcile_stamp(stamp_path.as_deref());
        }
        return Ok(ReconcileReport {
            outcome: ReconcileOutcome::TrialAttemptRecorded,
            active_generation_id: Some(trial_id),
            rolled_back_from: None,
            leftover_subvolume: None,
            restored_kernel: None,
            booted_from_snapshot,
            reboot_recommended: false,
            adapter_state: state,
        });
    }

    if !booted_from_snapshot {
        write_live_reconcile_stamp(stamp_path.as_deref());
    }
    Ok(ReconcileReport {
        outcome: ReconcileOutcome::SteadyGood,
        active_generation_id: index.active_good_id,
        rolled_back_from: None,
        leftover_subvolume: None,
        restored_kernel: None,
        booted_from_snapshot,
        reboot_recommended: false,
        adapter_state: state,
    })
}

/// Seals the booted `TRIAL` (or active `GOOD`) generation as healthy, clears boot counters and T9
/// guard, optionally cleans approved leftover `_old_` subvolumes and prunes old generations (`gc`).
pub fn mark_good(
    opts: &BootStateOptions,
    backend: &dyn RootBackend,
    gen_id_override: Option<&str>,
    prune_leftovers: bool,
    run_gc: bool,
) -> Result<MarkGoodReport, BootStateError> {
    ensure_mutate_allowed(opts)?;
    let _lock = BootStateLock::acquire_exclusive(opts)?;
    ensure_no_pending_reboot_after_swap(opts)?;
    mark_good_locked(opts, backend, gen_id_override, prune_leftovers, run_gc)
}

fn mark_good_locked(
    opts: &BootStateOptions,
    backend: &dyn RootBackend,
    gen_id_override: Option<&str>,
    prune_leftovers: bool,
    run_gc: bool,
) -> Result<MarkGoodReport, BootStateError> {
    let store = GenerationStore::new(opts.resolve_gen_root());
    let adapter = opts.composite_adapter();
    let index = store.load_index()?;
    let cur_state = adapter.load_state()?;

    let target_id = gen_id_override
        .map(str::to_owned)
        .or_else(|| {
            index
                .generations
                .iter()
                .find(|g| g.status == GenerationStatus::Trial)
                .map(|g| g.id.clone())
        })
        .or_else(|| {
            cur_state
                .blaze_active_gen
                .clone()
                .filter(|id| index.generations.iter().any(|g| &g.id == id && g.status == GenerationStatus::Good))
        })
        .or(index.active_good_id.clone())
        .ok_or_else(|| BootStateError::Validation("no trial or good generation available to mark-good".into()))?;

    let manifest = store.load_manifest(&target_id)?;
    let previous_status = manifest.status;
    if manifest.status == GenerationStatus::Trial {
        store.transition(&target_id, GenerationStatus::Good, Some("system health verified"))?;
    } else if manifest.status != GenerationStatus::Good {
        return Err(BootStateError::Validation(format!(
            "cannot mark generation '{}' with status '{}' as good",
            target_id, manifest.status
        )));
    }

    let active_entry = manifest
        .active_kernel
        .as_deref()
        .and_then(|kv| resolve_active_bls_entry_id(&opts.target_root, &opts.boot_root, kv));

    let next_state = BootAdapterState {
        schema_version: 1,
        blaze_txn: BootTxnFlag::Idle,
        boot_tries: 0,
        blaze_active_gen: Some(target_id.clone()),
        blaze_active_entry: active_entry.clone(),
        blaze_fallback_gen: None,
        blaze_fallback_entry: None,
        blaze_fallback_kernel: None,
        blaze_boot_mode: None,
        boot_counter: 0,
        boot_success: 1,
        bere_escalation: false,
        post_rollback_guard_gen: None,
        updated_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
    };
    adapter.save_state(&next_state)?;
    if let Some(ref entry) = active_entry {
        adapter.set_saved_entry(entry)?;
    }
    let btrfs_info = backend.detect_root(opts)?;
    let _ = sync_snapshot_bls_entries(
        &opts.target_root,
        &opts.boot_root,
        btrfs_info.as_ref().map(|i| i.root_subvol.as_str()),
        &store,
    );

    let removed_leftovers = if prune_leftovers {
        if let Some(ref info) = btrfs_info {
            backend.cleanup_leftovers(opts, info, &store)?
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };

    let gc_report = if run_gc {
        Some(gc_generations_and_snapshots_locked(
            opts,
            backend,
            &store,
            btrfs_info.as_ref().map(|i| i.root_subvol.as_str()),
            GcPolicy::default(),
            false,
        )?)
    } else {
        None
    };

    let final_state = adapter.load_state()?;
    if !run_gc {
        sync_limine_if_active_locked(
            opts,
            &adapter,
            Some(&store),
            btrfs_info.as_ref().map(|i| i.root_subvol.as_str()),
            &final_state,
        )?;
    }

    Ok(MarkGoodReport {
        generation_id: target_id,
        previous_status,
        removed_leftovers,
        gc_report,
        adapter_state: final_state,
    })
}

fn current_active_generation_id(opts: &BootStateOptions) -> Option<String> {
    let store = GenerationStore::new(opts.resolve_gen_root());
    if !store.root().join("registry.json").is_file() {
        return None;
    }
    let idx = store.load_index().ok()?;
    idx.generations
        .iter()
        .find(|g| g.status == GenerationStatus::Trial)
        .map(|g| g.id.clone())
        .or(idx.current_boot_id)
        .or(idx.active_good_id)
}

fn clear_legacy_recovery_triggers(opts: &BootStateOptions) {
    for rel in [
        "var/run/blaze_recovery_trigger",
        "run/blaze_recovery_trigger",
        "boot/bere/recovery_triggered",
        "etc/blaze_recovery_alert",
        "run/blaze_recovery_alert",
    ] {
        let _ = fs::remove_file(opts.target_root.join(rel));
    }
    let state_dir = opts.resolve_blaze_state_dir();
    let _ = fs::remove_file(state_dir.join("berp-trigger"));
    if state_dir.is_dir() || state_dir.join("berp-counter").exists() {
        if fs::create_dir_all(&state_dir).is_ok() {
            let _ = fs::set_permissions(&state_dir, fs::Permissions::from_mode(0o755));
            let counter_path = state_dir.join("berp-counter");
            if fs::write(&counter_path, "0\n").is_ok() {
                let _ = fs::set_permissions(&counter_path, fs::Permissions::from_mode(0o600));
            }
        }
    }
}

/// Runs Tier 1 `required.d` and `wanted.d` System Health checks without mutating boot state.
/// When `persist_report` is true and running on live root as non-root, persisting to `/var/lib/blaze/health`
/// requires write privileges; non-root callers against `/var/lib/blaze` receive `PermissionDenied`.
pub fn run_system_health(
    opts: &BootStateOptions,
    run_opts: &HealthRunOptions,
) -> Result<SystemHealthReport, BootStateError> {
    if run_opts.persist_report {
        ensure_mutate_allowed(opts)?;
    }
    let active_gen = current_active_generation_id(opts);
    let report = execute_health_checks(opts, run_opts, active_gen)?;
    if run_opts.persist_report {
        let _lock = BootStateLock::acquire_exclusive(opts)?;
        persist_health_report(&opts.resolve_blaze_state_dir(), &report)?;
    }
    Ok(report)
}

/// Verifies Tier 1 System Health (`required.d`), persists diagnostics under `/var/lib/blaze/health/`,
/// and seals the active boot as `GOOD` (`boot_success=1`, `boot_counter=0`) only if `required.d` passes.
/// Never waits for user session / autologin.
pub fn bless_boot(
    opts: &BootStateOptions,
    backend: &dyn RootBackend,
    params: &BlessBootParams,
) -> Result<BlessBootReport, BootStateError> {
    ensure_mutate_allowed(opts)?;
    let _lock = BootStateLock::acquire_exclusive(opts)?;
    ensure_no_pending_reboot_after_swap(opts)?;

    let store = GenerationStore::new(opts.resolve_gen_root());
    let adapter = opts.composite_adapter();
    let cur_state = adapter.load_state()?;

    let index_opt = if store.root().join("registry.json").is_file() {
        Some(store.load_index()?)
    } else {
        None
    };
    let active_gen = index_opt
        .as_ref()
        .and_then(|idx| {
            idx.generations
                .iter()
                .find(|g| g.status == GenerationStatus::Trial)
                .map(|g| g.id.clone())
                .or_else(|| idx.current_boot_id.clone())
                .or_else(|| idx.active_good_id.clone())
        })
        .or_else(|| cur_state.blaze_active_gen.clone());

    let health = execute_health_checks(opts, &params.health, active_gen)?;
    if params.health.persist_report {
        persist_health_report(&opts.resolve_blaze_state_dir(), &health)?;
    }

    let has_trial_gen_in_store = index_opt
        .as_ref()
        .is_some_and(|idx| idx.generations.iter().any(|g| g.status == GenerationStatus::Trial));

    if !health.required_passed {
        let trial_or_guard = has_trial_gen_in_store
            || cur_state.blaze_txn == BootTxnFlag::Done
            || cur_state.post_rollback_guard_gen.is_some();
        let reboot_scheduled =
            params.auto_reboot_on_trial_failure && trial_or_guard && !cur_state.bere_escalation;
        return Ok(BlessBootReport {
            outcome: BlessOutcome::FailedRequiredChecks,
            health,
            mark_good: None,
            reboot_scheduled,
            adapter_state: cur_state,
        });
    }

    let has_sealable_gen = index_opt.as_ref().is_some_and(|idx| {
        idx.generations
            .iter()
            .any(|g| matches!(g.status, GenerationStatus::Trial | GenerationStatus::Good))
    });

    let (outcome, mark_good_rep, final_state) = if has_sealable_gen {
        let rep = mark_good_locked(
            opts,
            backend,
            None,
            params.prune_leftovers,
            params.run_gc,
        )?;
        let st = rep.adapter_state.clone();
        (BlessOutcome::MarkedGood, Some(rep), st)
    } else {
        let next_state = BootAdapterState {
            schema_version: 1,
            blaze_txn: BootTxnFlag::Idle,
            boot_tries: 0,
            blaze_active_gen: cur_state.blaze_active_gen.clone(),
            blaze_active_entry: cur_state.blaze_active_entry.clone(),
            blaze_fallback_gen: None,
            blaze_fallback_entry: None,
            blaze_fallback_kernel: None,
            blaze_boot_mode: None,
            boot_counter: 0,
            boot_success: 1,
            bere_escalation: false,
            post_rollback_guard_gen: None,
            updated_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
        };
        adapter.save_state(&next_state)?;
        if let Some(ref entry) = next_state.blaze_active_entry {
            let _ = adapter.set_saved_entry(entry);
        }
        let btrfs_info = backend.detect_root(opts)?;
        let store_opt = index_opt.as_ref().map(|_| &store);
        let _ = sync_limine_if_active_locked(
            opts,
            &adapter,
            store_opt,
            btrfs_info.as_ref().map(|i| i.root_subvol.as_str()),
            &next_state,
        );
        (
            BlessOutcome::HealthyNoGenerationYet,
            None,
            adapter.load_state()?,
        )
    };

    if params.clear_legacy_triggers {
        clear_legacy_recovery_triggers(opts);
    }

    Ok(BlessBootReport {
        outcome,
        health,
        mark_good: mark_good_rep,
        reboot_scheduled: false,
        adapter_state: final_state,
    })
}

/// Performs an explicit manual rollback (or `promote` from a booted snapshot) through
/// `GenerationStore` + Btrfs subvolume swap + pinned `/boot` artifact restoration.
pub fn manual_rollback(
    opts: &BootStateOptions,
    backend: &dyn RootBackend,
    to_id_or_snap: &str,
    mode: SwapMode,
    reason: &str,
) -> Result<RollbackReport, BootStateError> {
    ensure_mutate_allowed(opts)?;
    let _lock = BootStateLock::acquire_exclusive(opts)?;
    ensure_no_pending_reboot_after_swap(opts)?;

    let store = GenerationStore::new(opts.resolve_gen_root());
    let adapter = opts.composite_adapter();
    let index = store.load_index()?;

    let to_id = if store.load_manifest(to_id_or_snap).is_ok() {
        to_id_or_snap.to_owned()
    } else {
        let short = short_snapshot_name(to_id_or_snap);
        index
            .generations
            .iter()
            .find_map(|g| {
                let m = store.load_manifest(&g.id).ok()?;
                (short_snapshot_name(&m.root_snapshot) == short).then(|| m.id)
            })
            .ok_or_else(|| {
                BootStateError::Validation(format!(
                    "generation or snapshot '{to_id_or_snap}' not found in registry"
                ))
            })?
    };

    let from_id = index
        .current_boot_id
        .clone()
        .or(index.active_good_id.clone())
        .filter(|id| id != &to_id);

    let (leftover, restored_kver, next_state) = if let Some(ref fid) = from_id {
        let (l, rk, ns) = execute_rollback_to_target(
            opts,
            backend,
            &adapter,
            &store,
            fid,
            &to_id,
            reason,
            true,
            mode,
            false,
            0,
        )?;
        (l, rk, ns)
    } else {
        let target_manifest = validate_rollback_preconditions(&store, None, &to_id)?;
        let info = backend.detect_root(opts)?.ok_or_else(|| {
            BootStateError::UnsupportedFs("non-btrfs root cannot swap subvolumes".into())
        })?;
        let entry = backend.swap_root(&info, &target_manifest.root_snapshot, &to_id, mode)?;
        record_leftover_subvol(&opts.resolve_blaze_state_dir(), entry.clone())?;
        write_pending_reboot_after_swap(opts);
        let rk = if archive_root(&opts.boot_root).join(&to_id).join("artifacts.json").is_file() {
            Some(restore_pinned_kernel_to_boot(&opts.pin_options(), &to_id, "root")?)
        } else {
            target_manifest.active_kernel
        };
        let _ = sync_snapshot_bls_entries_with_options(
            &opts.target_root,
            &opts.boot_root,
            Some("root"),
            &store,
            true,
        );
        let restored_entry = rk
            .as_deref()
            .and_then(|kv| resolve_active_bls_entry_id(&opts.target_root, &opts.boot_root, kv));
        let _ = scrub_offline_update_triggers(&opts.target_root);
        let mut st = adapter.load_state()?;
        st.blaze_active_gen = Some(to_id.clone());
        st.blaze_active_entry = restored_entry.clone();
        st.blaze_fallback_gen = None;
        st.blaze_fallback_entry = None;
        st.blaze_fallback_kernel = None;
        st.blaze_boot_mode = None;
        st.boot_tries = 0;
        st.boot_counter = 0;
        st.boot_success = 1;
        adapter.save_state(&st)?;
        if let Some(ref entry) = restored_entry {
            adapter.set_saved_entry(entry)?;
        }
        let reloaded = adapter.load_state()?;
        sync_limine_if_active_locked_with_probe(
            opts,
            &adapter,
            Some(&store),
            Some("root"),
            &reloaded,
            true,
        )?;
        (Some(entry), rk, reloaded)
    };

    Ok(RollbackReport {
        from_generation_id: from_id,
        to_generation_id: to_id,
        leftover_subvolume: leftover.map(|l| l.subvol_name),
        restored_kernel: restored_kver,
        adapter_state: next_state,
    })
}

/// Creates a manual Btrfs + GenerationStore generation (`good`, `pinned: false`), pins its kernel,
/// and syncs BLS snapshot entries.
pub fn create_manual_generation(
    opts: &BootStateOptions,
    backend: &dyn RootBackend,
    reason: GenerationReason,
    note: Option<&str>,
) -> Result<Manifest, BootStateError> {
    ensure_mutate_allowed(opts)?;
    let _lock = BootStateLock::acquire_exclusive(opts)?;
    ensure_no_pending_reboot_after_swap(opts)?;

    let info = backend.detect_root(opts)?.ok_or_else(|| {
        BootStateError::UnsupportedFs("cannot create Btrfs snapshot on non-Btrfs root".into())
    })?;
    let store = GenerationStore::new(opts.resolve_gen_root());
    let index = sync_store_init_and_layout(&store, &opts.target_root)?;
    let parent_id = index.active_good_id.clone();

    let id = next_unique_gen_id(&store, "gen-man")?;
    let snap_rel = backend.create_snapshot(opts, &id)?;
    let kver = detect_target_kernel(&opts.target_root, &opts.boot_root, None)?;

    store.create_generation(CreateGenerationParams {
        id: id.clone(),
        parent_id,
        layout_version: Some(index.layout_version),
        reason,
        max_boot_attempts: DEFAULT_MAX_BOOT_ATTEMPTS,
        root_snapshot: snap_rel,
        excluded_subvolumes: excluded_persistent_subvolumes(),
        artifacts: Vec::new(),
        active_kernel: None,
        package_set_sha256: None,
        blaze_packages: BTreeMap::new(),
        ai_transaction_id: None,
        notes: note.map(str::to_owned),
    })?;
    store.transition(&id, GenerationStatus::PendingTxn, note)?;
    pin_generation(&opts.pin_options(), &id, &kver, false)?;
    store.transition(&id, GenerationStatus::Trial, note)?;
    let manifest = store.transition(&id, GenerationStatus::Good, note)?;

    let adapter = opts.composite_adapter();
    let active_entry = resolve_active_bls_entry_id(&opts.target_root, &opts.boot_root, &kver);
    let mut st = adapter.load_state()?;
    st.blaze_active_gen = Some(id);
    st.blaze_active_entry = active_entry.clone();
    st.blaze_boot_mode = None;
    st.boot_tries = 0;
    st.boot_counter = 0;
    st.boot_success = 1;
    adapter.save_state(&st)?;
    if let Some(ref entry) = active_entry {
        adapter.set_saved_entry(entry)?;
    }

    let _ = sync_snapshot_bls_entries(
        &opts.target_root,
        &opts.boot_root,
        Some(&info.root_subvol),
        &store,
    );
    sync_limine_if_active_locked(opts, &adapter, Some(&store), Some(&info.root_subvol), &st)?;
    Ok(manifest)
}

fn gc_generations_and_snapshots_locked(
    opts: &BootStateOptions,
    backend: &dyn RootBackend,
    store: &GenerationStore,
    active_root_subvol: Option<&str>,
    policy: GcPolicy,
    dry_run: bool,
) -> Result<BootGcReport, BootStateError> {
    let mut snap_targets: Vec<(String, String)> = Vec::new();
    let index = store.load_index()?;
    let plan = store.gc_plan(policy)?;
    for item in &plan.delete {
        if let Ok(m) = store.load_manifest(&item.id) {
            snap_targets.push((item.id.clone(), m.root_snapshot));
        }
    }

    let rep = gc_prune(&opts.pin_options(), policy, dry_run)?;
    if !dry_run {
        for (id, snap_rel) in snap_targets {
            if rep.deleted_generations.contains(&id) {
                let _ = backend.delete_snapshot(opts, &snap_rel, active_root_subvol);
            }
        }
        let _ = sync_snapshot_bls_entries(
            &opts.target_root,
            &opts.boot_root,
            active_root_subvol.or_else(|| (index.layout_version >= 1).then_some("root")),
            store,
        );
        let adapter = opts.composite_adapter();
        let state = adapter.load_state().unwrap_or_default();
        if state.post_rollback_guard_gen.is_none() {
            if let Ok(Some(info)) = backend.detect_root(opts) {
                let _ = backend.cleanup_leftovers(opts, &info, store);
            }
        }
        let _ = sync_limine_if_active_locked(opts, &adapter, Some(store), active_root_subvol, &state);
    }
    Ok(rep)
}

/// Runs unified GC across `/boot/blaze-generations/`, `GenerationStore`, `.blaze-snapshots`,
/// BLS snapshot entries, and approved leftover `_old_` subvolumes.
pub fn gc_all(
    opts: &BootStateOptions,
    backend: &dyn RootBackend,
    policy: GcPolicy,
    dry_run: bool,
) -> Result<BootGcReport, BootStateError> {
    if !dry_run {
        ensure_mutate_allowed(opts)?;
    }
    let _lock = BootStateLock::acquire_exclusive(opts)?;
    if !dry_run {
        ensure_no_pending_reboot_after_swap(opts)?;
    }
    let store = GenerationStore::new(opts.resolve_gen_root());
    let btrfs_info = backend.detect_root(opts)?;
    gc_generations_and_snapshots_locked(
        opts,
        backend,
        &store,
        btrfs_info.as_ref().map(|i| i.root_subvol.as_str()),
        policy,
        dry_run,
    )
}

/// Regenerates `<boot_root>/loader/entries/<machine-id>-0-blaze-snap-<id>.conf` entries.
pub fn sync_boot_entries(
    opts: &BootStateOptions,
    backend: &dyn RootBackend,
) -> Result<(), BootStateError> {
    ensure_mutate_allowed(opts)?;
    let _lock = BootStateLock::acquire_exclusive(opts)?;
    let store = GenerationStore::new(opts.resolve_gen_root());
    if !store.root().join("registry.json").is_file() {
        return Ok(());
    }
    let btrfs_info = backend.detect_root(opts)?;
    sync_snapshot_bls_entries(
        &opts.target_root,
        &opts.boot_root,
        btrfs_info.as_ref().map(|i| i.root_subvol.as_str()),
        &store,
    )
}

fn atomic_write_text(path: &Path, body: &str) -> Result<(), BootStateError> {
    let parent = path.parent().ok_or_else(|| {
        BootStateError::Validation(format!("path has no parent directory: {}", path.display()))
    })?;
    fs::create_dir_all(parent)?;
    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(body.as_bytes())?;
    fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o644))?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| BootStateError::Io(e.error))?;
    if let Ok(d) = File::open(parent) {
        let _ = d.sync_all();
    }
    Ok(())
}

/// Synchronizes the GRUB bootloader adapter: neutralizes `08_fallback_counting`, refreshes
/// snapshot BLS entries, aligns `blaze_active_entry`/`saved_entry`, and runs hash-gated atomic
/// `grub2-mkconfig` + `grub2-script-check` when `/etc/grub.d` inputs change.
pub fn sync_grub_config(
    opts: &BootStateOptions,
    backend: &dyn RootBackend,
    force_mkconfig: bool,
    skip_mkconfig: bool,
) -> Result<GrubSyncReport, BootStateError> {
    ensure_mutate_allowed(opts)?;
    let _lock = BootStateLock::acquire_exclusive(opts)?;

    let fallback_counting_neutralized = neutralize_ostree_fallback_counting(&opts.target_root)?;
    let adapter = opts.composite_adapter();
    let store = GenerationStore::new(opts.resolve_gen_root());
    let btrfs_info = backend.detect_root(opts)?;
    let mut snapshot_entries_synced = false;

    if store.root().join("registry.json").is_file() {
        sync_snapshot_bls_entries(
            &opts.target_root,
            &opts.boot_root,
            btrfs_info.as_ref().map(|i| i.root_subvol.as_str()),
            &store,
        )?;
        snapshot_entries_synced = true;

        let index = store.load_index()?;
        let active_gen = index
            .generations
            .iter()
            .find(|g| g.status == GenerationStatus::Trial)
            .map(|g| g.id.clone())
            .or(index.active_good_id.clone());

        if let Some(ref aid) = active_gen {
            if let Ok(m) = store.load_manifest(aid) {
                let mut st = adapter.load_state()?;
                let mut changed = false;

                if let Some(entry_id) = m
                    .active_kernel
                    .as_deref()
                    .and_then(|kv| resolve_active_bls_entry_id(&opts.target_root, &opts.boot_root, kv))
                {
                    if st.blaze_active_entry.as_deref() != Some(entry_id.as_str()) {
                        st.blaze_active_entry = Some(entry_id.clone());
                        changed = true;
                    }
                    if adapter.read_saved_entry()?.as_deref() != Some(entry_id.as_str()) {
                        adapter.set_saved_entry(&entry_id)?;
                    }
                }
                if m.status == GenerationStatus::Trial || st.blaze_txn == BootTxnFlag::Pending {
                    if let Some(ref fid) = st.blaze_fallback_gen {
                        let fb_entry = snapshot_bls_entry_id(&opts.target_root, fid);
                        if st.blaze_fallback_entry.as_deref() != Some(fb_entry.as_str()) {
                            st.blaze_fallback_entry = Some(fb_entry);
                            changed = true;
                        }
                        if let Ok(fm) = store.load_manifest(fid) {
                            if fm.active_kernel.is_some()
                                && st.blaze_fallback_kernel != fm.active_kernel
                            {
                                st.blaze_fallback_kernel = fm.active_kernel;
                                changed = true;
                            }
                        }
                    }
                }
                if changed {
                    adapter.save_state(&st)?;
                }
            }
        }
    }

    let cur_hash = compute_grub_scripts_sha256(&opts.target_root)?;
    let state_dir = opts.resolve_blaze_state_dir();
    let hash_path = state_dir.join(GRUB_SCRIPTS_HASH_FILE);
    let prev_hash = fs::read_to_string(&hash_path)
        .ok()
        .map(|s| s.trim().to_owned());

    let in_live_iso = is_live_system_root(&opts.target_root)
        && (Path::new("/run/initramfs/live").exists()
            || Path::new("/dev/mapper/live-base").exists());
    let grub_cfg_exists = opts.boot_root.join("grub2/grub.cfg").is_file();
    let need_mkconfig = !skip_mkconfig
        && !in_live_iso
        && (force_mkconfig || !grub_cfg_exists || prev_hash.as_deref() != Some(cur_hash.as_str()));

    let mkconfig_regenerated = if need_mkconfig {
        let ran = run_atomic_grub_mkconfig(&opts.target_root, &opts.boot_root)?;
        if ran {
            atomic_write_text(&hash_path, &format!("{cur_hash}\n"))?;
        }
        ran
    } else {
        if !skip_mkconfig
            && !in_live_iso
            && grub_cfg_exists
            && prev_hash.as_deref() != Some(cur_hash.as_str())
        {
            let _ = atomic_write_text(&hash_path, &format!("{cur_hash}\n"));
        }
        false
    };

    let support =
        inspect_grub_support(&opts.target_root, &opts.boot_root, opts.grubenv_path.as_deref())?;

    Ok(GrubSyncReport {
        support,
        fallback_counting_neutralized,
        snapshot_entries_synced,
        mkconfig_regenerated,
        grub_scripts_sha256: cur_hash,
    })
}

/// Synchronizes content-addressed ESP kernel slots and writes deterministic `limine.conf`
/// entries aligned with the current `BootAdapterState` (including `PENDING_TXN`, `TRIAL(N)`
/// final-attempt fallback pre-arming, and T9 `BERE` escalation).
pub fn sync_limine_config(
    opts: &BootStateOptions,
    backend: &dyn RootBackend,
) -> Result<LimineSyncReport, BootStateError> {
    ensure_mutate_allowed(opts)?;
    let _lock = BootStateLock::acquire_exclusive(opts)?;

    let adapter = opts.composite_adapter();
    let state = adapter.load_state()?;
    let store = GenerationStore::new(opts.resolve_gen_root());
    let btrfs_info = backend.detect_root(opts)?;
    let esp_root = opts.resolve_esp_root();
    let store_opt = store.root().join("registry.json").is_file().then_some(&store);

    sync_limine_esp_and_config(
        &opts.target_root,
        &opts.boot_root,
        &esp_root,
        store_opt,
        btrfs_info.as_ref().map(|i| i.root_subvol.as_str()),
        &state,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    struct TestBtrfsBackend {
        root_subvol: String,
    }

    impl RootBackend for TestBtrfsBackend {
        fn detect_root(
            &self,
            _opts: &BootStateOptions,
        ) -> Result<Option<BtrfsRootInfo>, BootStateError> {
            Ok(Some(BtrfsRootInfo {
                device: "/dev/test-btrfs".into(),
                root_subvol: self.root_subvol.clone(),
            }))
        }

        fn check_preflight(
            &self,
            _opts: &BootStateOptions,
            _strict: bool,
        ) -> Result<(), BootStateError> {
            Ok(())
        }

        fn migrate_v2_if_needed(
            &self,
            _opts: &BootStateOptions,
            _strict: bool,
        ) -> Result<bool, BootStateError> {
            Ok(false)
        }

        fn create_snapshot(
            &self,
            _opts: &BootStateOptions,
            short_name: &str,
        ) -> Result<String, BootStateError> {
            Ok(format!(".blaze-snapshots/{short_name}"))
        }

        fn delete_snapshot(
            &self,
            _opts: &BootStateOptions,
            _snap_ref: &str,
            _active_subvol: Option<&str>,
        ) -> Result<bool, BootStateError> {
            Ok(true)
        }

        fn swap_root(
            &self,
            _info: &BtrfsRootInfo,
            _snap_ref: &str,
            target_gen_id: &str,
            mode: SwapMode,
        ) -> Result<LeftoverSubvolEntry, BootStateError> {
            Ok(LeftoverSubvolEntry {
                subvol_name: "root_old_test".into(),
                target_gen_id: target_gen_id.to_owned(),
                mode,
                created_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
            })
        }

        fn cleanup_leftovers(
            &self,
            _opts: &BootStateOptions,
            _info: &BtrfsRootInfo,
            _store: &GenerationStore,
        ) -> Result<Vec<String>, BootStateError> {
            Ok(Vec::new())
        }
    }

    fn setup_fixture(tmp: &TempDir) -> (BootStateOptions, GenerationStore) {
        let target = tmp.path().join("target");
        let boot = target.join("boot");
        fs::create_dir_all(boot.join("grub2")).unwrap();
        fs::create_dir_all(boot.join("loader/entries")).unwrap();
        fs::create_dir_all(target.join("var/lib/blaze")).unwrap();
        let opts = BootStateOptions {
            target_root: target.clone(),
            boot_root: boot.clone(),
            esp_root: Some(boot.join("efi")),
            gen_root: Some(target.join("var/lib/blaze/generations")),
            blaze_state_dir: Some(target.join("var/lib/blaze")),
            dracut_state_dir: target.join("var/lib/blaze/dracut-state"),
            grubenv_path: Some(boot.join("grub2/grubenv")),
            btrfs_device: Some("/dev/test-btrfs".into()),
            bootloader_override: Some(BootloaderKind::FileOnly),
        };
        let store = GenerationStore::new(opts.resolve_gen_root());
        store.init(2).unwrap();
        store
            .create_generation(CreateGenerationParams {
                id: "gen-good".into(),
                parent_id: None,
                layout_version: Some(2),
                reason: GenerationReason::Manual,
                max_boot_attempts: 2,
                root_snapshot: ".blaze-snapshots/gen-good".into(),
                excluded_subvolumes: Vec::new(),
                artifacts: Vec::new(),
                active_kernel: None,
                package_set_sha256: None,
                blaze_packages: BTreeMap::new(),
                ai_transaction_id: None,
                notes: None,
            })
            .unwrap();
        store
            .transition("gen-good", GenerationStatus::PendingTxn, None)
            .unwrap();
        store
            .transition("gen-good", GenerationStatus::Trial, None)
            .unwrap();
        store
            .transition("gen-good", GenerationStatus::Good, None)
            .unwrap();
        (opts, store)
    }

    #[test]
    fn trial_exhausted_live_swap_recommends_reboot_and_blocks_followup_mutations() {
        let tmp = TempDir::new().unwrap();
        let (opts, store) = setup_fixture(&tmp);
        store
            .create_generation(CreateGenerationParams {
                id: "gen-trial".into(),
                parent_id: Some("gen-good".into()),
                layout_version: Some(2),
                reason: GenerationReason::DnfOfflineUpgrade,
                max_boot_attempts: 1,
                root_snapshot: ".blaze-snapshots/gen-trial".into(),
                excluded_subvolumes: Vec::new(),
                artifacts: Vec::new(),
                active_kernel: None,
                package_set_sha256: None,
                blaze_packages: BTreeMap::new(),
                ai_transaction_id: None,
                notes: None,
            })
            .unwrap();
        store
            .transition("gen-trial", GenerationStatus::PendingTxn, None)
            .unwrap();
        store
            .transition("gen-trial", GenerationStatus::Trial, None)
            .unwrap();
        // Match boot -8 recording the single allowed attempt before boot -7 reconciles.
        store.record_boot_attempt("gen-trial").unwrap();

        let adapter = opts.composite_adapter();
        adapter
            .save_state(&BootAdapterState {
                schema_version: 1,
                blaze_txn: BootTxnFlag::Done,
                boot_tries: 0,
                blaze_active_gen: Some("gen-trial".into()),
                blaze_active_entry: None,
                blaze_fallback_gen: Some("gen-good".into()),
                blaze_fallback_entry: None,
                blaze_fallback_kernel: Some("7.3.10-test".into()),
                blaze_boot_mode: None,
                boot_counter: 1,
                boot_success: 0,
                bere_escalation: false,
                post_rollback_guard_gen: None,
                updated_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
            })
            .unwrap();

        let backend = TestBtrfsBackend {
            root_subvol: "root".into(),
        };
        let rep = reconcile_boot(
            &opts,
            &backend,
            &ReconcileParams {
                consume_try: true,
                perform_root_swap: true,
                force_fail_reason: None,
                once_per_boot: true,
                explicit_rollback_requested: false,
            },
        )
        .unwrap();

        assert_eq!(rep.outcome, ReconcileOutcome::RolledBackTrialExhausted);
        assert!(!rep.booted_from_snapshot);
        assert_eq!(rep.leftover_subvolume.as_deref(), Some("root_old_test"));
        assert!(rep.reboot_recommended);
        assert!(pending_reboot_marker_path(&opts).is_file());

        // Follow-up mutations on the old mounted root inode must all fail closed
        // specifically with the pending-reboot-after-swap validation error.
        for (label, msg) in [
            (
                "txn_begin",
                txn_begin(&opts, &backend, &TxnBeginParams::default())
                    .unwrap_err()
                    .to_string(),
            ),
            (
                "txn_commit",
                txn_commit(&opts, &backend, &TxnCommitParams::default())
                    .unwrap_err()
                    .to_string(),
            ),
            (
                "create_manual_generation",
                create_manual_generation(&opts, &backend, GenerationReason::Manual, None)
                    .unwrap_err()
                    .to_string(),
            ),
            (
                "mark_good",
                mark_good(&opts, &backend, None, false, false)
                    .unwrap_err()
                    .to_string(),
            ),
            (
                "bless_boot",
                bless_boot(&opts, &backend, &BlessBootParams::default())
                    .unwrap_err()
                    .to_string(),
            ),
            (
                "gc_all",
                gc_all(&opts, &backend, GcPolicy::default(), false)
                    .unwrap_err()
                    .to_string(),
            ),
            (
                "manual_rollback",
                manual_rollback(&opts, &backend, "gen-good", SwapMode::Restore, "retry")
                    .unwrap_err()
                    .to_string(),
            ),
        ] {
            assert!(
                msg.contains("root subvolume was swapped on this boot"),
                "{label} returned wrong error: {msg}"
            );
        }
    }

    #[test]
    fn txn_abort_restore_root_and_manual_rollback_write_swap_marker() {
        let tmp = TempDir::new().unwrap();
        let (opts, store) = setup_fixture(&tmp);
        store
            .create_generation(CreateGenerationParams {
                id: "gen-abort".into(),
                parent_id: Some("gen-good".into()),
                layout_version: Some(2),
                reason: GenerationReason::DnfOfflineUpgrade,
                max_boot_attempts: 1,
                root_snapshot: ".blaze-snapshots/gen-abort".into(),
                excluded_subvolumes: Vec::new(),
                artifacts: Vec::new(),
                active_kernel: None,
                package_set_sha256: None,
                blaze_packages: BTreeMap::new(),
                ai_transaction_id: None,
                notes: None,
            })
            .unwrap();
        store
            .transition("gen-abort", GenerationStatus::PendingTxn, None)
            .unwrap();
        let backend = TestBtrfsBackend {
            root_subvol: "root".into(),
        };
        txn_abort(&opts, &backend, Some("gen-abort"), true, "dnf failed").unwrap();
        assert!(pending_reboot_marker_path(&opts).is_file());

        // Clear marker (simulating reboot) and verify manual_rollback sets it again.
        fs::remove_file(pending_reboot_marker_path(&opts)).unwrap();
        manual_rollback(&opts, &backend, "gen-good", SwapMode::Restore, "manual").unwrap();
        assert!(pending_reboot_marker_path(&opts).is_file());
    }

    #[test]
    fn power_cut_live_swap_recommends_reboot_and_no_swap_skips_marker() {
        let tmp = TempDir::new().unwrap();
        let (opts, store) = setup_fixture(&tmp);
        store
            .create_generation(CreateGenerationParams {
                id: "gen-cut".into(),
                parent_id: Some("gen-good".into()),
                layout_version: Some(2),
                reason: GenerationReason::DnfOfflineUpgrade,
                max_boot_attempts: 1,
                root_snapshot: ".blaze-snapshots/gen-cut".into(),
                excluded_subvolumes: Vec::new(),
                artifacts: Vec::new(),
                active_kernel: None,
                package_set_sha256: None,
                blaze_packages: BTreeMap::new(),
                ai_transaction_id: None,
                notes: None,
            })
            .unwrap();
        store
            .transition("gen-cut", GenerationStatus::PendingTxn, None)
            .unwrap();

        let adapter = opts.composite_adapter();
        adapter
            .save_state(&BootAdapterState {
                schema_version: 1,
                blaze_txn: BootTxnFlag::Pending,
                boot_tries: 0,
                blaze_active_gen: Some("gen-cut".into()),
                blaze_active_entry: None,
                blaze_fallback_gen: Some("gen-good".into()),
                blaze_fallback_entry: None,
                blaze_fallback_kernel: Some("7.3.10-test".into()),
                blaze_boot_mode: None,
                boot_counter: 0,
                boot_success: 0,
                bere_escalation: false,
                post_rollback_guard_gen: None,
                updated_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
            })
            .unwrap();

        let backend = TestBtrfsBackend {
            root_subvol: "root".into(),
        };

        // Without root swap: must NOT recommend reboot or write swap marker.
        let dry = reconcile_boot(
            &opts,
            &backend,
            &ReconcileParams {
                consume_try: true,
                perform_root_swap: false,
                force_fail_reason: None,
                once_per_boot: false,
                explicit_rollback_requested: false,
            },
        )
        .unwrap();
        assert_eq!(dry.outcome, ReconcileOutcome::RolledBackPowerCut);
        assert!(!dry.reboot_recommended);
        assert!(!pending_reboot_marker_path(&opts).exists());

        // Reset gen-cut to pending_txn and execute with real root swap.
        let tmp2 = TempDir::new().unwrap();
        let (opts2, store2) = setup_fixture(&tmp2);
        store2
            .create_generation(CreateGenerationParams {
                id: "gen-cut2".into(),
                parent_id: Some("gen-good".into()),
                layout_version: Some(2),
                reason: GenerationReason::DnfOfflineUpgrade,
                max_boot_attempts: 1,
                root_snapshot: ".blaze-snapshots/gen-cut2".into(),
                excluded_subvolumes: Vec::new(),
                artifacts: Vec::new(),
                active_kernel: None,
                package_set_sha256: None,
                blaze_packages: BTreeMap::new(),
                ai_transaction_id: None,
                notes: None,
            })
            .unwrap();
        store2
            .transition("gen-cut2", GenerationStatus::PendingTxn, None)
            .unwrap();
        opts2
            .composite_adapter()
            .save_state(&BootAdapterState {
                schema_version: 1,
                blaze_txn: BootTxnFlag::Pending,
                boot_tries: 0,
                blaze_active_gen: Some("gen-cut2".into()),
                blaze_active_entry: None,
                blaze_fallback_gen: Some("gen-good".into()),
                blaze_fallback_entry: None,
                blaze_fallback_kernel: Some("7.3.10-test".into()),
                blaze_boot_mode: None,
                boot_counter: 0,
                boot_success: 0,
                bere_escalation: false,
                post_rollback_guard_gen: None,
                updated_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
            })
            .unwrap();
        let rep = reconcile_boot(
            &opts2,
            &backend,
            &ReconcileParams {
                consume_try: true,
                perform_root_swap: true,
                force_fail_reason: None,
                once_per_boot: false,
                explicit_rollback_requested: false,
            },
        )
        .unwrap();
        assert_eq!(rep.outcome, ReconcileOutcome::RolledBackPowerCut);
        assert!(!rep.booted_from_snapshot);
        assert!(rep.reboot_recommended);
        assert!(pending_reboot_marker_path(&opts2).is_file());
    }
}
