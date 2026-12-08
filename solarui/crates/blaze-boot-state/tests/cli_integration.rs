//! CLI integration tests for `blaze-bootctl`.

use std::fs;
use std::process::Command;

use tempfile::TempDir;

#[test]
fn cli_status_and_non_btrfs_txn_begin_and_euid_guard() {
    let bin = env!("CARGO_BIN_EXE_blaze-bootctl");
    let tmp = TempDir::new().unwrap();
    let target = tmp.path().join("target");
    let boot = target.join("boot");
    fs::create_dir_all(boot.join("grub2")).unwrap();
    fs::create_dir_all(target.join("var/lib/blaze")).unwrap();

    let st_out = Command::new(bin)
        .args([
            "--target-root",
            target.to_str().unwrap(),
            "--boot-root",
            boot.to_str().unwrap(),
            "--json",
            "status",
        ])
        .output()
        .unwrap();
    assert!(
        st_out.status.success(),
        "status failed: {}",
        String::from_utf8_lossy(&st_out.stderr)
    );
    let parsed: serde_json::Value = serde_json::from_slice(&st_out.stdout).unwrap();
    assert_eq!(parsed["btrfs_supported"], false);
    assert_eq!(parsed["layout_version"], 1);

    // Without --strict-btrfs, non-Btrfs target skips gracefully (exit 0)
    let skip_out = Command::new(bin)
        .args([
            "--target-root",
            target.to_str().unwrap(),
            "--boot-root",
            boot.to_str().unwrap(),
            "--json",
            "txn-begin",
        ])
        .output()
        .unwrap();
    assert!(skip_out.status.success());
    let skip_json: serde_json::Value = serde_json::from_slice(&skip_out.stdout).unwrap();
    assert_eq!(skip_json["outcome"], "skipped_unsupported_fs");

    // Live root mutation without euid 0 returns exit 77 (unless running as root)
    if unsafe { libc::geteuid() } != 0 {
        let denied = Command::new(bin).arg("sync-boot-entries").output().unwrap();
        assert_eq!(denied.status.code(), Some(77));
    }
}
