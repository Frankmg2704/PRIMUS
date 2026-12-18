pub fn open_database(path: impl AsRef<Path>) -> Result<Connection> {
    let path = path.as_ref();
    ensure_database_parent(path)?;
    let conn = Connection::open(path).context("opening PRIMUS database")?;
    configure(&conn)?;
    migrate(&conn)?;
    Ok(conn)
}

fn ensure_database_parent(path: &Path) -> Result<()> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating database directory {}", parent.display()))?;
    }
    Ok(())
}

fn configure(conn: &Connection) -> Result<()> {
    conn.pragma_update(None, "foreign_keys", "ON")?;

    // journal_mode returns a row, so it must be read with query_row rather than
    // passed to pragma_update (which is intended for pragmas that return no rows).
    let journal_mode: String = conn
        .query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))
        .context("enabling SQLite WAL mode")?;
    if !journal_mode.eq_ignore_ascii_case("wal") {
        return Err(anyhow!(
            "SQLite refused WAL mode; active mode is {journal_mode}"
        ));
    }

    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(())
}

fn migrate(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            applied_at INTEGER NOT NULL
        );",
    )?;
    let current: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?;
    if current > SCHEMA_VERSION {
        return Err(anyhow!(
            "database schema {current} is newer than supported {SCHEMA_VERSION}"
        ));
    }
    if current < 1 {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(
            "CREATE TABLE knowledge (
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
            END;"
        )?;
        tx.execute(
            "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
            params![1, now_unix()?],
        )?;
        tx.commit()?;
    }
    let current: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?;
    if current < 2 {
        migrate_v2(conn)?;
    }
    let current: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?;
    if current < 3 {
        migrate_v3(conn)?;
    }

    let current: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?;
    if current < 4 {
        migrate_v4(conn)?;
    }

    // Fail early if this SQLite build does not include FTS5.
    conn.query_row("SELECT count(*) FROM knowledge_fts", [], |row| {
        row.get::<_, i64>(0)
    })
    .context("SQLite FTS5 is unavailable or its index cannot be queried")?;
    Ok(())
}

fn migrate_v2(conn: &Connection) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "ALTER TABLE knowledge ADD COLUMN legacy_status TEXT NOT NULL DEFAULT '';
         ALTER TABLE knowledge ADD COLUMN support_state TEXT NOT NULL DEFAULT 'candidate'
             CHECK(support_state IN ('candidate','supported','corroborated','contested','refuted'));
         ALTER TABLE knowledge ADD COLUMN lifecycle_state TEXT NOT NULL DEFAULT 'active'
             CHECK(lifecycle_state IN ('active','superseded','archived'));

         UPDATE knowledge
         SET legacy_status = status,
             support_state = CASE WHEN status = 'disputed' THEN 'contested' ELSE 'candidate' END,
             lifecycle_state = CASE WHEN status = 'obsolete' THEN 'archived' ELSE 'active' END;

         UPDATE knowledge
         SET lifecycle_state = 'superseded'
         WHERE id IN (SELECT supersedes_id FROM knowledge WHERE supersedes_id IS NOT NULL);

         CREATE TABLE evidence (
             id TEXT PRIMARY KEY,
             origin_type TEXT NOT NULL CHECK(origin_type IN (
                 'user_input','document','web','tool_output','model_output','task_outcome','system_generated'
             )),
             source_family TEXT NOT NULL CHECK(length(trim(source_family)) > 0),
             locator TEXT,
             title TEXT,
             content_sha256 TEXT CHECK(content_sha256 IS NULL OR length(content_sha256) = 64),
             excerpt TEXT CHECK(excerpt IS NULL OR length(excerpt) <= 4000),
             observed_at INTEGER,
             captured_at INTEGER NOT NULL,
             ingested_at INTEGER NOT NULL,
             trust_zone TEXT NOT NULL DEFAULT 'untrusted'
                 CHECK(trust_zone IN ('untrusted','curated','quarantined')),
             review_note TEXT
         );

         CREATE TABLE knowledge_evidence (
             knowledge_id TEXT NOT NULL REFERENCES knowledge(id),
             evidence_id TEXT NOT NULL REFERENCES evidence(id),
             relation TEXT NOT NULL
                 CHECK(relation IN ('supports','contradicts','contextualizes')),
             created_at INTEGER NOT NULL,
             PRIMARY KEY(knowledge_id, evidence_id, relation)
         );

         CREATE TABLE audit_events (
             id TEXT PRIMARY KEY,
             entity_type TEXT NOT NULL,
             entity_id TEXT NOT NULL,
             event_type TEXT NOT NULL,
             actor TEXT NOT NULL,
             reason TEXT NOT NULL,
             from_value TEXT,
             to_value TEXT,
             created_at INTEGER NOT NULL
         );

         CREATE INDEX idx_knowledge_lifecycle_support
             ON knowledge(lifecycle_state, support_state);
         CREATE INDEX idx_evidence_trust_family
             ON evidence(trust_zone, source_family);
         CREATE INDEX idx_knowledge_evidence_evidence
             ON knowledge_evidence(evidence_id);
         CREATE INDEX idx_audit_entity_created
             ON audit_events(entity_type, entity_id, created_at);"
    )?;

    insert_audit_event(
        &tx,
        AuditEvent {
            entity_type: "schema",
            entity_id: "2",
            event_type: "schema_migrated",
            actor: "migration",
            reason: "Migrated schema v1 to v2 using conservative epistemic mapping.",
            from_value: Some("1"),
            to_value: Some("2"),
        },
    )?;
    tx.execute(
        "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
        params![2, now_unix()?],
    )?;
    tx.commit()?;
    Ok(())
}



