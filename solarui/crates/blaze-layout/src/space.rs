//! Btrfs data + metadata free space evaluation using `/sys/fs/btrfs` and `statvfs`.

use std::ffi::CString;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::error::LayoutError;
use crate::mountinfo::TargetMountStatus;
use crate::targets::PERSISTENT_TARGETS;

/// Default minimum post-migration Btrfs data headroom (`5 GiB`).
pub const DEFAULT_MIN_DATA_HEADROOM_BYTES: u64 = 5 * 1024 * 1024 * 1024;

/// Default minimum effective Btrfs metadata free space (`256 MiB`).
pub const DEFAULT_MIN_METADATA_FREE_BYTES: u64 = 256 * 1024 * 1024;

/// Chunk-group allocation counters read from `/sys/fs/btrfs/<uuid>/allocation/<kind>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunkGroupStats {
    pub total_bytes: u64,
    pub bytes_used: u64,
    pub bytes_reserved: u64,
    pub bytes_pinned: u64,
    pub disk_total: u64,
}

/// Raw Btrfs filesystem space telemetry before budget evaluation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BtrfsSpaceSnapshot {
    pub fsuuid: String,
    pub statvfs_bavail_bytes: u64,
    pub raw_device_bytes: u64,
    pub global_rsv_size: u64,
    pub data: ChunkGroupStats,
    pub metadata: ChunkGroupStats,
    pub system: ChunkGroupStats,
}

/// Evaluated space budget report returned by preflight and status commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceReport {
    pub fsuuid: String,
    pub source_dirs_bytes: u64,
    pub effective_data_free_bytes: u64,
    pub effective_metadata_free_bytes: u64,
    pub required_data_bytes: u64,
    pub required_metadata_bytes: u64,
    pub raw_unallocated_bytes: u64,
    pub sufficient: bool,
}

fn read_u64_file(path: &Path) -> Result<u64, LayoutError> {
    let raw = fs::read_to_string(path)?;
    raw.trim()
        .parse::<u64>()
        .map_err(|e| LayoutError::Validation(format!("parse u64 {}: {e}", path.display())))
}

fn read_chunk_group(alloc_dir: &Path, kind: &str) -> Result<ChunkGroupStats, LayoutError> {
    let dir = alloc_dir.join(kind);
    let total_bytes = read_u64_file(&dir.join("total_bytes"))?;
    let bytes_used = read_u64_file(&dir.join("bytes_used"))?;
    let bytes_reserved = read_u64_file(&dir.join("bytes_reserved")).unwrap_or(0);
    let bytes_pinned = read_u64_file(&dir.join("bytes_pinned")).unwrap_or(0);
    let disk_total = read_u64_file(&dir.join("disk_total")).unwrap_or(total_bytes);
    Ok(ChunkGroupStats {
        total_bytes,
        bytes_used,
        bytes_reserved,
        bytes_pinned,
        disk_total,
    })
}

/// Returns `statvfs` available bytes for unprivileged callers (`f_bavail * f_frsize`).
pub fn statvfs_bavail_bytes(path: &Path) -> Result<u64, LayoutError> {
    let c_path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| LayoutError::Validation("path contains interior NUL byte".into()))?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if rc != 0 {
        return Err(LayoutError::Io(std::io::Error::last_os_error()));
    }
    Ok((stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64))
}

