//! Degraded early-userspace Limine (v12.x) bootloader adapter, content-addressed FAT32 ESP
//! kernel slot management, and deterministic `limine.conf` synchronization.
//!
//! Per `docs/reliability/07-acik-kararlar.md` (Decision 3) and `03-acilis-durum-makinesi.md`
//! (Section 4), Limine v12.x has no pre-boot persistent counter (`save_env` / UAPI boot counting)
//! and supports only FAT12/16/32 and ISO9660 filesystems:
//! - Kernels/initramfs images live on the FAT32 ESP (`esp_root`) in deduplicated slots.
//! - Mid-update power cuts (`blaze_txn == pending`), early-userspace/System Health failures
//!   during `TRIAL(N)` (pre-arming `default_entry:` to the fallback snapshot once `boot_tries`
//!   reaches `0` on the final attempt), and T9 `BERE` escalation recover automatically.
//! - Early kernel panics prior to initramfs cannot auto-decrement a counter and require manual
//!   selection of a previous `GOOD` snapshot or BERE from the Limine menu (`timeout: 5`).

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use blaze_generations::manifest::{GenerationStatus, Manifest};
use blaze_generations::registry::GenerationStore;
use blaze_kernel_pin::archive::{archive_root, sha256_file, ArtifactsRecord};
use blaze_kernel_pin::bls::find_bls_template;
use blaze_kernel_pin::budget::statvfs_bavail_bytes;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::adapter::{detect_boot_fstype, sha256_bytes, BootAdapterState, BootTxnFlag, GrubenvAdapter};
use crate::btrfs_ops::short_snapshot_name;
use crate::error::BootStateError;
use crate::machine::detect_target_kernel;

/// Minimum free ESP headroom (`32 MiB`) preserved when adding optional 3rd+ distinct `GOOD` kernel slots.
pub const MIN_ESP_SECONDARY_RESERVE_BYTES: u64 = 32 * 1024 * 1024;
const DEFAULT_LIMINE_TIMEOUT_SECS: u64 = 5;

/// Honest English disclosure regarding Limine's degraded early-kernel-panic limitation.
pub const LIMINE_DEGRADED_NOTICE_EN: &str =
    "Limine v12.x operates in degraded early-userspace rollback mode: update power-cuts and early-userspace/System Health failures roll back automatically, whereas early kernel panics before initramfs require manual Limine menu selection.";

/// Honest Turkish disclosure regarding Limine's degraded early-kernel-panic limitation.
pub const LIMINE_DEGRADED_NOTICE_TR: &str =
    "Limine v12.x kısıtlı erken-kullanıcı-alanı kurtarma modunda çalışır: güncelleme elektrik kesintileri ve erken sistem sağlığı hataları otomatik geri alınır; initramfs öncesi erken çekirdek paniklerinde Limine menüsünden manuel önceki nesil seçimi gerekir.";

/// Host EFI System Partition and Limine bootloader diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LimineSupportInfo {
    pub esp_root: PathBuf,
    pub esp_fstype: String,
    pub esp_vfat_supported: bool,
    pub limine_efi_present: bool,
    pub limine_bios_present: bool,
    pub limine_conf_present: bool,
    pub esp_free_bytes: Option<u64>,
    pub default_entry: Option<usize>,
    pub degraded_mode: bool,
    pub degraded_early_panic_warning: String,
    pub warnings: Vec<String>,
}

/// Content-addressed kernel/initramfs slot stored on the FAT32 EFI System Partition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LimineKernelSlot {
    pub slot_id: String,
    pub kernel_version: String,
    pub vmlinuz_sha256: String,
    pub initramfs_sha256: String,
    pub kernel_boot_path: String,
    pub module_boot_path: String,
}

/// Output summary returned by `blaze-bootctl limine-sync` and internal lifecycle syncs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LimineSyncReport {
    pub support: LimineSupportInfo,
    pub default_entry: usize,
    pub default_reason: String,
    pub active_slot: Option<String>,
    pub synced_slots: Vec<String>,
    pub pruned_slots: Vec<String>,
    pub snapshot_entries_count: usize,
    pub bere_entry_index: usize,
    pub config_paths_written: Vec<PathBuf>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SlotMetadata {
    schema_version: u32,
    kernel_version: String,
    vmlinuz_sha256: String,
    initramfs_sha256: String,
    vmlinuz_size: u64,
    initramfs_size: u64,
}

#[derive(Debug, Clone)]
struct KernelSource {
    kernel_version: String,
    vmlinuz_path: PathBuf,
    initramfs_path: PathBuf,
    vmlinuz_sha256: String,
    initramfs_sha256: String,
    slot_id: String,
}

#[derive(Debug, Clone)]
struct LimineMenuEntry {
    title: String,
    protocol: &'static str,
    kernel_path: Option<String>,
    module_path: Option<String>,
    efi_path: Option<String>,
    cmdline: Option<String>,
}

fn set_permissions_vfat_safe(path: &Path, mode: u32) -> Result<(), BootStateError> {
    match fs::set_permissions(path, fs::Permissions::from_mode(mode)) {
        Ok(()) => Ok(()),
        Err(err)
            if err.kind() == ErrorKind::PermissionDenied
                || err.raw_os_error() == Some(libc::EPERM)
                || err.raw_os_error() == Some(libc::ENOTSUP) =>
        {
            Ok(())
        }
        Err(err) => Err(BootStateError::Io(err)),
    }
}

fn sync_dir_best_effort(dir: &Path) {
    if let Ok(d) = File::open(dir) {
        let _ = d.sync_all();
    }
}

fn atomic_write_bytes_esp(path: &Path, data: &[u8]) -> Result<(), BootStateError> {
    let parent = path.parent().ok_or_else(|| {
        BootStateError::Validation(format!("ESP path has no parent directory: {}", path.display()))
    })?;
    fs::create_dir_all(parent)?;
    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(data)?;
    set_permissions_vfat_safe(tmp.path(), 0o644)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| BootStateError::Io(e.error))?;
    sync_dir_best_effort(parent);
    Ok(())
}

