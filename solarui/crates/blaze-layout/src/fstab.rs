//! Pure-Rust `/etc/fstab` parser, conflict checker, and atomic v2 rewriter.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use tempfile::NamedTempFile;

use crate::error::LayoutError;
use crate::targets::PERSISTENT_TARGETS;

/// Opening delimiter for the managed BlazeOS layout v2 fstab block.
pub const FSTAB_BEGIN_MARKER: &str = "# BEGIN BLAZEOS PERSISTENT LAYOUT V2";
/// Closing delimiter for the managed BlazeOS layout v2 fstab block.
pub const FSTAB_END_MARKER: &str = "# END BLAZEOS PERSISTENT LAYOUT V2";

/// Parses non-managed `fs_spec` and options for `/` from `/etc/fstab`.
pub fn extract_root_spec_and_opts(fstab_text: &str) -> (Option<String>, Option<String>) {
    let mut in_managed = false;
    for raw in fstab_text.lines() {
        let trimmed = raw.trim();
        if trimmed == FSTAB_BEGIN_MARKER {
            in_managed = true;
            continue;
        }
        if trimmed == FSTAB_END_MARKER {
            in_managed = false;
            continue;
        }
        if in_managed || trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = trimmed.split_whitespace().collect();
        if cols.len() >= 4 && cols[1] == "/" {
            return (Some(cols[0].to_owned()), Some(cols[3].to_owned()));
        }
    }
    (None, None)
}

/// Builds deterministic Btrfs mount options for `subvol_name`, stripping `nofail` and `ro`.
pub fn build_subvol_opts(base_opts: &str, subvol_name: &str) -> String {
    let mut kept: Vec<String> = Vec::new();
    kept.push(format!("subvol={subvol_name}"));

    for opt in base_opts.split(',') {
        let trimmed = opt.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("subvol=")
            || trimmed.starts_with("subvolid=")
            || trimmed == "nofail"
            || trimmed == "ro"
            || trimmed == "defaults"
        {
            continue;
        }
        if !kept.iter().any(|k| k == trimmed) {
            kept.push(trimmed.to_owned());
        }
    }

    if !kept.iter().any(|o| o.starts_with("compress")) {
        kept.push("compress=zstd:1".to_owned());
    }

    kept.join(",")
}

