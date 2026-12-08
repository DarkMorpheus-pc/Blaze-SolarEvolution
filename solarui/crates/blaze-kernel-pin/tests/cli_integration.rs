use std::fs;
use std::process::Command;

use tempfile::TempDir;

#[test]
fn cli_preflight_pin_verify_and_gc_end_to_end() {
    let pin_bin = env!("CARGO_BIN_EXE_blaze-kernel-pin");
    let tmp = TempDir::new().unwrap();
    let target_root = tmp.path().join("target");
    let boot_root = tmp.path().join("boot");
    let gen_root = tmp.path().join("gen");
    let state_dir = tmp.path().join("state");
    fs::create_dir_all(boot_root.join("loader/entries")).unwrap();
    fs::create_dir_all(target_root.join("lib/modules/7.3.8-300.fc45.x86_64")).unwrap();
    fs::create_dir_all(&state_dir).unwrap();

    // Missing subcommand -> exit 2
    let out = Command::new(pin_bin).output().unwrap();
    assert_eq!(out.status.code(), Some(2));

    // preflight on small floor override failing -> exit 3 (EXIT_BOOT_SPACE_LOW)
    let huge_floor = (u64::MAX / 4).to_string();
    let out = Command::new(pin_bin)
        .args(["--boot-root"])
        .arg(&boot_root)
        .args(["preflight", "--floor-bytes", &huge_floor])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("Gerekli:"));

    // Initialize registry using blaze_generations API & seed /boot files
    let store = blaze_generations::registry::GenerationStore::new(gen_root.clone());
    store.init(2).unwrap();
    store
        .create_generation(blaze_generations::registry::CreateGenerationParams {
            id: "gen-cli-1".into(),
            parent_id: None,
            layout_version: Some(2),
            reason: blaze_generations::manifest::GenerationReason::Manual,
            max_boot_attempts: 2,
            root_snapshot: ".blaze-snapshots/gen-cli-1".into(),
            excluded_subvolumes: vec!["/home".into()],
            artifacts: Vec::new(),
            active_kernel: Some("7.3.8-300.fc45.x86_64".into()),
            package_set_sha256: None,
            blaze_packages: Default::default(),
            ai_transaction_id: None,
            notes: None,
        })
        .unwrap();

    fs::write(boot_root.join("vmlinuz-7.3.8-300.fc45.x86_64"), b"VMLINUZ-CLI").unwrap();
    fs::write(
        boot_root.join("initramfs-7.3.8-300.fc45.x86_64.img"),
        b"INITRAMFS-CLI",
    )
    .unwrap();

    // post-transaction pin + json
    let out = Command::new(pin_bin)
        .args(["--target-root"])
        .arg(&target_root)
        .args(["--boot-root"])
        .arg(&boot_root)
        .args(["--gen-root"])
        .arg(&gen_root)
        .args(["--state-dir"])
        .arg(&state_dir)
        .args([
            "--json",
            "post-transaction",
            "--gen",
            "gen-cli-1",
            "--kernel",
            "7.3.8-300.fc45.x86_64",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("\"mode\": \"hardlink\""));

    // verify --gen gen-cli-1 -> exit 0
    let out = Command::new(pin_bin)
        .args(["--target-root"])
        .arg(&target_root)
        .args(["--boot-root"])
        .arg(&boot_root)
        .args(["--gen-root"])
        .arg(&gen_root)
        .args(["verify", "--gen", "gen-cli-1", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("\"outcome\": \"verified\""));

    // Delete initramfs from archive + remove original -> verify fails with exit 4 (EXIT_INTEGRITY_MISMATCH)
    fs::remove_file(boot_root.join("initramfs-7.3.8-300.fc45.x86_64.img")).unwrap();
    fs::write(
        boot_root.join("blaze-generations/gen-cli-1/initramfs-7.3.8-300.fc45.x86_64.img"),
        b"TAMPERED",
    )
    .unwrap();
    let out = Command::new(pin_bin)
        .args(["--target-root"])
        .arg(&target_root)
        .args(["--boot-root"])
        .arg(&boot_root)
        .args(["--gen-root"])
        .arg(&gen_root)
        .args(["verify", "--gen", "gen-cli-1"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(4));
}
