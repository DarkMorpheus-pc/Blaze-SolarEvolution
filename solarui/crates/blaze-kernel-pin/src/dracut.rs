//! Hash-gated `dracut` initramfs synchronization preserving `/boot` hardlink deduplication.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use blaze_generations::hash::sha256_bytes;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use walkdir::WalkDir;

use crate::archive::{ensure_mutate_allowed_for_euid, sha256_file, ArchiveLock, PinOptions};
use crate::budget::{statvfs_bavail_bytes, DEFAULT_BOOT_FLOOR_BYTES, DEFAULT_ESTIMATED_KERNEL_BYTES};
use crate::error::PinError;

/// Exact ordered relative paths whose regular file contents govern BlazeOS initramfs regeneration.
/// Shared verbatim with `packaging/specs/solarui-config.spec` `%posttrans`.
pub const DRACUT_INPUT_REL_PATHS: [&str; 12] = [
    "etc/dracut.conf",
    "etc/dracut.conf.d",
    "etc/kernel/cmdline",
    "etc/modules-load.d/blazeos-uinput.conf",
    "etc/plymouth/plymouthd.conf",
    "etc/udev/rules.d/99-blaze-recovery-vault.rules",
    "usr/bin/blaze-death-screen",
    "usr/bin/blaze-recovery",
    "usr/lib/dracut/modules.d/99blaze-bere",
    "usr/lib/modprobe.d/blazeos-usb-quirks.conf",
    "usr/share/plymouth/plymouthd.defaults",
    "usr/share/plymouth/themes/blazeos",
];

/// Report emitted by `dracut_sync`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DracutSyncReport {
    pub input_sha256: String,
    pub rebuilt_kernels: Vec<String>,
    pub skipped_kernels: Vec<String>,
    pub forced: bool,
}

/// Computes the deterministic SHA-256 input digest across `DRACUT_INPUT_REL_PATHS` under `target_root`.
pub fn compute_dracut_input_hash(target_root: &Path) -> Result<String, PinError> {
    let mut normalized_files: BTreeSet<String> = BTreeSet::new();

    for rel in DRACUT_INPUT_REL_PATHS {
        let abs = target_root.join(rel);
        let Ok(meta) = fs::symlink_metadata(&abs) else {
            continue;
        };
        if meta.file_type().is_file() {
            normalized_files.insert(format!("/{rel}"));
        } else if meta.file_type().is_dir() {
            for entry in WalkDir::new(&abs).follow_links(false).into_iter().flatten() {
                if !entry.file_type().is_file() {
                    continue;
                }
                if let Ok(stripped) = entry.path().strip_prefix(target_root) {
                    normalized_files.insert(format!("/{}", stripped.to_string_lossy()));
                }
            }
        }
    }

    let mut manifest = String::new();
    for norm_path in normalized_files {
        let rel = norm_path.trim_start_matches('/');
        let digest = sha256_file(&target_root.join(rel))?;
        manifest.push_str(&format!("{digest}  {norm_path}\n"));
    }

    Ok(sha256_bytes(manifest.as_bytes())?)
}

fn format_img_stat(meta: &fs::Metadata) -> String {
    format!("{}:{}:{}", meta.dev(), meta.ino(), meta.len())
}

fn write_stamp_atomic(stamp_path: &Path, input_hash: &str, stat_tag: &str) -> Result<(), PinError> {
    let parent = stamp_path
        .parent()
        .ok_or_else(|| PinError::Validation("stamp path has no parent".into()))?;
    fs::create_dir_all(parent)?;
    let mut tmp = NamedTempFile::new_in(parent)?;
    writeln!(tmp, "{input_hash} {stat_tag}")?;
    fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o644))?;
    tmp.as_file().sync_all()?;
    tmp.persist(stamp_path).map_err(|e| PinError::Io(e.error))?;
    let dir = File::open(parent)?;
    dir.sync_all()?;
    Ok(())
}

fn has_modules_for_kver(target_root: &Path, kver: &str) -> bool {
    target_root.join(format!("lib/modules/{kver}")).is_dir()
        || target_root
            .join(format!("usr/lib/modules/{kver}"))
            .is_dir()
}

