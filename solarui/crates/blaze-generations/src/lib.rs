//! BlazeOS Sprint 1 Stage 1 Generation Registry library (`blaze_generations`).

pub mod error;
pub mod events;
pub mod gc;
pub mod hash;
pub mod manifest;
pub mod registry;

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::Path;
    use std::sync::{Arc, Barrier};
    use std::thread;

    use tempfile::TempDir;

    use crate::error::RegistryError;
    use crate::events::verify_events_chain;
    use crate::gc::{plan_gc, GcPolicy};
    use crate::manifest::{
        GenerationReason, GenerationStatus, GenerationSummary, KernelArtifact, Manifest,
        RegistryIndex, SCHEMA_VERSION,
    };
    use crate::registry::{
        ensure_write_allowed_for_euid, resolve_root, CreateGenerationParams, GenerationStore,
        DEFAULT_ROOT,
    };

    fn sample_params(id: &str) -> CreateGenerationParams {
        CreateGenerationParams {
            id: id.to_owned(),
            parent_id: None,
            layout_version: None,
            reason: GenerationReason::DnfOfflineUpgrade,
            max_boot_attempts: 2,
            root_snapshot: format!(".blaze-snapshots/{id}"),
            excluded_subvolumes: vec!["/home".into(), "/var/log".into(), "/var/lib/blaze".into()],
            artifacts: vec![KernelArtifact {
                version: "7.3.8-300.fc45.x86_64".into(),
                vmlinuz_path: "/boot/blaze-generations/vmlinuz".into(),
                vmlinuz_sha256: "a".repeat(64),
                initramfs_path: "/boot/blaze-generations/initramfs.img".into(),
                initramfs_sha256: "b".repeat(64),
                bls_entry_id: format!("blaze-{id}"),
            }],
            active_kernel: Some("7.3.8-300.fc45.x86_64".into()),
            package_set_sha256: Some("c".repeat(64)),
            blaze_packages: BTreeMap::from([("solarui".into(), "5.05.1-37.blaze".into())]),
            ai_transaction_id: None,
            notes: None,
        }
    }

    #[test]
    fn schema_roundtrip_and_full_happy_lifecycle() {
        let dir = TempDir::new().unwrap();
        let store = GenerationStore::new(dir.path().to_path_buf());
        store.init(2).unwrap();

        let created = store.create_generation(sample_params("gen-001")).unwrap();
        assert_eq!(created.schema_version, SCHEMA_VERSION);
        assert_eq!(created.status, GenerationStatus::Staging);

        let raw_json = serde_json::to_string(&created).unwrap();
        let decoded: Manifest = serde_json::from_str(&raw_json).unwrap();
        assert_eq!(created, decoded);

        let m = store
            .transition("gen-001", GenerationStatus::PendingTxn, Some("start"))
            .unwrap();
        assert_eq!(m.status, GenerationStatus::PendingTxn);

        let m = store
            .transition("gen-001", GenerationStatus::Trial, Some("ready"))
            .unwrap();
        assert_eq!(m.status, GenerationStatus::Trial);

        let m = store.record_boot_attempt("gen-001").unwrap();
        assert_eq!(m.boot_attempts, 1);

        let m = store
            .transition("gen-001", GenerationStatus::Good, Some("health-pass"))
            .unwrap();
        assert_eq!(m.status, GenerationStatus::Good);

        let index = store.load_index().unwrap();
        assert_eq!(index.active_good_id.as_deref(), Some("gen-001"));
        assert_eq!(store.verify_events().unwrap(), 4);
    }

    #[test]
    fn rejects_forbidden_state_transitions() {
        let dir = TempDir::new().unwrap();
        let store = GenerationStore::new(dir.path().to_path_buf());
        store.init(2).unwrap();
        store.create_generation(sample_params("gen-bad")).unwrap();

        // staging -> good directly is forbidden
        let err = store
            .transition("gen-bad", GenerationStatus::Good, None)
            .unwrap_err();
        assert!(matches!(err, RegistryError::InvalidTransition { .. }));

        // staging -> bad is allowed; bad is terminal
        store
            .transition("gen-bad", GenerationStatus::Bad, Some("aborted"))
            .unwrap();
        let err = store
            .transition("gen-bad", GenerationStatus::Good, None)
            .unwrap_err();
        assert!(matches!(err, RegistryError::InvalidTransition { .. }));
    }

    #[test]
    fn validation_rejects_bad_ids_schema_timestamps_and_kernel_mismatch() {
        let dir = TempDir::new().unwrap();
        let store = GenerationStore::new(dir.path().to_path_buf());
        store.init(2).unwrap();

        for bad_id in ["", "../escape", "sub/dir", "..", "space id"] {
            let mut p = sample_params("ok");
            p.id = bad_id.into();
            let err = store.create_generation(p).unwrap_err();
            assert!(
                matches!(err, RegistryError::Validation(_)),
                "expected Validation error for '{bad_id}', got {err:?}"
            );
        }

        let mut bad_manifest = store.create_generation(sample_params("gen-val")).unwrap();
        bad_manifest.schema_version = 99;
        assert!(matches!(bad_manifest.validate(), Err(RegistryError::Validation(_))));

        bad_manifest.schema_version = SCHEMA_VERSION;
        bad_manifest.created_at = "not-a-timestamp".into();
        assert!(matches!(bad_manifest.validate(), Err(RegistryError::Validation(_))));

        bad_manifest.created_at = "2026-12-08T04:10:00Z".into();
        bad_manifest.parent_id = Some("gen-val".into());
        assert!(matches!(bad_manifest.validate(), Err(RegistryError::Validation(_))));

        bad_manifest.parent_id = None;
        bad_manifest.max_boot_attempts = 0;
        assert!(matches!(bad_manifest.validate(), Err(RegistryError::Validation(_))));

        // Trial with active_kernel missing from artifacts must fail validation
        let mut p2 = sample_params("gen-nokern");
        p2.artifacts.clear();
        p2.active_kernel = Some("7.9.9-missing".into());
        store.create_generation(p2).unwrap();
        store
            .transition("gen-nokern", GenerationStatus::PendingTxn, None)
            .unwrap();
        let err = store
            .transition("gen-nokern", GenerationStatus::Trial, None)
            .unwrap_err();
        assert!(matches!(err, RegistryError::Validation(_)));
    }

    #[test]
    fn rollback_distinguishes_rolled_back_vs_bad_and_enforces_layout() {
        let dir = TempDir::new().unwrap();
        let store = GenerationStore::new(dir.path().to_path_buf());
        store.init(2).unwrap();

        // Create legacy layout_version=1 good generation
        let mut old_p = sample_params("gen-legacy");
        old_p.layout_version = Some(1);
        store.create_generation(old_p).unwrap();
        store.transition("gen-legacy", GenerationStatus::PendingTxn, None).unwrap();
        store.transition("gen-legacy", GenerationStatus::Trial, None).unwrap();
        store.transition("gen-legacy", GenerationStatus::Good, None).unwrap();

        // Create layout_version=2 good generation
        store.create_generation(sample_params("gen-good-1")).unwrap();
        store.transition("gen-good-1", GenerationStatus::PendingTxn, None).unwrap();
        store.transition("gen-good-1", GenerationStatus::Trial, None).unwrap();
        store.transition("gen-good-1", GenerationStatus::Good, None).unwrap();

        // Create second good generation
        store.create_generation(sample_params("gen-good-2")).unwrap();
        store.transition("gen-good-2", GenerationStatus::PendingTxn, None).unwrap();
        store.transition("gen-good-2", GenerationStatus::Trial, None).unwrap();
        store.transition("gen-good-2", GenerationStatus::Good, None).unwrap();

        // Eligible rollback targets must exclude gen-legacy (layout_version 1 < 2)
        let eligible = store.eligible_rollback_targets().unwrap();
        let ids: Vec<&str> = eligible.iter().map(|g| g.id.as_str()).collect();
        assert!(!ids.contains(&"gen-legacy"));
        assert_eq!(ids, vec!["gen-good-2", "gen-good-1"]);

        // Rollback to legacy layout_version=1 must fail
        let err = store
            .record_rollback("gen-good-2", "gen-legacy", Some("compat-check"))
            .unwrap_err();
        assert!(matches!(err, RegistryError::Validation(_)));

        // Rollback from good gen-good-2 -> gen-good-1 marks gen-good-2 as rolled_back
        let (from_m, to_m) = store
            .record_rollback("gen-good-2", "gen-good-1", Some("regression"))
            .unwrap();
        assert_eq!(from_m.status, GenerationStatus::RolledBack);
        assert_eq!(to_m.status, GenerationStatus::Good);

        // Rollback from failed trial gen-trial-fail -> gen-good-1 marks source as bad
        store.create_generation(sample_params("gen-trial-fail")).unwrap();
        store.transition("gen-trial-fail", GenerationStatus::PendingTxn, None).unwrap();
        store.transition("gen-trial-fail", GenerationStatus::Trial, None).unwrap();
        let (fail_m, _) = store
            .record_rollback("gen-trial-fail", "gen-good-1", Some("boot-fail"))
            .unwrap();
        assert_eq!(fail_m.status, GenerationStatus::Bad);
    }

    #[test]
    fn quarantines_corrupt_json_without_discarding_bytes() {
        let dir = TempDir::new().unwrap();
        let store = GenerationStore::new(dir.path().to_path_buf());
        store.init(2).unwrap();
        store.create_generation(sample_params("gen-c")).unwrap();

        let corrupt_payload = "{ not valid json !!!";
        let reg_path = dir.path().join("registry.json");
        fs::write(&reg_path, corrupt_payload).unwrap();

        let err = store.load_index().unwrap_err();
        match err {
            RegistryError::CorruptFile {
                quarantined_to, ..
            } => {
                assert!(quarantined_to.exists());
                assert!(quarantined_to
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("registry.json.corrupt-"));
                assert_eq!(fs::read_to_string(&quarantined_to).unwrap(), corrupt_payload);
            }
            other => panic!("expected CorruptFile, got {other:?}"),
        }
    }

    #[test]
    fn concurrent_writers_preserve_all_records_and_hash_chain() {
        let dir = TempDir::new().unwrap();
        let root = dir.path().to_path_buf();
        let store = GenerationStore::new(root.clone());
        store.init(2).unwrap();

        let threads = 6usize;
        let barrier = Arc::new(Barrier::new(threads));
        let mut handles = Vec::new();

        for idx in 0..threads {
            let root_c = root.clone();
            let b = Arc::clone(&barrier);
            handles.push(thread::spawn(move || {
                let s = GenerationStore::new(root_c);
                b.wait();
                let id = format!("gen-t{idx:02}");
                s.create_generation(sample_params(&id)).unwrap();
                s.transition(&id, GenerationStatus::PendingTxn, None)
                    .unwrap();
                s.transition(&id, GenerationStatus::Trial, None).unwrap();
                s.transition(&id, GenerationStatus::Good, None).unwrap();
            }));
        }

        for h in handles {
            h.join().unwrap();
        }

        let index = store.load_index().unwrap();
        assert_eq!(index.generations.len(), threads);
        assert_eq!(store.verify_events().unwrap(), (threads * 4) as u64);
    }

    #[test]
    fn events_verify_detects_middle_line_tamper_and_deletion() {
        let dir = TempDir::new().unwrap();
        let store = GenerationStore::new(dir.path().to_path_buf());
        store.init(2).unwrap();
        store.create_generation(sample_params("gen-e1")).unwrap();
        store
            .transition("gen-e1", GenerationStatus::PendingTxn, None)
            .unwrap();
        store
            .transition("gen-e1", GenerationStatus::Trial, None)
            .unwrap();
        store
            .transition("gen-e1", GenerationStatus::Good, None)
            .unwrap();

        let events_path = dir.path().join("events.jsonl");
        let original = fs::read_to_string(&events_path).unwrap();
        let lines: Vec<&str> = original.lines().collect();
        assert_eq!(lines.len(), 4);
        assert_eq!(verify_events_chain(&events_path).unwrap().0, 4);

        // Tamper middle line detail without recomputing hash
        let mut edited = lines.clone();
        let modified = edited[1].replace("pending_txn", "good");
        edited[1] = &modified;
        fs::write(&events_path, edited.join("\n") + "\n").unwrap();
        let err = store.verify_events().unwrap_err();
        assert!(matches!(err, RegistryError::EventChainBroken { line: 2, .. }));

        // Delete middle line (line 2 -> seq gap / prev_hash mismatch at line 2)
        let deleted = format!("{}\n{}\n{}\n", lines[0], lines[2], lines[3]);
        fs::write(&events_path, deleted).unwrap();
        let err = store.verify_events().unwrap_err();
        assert!(matches!(err, RegistryError::EventChainBroken { line: 2, .. }));
    }

    #[test]
    fn gc_plan_respects_keep_good_active_pending_pinned_and_legacy() {
        let mut index = RegistryIndex::new(2).unwrap();
        index.active_good_id = Some("g5".into());
        index.current_boot_id = Some("g5".into());

        let mk = |id: &str, status: GenerationStatus, layout: u32, day: u8, pinned: bool| {
            GenerationSummary {
                id: id.into(),
                status,
                layout_version: layout,
                created_at: format!("2026-12-{day:02}T00:00:00Z"),
                pinned,
                boot_attempts: 1,
                max_boot_attempts: 2,
            }
        };

        index.generations = vec![
            mk("legacy-1", GenerationStatus::Good, 1, 1, false),
            mk("g1-old-pin", GenerationStatus::Good, 2, 2, true),
            mk("g2-old", GenerationStatus::Good, 2, 3, false),
            mk("g3", GenerationStatus::Good, 2, 4, false),
            mk("g4", GenerationStatus::Good, 2, 5, false),
            mk("g5", GenerationStatus::Good, 2, 6, false),
            mk("g6", GenerationStatus::Good, 2, 7, false),
            mk("trial-active", GenerationStatus::Trial, 2, 8, false),
            mk("staging-new", GenerationStatus::Staging, 2, 9, false),
            mk("bad-1", GenerationStatus::Bad, 2, 2, false),
            mk("bad-2", GenerationStatus::Bad, 2, 3, false),
            mk("bad-3", GenerationStatus::Bad, 2, 4, false),
        ];

        let plan = plan_gc(&index, &GcPolicy { keep_good: 4, keep_failed: 2 });

        let legacy_ids: Vec<&str> = plan.skipped_legacy.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(legacy_ids, vec!["legacy-1"]);

        let keep_ids: Vec<&str> = plan.keep.iter().map(|d| d.id.as_str()).collect();
        let del_ids: Vec<&str> = plan.delete.iter().map(|d| d.id.as_str()).collect();

        // Staging and Trial must NEVER be deleted or steal keep_good slots:
        assert!(keep_ids.contains(&"trial-active"));
        assert!(keep_ids.contains(&"staging-new"));
        // Active good (g5) + top 3 remaining good (g6, g4, g3) = 4 kept good quota:
        assert!(keep_ids.contains(&"g5"));
        assert!(keep_ids.contains(&"g6"));
        assert!(keep_ids.contains(&"g4"));
        assert!(keep_ids.contains(&"g3"));
        // Pinned g1-old-pin is protected:
        assert!(keep_ids.contains(&"g1-old-pin"));
        // g2-old is unpinned and 5th unpinned/non-active good -> deleted:
        assert!(del_ids.contains(&"g2-old"));
        // Failed retention keeps newest 2 (bad-3, bad-2) and deletes bad-1:
        assert!(keep_ids.contains(&"bad-3"));
        assert!(keep_ids.contains(&"bad-2"));
        assert!(del_ids.contains(&"bad-1"));
    }

    #[test]
    fn broken_events_aborts_before_mutating_state_and_preserves_rollback_from_status() {
        let dir = TempDir::new().unwrap();
        let store = GenerationStore::new(dir.path().to_path_buf());
        store.init(2).unwrap();

        // Establish one GOOD generation
        store.create_generation(sample_params("gen-good")).unwrap();
        store.transition("gen-good", GenerationStatus::PendingTxn, None).unwrap();
        store.transition("gen-good", GenerationStatus::Trial, None).unwrap();
        store.transition("gen-good", GenerationStatus::Good, None).unwrap();

        // Rollback a PENDING_TXN generation -> events.jsonl must record actual from_status = pending_txn
        store.create_generation(sample_params("gen-pending")).unwrap();
        store.transition("gen-pending", GenerationStatus::PendingTxn, None).unwrap();
        let (pending_after, _) = store
            .record_rollback("gen-pending", "gen-good", Some("power-loss"))
            .unwrap();
        assert_eq!(pending_after.status, GenerationStatus::Bad);

        let events_raw = fs::read_to_string(dir.path().join("events.jsonl")).unwrap();
        let last_event: crate::events::GenerationEvent =
            serde_json::from_str(events_raw.lines().last().unwrap()).unwrap();
        assert_eq!(last_event.from_status, Some(GenerationStatus::PendingTxn));
        assert_eq!(last_event.to_status, Some(GenerationStatus::Bad));

        // Corrupt events.jsonl before creating gen-orphan -> must fail WITHOUT writing gen-orphan
        fs::write(dir.path().join("events.jsonl"), "{corrupt-event-line\n").unwrap();
        let err = store.create_generation(sample_params("gen-orphan")).unwrap_err();
        assert!(matches!(err, RegistryError::EventChainBroken { .. }));
        assert!(!dir.path().join("gen-orphan").exists());
        assert!(!store
            .load_index()
            .unwrap()
            .generations
            .iter()
            .any(|g| g.id == "gen-orphan"));
    }

    #[test]
    fn update_kernel_artifacts_and_delete_generation_enforce_protections() {
        let dir = TempDir::new().unwrap();
        let store = GenerationStore::new(dir.path().to_path_buf());
        store.init(2).unwrap();

        // Create a generation initially without artifacts, update post-DNF, then transition to trial
        let mut p = sample_params("gen-k1");
        p.artifacts.clear();
        p.active_kernel = None;
        store.create_generation(p).unwrap();
        store
            .transition("gen-k1", GenerationStatus::PendingTxn, None)
            .unwrap();

        let art = KernelArtifact {
            version: "7.3.8-300.fc45.x86_64".into(),
            vmlinuz_path: "/boot/blaze-generations/gen-k1/vmlinuz-7.3.8-300.fc45.x86_64".into(),
            vmlinuz_sha256: "d".repeat(64),
            initramfs_path: "/boot/blaze-generations/gen-k1/initramfs-7.3.8-300.fc45.x86_64.img"
                .into(),
            initramfs_sha256: "e".repeat(64),
            bls_entry_id: "blaze-gen-gen-k1-7.3.8-300.fc45.x86_64".into(),
        };
        let updated = store
            .update_kernel_artifacts(
                "gen-k1",
                Some("7.3.8-300.fc45.x86_64".into()),
                vec![art],
                Some("pinned post-dnf"),
            )
            .unwrap();
        assert_eq!(updated.artifacts.len(), 1);
        assert_eq!(updated.notes.as_deref(), Some("pinned post-dnf"));

        store
            .transition("gen-k1", GenerationStatus::Trial, None)
            .unwrap();

        // In-flight trial cannot be deleted
        assert!(matches!(
            store.delete_generation("gen-k1"),
            Err(RegistryError::Validation(_))
        ));

        // Good generation promoted as active_good_id cannot be deleted until another takes over
        store
            .transition("gen-k1", GenerationStatus::Good, None)
            .unwrap();
        assert!(matches!(
            store.delete_generation("gen-k1"),
            Err(RegistryError::Validation(_))
        ));

        // Pin protection also blocks deletion
        store.create_generation(sample_params("gen-k2")).unwrap();
        store
            .transition("gen-k2", GenerationStatus::PendingTxn, None)
            .unwrap();
        store
            .transition("gen-k2", GenerationStatus::Trial, None)
            .unwrap();
        store
            .transition("gen-k2", GenerationStatus::Good, None)
            .unwrap();
        store.set_pinned("gen-k1", true).unwrap();
        assert!(matches!(
            store.delete_generation("gen-k1"),
            Err(RegistryError::Validation(_))
        ));

        // Unpin gen-k1 -> now deletable since gen-k2 is active_good_id & current_boot_id
        store.set_pinned("gen-k1", false).unwrap();
        store.delete_generation("gen-k1").unwrap();
        assert!(!dir.path().join("gen-k1").exists());
        assert!(!store
            .load_index()
            .unwrap()
            .generations
            .iter()
            .any(|g| g.id == "gen-k1"));
    }

    #[test]
    fn root_precedence_and_euid_guard() {
        let cli = Path::new("/tmp/cli-root");
        assert_eq!(resolve_root(Some(cli)), cli);

        let err = ensure_write_allowed_for_euid(Path::new(DEFAULT_ROOT), 1000).unwrap_err();
        assert!(matches!(err, RegistryError::PermissionDenied(_)));
        ensure_write_allowed_for_euid(Path::new(DEFAULT_ROOT), 0).unwrap();
        ensure_write_allowed_for_euid(Path::new("/tmp/custom-test-root"), 1000).unwrap();
    }
}
