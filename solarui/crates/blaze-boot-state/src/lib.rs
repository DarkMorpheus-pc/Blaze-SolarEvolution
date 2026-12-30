//! BlazeOS Sprint 1 Stage 4 bootloader-independent boot state machine and transaction coordinator.

pub mod adapter;
pub mod btrfs_ops;
pub mod error;
pub mod health;
pub mod limine;
pub mod machine;

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use blaze_generations::manifest::{GenerationReason, GenerationStatus};
    use blaze_generations::registry::GenerationStore;
    use tempfile::TempDir;

    use crate::adapter::{
        encode_grubenv_block, parse_grubenv_block, BootAdapterState, BootTxnFlag,
        BootloaderAdapter, BootloaderKind, CompositeBootAdapter, GrubenvAdapter, GRUBENV_SIZE,
    };
    use crate::btrfs_ops::{BtrfsRootInfo, LeftoverSubvolEntry, SwapMode};
    use crate::error::{
        BootStateError, EXIT_BERE_ESCALATION, EXIT_DOMAIN_ERR, EXIT_PERMISSION_DENIED,
    };
    use crate::limine::LIMINE_DEGRADED_NOTICE_EN;
    use crate::health::HealthRunOptions;
    use crate::machine::{
        bless_boot, ensure_mutate_allowed_for_euid, gc_all, inspect_boot_status, manual_rollback,
        mark_good, reconcile_boot, sync_limine_config, txn_begin, txn_commit, BlessBootParams,
        BlessOutcome, BootStateOptions, ReconcileOutcome, ReconcileParams, RootBackend,
        TxnBeginOutcome, TxnBeginParams, TxnCommitParams,
    };

    struct MockBackend {
        swaps: RefCell<Vec<(String, String, SwapMode)>>,
        cleanup_calls: RefCell<u32>,
        supported: bool,
        root_subvol: String,
    }

    impl MockBackend {
        fn new(supported: bool) -> Self {
            Self {
                swaps: RefCell::new(Vec::new()),
                cleanup_calls: RefCell::new(0),
                supported,
                root_subvol: "root".into(),
            }
        }
    }

    impl RootBackend for MockBackend {
        fn detect_root(
            &self,
            _opts: &BootStateOptions,
        ) -> Result<Option<BtrfsRootInfo>, BootStateError> {
            if !self.supported {
                return Ok(None);
            }
            Ok(Some(BtrfsRootInfo {
                device: "/dev/vdc".into(),
                root_subvol: self.root_subvol.clone(),
            }))
        }

        fn check_preflight(
            &self,
            _opts: &BootStateOptions,
            _strict: bool,
        ) -> Result<(), BootStateError> {
            Ok(())
        }

        fn migrate_v2_if_needed(
            &self,
            _opts: &BootStateOptions,
            _strict: bool,
        ) -> Result<bool, BootStateError> {
            Ok(false)
        }

        fn create_snapshot(
            &self,
            opts: &BootStateOptions,
            short_name: &str,
        ) -> Result<String, BootStateError> {
            fs::create_dir_all(opts.target_root.join(".blaze-snapshots").join(short_name))?;
            Ok(format!(".blaze-snapshots/{short_name}"))
        }

        fn delete_snapshot(
            &self,
            opts: &BootStateOptions,
            snap_ref: &str,
            _active_subvol: Option<&str>,
        ) -> Result<bool, BootStateError> {
            let short = crate::btrfs_ops::short_snapshot_name(snap_ref);
            let p = opts.target_root.join(".blaze-snapshots").join(short);
            if p.exists() {
                fs::remove_dir_all(p)?;
                return Ok(true);
            }
            Ok(false)
        }

        fn swap_root(
            &self,
            _info: &BtrfsRootInfo,
            snap_ref: &str,
            target_gen_id: &str,
            mode: SwapMode,
        ) -> Result<LeftoverSubvolEntry, BootStateError> {
            self.swaps
                .borrow_mut()
                .push((snap_ref.to_owned(), target_gen_id.to_owned(), mode));
            Ok(LeftoverSubvolEntry {
                subvol_name: format!("root_old_mock_{target_gen_id}"),
                target_gen_id: target_gen_id.to_owned(),
                mode,
                created_at: "2026-12-08T12:00:00Z".into(),
            })
        }

        fn cleanup_leftovers(
            &self,
            opts: &BootStateOptions,
            _info: &BtrfsRootInfo,
            _store: &GenerationStore,
        ) -> Result<Vec<String>, BootStateError> {
            *self.cleanup_calls.borrow_mut() += 1;
            let entries = crate::btrfs_ops::load_leftover_ledger(&opts.resolve_blaze_state_dir())?;
            crate::btrfs_ops::save_leftover_ledger(&opts.resolve_blaze_state_dir(), &[])?;
            Ok(entries.into_iter().map(|e| e.subvol_name).collect())
        }
    }

    struct FakeEnv {
        _tmp: TempDir,
        opts: BootStateOptions,
    }

    impl FakeEnv {
        fn new() -> Self {
            let tmp = TempDir::new().unwrap();
            let root = tmp.path().join("target");
            let boot = root.join("boot");
            fs::create_dir_all(boot.join("loader/entries")).unwrap();
            fs::create_dir_all(boot.join("grub2")).unwrap();
            fs::create_dir_all(root.join("etc/blazeos")).unwrap();
            fs::create_dir_all(root.join("var/lib/blaze/dracut-state")).unwrap();
            fs::write(root.join("etc/blazeos/layout_version"), "2\n").unwrap();
            fs::write(root.join("etc/machine-id"), "aaaabbbbccccddddeeeeffff11112222\n").unwrap();

            // Write an initial valid 1024-byte grubenv block
            let empty_block = encode_grubenv_block(&BTreeMap::new()).unwrap();
            fs::write(boot.join("grub2/grubenv"), empty_block).unwrap();

            let esp = boot.join("efi");
            fs::create_dir_all(esp.join("EFI/BOOT")).unwrap();

            let opts = BootStateOptions {
                target_root: root,
                boot_root: boot.clone(),
                esp_root: Some(esp),
                gen_root: None,
                blaze_state_dir: None,
                dracut_state_dir: tmp.path().join("dracut-state"),
                grubenv_path: Some(boot.join("grub2/grubenv")),
                btrfs_device: Some("/dev/vdc".into()),
                bootloader_override: None,
            };
            Self { _tmp: tmp, opts }
        }

        fn enable_limine(&self) {
            let esp = self.opts.resolve_esp_root();
            fs::create_dir_all(esp.join("EFI/limine")).unwrap();
            fs::create_dir_all(esp.join("EFI/BOOT")).unwrap();
            fs::write(esp.join("EFI/limine/BOOTX64.EFI"), b"MOCK_LIMINE_12").unwrap();
            fs::write(esp.join("EFI/BOOT/BOOTX64.EFI"), b"MOCK_LIMINE_12").unwrap();
            fs::write(
                self.opts.target_root.join("etc/blazeos-bootloader-choice"),
                "limine\n",
            )
            .unwrap();
        }

        fn seed_kernel(&self, kver: &str, payload: &[u8]) {
            fs::create_dir_all(self.opts.target_root.join(format!("lib/modules/{kver}"))).unwrap();
            fs::write(self.opts.boot_root.join(format!("vmlinuz-{kver}")), payload).unwrap();
            fs::write(self.opts.boot_root.join(format!("initramfs-{kver}.img")), payload).unwrap();
            fs::write(
                self.opts.boot_root.join(format!("loader/entries/aaaabbbbccccddddeeeeffff11112222-{kver}.conf")),
                format!("title Blaze ({kver})\nversion {kver}\nlinux /vmlinuz-{kver}\ninitrd /initramfs-{kver}.img\noptions root=LABEL=BLAZE ro quiet rootflags=subvol=root\n"),
            )
            .unwrap();
        }
    }

    #[test]
    fn grubenv_block_is_exact_1024_bytes_and_reconciles_preboot_decrements() {
        let env = FakeEnv::new();
        let grub_path = env.opts.grubenv_path.as_ref().unwrap();
        let adapter = CompositeBootAdapter::new(&env.opts.boot_root, Some(grub_path));

        let st = BootAdapterState {
            schema_version: 1,
            blaze_txn: BootTxnFlag::Done,
            boot_tries: 3,
            blaze_active_gen: Some("gen-trial".into()),
            blaze_active_entry: Some("aaaabbbbccccddddeeeeffff11112222-7.3.6-test".into()),
            blaze_fallback_gen: Some("gen-good".into()),
            blaze_fallback_entry: Some("aaaabbbbccccddddeeeeffff11112222-0-blaze-snap-gen-good".into()),
            blaze_fallback_kernel: Some("7.3.6-test".into()),
            blaze_boot_mode: Some("trial".into()),
            boot_counter: 0,
            boot_success: 0,
            bere_escalation: false,
            post_rollback_guard_gen: None,
            updated_at: "2026-12-08T12:00:00Z".into(),
        };
        adapter.save_state(&st).unwrap();

        let raw = fs::read(grub_path).unwrap();
        assert_eq!(raw.len(), GRUBENV_SIZE);
        let vars = parse_grubenv_block(&raw).unwrap();
        assert_eq!(vars.get("blaze_txn").map(String::as_str), Some("done"));
        assert_eq!(vars.get("boot_tries").map(String::as_str), Some("3"));
        assert_eq!(
            vars.get("blaze_fallback_kernel").map(String::as_str),
            Some("7.3.6-test")
        );

        // Simulate GRUB pre-boot decrementing boot_tries and raising bere alert in grubenv directly
        let grub_only = GrubenvAdapter::new(grub_path.clone());
        grub_only
            .apply_patch(&[("boot_tries", "2"), ("blaze_recovery", "alert")], &[])
            .unwrap();
        let loaded = adapter.load_state().unwrap();
        assert_eq!(loaded.boot_tries, 2);
        assert!(loaded.bere_escalation);
    }

    #[test]
    fn full_happy_lifecycle_and_power_cut_rollback_work() {
        let env = FakeEnv::new();
        env.seed_kernel("7.3.6-test", b"K736-KERNEL");
        let backend = MockBackend::new(true);

        // 1. Happy transaction -> Trial(2) -> 1 attempt -> MarkGood
        let begin_rep = txn_begin(
            &env.opts,
            &backend,
            &TxnBeginParams {
                gen_id: Some("gen-u1".into()),
                max_boot_attempts: 2,
                auto_migrate_v2: false,
                ..TxnBeginParams::default()
            },
        )
        .unwrap();
        assert_eq!(begin_rep.outcome, TxnBeginOutcome::Started);
        assert_eq!(begin_rep.adapter_state.blaze_txn, BootTxnFlag::Pending);
        let base_id = begin_rep.parent_good_id.unwrap();

        let commit_rep = txn_commit(
            &env.opts,
            &backend,
            &TxnCommitParams {
                run_driver_gate: false,
                ..TxnCommitParams::default()
            },
        )
        .unwrap();
        assert_eq!(commit_rep.status, GenerationStatus::Trial);
        assert_eq!(commit_rep.adapter_state.blaze_txn, BootTxnFlag::Done);
        assert_eq!(commit_rep.adapter_state.boot_tries, 2);

        let rec1 = reconcile_boot(&env.opts, &backend, &ReconcileParams::default()).unwrap();
        assert_eq!(rec1.outcome, ReconcileOutcome::TrialAttemptRecorded);
        assert_eq!(rec1.adapter_state.boot_tries, 1);

        let good_rep = mark_good(&env.opts, &backend, None, true, false).unwrap();
        assert_eq!(good_rep.generation_id, "gen-u1");
        assert_eq!(good_rep.adapter_state.blaze_txn, BootTxnFlag::Idle);
        assert_eq!(good_rep.adapter_state.boot_success, 1);

        // 2. Interrupted pending_txn (power cut) automatically rolls back to gen-u1 & swaps root
        let begin_cut = txn_begin(
            &env.opts,
            &backend,
            &TxnBeginParams {
                gen_id: Some("gen-powercut".into()),
                reason: GenerationReason::DnfOfflineUpgrade,
                auto_migrate_v2: false,
                ..TxnBeginParams::default()
            },
        )
        .unwrap();
        assert_eq!(begin_cut.adapter_state.blaze_txn, BootTxnFlag::Pending);
        assert_ne!(base_id, "gen-u1");

        let rec_cut = reconcile_boot(&env.opts, &backend, &ReconcileParams::default()).unwrap();
        assert_eq!(rec_cut.outcome, ReconcileOutcome::RolledBackPowerCut);
        assert_eq!(rec_cut.rolled_back_from.as_deref(), Some("gen-powercut"));
        assert_eq!(rec_cut.active_generation_id.as_deref(), Some("gen-u1"));
        assert_eq!(backend.swaps.borrow().len(), 1);
        assert_eq!(
            rec_cut.adapter_state.post_rollback_guard_gen.as_deref(),
            Some("gen-u1")
        );

        let store = GenerationStore::new(env.opts.resolve_gen_root());
        assert_eq!(store.load_manifest("gen-powercut").unwrap().status, GenerationStatus::Bad);
        assert_eq!(store.verify_events().unwrap() > 0, true);
    }

    #[test]
    fn trial_exhaustion_restores_deleted_boot_kernel_and_second_fault_arms_bere() {
        let env = FakeEnv::new();
        env.seed_kernel("7.3.6-test", b"K736-PINNED");
        let backend = MockBackend::new(true);

        txn_begin(
            &env.opts,
            &backend,
            &TxnBeginParams {
                gen_id: Some("gen-v1".into()),
                max_boot_attempts: 2,
                auto_migrate_v2: false,
                ..TxnBeginParams::default()
            },
        )
        .unwrap();
        txn_commit(
            &env.opts,
            &backend,
            &TxnCommitParams {
                run_driver_gate: false,
                ..TxnCommitParams::default()
            },
        )
        .unwrap();
        mark_good(&env.opts, &backend, None, false, false).unwrap();

        // Next transaction installs 7.3.8 and deletes top-level 7.3.6 kernel/initrd
        txn_begin(
            &env.opts,
            &backend,
            &TxnBeginParams {
                gen_id: Some("gen-v2-bad".into()),
                max_boot_attempts: 2,
                auto_migrate_v2: false,
                ..TxnBeginParams::default()
            },
        )
        .unwrap();
        env.seed_kernel("7.3.8-test", b"K738-NEW");
        fs::remove_file(env.opts.boot_root.join("vmlinuz-7.3.6-test")).unwrap();
        fs::remove_file(env.opts.boot_root.join("initramfs-7.3.6-test.img")).unwrap();
        txn_commit(
            &env.opts,
            &backend,
            &TxnCommitParams {
                kernel: Some("7.3.8-test".into()),
                run_driver_gate: false,
                ..TxnCommitParams::default()
            },
        )
        .unwrap();

        // Boot 1 and Boot 2 use up 2 tries; Boot 3 exhausts trial -> rollback to gen-v1
        let b1 = reconcile_boot(&env.opts, &backend, &ReconcileParams::default()).unwrap();
        assert_eq!(b1.outcome, ReconcileOutcome::TrialAttemptRecorded);
        assert_eq!(b1.adapter_state.boot_tries, 1);
        let b2 = reconcile_boot(&env.opts, &backend, &ReconcileParams::default()).unwrap();
        assert_eq!(b2.outcome, ReconcileOutcome::TrialAttemptRecorded);
        assert_eq!(b2.adapter_state.boot_tries, 0);
        let b3 = reconcile_boot(&env.opts, &backend, &ReconcileParams::default()).unwrap();
        assert_eq!(b3.outcome, ReconcileOutcome::RolledBackTrialExhausted);
        assert_eq!(b3.active_generation_id.as_deref(), Some("gen-v1"));
        assert!(env.opts.boot_root.join("vmlinuz-7.3.6-test").is_file());
        assert!(env.opts.boot_root.join("initramfs-7.3.6-test.img").is_file());

        // T9 Loop-Breaker: another boot fault before mark_good arms BERE escalation (exit 7)
        let bere_err = reconcile_boot(
            &env.opts,
            &backend,
            &ReconcileParams {
                force_fail_reason: Some("sddm crash after rollback".into()),
                ..ReconcileParams::default()
            },
        )
        .unwrap_err();
        assert_eq!(bere_err.exit_code(), EXIT_BERE_ESCALATION);
        let vars = parse_grubenv_block(&fs::read(env.opts.grubenv_path.unwrap()).unwrap()).unwrap();
        assert_eq!(vars.get("blaze_recovery").map(String::as_str), Some("alert"));
        assert_eq!(vars.get("boot_counter").map(String::as_str), Some("3"));
    }

    #[test]
    fn euid_guard_and_non_btrfs_graceful_skip() {
        let env = FakeEnv::new();
        let live_opts = BootStateOptions {
            target_root: PathBuf::from("/"),
            ..BootStateOptions::default()
        };
        let err = ensure_mutate_allowed_for_euid(&live_opts, 1000).unwrap_err();
        assert_eq!(err.exit_code(), EXIT_PERMISSION_DENIED);

        let non_btrfs = MockBackend::new(false);
        let rep = txn_begin(&env.opts, &non_btrfs, &TxnBeginParams::default()).unwrap();
        assert_eq!(rep.outcome, TxnBeginOutcome::SkippedUnsupportedFs);

        // Verify DriverGateBlocked propagation when nvidia kmod fails during txn_commit
        let btrfs = MockBackend::new(true);
        env.seed_kernel("7.3.6-test", b"K736");
        txn_begin(
            &env.opts,
            &btrfs,
            &TxnBeginParams {
                gen_id: Some("gen-dg".into()),
                auto_migrate_v2: false,
                ..TxnBeginParams::default()
            },
        )
        .unwrap();
        env.seed_kernel("7.3.9-test", b"K739");
        fs::create_dir_all(env.opts.target_root.join("usr/src/akmods")).unwrap();
        fs::write(env.opts.target_root.join("usr/src/akmods/nvidia-kmod.latest"), b"").unwrap();
        fs::create_dir_all(env._tmp.path().join("pci/0000:01:00.0")).unwrap();
        fs::write(env._tmp.path().join("pci/0000:01:00.0/vendor"), "0x10de\n").unwrap();
        fs::write(env._tmp.path().join("pci/0000:01:00.0/class"), "0x030000\n").unwrap();

        let bin_dir = env._tmp.path().join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        for (name, body) in [
            ("akmods", "#!/bin/sh\nexit 0\n"),
            ("mokutil", "#!/bin/sh\necho 'SecureBoot disabled'\nexit 0\n"),
            ("grubby", "#!/bin/sh\nexit 0\n"),
        ] {
            let p = bin_dir.join(name);
            fs::write(&p, body).unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        }
        // Env-based test isolation kept within single sequential test
        std::env::set_var("BLAZE_PCI_DEVICES_DIR", env._tmp.path().join("pci"));
        std::env::set_var("BLAZE_AKMODS_BIN", bin_dir.join("akmods"));
        std::env::set_var("BLAZE_MOKUTIL_BIN", bin_dir.join("mokutil"));
        std::env::set_var("BLAZE_GRUBBY_BIN", bin_dir.join("grubby"));

        let dg_err = txn_commit(
            &env.opts,
            &btrfs,
            &TxnCommitParams {
                kernel: Some("7.3.9-test".into()),
                run_driver_gate: true,
                ..TxnCommitParams::default()
            },
        )
        .unwrap_err();
        std::env::remove_var("BLAZE_PCI_DEVICES_DIR");
        std::env::remove_var("BLAZE_AKMODS_BIN");
        std::env::remove_var("BLAZE_MOKUTIL_BIN");
        std::env::remove_var("BLAZE_GRUBBY_BIN");
        assert!(matches!(dg_err, BootStateError::DriverGateBlocked { .. }));
        assert_eq!(dg_err.exit_code(), 5);
    }

    #[test]
    fn manual_rollback_prevalidation_rejects_bad_target_before_swap() {
        let env = FakeEnv::new();
        let backend = MockBackend::new(true);
        env.seed_kernel("7.3.6-test", b"K736");

        txn_begin(
            &env.opts,
            &backend,
            &TxnBeginParams {
                gen_id: Some("gen-good".into()),
                auto_migrate_v2: false,
                ..TxnBeginParams::default()
            },
        )
        .unwrap();
        txn_commit(&env.opts, &backend, &TxnCommitParams::default()).unwrap();
        mark_good(&env.opts, &backend, None, false, false).unwrap();

        // Fail a second generation so it transitions to BAD.
        env.seed_kernel("7.3.8-test", b"K738");
        txn_begin(
            &env.opts,
            &backend,
            &TxnBeginParams {
                gen_id: Some("gen-bad".into()),
                auto_migrate_v2: false,
                ..TxnBeginParams::default()
            },
        )
        .unwrap();
        txn_commit(&env.opts, &backend, &TxnCommitParams::default()).unwrap();
        let rep = reconcile_boot(
            &env.opts,
            &backend,
            &ReconcileParams {
                force_fail_reason: Some("broken boot".into()),
                ..ReconcileParams::default()
            },
        )
        .unwrap();
        assert!(rep.reboot_recommended);
        // Simulate reboot clearing /run/blaze/pending-reboot-after-swap before next-boot mark_good.
        fs::remove_file(env.opts.target_root.join("run/blaze/pending-reboot-after-swap")).unwrap();
        mark_good(&env.opts, &backend, Some("gen-good"), false, false).unwrap();

        backend.swaps.borrow_mut().clear();
        let err = manual_rollback(
            &env.opts,
            &backend,
            "gen-bad",
            SwapMode::Restore,
            "test invalid target",
        )
        .unwrap_err();
        assert_eq!(err.exit_code(), EXIT_DOMAIN_ERR);
        assert!(matches!(err, BootStateError::Validation(_)));
        assert!(
            backend.swaps.borrow().is_empty(),
            "swap_root must NOT run when rollback target is BAD"
        );
    }

    #[test]
    fn grub_preboot_decrement_reconciles_without_double_consume() {
        let env = FakeEnv::new();
        let backend = MockBackend::new(true);
        env.seed_kernel("7.3.6-test", b"K736");

        txn_begin(
            &env.opts,
            &backend,
            &TxnBeginParams {
                gen_id: Some("gen-v1".into()),
                auto_migrate_v2: false,
                ..TxnBeginParams::default()
            },
        )
        .unwrap();
        txn_commit(&env.opts, &backend, &TxnCommitParams::default()).unwrap();
        mark_good(&env.opts, &backend, None, false, false).unwrap();

        env.seed_kernel("7.3.8-test", b"K738");
        txn_begin(
            &env.opts,
            &backend,
            &TxnBeginParams {
                gen_id: Some("gen-v2".into()),
                auto_migrate_v2: false,
                ..TxnBeginParams::default()
            },
        )
        .unwrap();
        txn_commit(&env.opts, &backend, &TxnCommitParams::default()).unwrap();

        // Simulate Stage 5 GRUB decrementing boot_tries 2 -> 1 before Linux boots attempt #1.
        let adapter = CompositeBootAdapter::new(&env.opts.boot_root, env.opts.grubenv_path.as_deref());
        let mut st = adapter.load_state().unwrap();
        assert_eq!(st.boot_tries, 2);
        st.boot_tries = 1;
        adapter.save_state(&st).unwrap();

        let b1 = reconcile_boot(
            &env.opts,
            &backend,
            &ReconcileParams {
                consume_try: true,
                ..ReconcileParams::default()
            },
        )
        .unwrap();
        assert_eq!(b1.outcome, ReconcileOutcome::TrialAttemptRecorded);
        assert_eq!(
            b1.adapter_state.boot_tries, 1,
            "pre-boot GRUB decrement must NOT be double-decremented"
        );
        let store = GenerationStore::new(env.opts.resolve_gen_root());
        assert_eq!(store.load_manifest("gen-v2").unwrap().boot_attempts, 1);

        // Simulate Stage 5 GRUB decrementing 1 -> 0 before Linux boots attempt #2 (final valid try).
        let mut st2 = adapter.load_state().unwrap();
        st2.boot_tries = 0;
        adapter.save_state(&st2).unwrap();

        let b2 = reconcile_boot(
            &env.opts,
            &backend,
            &ReconcileParams {
                consume_try: true,
                ..ReconcileParams::default()
            },
        )
        .unwrap();
        assert_eq!(b2.outcome, ReconcileOutcome::TrialAttemptRecorded);
        assert_eq!(b2.adapter_state.boot_tries, 0);
        assert_eq!(store.load_manifest("gen-v2").unwrap().boot_attempts, 2);

        // Third reboot: GRUB had 0 tries left and did not decrement again -> rollback fires.
        let b3 = reconcile_boot(
            &env.opts,
            &backend,
            &ReconcileParams {
                consume_try: true,
                ..ReconcileParams::default()
            },
        )
        .unwrap();
        assert_eq!(b3.outcome, ReconcileOutcome::RolledBackTrialExhausted);
        assert_eq!(b3.active_generation_id.as_deref(), Some("gen-v1"));
    }

    #[test]
    fn grub_snapshot_bls_naming_ro_options_and_double_panic_fallback_work() {
        let env = FakeEnv::new();
        let backend = MockBackend::new(true);
        let mid = "aaaabbbbccccddddeeeeffff11112222";
        fs::write(env.opts.target_root.join("etc/machine-id"), format!("{mid}\n")).unwrap();

        // Seed v1 with explicit `rw` kernel option to ensure snapshot entry rewrites `rw` -> `ro`.
        env.seed_kernel("7.3.6-test", b"K736");
        let v1_bls = env
            .opts
            .boot_root
            .join(format!("loader/entries/{mid}-7.3.6-test.conf"));
        fs::write(
            &v1_bls,
            "title Blaze (7.3.6-test)\nversion 7.3.6-test\nlinux /vmlinuz-7.3.6-test\ninitrd /initramfs-7.3.6-test.img\noptions root=LABEL=BLAZE rw quiet rootflags=subvol=root\n",
        )
        .unwrap();
        // Plant legacy stale `blaze-snap-old.conf` to verify stale cleanup removes it.
        let stale_snap = env.opts.boot_root.join("loader/entries/blaze-snap-old.conf");
        fs::write(&stale_snap, "title Stale\n").unwrap();

        txn_begin(
            &env.opts,
            &backend,
            &TxnBeginParams {
                gen_id: Some("gen-v1".into()),
                auto_migrate_v2: false,
                ..TxnBeginParams::default()
            },
        )
        .unwrap();
        txn_commit(&env.opts, &backend, &TxnCommitParams::default()).unwrap();
        let mg = mark_good(&env.opts, &backend, None, false, false).unwrap();
        assert_eq!(
            mg.adapter_state.blaze_active_entry.as_deref(),
            Some("aaaabbbbccccddddeeeeffff11112222-7.3.6-test")
        );
        let grub = CompositeBootAdapter::new(&env.opts.boot_root, env.opts.grubenv_path.as_deref());
        assert_eq!(
            grub.read_saved_entry().unwrap().as_deref(),
            Some("aaaabbbbccccddddeeeeffff11112222-7.3.6-test")
        );

        let v1_snap_conf = env
            .opts
            .boot_root
            .join(format!("loader/entries/{mid}-0-blaze-snap-gen-v1.conf"));
        assert!(v1_snap_conf.is_file(), "canonical snapshot BLS file must exist");
        assert!(!stale_snap.exists(), "stale legacy blaze-snap-* file must be cleaned up");
        let snap_txt = fs::read_to_string(&v1_snap_conf).unwrap();
        assert!(snap_txt.contains("options root=LABEL=BLAZE ro quiet rootflags=subvol=root/.blaze-snapshots/gen-v1"));
        assert!(!snap_txt.contains(" rw "));
        assert!(snap_txt.contains(&format!("id {mid}-0-blaze-snap-gen-v1")));

        // Start v2 transaction -> fallback snapshot entry MUST already be armed before commit.
        env.seed_kernel("7.3.8-test", b"K738");
        let begin_v2 = txn_begin(
            &env.opts,
            &backend,
            &TxnBeginParams {
                gen_id: Some("gen-v2".into()),
                auto_migrate_v2: false,
                ..TxnBeginParams::default()
            },
        )
        .unwrap();
        assert_eq!(
            begin_v2.adapter_state.blaze_fallback_entry.as_deref(),
            Some("aaaabbbbccccddddeeeeffff11112222-0-blaze-snap-gen-v1")
        );
        txn_commit(&env.opts, &backend, &TxnCommitParams::default()).unwrap();
        assert_eq!(
            grub.read_saved_entry().unwrap().as_deref(),
            Some("aaaabbbbccccddddeeeeffff11112222-7.3.8-test")
        );

        // Simulate two early kernel panics before Linux userland ever ran (`boot_attempts == 0` in store,
        // GRUB exhausted `boot_tries` -> 0 and set `blaze_boot_mode=fallback_exhausted`).
        grub.grub_adapter()
            .apply_patch(
                &[
                    ("boot_tries", "0"),
                    ("blaze_boot_mode", "fallback_exhausted"),
                ],
                &[],
            )
            .unwrap();
        let rec = reconcile_boot(&env.opts, &backend, &ReconcileParams::default()).unwrap();
        assert_eq!(rec.outcome, ReconcileOutcome::RolledBackTrialExhausted);
        assert_eq!(rec.active_generation_id.as_deref(), Some("gen-v1"));
        assert_eq!(
            grub.read_saved_entry().unwrap().as_deref(),
            Some("aaaabbbbccccddddeeeeffff11112222-7.3.6-test"),
            "rollback must restore saved_entry to previous GOOD kernel"
        );
    }

    #[test]
    fn limine_detection_isolates_boot_state_from_stale_grubenv_and_mirrors_saves() {
        let env = FakeEnv::new();
        env.enable_limine();
        let adapter = env.opts.composite_adapter();
        assert_eq!(adapter.kind(), BootloaderKind::LimineDegraded);

        // Save canonical state through Limine adapter -> mirrors to grubenv too.
        let mut st = BootAdapterState::default();
        st.blaze_txn = BootTxnFlag::Done;
        st.boot_tries = 2;
        st.boot_success = 0;
        st.blaze_active_gen = Some("gen-limine".into());
        adapter.save_state(&st).unwrap();

        // Corrupt/poison grubenv with stale GRUB values; Limine must treat boot-state.json as
        // authoritative and ignore stale grubenv overrides.
        adapter
            .grub_adapter()
            .apply_patch(&[("boot_tries", "0"), ("blaze_txn", "pending")], &[])
            .unwrap();

        let reloaded = adapter.load_state().unwrap();
        assert_eq!(reloaded.boot_tries, 2);
        assert_eq!(reloaded.blaze_txn, BootTxnFlag::Done);
        assert_eq!(reloaded.blaze_active_gen.as_deref(), Some("gen-limine"));

        let backend = MockBackend::new(true);
        let status = inspect_boot_status(&env.opts, &backend).unwrap();
        assert_eq!(status.adapter_kind, BootloaderKind::LimineDegraded);
        assert!(status.limine_support.degraded_mode);
        assert!(status
            .limine_support
            .degraded_early_panic_warning
            .contains("manual Limine menu selection"));
        assert_eq!(
            status.limine_support.degraded_early_panic_warning,
            LIMINE_DEGRADED_NOTICE_EN
        );
    }

    #[test]
    fn limine_esp_slot_deduplication_and_gc_pruning() {
        let env = FakeEnv::new();
        env.enable_limine();
        let backend = MockBackend::new(true);
        let esp = env.opts.resolve_esp_root();

        env.seed_kernel("7.3.6-lim", b"SHARED_K736");
        for i in 1..=5 {
            let gid = format!("gen-v{i}");
            txn_begin(
                &env.opts,
                &backend,
                &TxnBeginParams {
                    gen_id: Some(gid),
                    auto_migrate_v2: false,
                    ..TxnBeginParams::default()
                },
            )
            .unwrap();
            txn_commit(&env.opts, &backend, &TxnCommitParams::default()).unwrap();
            mark_good(&env.opts, &backend, None, false, false).unwrap();
        }

        // Gen-v6 uses a brand new distinct kernel (`7.3.8-lim`).
        env.seed_kernel("7.3.8-lim", b"NEW_K738");
        txn_begin(
            &env.opts,
            &backend,
            &TxnBeginParams {
                gen_id: Some("gen-v6".into()),
                auto_migrate_v2: false,
                ..TxnBeginParams::default()
            },
        )
        .unwrap();
        txn_commit(&env.opts, &backend, &TxnCommitParams::default()).unwrap();
        mark_good(&env.opts, &backend, None, false, false).unwrap();

        let kernels_dir = esp.join("blazeos/kernels");
        let slots_before: Vec<String> = fs::read_dir(&kernels_dir)
            .unwrap()
            .flatten()
            .filter(|e| e.path().is_dir())
            .filter_map(|e| e.file_name().to_str().map(str::to_owned))
            .collect();
        // 6 generations total (`v1..v5` share 7.3.6-lim, `v6` uses 7.3.8-lim) -> only 2 slots!
        assert_eq!(slots_before.len(), 2, "expected 2 deduplicated ESP slots, got {slots_before:?}");
        assert!(
            !esp.join("blazeos/vmlinuz").exists() && !esp.join("blazeos/initramfs.img").exists(),
            "legacy flat ESP kernel copies must not duplicate active slot storage"
        );

        // Now move v7 onto `7.3.9-lim` and GC down to keep_good=1 -> old `7.3.6-lim` & `7.3.8-lim` slots pruned!
        env.seed_kernel("7.3.9-lim", b"LATEST_K739");
        txn_begin(
            &env.opts,
            &backend,
            &TxnBeginParams {
                gen_id: Some("gen-v7".into()),
                auto_migrate_v2: false,
                ..TxnBeginParams::default()
            },
        )
        .unwrap();
        txn_commit(&env.opts, &backend, &TxnCommitParams::default()).unwrap();
        mark_good(&env.opts, &backend, None, false, false).unwrap();

        gc_all(
            &env.opts,
            &backend,
            blaze_generations::gc::GcPolicy {
                keep_good: 1,
                keep_failed: 0,
            },
            false,
        )
        .unwrap();

        let slots_after: Vec<String> = fs::read_dir(&kernels_dir)
            .unwrap()
            .flatten()
            .filter(|e| e.path().is_dir())
            .filter_map(|e| e.file_name().to_str().map(str::to_owned))
            .collect();
        assert_eq!(slots_after.len(), 1, "GC must prune unreferenced ESP kernel slots: {slots_after:?}");
        assert!(slots_after[0].starts_with("7.3.9-lim-"));
    }

    #[test]
    fn limine_lifecycle_prearms_pending_and_final_trial_and_escalates_bere() {
        let env = FakeEnv::new();
        env.enable_limine();
        let backend = MockBackend::new(true);
        let esp = env.opts.resolve_esp_root();
        let conf_path = esp.join("EFI/limine/limine.conf");

        env.seed_kernel("7.3.6-lim", b"K736");
        txn_begin(
            &env.opts,
            &backend,
            &TxnBeginParams {
                gen_id: Some("gen-v1".into()),
                auto_migrate_v2: false,
                ..TxnBeginParams::default()
            },
        )
        .unwrap();
        txn_commit(&env.opts, &backend, &TxnCommitParams::default()).unwrap();
        mark_good(&env.opts, &backend, None, false, false).unwrap();

        // 1. txn_begin must pre-arm default_entry: 2 (fallback GOOD snapshot) while blaze_txn=pending.
        env.seed_kernel("7.3.8-lim", b"K738");
        txn_begin(
            &env.opts,
            &backend,
            &TxnBeginParams {
                gen_id: Some("gen-v2".into()),
                max_boot_attempts: 2,
                auto_migrate_v2: false,
                ..TxnBeginParams::default()
            },
        )
        .unwrap();
        let conf_pending = fs::read_to_string(&conf_path).unwrap();
        assert!(conf_pending.contains("remember_last_entry: no"));
        assert!(conf_pending.contains("default_entry: 2"), "pending_txn conf:\n{conf_pending}");

        // 2. txn_commit restores default_entry: 1 for TRIAL(2).
        txn_commit(&env.opts, &backend, &TxnCommitParams::default()).unwrap();
        let conf_trial = fs::read_to_string(&conf_path).unwrap();
        assert!(conf_trial.contains("default_entry: 1"), "trial commit conf:\n{conf_trial}");

        // 3. First early-userspace boot (`boot_tries` 2 -> 1): stays default_entry: 1.
        let r1 = reconcile_boot(&env.opts, &backend, &ReconcileParams::default()).unwrap();
        assert_eq!(r1.outcome, ReconcileOutcome::TrialAttemptRecorded);
        assert_eq!(r1.adapter_state.boot_tries, 1);
        let conf_try1 = fs::read_to_string(&conf_path).unwrap();
        assert!(conf_try1.contains("default_entry: 1"));

        // 4. Second (final) trial boot (`boot_tries` 1 -> 0): pre-arms default_entry: 2 so if
        //    this boot crashes before `mark-good`, the next reboot boots `gen-v1` snapshot!
        let r2 = reconcile_boot(&env.opts, &backend, &ReconcileParams::default()).unwrap();
        assert_eq!(r2.outcome, ReconcileOutcome::TrialAttemptRecorded);
        assert_eq!(r2.adapter_state.boot_tries, 0);
        let conf_try2 = fs::read_to_string(&conf_path).unwrap();
        assert!(conf_try2.contains("default_entry: 2"), "final trial attempt must pre-arm fallback:\n{conf_try2}");
        assert!(conf_try2.contains("blaze.snapshot_gen=gen-v1"));

        // 5. Simulate next reboot from snapshot (`default_entry: 2`) -> third call sees `boot_tries == 0`
        //    -> rolls back `gen-v2` to `gen-v1` and resets `default_entry: 1`.
        let r3 = reconcile_boot(&env.opts, &backend, &ReconcileParams::default()).unwrap();
        assert_eq!(r3.outcome, ReconcileOutcome::RolledBackTrialExhausted);
        assert_eq!(r3.active_generation_id.as_deref(), Some("gen-v1"));
        let conf_restored = fs::read_to_string(&conf_path).unwrap();
        assert!(conf_restored.contains("default_entry: 1"), "post-rollback conf:\n{conf_restored}");

        // 6. T9 second fault while post_rollback_guard_gen active -> switches default_entry to BERE index!
        let sync_before = sync_limine_config(&env.opts, &backend).unwrap();
        let bere_idx = sync_before.bere_entry_index;
        let err = reconcile_boot(
            &env.opts,
            &backend,
            &ReconcileParams {
                force_fail_reason: Some("second fault under Limine".into()),
                ..ReconcileParams::default()
            },
        )
        .unwrap_err();
        assert!(matches!(err, BootStateError::BereEscalation(_)));
        let conf_bere = fs::read_to_string(&conf_path).unwrap();
        assert!(
            conf_bere.contains(&format!("default_entry: {bere_idx}")),
            "T9 escalation must arm default_entry: {bere_idx}:\n{conf_bere}"
        );

        // 7. When booted from a snapshot (`root/.blaze-snapshots/gen-v1`), the nested
        //    `.blaze-snapshots` mountpoint inside that snapshot appears empty — sync must still
        //    preserve retained GOOD snapshot entries!
        let stub_target = env.opts.target_root.join("snap-stub-target");
        fs::create_dir_all(stub_target.join(".blaze-snapshots")).unwrap();
        let snap_sync = crate::limine::sync_limine_esp_and_config(
            &stub_target,
            &env.opts.boot_root,
            &esp,
            Some(&GenerationStore::new(env.opts.resolve_gen_root())),
            Some("root/.blaze-snapshots/gen-v1"),
            &env.opts.composite_adapter().load_state().unwrap(),
        )
        .unwrap();
        assert!(
            snap_sync.snapshot_entries_count >= 1,
            "snapshot boot must preserve retained GOOD snapshot entries"
        );

        // 8. A leftover `root_old_*` reported in mountinfo right after an in-place rollback must
        //    normalize back to `root` inside generated `limine.conf` entries (never reboot onto `_old_`).
        let old_mount_sync = crate::limine::sync_limine_esp_and_config(
            &env.opts.target_root,
            &env.opts.boot_root,
            &esp,
            Some(&GenerationStore::new(env.opts.resolve_gen_root())),
            Some("root_old_20261208T132950Z"),
            &env.opts.composite_adapter().load_state().unwrap(),
        )
        .unwrap();
        assert!(old_mount_sync.snapshot_entries_count >= 1);
        let conf_after_old = fs::read_to_string(&conf_path).unwrap();
        assert!(!conf_after_old.contains("root_old_"), "conf must never reference _old_ subvol:\n{conf_after_old}");
    }

    #[test]
    fn bless_boot_gates_mark_good_and_schedules_trial_reboot_only_when_appropriate() {
        let env = FakeEnv::new();
        env.seed_kernel("7.3.6-test", b"mock-kernel-payload");
        let backend = MockBackend::new(true);
        let req_dir = env.opts.target_root.join("usr/lib/blaze/health-check/required.d");
        let want_dir = env.opts.target_root.join("usr/lib/blaze/health-check/wanted.d");
        fs::create_dir_all(&req_dir).unwrap();
        fs::create_dir_all(&want_dir).unwrap();

        let ok_script = req_dir.join("10-ok");
        fs::write(&ok_script, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&ok_script, fs::Permissions::from_mode(0o755)).unwrap();

        // 1. Fresh install (no registry yet): healthy required.d -> HealthyNoGenerationYet.
        let legacy_alert = env.opts.target_root.join("run/blaze_recovery_alert");
        fs::create_dir_all(legacy_alert.parent().unwrap()).unwrap();
        fs::write(&legacy_alert, "1\n").unwrap();
        let fresh = bless_boot(&env.opts, &backend, &BlessBootParams::default()).unwrap();
        assert_eq!(fresh.outcome, BlessOutcome::HealthyNoGenerationYet);
        assert!(!fresh.reboot_scheduled);
        assert!(!legacy_alert.exists());

        // 2. Trial boot + failing required check -> blocks mark_good, keeps TRIAL, schedules reboot.
        txn_begin(&env.opts, &backend, &TxnBeginParams::default()).unwrap();
        let mut commit_p = TxnCommitParams::default();
        commit_p.run_driver_gate = false;
        let com = txn_commit(&env.opts, &backend, &commit_p).unwrap();

        let fail_script = req_dir.join("20-fail");
        fs::write(&fail_script, "#!/bin/sh\necho critical unit failed >&2\nexit 1\n").unwrap();
        fs::set_permissions(&fail_script, fs::Permissions::from_mode(0o755)).unwrap();

        reconcile_boot(&env.opts, &backend, &ReconcileParams::default()).unwrap();
        let blocked = bless_boot(&env.opts, &backend, &BlessBootParams::default()).unwrap();
        assert_eq!(blocked.outcome, BlessOutcome::FailedRequiredChecks);
        assert!(blocked.reboot_scheduled);
        assert_eq!(blocked.adapter_state.boot_success, 0);
        let store = GenerationStore::new(env.opts.resolve_gen_root());
        assert_eq!(
            store.load_manifest(&com.generation_id).unwrap().status,
            GenerationStatus::Trial
        );
        assert!(env
            .opts
            .resolve_blaze_state_dir()
            .join("health/last-system-health.json")
            .is_file());

        // 3. Fix required check + failing wanted check -> seals TRIAL -> GOOD with wanted warning.
        fs::write(&fail_script, "#!/bin/sh\nexit 0\n").unwrap();
        let warn_script = want_dir.join("10-warn");
        fs::write(&warn_script, "#!/bin/sh\necho vbox warn\nexit 1\n").unwrap();
        fs::set_permissions(&warn_script, fs::Permissions::from_mode(0o755)).unwrap();

        let sealed = bless_boot(&env.opts, &backend, &BlessBootParams::default()).unwrap();
        assert_eq!(sealed.outcome, BlessOutcome::MarkedGood);
        assert!(!sealed.reboot_scheduled);
        assert_eq!(sealed.health.wanted_warnings, 1);
        assert_eq!(
            store.load_manifest(&com.generation_id).unwrap().status,
            GenerationStatus::Good
        );

        // 4. Failing required check on steady GOOD (not trial/guard) must NOT force reboot.
        fs::write(&fail_script, "#!/bin/sh\nexit 1\n").unwrap();
        let steady_fail = bless_boot(
            &env.opts,
            &backend,
            &BlessBootParams {
                health: HealthRunOptions::default(),
                ..BlessBootParams::default()
            },
        )
        .unwrap();
        assert_eq!(steady_fail.outcome, BlessOutcome::FailedRequiredChecks);
        assert!(!steady_fail.reboot_scheduled);
    }

    #[test]
    fn scrub_offline_update_triggers_removes_dangling_symlinks_and_preserves_normal_files() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        // Dangling /system-update symlink (exact Fedora/DNF5 layout)
        std::os::unix::fs::symlink("/usr/lib/sysimage/libdnf5/offline", root.join("system-update"))
            .unwrap();
        let toml_p = root.join("usr/lib/sysimage/libdnf5/offline/offline-transaction-state.toml");
        fs::create_dir_all(toml_p.parent().unwrap()).unwrap();
        fs::write(&toml_p, "status = \"download-complete\"\n").unwrap();
        let relver_p = root.join("var/lib/blazeos/pending-system-upgrade-releasever");
        fs::create_dir_all(relver_p.parent().unwrap()).unwrap();
        fs::write(&relver_p, "46\n").unwrap();
        let keep_dir = root.join("var/lib/dnf/system-upgrade");
        fs::create_dir_all(&keep_dir).unwrap();
        let keep_file = root.join("etc/os-release");
        fs::create_dir_all(keep_file.parent().unwrap()).unwrap();
        fs::write(&keep_file, "ID=blazeos\n").unwrap();

        let removed = crate::btrfs_ops::scrub_offline_update_triggers(root);
        assert!(removed.contains(&"system-update".to_owned()));
        assert!(removed.contains(
            &"usr/lib/sysimage/libdnf5/offline/offline-transaction-state.toml".to_owned()
        ));
        assert!(removed.contains(&"var/lib/blazeos/pending-system-upgrade-releasever".to_owned()));
        assert!(fs::symlink_metadata(root.join("system-update")).is_err());
        assert!(!toml_p.exists());
        assert!(!relver_p.exists());
        // Directories and normal OS files are never deleted.
        assert!(keep_dir.is_dir());
        assert!(keep_file.is_file());
    }

    #[test]
    fn explicit_rollback_handles_pending_trial_cancel_and_steady_good_plus_fallback_kernel_validation() {
        let env = FakeEnv::new();
        env.seed_kernel("7.3.6-test", b"K736-BASE");
        let backend = MockBackend::new(true);

        // Validate path traversal guard on blaze_fallback_kernel and blaze_fallback_gen.
        let mut bad_state = BootAdapterState::default();
        bad_state.blaze_fallback_kernel = Some("../evil".into());
        assert!(bad_state.validate().is_err());
        let mut bad_gen_state = BootAdapterState::default();
        bad_gen_state.blaze_fallback_gen = Some("gen/../../evil".into());
        assert!(bad_gen_state.validate().is_err());

        // 1. Interrupted PENDING_TXN with /system-update present -> explicit rollback recovers & scrubs!
        let b1 = txn_begin(
            &env.opts,
            &backend,
            &TxnBeginParams {
                gen_id: Some("gen-pending-cancel".into()),
                max_boot_attempts: 1,
                ..TxnBeginParams::default()
            },
        )
        .unwrap();
        let base_id = b1.parent_good_id.clone().unwrap();
        assert_eq!(
            b1.adapter_state.blaze_fallback_kernel.as_deref(),
            Some("7.3.6-test")
        );
        std::os::unix::fs::symlink(
            "/usr/lib/sysimage/libdnf5/offline",
            env.opts.target_root.join("system-update"),
        )
        .unwrap();

        let r_pending = reconcile_boot(
            &env.opts,
            &backend,
            &ReconcileParams {
                explicit_rollback_requested: true,
                ..ReconcileParams::default()
            },
        )
        .unwrap();
        assert_eq!(r_pending.outcome, ReconcileOutcome::RolledBackManualRequest);
        assert_eq!(r_pending.active_generation_id.as_deref(), Some(base_id.as_str()));
        assert_eq!(r_pending.rolled_back_from.as_deref(), Some("gen-pending-cancel"));
        assert!(r_pending.reboot_recommended);
        assert_eq!(r_pending.adapter_state.blaze_txn, BootTxnFlag::Idle);
        assert_eq!(r_pending.adapter_state.boot_success, 1);
        assert!(r_pending.adapter_state.post_rollback_guard_gen.is_none());
        assert!(r_pending.adapter_state.blaze_fallback_kernel.is_none());
        assert!(fs::symlink_metadata(env.opts.target_root.join("system-update")).is_err());

        // Simulate reboot clearing /run/blaze/pending-reboot-after-swap before next transaction.
        fs::remove_file(env.opts.target_root.join("run/blaze/pending-reboot-after-swap")).unwrap();

        // 2. Active TRIAL(1) -> explicit rollback immediately returns to base_id.
        txn_begin(
            &env.opts,
            &backend,
            &TxnBeginParams {
                gen_id: Some("gen-trial-cancel".into()),
                max_boot_attempts: 1,
                ..TxnBeginParams::default()
            },
        )
        .unwrap();
        env.seed_kernel("7.3.8-test", b"K738-NEW");
        let com = txn_commit(
            &env.opts,
            &backend,
            &TxnCommitParams {
                gen_id: Some("gen-trial-cancel".into()),
                kernel: Some("7.3.8-test".into()),
                run_driver_gate: false,
                ..TxnCommitParams::default()
            },
        )
        .unwrap();
        assert_eq!(com.adapter_state.boot_tries, 1);
        assert_eq!(
            com.adapter_state.blaze_fallback_kernel.as_deref(),
            Some("7.3.6-test")
        );

        let r_trial = reconcile_boot(
            &env.opts,
            &backend,
            &ReconcileParams {
                explicit_rollback_requested: true,
                ..ReconcileParams::default()
            },
        )
        .unwrap();
        assert_eq!(r_trial.outcome, ReconcileOutcome::RolledBackManualRequest);
        assert_eq!(r_trial.active_generation_id.as_deref(), Some(base_id.as_str()));
        assert_eq!(r_trial.restored_kernel.as_deref(), Some("7.3.6-test"));
        assert!(r_trial.reboot_recommended);

        // Simulate reboot clearing /run/blaze/pending-reboot-after-swap before next transaction.
        fs::remove_file(env.opts.target_root.join("run/blaze/pending-reboot-after-swap")).unwrap();

        // 3. Complete a second GOOD generation (`gen-good-2`), plant `/system-update`:
        //    first explicit rollback cancels staged update without reverting `gen-good-2`;
        //    second explicit rollback (no `/system-update`) rolls back `gen-good-2` -> `base_id`.
        txn_begin(
            &env.opts,
            &backend,
            &TxnBeginParams {
                gen_id: Some("gen-good-2".into()),
                max_boot_attempts: 1,
                ..TxnBeginParams::default()
            },
        )
        .unwrap();
        txn_commit(
            &env.opts,
            &backend,
            &TxnCommitParams {
                gen_id: Some("gen-good-2".into()),
                kernel: Some("7.3.8-test".into()),
                run_driver_gate: false,
                ..TxnCommitParams::default()
            },
        )
        .unwrap();
        mark_good(&env.opts, &backend, Some("gen-good-2"), false, false).unwrap();

        std::os::unix::fs::symlink(
            "/usr/lib/sysimage/libdnf5/offline",
            env.opts.target_root.join("system-update"),
        )
        .unwrap();
        let r_cancel = reconcile_boot(
            &env.opts,
            &backend,
            &ReconcileParams {
                explicit_rollback_requested: true,
                ..ReconcileParams::default()
            },
        )
        .unwrap();
        assert_eq!(r_cancel.outcome, ReconcileOutcome::OfflineUpdateCancelled);
        assert_eq!(r_cancel.active_generation_id.as_deref(), Some("gen-good-2"));
        assert!(!r_cancel.reboot_recommended);
        assert!(fs::symlink_metadata(env.opts.target_root.join("system-update")).is_err());

        let r_prev = reconcile_boot(
            &env.opts,
            &backend,
            &ReconcileParams {
                explicit_rollback_requested: true,
                ..ReconcileParams::default()
            },
        )
        .unwrap();
        assert_eq!(r_prev.outcome, ReconcileOutcome::RolledBackManualRequest);
        assert_eq!(r_prev.rolled_back_from.as_deref(), Some("gen-good-2"));
        assert_eq!(r_prev.active_generation_id.as_deref(), Some(base_id.as_str()));
        assert!(r_prev.reboot_recommended);

        // 4. Single-GOOD-only (base_id is now the only GOOD generation): explicit rollback
        //    returns OfflineUpdateCancelled with reboot_recommended=false and clears counters.
        let r_only = reconcile_boot(
            &env.opts,
            &backend,
            &ReconcileParams {
                explicit_rollback_requested: true,
                ..ReconcileParams::default()
            },
        )
        .unwrap();
        assert_eq!(r_only.outcome, ReconcileOutcome::OfflineUpdateCancelled);
        assert_eq!(r_only.active_generation_id.as_deref(), Some(base_id.as_str()));
        assert!(!r_only.reboot_recommended);

        // 5. Booted from read-only snapshot with empty /.blaze-snapshots stub:
        //    explicit rollback restores GOOD root AND preserves *-0-blaze-snap-*.conf BLS entries
        //    with systemd.mask=dnf5-offline-transaction.service intact!
        let snap_bls_path = env
            .opts
            .boot_root
            .join("loader/entries")
            .join(format!("aaaabbbbccccddddeeeeffff11112222-0-blaze-snap-{base_id}.conf"));
        assert!(snap_bls_path.is_file(), "pre-condition: snapshot BLS entry exists");
        let snap_bls_txt = fs::read_to_string(&snap_bls_path).unwrap();
        assert!(
            snap_bls_txt.contains("systemd.mask=dnf5-offline-transaction.service"),
            "snapshot BLS must mask offline update unit:\n{snap_bls_txt}"
        );

        let snap_stub_target = env.opts.target_root.join("ro-snap-stub");
        fs::create_dir_all(snap_stub_target.join(".blaze-snapshots")).unwrap();
        fs::create_dir_all(snap_stub_target.join("etc")).unwrap();
        fs::write(
            snap_stub_target.join("etc/machine-id"),
            "aaaabbbbccccddddeeeeffff11112222\n",
        )
        .unwrap();
        let mut snap_opts = env.opts.clone();
        snap_opts.gen_root = Some(env.opts.resolve_gen_root());
        snap_opts.blaze_state_dir = Some(env.opts.resolve_blaze_state_dir());
        snap_opts.target_root = snap_stub_target;
        let mut snap_backend = MockBackend::new(true);
        snap_backend.root_subvol = format!("root/.blaze-snapshots/{base_id}");

        let r_snap = reconcile_boot(
            &snap_opts,
            &snap_backend,
            &ReconcileParams {
                explicit_rollback_requested: true,
                ..ReconcileParams::default()
            },
        )
        .unwrap();
        assert_eq!(r_snap.outcome, ReconcileOutcome::RolledBackManualRequest);
        assert!(r_snap.booted_from_snapshot);
        assert!(r_snap.reboot_recommended);
        assert!(
            snap_bls_path.is_file(),
            "snapshot-boot rollback must NOT delete snapshot BLS entries when /.blaze-snapshots is an empty stub"
        );

        // 6. Post-rollback pre-reboot `root_old_*` mount (empty /.blaze-snapshots) must ALSO
        //    preserve snapshot BLS entries and normalize subvol back to `root`.
        let store_ref = GenerationStore::new(env.opts.resolve_gen_root());
        crate::btrfs_ops::sync_snapshot_bls_entries(
            &snap_opts.target_root,
            &env.opts.boot_root,
            Some("root_old_20261211T050000Z"),
            &store_ref,
        )
        .unwrap();
        assert!(
            snap_bls_path.is_file(),
            "root_old_* pre-reboot sync must NOT delete snapshot BLS entries"
        );
        let bls_after_old = fs::read_to_string(&snap_bls_path).unwrap();
        assert!(
            !bls_after_old.contains("root_old_"),
            "root_old_* must normalize to root in BLS entry:\n{bls_after_old}"
        );
        assert!(bls_after_old.contains("rootflags=subvol=root/.blaze-snapshots/"));
    }

    #[test]
    fn grubenv_apply_patch_reclaims_unsets_before_sets_and_rejects_1024_overflow() {
        let dir = TempDir::new().unwrap();
        let grub_path = dir.path().join("grubenv");
        let adapter = GrubenvAdapter::new(grub_path);

        // Fill near capacity (~900 bytes), then simultaneously unset the large key and set a new key.
        let big_val = "x".repeat(860);
        adapter.apply_patch(&[("old_blob", &big_val)], &[]).unwrap();

        let replacement = "y".repeat(300);
        let after = adapter
            .apply_patch(&[("new_blob", &replacement)], &["old_blob"])
            .unwrap();
        assert!(!after.contains_key("old_blob"));
        assert_eq!(after.get("new_blob").map(String::as_str), Some(replacement.as_str()));

        // Overlapping key in both unsets and sets must end up with the set value (unset-before-set).
        let overlap = adapter
            .apply_patch(&[("overlap_k", "final")], &["overlap_k"])
            .unwrap();
        assert_eq!(overlap.get("overlap_k").map(String::as_str), Some("final"));

        // Exceeding 1024 bytes must fail cleanly before mutating grubenv.
        let huge = "z".repeat(1020);
        assert!(adapter.apply_patch(&[("too_big", &huge)], &[]).is_err());
    }

    #[test]
    fn limine_snapshot_boot_rollback_preserves_esp_slots_and_snapshot_entries() {
        let env = FakeEnv::new();
        let esp = env.opts.boot_root.join("efi");
        fs::create_dir_all(esp.join("EFI/limine")).unwrap();
        fs::write(esp.join("EFI/limine/BOOTX64.EFI"), b"MOCK-LIMINE").unwrap();
        fs::create_dir_all(env.opts.target_root.join("etc")).unwrap();
        fs::write(env.opts.target_root.join("etc/blazeos-bootloader-choice"), "limine\n").unwrap();

        let mut opts = env.opts.clone();
        opts.esp_root = Some(esp.clone());
        opts.bootloader_override = Some(BootloaderKind::LimineDegraded);
        env.seed_kernel("7.3.6-limsnap", b"LIMINE-GOOD-K");
        let backend = MockBackend::new(true);

        let b1 = txn_begin(
            &opts,
            &backend,
            &TxnBeginParams {
                gen_id: Some("gen-lim-trial".into()),
                max_boot_attempts: 1,
                ..TxnBeginParams::default()
            },
        )
        .unwrap();
        let base_id = b1.parent_good_id.clone().unwrap();

        // Simulate booting from the read-only fallback snapshot with an empty /.blaze-snapshots stub.
        let stub_target = env.opts.target_root.join("limine-ro-snap-stub");
        fs::create_dir_all(stub_target.join(".blaze-snapshots")).unwrap();
        fs::create_dir_all(stub_target.join("etc")).unwrap();
        fs::write(stub_target.join("etc/blazeos-bootloader-choice"), "limine\n").unwrap();
        fs::write(
            stub_target.join("etc/machine-id"),
            "aaaabbbbccccddddeeeeffff11112222\n",
        )
        .unwrap();

        let mut snap_opts = opts.clone();
        snap_opts.gen_root = Some(opts.resolve_gen_root());
        snap_opts.blaze_state_dir = Some(opts.resolve_blaze_state_dir());
        snap_opts.target_root = stub_target;
        let mut snap_backend = MockBackend::new(true);
        snap_backend.root_subvol = format!("root/.blaze-snapshots/{base_id}");

        let rec = reconcile_boot(
            &snap_opts,
            &snap_backend,
            &ReconcileParams {
                explicit_rollback_requested: true,
                ..ReconcileParams::default()
            },
        )
        .unwrap();
        assert_eq!(rec.outcome, ReconcileOutcome::RolledBackManualRequest);
        assert!(rec.booted_from_snapshot);
        assert!(rec.reboot_recommended);

        let lim_conf = fs::read_to_string(esp.join("EFI/limine/limine.conf")).unwrap();
        assert!(
            lim_conf.contains(&format!("blaze.snapshot_gen={base_id}")),
            "Limine snapshot-boot rollback must preserve GOOD snapshot entries:\n{lim_conf}"
        );
        assert!(
            lim_conf.contains("systemd.mask=dnf5-offline-transaction.service"),
            "Limine snapshot entries must mask offline-update units:\n{lim_conf}"
        );
    }

    #[test]
    fn explicit_rollback_cancels_staged_update_on_non_btrfs_and_pre_registry_roots() {
        // Non-Btrfs root with staged /system-update
        let env_ext4 = FakeEnv::new();
        std::os::unix::fs::symlink(
            "/usr/lib/sysimage/libdnf5/offline",
            env_ext4.opts.target_root.join("system-update"),
        )
        .unwrap();
        let ext4_backend = MockBackend::new(false);
        let r_ext4 = reconcile_boot(
            &env_ext4.opts,
            &ext4_backend,
            &ReconcileParams {
                explicit_rollback_requested: true,
                ..ReconcileParams::default()
            },
        )
        .unwrap();
        assert_eq!(r_ext4.outcome, ReconcileOutcome::OfflineUpdateCancelled);
        assert!(!r_ext4.reboot_recommended);
        assert!(fs::symlink_metadata(env_ext4.opts.target_root.join("system-update")).is_err());

        // Pre-registry Btrfs root (no registry.json yet) with staged /system-update
        let env_pre = FakeEnv::new();
        std::os::unix::fs::symlink(
            "/usr/lib/sysimage/libdnf5/offline",
            env_pre.opts.target_root.join("system-update"),
        )
        .unwrap();
        let btrfs_backend = MockBackend::new(true);
        let r_pre = reconcile_boot(
            &env_pre.opts,
            &btrfs_backend,
            &ReconcileParams {
                explicit_rollback_requested: true,
                ..ReconcileParams::default()
            },
        )
        .unwrap();
        assert_eq!(r_pre.outcome, ReconcileOutcome::OfflineUpdateCancelled);
        assert!(!r_pre.reboot_recommended);
        assert!(fs::symlink_metadata(env_pre.opts.target_root.join("system-update")).is_err());
    }

    use std::path::PathBuf;
}
