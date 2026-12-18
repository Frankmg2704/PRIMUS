    #[test]
    fn online_backup_is_a_verified_standalone_snapshot() {
        let source_dir = tempfile::tempdir().unwrap();
        let backup_dir = tempfile::tempdir().unwrap();
        let source_path = source_dir.path().join("source.db");
        let backup_path = backup_dir.path().join("primus-backup.db");

        let source = open_database(&source_path).unwrap();
        let claim = add_record(
            &source,
            "fact",
            "The backup snapshot preserves reviewed evidence",
            "provisional",
            "manual:backup-test",
            None,
        )
        .unwrap();
        let evidence = add_evidence(
            &source,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Document,
                source_family: "backup-test-source".to_owned(),
                locator: Some("local:backup-test".to_owned()),
                title: Some("Backup test source".to_owned()),
                content_sha256: None,
                excerpt: Some("Evidence copied into the snapshot.".to_owned()),
                observed_at: Some(123),
            },
        )
        .unwrap();
        link_evidence(&source, &claim.id, &evidence.id, EvidenceRelation::Supports).unwrap();
        review_evidence(
            &source,
            &evidence.id,
            EvidenceTrustZone::Curated,
            "Curated for backup snapshot test.",
        )
        .unwrap();

        backup_database(&source, &backup_path).unwrap();

        // Prove this is a snapshot: later writes to the live source are absent.
        let later = add_record(
            &source,
            "fact",
            "This later record must not be in the earlier backup snapshot",
            "provisional",
            "manual:after-backup",
            None,
        )
        .unwrap();

        drop(source);
        let restored = open_database(&backup_path).unwrap();
        assert_eq!(schema_version(&restored).unwrap(), 2);
        assert_eq!(integrity_check(&restored).unwrap(), "ok");
        assert!(get_record(&restored, &claim.id).unwrap().is_some());
        assert!(get_record(&restored, &later.id).unwrap().is_none());
        assert_eq!(
            get_record(&restored, &claim.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Supported
        );
        let linked = list_evidence_for_claim(&restored, &claim.id).unwrap();
        assert_eq!(linked.len(), 1);
        assert_eq!(linked[0].evidence.trust_zone, EvidenceTrustZone::Curated);

        let foreign_key_violations: i64 = restored
            .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(foreign_key_violations, 0);
    }

    #[test]
    fn restore_creates_a_valid_new_database_and_preserves_snapshot_boundary() {
        let source_dir = tempfile::tempdir().unwrap();
        let backup_dir = tempfile::tempdir().unwrap();
        let restore_dir = tempfile::tempdir().unwrap();
        let source_path = source_dir.path().join("source.db");
        let backup_path = backup_dir.path().join("backup.db");
        let restored_path = restore_dir.path().join("restored.db");

        let source = open_database(&source_path).unwrap();
        let claim = add_record(
            &source,
            "fact",
            "Restoration preserves claim and curated evidence",
            "provisional",
            "manual:restore-test",
            None,
        )
        .unwrap();
        let evidence = add_evidence(
            &source,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Document,
                source_family: "restore-test-source".to_owned(),
                locator: Some("local:restore-test".to_owned()),
                title: Some("Restore test evidence".to_owned()),
                content_sha256: None,
                excerpt: Some("Curated evidence preserved by restore.".to_owned()),
                observed_at: Some(456),
            },
        )
        .unwrap();
        link_evidence(&source, &claim.id, &evidence.id, EvidenceRelation::Supports).unwrap();
        review_evidence(
            &source,
            &evidence.id,
            EvidenceTrustZone::Curated,
            "Reviewed for restore test.",
        )
        .unwrap();
        backup_database(&source, &backup_path).unwrap();
        drop(source);

        restore_database(&backup_path, &restored_path).unwrap();

        let restored = open_database(&restored_path).unwrap();
        assert_eq!(schema_version(&restored).unwrap(), 2);
        assert_eq!(integrity_check(&restored).unwrap(), "ok");
        let restored_claim = get_record(&restored, &claim.id).unwrap().unwrap();
        assert_eq!(restored_claim.support_state, ClaimSupport::Supported);
        assert_eq!(
            list_evidence_for_claim(&restored, &claim.id).unwrap().len(),
            1
        );
    }

    #[test]
    fn restore_refuses_existing_destination_without_modifying_it() {
        let source_dir = tempfile::tempdir().unwrap();
        let backup_dir = tempfile::tempdir().unwrap();
        let source_path = source_dir.path().join("source.db");
        let backup_path = backup_dir.path().join("backup.db");
        let existing_path = backup_dir.path().join("existing.db");

        let source = open_database(&source_path).unwrap();
        backup_database(&source, &backup_path).unwrap();
        drop(source);

        fs::write(&existing_path, b"preserve-existing-destination").unwrap();
        assert!(restore_database(&backup_path, &existing_path).is_err());
        assert_eq!(
            fs::read(existing_path).unwrap(),
            b"preserve-existing-destination"
        );
    }

    #[test]
    fn online_backup_refuses_source_and_existing_destinations() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("primus.db");
        let conn = open_database(&path).unwrap();

        assert!(backup_database(&conn, &path).is_err());

        let existing = dir.path().join("already-exists.db");
        fs::write(&existing, b"do not overwrite").unwrap();
        assert!(backup_database(&conn, &existing).is_err());
        assert_eq!(fs::read(existing).unwrap(), b"do not overwrite");
    }

    #[test]
    fn sha256_matches_standard_vectors_and_incremental_updates() {
        let empty = Sha256State::new().finish_hex();
        assert_eq!(
            empty,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );

        let mut abc = Sha256State::new();
        abc.update(b"a");
        abc.update(b"bc");
        assert_eq!(
            abc.finish_hex(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        let mut multi_block = Sha256State::new();
        multi_block.update(&vec![b'a'; 1_000_000]);
        assert_eq!(
            multi_block.finish_hex(),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn fts5_integrity_detects_stale_index_and_rebuild_repairs_it() {
        let (_dir, conn) = db();
        let record = add_record(
            &conn,
            "fact",
            "A canonical memory entry for FTS repair testing",
            "provisional",
            "test:fts-rebuild",
            None,
        )
        .unwrap();

        verify_fts_index(&conn).unwrap();
        conn.execute(
            "INSERT INTO knowledge_fts(knowledge_fts) VALUES ('delete-all')",
            [],
        )
        .unwrap();
        assert!(
            verify_fts_index(&conn).is_err(),
            "FTS5 verification must compare the index to canonical content"
        );

        rebuild_fts_index(&conn).unwrap();
        verify_fts_index(&conn).unwrap();
        let matches = search_records(&conn, "canonical memory FTS repair", 10).unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].id, record.id);
    }

    #[test]
    fn jsonl_line_reader_enforces_limit_before_extending_buffer() {
        let oversized = vec![b'x'; MAX_JSONL_LINE_BYTES + 1];
        let mut reader = std::io::Cursor::new(oversized);
        let mut buffer = Vec::new();

        let error = read_jsonl_line(&mut reader, &mut buffer).unwrap_err();
        assert!(error.to_string().contains("2 MiB limit"));
        assert!(buffer.is_empty());
    }

    #[test]
    fn jsonl_line_reader_rejects_missing_final_lf() {
        let mut reader = std::io::Cursor::new(b"{\"type\":\"footer\"}".to_vec());
        let mut buffer = Vec::new();

        let error = read_jsonl_line(&mut reader, &mut buffer).unwrap_err();
        assert!(error.to_string().contains("end every record with LF"));
    }

