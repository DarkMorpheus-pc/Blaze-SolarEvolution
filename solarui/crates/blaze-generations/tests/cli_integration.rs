use std::process::Command;
use tempfile::TempDir;

#[test]
fn cli_end_to_end_lifecycle_and_error_exit_codes() {
    let bin = env!("CARGO_BIN_EXE_blaze-gen");
    let root = TempDir::new().unwrap();

    // Missing subcommand -> exit 2
    let out = Command::new(bin).arg("--root").arg(root.path()).output().unwrap();
    assert_eq!(out.status.code(), Some(2));

    // create without required --reason -> exit 2
    let out = Command::new(bin)
        .args(["--root"])
        .arg(root.path())
        .args(["create", "--id", "x", "--snapshot", ".snap/x"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));

    // init --layout-version 2
    let out = Command::new(bin)
        .args(["--root"])
        .arg(root.path())
        .args(["init", "--layout-version", "2"])
        .output()
        .unwrap();
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));

    // create -> transition -> transition -> transition (g1 -> good)
    for id in ["gen-cli-01", "gen-cli-02"] {
        let out = Command::new(bin)
            .env("BLAZE_GEN_ROOT", root.path())
            .args([
                "--json",
                "create",
                "--id",
                id,
                "--reason",
                "manual",
                "--snapshot",
                &format!(".blaze-snapshots/{id}"),
            ])
            .output()
            .unwrap();
        assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));

        for status in ["pending_txn", "trial", "good"] {
            let out = Command::new(bin)
                .env("BLAZE_GEN_ROOT", root.path())
                .args(["transition", id, status])
                .output()
                .unwrap();
            assert!(out.status.success(), "transition {id} {status} failed");
        }
    }

    // list, show, pin, unpin, eligible-rollback, rollback, gc-plan, set-layout-version
    for args in [
        vec!["--json", "list"],
        vec!["--json", "show", "gen-cli-01"],
        vec!["pin", "gen-cli-01"],
        vec!["unpin", "gen-cli-01"],
        vec!["--json", "eligible-rollback"],
        vec!["--json", "rollback", "--from", "gen-cli-02", "--to", "gen-cli-01", "--reason", "cli-test"],
        vec!["--json", "gc-plan", "--keep-good", "4", "--keep-failed", "2"],
        vec!["set-layout-version", "2"],
    ] {
        let out = Command::new(bin)
            .env("BLAZE_GEN_ROOT", root.path())
            .args(&args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "args {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    }

    // Forbidden transition -> exit 1
    let out = Command::new(bin)
        .env("BLAZE_GEN_ROOT", root.path())
        .args(["transition", "gen-cli-01", "trial"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));

    // Invalid status CLI value or trailing arg -> exit 2
    let out = Command::new(bin)
        .env("BLAZE_GEN_ROOT", root.path())
        .args(["transition", "gen-cli-01", "not_a_status"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let out = Command::new(bin)
        .env("BLAZE_GEN_ROOT", root.path())
        .args(["list", "extra-arg"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));

    // verify-events -> exit 0 with expected count (1+3 + 1+3 + pin + unpin + rollback + layout = 12)
    let out = Command::new(bin)
        .env("BLAZE_GEN_ROOT", root.path())
        .args(["--json", "verify-events"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\"verified_events\": 12"), "stdout: {stdout}");
}
