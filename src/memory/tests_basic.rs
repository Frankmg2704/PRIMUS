
    fn db() -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().unwrap();
        let conn = open_database(dir.path().join("primus.db")).unwrap();
        (dir, conn)
    }

    fn rewrite_jsonl_entity_field(
        source: &Path,
        destination: &Path,
        record_type: &str,
        occurrence: usize,
        field: &str,
        value: &str,
    ) {
        let contents = fs::read_to_string(source).unwrap();
        let mut records = contents
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert!(records.len() >= 2, "JSONL must include a header and footer");

        let entity_count = records.len() - 2;
        let mut remaining = occurrence;
        let mut changed = false;
        for record in records.iter_mut().skip(1).take(entity_count) {
            if record.get("type").and_then(serde_json::Value::as_str) == Some(record_type) {
                if remaining == 0 {
                    record[field] = serde_json::Value::String(value.to_owned());
                    changed = true;
                    break;
                }
                remaining -= 1;
            }
        }
        assert!(changed, "requested JSONL record field was not found");

        let mut digest = Sha256State::new();
        for record in records.iter().skip(1).take(entity_count) {
            let encoded = serde_json::to_vec(record).unwrap();
            digest.update(&encoded);
            digest.update(b"\n");
        }
        records.last_mut().unwrap()["sha256"] = serde_json::Value::String(digest.finish_hex());

        let mut rewritten = Vec::new();
        for record in &records {
            rewritten.extend_from_slice(&serde_json::to_vec(record).unwrap());
            rewritten.push(b'\n');
        }
        fs::write(destination, rewritten).unwrap();
    }

    #[test]
    fn migration_is_idempotent_and_fts5_is_available() {
        let (_dir, conn) = db();
        assert_eq!(schema_version(&conn).unwrap(), 4);
        migrate(&conn).unwrap();
        assert_eq!(schema_version(&conn).unwrap(), 4);
    }

    #[test]
    fn schema_v3_database_migrates_once_to_v4_without_losing_existing_rows() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("schema-v3-migration.db");
        let existing_id = {
            let conn = open_database(&path).unwrap();
            let existing = add_record(
                &conn,
                "fact",
                "Existing memory survives schema v4 migration",
                "provisional",
                "test:schema-v3-migration",
                None,
            )
            .unwrap();

            conn.execute_batch(
                "DROP TRIGGER curiosity_research_request_immutable_fields;
                 DROP TRIGGER curiosity_research_request_no_delete;
                 DROP TRIGGER curiosity_research_request_events_no_update;
                 DROP TRIGGER curiosity_research_request_events_no_delete;
                 DROP TABLE curiosity_research_request_events;
                 DROP TABLE curiosity_research_requests;
                 DELETE FROM audit_events
                  WHERE entity_type = 'schema' AND entity_id = '4' AND event_type = 'schema_migrated';
                 DELETE FROM schema_migrations WHERE version = 4;",
            )
            .unwrap();
            assert_eq!(schema_version(&conn).unwrap(), 3);
            existing.id
        };

        let migrated = open_database(&path).unwrap();
        assert_eq!(schema_version(&migrated).unwrap(), 4);
        assert_eq!(integrity_check(&migrated).unwrap(), "ok");
        assert_eq!(
            get_record(&migrated, &existing_id).unwrap().unwrap().text,
            "Existing memory survives schema v4 migration"
        );

        let migration_count: i64 = migrated
            .query_row(
                "SELECT COUNT(*) FROM schema_migrations WHERE version = 4",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let audit_count: i64 = migrated
            .query_row(
                "SELECT COUNT(*) FROM audit_events
                 WHERE entity_type = 'schema' AND entity_id = '4' AND event_type = 'schema_migrated'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(migration_count, 1);
        assert_eq!(audit_count, 1);

        drop(migrated);
        let reopened = open_database(&path).unwrap();
        assert_eq!(schema_version(&reopened).unwrap(), 4);
        let repeated_audit_count: i64 = reopened
            .query_row(
                "SELECT COUNT(*) FROM audit_events
                 WHERE entity_type = 'schema' AND entity_id = '4' AND event_type = 'schema_migrated'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(repeated_audit_count, 1);
    }

    #[test]
    fn configures_foreign_keys_and_write_ahead_log() {
        let (_dir, conn) = db();
        let foreign_keys: i64 = conn
            .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
            .unwrap();
        let journal_mode: String = conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .unwrap();

        assert_eq!(foreign_keys, 1);
        assert_eq!(journal_mode.to_ascii_lowercase(), "wal");
    }

    #[test]
    fn stores_and_searches_spanish_and_english() {
        let (_dir, conn) = db();
        add_record(
            &conn,
            "fact",
            "La memoria persistente conserva conocimientos",
            "provisional",
            "test:es",
            None,
        )
        .unwrap();
        add_record(
            &conn,
            "fact",
            "Persistent memory stores useful knowledge",
            "corroborated",
            "test:en",
            None,
        )
        .unwrap();
        let es = search_records(&conn, "memoria persistente", 10).unwrap();
        let en = search_records(&conn, "persistent memory", 10).unwrap();
        assert_eq!(es.len(), 1);
        assert_eq!(en.len(), 1);
        assert_eq!(es[0].status, "provisional");
    }

    #[test]
    fn correction_preserves_old_record_and_links_new_one() {
        let (_dir, conn) = db();
        let old = add_record(
            &conn,
            "fact",
            "La capital es una ciudad antigua",
            "provisional",
            "user",
            None,
        )
        .unwrap();
        let new = add_record(
            &conn,
            "fact",
            "La capital es la ciudad actual",
            "corroborated",
            "user-correction",
            Some(&old.id),
        )
        .unwrap();
        assert!(get_record(&conn, &old.id).unwrap().is_some());
        assert_eq!(
            get_record(&conn, &new.id)
                .unwrap()
                .unwrap()
                .supersedes_id
                .as_deref(),
            Some(old.id.as_str())
        );
    }

    #[test]
    fn rejects_empty_and_invalid_records() {
        let (_dir, conn) = db();
        assert!(add_record(&conn, "unknown-kind", "text", "unknown", "test", None).is_err());
        assert!(add_record(&conn, "fact", " ", "unknown", "test", None).is_err());
        assert!(add_record(&conn, "fact", "valid text", "unknown", "  ", None).is_err());
    }

    #[test]
    fn relative_filename_does_not_create_an_empty_parent_directory() {
        ensure_database_parent(Path::new("primus.db")).unwrap();
    }

    #[test]
    fn search_treats_fts_operators_as_plain_terms_and_ignores_punctuation() {
        let (_dir, conn) = db();
        add_record(
            &conn,
            "fact",
            "The OR operator is ordinary text in this sentence",
            "provisional",
            "test:fts-safety",
            None,
        )
        .unwrap();

        let results = search_records(&conn, "OR operator", 10).unwrap();
        assert_eq!(results.len(), 1);
        assert!(search_records(&conn, "\\\"", 10).unwrap().is_empty());
        assert!(search_records(&conn, "!!! + ()", 10).unwrap().is_empty());
    }

    #[test]
    fn knowledge_survives_closing_and_reopening_the_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("persistent.db");
        let saved_id = {
            let conn = open_database(&path).unwrap();
            add_record(
                &conn,
                "procedure",
                "Persist knowledge before closing the process",
                "provisional",
                "test:restart",
                None,
            )
            .unwrap()
            .id
        };

        let reopened = open_database(&path).unwrap();
        let restored = get_record(&reopened, &saved_id).unwrap().unwrap();
        assert_eq!(
            restored.text,
            "Persist knowledge before closing the process"
        );
        assert_eq!(restored.kind, "procedure");
    }

    #[test]
    fn v1_migration_preserves_records_and_maps_legacy_statuses_conservatively() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy-v1.db");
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
                    VALUES ('old','fact','Old memory','provisional','manual:legacy',100);
                INSERT INTO knowledge(id,kind,text,status,source,created_at,supersedes_id)
                    VALUES ('new','fact','New memory','verified','manual:legacy',200,'old');
                INSERT INTO knowledge(id,kind,text,status,source,created_at)
                    VALUES ('disputed','fact','Disputed memory','disputed','legacy-note',300);
                INSERT INTO knowledge(id,kind,text,status,source,created_at)
                    VALUES ('obsolete','fact','Obsolete memory','obsolete','legacy-note',400);"
            )
            .unwrap();
        }

        let conn = open_database(&path).unwrap();
        assert_eq!(schema_version(&conn).unwrap(), 4);

        let old = get_record(&conn, "old").unwrap().unwrap();
        assert_eq!(old.text, "Old memory");
        assert_eq!(old.legacy_status, "provisional");
        assert_eq!(old.support_state, ClaimSupport::Candidate);
        assert_eq!(old.lifecycle_state, MemoryLifecycle::Superseded);

        let new = get_record(&conn, "new").unwrap().unwrap();
        assert_eq!(new.text, "New memory");
        assert_eq!(new.legacy_status, "verified");
        assert_eq!(new.support_state, ClaimSupport::Candidate);

        let disputed = get_record(&conn, "disputed").unwrap().unwrap();
        assert_eq!(disputed.support_state, ClaimSupport::Contested);

        let obsolete = get_record(&conn, "obsolete").unwrap().unwrap();
        assert_eq!(obsolete.lifecycle_state, MemoryLifecycle::Archived);
        assert_eq!(integrity_check(&conn).unwrap(), "ok");

        let migration_events: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM audit_events WHERE event_type = 'schema_migrated'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(migration_events, 3);
    }

    #[test]
    fn answerable_search_requires_curated_support_and_excludes_conflicts() {
        let (_dir, conn) = db();
        let record = add_record(
            &conn,
            "fact",
            "The controlled answerable retrieval test",
            "verified",
            "legacy:manual",
            None,
        )
        .unwrap();

        assert!(
            search_answerable_records(&conn, "controlled answerable", 10)
                .unwrap()
                .is_empty()
        );

        let supporting = add_evidence(
            &conn,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Document,
                source_family: "primary-source".to_owned(),
                locator: None,
                title: None,
                content_sha256: None,
                excerpt: None,
                observed_at: None,
            },
        )
        .unwrap();
        link_evidence(
            &conn,
            &record.id,
            &supporting.id,
            EvidenceRelation::Supports,
        )
        .unwrap();
        review_evidence(
            &conn,
            &supporting.id,
            EvidenceTrustZone::Curated,
            "Reviewed source content.",
        )
        .unwrap();

        let answerable = search_answerable_records(&conn, "controlled answerable", 10).unwrap();
        assert_eq!(answerable.len(), 1);
        assert_eq!(answerable[0].support_state, ClaimSupport::Supported);

        let conflicting = add_evidence(
            &conn,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Document,
                source_family: "independent-counter-source".to_owned(),
                locator: None,
                title: None,
                content_sha256: None,
                excerpt: None,
                observed_at: None,
            },
        )
        .unwrap();
        link_evidence(
            &conn,
            &record.id,
            &conflicting.id,
            EvidenceRelation::Contradicts,
        )
        .unwrap();
        review_evidence(
            &conn,
            &conflicting.id,
            EvidenceTrustZone::Curated,
            "Reviewed contradictory source.",
        )
        .unwrap();

        assert_eq!(
            get_record(&conn, &record.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Contested
        );
        assert!(
            search_answerable_records(&conn, "controlled answerable", 10)
                .unwrap()
                .is_empty(),
            "contested claims must not enter automatic answer context"
        );
        assert_eq!(
            search_records(&conn, "controlled answerable", 10)
                .unwrap()
                .len(),
            1,
            "administrative search should still expose the contested record for review"
        );
    }