fn atomic_copy_file_esp(src: &Path, dst: &Path) -> Result<u64, BootStateError> {
    let parent = dst.parent().ok_or_else(|| {
        BootStateError::Validation(format!("ESP path has no parent directory: {}", dst.display()))
    })?;
    fs::create_dir_all(parent)?;
    let mut reader = File::open(src)?;
    let mut tmp = NamedTempFile::new_in(parent)?;
    let copied = std::io::copy(&mut reader, &mut tmp)?;
    set_permissions_vfat_safe(tmp.path(), 0o644)?;
    tmp.as_file().sync_all()?;
    tmp.persist(dst).map_err(|e| BootStateError::Io(e.error))?;
    sync_dir_best_effort(parent);
    Ok(copied)
}

fn sanitize_slot_kver(kver: &str) -> Result<String, BootStateError> {
    let sanitized: String = kver
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-') {
                c
            } else {
                '-'
            }
        })
        .collect();
    if sanitized.is_empty() || sanitized.starts_with('.') {
        return Err(BootStateError::Validation(format!(
            "invalid kernel version for Limine ESP slot: '{kver}'"
        )));
    }
    Ok(sanitized)
}

fn parse_default_entry_from_conf(path: &Path) -> Option<usize> {
    let raw = fs::read_to_string(path).ok()?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("default_entry:") {
            if let Ok(n) = rest.trim().parse::<usize>() {
                return Some(n);
            }
        }
    }
    None
}

/// Returns `(limine_efi_binary, fedora_shim_efi, fedora_grub_efi)` for a target architecture.
pub fn uefi_binary_names_for_arch(arch: &str) -> (&'static str, &'static str, &'static str) {
    match arch {
        "aarch64" | "arm64" => ("BOOTAA64.EFI", "shimaa64.efi", "grubaa64.efi"),
        _ => ("BOOTX64.EFI", "shimx64.efi", "grubx64.efi"),
    }
}

fn has_limine_efi_for_arch(esp_root: &Path, arch: &str) -> bool {
    let (primary_boot, _, _) = uefi_binary_names_for_arch(arch);
    esp_root.join("EFI/limine").join(primary_boot).is_file()
}

fn has_any_limine_efi(esp_root: &Path) -> bool {
    has_limine_efi_for_arch(esp_root, std::env::consts::ARCH)
        || esp_root.join("EFI/limine/BOOTX64.EFI").is_file()
        || esp_root.join("EFI/limine/BOOTAA64.EFI").is_file()
}

/// Resolves the Fedora GRUB2 chainload EFI binary matching `arch` only
/// (never falls back to an opposite-arch EFI executable that UEFI firmware cannot run).
fn resolve_fedora_grub_chainload_efi_for_arch(esp_root: &Path, arch: &str) -> Option<String> {
    let (_, primary_shim, primary_grub) = uefi_binary_names_for_arch(arch);
    for candidate in [primary_shim, primary_grub] {
        let rel = format!("EFI/fedora/{candidate}");
        if esp_root.join(&rel).is_file() {
            return Some(format!("boot():/{rel}"));
        }
    }
    None
}

fn resolve_fedora_grub_chainload_efi(esp_root: &Path) -> Option<String> {
    resolve_fedora_grub_chainload_efi_for_arch(esp_root, std::env::consts::ARCH)
}

/// Inspects ESP + Limine layout without mutating anything, returning a rich status report
/// always surfacing the honest early-kernel-panic limitation notice (`07-acik-kararlar.md`).
pub fn inspect_limine_support(
    _target_root: &Path,
    boot_root: &Path,
    esp_root: &Path,
) -> Result<LimineSupportInfo, BootStateError> {
    let esp_exists = esp_root.is_dir();
    let esp_fstype = if esp_exists {
        detect_boot_fstype(esp_root)
    } else {
        "missing".to_owned()
    };
    let is_fat = matches!(esp_fstype.as_str(), "vfat" | "fat" | "msdos");
    let esp_vfat_supported = esp_exists && is_fat;
    let limine_efi_present = has_any_limine_efi(esp_root);
    let limine_bios_present =
        boot_root.join("limine-bios.sys").is_file() || boot_root.join("limine/limine-bios.sys").is_file();
    let conf_path = esp_root.join("EFI/limine/limine.conf");
    let limine_conf_present = conf_path.is_file();
    let esp_free_bytes = if esp_exists {
        statvfs_bavail_bytes(esp_root).ok()
    } else {
        None
    };
    let default_entry = if limine_conf_present {
        parse_default_entry_from_conf(&conf_path)
    } else {
        None
    };

    let mut warnings = Vec::new();
    warnings.push(LIMINE_DEGRADED_NOTICE_EN.to_owned());
    if !esp_exists {
        warnings.push(format!(
            "EFI System Partition directory {} does not exist",
            esp_root.display()
        ));
    } else if !is_fat {
        warnings.push(format!(
            "ESP {} filesystem is '{}' (Limine EFI binaries require FAT12/16/32 'vfat' on real firmware)",
            esp_root.display(),
            esp_fstype
        ));
    }

    Ok(LimineSupportInfo {
        esp_root: esp_root.to_path_buf(),
        esp_fstype,
        esp_vfat_supported,
        limine_efi_present,
        limine_bios_present,
        limine_conf_present,
        esp_free_bytes,
        default_entry,
        degraded_mode: true,
        degraded_early_panic_warning: LIMINE_DEGRADED_NOTICE_EN.to_owned(),
        warnings,
    })
}

/// Computes the 1-based Limine `default_entry:` index and human-readable selection reason
/// from the canonical `BootAdapterState`.
pub fn compute_limine_default_entry(
    state: &BootAdapterState,
    fallback_entry_idx: Option<usize>,
    bere_entry_idx: usize,
) -> (usize, &'static str) {
    if state.bere_escalation || (state.post_rollback_guard_gen.is_some() && state.boot_counter >= 3) {
        return (bere_entry_idx, "bere_escalation");
    }
    if state.blaze_txn == BootTxnFlag::Pending {
        return (
            fallback_entry_idx.unwrap_or(bere_entry_idx),
            "pending_txn_fallback",
        );
    }
    if state.blaze_txn == BootTxnFlag::Done && state.boot_success == 0 && state.boot_tries == 0 {
        return (
            fallback_entry_idx.unwrap_or(bere_entry_idx),
            "trial_final_attempt_fallback",
        );
    }
    (1, "active")
}

