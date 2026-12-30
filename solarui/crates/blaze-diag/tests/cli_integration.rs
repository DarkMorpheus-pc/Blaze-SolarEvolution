//! Integration and deterministic unit tests for `blaze_diag` and `blaze-doctor`.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use blaze_diag::audit::{verify_audit_chain, BackupBuilder};
use blaze_generations::events::GENESIS_HASH;
use blaze_diag::catalog::{explain_rule, list_rules};
use blaze_diag::checks::run_diagnostics;
use blaze_diag::context::{CommandOutput, CommandRunner, DiagContext};
use blaze_diag::error::{
    DoctorError, EXIT_AUDIT_TAMPER_OR_ROLLBACK_ERR, EXIT_FINDINGS_FAIL, EXIT_OK,
    EXIT_USAGE_OR_VALIDATION,
};
use blaze_diag::fix::{apply_fixes, undo_operation};
use blaze_diag::model::{DiagCategory, Lang, Severity};
use blaze_diag::redact_evidence;
use blaze_generations::manifest::{GenerationReason, GenerationStatus};
use blaze_generations::registry::{CreateGenerationParams, GenerationStore};
use blaze_kernel_pin::archive::{pin_generation, PinOptions};
use blaze_layout::immutable::write_layout_version;
use tempfile::TempDir;

struct MockRunner {
    handlers: Vec<(String, i32, String, String)>,
}

impl MockRunner {
    fn new(handlers: Vec<(&str, i32, &str, &str)>) -> Arc<Self> {
        Arc::new(Self {
            handlers: handlers
                .into_iter()
                .map(|(k, c, out, err)| (k.to_owned(), c, out.to_owned(), err.to_owned()))
                .collect(),
        })
    }
}

impl CommandRunner for MockRunner {
    fn run(&self, program: &str, args: &[&str]) -> io::Result<CommandOutput> {
        let key = format!("{program} {}", args.join(" "));
        for (pat, status_code, stdout, stderr) in &self.handlers {
            if key.contains(pat) {
                return Ok(CommandOutput {
                    status_code: *status_code,
                    stdout: stdout.clone(),
                    stderr: stderr.clone(),
                });
            }
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("no mock for `{key}`"),
        ))
    }
}

struct TestRoot {
    tmp: TempDir,
    target_root: std::path::PathBuf,
    boot_root: std::path::PathBuf,
    gen_root: std::path::PathBuf,
    proc_root: std::path::PathBuf,
    user_config_root: std::path::PathBuf,
    user_state_dir: std::path::PathBuf,
}

