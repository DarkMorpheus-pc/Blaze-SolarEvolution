//! `/boot` filesystem capacity check (`250 MiB` floor + new kernel/initramfs estimate).

use std::ffi::CString;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::PinError;

/// Safety floor kept free on `/boot` (`250 MiB`).
pub const DEFAULT_BOOT_FLOOR_BYTES: u64 = 250 * 1024 * 1024;

/// Conservative minimum estimate for one kernel + initramfs pair (`210 MiB`).
pub const DEFAULT_ESTIMATED_KERNEL_BYTES: u64 = 210 * 1024 * 1024;

const MIB: u64 = 1024 * 1024;

/// Evaluated `/boot` capacity budget report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootBudgetReport {
    pub boot_root: String,
    pub available_bytes: u64,
    pub floor_bytes: u64,
    pub estimated_new_bytes: u64,
    pub required_bytes: u64,
    pub available_mib: u64,
    pub required_mib: u64,
    pub sufficient: bool,
}

/// Returns `statvfs` available bytes for unprivileged/standard callers (`f_bavail * f_frsize`).
pub fn statvfs_bavail_bytes(path: &Path) -> Result<u64, PinError> {
    let c_path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| PinError::Validation("path contains interior NUL byte".into()))?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if rc != 0 {
        return Err(PinError::Io(std::io::Error::last_os_error()));
    }
    Ok((stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64))
}

/// Estimates bytes needed for a newly installed kernel + initramfs pair on `boot_root`
/// by inspecting existing non-rescue pairs (`vmlinuz-<kver>` + `initramfs-<kver>.img`),
/// floored at `DEFAULT_ESTIMATED_KERNEL_BYTES` (`210 MiB`).
pub fn estimate_new_kernel_bytes(boot_root: &Path) -> u64 {
    let mut max_pair = 0u64;
    let Ok(entries) = fs::read_dir(boot_root) else {
        return DEFAULT_ESTIMATED_KERNEL_BYTES;
    };

    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        let Some(kver) = name_str.strip_prefix("vmlinuz-") else {
            continue;
        };
        if kver.contains("rescue") || kver.contains("kdump") {
            continue;
        }
        let vmlinuz_len = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let initrd_len = fs::metadata(boot_root.join(format!("initramfs-{kver}.img")))
            .map(|m| m.len())
            .unwrap_or(0);
        max_pair = max_pair.max(vmlinuz_len.saturating_add(initrd_len));
    }

    max_pair.max(DEFAULT_ESTIMATED_KERNEL_BYTES)
}

/// Evaluates whether `available_bytes >= floor_bytes + estimated_new_bytes`.
pub fn evaluate_boot_budget(
    boot_root: &Path,
    available_bytes: u64,
    floor_bytes: u64,
    estimated_new_bytes: u64,
) -> Result<BootBudgetReport, PinError> {
    let required_bytes = floor_bytes.saturating_add(estimated_new_bytes);
    let required_mib = required_bytes.div_ceil(MIB);
    let available_mib = available_bytes / MIB;

    if available_bytes < required_bytes {
        return Err(PinError::InsufficientBootSpace {
            required_mib,
            available_mib,
            required_bytes,
            available_bytes,
        });
    }

    Ok(BootBudgetReport {
        boot_root: boot_root.display().to_string(),
        available_bytes,
        floor_bytes,
        estimated_new_bytes,
        required_bytes,
        available_mib,
        required_mib,
        sufficient: true,
    })
}

/// Checks `/boot` available space against `floor_bytes + estimated_new_bytes`.
pub fn check_boot_budget(
    boot_root: &Path,
    floor_bytes: Option<u64>,
    estimated_new_bytes: Option<u64>,
) -> Result<BootBudgetReport, PinError> {
    let available = statvfs_bavail_bytes(boot_root)?;
    let floor = floor_bytes.unwrap_or(DEFAULT_BOOT_FLOOR_BYTES);
    let est = estimated_new_bytes.unwrap_or_else(|| estimate_new_kernel_bytes(boot_root));
    evaluate_boot_budget(boot_root, available, floor, est)
}