fn resolve_kernel_source_for_gen(
    boot_root: &Path,
    gen_id: Option<&str>,
    kver: &str,
) -> Result<KernelSource, BootStateError> {
    let safe_kver = sanitize_slot_kver(kver)?;

    if let Some(gid) = gen_id {
        let gen_dir = archive_root(boot_root).join(gid);
        let rec_path = gen_dir.join("artifacts.json");
        if rec_path.is_file() {
            if let Ok(raw) = fs::read(&rec_path) {
                if let Ok(rec) = serde_json::from_slice::<ArtifactsRecord>(&raw) {
                    let vml = gen_dir.join(&rec.vmlinuz.filename);
                    let initrd = gen_dir.join(&rec.initramfs.filename);
                    if vml.is_file()
                        && initrd.is_file()
                        && fs::metadata(&vml).is_ok_and(|m| m.len() == rec.vmlinuz.size)
                        && fs::metadata(&initrd).is_ok_and(|m| m.len() == rec.initramfs.size)
                        && rec.kernel_version == kver
                    {
                        let pair_digest = sha256_bytes(
                            format!("{}:{}", rec.vmlinuz.sha256, rec.initramfs.sha256).as_bytes(),
                        )?;
                        return Ok(KernelSource {
                            kernel_version: kver.to_owned(),
                            vmlinuz_path: vml,
                            initramfs_path: initrd,
                            vmlinuz_sha256: rec.vmlinuz.sha256,
                            initramfs_sha256: rec.initramfs.sha256,
                            slot_id: format!("{safe_kver}-{}", &pair_digest[..8]),
                        });
                    }
                }
            }
        }
    }

    let vml = boot_root.join(format!("vmlinuz-{kver}"));
    let initrd = boot_root.join(format!("initramfs-{kver}.img"));
    if !vml.is_file() || !initrd.is_file() {
        return Err(BootStateError::Validation(format!(
            "missing kernel/initramfs for '{kver}' under {}",
            boot_root.display()
        )));
    }
    let vml_sha = sha256_file(&vml)?;
    let init_sha = sha256_file(&initrd)?;
    let pair_digest = sha256_bytes(format!("{vml_sha}:{init_sha}").as_bytes())?;
    Ok(KernelSource {
        kernel_version: kver.to_owned(),
        vmlinuz_path: vml,
        initramfs_path: initrd,
        vmlinuz_sha256: vml_sha,
        initramfs_sha256: init_sha,
        slot_id: format!("{safe_kver}-{}", &pair_digest[..8]),
    })
}

fn slot_matches_disk(slot_dir: &Path, src: &KernelSource, vml_len: u64, init_len: u64) -> bool {
    let meta_path = slot_dir.join(".slot-meta.json");
    let Ok(raw) = fs::read(&meta_path) else {
        return false;
    };
    let Ok(meta) = serde_json::from_slice::<SlotMetadata>(&raw) else {
        return false;
    };
    if meta.schema_version != 1
        || meta.kernel_version != src.kernel_version
        || meta.vmlinuz_sha256 != src.vmlinuz_sha256
        || meta.initramfs_sha256 != src.initramfs_sha256
        || meta.vmlinuz_size != vml_len
        || meta.initramfs_size != init_len
    {
        return false;
    }
    let dst_vml = slot_dir.join("vmlinuz");
    let dst_init = slot_dir.join("initramfs.img");
    fs::metadata(&dst_vml).is_ok_and(|m| m.len() == vml_len)
        && fs::metadata(&dst_init).is_ok_and(|m| m.len() == init_len)
}

fn ensure_slot_on_esp(
    esp_root: &Path,
    src: &KernelSource,
    required_for_boot: bool,
) -> Result<Option<LimineKernelSlot>, BootStateError> {
    let kernels_dir = esp_root.join("blazeos/kernels");
    fs::create_dir_all(&kernels_dir)?;
    let slot_dir = kernels_dir.join(&src.slot_id);

    let vml_len = fs::metadata(&src.vmlinuz_path)?.len();
    let init_len = fs::metadata(&src.initramfs_path)?.len();

    if !slot_matches_disk(&slot_dir, src, vml_len, init_len) {
        if let Ok(avail) = statvfs_bavail_bytes(esp_root) {
            let needed = vml_len.saturating_add(init_len);
            if required_for_boot {
                if avail < needed {
                    return Err(BootStateError::SpaceLow(format!(
                        "EFI System Partition {} lacks space for kernel slot '{}': need {} bytes, available {} bytes",
                        esp_root.display(),
                        src.slot_id,
                        needed,
                        avail
                    )));
                }
            } else if avail < needed.saturating_add(MIN_ESP_SECONDARY_RESERVE_BYTES) {
                return Ok(None);
            }
        }

        fs::create_dir_all(&slot_dir)?;
        atomic_copy_file_esp(&src.vmlinuz_path, &slot_dir.join("vmlinuz"))?;
        atomic_copy_file_esp(&src.initramfs_path, &slot_dir.join("initramfs.img"))?;

        let meta = SlotMetadata {
            schema_version: 1,
            kernel_version: src.kernel_version.clone(),
            vmlinuz_sha256: src.vmlinuz_sha256.clone(),
            initramfs_sha256: src.initramfs_sha256.clone(),
            vmlinuz_size: vml_len,
            initramfs_size: init_len,
        };
        let meta_bytes = serde_json::to_vec_pretty(&meta)
            .map_err(|e| BootStateError::Validation(format!("serialize slot meta: {e}")))?;
        let mut payload = meta_bytes;
        payload.push(b'\n');
        atomic_write_bytes_esp(&slot_dir.join(".slot-meta.json"), &payload)?;
    }

    Ok(Some(LimineKernelSlot {
        slot_id: src.slot_id.clone(),
        kernel_version: src.kernel_version.clone(),
        vmlinuz_sha256: src.vmlinuz_sha256.clone(),
        initramfs_sha256: src.initramfs_sha256.clone(),
        kernel_boot_path: format!("boot():/blazeos/kernels/{}/vmlinuz", src.slot_id),
        module_boot_path: format!("boot():/blazeos/kernels/{}/initramfs.img", src.slot_id),
    }))
}