impl TestRoot {
    fn new_clean() -> Self {
        let tmp = TempDir::new().unwrap();
        let target_root = tmp.path().join("target");
        let boot_root = target_root.join("boot");
        let gen_root = target_root.join("var/lib/blaze/generations");
        let proc_root = tmp.path().join("proc");
        let user_config_root = tmp.path().join("user_cfg");
        let user_state_dir = tmp.path().join("user_state/blazeos");

        fs::create_dir_all(&target_root).unwrap();
        fs::create_dir_all(boot_root.join("loader/entries")).unwrap();
        fs::create_dir_all(boot_root.join("grub2")).unwrap();
        fs::create_dir_all(target_root.join("var/lib/blaze")).unwrap();
        fs::create_dir_all(&proc_root.join("self")).unwrap();
        fs::create_dir_all(&user_config_root).unwrap();
        fs::create_dir_all(&user_state_dir).unwrap();

        // Write clean v2 layout & fstab + matching mountinfo covering canonicalized target_root.
        let canon_target = fs::canonicalize(&target_root).unwrap();
        let mount_path_str = canon_target.to_string_lossy().into_owned();
        let mut mountinfo = format!(
            "100 1 0:40 /root {mount_path_str} rw,relatime - btrfs /dev/vda2 rw,subvol=/root\n"
        );
        let mut fstab = String::from("UUID=1111-2222 / btrfs subvol=root,compress=zstd:1 0 0\n");
        for (idx, (mnt, sv)) in [
            ("/var/log", "var-log"),
            ("/var/lib/blaze", "var-lib-blaze"),
            ("/var/lib/flatpak", "var-lib-flatpak"),
            ("/var/lib/containers", "var-lib-containers"),
            ("/var/lib/libvirt", "var-lib-libvirt"),
        ]
        .into_iter()
        .enumerate()
        {
            fs::create_dir_all(target_root.join(mnt.trim_start_matches('/'))).unwrap();
            let mp = format!("{mount_path_str}{mnt}");
            mountinfo.push_str(&format!(
                "{} 100 0:40 /{sv} {mp} rw,relatime - btrfs /dev/vda2 rw,subvol=/{sv}\n",
                101 + idx
            ));
            fstab.push_str(&format!(
                "UUID=1111-2222 {mnt} btrfs subvol={sv},compress=zstd:1 0 0\n"
            ));
        }
        fs::create_dir_all(target_root.join("etc")).unwrap();
        fs::write(target_root.join("etc/fstab"), fstab).unwrap();
        fs::write(target_root.join("etc/machine-id"), "0123456789abcdef0123456789abcdef\n").unwrap();
        write_layout_version(&target_root, 2, false).unwrap();

        fs::write(proc_root.join("self/mountinfo"), mountinfo).unwrap();
        fs::write(proc_root.join("uptime"), "500.00 100.00\n").unwrap();
        fs::create_dir_all(proc_root.join("sys/kernel")).unwrap();
        fs::write(proc_root.join("sys/kernel/osrelease"), "7.3.8-300.fc45.x86_64\n").unwrap();

        // Seed 1 GOOD generation + pinned kernel & BLS entry.
        let store = GenerationStore::new(gen_root.clone());
        store.init(2).unwrap();
        fs::create_dir_all(target_root.join(".blaze-snapshots/gen-0001")).unwrap();
        let kver = "7.3.8-300.fc45.x86_64";
        let mod_dir = target_root.join(format!("lib/modules/{kver}"));
        fs::create_dir_all(&mod_dir).unwrap();
        fs::write(mod_dir.join("vmlinuz"), b"CLEAN-VMLINUZ-PAYLOAD").unwrap();
        fs::write(boot_root.join(format!("vmlinuz-{kver}")), b"CLEAN-VMLINUZ-PAYLOAD").unwrap();
        fs::write(
            boot_root.join(format!("initramfs-{kver}.img")),
            b"CLEAN-INITRD-PAYLOAD",
        )
        .unwrap();
        fs::write(
            boot_root.join(format!("loader/entries/0123456789abcdef0123456789abcdef-{kver}.conf")),
            format!(
                "title BlazeOS ({kver})\nversion {kver}\nlinux /boot/vmlinuz-{kver}\ninitrd /boot/initramfs-{kver}.img\noptions root=UUID=1111-2222 rw\n"
            ),
        )
        .unwrap();

        store
            .create_generation(CreateGenerationParams {
                id: "gen-0001".into(),
                parent_id: None,
                layout_version: Some(2),
                reason: GenerationReason::Initial,
                max_boot_attempts: 2,
                root_snapshot: ".blaze-snapshots/gen-0001".into(),
                excluded_subvolumes: vec!["/var/log".into(), "/var/lib/blaze".into()],
                artifacts: Vec::new(),
                active_kernel: None,
                package_set_sha256: None,
                blaze_packages: BTreeMap::new(),
                ai_transaction_id: None,
                notes: None,
            })
            .unwrap();
        store
            .transition("gen-0001", GenerationStatus::PendingTxn, Some("init"))
            .unwrap();
        let pin_opts = PinOptions {
            target_root: target_root.clone(),
            boot_root: boot_root.clone(),
            gen_root: Some(gen_root.clone()),
            state_dir: target_root.join("var/lib/blaze/dracut-state"),
        };
        pin_generation(&pin_opts, "gen-0001", kver, true).unwrap();
        let _ = fs::remove_file(boot_root.join("blaze-generations/.lock"));
        store
            .transition("gen-0001", GenerationStatus::Trial, Some("pinned"))
            .unwrap();
        store
            .transition("gen-0001", GenerationStatus::Good, Some("healthy"))
            .unwrap();

        // Snapshot BLS entry so BLDR-001 is clean.
        fs::write(
            boot_root.join("loader/entries/0123456789abcdef0123456789abcdef-0-blaze-snap-gen-0001.conf"),
            format!(
                "title BlazeOS Snapshot gen-0001\nversion {kver}\nlinux /boot/blaze-generations/gen-0001/vmlinuz-{kver}\ninitrd /boot/blaze-generations/gen-0001/initramfs-{kver}.img\noptions root=UUID=1111-2222 rw\n"
            ),
        )
        .unwrap();

        // Clean per-user session health state with 0700 / 0600 permissions.
        let lg_dir = user_state_dir.join("last_good_config");
        fs::create_dir_all(&lg_dir).unwrap();
        fs::set_permissions(&lg_dir, fs::Permissions::from_mode(0o700)).unwrap();
        let kdl = b"hotkey-overlay {\n    skip-at-startup\n}\n";
        fs::write(lg_dir.join("niri.kdl"), kdl).unwrap();
        fs::set_permissions(lg_dir.join("niri.kdl"), fs::Permissions::from_mode(0o600)).unwrap();
        let meta_json = serde_json::json!({
            "schema_version": 1,
            "promoted_at": "2026-12-08T00:00:00Z",
            "niri_kdl_sha256": solar_common::session_health::sha256_hex(kdl),
            "config_toml_sha256": null,
        });
        fs::write(
            lg_dir.join("metadata.json"),
            serde_json::to_vec_pretty(&meta_json).unwrap(),
        )
        .unwrap();
        fs::set_permissions(lg_dir.join("metadata.json"), fs::Permissions::from_mode(0o600)).unwrap();

        Self {
            tmp,
            target_root,
            boot_root,
            gen_root,
            proc_root,
            user_config_root,
            user_state_dir,
        }
    }

    fn context(&self) -> DiagContext {
        let mut ctx = DiagContext::new(self.target_root.clone(), Lang::En);
        ctx.boot_root = Some(self.boot_root.clone());
        ctx.gen_root = Some(self.gen_root.clone());
        ctx.proc_root = self.proc_root.clone();
        ctx.user_config_root = Some(self.user_config_root.clone());
        ctx.user_state_dir = Some(self.user_state_dir.clone());
        ctx.pci_devices_dir = self.tmp.path().join("no-pci");
        ctx.efivars_dir = self.tmp.path().join("no-efivars");
        ctx
    }
}

#[test]
fn all_8_categories_run_read_only_with_zero_ai() {
    let root = TestRoot::new_clean();
    let ctx = root.context();
    let rep = run_diagnostics(&ctx, None);

    assert!(!rep.ai_used);
    assert_eq!(rep.engine, "blaze-diag-deterministic-v1");
    assert_eq!(rep.categories_checked.len(), 9);
    assert_eq!(rep.findings.len(), 19);
    assert_eq!(
        rep.summary.fail, 0,
        "unexpected failures: {:?}",
        rep.findings
            .iter()
            .filter(|f| f.severity == Severity::Fail)
            .collect::<Vec<_>>()
    );
    // Ensure BOOT-001 never touched or created archive lock in read-only check mode.
    assert!(!root.boot_root.join("blaze-generations/.lock").exists());
}