/// Natural numeric-aware total-order kernel version comparison (`7.3.10 > 7.3.9 > 7.3.8`).
/// Satisfies strict `Ord` transitivity and antisymmetry without integer overflow.
pub(crate) fn compare_kver_natural(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let (mut i, mut j) = (0usize, 0usize);
    while i < ab.len() && j < bb.len() {
        if ab[i].is_ascii_digit() && bb[j].is_ascii_digit() {
            let i0 = i;
            while i < ab.len() && ab[i].is_ascii_digit() {
                i += 1;
            }
            let j0 = j;
            while j < bb.len() && bb[j].is_ascii_digit() {
                j += 1;
            }
            let da = &ab[i0..i];
            let db = &bb[j0..j];
            let ta = da.iter().position(|&c| c != b'0').map_or(&[][..], |p| &da[p..]);
            let tb = db.iter().position(|&c| c != b'0').map_or(&[][..], |p| &db[p..]);
            match ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb)) {
                Ordering::Equal => continue,
                ord => return ord,
            }
        }
        match ab[i].cmp(&bb[j]) {
            Ordering::Equal => {
                i += 1;
                j += 1;
            }
            ord => return ord,
        }
    }
    (ab.len() - i)
        .cmp(&(bb.len() - j))
        .then_with(|| a.cmp(b))
}

/// Returns whether a non-forced `dracut-sync` has enough `/boot` headroom to rebuild an
/// existing working initramfs without starving the next offline update's `/boot` budget.
///
/// - When `nlink > 1` (the initramfs is hardlinked by a pinned generation), rebuilding
///   allocates a brand-new inode of `cur_size` bytes on `/boot`, so we require
///   `avail >= 250 MiB + 210 MiB + cur_size` (preserving the full offline-update budget).
/// - When `nlink <= 1` (old inode is freed on atomic rename), we require
///   `avail >= 250 MiB + cur_size` for the temporary `.dracut-tmp` staging image.
pub(crate) fn has_dracut_rebuild_headroom(avail_bytes: u64, cur_size: u64, nlink: u64) -> bool {
    if cur_size == 0 {
        return true;
    }
    let required = if nlink > 1 {
        DEFAULT_BOOT_FLOOR_BYTES
            .saturating_add(DEFAULT_ESTIMATED_KERNEL_BYTES)
            .saturating_add(cur_size)
    } else {
        DEFAULT_BOOT_FLOOR_BYTES.saturating_add(cur_size)
    };
    avail_bytes >= required
}

/// Synchronizes `/boot/initramfs-*.img` via `dracut` only when `compute_dracut_input_hash`
/// or the initramfs file identity `(dev:ino:size)` changed since `<state_dir>/<kver>.stamp`.
///
/// When `force == false`, superseded older kernels with an existing non-empty initramfs are
/// skipped to preserve `/boot/blaze-generations/` hardlink deduplication, and rebuilding a
/// hardlinked initramfs is skipped if `/boot` lacks sufficient headroom for future updates.
pub fn dracut_sync(
    opts: &PinOptions,
    force: bool,
    dracut_bin_override: Option<&Path>,
    extra_args: &[String],
) -> Result<DracutSyncReport, PinError> {
    dracut_sync_with_avail_override(opts, force, dracut_bin_override, extra_args, None)
}