fn parse_fstab_root(target_root: &Path) -> (Option<String>, Option<String>) {
    let Ok(raw) = fs::read_to_string(target_root.join("etc/fstab")) else {
        return (None, None);
    };
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = trimmed.split_whitespace().collect();
        if cols.len() >= 4 && cols[1] == "/" {
            let spec = Some(cols[0].to_owned());
            let subvol = cols[3]
                .split(',')
                .find_map(|opt| opt.strip_prefix("subvol="))
                .map(|s| s.trim_start_matches('/').to_owned())
                .filter(|s| !s.is_empty());
            return (spec, subvol);
        }
    }
    (None, None)
}

fn parse_default_grub_cmdline(target_root: &Path) -> Option<String> {
    let raw = fs::read_to_string(target_root.join("etc/default/grub")).ok()?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("GRUB_CMDLINE_LINUX=") {
            let unquoted = rest.trim().trim_matches('"').trim_matches('\'').trim();
            if !unquoted.is_empty() {
                return Some(unquoted.to_owned());
            }
        }
    }
    None
}

fn expand_kernelopts(boot_root: &Path, raw_opts: &str) -> String {
    if !raw_opts.contains("$kernelopts") {
        return raw_opts.to_owned();
    }
    let grubenv = GrubenvAdapter::new(boot_root.join("grub2/grubenv"));
    if let Ok(vars) = grubenv.read_vars() {
        if let Some(kopts) = vars.get("kernelopts") {
            return raw_opts.replace("$kernelopts", kopts.trim());
        }
    }
    raw_opts.replace("$kernelopts", "").trim().to_owned()
}

fn resolve_base_cmdline(
    target_root: &Path,
    boot_root: &Path,
    kver: &str,
    active_subvol: Option<&str>,
) -> String {
    if let Some(bls_path) = find_bls_template(boot_root, kver) {
        if let Ok(raw) = fs::read_to_string(bls_path) {
            for line in raw.lines() {
                let trimmed = line.trim();
                if let Some(rest) = trimmed.strip_prefix("options ") {
                    let expanded = expand_kernelopts(boot_root, rest.trim());
                    if !expanded.is_empty() {
                        return expanded;
                    }
                }
            }
        }
    }
    if let Ok(cmdline) = fs::read_to_string(target_root.join("etc/kernel/cmdline")) {
        let trimmed = cmdline.split_whitespace().collect::<Vec<_>>().join(" ");
        if !trimmed.is_empty() {
            return trimmed;
        }
    }
    let (fstab_spec, fstab_subvol) = parse_fstab_root(target_root);
    let mut tokens = Vec::new();
    let root_spec = fstab_spec.unwrap_or_else(|| "LABEL=BlazeOS".to_owned());
    tokens.push(format!("root={root_spec}"));
    if let Some(sub) = active_subvol.or(fstab_subvol.as_deref()) {
        let norm = sub.trim_start_matches('/');
        if !norm.is_empty() {
            tokens.push(format!("rootflags=subvol={norm}"));
        }
    }
    let extra = parse_default_grub_cmdline(target_root).unwrap_or_else(|| "ro quiet rhgb splash".into());
    tokens.extend(extra.split_whitespace().map(str::to_owned));
    tokens.join(" ")
}

fn normalize_base_root_subvol(cur_subvol: Option<&str>, target_root: &Path) -> Option<String> {
    let fstab_subvol = parse_fstab_root(target_root).1;
    let raw = cur_subvol
        .map(|s| s.trim_start_matches('/').to_owned())
        .or_else(|| fstab_subvol.clone())?;
    if raw.is_empty() {
        return None;
    }
    if raw.starts_with("root_old_") || raw.starts_with("root.before-rollback-") {
        return Some(fstab_subvol.unwrap_or_else(|| "root".to_owned()));
    }
    if raw.starts_with(".blaze-snapshots/") || raw.starts_with(".snapshots/") {
        return Some(fstab_subvol.unwrap_or_else(|| "root".to_owned()));
    }
    if raw.contains("/.blaze-snapshots/") || raw.contains("/.snapshots/") {
        let base = raw
            .split("/.blaze-snapshots/")
            .next()
            .and_then(|s| s.split("/.snapshots/").next())
            .unwrap_or("root")
            .trim_matches('/');
        return Some(if base.is_empty() {
            fstab_subvol.unwrap_or_else(|| "root".to_owned())
        } else {
            base.into()
        });
    }
    Some(raw)
}

fn rewrite_cmdline_active(base: &str, active_subvol: Option<&str>) -> String {
    let mut parts: Vec<String> = base
        .split_whitespace()
        .filter(|tok| {
            !tok.starts_with("blaze.snapshot_gen=")
                && !(active_subvol.is_some() && tok.starts_with("rootflags=subvol="))
        })
        .map(str::to_owned)
        .collect();
    if let Some(sub) = active_subvol {
        parts.push(format!("rootflags=subvol={sub}"));
    }
    parts.join(" ")
}

fn rewrite_cmdline_snapshot(base: &str, snap_subvol: &str, gen_id: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut saw_ro = false;
    for tok in base.split_whitespace() {
        if tok.starts_with("rootflags=subvol=") || tok.starts_with("blaze.snapshot_gen=") {
            continue;
        }
        if tok == "rw" || tok == "ro" {
            if !saw_ro {
                parts.push("ro".to_owned());
                saw_ro = true;
            }
            continue;
        }
        parts.push(tok.to_owned());
    }
    if !saw_ro {
        parts.push("ro".to_owned());
    }
    parts.push(format!("rootflags=subvol={snap_subvol}"));
    parts.push(format!("blaze.snapshot_gen={gen_id}"));
    for mask in [
        "systemd.mask=dnf5-offline-transaction.service",
        "systemd.mask=dnf-system-upgrade.service",
        "systemd.mask=packagekit-offline-update.service",
    ] {
        if !parts.iter().any(|p| p == mask) {
            parts.push(mask.to_owned());
        }
    }
    parts.join(" ")
}