#[test]
fn gen_001_detects_tampered_chain_and_gen_002_fix_undo_roundtrips() {
    let root = TestRoot::new_clean();
    let ctx = root.context();

    // Plant orphaned active-transaction.json (while registry & bootloader are idle).
    let active_txn = root.target_root.join("var/lib/blaze/active-transaction.json");
    let orig_bytes = br#"{"gen_id":"gen-old"}"#;
    fs::write(&active_txn, orig_bytes).unwrap();

    let rep = run_diagnostics(&ctx, Some(&[DiagCategory::Generations]));
    let g2 = rep.findings.iter().find(|f| f.check_id == "GEN-002").unwrap();
    assert_eq!(g2.severity, Severity::Warn);
    assert!(g2.safe_autofix);

    let fix_rep = apply_fixes(&ctx, Some("GEN-002"), false, false).unwrap();
    assert_eq!(fix_rep.applied.len(), 1);
    let op_id = fix_rep.applied[0].op_id.clone().unwrap();
    assert!(!active_txn.exists());

    // Verify clean now.
    let rep2 = run_diagnostics(&ctx, Some(&[DiagCategory::Generations]));
    assert_eq!(
        rep2.findings.iter().find(|f| f.check_id == "GEN-002").unwrap().severity,
        Severity::Ok
    );

    // Undo and verify restoration.
    let undo_rep = undo_operation(&ctx, &op_id, false).unwrap();
    assert_eq!(undo_rep.check_id, "GEN-002");
    assert_eq!(fs::read(&active_txn).unwrap(), orig_bytes);

    // Corrupt generations/events.jsonl and ensure GEN-001 reports Fail without autofix.
    fs::write(root.gen_root.join("events.jsonl"), "{corrupt-line}\n").unwrap();
    let rep3 = run_diagnostics(&ctx, Some(&[DiagCategory::Generations]));
    let g1 = rep3.findings.iter().find(|f| f.check_id == "GEN-001").unwrap();
    assert_eq!(g1.severity, Severity::Fail);
    assert!(!g1.safe_autofix);
}

#[test]
fn stor_001_rejects_nofail_on_persistent_subvolume() {
    let root = TestRoot::new_clean();
    let fstab_path = root.target_root.join("etc/fstab");
    let orig = fs::read_to_string(&fstab_path).unwrap();
    let broken = orig.replace("subvol=var-log,", "subvol=var-log,nofail,");
    fs::write(&fstab_path, broken).unwrap();

    let ctx = root.context();
    let rep = run_diagnostics(&ctx, Some(&[DiagCategory::Storage]));
    let s1 = rep.findings.iter().find(|f| f.check_id == "STOR-001").unwrap();
    assert_eq!(s1.severity, Severity::Fail);
    assert!(s1.root_cause.as_deref().unwrap().contains("nofail"));
}

#[test]
fn boot_001_detects_tamper_readonly_then_heals_via_fix_and_reverts_via_undo() {
    let root = TestRoot::new_clean();
    let ctx = root.context();
    let kver = "7.3.8-300.fc45.x86_64";
    let pinned_vmlinuz = root
        .boot_root
        .join(format!("blaze-generations/gen-0001/vmlinuz-{kver}"));
    fs::write(&pinned_vmlinuz, b"TAMPERED-BYTES").unwrap();

    // Check is strictly read-only: must NOT repair or create .lock.
    let rep = run_diagnostics(&ctx, Some(&[DiagCategory::Boot]));
    let b1 = rep.findings.iter().find(|f| f.check_id == "BOOT-001").unwrap();
    assert_eq!(b1.severity, Severity::Fail);
    assert!(b1.safe_autofix);
    assert_eq!(fs::read(&pinned_vmlinuz).unwrap(), b"TAMPERED-BYTES");
    assert!(!root.boot_root.join("blaze-generations/.lock").exists());

    // Now heal with `fix BOOT-001` (heals from clean /boot/vmlinuz-<kver> donor).
    let fix_rep = apply_fixes(&ctx, Some("BOOT-001"), false, false).unwrap();
    let op_id = fix_rep.applied[0].op_id.clone().unwrap();
    assert_eq!(fs::read(&pinned_vmlinuz).unwrap(), b"CLEAN-VMLINUZ-PAYLOAD");

    let rep_ok = run_diagnostics(&ctx, Some(&[DiagCategory::Boot]));
    assert_eq!(
        rep_ok.findings.iter().find(|f| f.check_id == "BOOT-001").unwrap().severity,
        Severity::Ok
    );

    // Undo restores exact pre-fix file state cleanly.
    undo_operation(&ctx, &op_id, false).unwrap();
    assert_eq!(fs::read(&pinned_vmlinuz).unwrap(), b"TAMPERED-BYTES");

    // Also test missing pinned vmlinuz is cleaned back up on undo (`existed: false`).
    fs::remove_file(&pinned_vmlinuz).unwrap();
    let fix_missing = apply_fixes(&ctx, Some("BOOT-001"), false, false).unwrap();
    let op_missing = fix_missing.applied[0].op_id.clone().unwrap();
    assert_eq!(fs::read(&pinned_vmlinuz).unwrap(), b"CLEAN-VMLINUZ-PAYLOAD");
    undo_operation(&ctx, &op_missing, false).unwrap();
    assert!(!pinned_vmlinuz.exists());
}

#[test]
fn boot_002_detects_broken_bls_entry() {
    let root = TestRoot::new_clean();
    fs::write(
        root.boot_root.join("loader/entries/broken-kernel.conf"),
        "title Broken\nlinux /boot/vmlinuz-missing\ninitrd /boot/initramfs-missing.img\noptions ro\n",
    )
    .unwrap();

    let ctx = root.context();
    let rep = run_diagnostics(&ctx, Some(&[DiagCategory::Boot]));
    let b2 = rep.findings.iter().find(|f| f.check_id == "BOOT-002").unwrap();
    assert_eq!(b2.severity, Severity::Fail);
}

