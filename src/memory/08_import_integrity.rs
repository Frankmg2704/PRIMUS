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
    let existing_migrations = validated
        .schema_migrations
        .iter()
        .map(|record| record.version)
        .collect::<HashSet<_>>();
    let missing_migrations = (3..=4)
        .filter(|version| !existing_migrations.contains(version))
        .collect::<Vec<_>>();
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
                "DELETE FROM curiosity_job_events;
                 DELETE FROM curiosity_session_events;
                 DELETE FROM curiosity_cooldowns;
                 DELETE FROM curiosity_jobs;
                 DELETE FROM curiosity_sessions;
                 DELETE FROM knowledge_evidence;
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

            for version in &missing_migrations {
                tx.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![version, now_unix()?],
                )?;
                insert_audit_event(
                    &tx,
                    AuditEvent {
                        entity_type: "schema",
                        entity_id: if *version == 3 { "3" } else { "4" },
                        event_type: "schema_migrated",
                        actor: "migration",
                        reason: if *version == 3 {
                            "Imported legacy JSONL and upgraded the database to schema v3."
                        } else {
                            "Imported legacy JSONL and upgraded the database to schema v4 with durable research requests."
                        },
                        from_value: Some(if *version == 3 { "2" } else { "3" }),
                        to_value: Some(if *version == 3 { "3" } else { "4" }),
                    },
                )?;
            }

            for record in &validated.curiosity_sessions {
                tx.execute(
                    "INSERT INTO curiosity_sessions(
                        id, status, created_at_ms, updated_at_ms,
                        max_compute_units, max_wall_time_ms, max_model_calls, max_evidence_items,
                        used_compute_units, used_wall_time_ms, used_model_calls, used_evidence_items,
                        max_queue, max_jobs, dispatched_jobs, max_depth, version, policy_json, policy_version
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
                    params![
                        record.id, record.status, record.created_at_ms, record.updated_at_ms,
                        record.max_compute_units, record.max_wall_time_ms, record.max_model_calls,
                        record.max_evidence_items, record.used_compute_units, record.used_wall_time_ms,
                        record.used_model_calls, record.used_evidence_items, record.max_queue,
                        record.max_jobs, record.dispatched_jobs, record.max_depth, record.version,
                        record.policy_json, record.policy_version
                    ],
                )?;
            }

            for record in &validated.curiosity_jobs {
                tx.execute(
                    "INSERT INTO curiosity_jobs(
                        id, session_id, parent_job_id, idempotency_key, dedupe_key, question,
                        origin, candidate_json, score, state,
                        estimated_compute_units, estimated_wall_time_ms,
                        estimated_model_calls, estimated_evidence_items,
                        actual_compute_units, actual_wall_time_ms, actual_model_calls, actual_evidence_items,
                        created_at_ms, updated_at_ms, deadline_ms, lease_token,
                        lease_expires_at_ms, cancel_requested, result_json, error_code
                     ) VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25)",
                    params![
                        record.id, record.session_id, record.idempotency_key, record.dedupe_key,
                        record.question, record.origin, record.candidate_json, record.score, record.state,
                        record.estimated_compute_units, record.estimated_wall_time_ms,
                        record.estimated_model_calls, record.estimated_evidence_items,
                        record.actual_compute_units, record.actual_wall_time_ms,
                        record.actual_model_calls, record.actual_evidence_items,
                        record.created_at_ms, record.updated_at_ms, record.deadline_ms,
                        record.lease_token, record.lease_expires_at_ms, record.cancel_requested,
                        record.result_json, record.error_code
                    ],
                )?;
            }
            for record in &validated.curiosity_jobs {
                if let Some(parent_id) = &record.parent_job_id {
                    tx.execute(
                        "UPDATE curiosity_jobs SET parent_job_id = ?1 WHERE id = ?2",
                        params![parent_id, record.id],
                    )?;
                }
            }

            for record in &validated.curiosity_cooldowns {
                tx.execute(
                    "INSERT INTO curiosity_cooldowns(
                        session_id, dedupe_key, expires_at_ms, reason, last_job_id
                     ) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        record.session_id, record.dedupe_key, record.expires_at_ms,
                        record.reason, record.last_job_id
                    ],
                )?;
            }
            for record in &validated.curiosity_job_events {
                tx.execute(
                    "INSERT INTO curiosity_job_events(
                        event_id, job_id, event_type, actor, occurred_at_ms, details_json
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        record.event_id, record.job_id, record.event_type,
                        record.actor, record.occurred_at_ms, record.details_json
                    ],
                )?;
            }
            for record in &validated.curiosity_session_events {
                tx.execute(
                    "INSERT INTO curiosity_session_events(
                        event_id, session_id, event_type, actor, occurred_at_ms, details_json
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        record.event_id, record.session_id, record.event_type,
                        record.actor, record.occurred_at_ms, record.details_json
                    ],
                )?;
            }

            for record in &validated.research_requests {
                tx.execute(
                    "INSERT INTO curiosity_research_requests(
                        id, candidate_id, question, rationale, requested_at_ms,
                        expires_at_ms, updated_at_ms, version, status
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        record.id, record.candidate_id, record.question, record.rationale,
                        record.requested_at_ms, record.expires_at_ms, record.updated_at_ms,
                        record.version, record.status
                    ],
                )?;
            }
            for record in &validated.research_request_events {
                tx.execute(
                    "INSERT INTO curiosity_research_request_events(
                        event_id, request_id, event_type, actor, occurred_at_ms, details_json
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        record.event_id, record.request_id, record.event_type,
                        record.actor, record.occurred_at_ms, record.details_json
                    ],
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
        let mut expected_counts = validated.header.counts.clone();
        expected_counts.schema_migrations += missing_migrations.len() as u64;
        expected_counts.audit_events += missing_migrations.len() as u64;
        validate_imported_database(&conn, &expected_counts)?;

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