fn migrate_v3(conn: &Connection) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "CREATE TABLE curiosity_sessions (
            id TEXT PRIMARY KEY,
            status TEXT NOT NULL CHECK(status IN ('active','paused','completed','cancelled')),
            created_at_ms INTEGER NOT NULL,
            updated_at_ms INTEGER NOT NULL,
            max_compute_units INTEGER NOT NULL CHECK(max_compute_units >= 0),
            max_wall_time_ms INTEGER NOT NULL CHECK(max_wall_time_ms > 0),
            max_model_calls INTEGER NOT NULL CHECK(max_model_calls >= 0),
            max_evidence_items INTEGER NOT NULL CHECK(max_evidence_items >= 0),
            used_compute_units INTEGER NOT NULL DEFAULT 0 CHECK(used_compute_units >= 0),
            used_wall_time_ms INTEGER NOT NULL DEFAULT 0 CHECK(used_wall_time_ms >= 0),
            used_model_calls INTEGER NOT NULL DEFAULT 0 CHECK(used_model_calls >= 0),
            used_evidence_items INTEGER NOT NULL DEFAULT 0 CHECK(used_evidence_items >= 0),
            max_queue INTEGER NOT NULL CHECK(max_queue > 0),
            max_jobs INTEGER NOT NULL CHECK(max_jobs > 0),
            dispatched_jobs INTEGER NOT NULL DEFAULT 0 CHECK(dispatched_jobs >= 0),
            max_depth INTEGER NOT NULL CHECK(max_depth >= 0),
            policy_json TEXT NOT NULL CHECK(length(policy_json) <= 4096),
            policy_version INTEGER NOT NULL DEFAULT 1 CHECK(policy_version > 0),
            version INTEGER NOT NULL DEFAULT 1 CHECK(version > 0)
        );

        CREATE TABLE curiosity_jobs (
            id TEXT PRIMARY KEY,
            session_id TEXT NOT NULL REFERENCES curiosity_sessions(id) ON DELETE RESTRICT,
            parent_job_id TEXT REFERENCES curiosity_jobs(id) ON DELETE RESTRICT,
            idempotency_key TEXT NOT NULL,
            dedupe_key TEXT NOT NULL,
            question TEXT NOT NULL CHECK(length(trim(question)) > 0 AND length(question) <= 2000),
            origin TEXT NOT NULL CHECK(origin IN (
                'blocking_unknown','contradiction','stale_claim','recurring_failure',
                'procedure_uncertainty','discriminating_experiment','user_requested'
            )),
            candidate_json TEXT NOT NULL CHECK(length(candidate_json) <= 32768),
            score REAL NOT NULL,
            state TEXT NOT NULL CHECK(state IN (
                'queued','running','completed','cancelled','failed','expired','rejected','interrupted'
            )),
            estimated_compute_units INTEGER NOT NULL CHECK(estimated_compute_units >= 0),
            estimated_wall_time_ms INTEGER NOT NULL CHECK(estimated_wall_time_ms > 0),
            estimated_model_calls INTEGER NOT NULL CHECK(estimated_model_calls >= 0),
            estimated_evidence_items INTEGER NOT NULL CHECK(estimated_evidence_items >= 0),
            actual_compute_units INTEGER CHECK(actual_compute_units IS NULL OR actual_compute_units >= 0),
            actual_wall_time_ms INTEGER CHECK(actual_wall_time_ms IS NULL OR actual_wall_time_ms >= 0),
            actual_model_calls INTEGER CHECK(actual_model_calls IS NULL OR actual_model_calls >= 0),
            actual_evidence_items INTEGER CHECK(actual_evidence_items IS NULL OR actual_evidence_items >= 0),
            created_at_ms INTEGER NOT NULL,
            updated_at_ms INTEGER NOT NULL,
            deadline_ms INTEGER NOT NULL,
            lease_token TEXT,
            lease_expires_at_ms INTEGER,
            cancel_requested INTEGER NOT NULL DEFAULT 0 CHECK(cancel_requested IN (0,1)),
            result_json TEXT CHECK(result_json IS NULL OR length(result_json) <= 65536),
            error_code TEXT,
            UNIQUE(session_id, idempotency_key)
        );

        CREATE TABLE curiosity_cooldowns (
            session_id TEXT NOT NULL REFERENCES curiosity_sessions(id) ON DELETE RESTRICT,
            dedupe_key TEXT NOT NULL,
            expires_at_ms INTEGER NOT NULL,
            reason TEXT NOT NULL,
            last_job_id TEXT REFERENCES curiosity_jobs(id) ON DELETE RESTRICT,
            PRIMARY KEY(session_id, dedupe_key)
        );

        CREATE TABLE curiosity_job_events (
            event_id TEXT PRIMARY KEY,
            job_id TEXT NOT NULL REFERENCES curiosity_jobs(id) ON DELETE RESTRICT,
            event_type TEXT NOT NULL,
            actor TEXT NOT NULL,
            occurred_at_ms INTEGER NOT NULL,
            details_json TEXT NOT NULL CHECK(length(details_json) <= 16384)
        );

        CREATE TABLE curiosity_session_events (
            event_id TEXT PRIMARY KEY,
            session_id TEXT NOT NULL REFERENCES curiosity_sessions(id) ON DELETE RESTRICT,
            event_type TEXT NOT NULL,
            actor TEXT NOT NULL,
            occurred_at_ms INTEGER NOT NULL,
            details_json TEXT NOT NULL CHECK(length(details_json) <= 16384)
        );

        CREATE UNIQUE INDEX idx_curiosity_active_dedupe
            ON curiosity_jobs(session_id, dedupe_key)
            WHERE state IN ('queued','running');
        CREATE TRIGGER curiosity_queue_capacity_insert
            BEFORE INSERT ON curiosity_jobs
            WHEN NEW.state = 'queued'
             AND (
                SELECT COUNT(*) FROM curiosity_jobs
                WHERE session_id = NEW.session_id AND state = 'queued'
             ) >= (
                SELECT max_queue FROM curiosity_sessions WHERE id = NEW.session_id
             )
            BEGIN SELECT RAISE(ABORT, 'curiosity queue capacity reached'); END;
        CREATE TRIGGER curiosity_queue_capacity_update
            BEFORE UPDATE OF state ON curiosity_jobs
            WHEN NEW.state = 'queued' AND OLD.state != 'queued'
             AND (
                SELECT COUNT(*) FROM curiosity_jobs
                WHERE session_id = NEW.session_id AND state = 'queued'
             ) >= (
                SELECT max_queue FROM curiosity_sessions WHERE id = NEW.session_id
             )
            BEGIN SELECT RAISE(ABORT, 'curiosity queue capacity reached'); END;

        CREATE INDEX idx_curiosity_jobs_session_state
            ON curiosity_jobs(session_id, state, score DESC, created_at_ms ASC);
        CREATE INDEX idx_curiosity_jobs_deadline
            ON curiosity_jobs(state, deadline_ms, lease_expires_at_ms);
        CREATE INDEX idx_curiosity_job_events_job_time
            ON curiosity_job_events(job_id, occurred_at_ms);
        CREATE INDEX idx_curiosity_session_events_session_time
            ON curiosity_session_events(session_id, occurred_at_ms);

        CREATE TRIGGER curiosity_job_events_no_update
            BEFORE UPDATE ON curiosity_job_events
            BEGIN SELECT RAISE(ABORT, 'curiosity job events are append-only'); END;
        CREATE TRIGGER curiosity_job_events_no_delete
            BEFORE DELETE ON curiosity_job_events
            BEGIN SELECT RAISE(ABORT, 'curiosity job events are append-only'); END;
        CREATE TRIGGER curiosity_session_events_no_update
            BEFORE UPDATE ON curiosity_session_events
            BEGIN SELECT RAISE(ABORT, 'curiosity session events are append-only'); END;
        CREATE TRIGGER curiosity_session_events_no_delete
            BEFORE DELETE ON curiosity_session_events
            BEGIN SELECT RAISE(ABORT, 'curiosity session events are append-only'); END;"
    )?;

    insert_audit_event(
        &tx,
        AuditEvent {
            entity_type: "schema",
            entity_id: "3",
            event_type: "schema_migrated",
            actor: "migration",
            reason: "Added durable bounded curiosity sessions, jobs, cooldowns, and append-only events.",
            from_value: Some("2"),
            to_value: Some("3"),
        },
    )?;
    tx.execute(
        "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
        params![3, now_unix()?],
    )?;
    tx.commit()?;
    Ok(())
}