fn rewrite_cmdline_recovery(base: &str, target_subvol: Option<&str>, extra_args: &[&str]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut saw_ro = false;
    for tok in base.split_whitespace() {
        if tok.starts_with("blaze.snapshot_gen=")
            || tok.starts_with("systemd.unit=")
            || tok.starts_with("systemd.mask=")
            || matches!(tok, "single" | "quiet" | "rhgb" | "splash")
            || (target_subvol.is_some() && tok.starts_with("rootflags=subvol="))
        {
            continue;
        }
        if tok == "rw" || tok == "ro" {
            if !saw_ro {
                parts.push("ro".to_owned());
                saw_ro = true;
            }
            continue;
        }
        parts.push(tok.to_owned());
    }
    if !saw_ro {
        parts.push("ro".to_owned());
    }
    if let Some(sub) = target_subvol {
        parts.push(format!("rootflags=subvol={sub}"));
    }
    for arg in extra_args {
        parts.push((*arg).to_owned());
    }
    parts.join(" ")
}

fn resolve_bere_vault_uuid(target_root: &Path, esp_root: &Path) -> Option<String> {
    let uuid_file = esp_root.join("bere/vault-uuid");
    if let Ok(raw) = fs::read_to_string(&uuid_file) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    if target_root != Path::new("/") {
        return None;
    }
    let dev_out = Command::new("/usr/bin/blkid")
        .args(["-L", "BLAZE_REC"])
        .output()
        .ok()?;
    if !dev_out.status.success() {
        return None;
    }
    let dev = String::from_utf8_lossy(&dev_out.stdout).trim().to_owned();
    if dev.is_empty() {
        return None;
    }
    let uuid_out = Command::new("/usr/bin/blkid")
        .args(["-s", "UUID", "-o", "value", &dev])
        .output()
        .ok()?;
    if !uuid_out.status.success() {
        return None;
    }
    let uuid = String::from_utf8_lossy(&uuid_out.stdout).trim().to_owned();
    (!uuid.is_empty()).then_some(uuid)
}

fn collect_ordered_good_snapshots(
    target_root: &Path,
    store: &GenerationStore,
    state: &BootAdapterState,
    active_gen_id: Option<&str>,
    booted_from_snapshot: bool,
) -> Result<Vec<Manifest>, BootStateError> {
    let index = store.load_index()?;
    let check_snap_dir = !booted_from_snapshot && target_root.join(".blaze-snapshots").is_dir();

    let mut manifests_by_id: HashMap<String, Manifest> = HashMap::new();
    for summary in &index.generations {
        if summary.status != GenerationStatus::Good || summary.layout_version != index.layout_version {
            continue;
        }
        let Ok(m) = store.load_manifest(&summary.id) else {
            continue;
        };
        let short = short_snapshot_name(&m.root_snapshot);
        if check_snap_dir && !target_root.join(".blaze-snapshots").join(short).is_dir() {
            continue;
        }
        manifests_by_id.insert(m.id.clone(), m);
    }

    let mut ordered = Vec::new();
    let mut seen = HashSet::new();

    if let Some(ref fb_id) = state.blaze_fallback_gen {
        if let Some(m) = manifests_by_id.get(fb_id) {
            seen.insert(m.id.clone());
            ordered.push(m.clone());
        }
    }

    for summary in index.generations.iter().rev() {
        if Some(summary.id.as_str()) == active_gen_id || seen.contains(&summary.id) {
            continue;
        }
        if let Some(m) = manifests_by_id.get(&summary.id) {
            seen.insert(m.id.clone());
            ordered.push(m.clone());
        }
    }

    if let Some(aid) = active_gen_id {
        if !seen.contains(aid) {
            if let Some(m) = manifests_by_id.get(aid) {
                ordered.push(m.clone());
            }
        }
    }

    Ok(ordered)
}

fn resolve_limine_timeout() -> u64 {
    std::env::var("BLAZE_LIMINE_TIMEOUT")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(|n| n.clamp(1, 60))
        .unwrap_or(DEFAULT_LIMINE_TIMEOUT_SECS)
}

fn render_limine_conf(
    entries: &[LimineMenuEntry],
    default_entry: usize,
    default_reason: &str,
    timeout: u64,
    active_gen_id: Option<&str>,
    state: &BootAdapterState,
) -> String {
    let mut out = String::new();
    out.push_str("# ==============================================================================\n");
    out.push_str("# Blaze SolarEvolution - Limine Bootloader Configuration (Stage 6 Degraded)\n");
    out.push_str(&format!(
        "# active_gen={} blaze_txn={} boot_tries={} default_reason={}\n",
        active_gen_id.unwrap_or("none"),
        state.blaze_txn.as_str(),
        state.boot_tries,
        default_reason
    ));
    out.push_str(&format!("# {LIMINE_DEGRADED_NOTICE_EN}\n"));
    out.push_str("# ==============================================================================\n");
    out.push_str(&format!("timeout: {timeout}\n"));
    out.push_str("graphics: yes\n");
    out.push_str("serial: yes\n");
    out.push_str("remember_last_entry: no\n");
    out.push_str(&format!("default_entry: {default_entry}\n\n"));
    out.push_str("interface_branding: Blaze SolarEvolution (Limine Bootloader - Degraded Rollback)\n");
    out.push_str("interface_branding_colour: 6\n\n");

    for entry in entries {
        out.push_str(&format!("/{}\n", entry.title));
        out.push_str(&format!("    protocol: {}\n", entry.protocol));
        if let Some(ref kp) = entry.kernel_path {
            out.push_str(&format!("    kernel_path: {kp}\n"));
        }
        if let Some(ref mp) = entry.module_path {
            out.push_str(&format!("    module_path: {mp}\n"));
        }
        if let Some(ref ep) = entry.efi_path {
            out.push_str(&format!("    path: {ep}\n"));
        }
        if let Some(ref cmd) = entry.cmdline {
            out.push_str(&format!("    cmdline: {cmd}\n"));
        }
        out.push('\n');
    }

    out
}

