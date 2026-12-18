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

pub fn add_record(
    conn: &Connection,
    kind: &str,
    text: &str,
    status: &str,
    source: &str,
    supersedes_id: Option<&str>,
) -> Result<KnowledgeRecord> {
    validate_kind(kind)?;
    validate_status(status)?;
    if text.trim().is_empty() {
        return Err(anyhow!("knowledge text cannot be empty"));
    }
    if text.trim().chars().count() > 100_000 {
        return Err(anyhow!("knowledge text exceeds 100000 characters"));
    }
    if source.trim().is_empty() {
        return Err(anyhow!("knowledge source cannot be empty"));
    }
    if source.trim().chars().count() > 4_096 {
        return Err(anyhow!("knowledge source exceeds 4096 characters"));
    }

    let tx = conn.unchecked_transaction()?;
    let created_at = now_unix()?;
    let record = KnowledgeRecord {
        id: Uuid::new_v4().to_string(),
        kind: kind.to_owned(),
        text: text.trim().to_owned(),
        status: status.to_owned(),
        source: source.trim().to_owned(),
        created_at,
        supersedes_id: supersedes_id.map(str::to_owned),
        support_state: ClaimSupport::Candidate,
        lifecycle_state: MemoryLifecycle::Active,
        legacy_status: status.to_owned(),
    };

    tx.execute(
        "INSERT INTO knowledge(
            id, kind, text, status, source, created_at, supersedes_id,
            legacy_status, support_state, lifecycle_state
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            record.id,
            record.kind,
            record.text,
            record.status,
            record.source,
            record.created_at,
            record.supersedes_id,
            record.legacy_status,
            record.support_state.as_str(),
            record.lifecycle_state.as_str()
        ],
    )
    .context("inserting knowledge record")?;

    insert_audit_event(
        &tx,
        AuditEvent {
            entity_type: "knowledge",
            entity_id: &record.id,
            event_type: "knowledge_created",
            actor: "user_or_host",
            reason: "Created a new candidate memory record.",
            from_value: None,
            to_value: Some(ClaimSupport::Candidate.as_str()),
        },
    )?;

    if let Some(previous_id) = supersedes_id {
        tx.execute(
            "UPDATE knowledge SET lifecycle_state = 'superseded' WHERE id = ?1",
            [previous_id],
        )
        .context("marking predecessor as superseded")?;
        insert_audit_event(
            &tx,
            AuditEvent {
                entity_type: "knowledge",
                entity_id: previous_id,
                event_type: "knowledge_superseded",
                actor: "user_or_host",
                reason: "A newer record explicitly superseded this record.",
                from_value: Some(MemoryLifecycle::Active.as_str()),
                to_value: Some(MemoryLifecycle::Superseded.as_str()),
            },
        )?;
    }

    tx.commit()?;
    Ok(record)
}

pub fn get_record(conn: &Connection, id: &str) -> Result<Option<KnowledgeRecord>> {
    conn.query_row(
        "SELECT id, kind, text, status, source, created_at, supersedes_id,
                support_state, lifecycle_state, legacy_status
         FROM knowledge WHERE id = ?1",
        [id],
        row_to_record,
    )
    .optional()
    .context("reading knowledge record")
}

pub fn search_records(
    conn: &Connection,
    query: &str,
    limit: usize,
) -> Result<Vec<KnowledgeRecord>> {
    let Some(fts_query) = build_fts_query(query) else {
        return Ok(Vec::new());
    };
    let mut stmt = conn.prepare(
        "SELECT k.id, k.kind, k.text, k.status, k.source, k.created_at, k.supersedes_id,
                k.support_state, k.lifecycle_state, k.legacy_status
         FROM knowledge_fts f JOIN knowledge k ON k.rowid = f.rowid
         WHERE knowledge_fts MATCH ?1
           AND k.lifecycle_state = 'active'
           AND k.support_state <> 'refuted'
         ORDER BY bm25(knowledge_fts), k.created_at DESC, k.id ASC
         LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![fts_query, limit.min(100) as i64], row_to_record)?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .context("searching knowledge")
}

fn build_fts_query(query: &str) -> Option<String> {
    // FTS5 syntax is generated by PRIMUS, never passed through from user input.
    // Splitting on punctuation also treats words such as AND/OR as ordinary terms.
    let terms = query
        .split(|character: char| !character.is_alphanumeric())
        .filter(|term| !term.is_empty())
        .map(|term| format!("\"{term}\""))
        .collect::<Vec<_>>();

    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" AND "))
    }
}

pub fn add_evidence(conn: &Connection, input: &EvidenceInput) -> Result<EvidenceRecord> {
    let source_family = input.source_family.trim().to_lowercase();
    if source_family.is_empty() {
        return Err(anyhow!("evidence source_family cannot be empty"));
    }
    if source_family.chars().count() > 4_096 {
        return Err(anyhow!("evidence source_family exceeds 4096 characters"));
    }
    if input
        .title
        .as_ref()
        .is_some_and(|title| title.chars().count() > 8_192)
        || input
            .locator
            .as_ref()
            .is_some_and(|locator| locator.chars().count() > 16_384)
    {
        return Err(anyhow!("evidence title or locator exceeds its size limit"));
    }
    if input
        .excerpt
        .as_ref()
        .is_some_and(|excerpt| excerpt.chars().count() > 4000)
    {
        return Err(anyhow!("evidence excerpt exceeds 4000 characters"));
    }
    if let Some(hash) = &input.content_sha256 {
        if hash.len() != 64 || !hash.chars().all(|character| character.is_ascii_hexdigit()) {
            return Err(anyhow!(
                "content_sha256 must be exactly 64 hexadecimal characters"
            ));
        }
    }

    let now = now_unix()?;
    let record = EvidenceRecord {
        id: Uuid::new_v4().to_string(),
        origin_type: input.origin_type,
        source_family,
        locator: input.locator.clone(),
        title: input.title.clone(),
        content_sha256: input
            .content_sha256
            .as_ref()
            .map(|hash| hash.to_lowercase()),
        excerpt: input.excerpt.clone(),
        observed_at: input.observed_at,
        captured_at: now,
        ingested_at: now,
        trust_zone: EvidenceTrustZone::Untrusted,
        review_note: None,
    };

    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO evidence(
            id, origin_type, source_family, locator, title, content_sha256, excerpt,
            observed_at, captured_at, ingested_at, trust_zone, review_note
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            record.id,
            record.origin_type.as_str(),
            record.source_family,
            record.locator,
            record.title,
            record.content_sha256,
            record.excerpt,
            record.observed_at,
            record.captured_at,
            record.ingested_at,
            record.trust_zone.as_str(),
            record.review_note
        ],
    )
    .context("inserting evidence record")?;
    insert_audit_event(
        &tx,
        AuditEvent {
            entity_type: "evidence",
            entity_id: &record.id,
            event_type: "evidence_created",
            actor: "user_or_host",
            reason: "Evidence is untrusted until explicitly reviewed.",
            from_value: None,
            to_value: Some(EvidenceTrustZone::Untrusted.as_str()),
        },
    )?;
    tx.commit()?;
    Ok(record)
}

