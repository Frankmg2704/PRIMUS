    #[test]
    fn failed_v2_migration_rolls_back_all_schema_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("migration-rollback.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    applied_at INTEGER NOT NULL
                );
                INSERT INTO schema_migrations(version, applied_at) VALUES (1, 100);

                CREATE TABLE knowledge (
                    rowid INTEGER PRIMARY KEY AUTOINCREMENT,
                    id TEXT NOT NULL UNIQUE,
                    kind TEXT NOT NULL CHECK(kind IN ('fact','episode','procedure','question')),
                    text TEXT NOT NULL CHECK(length(trim(text)) > 0),
                    status TEXT NOT NULL CHECK(status IN ('verified','corroborated','provisional','hypothesis','disputed','obsolete','unknown')),
                    source TEXT NOT NULL CHECK(length(trim(source)) > 0),
                    created_at INTEGER NOT NULL,
                    supersedes_id TEXT REFERENCES knowledge(id)
                );
                CREATE VIRTUAL TABLE knowledge_fts USING fts5(
                    text, source, content='knowledge', content_rowid='rowid',
                    tokenize='unicode61'
                );
                CREATE TRIGGER knowledge_ai AFTER INSERT ON knowledge BEGIN
                    INSERT INTO knowledge_fts(rowid, text, source)
                    VALUES (new.rowid, new.text, new.source);
                END;
                CREATE TRIGGER knowledge_ad AFTER DELETE ON knowledge BEGIN
                    INSERT INTO knowledge_fts(knowledge_fts, rowid, text, source)
                    VALUES ('delete', old.rowid, old.text, old.source);
                END;
                CREATE TRIGGER knowledge_au AFTER UPDATE ON knowledge BEGIN
                    INSERT INTO knowledge_fts(knowledge_fts, rowid, text, source)
                    VALUES ('delete', old.rowid, old.text, old.source);
                    INSERT INTO knowledge_fts(rowid, text, source)
                    VALUES (new.rowid, new.text, new.source);
                END;
                INSERT INTO knowledge(id,kind,text,status,source,created_at)
                    VALUES ('preserved','fact','Must survive rollback','provisional','legacy',100);

                -- Force a deterministic migration failure after the ALTER TABLE steps.
                CREATE TABLE evidence (conflicting_column TEXT);"
            )
            .unwrap();
        }

        assert!(open_database(&path).is_err());

        let conn = Connection::open(&path).unwrap();
        let version: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(version, 1);

        let columns: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('knowledge')
                 WHERE name IN ('legacy_status','support_state','lifecycle_state')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(columns, 0, "partial ALTER TABLE changes must roll back");

        let text: String = conn
            .query_row(
                "SELECT text FROM knowledge WHERE id = 'preserved'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(text, "Must survive rollback");
    }

    #[test]
    fn failed_v3_migration_rolls_back_all_schema_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("migration-v3-rollback.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    applied_at INTEGER NOT NULL
                );
                INSERT INTO schema_migrations(version, applied_at) VALUES (1, 100);

                CREATE TABLE knowledge (
                    rowid INTEGER PRIMARY KEY AUTOINCREMENT,
                    id TEXT NOT NULL UNIQUE,
                    kind TEXT NOT NULL CHECK(kind IN ('fact','episode','procedure','question')),
                    text TEXT NOT NULL CHECK(length(trim(text)) > 0),
                    status TEXT NOT NULL CHECK(status IN ('verified','corroborated','provisional','hypothesis','disputed','obsolete','unknown')),
                    source TEXT NOT NULL CHECK(length(trim(source)) > 0),
                    created_at INTEGER NOT NULL,
                    supersedes_id TEXT REFERENCES knowledge(id)
                );
                CREATE VIRTUAL TABLE knowledge_fts USING fts5(
                    text, source, content='knowledge', content_rowid='rowid',
                    tokenize='unicode61'
                );
                CREATE TRIGGER knowledge_ai AFTER INSERT ON knowledge BEGIN
                    INSERT INTO knowledge_fts(rowid, text, source)
                    VALUES (new.rowid, new.text, new.source);
                END;
                CREATE TRIGGER knowledge_ad AFTER DELETE ON knowledge BEGIN
                    INSERT INTO knowledge_fts(knowledge_fts, rowid, text, source)
                    VALUES ('delete', old.rowid, old.text, old.source);
                END;
                CREATE TRIGGER knowledge_au AFTER UPDATE ON knowledge BEGIN
                    INSERT INTO knowledge_fts(knowledge_fts, rowid, text, source)
                    VALUES ('delete', old.rowid, old.text, old.source);
                    INSERT INTO knowledge_fts(rowid, text, source)
                    VALUES (new.rowid, new.text, new.source);
                END;
                INSERT INTO knowledge(id,kind,text,status,source,created_at)
                    VALUES ('preserved','fact','Must survive rollback','provisional','legacy',100);

                -- Let v2 migrate successfully, then force v3 to fail transactionally.
                CREATE TABLE curiosity_sessions (conflicting_column TEXT);"
            )
            .unwrap();
        }

        assert!(open_database(&path).is_err());

        let conn = Connection::open(&path).unwrap();
        let version: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(version, 2, "v2 must remain committed while v3 rolls back");

        let columns: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('knowledge')
                 WHERE name IN ('legacy_status','support_state','lifecycle_state')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(columns, 3, "the preceding v2 migration must remain intact");
        let curiosity_jobs: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'curiosity_jobs'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(curiosity_jobs, 0, "partial v3 schema must roll back");

        let text: String = conn
            .query_row(
                "SELECT text FROM knowledge WHERE id = 'preserved'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(text, "Must survive rollback");
        let v3_audit_events: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM audit_events WHERE entity_type = 'schema' AND entity_id = '3'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(v3_audit_events, 0, "failed v3 migration must not leave an audit event");
    }


    #[test]
    fn reference_strings_do_not_promote_a_claim_without_evidence() {
        let (_dir, conn) = db();
        let record = add_record(
            &conn,
            "fact",
            "A claim with an old verified label",
            "verified",
            "publisher:example",
            None,
        )
        .unwrap();

        assert_eq!(record.legacy_status, "verified");
        assert_eq!(record.support_state, ClaimSupport::Candidate);
        assert!(list_evidence_for_claim(&conn, &record.id)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn independent_curated_evidence_controls_claim_support() {
        let (_dir, conn) = db();
        let record = add_record(
            &conn,
            "fact",
            "A testable claim",
            "provisional",
            "manual:note",
            None,
        )
        .unwrap();

        let evidence_a = add_evidence(
            &conn,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Web,
                source_family: "Publisher-A".to_owned(),
                locator: Some("https://example.test/a".to_owned()),
                title: Some("Source A".to_owned()),
                content_sha256: None,
                excerpt: Some("Supporting excerpt A".to_owned()),
                observed_at: Some(1_000),
            },
        )
        .unwrap();
        link_evidence(
            &conn,
            &record.id,
            &evidence_a.id,
            EvidenceRelation::Supports,
        )
        .unwrap();
        assert_eq!(
            get_record(&conn, &record.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Candidate
        );

        review_evidence(
            &conn,
            &evidence_a.id,
            EvidenceTrustZone::Curated,
            "Reviewed against the original publication.",
        )
        .unwrap();
        assert_eq!(
            get_record(&conn, &record.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Supported
        );

        let copied_source = add_evidence(
            &conn,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Document,
                source_family: "publisher-a".to_owned(),
                locator: Some("local:copied-article".to_owned()),
                title: Some("Copied Source A".to_owned()),
                content_sha256: None,
                excerpt: None,
                observed_at: None,
            },
        )
        .unwrap();
        link_evidence(
            &conn,
            &record.id,
            &copied_source.id,
            EvidenceRelation::Supports,
        )
        .unwrap();
        review_evidence(
            &conn,
            &copied_source.id,
            EvidenceTrustZone::Curated,
            "Confirmed to reproduce the same publisher source.",
        )
        .unwrap();
        assert_eq!(
            get_record(&conn, &record.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Supported,
            "two records from the same source family are not independent"
        );

        let evidence_b = add_evidence(
            &conn,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Web,
                source_family: "publisher-b".to_owned(),
                locator: Some("https://example.test/b".to_owned()),
                title: Some("Independent Source B".to_owned()),
                content_sha256: None,
                excerpt: None,
                observed_at: None,
            },
        )
        .unwrap();
        link_evidence(
            &conn,
            &record.id,
            &evidence_b.id,
            EvidenceRelation::Supports,
        )
        .unwrap();
        review_evidence(
            &conn,
            &evidence_b.id,
            EvidenceTrustZone::Curated,
            "Independently reviewed source family.",
        )
        .unwrap();
        assert_eq!(
            get_record(&conn, &record.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Corroborated
        );

        let counter_evidence = add_evidence(
            &conn,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Document,
                source_family: "publisher-c".to_owned(),
                locator: Some("https://example.test/c".to_owned()),
                title: Some("Contradictory Source".to_owned()),
                content_sha256: None,
                excerpt: None,
                observed_at: None,
            },
        )
        .unwrap();
        link_evidence(
            &conn,
            &record.id,
            &counter_evidence.id,
            EvidenceRelation::Contradicts,
        )
        .unwrap();
        review_evidence(
            &conn,
            &counter_evidence.id,
            EvidenceTrustZone::Curated,
            "Contains material contradictory evidence.",
        )
        .unwrap();
        assert_eq!(
            get_record(&conn, &record.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Contested
        );
        assert_eq!(list_evidence_for_claim(&conn, &record.id).unwrap().len(), 4);

        set_claim_refuted(
            &conn,
            &record.id,
            "Human review accepted the counter-evidence.",
        )
        .unwrap();
        assert_eq!(
            get_record(&conn, &record.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Refuted
        );
        assert!(search_records(&conn, "testable claim", 10)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn quarantining_supporting_evidence_removes_its_support() {
        let (_dir, conn) = db();
        let record = add_record(
            &conn,
            "fact",
            "A possibly poisoned claim",
            "provisional",
            "legacy-note",
            None,
        )
        .unwrap();
        let evidence = add_evidence(
            &conn,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Web,
                source_family: "suspicious-source".to_owned(),
                locator: None,
                title: None,
                content_sha256: None,
                excerpt: None,
                observed_at: None,
            },
        )
        .unwrap();
        link_evidence(&conn, &record.id, &evidence.id, EvidenceRelation::Supports).unwrap();
        review_evidence(
            &conn,
            &evidence.id,
            EvidenceTrustZone::Curated,
            "Initially reviewed as admissible.",
        )
        .unwrap();
        assert_eq!(
            get_record(&conn, &record.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Supported
        );

        review_evidence(
            &conn,
            &evidence.id,
            EvidenceTrustZone::Quarantined,
            "Later flagged for provenance manipulation.",
        )
        .unwrap();
        assert_eq!(
            get_record(&conn, &record.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Candidate
        );
        assert_eq!(
            list_evidence_for_claim(&conn, &record.id).unwrap()[0]
                .evidence
                .trust_zone,
            EvidenceTrustZone::Quarantined
        );
    }