#[test]
fn drv_001_detects_missing_critical_akmod_and_unenrolled_mok() {
    let root = TestRoot::new_clean();
    fs::create_dir_all(root.target_root.join("usr/src/akmods")).unwrap();
    fs::write(root.target_root.join("usr/src/akmods/failtest-kmod.latest"), "1.0\n").unwrap();
    fs::create_dir_all(root.target_root.join("etc/blazeos/critical-akmods.d")).unwrap();
    fs::write(
        root.target_root.join("etc/blazeos/critical-akmods.d/failtest.conf"),
        "failtest\n",
    )
    .unwrap();

    // Seed SecureBoot enabled + public_key.der + mock mokutil returning not enrolled.
    let efivars = root.tmp.path().join("efivars");
    fs::create_dir_all(&efivars).unwrap();
    fs::write(
        efivars.join("SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c"),
        [6, 0, 0, 0, 1],
    )
    .unwrap();
    fs::create_dir_all(root.target_root.join("etc/pki/akmods/certs")).unwrap();
    fs::write(
        root.target_root.join("etc/pki/akmods/certs/public_key.der"),
        b"DERCERT",
    )
    .unwrap();

    let mut ctx = root.context();
    ctx.efivars_dir = efivars;
    ctx.runner = MockRunner::new(vec![(
        "mokutil --test-key",
        0,
        "public_key.der is not enrolled\n",
        "",
    )]);

    let rep = run_diagnostics(&ctx, Some(&[DiagCategory::Drivers]));
    let d1 = rep.findings.iter().find(|f| f.check_id == "DRV-001").unwrap();
    assert_eq!(d1.severity, Severity::Fail);
    let rc = d1.root_cause.as_deref().unwrap();
    assert!(rc.contains("failtest"));
    assert!(rc.contains("not enrolled"));
}

#[test]
fn bldr_001_fix_and_undo_restore_08_fallback_counting_permissions() {
    let root = TestRoot::new_clean();
    let grub_d = root.target_root.join("etc/grub.d");
    fs::create_dir_all(&grub_d).unwrap();
    fs::write(grub_d.join("09_berp"), "#!/bin/sh\n").unwrap();
    let fb = grub_d.join("08_fallback_counting");
    fs::write(&fb, "#!/bin/sh\nset default=1\n").unwrap();
    fs::set_permissions(&fb, fs::Permissions::from_mode(0o755)).unwrap();

    let ctx = root.context();
    let rep = run_diagnostics(&ctx, Some(&[DiagCategory::Bootloader]));
    let f = rep.findings.iter().find(|f| f.check_id == "BLDR-001").unwrap();
    assert_eq!(f.severity, Severity::Warn);
    assert!(f.safe_autofix);

    let fix_rep = apply_fixes(&ctx, Some("BLDR-001"), false, false).unwrap();
    let op_id = fix_rep.applied[0].op_id.clone().unwrap();
    assert_eq!(fs::metadata(&fb).unwrap().permissions().mode() & 0o777, 0o644);

    undo_operation(&ctx, &op_id, false).unwrap();
    assert_eq!(fs::metadata(&fb).unwrap().permissions().mode() & 0o777, 0o755);
}

#[test]
fn svc_001_mocked_failed_units_and_svc_002_readonly_health_scripts() {
    let root = TestRoot::new_clean();
    let req_dir = root.target_root.join("usr/lib/blaze/health-check/required.d");
    fs::create_dir_all(&req_dir).unwrap();
    let check_script = req_dir.join("10-ok.sh");
    fs::write(&check_script, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&check_script, fs::Permissions::from_mode(0o755)).unwrap();

    let mut ctx = root.context();
    ctx.execute_offline_health_scripts = true;
    ctx.runner = MockRunner::new(vec![(
        "systemctl --failed",
        0,
        "sddm.service loaded failed failed Simple Desktop Display Manager\n",
        "",
    )]);

    // On non-live target_root SVC-001 skips live systemd, while on live simulation check_svc works;
    // verify SVC-002 executed required.d cleanly WITHOUT persisting under /var/lib/blaze/health!
    let rep = run_diagnostics(&ctx, Some(&[DiagCategory::Services]));
    let s2 = rep.findings.iter().find(|f| f.check_id == "SVC-002").unwrap();
    assert_eq!(s2.severity, Severity::Ok);
    assert!(!root.target_root.join("var/lib/blaze/health").exists());

    // Now test SVC-001 critical service failure via MockRunner on live target_root.
    let mut live_ctx = DiagContext::new("/".into(), Lang::En);
    live_ctx.runner = MockRunner::new(vec![(
        "systemctl --failed",
        0,
        "sddm.service loaded failed failed Simple Desktop Display Manager\n",
        "",
    )]);
    let live_rep = run_diagnostics(&live_ctx, Some(&[DiagCategory::Services]));
    let s1 = live_rep.findings.iter().find(|f| f.check_id == "SVC-001").unwrap();
    assert_eq!(s1.severity, Severity::Fail);
}

#[test]
fn pkg_001_rpm_v_and_pkg_002_pkg_003_fix_undo_roundtrips() {
    let root = TestRoot::new_clean();
    fs::create_dir_all(root.target_root.join("usr/lib/sysimage/rpm")).unwrap();

    // PKG-002: create dangling /system-update symlink.
    let sys_update = root.target_root.join("system-update");
    symlink("/nonexistent-offline-dir", &sys_update).unwrap();

    // PKG-003: seed legacy /etc/sddm.conf so blaze-config-migrate step has pending work!
    fs::write(
        root.target_root.join("etc/sddm.conf"),
        "[Theme]\nCurrent=maldives\n",
    )
    .unwrap();

    let mut ctx = root.context();
    ctx.runner = MockRunner::new(vec![
        ("rpm --root", 0, "blaze-recovery-5.05.1-8.fc45.x86_64\n", ""),
        (
            "-V blaze-recovery",
            1,
            "S.5....T.    /usr/bin/blaze-doctor\nS.5....T.  c /etc/dracut.conf.d/99-blaze-bere.conf\n",
            "",
        ),
    ]);

    let rep = run_diagnostics(&ctx, Some(&[DiagCategory::Packages]));
    assert_eq!(
        rep.findings.iter().find(|f| f.check_id == "PKG-001").unwrap().severity,
        Severity::Fail
    );
    assert_eq!(
        rep.findings.iter().find(|f| f.check_id == "PKG-002").unwrap().severity,
        Severity::Warn
    );
    assert_eq!(
        rep.findings.iter().find(|f| f.check_id == "PKG-003").unwrap().severity,
        Severity::Warn
    );

    // Fix PKG-002 & undo.
    let f2 = apply_fixes(&ctx, Some("PKG-002"), false, false).unwrap();
    let op2 = f2.applied[0].op_id.clone().unwrap();
    assert!(fs::symlink_metadata(&sys_update).is_err());
    undo_operation(&ctx, &op2, false).unwrap();
    assert_eq!(
        fs::read_link(&sys_update).unwrap(),
        Path::new("/nonexistent-offline-dir")
    );

    // Fix PKG-003 & undo.
    let f3 = apply_fixes(&ctx, Some("PKG-003"), false, false).unwrap();
    let op3 = f3.applied[0].op_id.clone().unwrap();
    assert!(fs::read_to_string(root.target_root.join("etc/sddm.conf"))
        .unwrap()
        .contains("Current=pixie"));
    undo_operation(&ctx, &op3, false).unwrap();
    assert!(fs::read_to_string(root.target_root.join("etc/sddm.conf"))
        .unwrap()
        .contains("Current=maldives"));
}

