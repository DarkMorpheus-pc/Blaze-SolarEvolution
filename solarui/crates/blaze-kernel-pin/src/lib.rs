//! BlazeOS Sprint 1 Stage 3 kernel artifact pinning, driver gate, and hash-gated dracut library.

pub mod archive;
pub mod bls;
pub mod budget;
pub mod dracut;
pub mod driver_gate;
pub mod error;

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::path::Path;
    use std::process::Command;

    use blaze_generations::gc::GcPolicy;
    use blaze_generations::manifest::{GenerationReason, GenerationStatus, KernelArtifact};
    use blaze_generations::registry::{CreateGenerationParams, GenerationStore};
    use tempfile::TempDir;

    use crate::archive::{
        archive_root, ensure_mutate_allowed_for_euid, gc_prune, pin_generation,
        pin_retained_pre_transaction, sha256_file, verify_or_repair_pinned, PinOptions,
        VerifyOutcome,
    };
    use crate::bls::render_pinned_bls_entry;
    use crate::budget::{
        evaluate_boot_budget, DEFAULT_BOOT_FLOOR_BYTES, DEFAULT_ESTIMATED_KERNEL_BYTES,
    };
    use crate::dracut::{compute_dracut_input_hash, dracut_sync};
    use crate::driver_gate::{run_driver_gate, DriverGateConfig};
    use crate::error::PinError;

    struct FakeEnv {
        _tmp: TempDir,
        opts: PinOptions,
    }

    impl FakeEnv {
        fn new() -> Self {
            let tmp = TempDir::new().unwrap();
            let target_root = tmp.path().join("target");
            let boot_root = tmp.path().join("boot");
            let gen_root = tmp.path().join("gen");
            let state_dir = tmp.path().join("state");
            fs::create_dir_all(&target_root).unwrap();
            fs::create_dir_all(boot_root.join("loader/entries")).unwrap();
            fs::create_dir_all(&state_dir).unwrap();
            let opts = PinOptions {
                target_root,
                boot_root,
                gen_root: Some(gen_root),
                state_dir,
            };
            let store = GenerationStore::new(opts.gen_root.clone().unwrap());
            store.init(2).unwrap();
            Self { _tmp: tmp, opts }
        }

        fn seed_kernel(&self, kver: &str, payload: &[u8]) {
            let mod_dir = self.opts.target_root.join(format!("lib/modules/{kver}"));
            fs::create_dir_all(&mod_dir).unwrap();
            fs::write(mod_dir.join("vmlinuz"), payload).unwrap();
            fs::write(self.opts.boot_root.join(format!("vmlinuz-{kver}")), payload).unwrap();
            let mut init_bytes = b"INITRD-".to_vec();
            init_bytes.extend_from_slice(payload);
            fs::write(
                self.opts.boot_root.join(format!("initramfs-{kver}.img")),
                init_bytes,
            )
            .unwrap();
            fs::write(
                self.opts
                    .boot_root
                    .join(format!("loader/entries/test-{kver}.conf")),
                format!(
                    "title BlazeOS ({kver})\nversion {kver}\nlinux /vmlinuz-{kver}\ninitrd /amd-ucode.img /initramfs-{kver}.img\noptions root=UUID=123 rootflags=subvol=root\nid test-{kver}\n"
                ),
            )
            .unwrap();
        }

        fn create_gen(&self, id: &str, kver: &str, target_status: GenerationStatus) {
            let store = GenerationStore::new(self.opts.gen_root.clone().unwrap());
            let initial_artifacts = if matches!(target_status, GenerationStatus::Trial | GenerationStatus::Good) {
                vec![KernelArtifact {
                    version: kver.into(),
                    vmlinuz_path: self
                        .opts
                        .boot_root
                        .join(format!("vmlinuz-{kver}"))
                        .display()
                        .to_string(),
                    vmlinuz_sha256: "0".repeat(64),
                    initramfs_path: self
                        .opts
                        .boot_root
                        .join(format!("initramfs-{kver}.img"))
                        .display()
                        .to_string(),
                    initramfs_sha256: "0".repeat(64),
                    bls_entry_id: format!("test-{kver}"),
                }]
            } else {
                Vec::new()
            };
            store
                .create_generation(CreateGenerationParams {
                    id: id.into(),
                    parent_id: None,
                    layout_version: Some(2),
                    reason: GenerationReason::DnfOfflineUpgrade,
                    max_boot_attempts: 2,
                    root_snapshot: format!(".blaze-snapshots/{id}"),
                    excluded_subvolumes: vec!["/home".into(), "/var/log".into()],
                    artifacts: initial_artifacts,
                    active_kernel: Some(kver.into()),
                    package_set_sha256: None,
                    blaze_packages: BTreeMap::new(),
                    ai_transaction_id: None,
                    notes: None,
                })
                .unwrap();
            match target_status {
                GenerationStatus::Staging => {}
                GenerationStatus::PendingTxn => {
                    store
                        .transition(id, GenerationStatus::PendingTxn, None)
                        .unwrap();
                }
                GenerationStatus::Trial => {
                    store
                        .transition(id, GenerationStatus::PendingTxn, None)
                        .unwrap();
                    store.transition(id, GenerationStatus::Trial, None).unwrap();
                }
                GenerationStatus::Good => {
                    store
                        .transition(id, GenerationStatus::PendingTxn, None)
                        .unwrap();
                    store.transition(id, GenerationStatus::Trial, None).unwrap();
                    store.transition(id, GenerationStatus::Good, None).unwrap();
                }
                GenerationStatus::Bad => {
                    store.transition(id, GenerationStatus::Bad, None).unwrap();
                }
                GenerationStatus::RolledBack => {
                    unreachable!()
                }
            }
        }
    }

    fn write_exec_script(dir: &Path, name: &str, body: &str) -> std::path::PathBuf {
        let p = dir.join(name);
        fs::write(&p, body).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[test]
    fn boot_budget_enforces_floor_plus_new_kernel_with_exact_turkish_refusal() {
        let gib = 1024 * 1024 * 1024;
        let mib = 1024 * 1024;
        let rep = evaluate_boot_budget(
            Path::new("/boot"),
            gib,
            DEFAULT_BOOT_FLOOR_BYTES,
            DEFAULT_ESTIMATED_KERNEL_BYTES,
        )
        .unwrap();
        assert_eq!(rep.required_mib, 460);

        let err = evaluate_boot_budget(
            Path::new("/boot"),
            300 * mib,
            DEFAULT_BOOT_FLOOR_BYTES,
            DEFAULT_ESTIMATED_KERNEL_BYTES,
        )
        .unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("Gerekli: 460 MiB"));
        assert!(msg.contains("Mevcut: 300 MiB"));
        assert!(msg.contains("blaze-gen gc"));
    }

    #[test]
    fn bls_rewriter_preserves_microcode_prefix_and_synthesizes_fallback() {
        let env = FakeEnv::new();
        env.seed_kernel("7.3.8-300.fc45.x86_64", b"KERNEL-BYTES");
        let (bls_id, rendered) = render_pinned_bls_entry(
            &env.opts.boot_root,
            &env.opts.target_root,
            "gen-101",
            "7.3.8-300.fc45.x86_64",
        )
        .unwrap();
        assert_eq!(bls_id, "blaze-gen-gen-101-7.3.8-300.fc45.x86_64");
        assert!(
            rendered.contains("linux /blaze-generations/gen-101/vmlinuz-7.3.8-300.fc45.x86_64"),
            "rendered:\n{rendered}"
        );
        assert!(
            rendered.contains(
                "initrd /amd-ucode.img /blaze-generations/gen-101/initramfs-7.3.8-300.fc45.x86_64.img"
            ),
            "rendered:\n{rendered}"
        );
        assert!(rendered.contains(&format!("id {bls_id}")));

        // Synthesizes valid entry when template is absent
        fs::create_dir_all(env.opts.target_root.join("etc/kernel")).unwrap();
        fs::write(
            env.opts.target_root.join("etc/kernel/cmdline"),
            "quiet rhgb rootflags=subvol=root\n",
        )
        .unwrap();
        let (syn_id, syn) = render_pinned_bls_entry(
            &env.opts.boot_root,
            &env.opts.target_root,
            "gen-102",
            "7.9.0-fallback",
        )
        .unwrap();
        assert_eq!(syn_id, "blaze-gen-gen-102-7.9.0-fallback");
        assert!(syn.contains("options quiet rhgb rootflags=subvol=root"));
    }

    #[test]
    fn hardlink_pinning_tamper_donor_healing_and_unrepairable_failure() {
        let env = FakeEnv::new();
        let kver = "7.3.8-300.fc45.x86_64";
        let payload = vec![b'K'; 4096];
        env.seed_kernel(kver, &payload);
        env.create_gen("gen-01", kver, GenerationStatus::Good);
        env.create_gen("gen-02", kver, GenerationStatus::Good);

        let pre = pin_retained_pre_transaction(&env.opts, None).unwrap();
        assert_eq!(pre.pinned_generations, vec!["gen-01", "gen-02"]);

        let v1 = archive_root(&env.opts.boot_root).join(format!("gen-01/vmlinuz-{kver}"));
        let v2 = archive_root(&env.opts.boot_root).join(format!("gen-02/vmlinuz-{kver}"));
        let m1 = fs::metadata(&v1).unwrap();
        let m2 = fs::metadata(&v2).unwrap();
        assert_eq!(m1.dev(), m2.dev());
        assert_eq!(m1.ino(), m2.ino());
        assert!(m1.nlink() >= 3); // /boot/vmlinuz + gen-01 + gen-02

        assert_eq!(
            verify_or_repair_pinned(&env.opts, "gen-01")
                .unwrap()
                .outcome,
            VerifyOutcome::Verified
        );

        // Corrupt /boot/vmlinuz in-place (affects all hardlinks), while /lib/modules/<kver>/vmlinuz stays clean!
        let tampered = vec![b'X'; 4096];
        fs::write(env.opts.boot_root.join(format!("vmlinuz-{kver}")), &tampered).unwrap();
        let rep = verify_or_repair_pinned(&env.opts, "gen-01").unwrap();
        assert_eq!(rep.outcome, VerifyOutcome::RepairedViaCopy);
        assert_eq!(
            fs::metadata(&v1).unwrap().nlink(),
            1,
            "repaired file must have an isolated inode"
        );
        assert_ne!(fs::metadata(&v1).unwrap().ino(), m1.ino());
        assert_eq!(
            sha256_file(&v1).unwrap(),
            sha256_file(&env.opts.target_root.join(format!("lib/modules/{kver}/vmlinuz"))).unwrap()
        );

        // Delete clean donor & corrupt archived initramfs -> unrepairable IntegrityMismatch
        fs::remove_file(env.opts.boot_root.join(format!("initramfs-{kver}.img"))).unwrap();
        let gen2_initrd =
            archive_root(&env.opts.boot_root).join(format!("gen-02/initramfs-{kver}.img"));
        fs::write(&gen2_initrd, b"CORRUPT").unwrap();
        let err = verify_or_repair_pinned(&env.opts, "gen-02").unwrap_err();
        assert!(matches!(err, PinError::IntegrityMismatch { .. }));
    }

    #[test]
    fn driver_gate_blocks_critical_and_mok_failures_and_allows_optional_failure() {
        let env = FakeEnv::new();
        let prev = "7.3.7-300.fc45.x86_64";
        let next = "7.3.8-300.fc45.x86_64";
        env.seed_kernel(prev, b"OLD");
        env.seed_kernel(next, b"NEW");
        env.create_gen("gen-new", next, GenerationStatus::PendingTxn);

        // Install akmod-nvidia and akmod-VirtualBox markers + NVIDIA PCI GPU
        fs::create_dir_all(env.opts.target_root.join("usr/src/akmods")).unwrap();
        fs::write(
            env.opts
                .target_root
                .join("usr/src/akmods/nvidia-kmod.latest"),
            "",
        )
        .unwrap();
        fs::write(
            env.opts
                .target_root
                .join("usr/src/akmods/VirtualBox-kmod.latest"),
            "",
        )
        .unwrap();

        let pci_dir = env._tmp.path().join("pci/gpu0");
        fs::create_dir_all(&pci_dir).unwrap();
        fs::write(pci_dir.join("vendor"), "0x10de\n").unwrap();
        fs::write(pci_dir.join("class"), "0x030000\n").unwrap();

        let bin_dir = env._tmp.path().join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        let grubby_log = env._tmp.path().join("grubby.log");

        let mok_disabled = write_exec_script(
            &bin_dir,
            "mok-disabled",
            "#!/bin/sh\necho 'SecureBoot disabled'\n",
        );
        let grubby = write_exec_script(
            &bin_dir,
            "grubby",
            &format!("#!/bin/sh\necho \"$*\" >> {}\n", grubby_log.display()),
        );
        // Even if akmods exits 0 without building nvidia.ko, gate MUST catch missing nvidia.ko!
        let akmods_noop = write_exec_script(&bin_dir, "akmods-noop", "#!/bin/sh\nexit 0\n");

        let mut cfg = DriverGateConfig {
            new_kernel: next.into(),
            prev_kernel: Some(prev.into()),
            gen_id: Some("gen-new".into()),
            akmods_bin: akmods_noop.clone(),
            mokutil_bin: mok_disabled.clone(),
            grubby_bin: grubby.clone(),
            pci_devices_dir: env._tmp.path().join("pci"),
            critical_overrides: Vec::new(),
        };

        let err = run_driver_gate(&env.opts, &cfg).unwrap_err();
        assert!(matches!(err, PinError::DriverGateBlocked { .. }));
        assert!(fs::read_to_string(&grubby_log)
            .unwrap()
            .contains(&format!("--set-default={}", env.opts.boot_root.join(format!("vmlinuz-{prev}")).display())));
        let store = GenerationStore::new(env.opts.gen_root.clone().unwrap());
        let failed_m = store.load_manifest("gen-new").unwrap();
        assert_eq!(failed_m.status, GenerationStatus::Bad);
        assert!(failed_m
            .notes
            .as_deref()
            .unwrap_or("")
            .contains("DRIVER_FAILED"));

        // Secure Boot enabled with unenrolled MOK key -> blocks BEFORE invoking akmods.
        // Note: upstream `mokutil --test-key` exits 0 with "<cert> is not enrolled" when unenrolled.
        fs::create_dir_all(env.opts.target_root.join("etc/pki/akmods/certs")).unwrap();
        fs::write(
            env.opts.target_root.join("etc/pki/akmods/certs/public_key.der"),
            b"DER-MOK-CERT",
        )
        .unwrap();
        env.create_gen("gen-sb", next, GenerationStatus::PendingTxn);
        let mok_sb_fail = write_exec_script(
            &bin_dir,
            "mok-sb-fail",
            "#!/bin/sh\nif [ \"$1\" = \"--sb-state\" ]; then echo 'SecureBoot enabled'; exit 0; fi\necho 'public_key.der is not enrolled'\nexit 0\n",
        );
        cfg.gen_id = Some("gen-sb".into());
        cfg.mokutil_bin = mok_sb_fail;
        let err = run_driver_gate(&env.opts, &cfg).unwrap_err();
        assert!(matches!(err, PinError::DriverGateBlocked { .. }));
        assert_eq!(
            store.load_manifest("gen-sb").unwrap().status,
            GenerationStatus::Bad
        );

        // Critical nvidia builds nvidia.ko.xz while optional VirtualBox fails, AND Secure Boot
        // reports "<cert> is already enrolled" with upstream exit status 1 -> passes MOK + gate!
        env.create_gen("gen-opt", next, GenerationStatus::PendingTxn);
        let mok_sb_enrolled = write_exec_script(
            &bin_dir,
            "mok-sb-enrolled",
            "#!/bin/sh\nif [ \"$1\" = \"--sb-state\" ]; then echo 'SecureBoot enabled'; exit 0; fi\necho 'public_key.der is already enrolled'\nexit 1\n",
        );
        let akmods_nv_only = write_exec_script(
            &bin_dir,
            "akmods-nv",
            &format!(
                "#!/bin/sh\nmkdir -p {mod_dir}/extra/nvidia\ntouch {mod_dir}/extra/nvidia/nvidia.ko.xz\nexit 0\n",
                mod_dir = env.opts.target_root.join(format!("lib/modules/{next}")).display()
            ),
        );
        cfg.gen_id = Some("gen-opt".into());
        cfg.mokutil_bin = mok_sb_enrolled;
        cfg.akmods_bin = akmods_nv_only;
        let ok_rep = run_driver_gate(&env.opts, &cfg).unwrap();
        assert!(!ok_rep.blocked);
        assert!(ok_rep.secure_boot_enabled);
        assert_eq!(ok_rep.mok_enrolled, Some(true));
        assert!(ok_rep.optional_failures.iter().any(|s| s.contains("VirtualBox")));
    }

    #[test]
    fn dracut_hash_gate_matches_spec_shell_hash_and_skips_unchanged_rebuilds() {
        let env = FakeEnv::new();
        let kver = "7.3.8-300.fc45.x86_64";
        env.seed_kernel(kver, b"KERNEL");

        fs::create_dir_all(env.opts.target_root.join("etc/plymouth")).unwrap();
        fs::create_dir_all(env.opts.target_root.join("usr/share/plymouth/themes/blazeos")).unwrap();
        fs::create_dir_all(env.opts.target_root.join("usr/lib/dracut/modules.d/99blaze-bere")).unwrap();
        fs::write(
            env.opts.target_root.join("etc/plymouth/plymouthd.conf"),
            "Theme=blazeos\n",
        )
        .unwrap();
        fs::write(
            env.opts
                .target_root
                .join("usr/share/plymouth/themes/blazeos/blazeos.script"),
            "Window.SetBackgroundTopColor(0,0,0);\n",
        )
        .unwrap();
        fs::write(
            env.opts
                .target_root
                .join("usr/lib/dracut/modules.d/99blaze-bere/module-setup.sh"),
            "#!/bin/sh\ncheck() { return 0; }\n",
        )
        .unwrap();

        // Cross-check exact Rust digest against spec shell computation
        let rust_hash = compute_dracut_input_hash(&env.opts.target_root).unwrap();
        let shell_out = Command::new("/usr/bin/bash")
            .arg("-c")
            .arg(
                r#"set -euo pipefail
cd "$1"
LC_ALL=C
for _p in \
    etc/dracut.conf \
    etc/dracut.conf.d \
    etc/kernel/cmdline \
    etc/modules-load.d/blazeos-uinput.conf \
    etc/plymouth/plymouthd.conf \
    etc/udev/rules.d/99-blaze-recovery-vault.rules \
    usr/bin/blaze-death-screen \
    usr/bin/blaze-recovery \
    usr/lib/dracut/modules.d/99blaze-bere \
    usr/lib/modprobe.d/blazeos-usb-quirks.conf \
    usr/share/plymouth/plymouthd.defaults \
    usr/share/plymouth/themes/blazeos; do
    [ -e "$_p" ] || continue
    find "$_p" -type f 2>/dev/null || :
done | LC_ALL=C sort -u | while IFS= read -r _f; do
    [ -n "$_f" ] || continue
    sha256sum -- "$_f" | sed "s|  |  /|"
done | sha256sum | awk '{print $1}'
"#,
            )
            .arg("parity")
            .arg(&env.opts.target_root)
            .output()
            .unwrap();
        assert!(shell_out.status.success());
        let shell_hash = String::from_utf8_lossy(&shell_out.stdout).trim().to_owned();
        assert_eq!(rust_hash, shell_hash);

        let dracut_counter = env._tmp.path().join("dracut.count");
        let bin_dir = env._tmp.path().join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        let fake_dracut = write_exec_script(
            &bin_dir,
            "fake-dracut",
            &format!(
                "#!/bin/sh\necho 1 >> {cnt}\nout=\"$2\"\nprintf 'NEW-INITRD-%s' \"$(wc -l < {cnt})\" > \"${{out}}.tmp\"\nmv -f \"${{out}}.tmp\" \"$out\"\n",
                cnt = dracut_counter.display()
            ),
        );

        let r1 = dracut_sync(&env.opts, false, Some(&fake_dracut), &[]).unwrap();
        assert_eq!(r1.rebuilt_kernels, vec![kver]);
        assert!(r1.skipped_kernels.is_empty());

        // Second sync with unchanged inputs skips dracut cleanly
        let r2 = dracut_sync(&env.opts, false, Some(&fake_dracut), &[]).unwrap();
        assert!(r2.rebuilt_kernels.is_empty());
        assert_eq!(r2.skipped_kernels, vec![kver]);

        // Modifying plymouthd.conf invalidates hash and triggers rebuild
        fs::write(
            env.opts.target_root.join("etc/plymouth/plymouthd.conf"),
            "Theme=blazeos\nDeviceTimeout=4\n",
        )
        .unwrap();
        let r3 = dracut_sync(&env.opts, false, Some(&fake_dracut), &[]).unwrap();
        assert_eq!(r3.rebuilt_kernels, vec![kver]);
        assert_eq!(fs::read_to_string(&dracut_counter).unwrap().lines().count(), 2);
    }

    #[test]
    fn gc_prune_protects_active_pinned_trial_and_removes_surplus_and_orphans() {
        let env = FakeEnv::new();
        let kver = "7.3.8-300.fc45.x86_64";
        env.seed_kernel(kver, &[b'B'; 8192]);

        for id in ["g1", "g2", "g3", "g4", "g5"] {
            env.create_gen(id, kver, GenerationStatus::Good);
            std::thread::sleep(std::time::Duration::from_millis(20));
            pin_generation(&env.opts, id, kver, true).unwrap();
        }
        env.create_gen("trial-1", kver, GenerationStatus::Trial);
        pin_generation(&env.opts, "trial-1", kver, true).unwrap();

        // Add an orphan archive directory not in registry.json
        fs::create_dir_all(archive_root(&env.opts.boot_root).join("orphan-dir")).unwrap();
        fs::write(
            archive_root(&env.opts.boot_root).join("orphan-dir/blob.bin"),
            vec![0u8; 2048],
        )
        .unwrap();

        let rep = gc_prune(
            &env.opts,
            GcPolicy {
                keep_good: 4,
                keep_failed: 2,
            },
            false,
        )
        .unwrap();
        assert_eq!(rep.deleted_generations, vec!["g1"]);
        assert_eq!(rep.orphan_archives_deleted, vec!["orphan-dir"]);
        assert!(rep.kept_generations.contains(&"g5".into()));
        assert!(rep.kept_generations.contains(&"trial-1".into()));
        assert!(!archive_root(&env.opts.boot_root).join("g1").exists());
        assert!(!archive_root(&env.opts.boot_root).join("orphan-dir").exists());
        assert!(archive_root(&env.opts.boot_root).join("g5").exists());

        // Non-root live /boot mutation guard (exit 77 path)
        assert!(matches!(
            ensure_mutate_allowed_for_euid(&PinOptions::default(), 1000),
            Err(PinError::PermissionDenied(_))
        ));
    }

    #[test]
    fn find_bls_template_ignores_snapshot_and_rollback_entries() {
        use crate::bls::find_bls_template;
        let env = FakeEnv::new();
        let entries = env.opts.boot_root.join("loader/entries");
        let kver = "7.3.8-300.fc45.x86_64";
        let mid = "00112233445566778899aabbccddeeff";
        fs::write(
            entries.join(format!("{mid}-0-blaze-snap-gen-v1.conf")),
            format!("title Snap\nlinux /vmlinuz-{kver}\n"),
        )
        .unwrap();
        fs::write(
            entries.join("0-blaze-snap-gen-v1.conf"),
            format!("title Snap2\nlinux /vmlinuz-{kver}\n"),
        )
        .unwrap();
        fs::write(
            entries.join("blaze-rollback-gen-v1.conf"),
            format!("title RB\nlinux /vmlinuz-{kver}\n"),
        )
        .unwrap();
        assert!(find_bls_template(&env.opts.boot_root, kver).is_none());

        let expected = entries.join(format!("{mid}-{kver}.conf"));
        fs::write(&expected, format!("title Live\nlinux /vmlinuz-{kver}\n")).unwrap();
        assert_eq!(find_bls_template(&env.opts.boot_root, kver), Some(expected));
    }

    #[test]
    fn dracut_sync_preserves_older_kernel_hardlinks_and_guards_boot_headroom() {
        use crate::dracut::{
            compare_kver_natural, dracut_sync_with_avail_override, has_dracut_rebuild_headroom,
        };

        // Strict total-order transitivity & large-digit handling
        assert_eq!(
            compare_kver_natural("7.3.10-300.fc45.x86_64", "7.3.9-300.fc45.x86_64"),
            std::cmp::Ordering::Greater
        );
        let mut versions = vec![
            "7.3.1b",
            "7.3.01",
            "7.3.1a",
            "7.3.10",
            "7.3.9",
            "7.3.100000000000000000000000",
            "7.3.99999999999999999999999",
        ];
        versions.sort_by(|a, b| compare_kver_natural(a, b));
        assert_eq!(
            versions,
            vec![
                "7.3.01",
                "7.3.1a",
                "7.3.1b",
                "7.3.9",
                "7.3.10",
                "7.3.99999999999999999999999",
                "7.3.100000000000000000000000",
            ]
        );

        // Headroom rules for nlink > 1, nlink <= 1, and cur_size == 0
        assert!(has_dracut_rebuild_headroom(0, 0, 2));
        assert!(!has_dracut_rebuild_headroom(400 * 1024 * 1024, 176 * 1024 * 1024, 2));
        assert!(has_dracut_rebuild_headroom(700 * 1024 * 1024, 176 * 1024 * 1024, 2));
        assert!(!has_dracut_rebuild_headroom(300 * 1024 * 1024, 176 * 1024 * 1024, 1));
        assert!(has_dracut_rebuild_headroom(430 * 1024 * 1024, 176 * 1024 * 1024, 1));

        let env = FakeEnv::new();
        let old_kver = "7.3.8-300.fc45.x86_64";
        let new_kver = "7.3.10-300.fc45.x86_64";
        env.seed_kernel(old_kver, b"OLD-K");
        env.seed_kernel(new_kver, b"NEW-K");

        env.create_gen("g-old", old_kver, GenerationStatus::Good);
        pin_generation(&env.opts, "g-old", old_kver, false).unwrap();
        let old_meta_before =
            fs::metadata(env.opts.boot_root.join(format!("initramfs-{old_kver}.img"))).unwrap();
        assert_eq!(old_meta_before.nlink(), 2);
        let old_ino_before = old_meta_before.ino();

        let bin_dir = env._tmp.path().join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        let fake_dracut = write_exec_script(
            &bin_dir,
            "fake-dracut",
            "#!/bin/sh\nout=\"$2\"\nprintf 'REBUILT-INITRD' > \"${out}.tmp\"\nmv -f \"${out}.tmp\" \"$out\"\n",
        );

        // Non-forced sync with ample space rebuilds ONLY newest kernel (7.3.10) and preserves 7.3.8 hardlink
        let r1 = dracut_sync_with_avail_override(
            &env.opts,
            false,
            Some(&fake_dracut),
            &[],
            Some(900 * 1024 * 1024),
        )
        .unwrap();
        assert_eq!(r1.rebuilt_kernels, vec![new_kver]);
        assert_eq!(r1.skipped_kernels, vec![old_kver]);
        let old_ino_after = fs::metadata(env.opts.boot_root.join(format!("initramfs-{old_kver}.img")))
            .unwrap()
            .ino();
        assert_eq!(old_ino_before, old_ino_after, "older kernel hardlink must remain untouched");

        // Pin newest kernel (nlink=2), invalidate input hash, and simulate tight /boot (399 MiB)
        env.create_gen("g-new", new_kver, GenerationStatus::Good);
        pin_generation(&env.opts, "g-new", new_kver, false).unwrap();
        assert_eq!(
            fs::metadata(env.opts.boot_root.join(format!("initramfs-{new_kver}.img")))
                .unwrap()
                .nlink(),
            2
        );
        fs::create_dir_all(env.opts.target_root.join("etc/plymouth")).unwrap();
        fs::write(env.opts.target_root.join("etc/plymouth/plymouthd.conf"), "Theme=blazeos\n").unwrap();

        let r_tight = dracut_sync_with_avail_override(
            &env.opts,
            false,
            Some(&fake_dracut),
            &[],
            Some(399 * 1024 * 1024),
        )
        .unwrap();
        assert!(r_tight.rebuilt_kernels.is_empty(), "tight /boot must not break hardlink on working initramfs");
        assert_eq!(r_tight.skipped_kernels, vec![old_kver, new_kver]);

        // Explicit --force overrides both guards and rebuilds all installed kernels
        let r_forced = dracut_sync_with_avail_override(
            &env.opts,
            true,
            Some(&fake_dracut),
            &[],
            Some(399 * 1024 * 1024),
        )
        .unwrap();
        assert_eq!(r_forced.rebuilt_kernels, vec![old_kver, new_kver]);
        assert!(r_forced.skipped_kernels.is_empty());
    }
}
