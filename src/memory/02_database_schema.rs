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