/// Validates existing `/etc/fstab` entries outside the managed block and removes exact
/// matching lines that are absorbed cleanly into the managed block.
fn strip_matching_and_reject_conflicts(
    fstab_text: &str,
) -> Result<Vec<String>, LayoutError> {
    let mut out = Vec::new();
    let mut in_managed = false;

    for raw in fstab_text.lines() {
        let trimmed = raw.trim();
        if trimmed == FSTAB_BEGIN_MARKER {
            in_managed = true;
            continue;
        }
        if trimmed == FSTAB_END_MARKER {
            in_managed = false;
            continue;
        }
        if in_managed {
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with('#') {
            out.push(raw.to_owned());
            continue;
        }

        let cols: Vec<&str> = trimmed.split_whitespace().collect();
        if cols.len() >= 4 {
            let mnt = cols[1].trim_end_matches('/');
            if let Some(target) = PERSISTENT_TARGETS.iter().find(|t| t.abs_mount_str() == mnt) {
                let fstype = cols[2];
                let opts = cols[3];
                let matches_expected_subvol = opts
                    .split(',')
                    .any(|o| o.trim() == format!("subvol={}", target.subvol));
                let has_nofail = opts.split(',').any(|o| o.trim() == "nofail");
                if fstype == "btrfs" && matches_expected_subvol && !has_nofail {
                    // Absorb exact matching entry into the managed V2 block.
                    continue;
                }
                return Err(LayoutError::ConflictingFstabEntry {
                    mount_point: mnt.to_owned(),
                    reason: format!("unmanaged fstab entry '{trimmed}' conflicts with layout v2"),
                });
            }
        }
        out.push(raw.to_owned());
    }

    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    Ok(out)
}

/// Applies the managed V2 persistent subvolume entries cleanly and idempotently (NEVER emits `nofail`).
pub fn apply_v2_fstab_block(
    original_text: &str,
    fs_spec: &str,
    base_opts: &str,
) -> Result<String, LayoutError> {
    if fs_spec.trim().is_empty() {
        return Err(LayoutError::Validation("fstab fs_spec cannot be empty".into()));
    }
    let mut lines = strip_matching_and_reject_conflicts(original_text)?;
    if !lines.is_empty() {
        lines.push(String::new());
    }
    lines.push(FSTAB_BEGIN_MARKER.to_owned());
    for target in PERSISTENT_TARGETS {
        let opts = build_subvol_opts(base_opts, target.subvol);
        debug_assert!(!opts.split(',').any(|o| o == "nofail"));
        lines.push(format!(
            "{fs_spec} {} btrfs {opts} 0 0",
            target.abs_mount_str()
        ));
    }
    lines.push(FSTAB_END_MARKER.to_owned());
    let mut rendered = lines.join("\n");
    rendered.push('\n');
    Ok(rendered)
}

/// Strips the managed V2 block cleanly for `blaze-layout revert`.
pub fn remove_v2_fstab_block(original_text: &str) -> String {
    let mut lines = Vec::new();
    let mut in_managed = false;
    for raw in original_text.lines() {
        let trimmed = raw.trim();
        if trimmed == FSTAB_BEGIN_MARKER {
            in_managed = true;
            continue;
        }
        if trimmed == FSTAB_END_MARKER {
            in_managed = false;
            continue;
        }
        if !in_managed {
            lines.push(raw.to_owned());
        }
    }
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    if lines.is_empty() {
        String::new()
    } else {
        let mut rendered = lines.join("\n");
        rendered.push('\n');
        rendered
    }
}

/// Verifies that `<fstab>` contains all 5 persistent mountpoints on `btrfs` without `nofail`.
pub fn verify_fstab_v2_clean(fstab_text: &str) -> Result<(), LayoutError> {
    let mut seen = Vec::new();
    for raw in fstab_text.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = trimmed.split_whitespace().collect();
        if cols.len() < 4 {
            continue;
        }
        let mnt = cols[1].trim_end_matches('/');
        if let Some(target) = PERSISTENT_TARGETS.iter().find(|t| t.abs_mount_str() == mnt) {
            if cols[2] != "btrfs" {
                return Err(LayoutError::ConflictingFstabEntry {
                    mount_point: mnt.to_owned(),
                    reason: format!("expected btrfs fstype, found {}", cols[2]),
                });
            }
            let opts: Vec<&str> = cols[3].split(',').map(str::trim).collect();
            if opts.iter().any(|&o| o == "nofail") {
                return Err(LayoutError::ConflictingFstabEntry {
                    mount_point: mnt.to_owned(),
                    reason: "nofail is forbidden on persistent state subvolumes".into(),
                });
            }
            if !opts.iter().any(|&o| o == format!("subvol={}", target.subvol)) {
                return Err(LayoutError::ConflictingFstabEntry {
                    mount_point: mnt.to_owned(),
                    reason: format!("missing subvol={}", target.subvol),
                });
            }
            seen.push(target.abs_mount_str());
        }
    }
    for target in PERSISTENT_TARGETS {
        if !seen.iter().any(|m| *m == target.abs_mount_str()) {
            return Err(LayoutError::ConflictingFstabEntry {
                mount_point: target.abs_mount_str(),
                reason: "missing layout v2 mount entry in /etc/fstab".into(),
            });
        }
    }
    Ok(())
}

/// Atomically writes `/etc/fstab` under `target_root` with mode `0644`, syncing file + parent dir.
pub fn write_fstab_atomic(target_root: &Path, content: &str) -> Result<(), LayoutError> {
    let etc_dir = target_root.join("etc");
    fs::create_dir_all(&etc_dir)?;
    let fstab_path = etc_dir.join("fstab");

    let mut tmp = NamedTempFile::new_in(&etc_dir)?;
    tmp.write_all(content.as_bytes())?;
    fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o644))?;
    tmp.as_file().sync_all()?;
    tmp.persist(&fstab_path).map_err(|e| LayoutError::Io(e.error))?;

    let dir = OpenOptions::new().read(true).open(&etc_dir)?;
    dir.sync_all()?;
    let _: Result<File, _> = File::open(&fstab_path);

    if target_root == Path::new("/") && Path::new("/usr/sbin/restorecon").is_file() {
        let _ = Command::new("/usr/sbin/restorecon")
            .args(["-F", "/etc/fstab"])
            .output();
    }
    Ok(())
}