/// Resolves the Btrfs filesystem UUID from `mount_source` (device major:minor or name)
/// with optional `fstab` UUID hint.
pub fn resolve_btrfs_fsuuid(
    mount_source: &str,
    fstab_uuid_hint: Option<&str>,
) -> Result<String, LayoutError> {
    let btrfs_sys = Path::new("/sys/fs/btrfs");
    let clean_source = mount_source.split('[').next().unwrap_or(mount_source).trim();

    let source_rdev = Path::new(clean_source)
        .metadata()
        .ok()
        .map(|m| {
            let rdev = m.rdev();
            let maj = libc::major(rdev);
            let min = libc::minor(rdev);
            format!("{maj}:{min}")
        });

    let canon_name = fs::canonicalize(clean_source)
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));

    if btrfs_sys.is_dir() {
        let mut candidates = Vec::new();
        for entry in fs::read_dir(btrfs_sys)? {
            let entry = entry?;
            let uuid = entry.file_name().to_string_lossy().into_owned();
            if !entry.path().join("allocation").is_dir() {
                continue;
            }
            candidates.push(uuid.clone());

            let devs_dir = entry.path().join("devices");
            if devs_dir.is_dir() {
                for dev_entry in fs::read_dir(&devs_dir)? {
                    let dev_entry = dev_entry?;
                    if let Some(ref want_rdev) = source_rdev {
                        if let Ok(got) = fs::read_to_string(dev_entry.path().join("dev")) {
                            if got.trim() == want_rdev {
                                return Ok(uuid);
                            }
                        }
                    }
                    if let Some(ref want_name) = canon_name {
                        if dev_entry.file_name().to_string_lossy() == *want_name {
                            return Ok(uuid);
                        }
                    }
                }
            }
        }

        if let Some(hint) = fstab_uuid_hint {
            if candidates.iter().any(|c| c.eq_ignore_ascii_case(hint)) {
                return Ok(hint.to_ascii_lowercase());
            }
        }
        if candidates.len() == 1 {
            return Ok(candidates.remove(0));
        }
    }

    if let Some(hint) = fstab_uuid_hint {
        let p = btrfs_sys.join(hint);
        if p.join("allocation").is_dir() {
            return Ok(hint.to_owned());
        }
    }

    Err(LayoutError::Validation(format!(
        "could not resolve /sys/fs/btrfs UUID for source '{clean_source}'"
    )))
}

/// Reads live Btrfs allocation telemetry for `fsuuid` and `target_root`.
pub fn read_btrfs_space_snapshot(
    target_root: &Path,
    fsuuid: &str,
) -> Result<BtrfsSpaceSnapshot, LayoutError> {
    let fs_dir = Path::new("/sys/fs/btrfs").join(fsuuid);
    let alloc_dir = fs_dir.join("allocation");
    if !alloc_dir.is_dir() {
        return Err(LayoutError::Validation(format!(
            "missing Btrfs allocation sysfs directory {}",
            alloc_dir.display()
        )));
    }

    let mut raw_device_bytes = 0u64;
    let devs_dir = fs_dir.join("devices");
    if devs_dir.is_dir() {
        for dev in fs::read_dir(&devs_dir)? {
            let dev = dev?;
            let size_path = dev.path().join("size");
            if size_path.is_file() {
                let sectors = read_u64_file(&size_path)?;
                raw_device_bytes = raw_device_bytes.saturating_add(sectors.saturating_mul(512));
            }
        }
    }

    let statvfs_bavail = statvfs_bavail_bytes(target_root)?;
    let global_rsv_size = read_u64_file(&alloc_dir.join("global_rsv_size")).unwrap_or(0);
    let data = read_chunk_group(&alloc_dir, "data")?;
    let metadata = read_chunk_group(&alloc_dir, "metadata")?;
    let system = read_chunk_group(&alloc_dir, "system")?;

    Ok(BtrfsSpaceSnapshot {
        fsuuid: fsuuid.to_owned(),
        statvfs_bavail_bytes: statvfs_bavail,
        raw_device_bytes,
        global_rsv_size,
        data,
        metadata,
        system,
    })
}

