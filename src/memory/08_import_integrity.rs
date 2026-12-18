fn validate_imported_database(conn: &Connection, expected: &JsonlCounts) -> Result<()> {
    if schema_version(conn)? != SCHEMA_VERSION {
        return Err(anyhow!(
            "imported database has an unexpected schema version"
        ));
    }
    if integrity_check(conn)? != "ok" {
        return Err(anyhow!("imported database failed SQLite integrity_check"));
    }

    let actual_counts = jsonl_counts(conn)?;
    if actual_counts != *expected {
        return Err(anyhow!(
            "imported database counts do not match the JSONL manifest"
        ));
    }
    verify_fts_index(conn).context("verifying rebuilt FTS5 index after JSONL import")?;

    let foreign_key_violations: i64 =
        conn.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |row| {
            row.get(0)
        })?;
    if foreign_key_violations != 0 {
        return Err(anyhow!(
            "imported database contains {foreign_key_violations} foreign-key violations"
        ));
    }
    Ok(())
}

pub fn import_jsonl_database(
    source: impl AsRef<Path>,
    destination: impl AsRef<Path>,
) -> Result<PathBuf> {
    let source = source.as_ref();
    let destination = destination.as_ref();

    if destination.exists() {
        return Err(anyhow!(
            "JSONL import destination already exists: {}",
            destination.display()
        ));
    }

    let validated = read_validated_jsonl(source)?;
    ensure_database_parent(destination)?;

    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = destination
        .file_name()
        .ok_or_else(|| anyhow!("JSONL import destination must name a file"))?;
    let staging_path = parent.join(format!(
        ".{}.{}.staging.db",
        file_name.to_string_lossy(),
        Uuid::new_v4()
    ));

    let import_result = (|| -> Result<()> {
        let conn = open_database(&staging_path)?;
        {
            let tx = conn.unchecked_transaction()?;
            tx.execute_batch(
                "DELETE FROM knowledge_evidence;
                 DELETE FROM evidence;
                 DELETE FROM knowledge;
                 DELETE FROM audit_events;
                 DELETE FROM schema_migrations;",
            )?;

            for record in &validated.schema_migrations {
                tx.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![record.version, record.applied_at],
                )?;
            }

            for record in &validated.knowledge {
                tx.execute(
                    "INSERT INTO knowledge(
                        rowid, id, kind, text, status, source, created_at,
                        supersedes_id, legacy_status, support_state, lifecycle_state
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8, ?9, ?10)",
                    params![
                        record.rowid,
                        record.id,
                        record.kind,
                        record.text,
                        record.status,
                        record.source,
                        record.created_at,
                        record.legacy_status,
                        record.support_state,
                        record.lifecycle_state
                    ],
                )?;
            }
            for record in &validated.knowledge {
                if let Some(previous_id) = &record.supersedes_id {
                    tx.execute(
                        "UPDATE knowledge SET supersedes_id = ?1 WHERE id = ?2",
                        params![previous_id, record.id],
                    )?;
                }
            }

            for record in &validated.evidence {
                tx.execute(
                    "INSERT INTO evidence(
                        id, origin_type, source_family, locator, title, content_sha256,
                        excerpt, observed_at, captured_at, ingested_at, trust_zone, review_note
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    params![
                        record.id,
                        record.origin_type,
                        record.source_family,
                        record.locator,
                        record.title,
                        record.content_sha256,
                        record.excerpt,
                        record.observed_at,
                        record.captured_at,
                        record.ingested_at,
                        record.trust_zone,
                        record.review_note
                    ],
                )?;
            }

            for record in &validated.links {
                tx.execute(
                    "INSERT INTO knowledge_evidence(
                        knowledge_id, evidence_id, relation, created_at
                     ) VALUES (?1, ?2, ?3, ?4)",
                    params![
                        record.knowledge_id,
                        record.evidence_id,
                        record.relation,
                        record.created_at
                    ],
                )?;
            }

            for record in &validated.audit_events {
                tx.execute(
                    "INSERT INTO audit_events(
                        id, entity_type, entity_id, event_type, actor, reason,
                        from_value, to_value, created_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        record.id,
                        record.entity_type,
                        record.entity_id,
                        record.event_type,
                        record.actor,
                        record.reason,
                        record.from_value,
                        record.to_value,
                        record.created_at
                    ],
                )?;
            }
            tx.commit().context("committing JSONL import transaction")?;
        }

        // Rebuild the derived lexical index from canonical knowledge rows.
        conn.execute(
            "INSERT INTO knowledge_fts(knowledge_fts) VALUES ('rebuild')",
            [],
        )
        .context("rebuilding FTS5 index after JSONL import")?;
        validate_imported_database(&conn, &validated.header.counts)?;

        let busy: i64 = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
        if busy != 0 {
            return Err(anyhow!("imported database could not checkpoint its WAL"));
        }
        drop(conn);

        publish_new_file(&staging_path, destination)?;
        Ok(())
    })();

    if let Err(error) = import_result {
        remove_temporary_database(&staging_path);
        return Err(error);
    }

    Ok(destination.to_path_buf())
}