#[test]
fn pkg_001_ignores_postinstall_liveinst_cleanup_and_pkg_003_tolerates_unprivileged_ledger() {
    let root = TestRoot::new_clean();
    fs::create_dir_all(root.target_root.join("usr/lib/sysimage/rpm")).unwrap();

    // Seed unreadable system migration ledger (0000) to simulate root-only 0600 file read by normal user.
    let mig_dir = root.target_root.join("var/lib/blaze/migrations");
    fs::create_dir_all(&mig_dir).unwrap();
    let events_file = mig_dir.join("events.jsonl");
    fs::write(&events_file, "{}\n").unwrap();
    fs::set_permissions(&events_file, fs::Permissions::from_mode(0o000)).unwrap();

    let mut ctx = root.context();
    ctx.runner = MockRunner::new(vec![
        (
            "-V solarui-config",
            1,
            "missing     /etc/skel/Desktop/liveinst.desktop\nmissing     /usr/share/applications/liveinst.desktop\nmissing     /etc/systemd/system/multi-user.target.wants/blazeos-postinstall.service\n",
            "",
        ),
        ("-q solarui-config", 0, "solarui-config-5.15.0-1.blaze.noarch\n", ""),
    ]);

    let rep = run_diagnostics(&ctx, Some(&[DiagCategory::Packages]));
    let p1 = rep.findings.iter().find(|f| f.check_id == "PKG-001").unwrap();
    assert_eq!(p1.severity, Severity::Ok, "unexpected PKG-001: {p1:?}");
    assert!(p1.evidence.iter().any(|e| e.contains("postinstall_cleaned=")));

    let p3 = rep.findings.iter().find(|f| f.check_id == "PKG-003").unwrap();
    if unsafe { libc::geteuid() != 0 } {
        assert_eq!(p3.severity, Severity::Ok, "unexpected PKG-003 for non-root: {p3:?}");
        assert!(p3.evidence.iter().any(|e| e.contains("unprivileged_skipped")));
    }

    let _ = fs::set_permissions(&events_file, fs::Permissions::from_mode(0o600));
}

