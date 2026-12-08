//! BlazeOS Sprint 1 Stage 4 bootloader-independent boot state machine and transaction coordinator.

pub mod adapter;
pub mod btrfs_ops;
pub mod error;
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
        BootloaderAdapter, CompositeBootAdapter, GrubenvAdapter, GRUBENV_SIZE,
    };
    use crate::btrfs_ops::{BtrfsRootInfo, LeftoverSubvolEntry, SwapMode};
    use crate::error::{
        BootStateError, EXIT_BERE_ESCALATION, EXIT_DOMAIN_ERR, EXIT_PERMISSION_DENIED,
    };
    use crate::machine::{
        ensure_mutate_allowed_for_euid, manual_rollback, mark_good, reconcile_boot, txn_begin,
        txn_commit, BootStateOptions, ReconcileOutcome, ReconcileParams, RootBackend,
        TxnBeginOutcome, TxnBeginParams, TxnCommitParams,
    };

    struct MockBackend {
        swaps: RefCell<Vec<(String, String, SwapMode)>>,
        cleanup_calls: RefCell<u32>,
        supported: bool,
    }

    impl MockBackend {
        fn new(supported: bool) -> Self {
            Self {
                swaps: RefCell::new(Vec::new()),
                cleanup_calls: RefCell::new(0),
                supported,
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
                root_subvol: "root".into(),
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

            let opts = BootStateOptions {
                target_root: root,
                boot_root: boot.clone(),
                gen_root: None,
                blaze_state_dir: None,
                dracut_state_dir: tmp.path().join("dracut-state"),
                grubenv_path: Some(boot.join("grub2/grubenv")),
                btrfs_device: Some("/dev/vdc".into()),
            };
            Self { _tmp: tmp, opts }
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
        reconcile_boot(
            &env.opts,
            &backend,
            &ReconcileParams {
                force_fail_reason: Some("broken boot".into()),
                ..ReconcileParams::default()
            },
        )
        .unwrap();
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

    use std::path::PathBuf;
}