fn verify_fts_index_in_transaction(conn: &Connection) -> Result<()> {
    conn.execute(
        "INSERT INTO knowledge_fts(knowledge_fts, rank) VALUES ('integrity-check', 1)",
        [],
    )
    .context("checking FTS5 index against canonical knowledge content")?;

    let knowledge_count: i64 =
        conn.query_row("SELECT COUNT(*) FROM knowledge", [], |row| row.get(0))?;
    let fts_count: i64 =
        conn.query_row("SELECT COUNT(*) FROM knowledge_fts", [], |row| row.get(0))?;
    if fts_count != knowledge_count {
        return Err(anyhow!(
            "FTS5 row count mismatch: index={fts_count}, knowledge={knowledge_count}"
        ));
    }
    Ok(())
}

/// Verify that the FTS5 index matches the canonical knowledge table.
pub fn verify_fts_index(conn: &Connection) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    verify_fts_index_in_transaction(&tx)?;
    tx.commit()?;
    Ok(())
}

/// Rebuild only the derived FTS5 index; canonical claims and evidence are untouched.
pub fn rebuild_fts_index(conn: &Connection) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO knowledge_fts(knowledge_fts) VALUES ('rebuild')",
        [],
    )
    .context("rebuilding FTS5 index from canonical knowledge content")?;
    verify_fts_index_in_transaction(&tx)?;
    tx.commit()?;
    Ok(())
}

pub fn integrity_check(conn: &Connection) -> Result<String> {
    Ok(conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?)
}

fn row_to_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<KnowledgeRecord> {
    Ok(KnowledgeRecord {
        id: row.get(0)?,
        kind: row.get(1)?,
        text: row.get(2)?,
        status: row.get(3)?,
        source: row.get(4)?,
        created_at: row.get(5)?,
        supersedes_id: row.get(6)?,
        support_state: row.get(7)?,
        lifecycle_state: row.get(8)?,
        legacy_status: row.get(9)?,
    })
}

fn row_to_evidence(row: &rusqlite::Row<'_>) -> rusqlite::Result<EvidenceRecord> {
    Ok(EvidenceRecord {
        id: row.get(0)?,
        origin_type: row.get(1)?,
        source_family: row.get(2)?,
        locator: row.get(3)?,
        title: row.get(4)?,
        content_sha256: row.get(5)?,
        excerpt: row.get(6)?,
        observed_at: row.get(7)?,
        captured_at: row.get(8)?,
        ingested_at: row.get(9)?,
        trust_zone: row.get(10)?,
        review_note: row.get(11)?,
    })
}

fn validate_kind(value: &str) -> Result<()> {
    if ["fact", "episode", "procedure", "question"].contains(&value) {
        Ok(())
    } else {
        Err(anyhow!("invalid knowledge kind: {value}"))
    }
}
fn validate_status(value: &str) -> Result<()> {
    if [
        "verified",
        "corroborated",
        "provisional",
        "hypothesis",
        "disputed",
        "obsolete",
        "unknown",
    ]
    .contains(&value)
    {
        Ok(())
    } else {
        Err(anyhow!("invalid epistemic status: {value}"))
    }
}
fn now_unix() -> Result<i64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64)
}