#[test]
fn ses_001_permissions_and_ses_002_zombie_parser_handle_complex_comms() {
    let root = TestRoot::new_clean();
    let lg_dir = root.user_state_dir.join("last_good_config");
    fs::set_permissions(&lg_dir, fs::Permissions::from_mode(0o755)).unwrap();
    fs::set_permissions(lg_dir.join("niri.kdl"), fs::Permissions::from_mode(0o644)).unwrap();

    // Seed synthetic zombie process with spaces and nested parens in comm (`(Web (Content) Worker)`).
    let pid_dir = root.proc_root.join("4242");
    fs::create_dir_all(&pid_dir).unwrap();
    fs::write(
        pid_dir.join("stat"),
        "4242 (Web (Content) Worker) Z 1001 4242 4242 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 10000 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 17 0 0 0 0 0 0\n",
    )
    .unwrap();

    let ctx = root.context();
    let rep = run_diagnostics(&ctx, Some(&[DiagCategory::Session]));
    let s1 = rep.findings.iter().find(|f| f.check_id == "SES-001").unwrap();
    assert_eq!(s1.severity, Severity::Warn);
    assert!(s1.safe_autofix);

    let s2 = rep.findings.iter().find(|f| f.check_id == "SES-002").unwrap();
    assert_eq!(s2.severity, Severity::Warn);
    assert!(s2.evidence[0].contains("pid=4242 ppid=1001 comm=Web (Content) Worker"));

    let fix_rep = apply_fixes(&ctx, Some("SES-001"), false, false).unwrap();
    let op_id = fix_rep.applied[0].op_id.clone().unwrap();
    assert_eq!(fs::metadata(&lg_dir).unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(
        fs::metadata(lg_dir.join("niri.kdl")).unwrap().permissions().mode() & 0o777,
        0o600
    );

    undo_operation(&ctx, &op_id, false).unwrap();
    assert_eq!(fs::metadata(&lg_dir).unwrap().permissions().mode() & 0o777, 0o755);
}

#[test]
fn symlink_guard_secret_redaction_bilingual_explain_and_tamper_detection() {
    // 1. Secret redaction check (including snake_case keys & quoted multi-word values).
    let redacted = redact_evidence(
        "Authorization: Bearer abcdef123456 sk-proj-0123456789abcdef $6$rounds=5000$salt$hash api_key=mysecret access_token=tok999 db_password=\"top secret phrase\"",
    );
    assert!(!redacted.contains("abcdef123456"));
    assert!(!redacted.contains("sk-proj-0123456789abcdef"));
    assert!(!redacted.contains("$6$rounds"));
    assert!(!redacted.contains("mysecret"));
    assert!(!redacted.contains("tok999"));
    assert!(!redacted.contains("top secret phrase"));

    // 2. Bilingual TR/EN offline rule catalog check.
    assert_eq!(list_rules(Lang::Tr).len(), 19);
    let tr = explain_rule("gen-001", Lang::Tr).unwrap();
    let en = explain_rule("GEN-001", Lang::En).unwrap();
    assert_eq!(tr.lang, "tr");
    assert_eq!(en.lang, "en");
    assert_ne!(tr.title, en.title);

    // 3. Intermediate directory symlink rejection during backup.
    let tmp = TempDir::new().unwrap();
    let anchor = tmp.path().join("anchor");
    let escape = tmp.path().join("escape");
    fs::create_dir_all(&anchor).unwrap();
    fs::create_dir_all(&escape).unwrap();
    fs::write(escape.join("secret.txt"), "nope").unwrap();
    symlink(&escape, anchor.join("sub")).unwrap();

    let mut builder = BackupBuilder::new(tmp.path().join("op")).unwrap();
    let err = builder
        .backup_regular_file(&anchor, &anchor.join("sub/secret.txt"))
        .unwrap_err();
    assert!(matches!(err, DoctorError::Validation(_)));

    // 4. End-to-end CLI binary test + tampered events.jsonl refusal.
    let root = TestRoot::new_clean();
    symlink("/nonexistent-update", root.target_root.join("system-update")).unwrap();
    let bin = env!("CARGO_BIN_EXE_blaze-doctor");

    // Check `--json` and `--strict` fail cleanly on warning.
    let chk = Command::new(bin)
        .args([
            "--target-root",
            root.target_root.to_str().unwrap(),
            "--boot-root",
            root.boot_root.to_str().unwrap(),
            "--gen-root",
            root.gen_root.to_str().unwrap(),
            "--proc-root",
            root.proc_root.to_str().unwrap(),
            "--user-config-root",
            root.user_config_root.to_str().unwrap(),
            "--user-state-dir",
            root.user_state_dir.to_str().unwrap(),
            "--json",
            "check",
            "--category",
            "packages",
            "--strict",
        ])
        .output()
        .unwrap();
    assert_eq!(chk.status.code(), Some(EXIT_FINDINGS_FAIL));

    // Reject non-autofixable rule explicitly passed to `fix`.
    let bad_fix = Command::new(bin)
        .args([
            "--target-root",
            root.target_root.to_str().unwrap(),
            "fix",
            "STOR-001",
        ])
        .output()
        .unwrap();
    assert_eq!(bad_fix.status.code(), Some(EXIT_USAGE_OR_VALIDATION));

    // Apply `fix --all-safe --json`, verify-audit, then tamper and confirm verify-audit + undo reject!
    let fix_out = Command::new(bin)
        .args([
            "--target-root",
            root.target_root.to_str().unwrap(),
            "--boot-root",
            root.boot_root.to_str().unwrap(),
            "--gen-root",
            root.gen_root.to_str().unwrap(),
            "--proc-root",
            root.proc_root.to_str().unwrap(),
            "--user-config-root",
            root.user_config_root.to_str().unwrap(),
            "--user-state-dir",
            root.user_state_dir.to_str().unwrap(),
            "--json",
            "fix",
            "PKG-002",
        ])
        .output()
        .unwrap();
    assert_eq!(fix_out.status.code(), Some(EXIT_OK));
    let parsed: serde_json::Value = serde_json::from_slice(&fix_out.stdout).unwrap();
    let op_id = parsed["applied"][0]["op_id"].as_str().unwrap().to_owned();

    let doctor_dir = root.target_root.join("var/lib/blaze/doctor");
    let v_ok = verify_audit_chain(&doctor_dir).unwrap();
    assert!(v_ok.valid);
    assert_eq!(v_ok.event_count, 1);
    assert_ne!(v_ok.last_hash, GENESIS_HASH);

    // Tamper events.jsonl.
    let ev_path = doctor_dir.join("events.jsonl");
    let tampered = fs::read_to_string(&ev_path)
        .unwrap()
        .replace("PKG-002", "PKG-999");
    fs::write(&ev_path, tampered).unwrap();

    let v_bad = Command::new(bin)
        .args([
            "--target-root",
            root.target_root.to_str().unwrap(),
            "verify-audit",
        ])
        .output()
        .unwrap();
    assert_eq!(v_bad.status.code(), Some(EXIT_AUDIT_TAMPER_OR_ROLLBACK_ERR));

    let undo_bad = Command::new(bin)
        .args([
            "--target-root",
            root.target_root.to_str().unwrap(),
            "undo",
            &op_id,
        ])
        .output()
        .unwrap();
    assert_eq!(undo_bad.status.code(), Some(EXIT_AUDIT_TAMPER_OR_ROLLBACK_ERR));
}

#[test]
fn stor_002_detects_btrfs_capacity_and_metadata_reserve() {
    use blaze_layout::space::{
        evaluate_space_budget, BtrfsSpaceSnapshot, ChunkGroupStats,
        DEFAULT_MIN_DATA_HEADROOM_BYTES, DEFAULT_MIN_METADATA_FREE_BYTES,
    };

    let root = TestRoot::new_clean();
    let ctx = root.context();
    let rep = run_diagnostics(&ctx, Some(&[DiagCategory::Storage]));
    let s2 = rep.findings.iter().find(|f| f.check_id == "STOR-002").unwrap();
    assert!(matches!(s2.severity, Severity::Ok | Severity::Fail));

    // Also verify underlying reserve math invoked by STOR-002 fails when metadata < 256 MiB.
    let tight_meta = BtrfsSpaceSnapshot {
        fsuuid: "test-uuid".into(),
        statvfs_bavail_bytes: 20 * 1024 * 1024 * 1024,
        raw_device_bytes: 20 * 1024 * 1024 * 1024,
        global_rsv_size: 16 * 1024 * 1024,
        data: ChunkGroupStats {
            total_bytes: 19 * 1024 * 1024 * 1024,
            bytes_used: 1 * 1024 * 1024 * 1024,
            bytes_reserved: 0,
            bytes_pinned: 0,
            disk_total: 19 * 1024 * 1024 * 1024,
        },
        metadata: ChunkGroupStats {
            total_bytes: 960 * 1024 * 1024,
            bytes_used: 930 * 1024 * 1024,
            bytes_reserved: 0,
            bytes_pinned: 0,
            disk_total: 960 * 1024 * 1024,
        },
        system: ChunkGroupStats {
            total_bytes: 64 * 1024 * 1024,
            bytes_used: 16 * 1024,
            bytes_reserved: 0,
            bytes_pinned: 0,
            disk_total: 64 * 1024 * 1024,
        },
    };
    let err = evaluate_space_budget(
        &tight_meta,
        0,
        DEFAULT_MIN_DATA_HEADROOM_BYTES,
        DEFAULT_MIN_METADATA_FREE_BYTES,
    );
    assert!(err.is_err());
}

#[test]
fn non_root_check_and_dry_run_work_and_invalid_args_fail_cleanly() {
    let bin = env!("CARGO_BIN_EXE_blaze-doctor");
    let help = Command::new(bin).arg("--help").output().unwrap();
    assert_eq!(help.status.code(), Some(EXIT_OK));

    let list_json = Command::new(bin)
        .args(["explain", "--list", "--lang", "tr", "--json"])
        .output()
        .unwrap();
    assert_eq!(list_json.status.code(), Some(EXIT_OK));
    let rules: Vec<serde_json::Value> = serde_json::from_slice(&list_json.stdout).unwrap();
    assert_eq!(rules.len(), 19);

    let root = TestRoot::new_clean();
    let dry = Command::new(bin)
        .args([
            "--target-root",
            root.target_root.to_str().unwrap(),
            "--boot-root",
            root.boot_root.to_str().unwrap(),
            "--gen-root",
            root.gen_root.to_str().unwrap(),
            "--proc-root",
            root.proc_root.to_str().unwrap(),
            "--user-config-root",
            root.user_config_root.to_str().unwrap(),
            "--user-state-dir",
            root.user_state_dir.to_str().unwrap(),
            "--json",
            "fix",
            "--all-safe",
            "--dry-run",
        ])
        .output()
        .unwrap();
    assert_eq!(dry.status.code(), Some(EXIT_OK));
    let dry_val: serde_json::Value = serde_json::from_slice(&dry.stdout).unwrap();
    assert_eq!(dry_val["dry_run"], true);

    // Reject path-traversal op-id cleanly on undo & verify corrupt registry/boot-state is NEVER renamed on check.
    let bad_undo = undo_operation(&root.context(), "../../etc/passwd", true).unwrap_err();
    assert!(matches!(bad_undo, DoctorError::Validation(_)));

    let reg_path = root.gen_root.join("registry.json");
    let boot_state_path = root.boot_root.join("blaze-generations/boot-state.json");
    fs::write(&reg_path, "{corrupt-registry").unwrap();
    fs::write(&boot_state_path, "{corrupt-boot-state").unwrap();

    let corrupt_rep = run_diagnostics(&root.context(), Some(&[DiagCategory::Generations, DiagCategory::Bootloader]));
    assert_eq!(
        corrupt_rep.findings.iter().find(|f| f.check_id == "GEN-001").unwrap().severity,
        Severity::Fail
    );
    assert_eq!(
        corrupt_rep.findings.iter().find(|f| f.check_id == "BLDR-001").unwrap().severity,
        Severity::Fail
    );
    assert_eq!(fs::read_to_string(&reg_path).unwrap(), "{corrupt-registry");
    assert_eq!(fs::read_to_string(&boot_state_path).unwrap(), "{corrupt-boot-state");
    assert!(!fs::read_dir(&root.gen_root)
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().contains(".corrupt-")));
}