fn prune_unreferenced_esp_files(
    esp_root: &Path,
    desired_slots: &HashSet<String>,
) -> Vec<String> {
    // Remove legacy flat `<esp_root>/blazeos/{vmlinuz,initramfs.img,.active-meta.json}` mirrors
    // when content-addressed `<esp_root>/blazeos/kernels/<slot_id>/` manages active + fallback
    // entries so FAT32 ESP capacity is never wasted on duplicate uncompressed kernel copies.
    for flat in [
        "blazeos/vmlinuz",
        "blazeos/initramfs.img",
        "blazeos/.active-meta.json",
    ] {
        let p = esp_root.join(flat);
        if p.is_file() {
            let _ = fs::remove_file(p);
        }
    }

    let mut pruned_slots = Vec::new();
    let kernels_dir = esp_root.join("blazeos/kernels");
    if kernels_dir.is_dir() {
        if let Ok(rd) = fs::read_dir(&kernels_dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if !p.is_dir() {
                    continue;
                }
                let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                if !desired_slots.contains(&name) && fs::remove_dir_all(&p).is_ok() {
                    pruned_slots.push(name);
                }
            }
        }
    }
    pruned_slots.sort();
    pruned_slots
}

#[allow(clippy::too_many_arguments)]
fn append_recovery_and_chainload_entries(
    entries: &mut Vec<LimineMenuEntry>,
    target_root: &Path,
    esp_root: &Path,
    store: Option<&GenerationStore>,
    state: &BootAdapterState,
    active_slot: &LimineKernelSlot,
    primary_fallback_slot: Option<&LimineKernelSlot>,
    active_base_cmd: &str,
    base_subvol: Option<&str>,
    booted_from_snapshot: bool,
) -> usize {
    let bere_entry_index = entries.len() + 1;
    let vault_vml = esp_root.join("bere/vmlinuz-bere");
    let vault_init = esp_root.join("bere/initrd-bere.img");
    let vault_uuid = resolve_bere_vault_uuid(target_root, esp_root);

    let (bere_kern, bere_init, bere_gui_cmd, berp_tui_cmd) =
        if vault_vml.is_file() && vault_init.is_file() && vault_uuid.is_some() {
            let uuid = vault_uuid.unwrap_or_default();
            (
                "boot():/bere/vmlinuz-bere".to_owned(),
                "boot():/bere/initrd-bere.img".to_owned(),
                format!("root=live:UUID={uuid} rd.live.image ro quiet systemd.unit=blaze-recovery-gui.target systemd.mask=sddm.service systemd.mask=display-manager.service"),
                format!("root=live:UUID={uuid} rd.live.image ro quiet console=tty1 systemd.unit=blaze-recovery.target"),
            )
        } else {
            let (rec_slot, rec_subvol) = match snap_sources_subvol(
                target_root,
                store,
                state,
                base_subvol,
                booted_from_snapshot,
            ) {
                Some(snap_sv) => (
                    primary_fallback_slot.unwrap_or(active_slot),
                    Some(snap_sv),
                ),
                None => (active_slot, base_subvol.map(str::to_owned)),
            };
            (
                rec_slot.kernel_boot_path.clone(),
                rec_slot.module_boot_path.clone(),
                rewrite_cmdline_recovery(
                    active_base_cmd,
                    rec_subvol.as_deref(),
                    &[
                        "systemd.unit=blaze-recovery-gui.target",
                        "systemd.mask=sddm.service",
                        "systemd.mask=display-manager.service",
                    ],
                ),
                rewrite_cmdline_recovery(
                    active_base_cmd,
                    rec_subvol.as_deref(),
                    &["systemd.unit=blaze-recovery.target"],
                ),
            )
        };

    entries.push(LimineMenuEntry {
        title: "BlazeOS Recovery Environment (BERE - GUI)".to_owned(),
        protocol: "linux",
        kernel_path: Some(bere_kern.clone()),
        module_path: Some(bere_init.clone()),
        efi_path: None,
        cmdline: Some(bere_gui_cmd),
    });
    entries.push(LimineMenuEntry {
        title: "Blaze Emergency Recovery Protocol (BERP - Console TUI)".to_owned(),
        protocol: "linux",
        kernel_path: Some(bere_kern),
        module_path: Some(bere_init),
        efi_path: None,
        cmdline: Some(berp_tui_cmd),
    });
    entries.push(LimineMenuEntry {
        title: "Blaze SolarEvolution (Kurtarma Modu)".to_owned(),
        protocol: "linux",
        kernel_path: Some(active_slot.kernel_boot_path.clone()),
        module_path: Some(active_slot.module_boot_path.clone()),
        efi_path: None,
        cmdline: Some(rewrite_cmdline_recovery(
            active_base_cmd,
            base_subvol,
            &["single"],
        )),
    });

    if let Some(efi_chainload) = resolve_fedora_grub_chainload_efi(esp_root) {
        entries.push(LimineMenuEntry {
            title: "GNU GRUB2 (Blaze SolarEvolution)".to_owned(),
            protocol: "efi",
            kernel_path: None,
            module_path: None,
            efi_path: Some(efi_chainload),
            cmdline: None,
        });
    }

    bere_entry_index
}

fn write_limine_conf_mirrors(
    boot_root: &Path,
    esp_root: &Path,
    conf_text: &str,
) -> Result<Vec<PathBuf>, BootStateError> {
    let mut written = Vec::new();
    let primary_conf = esp_root.join("EFI/limine/limine.conf");
    atomic_write_bytes_esp(&primary_conf, conf_text.as_bytes())?;
    written.push(primary_conf);

    let boot_conf = esp_root.join("EFI/BOOT/limine.conf");
    if esp_root.join("EFI/BOOT").is_dir() || has_any_limine_efi(esp_root) {
        atomic_write_bytes_esp(&boot_conf, conf_text.as_bytes())?;
        written.push(boot_conf);
    }

    let root_esp_conf = esp_root.join("limine.conf");
    atomic_write_bytes_esp(&root_esp_conf, conf_text.as_bytes())?;
    written.push(root_esp_conf);

    if boot_root.join("limine-bios.sys").is_file() {
        let bios_conf = boot_root.join("limine.conf");
        atomic_write_bytes_esp(&bios_conf, conf_text.as_bytes())?;
        written.push(bios_conf);
    }
    if boot_root.join("limine/limine-bios.sys").is_file() {
        let bios_sub_conf = boot_root.join("limine/limine.conf");
        atomic_write_bytes_esp(&bios_sub_conf, conf_text.as_bytes())?;
        written.push(bios_sub_conf);
    }
    Ok(written)
}

