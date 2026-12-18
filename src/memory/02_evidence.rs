pub fn link_evidence(
    conn: &Connection,
    knowledge_id: &str,
    evidence_id: &str,
    relation: EvidenceRelation,
) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO knowledge_evidence(knowledge_id, evidence_id, relation, created_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![knowledge_id, evidence_id, relation.as_str(), now_unix()?],
    )
    .context("linking evidence to knowledge")?;
    insert_audit_event(
        &tx,
        AuditEvent {
            entity_type: "knowledge",
            entity_id: knowledge_id,
            event_type: "evidence_linked",
            actor: "user_or_host",
            reason:
                "Linked a provenance record; untrusted evidence does not promote claim support.",
            from_value: None,
            to_value: Some(relation.as_str()),
        },
    )?;
    recompute_claim_support(&tx, knowledge_id)?;
    tx.commit()?;
    Ok(())
}

pub fn review_evidence(
    conn: &Connection,
    evidence_id: &str,
    trust_zone: EvidenceTrustZone,
    reason: &str,
) -> Result<()> {
    if reason.trim().is_empty() {
        return Err(anyhow!("evidence review reason cannot be empty"));
    }
    if reason.trim().chars().count() > 8_192 {
        return Err(anyhow!("evidence review reason exceeds 8192 characters"));
    }

    let tx = conn.unchecked_transaction()?;
    let previous: EvidenceTrustZone = tx
        .query_row(
            "SELECT trust_zone FROM evidence WHERE id = ?1",
            [evidence_id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| anyhow!("unknown evidence id: {evidence_id}"))?;

    tx.execute(
        "UPDATE evidence SET trust_zone = ?1, review_note = ?2 WHERE id = ?3",
        params![trust_zone.as_str(), reason.trim(), evidence_id],
    )?;
    insert_audit_event(
        &tx,
        AuditEvent {
            entity_type: "evidence",
            entity_id: evidence_id,
            event_type: "evidence_trust_reviewed",
            actor: "user_review",
            reason: reason.trim(),
            from_value: Some(previous.as_str()),
            to_value: Some(trust_zone.as_str()),
        },
    )?;

    let mut statement =
        tx.prepare("SELECT DISTINCT knowledge_id FROM knowledge_evidence WHERE evidence_id = ?1")?;
    let claims = statement
        .query_map([evidence_id], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(statement);

    for claim_id in claims {
        recompute_claim_support(&tx, &claim_id)?;
    }

    tx.commit()?;
    Ok(())
}

pub fn list_evidence_for_claim(
    conn: &Connection,
    knowledge_id: &str,
) -> Result<Vec<LinkedEvidence>> {
    let mut statement = conn.prepare(
        "SELECT e.id, e.origin_type, e.source_family, e.locator, e.title,
                e.content_sha256, e.excerpt, e.observed_at, e.captured_at,
                e.ingested_at, e.trust_zone, e.review_note, ke.relation
         FROM knowledge_evidence ke
         JOIN evidence e ON e.id = ke.evidence_id
         WHERE ke.knowledge_id = ?1
         ORDER BY e.ingested_at ASC, e.id ASC",
    )?;
    let rows = statement.query_map([knowledge_id], |row| {
        Ok(LinkedEvidence {
            evidence: row_to_evidence(row)?,
            relation: row.get(12)?,
        })
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .context("listing claim evidence")
}

pub fn set_claim_refuted(conn: &Connection, knowledge_id: &str, reason: &str) -> Result<()> {
    if reason.trim().is_empty() {
        return Err(anyhow!("refutation reason cannot be empty"));
    }
    if reason.trim().chars().count() > 16_384 {
        return Err(anyhow!("refutation reason exceeds 16384 characters"));
    }

    let tx = conn.unchecked_transaction()?;
    let has_curated_counter_evidence: bool = tx.query_row(
        "SELECT EXISTS(
            SELECT 1
            FROM knowledge_evidence ke
            JOIN evidence e ON e.id = ke.evidence_id
            WHERE ke.knowledge_id = ?1
              AND ke.relation = 'contradicts'
              AND e.trust_zone = 'curated'
         )",
        [knowledge_id],
        |row| row.get(0),
    )?;
    if !has_curated_counter_evidence {
        return Err(anyhow!(
            "refuting a claim requires curated contradictory evidence"
        ));
    }

    let previous: ClaimSupport = tx
        .query_row(
            "SELECT support_state FROM knowledge WHERE id = ?1",
            [knowledge_id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| anyhow!("unknown knowledge id: {knowledge_id}"))?;
    tx.execute(
        "UPDATE knowledge SET support_state = 'refuted' WHERE id = ?1",
        [knowledge_id],
    )?;
    insert_audit_event(
        &tx,
        AuditEvent {
            entity_type: "knowledge",
            entity_id: knowledge_id,
            event_type: "claim_refuted",
            actor: "user_review",
            reason: reason.trim(),
            from_value: Some(previous.as_str()),
            to_value: Some(ClaimSupport::Refuted.as_str()),
        },
    )?;
    tx.commit()?;
    Ok(())
}

fn recompute_claim_support(conn: &Connection, knowledge_id: &str) -> Result<()> {
    let previous: ClaimSupport = conn
        .query_row(
            "SELECT support_state FROM knowledge WHERE id = ?1",
            [knowledge_id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| anyhow!("unknown knowledge id: {knowledge_id}"))?;

    // Refutation is an explicit review decision and cannot be silently undone
    // by attaching more evidence. A reviewer must create a new version instead.
    if previous == ClaimSupport::Refuted {
        return Ok(());
    }

    let (supporting_families, contradicting_families): (i64, i64) = conn.query_row(
        "SELECT
             COUNT(DISTINCT CASE WHEN ke.relation = 'supports' THEN e.source_family END),
             COUNT(DISTINCT CASE WHEN ke.relation = 'contradicts' THEN e.source_family END)
         FROM knowledge_evidence ke
         JOIN evidence e ON e.id = ke.evidence_id
         WHERE ke.knowledge_id = ?1
           AND e.trust_zone = 'curated'",
        [knowledge_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;

    let next = if contradicting_families > 0 {
        ClaimSupport::Contested
    } else if supporting_families >= 2 {
        ClaimSupport::Corroborated
    } else if supporting_families == 1 {
        ClaimSupport::Supported
    } else {
        ClaimSupport::Candidate
    };

    if next != previous {
        conn.execute(
            "UPDATE knowledge SET support_state = ?1 WHERE id = ?2",
            params![next.as_str(), knowledge_id],
        )?;
        insert_audit_event(
            conn,
            AuditEvent {
                entity_type: "knowledge",
                entity_id: knowledge_id,
                event_type: "claim_support_changed",
                actor: "deterministic_evidence_policy",
                reason:
                    "Recomputed claim support from curated evidence and distinct source families.",
                from_value: Some(previous.as_str()),
                to_value: Some(next.as_str()),
            },
        )?;
    }
    Ok(())
}

struct AuditEvent<'a> {
    entity_type: &'a str,
    entity_id: &'a str,
    event_type: &'a str,
    actor: &'a str,
    reason: &'a str,
    from_value: Option<&'a str>,
    to_value: Option<&'a str>,
}

fn insert_audit_event(conn: &Connection, event: AuditEvent<'_>) -> Result<()> {
    conn.execute(
        "INSERT INTO audit_events(
            id, entity_type, entity_id, event_type, actor, reason,
            from_value, to_value, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            Uuid::new_v4().to_string(),
            event.entity_type,
            event.entity_id,
            event.event_type,
            event.actor,
            event.reason,
            event.from_value,
            event.to_value,
            now_unix()?
        ],
    )?;
    Ok(())
}

/// Return only active claims that have admissible evidence support.
/// Candidate, contested, refuted, superseded, and archived claims are never
/// eligible for automatic answer generation.
pub fn search_answerable_records(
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
           AND k.support_state IN ('supported','corroborated')
         ORDER BY bm25(knowledge_fts), k.created_at DESC, k.id ASC
         LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![fts_query, limit.min(100) as i64], row_to_record)?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .context("searching answerable knowledge")
}

pub fn schema_version(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |r| r.get(0),
    )?)
}

/// Create a self-contained, integrity-checked snapshot using SQLite's online
/// backup API. This is safe for a live WAL database. Do not copy only the
/// database file with a filesystem copy while SQLite is running.
pub fn backup_database(conn: &Connection, destination: impl AsRef<Path>) -> Result<PathBuf> {
    let destination = destination.as_ref();
    if destination.exists() {
        return Err(anyhow!(
            "backup destination already exists: {}",
            destination.display()
        ));
    }
    ensure_database_parent(destination)?;

    let source_path: String = conn
        .query_row(
            "SELECT file FROM pragma_database_list WHERE name = 'main'",
            [],
            |row| row.get(0),
        )
        .context("reading source database path for backup")?;
    if source_path.is_empty() {
        return Err(anyhow!("backups of in-memory databases are not supported"));
    }

    let canonical_source = fs::canonicalize(&source_path)
        .with_context(|| format!("resolving source database {}", source_path))?;
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let canonical_parent = fs::canonicalize(parent)
        .with_context(|| format!("resolving backup directory {}", parent.display()))?;
    let file_name = destination
        .file_name()
        .ok_or_else(|| anyhow!("backup destination must name a file"))?;
    let canonical_destination = canonical_parent.join(file_name);

    #[cfg(windows)]
    let same_file = canonical_source
        .to_string_lossy()
        .eq_ignore_ascii_case(&canonical_destination.to_string_lossy());
    #[cfg(not(windows))]
    let same_file = canonical_source == canonical_destination;

    if same_file {
        return Err(anyhow!(
            "backup destination must differ from the source database"
        ));
    }

    let mut destination_connection = Connection::open(&canonical_destination)
        .with_context(|| format!("creating backup {}", canonical_destination.display()))?;
    destination_connection.busy_timeout(std::time::Duration::from_secs(5))?;

    let backup_result = (|| -> Result<()> {
        let backup = Backup::new(conn, &mut destination_connection)
            .context("starting SQLite online backup")?;
        backup
            .run_to_completion(64, std::time::Duration::from_millis(5), None)
            .context("copying SQLite database snapshot")
    })();

    if let Err(error) = backup_result {
        drop(destination_connection);
        let _ = fs::remove_file(&canonical_destination);
        return Err(error);
    }

    let verification = (|| -> Result<()> {
        let integrity = integrity_check(&destination_connection)?;
        if integrity != "ok" {
            return Err(anyhow!("backup failed SQLite integrity_check: {integrity}"));
        }
        let version = schema_version(&destination_connection)?;
        if version != SCHEMA_VERSION {
            return Err(anyhow!(
                "backup schema version {version} does not match expected {SCHEMA_VERSION}"
            ));
        }
        verify_fts_index(&destination_connection).context("verifying FTS5 index in backup")?;
        let foreign_key_violations: i64 = destination_connection.query_row(
            "SELECT COUNT(*) FROM pragma_foreign_key_check",
            [],
            |row| row.get(0),
        )?;
        if foreign_key_violations != 0 {
            return Err(anyhow!(
                "backup contains {foreign_key_violations} foreign-key violations"
            ));
        }

        let source_counts = database_content_counts(conn)?;
        let backup_counts = database_content_counts(&destination_connection)?;
        if source_counts != backup_counts {
            return Err(anyhow!(
                "backup count mismatch: source={source_counts:?}, backup={backup_counts:?}"
            ));
        }
        Ok(())
    })();

    drop(destination_connection);

    if let Err(error) = verification {
        let _ = fs::remove_file(&canonical_destination);
        return Err(error);
    }

    if let Err(error) = fs::OpenOptions::new()
        .write(true)
        .open(&canonical_destination)
        .and_then(|file| file.sync_all())
    {
        let _ = fs::remove_file(&canonical_destination);
        return Err(error)
            .with_context(|| format!("flushing backup file {}", canonical_destination.display()));
    }

    Ok(canonical_destination)
}

/// Restore a validated v2 backup into a new destination file.
/// Existing files are never replaced; callers must explicitly choose a new path.