#[test]
fn hardware_rules_cover_btrfs_smart_thermal_and_zram_psi() {
    let root = TestRoot::new_clean();
    let sys_root = root.tmp.path().join("sys");

    // 1. Hardware healthy setup: nvme0n1, hwmon coretemp 48C, ZRAM mm_stat + calm PSI
    fs::create_dir_all(sys_root.join("block/nvme0n1/device")).unwrap();
    fs::write(sys_root.join("block/nvme0n1/device/model"), "Blaze NVMe Pro\n").unwrap();
    fs::create_dir_all(sys_root.join("block/zram0")).unwrap();
    fs::write(sys_root.join("block/zram0/disksize"), "8589934592\n").unwrap();
    fs::write(
        sys_root.join("block/zram0/mm_stat"),
        "104857600 34952533 36700160 0 36700160 120 0 0 0\n",
    )
    .unwrap();

    // Real Linux /sys/class/hwmon/hwmon0 is a symlink into ../../devices/... inside sys_root.
    let real_hwmon0 = sys_root.join("devices/platform/coretemp.0/hwmon/hwmon0");
    fs::create_dir_all(&real_hwmon0).unwrap();
    fs::write(real_hwmon0.join("name"), "coretemp\n").unwrap();
    fs::write(real_hwmon0.join("temp1_label"), "Package id 0\n").unwrap();
    fs::write(real_hwmon0.join("temp1_input"), "48000\n").unwrap();
    fs::write(real_hwmon0.join("temp1_crit"), "100000\n").unwrap();
    fs::create_dir_all(sys_root.join("class/hwmon")).unwrap();
    symlink(
        "../../devices/platform/coretemp.0/hwmon/hwmon0",
        sys_root.join("class/hwmon/hwmon0"),
    )
    .unwrap();

    fs::create_dir_all(sys_root.join("devices/system/cpu/cpu0/thermal_throttle")).unwrap();
    fs::write(
        sys_root.join("devices/system/cpu/cpu0/thermal_throttle/package_throttle_count"),
        "0\n",
    )
    .unwrap();
    fs::write(
        sys_root.join("devices/system/cpu/cpu0/thermal_throttle/core_throttle_count"),
        "0\n",
    )
    .unwrap();

    fs::write(
        root.proc_root.join("meminfo"),
        "MemTotal:       33554432 kB\nMemAvailable:   24117248 kB\nSwapTotal:       8388608 kB\nSwapFree:        8000000 kB\n",
    )
    .unwrap();
    fs::create_dir_all(root.proc_root.join("pressure")).unwrap();
    fs::write(
        root.proc_root.join("pressure/cpu"),
        "some avg10=1.20 avg60=0.80 avg300=0.50 total=100\n",
    )
    .unwrap();
    fs::write(
        root.proc_root.join("pressure/memory"),
        "some avg10=0.40 avg60=0.20 avg300=0.10 total=10\nfull avg10=0.00 avg60=0.00 avg300=0.00 total=0\n",
    )
    .unwrap();
    fs::write(
        root.proc_root.join("pressure/io"),
        "some avg10=0.90 avg60=0.40 avg300=0.20 total=20\nfull avg10=0.00 avg60=0.00 avg300=0.00 total=0\n",
    )
    .unwrap();

    let nvme_smart_ok = serde_json::json!({
        "model_name": "Blaze NVMe Pro",
        "smart_status": { "passed": true },
        "temperature": { "current": 41 },
        "nvme_smart_health_information_log": {
            "available_spare": 100,
            "available_spare_threshold": 10,
            "percentage_used": 3,
            "media_errors": 0,
            "temperature": 41
        }
    });

    let mut ctx = root.context();
    ctx.sys_root = Some(sys_root.clone());
    ctx.allow_offline_hardware_probes = true;
    ctx.runner = MockRunner::new(vec![
        (
            "btrfs device stats",
            0,
            "[/dev/vda2].write_io_errs    0\n[/dev/vda2].read_io_errs     0\n[/dev/vda2].flush_io_errs    0\n[/dev/vda2].corruption_errs  0\n[/dev/vda2].generation_errs  0\n",
            "",
        ),
        ("smartctl", 0, &nvme_smart_ok.to_string(), ""),
    ]);

    let rep = run_diagnostics(&ctx, Some(&[DiagCategory::Hardware]));
    assert!(!rep.ai_used);
    assert_eq!(rep.summary.fail, 0);
    assert_eq!(rep.summary.warn, 0);
    assert_eq!(rep.findings.len(), 4);
    for id in ["HW-001", "HW-002", "HW-003", "HW-004"] {
        assert_eq!(
            rep.findings.iter().find(|f| f.check_id == id).unwrap().severity,
            Severity::Ok,
            "expected {id} to be OK"
        );
    }
    let hw = rep.hardware.as_ref().expect("hardware telemetry populated");
    assert_eq!(hw.btrfs_devices[0].corruption_errs, 0);
    assert_eq!(hw.storage_devices[0].smart_passed, Some(true));
    assert_eq!(hw.thermal.max_temp_c, Some(48.0));
    assert!(hw.memory_swap.zram_devices[0].compression_ratio.unwrap() > 2.5);

    // 2. Degraded/Critical path: generation_errs Warn, media_errors Fail, thermal >= 95C Fail, PSI full Fail
    fs::write(sys_root.join("class/hwmon/hwmon0/temp1_input"), "96500\n").unwrap();
    fs::write(
        root.proc_root.join("pressure/memory"),
        "some avg10=38.00 avg60=20.00 avg300=10.00 total=100\nfull avg10=28.00 avg60=12.00 avg300=5.00 total=50\n",
    )
    .unwrap();
    let nvme_smart_fail = serde_json::json!({
        "model_name": "Blaze NVMe Pro",
        "smart_status": { "passed": false },
        "temperature": { "current": 84 },
        "nvme_smart_health_information_log": {
            "available_spare": 8,
            "available_spare_threshold": 10,
            "percentage_used": 95,
            "media_errors": 4,
            "temperature": 84
        }
    });
    ctx.runner = MockRunner::new(vec![
        (
            "btrfs device stats",
            0,
            "[/dev/vda2].write_io_errs    0\n[/dev/vda2].read_io_errs     0\n[/dev/vda2].flush_io_errs    0\n[/dev/vda2].corruption_errs  0\n[/dev/vda2].generation_errs  2\n",
            "",
        ),
        ("smartctl", 4, &nvme_smart_fail.to_string(), ""),
    ]);

    let bad = run_diagnostics(&ctx, Some(&[DiagCategory::Hardware]));
    assert_eq!(bad.findings.iter().find(|f| f.check_id == "HW-001").unwrap().severity, Severity::Warn);
    assert_eq!(bad.findings.iter().find(|f| f.check_id == "HW-002").unwrap().severity, Severity::Fail);
    assert_eq!(bad.findings.iter().find(|f| f.check_id == "HW-003").unwrap().severity, Severity::Fail);
    assert_eq!(bad.findings.iter().find(|f| f.check_id == "HW-004").unwrap().severity, Severity::Fail);

    // 3. Offline `--target-root` without `--proc-root`/`--sys-root` must skip HW-001..HW-004 cleanly
    //    without probing live host `/proc` or `/`.
    let offline_only = run_diagnostics(
        &DiagContext::new(root.target_root.clone(), Lang::En),
        Some(&[DiagCategory::Hardware]),
    );
    assert_eq!(offline_only.findings.len(), 4);
    for f in &offline_only.findings {
        assert_eq!(f.severity, Severity::Skip, "expected offline {} to Skip", f.check_id);
    }

    // 4. CLI `--category hardware --sys-root ... --json` & `explain HW-001..HW-004`
    let bin = env!("CARGO_BIN_EXE_blaze-doctor");
    let cli_hw = Command::new(bin)
        .args([
            "--target-root",
            root.target_root.to_str().unwrap(),
            "--boot-root",
            root.boot_root.to_str().unwrap(),
            "--gen-root",
            root.gen_root.to_str().unwrap(),
            "--proc-root",
            root.proc_root.to_str().unwrap(),
            "--sys-root",
            sys_root.to_str().unwrap(),
            "--lang",
            "tr",
            "--json",
            "check",
            "--category",
            "hardware",
        ])
        .output()
        .unwrap();
    // exit code 2 (EXIT_FINDINGS_FAIL) because critical thermal & PSI fail were injected
    assert_eq!(cli_hw.status.code(), Some(EXIT_FINDINGS_FAIL));
    let cli_json: serde_json::Value = serde_json::from_slice(&cli_hw.stdout).unwrap();
    assert_eq!(cli_json["ai_used"], false);
    assert!(cli_json["hardware"].is_object());
    assert!(explain_rule("HW-004", Lang::Tr).unwrap().title.contains("ZRAM"));
}