/// Sums regular file byte sizes for all target directories still unmounted on `@root`.
pub fn measure_unmigrated_source_bytes(
    target_root: &Path,
    statuses: &[TargetMountStatus],
) -> Result<u64, LayoutError> {
    let mut total = 0u64;
    for (spec, st) in PERSISTENT_TARGETS.iter().zip(statuses.iter()) {
        if !matches!(st, TargetMountStatus::UnmountedOnRoot { .. }) {
            continue;
        }
        let dir = spec.mount_path(target_root);
        if !dir.is_dir() {
            continue;
        }
        for entry in WalkDir::new(&dir).follow_links(false) {
            let entry = entry.map_err(|e| LayoutError::Validation(format!("walk {}: {e}", dir.display())))?;
            if entry.file_type().is_file() {
                if let Ok(meta) = entry.metadata() {
                    total = total.saturating_add(meta.len());
                }
            }
        }
    }
    Ok(total)
}

/// Pure space budget evaluator combining Btrfs data and metadata availability.
pub fn evaluate_space_budget(
    snapshot: &BtrfsSpaceSnapshot,
    source_dirs_bytes: u64,
    min_data_headroom_bytes: u64,
    min_metadata_free_bytes: u64,
) -> Result<SpaceReport, LayoutError> {
    let raw_allocated_bytes = snapshot
        .data
        .disk_total
        .saturating_add(snapshot.metadata.disk_total)
        .saturating_add(snapshot.system.disk_total);
    let raw_unallocated_bytes = snapshot
        .raw_device_bytes
        .saturating_sub(raw_allocated_bytes);

    let meta_factor = snapshot
        .metadata
        .disk_total
        .checked_div(snapshot.metadata.total_bytes.max(1))
        .unwrap_or(1)
        .max(1);
    let data_factor = snapshot
        .data
        .disk_total
        .checked_div(snapshot.data.total_bytes.max(1))
        .unwrap_or(1)
        .max(1);

    let alloc_meta_used_plus_rsv = snapshot
        .metadata
        .bytes_used
        .saturating_add(snapshot.metadata.bytes_reserved)
        .saturating_add(snapshot.metadata.bytes_pinned)
        .saturating_add(snapshot.global_rsv_size);
    let alloc_meta_free = snapshot
        .metadata
        .total_bytes
        .saturating_sub(alloc_meta_used_plus_rsv);
    let effective_metadata_free_bytes =
        alloc_meta_free.saturating_add(raw_unallocated_bytes / meta_factor);

    let alloc_data_used = snapshot
        .data
        .bytes_used
        .saturating_add(snapshot.data.bytes_reserved)
        .saturating_add(snapshot.data.bytes_pinned);
    let alloc_data_free = snapshot.data.total_bytes.saturating_sub(alloc_data_used);
    let effective_data_free_bytes = snapshot
        .statvfs_bavail_bytes
        .min(alloc_data_free.saturating_add(raw_unallocated_bytes / data_factor));

    let required_data_bytes = source_dirs_bytes.saturating_add(min_data_headroom_bytes);
    let sufficient = effective_data_free_bytes >= required_data_bytes
        && effective_metadata_free_bytes >= min_metadata_free_bytes;

    let report = SpaceReport {
        fsuuid: snapshot.fsuuid.clone(),
        source_dirs_bytes,
        effective_data_free_bytes,
        effective_metadata_free_bytes,
        required_data_bytes,
        required_metadata_bytes: min_metadata_free_bytes,
        raw_unallocated_bytes,
        sufficient,
    };

    if effective_data_free_bytes < required_data_bytes {
        return Err(LayoutError::InsufficientSpace(format!(
            "effective Btrfs data free {} B < required {} B (source {} B + headroom {} B)",
            effective_data_free_bytes,
            required_data_bytes,
            source_dirs_bytes,
            min_data_headroom_bytes
        )));
    }
    if effective_metadata_free_bytes < min_metadata_free_bytes {
        return Err(LayoutError::InsufficientSpace(format!(
            "effective Btrfs metadata free {} B < required {} B (alloc_free {} B, unalloc {} B, meta_factor {})",
            effective_metadata_free_bytes,
            min_metadata_free_bytes,
            alloc_meta_free,
            raw_unallocated_bytes,
            meta_factor
        )));
    }

    Ok(report)
}
