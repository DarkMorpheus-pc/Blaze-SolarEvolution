use std::fs;
use std::process::Command;

use tempfile::TempDir;

#[test]
fn cli_boundary_compat_and_non_btrfs_graceful_handling() {
    let bin = env!("CARGO_BIN_EXE_blaze-layout");
    let root = TempDir::new().unwrap();

    // Missing subcommand -> exit 2
    let out = Command::new(bin).output().unwrap();
    assert_eq!(out.status.code(), Some(2));

    // boundary --json -> exit 0 with explicit included/excluded disclosure
    let out = Command::new(bin).args(["--json", "boundary"]).output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("/etc/flatpak"));
    assert!(stdout.contains("/var/lib/flatpak"));
    assert!(stdout.contains("/var/lib/blaze"));

    // status on non-btrfs target-root -> exit 0, btrfs_supported=false, auto_rollback_supported=false
    let out = Command::new(bin)
        .args(["--target-root"])
        .arg(root.path())
        .args(["--json", "status"])
        .output()
        .unwrap();
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let status_out = String::from_utf8_lossy(&out.stdout);
    assert!(status_out.contains("\"btrfs_supported\": false"));
    assert!(status_out.contains("\"auto_rollback_supported\": false"));

    // migrate --context postinstall on non-btrfs -> graceful exit 0 (skipped_unsupported_fs)
    let out = Command::new(bin)
        .args(["--target-root"])
        .arg(root.path())
        .args(["--json", "migrate", "--context", "postinstall"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("skipped_unsupported_fs"));
    assert!(!root.path().join("etc/blazeos/layout_version").exists());

    // strict preflight on non-btrfs -> exit 3 (EXIT_UNSUPPORTED_FS)
    let out = Command::new(bin)
        .args(["--target-root"])
        .arg(root.path())
        .args(["preflight", "--strict-fs"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));

    // check-compat with conflicting storage.conf vs btrfs storage -> exit 4
    fs::create_dir_all(root.path().join("var/lib/containers/storage/overlay")).unwrap();
    fs::create_dir_all(root.path().join("etc/containers")).unwrap();
    fs::write(
        root.path().join("etc/containers/storage.conf"),
        "[storage]\ndriver = \"btrfs\"\n",
    )
    .unwrap();
    let out = Command::new(bin)
        .args(["--target-root"])
        .arg(root.path())
        .args(["--json", "check-compat"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(4));
}
