//! `/proc/self/mountinfo` parser and Btrfs subvolume mount classification.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::LayoutError;
use crate::targets::TargetSpec;

/// Parsed entry from `/proc/self/mountinfo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MountInfoEntry {
    pub mount_id: u64,
    pub parent_id: u64,
    pub major_minor: String,
    pub root: String,
    pub mount_point: String,
    pub mount_opts: String,
    pub fstype: String,
    pub mount_source: String,
    pub super_opts: String,
}

/// Classification of one target persistent mountpoint under `target_root`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum TargetMountStatus {
    MountedExpectedSubvol {
        subvol: String,
        mount_point: String,
        mount_source: String,
    },
    UnmountedOnRoot {
        mount_point: String,
    },
    UnexpectedMount {
        mount_point: String,
        fstype: String,
        root: String,
        mount_source: String,
    },
}

/// Decodes kernel mountinfo octal escapes (`\040`, `\011`, `\012`, `\134`).
pub fn unescape_mountinfo(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() {
            let d1 = bytes[i + 1];
            let d2 = bytes[i + 2];
            let d3 = bytes[i + 3];
            if (b'0'..=b'3').contains(&d1)
                && (b'0'..=b'7').contains(&d2)
                && (b'0'..=b'7').contains(&d3)
            {
                let val = ((d1 - b'0') << 6) | ((d2 - b'0') << 3) | (d3 - b'0');
                out.push(val);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Parses `/proc/self/mountinfo` contents into structured entries.
pub fn parse_mountinfo(contents: &str) -> Result<Vec<MountInfoEntry>, LayoutError> {
    let mut entries = Vec::new();
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((left, right)) = trimmed.split_once(" - ") else {
            return Err(LayoutError::Validation(format!(
                "malformed mountinfo line (missing separator): {trimmed}"
            )));
        };
        let left_fields: Vec<&str> = left.split_whitespace().collect();
        if left_fields.len() < 6 {
            return Err(LayoutError::Validation(format!(
                "malformed mountinfo pre-separator fields: {trimmed}"
            )));
        }
        let right_fields: Vec<&str> = right.split_whitespace().collect();
        if right_fields.len() < 3 {
            return Err(LayoutError::Validation(format!(
                "malformed mountinfo post-separator fields: {trimmed}"
            )));
        }
        let mount_id = left_fields[0]
            .parse()
            .map_err(|e| LayoutError::Validation(format!("invalid mount_id: {e}")))?;
        let parent_id = left_fields[1]
            .parse()
            .map_err(|e| LayoutError::Validation(format!("invalid parent_id: {e}")))?;

        entries.push(MountInfoEntry {
            mount_id,
            parent_id,
            major_minor: left_fields[2].to_owned(),
            root: unescape_mountinfo(left_fields[3]),
            mount_point: unescape_mountinfo(left_fields[4]),
            mount_opts: left_fields[5].to_owned(),
            fstype: right_fields[0].to_owned(),
            mount_source: unescape_mountinfo(right_fields[1]),
            super_opts: right_fields[2].to_owned(),
        });
    }
    Ok(entries)
}

/// Reads and parses `/proc/self/mountinfo`.
pub fn read_system_mountinfo() -> Result<Vec<MountInfoEntry>, LayoutError> {
    let content = fs::read_to_string("/proc/self/mountinfo")?;
    parse_mountinfo(&content)
}

fn normalize_mount_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if raw == "/" {
        "/".to_owned()
    } else {
        raw.trim_end_matches('/').to_owned()
    }
}

/// Finds the last (most recent stacked) mount entry matching `mount_point`.
pub fn find_mount<'a>(
    entries: &'a [MountInfoEntry],
    mount_point: &Path,
) -> Option<&'a MountInfoEntry> {
    let needle = normalize_mount_path(mount_point);
    entries.iter().rfind(|e| e.mount_point == needle)
}

/// Resolves the mount entry containing `target_root`, walking up ancestors if
/// `target_root` is a plain subdirectory (for example in host temp-dir tests).
pub fn find_covering_mount<'a>(
    entries: &'a [MountInfoEntry],
    target_root: &Path,
) -> Option<&'a MountInfoEntry> {
    let mut cur = Some(target_root);
    while let Some(path) = cur {
        if let Some(m) = find_mount(entries, path) {
            return Some(m);
        }
        cur = path.parent();
    }
    None
}

/// Extracts the active subvolume name from a root Btrfs mount entry (rejecting top-level `/`).
pub fn extract_named_root_subvol(entry: &MountInfoEntry) -> Result<String, LayoutError> {
    if entry.fstype != "btrfs" {
        return Err(LayoutError::UnsupportedFilesystem(entry.fstype.clone()));
    }
    let clean = entry.root.trim_start_matches('/').trim_end_matches('/');
    if clean.is_empty() {
        return Err(LayoutError::Validation(
            "root filesystem is mounted directly at Btrfs top-level '/'; named root subvolume (e.g. 'root') required"
                .into(),
        ));
    }
    Ok(clean.to_owned())
}

/// Classifies one persistent target mountpoint under `target_root`.
pub fn classify_target_mount(
    entries: &[MountInfoEntry],
    target_root: &Path,
    spec: &TargetSpec,
    expected_btrfs_source: Option<&str>,
) -> TargetMountStatus {
    let target_path = spec.mount_path(target_root);
    let target_str = normalize_mount_path(&target_path);

    let Some(entry) = find_mount(entries, &target_path) else {
        return TargetMountStatus::UnmountedOnRoot {
            mount_point: target_str,
        };
    };

    let clean_subvol = entry.root.trim_start_matches('/').trim_end_matches('/');
    let same_fs = expected_btrfs_source.map_or(true, |expected| {
        normalize_source(&entry.mount_source) == normalize_source(expected)
    });

    if entry.fstype == "btrfs" && clean_subvol == spec.subvol && same_fs {
        TargetMountStatus::MountedExpectedSubvol {
            subvol: clean_subvol.to_owned(),
            mount_point: target_str,
            mount_source: entry.mount_source.clone(),
        }
    } else {
        TargetMountStatus::UnexpectedMount {
            mount_point: target_str,
            fstype: entry.fstype.clone(),
            root: entry.root.clone(),
            mount_source: entry.mount_source.clone(),
        }
    }
}

fn normalize_source(src: &str) -> &str {
    src.split('[').next().unwrap_or(src).trim()
}

/// Returns any active mountpoints strictly inside `mount_point` (e.g. container overlay mounts).
pub fn find_descendant_mounts(entries: &[MountInfoEntry], mount_point: &Path) -> Vec<String> {
    let base = normalize_mount_path(mount_point);
    let prefix = if base == "/" {
        "/".to_owned()
    } else {
        format!("{base}/")
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for entry in entries {
        if entry.mount_point.starts_with(&prefix) && seen.insert(entry.mount_point.clone()) {
            out.push(entry.mount_point.clone());
        }
    }
    out
}
