//! BlazeOS Sprint 1 Stage 2 persistent state layout library (`blaze_layout`).

pub mod compat;
pub mod engine;
pub mod error;
pub mod fstab;
pub mod immutable;
pub mod mountinfo;
pub mod space;
pub mod targets;
pub mod verify;

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::{symlink, PermissionsExt};
    use std::path::Path;

    use tempfile::TempDir;

    use crate::compat::{check_persistent_compat, CompatSeverity};
    use crate::engine::ensure_mutate_allowed_for_euid;
    use crate::error::LayoutError;
    use crate::fstab::{
        apply_v2_fstab_block, build_subvol_opts, extract_root_spec_and_opts,
        remove_v2_fstab_block, verify_fstab_v2_clean,
    };
    use crate::immutable::{read_layout_version, write_layout_version};
    use crate::mountinfo::{
        classify_target_mount, extract_named_root_subvol, find_descendant_mounts, parse_mountinfo,
        TargetMountStatus,
    };
    use crate::space::{
        evaluate_space_budget, BtrfsSpaceSnapshot, ChunkGroupStats, DEFAULT_MIN_DATA_HEADROOM_BYTES,
        DEFAULT_MIN_METADATA_FREE_BYTES,
    };
    use crate::targets::{rollback_boundary_report, PERSISTENT_TARGETS};
    use crate::verify::verify_tree_parity;

    #[test]
    fn mountinfo_parses_escapes_subvols_and_descendants() {
        let sample = "\
32 1 0:38 /root / rw,relatime shared:1 - btrfs /dev/nvme0n1p4 rw,seclabel,compress=zstd:1,subvolid=257,subvol=/root
45 32 0:38 /var-log /var/log rw,relatime shared:18 - btrfs /dev/nvme0n1p4 rw,compress=zstd:1,subvol=/var-log
46 32 0:42 / /var/lib/containers/storage/overlay rw,relatime - overlay overlay rw
47 32 0:50 / /mnt/My\\040Drive rw,relatime - ext4 /dev/sda1 rw
";
        let entries = parse_mountinfo(sample).unwrap();
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[3].mount_point, "/mnt/My Drive");

        let root_subvol = extract_named_root_subvol(&entries[0]).unwrap();
        assert_eq!(root_subvol, "root");

        // Top-level Btrfs '/' without named subvolume must be rejected
        let top_sample =
            "32 1 0:38 / / rw,relatime - btrfs /dev/vda1 rw,subvolid=5,subvol=/\n";
        let top_entries = parse_mountinfo(top_sample).unwrap();
        assert!(matches!(
            extract_named_root_subvol(&top_entries[0]),
            Err(LayoutError::Validation(_))
        ));

        let var_log = classify_target_mount(
            &entries,
            Path::new("/"),
            &PERSISTENT_TARGETS[0],
            Some("/dev/nvme0n1p4"),
        );
        assert!(matches!(
            var_log,
            TargetMountStatus::MountedExpectedSubvol { .. }
        ));

        let var_lib_containers = classify_target_mount(
            &entries,
            Path::new("/"),
            &PERSISTENT_TARGETS[3],
            Some("/dev/nvme0n1p4"),
        );
        assert!(matches!(
            var_lib_containers,
            TargetMountStatus::UnmountedOnRoot { .. }
        ));

        let descendants = find_descendant_mounts(&entries, Path::new("/var/lib/containers"));
        assert_eq!(descendants, vec!["/var/lib/containers/storage/overlay"]);

        // Foreign mount directly on /var/log must be flagged UnexpectedMount
        let foreign = "48 32 8:5 / /var/log rw - ext4 /dev/sda5 rw\n";
        let f_entries = parse_mountinfo(foreign).unwrap();
        let f_class = classify_target_mount(
            &f_entries,
            Path::new("/"),
            &PERSISTENT_TARGETS[0],
            Some("/dev/nvme0n1p4"),
        );
        assert!(matches!(f_class, TargetMountStatus::UnexpectedMount { .. }));
    }

    #[test]
    fn btrfs_space_budget_rejects_exhausted_metadata_and_low_data() {
        let gib = 1024u64 * 1024 * 1024;
        let mib = 1024u64 * 1024;

        // Ample 20 GiB data free, but unallocated space is 0 and metadata free is 100 MiB < 256 MiB!
        let snap_meta_low = BtrfsSpaceSnapshot {
            fsuuid: "uuid-test".into(),
            statvfs_bavail_bytes: 20 * gib,
            raw_device_bytes: 40 * gib,
            global_rsv_size: 256 * mib,
            data: ChunkGroupStats {
                total_bytes: 36 * gib,
                bytes_used: 16 * gib,
                bytes_reserved: 0,
                bytes_pinned: 0,
                disk_total: 36 * gib,
            },
            metadata: ChunkGroupStats {
                total_bytes: 2 * gib,
                bytes_used: 1684 * mib,
                bytes_reserved: 0,
                bytes_pinned: 0,
                disk_total: 4 * gib, // DUP factor 2
            },
            system: ChunkGroupStats {
                total_bytes: 8 * mib,
                bytes_used: 1 * mib,
                bytes_reserved: 0,
                bytes_pinned: 0,
                disk_total: 16 * mib,
            },
        };
        let err = evaluate_space_budget(
            &snap_meta_low,
            100 * mib,
            DEFAULT_MIN_DATA_HEADROOM_BYTES,
            DEFAULT_MIN_METADATA_FREE_BYTES,
        )
        .unwrap_err();
        assert!(matches!(err, LayoutError::InsufficientSpace(_)));

        // Healthy unallocated pool (20 GiB) easily covers metadata expansion + 5 GiB + 2 GiB source
        let snap_ok = BtrfsSpaceSnapshot {
            raw_device_bytes: 60 * gib,
            ..snap_meta_low
        };
        let rep = evaluate_space_budget(
            &snap_ok,
            2 * gib,
            DEFAULT_MIN_DATA_HEADROOM_BYTES,
            DEFAULT_MIN_METADATA_FREE_BYTES,
        )
        .unwrap();
        assert!(rep.sufficient);

        // If source tree is 16 GiB, effective data 20 GiB < 5 GiB + 16 GiB = 21 GiB -> rejected
        let err = evaluate_space_budget(
            &snap_ok,
            16 * gib,
            DEFAULT_MIN_DATA_HEADROOM_BYTES,
            DEFAULT_MIN_METADATA_FREE_BYTES,
        )
        .unwrap_err();
        assert!(matches!(err, LayoutError::InsufficientSpace(_)));
    }

    #[test]
    fn fstab_rewriter_preserves_uuid_strips_nofail_is_idempotent_and_rejects_conflicts() {
        let orig = "\
# Header comment
UUID=abc-123 / btrfs subvol=root,compress=zstd:1,nofail 0 0
UUID=boot-1 /boot ext4 defaults 1 2
UUID=abc-123 /home btrfs subvol=home,compress=zstd:1 0 0
";
        let (spec, opts) = extract_root_spec_and_opts(orig);
        assert_eq!(spec.as_deref(), Some("UUID=abc-123"));
        assert!(opts.as_deref().unwrap().contains("compress=zstd:1"));
        assert!(!build_subvol_opts("subvol=root,nofail,ro", "var-log").contains("nofail"));

        let v2 = apply_v2_fstab_block(orig, spec.as_deref().unwrap(), opts.as_deref().unwrap()).unwrap();
        assert!(!v2.contains("subvol=var-log,nofail"));
        assert!(v2.contains("UUID=abc-123 /var/log btrfs subvol=var-log,compress=zstd:1 0 0"));
        verify_fstab_v2_clean(&v2).unwrap();

        // Idempotent second pass produces identical text
        let v2_again = apply_v2_fstab_block(&v2, "UUID=abc-123", "subvol=root,compress=zstd:1").unwrap();
        assert_eq!(v2, v2_again);

        // Revert restores original lines cleanly
        let reverted = remove_v2_fstab_block(&v2);
        assert_eq!(reverted.trim(), orig.trim());

        // Unmanaged conflicting mount on /var/log must fail
        let conflict = format!("{orig}UUID=other /var/log ext4 defaults 0 2\n");
        let err = apply_v2_fstab_block(&conflict, "UUID=abc-123", "compress=zstd:1").unwrap_err();
        assert!(matches!(err, LayoutError::ConflictingFstabEntry { .. }));
    }

    #[test]
    fn verify_tree_parity_catches_corruption_mode_and_symlink_drift() {
        let src = TempDir::new().unwrap();
        let dst = TempDir::new().unwrap();

        fs::create_dir_all(src.path().join("sub")).unwrap();
        fs::create_dir_all(dst.path().join("sub")).unwrap();
        fs::write(src.path().join("sub/data.txt"), b"hello blazeos\n").unwrap();
        fs::write(dst.path().join("sub/data.txt"), b"hello blazeos\n").unwrap();
        symlink("sub/data.txt", src.path().join("latest")).unwrap();
        symlink("sub/data.txt", dst.path().join("latest")).unwrap();

        let stats = verify_tree_parity(src.path(), dst.path(), true).unwrap();
        assert_eq!(stats.regular_file_count, 1);
        assert_eq!(stats.full_hashed_files, 1);

        // Byte tamper with identical length triggers SHA-256 failure
        fs::write(dst.path().join("sub/data.txt"), b"HELLO blazeos\n").unwrap();
        let err = verify_tree_parity(src.path(), dst.path(), true).unwrap_err();
        assert!(matches!(err, LayoutError::VerificationFailed { .. }));

        // Restore byte, mismatch symlink target -> triggers failure
        fs::write(dst.path().join("sub/data.txt"), b"hello blazeos\n").unwrap();
        fs::remove_file(dst.path().join("latest")).unwrap();
        symlink("other.txt", dst.path().join("latest")).unwrap();
        let err = verify_tree_parity(src.path(), dst.path(), true).unwrap_err();
        assert!(matches!(err, LayoutError::VerificationFailed { .. }));

        // Restore symlink, mismatch mode on child -> fails
        fs::remove_file(dst.path().join("latest")).unwrap();
        symlink("sub/data.txt", dst.path().join("latest")).unwrap();
        fs::set_permissions(dst.path().join("sub/data.txt"), fs::Permissions::from_mode(0o600)).unwrap();
        fs::set_permissions(src.path().join("sub/data.txt"), fs::Permissions::from_mode(0o644)).unwrap();
        let err = verify_tree_parity(src.path(), dst.path(), true).unwrap_err();
        assert!(matches!(err, LayoutError::VerificationFailed { .. }));
    }

    #[test]
    fn layout_version_roundtrip_compat_drift_boundary_and_euid_guard() {
        let dir = TempDir::new().unwrap();
        assert_eq!(read_layout_version(dir.path()).unwrap(), None);

        let _ = write_layout_version(dir.path(), 2, true).unwrap();
        assert_eq!(read_layout_version(dir.path()).unwrap(), Some(2));
        let _ = write_layout_version(dir.path(), 1, false).unwrap();
        assert_eq!(read_layout_version(dir.path()).unwrap(), Some(1));

        // Compat drift: storage.conf says overlay while var/lib/containers/storage uses btrfs
        fs::create_dir_all(dir.path().join("var/lib/containers/storage/btrfs")).unwrap();
        fs::create_dir_all(dir.path().join("etc/containers")).unwrap();
        fs::write(
            dir.path().join("etc/containers/storage.conf"),
            "[storage]\ndriver = \"overlay\"\n",
        )
        .unwrap();
        fs::create_dir_all(dir.path().join("var/lib/flatpak/repo")).unwrap();
        fs::write(
            dir.path().join("var/lib/flatpak/repo/config"),
            "[core]\nrepo_version=1\n",
        )
        .unwrap();
        let compat = check_persistent_compat(dir.path()).unwrap();
        assert!(compat.blocking_drift_detected);
        assert!(compat
            .findings
            .iter()
            .any(|f| f.component == "containers" && f.severity == CompatSeverity::BlockingDrift));

        // Boundary report explicitly discloses /etc vs /var/lib split
        let boundary = rollback_boundary_report();
        assert!(boundary
            .included_in_root_rollback
            .iter()
            .any(|p| p == "/etc/containers"));
        assert!(boundary
            .excluded_persistent_paths
            .iter()
            .any(|p| p == "/var/lib/containers"));

        // Non-root caller against live '/' is denied (exit 77)
        assert!(matches!(
            ensure_mutate_allowed_for_euid(Path::new("/"), 1000),
            Err(LayoutError::PermissionDenied(_))
        ));
        ensure_mutate_allowed_for_euid(Path::new("/"), 0).unwrap();
        ensure_mutate_allowed_for_euid(dir.path(), 1000).unwrap();
    }
}
