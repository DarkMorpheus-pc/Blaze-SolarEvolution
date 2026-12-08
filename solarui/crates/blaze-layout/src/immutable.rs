//! Atomic `/etc/blazeos/layout_version` persistence with `FS_IMMUTABLE_FL` (`chattr +i`) support.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::io::AsRawFd;
use std::path::Path;

use tempfile::NamedTempFile;

use crate::error::LayoutError;

const FS_IMMUTABLE_FL: libc::c_long = 0x0000_0010;
const FS_IOC_GETFLAGS: libc::Ioctl = 0x8008_6601;
const FS_IOC_SETFLAGS: libc::Ioctl = 0x4008_6602;

fn clear_immutable_flag(path: &Path) -> Result<(), LayoutError> {
    if !path.exists() {
        return Ok(());
    }
    let file = OpenOptions::new().read(true).open(path)?;
    let mut flags: libc::c_long = 0;
    let rc = unsafe { libc::ioctl(file.as_raw_fd(), FS_IOC_GETFLAGS, &mut flags) };
    if rc != 0 {
        let err = std::io::Error::last_os_error();
        if matches!(
            err.raw_os_error(),
            Some(libc::ENOTTY | libc::EOPNOTSUPP | libc::EINVAL)
        ) {
            return Ok(());
        }
        return Err(LayoutError::Io(err));
    }
    if (flags & FS_IMMUTABLE_FL) != 0 {
        let mut updated = flags & !FS_IMMUTABLE_FL;
        let rc_set = unsafe { libc::ioctl(file.as_raw_fd(), FS_IOC_SETFLAGS, &mut updated) };
        if rc_set != 0 {
            let err = std::io::Error::last_os_error();
            if !matches!(
                err.raw_os_error(),
                Some(libc::ENOTTY | libc::EOPNOTSUPP | libc::EINVAL)
            ) {
                return Err(LayoutError::Io(err));
            }
        }
    }
    Ok(())
}

fn try_set_immutable_flag(path: &Path) -> Result<bool, LayoutError> {
    let file = OpenOptions::new().read(true).open(path)?;
    let mut flags: libc::c_long = 0;
    let rc = unsafe { libc::ioctl(file.as_raw_fd(), FS_IOC_GETFLAGS, &mut flags) };
    if rc != 0 {
        let err = std::io::Error::last_os_error();
        if matches!(
            err.raw_os_error(),
            Some(libc::ENOTTY | libc::EOPNOTSUPP | libc::EINVAL)
        ) {
            return Ok(false);
        }
        return Err(LayoutError::Io(err));
    }
    let mut updated = flags | FS_IMMUTABLE_FL;
    let rc_set = unsafe { libc::ioctl(file.as_raw_fd(), FS_IOC_SETFLAGS, &mut updated) };
    if rc_set != 0 {
        let err = std::io::Error::last_os_error();
        if matches!(
            err.raw_os_error(),
            Some(libc::ENOTTY | libc::EOPNOTSUPP | libc::EINVAL | libc::EPERM)
        ) {
            return Ok(false);
        }
        return Err(LayoutError::Io(err));
    }
    Ok(true)
}

/// Queries whether `FS_IMMUTABLE_FL` is currently set on `<target_root>/etc/blazeos/layout_version`.
pub fn has_immutable_flag(target_root: &Path) -> Result<bool, LayoutError> {
    let path = target_root.join("etc/blazeos/layout_version");
    if !path.is_file() {
        return Ok(false);
    }
    let file = OpenOptions::new().read(true).open(&path)?;
    let mut flags: libc::c_long = 0;
    let rc = unsafe { libc::ioctl(file.as_raw_fd(), FS_IOC_GETFLAGS, &mut flags) };
    if rc != 0 {
        let err = std::io::Error::last_os_error();
        if matches!(
            err.raw_os_error(),
            Some(libc::ENOTTY | libc::EOPNOTSUPP | libc::EINVAL)
        ) {
            return Ok(false);
        }
        return Err(LayoutError::Io(err));
    }
    Ok((flags & FS_IMMUTABLE_FL) != 0)
}

/// Reads `<target_root>/etc/blazeos/layout_version` if present and parseable.
pub fn read_layout_version(target_root: &Path) -> Result<Option<u32>, LayoutError> {
    let path = target_root.join("etc/blazeos/layout_version");
    if !path.is_file() {
        return Ok(None);
    }
    let raw = fs::read_to_string(&path)?;
    let parsed = raw
        .trim()
        .parse::<u32>()
        .map_err(|e| LayoutError::Validation(format!("invalid {}: {e}", path.display())))?;
    Ok(Some(parsed))
}

/// Atomically writes `<target_root>/etc/blazeos/layout_version` (`0644`), clearing any prior
/// `FS_IMMUTABLE_FL` first and optionally setting `FS_IMMUTABLE_FL` afterwards.
/// Returns `true` if `FS_IMMUTABLE_FL` was applied on disk.
pub fn write_layout_version(
    target_root: &Path,
    version: u32,
    set_immutable: bool,
) -> Result<bool, LayoutError> {
    let dir = target_root.join("etc/blazeos");
    fs::create_dir_all(&dir)?;
    let target = dir.join("layout_version");

    clear_immutable_flag(&target)?;

    let mut tmp = NamedTempFile::new_in(&dir)?;
    writeln!(tmp, "{version}")?;
    fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o644))?;
    tmp.as_file().sync_all()?;
    tmp.persist(&target).map_err(|e| LayoutError::Io(e.error))?;

    let dir_handle = File::open(&dir)?;
    dir_handle.sync_all()?;

    if set_immutable {
        try_set_immutable_flag(&target)
    } else {
        Ok(false)
    }
}