fn migrate_v4(conn: &Connection) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "CREATE TABLE curiosity_research_requests (
            id TEXT PRIMARY KEY CHECK(length(trim(id)) > 0 AND length(id) <= 128),
            candidate_id TEXT NOT NULL CHECK(length(trim(candidate_id)) > 0 AND length(candidate_id) <= 128),
            question TEXT NOT NULL CHECK(length(trim(question)) > 0 AND length(question) <= 2000),
            rationale TEXT NOT NULL CHECK(length(trim(rationale)) > 0 AND length(rationale) <= 2000),
            requested_at_ms INTEGER NOT NULL CHECK(requested_at_ms >= 0),
            expires_at_ms INTEGER NOT NULL CHECK(expires_at_ms > requested_at_ms),
            updated_at_ms INTEGER NOT NULL CHECK(updated_at_ms >= requested_at_ms),
            version INTEGER NOT NULL DEFAULT 1 CHECK(version > 0),
            status TEXT NOT NULL CHECK(status IN ('pending','supplied','declined','expired'))
        );

        CREATE TABLE curiosity_research_request_events (
            event_id TEXT PRIMARY KEY CHECK(length(trim(event_id)) > 0 AND length(event_id) <= 128),
            request_id TEXT NOT NULL REFERENCES curiosity_research_requests(id) ON DELETE RESTRICT,
            event_type TEXT NOT NULL CHECK(event_type IN (
                'request_created','request_supplied','request_declined','request_expired'
            )),
            actor TEXT NOT NULL CHECK(length(trim(actor)) > 0 AND length(actor) <= 128),
            occurred_at_ms INTEGER NOT NULL CHECK(occurred_at_ms >= 0),
            details_json TEXT NOT NULL CHECK(length(details_json) <= 16384)
        );

        CREATE INDEX idx_curiosity_research_request_status_expiry
            ON curiosity_research_requests(status, expires_at_ms, requested_at_ms);
        CREATE INDEX idx_curiosity_research_request_events_request_time
            ON curiosity_research_request_events(request_id, occurred_at_ms, event_id);

        CREATE TRIGGER curiosity_research_request_immutable_fields
            BEFORE UPDATE ON curiosity_research_requests
            WHEN NEW.id != OLD.id
              OR NEW.candidate_id != OLD.candidate_id
              OR NEW.question != OLD.question
              OR NEW.rationale != OLD.rationale
              OR NEW.requested_at_ms != OLD.requested_at_ms
              OR NEW.expires_at_ms != OLD.expires_at_ms
              OR OLD.status != 'pending'
              OR NEW.status = 'pending'
              OR NEW.version != OLD.version + 1
              OR NEW.updated_at_ms < OLD.updated_at_ms
            BEGIN SELECT RAISE(ABORT, 'research request fields are immutable; only one terminal transition is allowed'); END;

        CREATE TRIGGER curiosity_research_request_no_delete
            BEFORE DELETE ON curiosity_research_requests
            BEGIN SELECT RAISE(ABORT, 'research requests are retained for audit'); END;

        CREATE TRIGGER curiosity_research_request_events_no_update
            BEFORE UPDATE ON curiosity_research_request_events
            BEGIN SELECT RAISE(ABORT, 'research request events are append-only'); END;
        CREATE TRIGGER curiosity_research_request_events_no_delete
            BEFORE DELETE ON curiosity_research_request_events
            BEGIN SELECT RAISE(ABORT, 'research request events are append-only'); END;"
    )?;

    insert_audit_event(
        &tx,
        AuditEvent {
            entity_type: "schema",
            entity_id: "4",
            event_type: "schema_migrated",
            actor: "migration",
            reason: "Added durable user-mediated curiosity research requests with append-only decision history.",
            from_value: Some("3"),
            to_value: Some("4"),
        },
    )?;
    tx.execute(
        "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
        params![4, now_unix()?],
    )?;
    tx.commit()?;
    Ok(())
}
