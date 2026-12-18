    #[test]
    fn jsonl_export_refuses_source_with_foreign_key_violations() {
        let (dir, conn) = db();
        conn.execute_batch("PRAGMA foreign_keys = OFF").unwrap();
        conn.execute(
            "INSERT INTO knowledge_evidence(
                knowledge_id, evidence_id, relation, created_at
             ) VALUES ('missing-claim', 'missing-evidence', 'supports', 1)",
            [],
        )
        .unwrap();

        let destination = dir.path().join("must-not-export-invalid-db.jsonl");
        assert!(export_jsonl_database(&conn, &destination).is_err());
        assert!(!destination.exists());
    }

    #[test]
    fn jsonl_export_refuses_inconsistent_source_epistemic_state() {
        let (dir, conn) = db();
        let candidate = add_record(
            &conn,
            "fact",
            "An unsubstantiated source claim",
            "provisional",
            "test:invalid-source-state",
            None,
        )
        .unwrap();
        conn.execute(
            "UPDATE knowledge SET support_state = 'supported' WHERE id = ?1",
            [&candidate.id],
        )
        .unwrap();

        let destination = dir.path().join("must-not-export-invalid-state.jsonl");
        assert!(export_jsonl_database(&conn, &destination).is_err());
        assert!(!destination.exists());
    }

    #[test]
    fn jsonl_import_rejects_semantic_tampering_even_with_recomputed_digest() {
        let source_dir = tempfile::tempdir().unwrap();
        let export_dir = tempfile::tempdir().unwrap();
        let tampered_dir = tempfile::tempdir().unwrap();
        let source_path = source_dir.path().join("source.db");
        let export_path = export_dir.path().join("source.jsonl");

        let source = open_database(&source_path).unwrap();
        let candidate = add_record(
            &source,
            "fact",
            "A candidate without evidence",
            "provisional",
            "test:jsonl-candidate",
            None,
        )
        .unwrap();
        let supported = add_record(
            &source,
            "fact",
            "A supported claim with curated evidence",
            "provisional",
            "test:jsonl-supported",
            None,
        )
        .unwrap();
        let supporting = add_evidence(
            &source,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Document,
                source_family: "publisher-a".to_owned(),
                locator: None,
                title: None,
                content_sha256: None,
                excerpt: None,
                observed_at: None,
            },
        )
        .unwrap();
        link_evidence(
            &source,
            &supported.id,
            &supporting.id,
            EvidenceRelation::Supports,
        )
        .unwrap();
        review_evidence(
            &source,
            &supporting.id,
            EvidenceTrustZone::Curated,
            "Reviewed original source.",
        )
        .unwrap();

        let unused = add_evidence(
            &source,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Document,
                source_family: "publisher-b".to_owned(),
                locator: None,
                title: None,
                content_sha256: None,
                excerpt: None,
                observed_at: None,
            },
        )
        .unwrap();
        assert_eq!(
            get_record(&source, &supported.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Supported
        );
        export_jsonl_database(&source, &export_path).unwrap();
        drop(source);

        let cases = [
            ("knowledge", 0usize, "support_state", "supported"),
            ("knowledge", 1usize, "support_state", "candidate"),
            ("knowledge", 1usize, "support_state", "contested"),
            ("evidence", 0usize, "source_family", "Publisher-A"),
            (
                "knowledge_evidence",
                0usize,
                "knowledge_id",
                "missing-claim-id",
            ),
        ];
        let exported_records = fs::read_to_string(&export_path)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .collect::<Vec<_>>();
        let first_evidence_id = exported_records
            .iter()
            .find(|record| {
                record.get("type").and_then(serde_json::Value::as_str) == Some("evidence")
            })
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();

        for (index, (record_type, occurrence, field, value)) in cases.iter().enumerate() {
            let tampered_path = tampered_dir.path().join(format!("tampered-{index}.jsonl"));
            let destination = tampered_dir
                .path()
                .join(format!("must-not-import-{index}.db"));
            rewrite_jsonl_entity_field(
                &export_path,
                &tampered_path,
                record_type,
                *occurrence,
                field,
                value,
            );
            assert!(
                import_jsonl_database(&tampered_path, &destination).is_err(),
                "semantic tampering case {index} must be rejected"
            );
            assert!(
                !destination.exists(),
                "rejected semantic tampering case {index} must not create a database"
            );
        }

        let duplicate_path = tampered_dir
            .path()
            .join("tampered-duplicate-evidence.jsonl");
        let duplicate_destination = tampered_dir.path().join("must-not-import-duplicate.db");
        rewrite_jsonl_entity_field(
            &export_path,
            &duplicate_path,
            "evidence",
            1,
            "id",
            &first_evidence_id,
        );
        assert!(import_jsonl_database(&duplicate_path, &duplicate_destination).is_err());
        assert!(!duplicate_destination.exists());

        assert_ne!(candidate.id, supported.id);
        assert_ne!(unused.id, supporting.id);
    }

    #[test]
    fn jsonl_import_rejects_malformed_json_before_creating_destination() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("malformed.jsonl");
        let destination = dir.path().join("must-not-exist.db");
        fs::write(&source, b"{not valid json}\\n").unwrap();

        assert!(import_jsonl_database(&source, &destination).is_err());
        assert!(!destination.exists());
    }

    #[test]
    fn jsonl_import_rejects_tampering_before_creating_destination() {
        let source_dir = tempfile::tempdir().unwrap();
        let export_dir = tempfile::tempdir().unwrap();
        let import_dir = tempfile::tempdir().unwrap();
        let source_path = source_dir.path().join("source.db");
        let export_path = export_dir.path().join("original.jsonl");
        let tampered_path = export_dir.path().join("tampered.jsonl");
        let destination = import_dir.path().join("must-not-exist.db");

        let source = open_database(&source_path).unwrap();
        add_record(
            &source,
            "fact",
            "A tamper-evident JSONL test record",
            "provisional",
            "test:jsonl-tamper",
            None,
        )
        .unwrap();
        export_jsonl_database(&source, &export_path).unwrap();

        let original = fs::read_to_string(&export_path).unwrap();
        let tampered = original.replace("tamper-evident", "tamper-evldent");
        assert_ne!(tampered, original);
        fs::write(&tampered_path, tampered).unwrap();

        assert!(import_jsonl_database(&tampered_path, &destination).is_err());
        assert!(!destination.exists());
    }

    #[test]
    fn jsonl_import_refuses_existing_destination_without_modifying_it() {
        let source_dir = tempfile::tempdir().unwrap();
        let export_dir = tempfile::tempdir().unwrap();
        let import_dir = tempfile::tempdir().unwrap();
        let source_path = source_dir.path().join("source.db");
        let export_path = export_dir.path().join("source.jsonl");
        let destination = import_dir.path().join("existing.db");

        let source = open_database(&source_path).unwrap();
        export_jsonl_database(&source, &export_path).unwrap();

        fs::write(&destination, b"preserve-existing-import-target").unwrap();
        assert!(import_jsonl_database(&export_path, &destination).is_err());
        assert_eq!(
            fs::read(destination).unwrap(),
            b"preserve-existing-import-target"
        );
    }

    #[test]
    fn integrity_check_passes() {
        let (_dir, conn) = db();
        assert_eq!(integrity_check(&conn).unwrap(), "ok");
    }
}