pub(crate) fn dracut_sync_with_avail_override(
    opts: &PinOptions,
    force: bool,
    dracut_bin_override: Option<&Path>,
    extra_args: &[String],
    avail_bytes_override: Option<u64>,
) -> Result<DracutSyncReport, PinError> {
    let euid = unsafe { libc::geteuid() };
    ensure_mutate_allowed_for_euid(opts, euid)?;
    let _lock = ArchiveLock::acquire_exclusive(&opts.boot_root)?;

    let input_sha256 = compute_dracut_input_hash(&opts.target_root)?;
    let dracut_bin = dracut_bin_override
        .map(Path::to_path_buf)
        .or_else(|| {
            std::env::var_os("BLAZE_DRACUT_BIN")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
        .unwrap_or_else(|| PathBuf::from("/usr/bin/dracut"));

    let mut env_extra: Vec<String> = Vec::new();
    let effective_extra: &[String] = if extra_args.is_empty() {
        if let Ok(raw) = std::env::var("BLAZE_DRACUT_EXTRA_ARGS") {
            env_extra = raw.split_whitespace().map(str::to_owned).collect();
        }
        &env_extra
    } else {
        extra_args
    };

    let mut candidates: Vec<(String, PathBuf)> = fs::read_dir(&opts.boot_root)?
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let name = p.file_name()?.to_str()?;
            if !(p.is_file()
                && name.starts_with("initramfs-")
                && name.ends_with(".img")
                && !name.contains("rescue")
                && !name.contains("kdump"))
            {
                return None;
            }
            let kver = name
                .strip_prefix("initramfs-")
                .and_then(|s| s.strip_suffix(".img"))?;
            if kver.is_empty() || !has_modules_for_kver(&opts.target_root, kver) {
                return None;
            }
            Some((kver.to_owned(), p))
        })
        .collect();
    candidates.sort_by(|a, b| compare_kver_natural(&a.0, &b.0));

    let newest_kver = candidates.last().map(|(k, _)| k.clone());
    let mut rebuilt_kernels = Vec::new();
    let mut skipped_kernels = Vec::new();

    for (kver, img) in candidates {
        let stamp_path = opts.state_dir.join(format!("{kver}.stamp"));
        let cur_meta = fs::metadata(&img)?;
        let cur_stat = format_img_stat(&cur_meta);
        let expected_stamp = format!("{input_sha256} {cur_stat}");

        if !force
            && fs::read_to_string(&stamp_path)
                .ok()
                .is_some_and(|s| s.trim() == expected_stamp)
        {
            skipped_kernels.push(kver);
            continue;
        }

        // Preserve hardlinks on superseded fallback kernels during routine updates.
        if !force && cur_meta.len() > 0 && newest_kver.as_deref() != Some(kver.as_str()) {
            skipped_kernels.push(kver);
            continue;
        }

        // Guard /boot headroom before replacing a working (especially hardlinked) initramfs.
        if !force && cur_meta.len() > 0 {
            let avail = match avail_bytes_override {
                Some(v) => v,
                None => statvfs_bavail_bytes(&opts.boot_root).unwrap_or(0),
            };
            if !has_dracut_rebuild_headroom(avail, cur_meta.len(), cur_meta.nlink()) {
                skipped_kernels.push(kver);
                continue;
            }
        }

        let staging_img = opts.boot_root.join(format!(".initramfs-{kver}.img.dracut-tmp"));
        if staging_img.exists() {
            let _ = fs::remove_file(&staging_img);
        }

        let out = Command::new(&dracut_bin)
            .arg("--force")
            .args(effective_extra)
            .arg(&staging_img)
            .arg(&kver)
            .output()
            .map_err(|e| {
                let _ = fs::remove_file(&staging_img);
                PinError::CommandFailed {
                    cmd: dracut_bin.display().to_string(),
                    reason: e.to_string(),
                }
            })?;
        if !out.status.success() {
            let _ = fs::remove_file(&staging_img);
            return Err(PinError::CommandFailed {
                cmd: format!(
                    "{} --force {} {kver}",
                    dracut_bin.display(),
                    staging_img.display()
                ),
                reason: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
            });
        }

        let staging_meta = fs::metadata(&staging_img).map_err(|e| {
            let _ = fs::remove_file(&staging_img);
            PinError::Io(e)
        })?;
        if staging_meta.len() == 0 {
            let _ = fs::remove_file(&staging_img);
            return Err(PinError::CommandFailed {
                cmd: dracut_bin.display().to_string(),
                reason: format!("dracut produced empty image {}", staging_img.display()),
            });
        }
        fs::rename(&staging_img, &img).map_err(|e| {
            let _ = fs::remove_file(&staging_img);
            PinError::Io(e)
        })?;
        if let Ok(boot_dir) = File::open(&opts.boot_root) {
            let _ = boot_dir.sync_all();
        }
        let new_meta = fs::metadata(&img)?;
        write_stamp_atomic(&stamp_path, &input_sha256, &format_img_stat(&new_meta))?;
        rebuilt_kernels.push(kver);
    }

    Ok(DracutSyncReport {
        input_sha256,
        rebuilt_kernels,
        skipped_kernels,
        forced: force,
    })
}