/// Synchronizes content-addressed kernel slots on `esp_root` and atomically rewrites
/// `limine.conf` across ESP (and BIOS `/boot` mirrors if `limine-bios.sys` exists).
pub fn sync_limine_esp_and_config(
    target_root: &Path,
    boot_root: &Path,
    esp_root: &Path,
    store: Option<&GenerationStore>,
    active_root_subvol: Option<&str>,
    state: &BootAdapterState,
) -> Result<LimineSyncReport, BootStateError> {
    sync_limine_esp_and_config_with_options(
        target_root,
        boot_root,
        esp_root,
        store,
        active_root_subvol,
        state,
        false,
    )
}

/// Synchronizes content-addressed ESP slots and writes `limine.conf` with explicit
/// `skip_snap_dir_probe` awareness (set when booted from a read-only snapshot or right after
/// `swap_root_subvolume` moved nested `.blaze-snapshots` out of the currently mounted root).
pub fn sync_limine_esp_and_config_with_options(
    target_root: &Path,
    boot_root: &Path,
    esp_root: &Path,
    store: Option<&GenerationStore>,
    active_root_subvol: Option<&str>,
    state: &BootAdapterState,
    force_skip_snap_dir_probe: bool,
) -> Result<LimineSyncReport, BootStateError> {
    if !esp_root.is_dir() {
        return Err(BootStateError::Validation(format!(
            "EFI System Partition {} does not exist for Limine sync",
            esp_root.display()
        )));
    }

    let mut warnings = vec![LIMINE_DEGRADED_NOTICE_EN.to_owned()];
    let booted_from_snapshot = force_skip_snap_dir_probe
        || active_root_subvol.is_some_and(|s| {
            let trimmed = s.trim_start_matches('/');
            trimmed.contains(".blaze-snapshots/")
                || trimmed.contains(".snapshots/")
                || trimmed.starts_with("root_old_")
                || trimmed.starts_with("root.before-rollback-")
        });
    let base_subvol = normalize_base_root_subvol(active_root_subvol, target_root);

    let (active_gen_id, active_kver, snapshot_manifests) = if let Some(st) = store.filter(|s| s.root().join("registry.json").is_file()) {
        let index = st.load_index()?;
        let active_id = state
            .blaze_active_gen
            .clone()
            .filter(|id| {
                index.generations.iter().any(|g| {
                    &g.id == id && matches!(g.status, GenerationStatus::Trial | GenerationStatus::Good)
                })
            })
            .or_else(|| {
                index
                    .generations
                    .iter()
                    .find(|g| g.status == GenerationStatus::Trial)
                    .map(|g| g.id.clone())
            })
            .or(index.active_good_id.clone());

        let kver = active_id
            .as_deref()
            .and_then(|id| st.load_manifest(id).ok())
            .and_then(|m| m.active_kernel)
            .filter(|kv| {
                archive_root(boot_root)
                    .join(active_id.as_deref().unwrap_or(""))
                    .join(format!("vmlinuz-{kv}"))
                    .is_file()
                    || boot_root.join(format!("vmlinuz-{kv}")).is_file()
            })
            .or_else(|| detect_target_kernel(target_root, boot_root, None).ok())
            .ok_or_else(|| {
                BootStateError::Validation(format!(
                    "no usable kernel + initramfs found under {} for Limine sync",
                    boot_root.display()
                ))
            })?;

        let snaps = collect_ordered_good_snapshots(
            target_root,
            st,
            state,
            active_id.as_deref(),
            booted_from_snapshot,
        )?;
        (active_id, kver, snaps)
    } else {
        let kver = detect_target_kernel(target_root, boot_root, None).map_err(|_| {
            BootStateError::Validation(format!(
                "no usable kernel + initramfs found under {} for Limine sync",
                boot_root.display()
            ))
        })?;
        (None, kver, Vec::new())
    };

    let active_src = resolve_kernel_source_for_gen(boot_root, active_gen_id.as_deref(), &active_kver)?;
    let mut desired_slots: HashSet<String> = HashSet::new();
    desired_slots.insert(active_src.slot_id.clone());

    let mut snap_sources: Vec<(Manifest, KernelSource)> = Vec::new();
    for m in snapshot_manifests {
        let Some(ref snap_kver) = m.active_kernel else {
            warnings.push(format!(
                "skipping snapshot generation '{}' in Limine menu: active_kernel unknown",
                m.id
            ));
            continue;
        };
        match resolve_kernel_source_for_gen(boot_root, Some(&m.id), snap_kver) {
            Ok(src) => {
                desired_slots.insert(src.slot_id.clone());
                snap_sources.push((m, src));
            }
            Err(err) => {
                warnings.push(format!(
                    "skipping snapshot generation '{}' in Limine menu: {err}",
                    m.id
                ));
            }
        }
    }

    // Prune stale flat files and unreferenced slots first to maximize available FAT32 ESP capacity.
    let pruned_slots = prune_unreferenced_esp_files(esp_root, &desired_slots);

    let mut synced_slots = Vec::new();
    let active_slot = ensure_slot_on_esp(esp_root, &active_src, true)?.ok_or_else(|| {
        BootStateError::SpaceLow(format!(
            "failed to stage active Limine kernel slot '{}'",
            active_src.slot_id
        ))
    })?;
    synced_slots.push(active_slot.slot_id.clone());

    let mut slot_cache: HashMap<String, LimineKernelSlot> = HashMap::new();
    slot_cache.insert(active_slot.slot_id.clone(), active_slot.clone());

    let mut entries: Vec<LimineMenuEntry> = Vec::new();
    let active_base_cmd =
        resolve_base_cmdline(target_root, boot_root, &active_kver, base_subvol.as_deref());
    let active_cmd = rewrite_cmdline_active(&active_base_cmd, base_subvol.as_deref());
    entries.push(LimineMenuEntry {
        title: "Blaze SolarEvolution Linux".to_owned(),
        protocol: "linux",
        kernel_path: Some(active_slot.kernel_boot_path.clone()),
        module_path: Some(active_slot.module_boot_path.clone()),
        efi_path: None,
        cmdline: Some(active_cmd),
    });

    let mut primary_fallback_slot: Option<LimineKernelSlot> = None;
    let mut snapshot_entries_count = 0usize;

    for (idx, (m, src)) in snap_sources.into_iter().enumerate() {
        let is_primary_fallback = idx == 0;
        let slot = if let Some(cached) = slot_cache.get(&src.slot_id) {
            cached.clone()
        } else {
            match ensure_slot_on_esp(esp_root, &src, is_primary_fallback)? {
                Some(s) => {
                    if !synced_slots.contains(&s.slot_id) {
                        synced_slots.push(s.slot_id.clone());
                    }
                    slot_cache.insert(s.slot_id.clone(), s.clone());
                    s
                }
                None => {
                    warnings.push(format!(
                        "omitted secondary Limine snapshot '{}' ({}) due to low ESP headroom (< 32 MiB reserve)",
                        m.id, src.slot_id
                    ));
                    continue;
                }
            }
        };

        if primary_fallback_slot.is_none() {
            primary_fallback_slot = Some(slot.clone());
        }

        let short = short_snapshot_name(&m.root_snapshot);
        let snap_subvol = match base_subvol.as_deref() {
            Some(base) if !base.is_empty() => format!("{base}/.blaze-snapshots/{short}"),
            _ => format!(".blaze-snapshots/{short}"),
        };
        let snap_base_cmd = resolve_base_cmdline(
            target_root,
            boot_root,
            &m.active_kernel.clone().unwrap_or_else(|| active_kver.clone()),
            base_subvol.as_deref(),
        );
        let snap_cmd = rewrite_cmdline_snapshot(&snap_base_cmd, &snap_subvol, &m.id);

        entries.push(LimineMenuEntry {
            title: format!(
                "Blaze snapshot {} (kernel {})",
                m.id,
                m.active_kernel.as_deref().unwrap_or(&active_kver)
            ),
            protocol: "linux",
            kernel_path: Some(slot.kernel_boot_path),
            module_path: Some(slot.module_boot_path),
            efi_path: None,
            cmdline: Some(snap_cmd),
        });
        snapshot_entries_count += 1;
    }

    let fallback_entry_idx = (snapshot_entries_count > 0).then_some(2usize);

    // Mirror active kernel/initramfs to BIOS `/boot/blazeos` if BIOS Limine staging exists.
    if boot_root.join("limine-bios.sys").is_file() || boot_root.join("blazeos").is_dir() {
        let _ = fs::create_dir_all(boot_root.join("blazeos"));
        let _ = fs::copy(&active_src.vmlinuz_path, boot_root.join("blazeos/vmlinuz"));
        let _ = fs::copy(&active_src.initramfs_path, boot_root.join("blazeos/initramfs.img"));
    }

    let bere_entry_index = append_recovery_and_chainload_entries(
        &mut entries,
        target_root,
        esp_root,
        store,
        state,
        &active_slot,
        primary_fallback_slot.as_ref(),
        &active_base_cmd,
        base_subvol.as_deref(),
        booted_from_snapshot,
    );

    let (default_entry, default_reason) =
        compute_limine_default_entry(state, fallback_entry_idx, bere_entry_index);
    let timeout = resolve_limine_timeout();
    let conf_text = render_limine_conf(
        &entries,
        default_entry,
        default_reason,
        timeout,
        active_gen_id.as_deref(),
        state,
    );

    let config_paths_written = write_limine_conf_mirrors(boot_root, esp_root, &conf_text)?;
    let support = inspect_limine_support(target_root, boot_root, esp_root)?;
    Ok(LimineSyncReport {
        support,
        default_entry,
        default_reason: default_reason.to_owned(),
        active_slot: Some(active_slot.slot_id),
        synced_slots,
        pruned_slots,
        snapshot_entries_count,
        bere_entry_index,
        config_paths_written,
        warnings,
    })
}

