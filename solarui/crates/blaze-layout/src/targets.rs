//! Canonical target subvolumes and root rollback boundary metadata (`layout_version = 2`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Legacy root-combined storage layout version.
pub const LEGACY_LAYOUT_VERSION: u32 = 1;

/// Split persistent-subvolume storage layout version.
pub const TARGET_LAYOUT_VERSION: u32 = 2;

/// Descriptor for one persistent Btrfs subvolume separated from `@root`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct TargetSpec {
    pub subvol: &'static str,
    pub rel_mount: &'static str,
    pub enforce_root_mode: Option<u32>,
}

impl TargetSpec {
    /// Returns the absolute mount path (with leading slash, e.g. `/var/log`).
    pub fn abs_mount_str(&self) -> String {
        format!("/{}", self.rel_mount)
    }

    /// Resolves the mountpoint path under `target_root`.
    pub fn mount_path(&self, target_root: &Path) -> PathBuf {
        target_root.join(self.rel_mount)
    }
}

/// The five persistent subvolumes separated from `@root` in layout v2.
pub const PERSISTENT_TARGETS: [TargetSpec; 5] = [
    TargetSpec {
        subvol: "var-log",
        rel_mount: "var/log",
        enforce_root_mode: None,
    },
    TargetSpec {
        subvol: "var-lib-blaze",
        rel_mount: "var/lib/blaze",
        // Keep world-traversable so unprivileged SDDM greeter can read /var/lib/blaze/sddm/*.
        enforce_root_mode: Some(0o755),
    },
    TargetSpec {
        subvol: "var-lib-flatpak",
        rel_mount: "var/lib/flatpak",
        enforce_root_mode: None,
    },
    TargetSpec {
        subvol: "var-lib-containers",
        rel_mount: "var/lib/containers",
        enforce_root_mode: None,
    },
    TargetSpec {
        subvol: "var-lib-libvirt",
        rel_mount: "var/lib/libvirt",
        enforce_root_mode: None,
    },
];

/// Clear disclosure of which filesystem trees roll back vs. persist across system rollbacks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RollbackBoundaryReport {
    pub target_layout_version: u32,
    pub included_in_root_rollback: Vec<String>,
    pub excluded_persistent_paths: Vec<String>,
    pub notes: Vec<String>,
}

/// Builds the canonical rollback boundary report for UI and CLI inspection.
pub fn rollback_boundary_report() -> RollbackBoundaryReport {
    RollbackBoundaryReport {
        target_layout_version: TARGET_LAYOUT_VERSION,
        included_in_root_rollback: vec![
            "/".into(),
            "/usr".into(),
            "/etc".into(),
            "/etc/flatpak".into(),
            "/etc/containers".into(),
            "/etc/libvirt".into(),
        ],
        excluded_persistent_paths: vec![
            "/home".into(),
            "/var/log".into(),
            "/var/lib/blaze".into(),
            "/var/lib/flatpak".into(),
            "/var/lib/containers".into(),
            "/var/lib/libvirt".into(),
        ],
        notes: vec![
            "OS packages and system configuration (/etc/*) roll back with the active root snapshot.".into(),
            "User files (/home), logs (/var/log), generation ledgers (/var/lib/blaze), Flatpak apps/runtimes, Podman containers/volumes, and Libvirt VM disks persist across rollbacks.".into(),
            "Auto-rollback requires Btrfs layout_version=2; non-Btrfs roots leave automatic rollback disabled.".into(),
        ],
    }
}