fn snap_sources_subvol(
    target_root: &Path,
    store: Option<&GenerationStore>,
    state: &BootAdapterState,
    base_subvol: Option<&str>,
    booted_from_snapshot: bool,
) -> Option<String> {
    let fb_id = state.blaze_fallback_gen.as_deref()?;
    let st = store?;
    let m = st.load_manifest(fb_id).ok()?;
    let short = short_snapshot_name(&m.root_snapshot);
    let check_snap_dir = !booted_from_snapshot && target_root.join(".blaze-snapshots").is_dir();
    if check_snap_dir && !target_root.join(".blaze-snapshots").join(short).is_dir() {
        return None;
    }
    Some(match base_subvol {
        Some(base) if !base.is_empty() => format!("{base}/.blaze-snapshots/{short}"),
        _ => format!(".blaze-snapshots/{short}"),
    })
}

#[cfg(test)]
mod arm64_uefi_tests {
    use super::*;

    #[test]
    fn uefi_binary_names_match_arch() {
        assert_eq!(
            uefi_binary_names_for_arch("x86_64"),
            ("BOOTX64.EFI", "shimx64.efi", "grubx64.efi")
        );
        assert_eq!(
            uefi_binary_names_for_arch("aarch64"),
            ("BOOTAA64.EFI", "shimaa64.efi", "grubaa64.efi")
        );
        assert_eq!(
            uefi_binary_names_for_arch("arm64"),
            ("BOOTAA64.EFI", "shimaa64.efi", "grubaa64.efi")
        );
    }

    #[test]
    fn detects_arm64_limine_and_fedora_chainload_on_esp() {
        let tmp = tempfile::tempdir().unwrap();
        let esp = tmp.path();
        fs::create_dir_all(esp.join("EFI/limine")).unwrap();
        fs::create_dir_all(esp.join("EFI/fedora")).unwrap();
        assert!(!has_any_limine_efi(esp));
        assert_eq!(resolve_fedora_grub_chainload_efi(esp), None);

        fs::write(esp.join("EFI/limine/BOOTAA64.EFI"), b"AA64-LIMINE").unwrap();
        fs::write(esp.join("EFI/fedora/shimaa64.efi"), b"AA64-SHIM").unwrap();
        assert!(has_limine_efi_for_arch(esp, "aarch64"));
        assert!(!has_limine_efi_for_arch(esp, "x86_64"));
        assert!(has_any_limine_efi(esp));
        assert_eq!(
            resolve_fedora_grub_chainload_efi_for_arch(esp, "aarch64").as_deref(),
            Some("boot():/EFI/fedora/shimaa64.efi")
        );
        // Must NOT fall back to an opposite-arch EFI executable
        assert_eq!(resolve_fedora_grub_chainload_efi_for_arch(esp, "x86_64"), None);
    }
}
