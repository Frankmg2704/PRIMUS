pub fn export_jsonl_database(conn: &Connection, destination: impl AsRef<Path>) -> Result<PathBuf> {
    let destination = destination.as_ref();
    if destination.exists() {
        return Err(anyhow!(
            "JSONL export destination already exists: {}",
            destination.display()
        ));
    }
    ensure_database_parent(destination)?;
    if schema_version(conn)? != SCHEMA_VERSION {
        return Err(anyhow!("JSONL export requires schema v{SCHEMA_VERSION}"));
    }

    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = destination
        .file_name()
        .ok_or_else(|| anyhow!("JSONL export destination must name a file"))?;
    let temporary_path = parent.join(format!(
        ".{}.{}.tmp",
        file_name.to_string_lossy(),
        Uuid::new_v4()
    ));

    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary_path)
        .with_context(|| format!("creating temporary export {}", temporary_path.display()))?;

    let export_result = (|| -> Result<()> {
        // Establish one SQLite read snapshot before collecting any table data.
        let tx = conn.unchecked_transaction()?;
        let integrity = integrity_check(&tx)?;
        if integrity != "ok" {
            return Err(anyhow!(
                "JSONL source failed SQLite integrity_check: {integrity}"
            ));
        }
        let foreign_key_violations: i64 =
            tx.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |row| {
                row.get(0)
            })?;
        if foreign_key_violations != 0 {
            return Err(anyhow!(
                "JSONL source contains {foreign_key_violations} foreign-key violations"
            ));
        }
        let counts = jsonl_counts(&tx)?;
        let header = JsonlHeader {
            format: "primus-jsonl".to_owned(),
            format_version: JSONL_FORMAT_VERSION,
            schema_version: SCHEMA_VERSION,
            exported_at: now_unix()?,
            counts: counts.clone(),
        };

        let mut writer = BufWriter::new(file);
        write_jsonl_line(&mut writer, &JsonlLine::Header(header), None)?;
        let mut digest = Sha256State::new();

        {
            let mut statement = tx.prepare(
                "SELECT version, applied_at
                 FROM schema_migrations
                 ORDER BY version ASC",
            )?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let record = JsonlSchemaMigration {
                    version: row.get(0)?,
                    applied_at: row.get(1)?,
                };
                write_jsonl_line(
                    &mut writer,
                    &JsonlLine::SchemaMigration(record),
                    Some(&mut digest),
                )?;
            }
        }

        {
            let mut statement = tx.prepare(
                "SELECT id, status, created_at_ms, updated_at_ms,
                        max_compute_units, max_wall_time_ms, max_model_calls, max_evidence_items,
                        used_compute_units, used_wall_time_ms, used_model_calls, used_evidence_items,
                        max_queue, max_jobs, dispatched_jobs, max_depth, version, policy_json, policy_version
                 FROM curiosity_sessions ORDER BY created_at_ms ASC, id ASC",
            )?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let record = JsonlCuriositySession {
                    id: row.get(0)?, status: row.get(1)?,
                    created_at_ms: row.get(2)?, updated_at_ms: row.get(3)?,
                    max_compute_units: row.get(4)?, max_wall_time_ms: row.get(5)?,
                    max_model_calls: row.get(6)?, max_evidence_items: row.get(7)?,
                    used_compute_units: row.get(8)?, used_wall_time_ms: row.get(9)?,
                    used_model_calls: row.get(10)?, used_evidence_items: row.get(11)?,
                    max_queue: row.get(12)?, max_jobs: row.get(13)?,
                    dispatched_jobs: row.get(14)?, max_depth: row.get(15)?,
                    version: row.get(16)?, policy_json: row.get(17)?, policy_version: row.get(18)?,
                };
                write_jsonl_line(&mut writer, &JsonlLine::CuriositySession(record), Some(&mut digest))?;
            }
        }

        {
            let mut statement = tx.prepare(
                "SELECT id, session_id, parent_job_id, idempotency_key, dedupe_key, question,
                        origin, candidate_json, score, state,
                        estimated_compute_units, estimated_wall_time_ms,
                        estimated_model_calls, estimated_evidence_items,
                        actual_compute_units, actual_wall_time_ms, actual_model_calls, actual_evidence_items,
                        created_at_ms, updated_at_ms, deadline_ms, lease_token,
                        lease_expires_at_ms, cancel_requested, result_json, error_code
                 FROM curiosity_jobs ORDER BY created_at_ms ASC, id ASC",
            )?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let record = JsonlCuriosityJob {
                    id: row.get(0)?, session_id: row.get(1)?, parent_job_id: row.get(2)?,
                    idempotency_key: row.get(3)?, dedupe_key: row.get(4)?, question: row.get(5)?,
                    origin: row.get(6)?, candidate_json: row.get(7)?, score: row.get(8)?,
                    state: row.get(9)?, estimated_compute_units: row.get(10)?,
                    estimated_wall_time_ms: row.get(11)?, estimated_model_calls: row.get(12)?,
                    estimated_evidence_items: row.get(13)?, actual_compute_units: row.get(14)?,
                    actual_wall_time_ms: row.get(15)?, actual_model_calls: row.get(16)?,
                    actual_evidence_items: row.get(17)?, created_at_ms: row.get(18)?,
                    updated_at_ms: row.get(19)?, deadline_ms: row.get(20)?,
                    lease_token: row.get(21)?, lease_expires_at_ms: row.get(22)?,
                    cancel_requested: row.get(23)?, result_json: row.get(24)?, error_code: row.get(25)?,
                };
                write_jsonl_line(&mut writer, &JsonlLine::CuriosityJob(record), Some(&mut digest))?;
            }
        }

        {
            let mut statement = tx.prepare(
                "SELECT session_id, dedupe_key, expires_at_ms, reason, last_job_id
                 FROM curiosity_cooldowns ORDER BY session_id ASC, dedupe_key ASC",
            )?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let record = JsonlCuriosityCooldown {
                    session_id: row.get(0)?, dedupe_key: row.get(1)?,
                    expires_at_ms: row.get(2)?, reason: row.get(3)?, last_job_id: row.get(4)?,
                };
                write_jsonl_line(&mut writer, &JsonlLine::CuriosityCooldown(record), Some(&mut digest))?;
            }
        }

        {
            let mut statement = tx.prepare(
                "SELECT event_id, job_id, event_type, actor, occurred_at_ms, details_json
                 FROM curiosity_job_events ORDER BY occurred_at_ms ASC, event_id ASC",
            )?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let record = JsonlCuriosityJobEvent {
                    event_id: row.get(0)?, job_id: row.get(1)?, event_type: row.get(2)?,
                    actor: row.get(3)?, occurred_at_ms: row.get(4)?, details_json: row.get(5)?,
                };
                write_jsonl_line(&mut writer, &JsonlLine::CuriosityJobEvent(record), Some(&mut digest))?;
            }
        }

        {
            let mut statement = tx.prepare(
                "SELECT event_id, session_id, event_type, actor, occurred_at_ms, details_json
                 FROM curiosity_session_events ORDER BY occurred_at_ms ASC, event_id ASC",
            )?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let record = JsonlCuriositySessionEvent {
                    event_id: row.get(0)?, session_id: row.get(1)?, event_type: row.get(2)?,
                    actor: row.get(3)?, occurred_at_ms: row.get(4)?, details_json: row.get(5)?,
                };
                write_jsonl_line(&mut writer, &JsonlLine::CuriositySessionEvent(record), Some(&mut digest))?;
            }
        }

        {
            let mut statement = tx.prepare(
                "SELECT id, candidate_id, question, rationale, requested_at_ms,
                        expires_at_ms, updated_at_ms, version, status
                 FROM curiosity_research_requests ORDER BY requested_at_ms ASC, id ASC",
            )?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let record = JsonlResearchRequest {
                    id: row.get(0)?, candidate_id: row.get(1)?, question: row.get(2)?,
                    rationale: row.get(3)?, requested_at_ms: row.get(4)?, expires_at_ms: row.get(5)?,
                    updated_at_ms: row.get(6)?, version: row.get(7)?, status: row.get(8)?,
                };
                write_jsonl_line(&mut writer, &JsonlLine::ResearchRequest(record), Some(&mut digest))?;
            }
        }

        {
            let mut statement = tx.prepare(
                "SELECT event_id, request_id, event_type, actor, occurred_at_ms, details_json
                 FROM curiosity_research_request_events
                 ORDER BY request_id ASC, occurred_at_ms ASC,
                          CASE event_type WHEN 'request_created' THEN 0 ELSE 1 END ASC,
                          event_id ASC",
            )?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let record = JsonlResearchRequestEvent {
                    event_id: row.get(0)?, request_id: row.get(1)?, event_type: row.get(2)?,
                    actor: row.get(3)?, occurred_at_ms: row.get(4)?, details_json: row.get(5)?,
                };
                write_jsonl_line(&mut writer, &JsonlLine::ResearchRequestEvent(record), Some(&mut digest))?;
            }
        }

        {
            let mut statement = tx.prepare(
                "SELECT rowid, id, kind, text, status, source, created_at,
                        supersedes_id, legacy_status, support_state, lifecycle_state
                 FROM knowledge
                 ORDER BY rowid ASC",
            )?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let record = JsonlKnowledge {
                    rowid: row.get(0)?,
                    id: row.get(1)?,
                    kind: row.get(2)?,
                    text: row.get(3)?,
                    status: row.get(4)?,
                    source: row.get(5)?,
                    created_at: row.get(6)?,
                    supersedes_id: row.get(7)?,
                    legacy_status: row.get(8)?,
                    support_state: row.get(9)?,
                    lifecycle_state: row.get(10)?,
                };
                write_jsonl_line(
                    &mut writer,
                    &JsonlLine::Knowledge(record),
                    Some(&mut digest),
                )?;
            }
        }

        {
            let mut statement = tx.prepare(
                "SELECT id, origin_type, source_family, locator, title,
                        content_sha256, excerpt, observed_at, captured_at,
                        ingested_at, trust_zone, review_note
                 FROM evidence
                 ORDER BY id ASC",
            )?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let record = JsonlEvidence {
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
                };
                write_jsonl_line(&mut writer, &JsonlLine::Evidence(record), Some(&mut digest))?;
            }
        }

        {
            let mut statement = tx.prepare(
                "SELECT knowledge_id, evidence_id, relation, created_at
                 FROM knowledge_evidence
                 ORDER BY knowledge_id ASC, evidence_id ASC, relation ASC",
            )?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let record = JsonlKnowledgeEvidence {
                    knowledge_id: row.get(0)?,
                    evidence_id: row.get(1)?,
                    relation: row.get(2)?,
                    created_at: row.get(3)?,
                };
                write_jsonl_line(
                    &mut writer,
                    &JsonlLine::KnowledgeEvidence(record),
                    Some(&mut digest),
                )?;
            }
        }

        {
            let mut statement = tx.prepare(
                "SELECT id, entity_type, entity_id, event_type, actor, reason,
                        from_value, to_value, created_at
                 FROM audit_events
                 ORDER BY created_at ASC, id ASC",
            )?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let record = JsonlAuditEvent {
                    id: row.get(0)?,
                    entity_type: row.get(1)?,
                    entity_id: row.get(2)?,
                    event_type: row.get(3)?,
                    actor: row.get(4)?,
                    reason: row.get(5)?,
                    from_value: row.get(6)?,
                    to_value: row.get(7)?,
                    created_at: row.get(8)?,
                };
                write_jsonl_line(
                    &mut writer,
                    &JsonlLine::AuditEvent(record),
                    Some(&mut digest),
                )?;
            }
        }

        let footer = JsonlFooter {
            counts,
            sha256: digest.finish_hex(),
        };
        write_jsonl_line(&mut writer, &JsonlLine::Footer(footer), None)?;
        writer.flush().context("flushing JSONL export")?;
        writer
            .get_ref()
            .sync_all()
            .context("syncing JSONL export to disk")?;
        let export_size = writer.get_ref().metadata()?.len();
        if export_size > MAX_JSONL_FILE_BYTES {
            return Err(anyhow!(
                "JSONL export exceeds the {} MiB file limit",
                MAX_JSONL_FILE_BYTES / (1024 * 1024)
            ));
        }
        drop(writer);
        tx.commit().context("closing JSONL export read snapshot")?;
        // Validate the finished interchange file before publishing it. This
        // checks its checksum, referential graph, support states, and limits.
        read_validated_jsonl(&temporary_path).context("validating completed JSONL export")?;
        publish_new_file(&temporary_path, destination)?;
        Ok(())
    })();

    if let Err(error) = export_result {
        let _ = fs::remove_file(&temporary_path);
        return Err(error);
    }

    Ok(destination.to_path_buf())
}

fn jsonl_record_order(line: &JsonlLine, format_version: u32) -> u8 {
    if format_version == 1 {
        return match line {
            JsonlLine::Header(_) => 0,
            JsonlLine::SchemaMigration(_) => 1,
            JsonlLine::Knowledge(_) => 2,
            JsonlLine::Evidence(_) => 3,
            JsonlLine::KnowledgeEvidence(_) => 4,
            JsonlLine::AuditEvent(_) => 5,
            JsonlLine::Footer(_) => 6,
            _ => 255,
        };
    }
    if format_version == 2 {
        return match line {
            JsonlLine::Header(_) => 0,
            JsonlLine::SchemaMigration(_) => 1,
            JsonlLine::CuriositySession(_) => 2,
            JsonlLine::CuriosityJob(_) => 3,
            JsonlLine::CuriosityCooldown(_) => 4,
            JsonlLine::CuriosityJobEvent(_) => 5,
            JsonlLine::CuriositySessionEvent(_) => 6,
            JsonlLine::Knowledge(_) => 7,
            JsonlLine::Evidence(_) => 8,
            JsonlLine::KnowledgeEvidence(_) => 9,
            JsonlLine::AuditEvent(_) => 10,
            JsonlLine::Footer(_) => 11,
            _ => 255,
        };
    }
    match line {
        JsonlLine::Header(_) => 0,
        JsonlLine::SchemaMigration(_) => 1,
        JsonlLine::CuriositySession(_) => 2,
        JsonlLine::CuriosityJob(_) => 3,
        JsonlLine::CuriosityCooldown(_) => 4,
        JsonlLine::CuriosityJobEvent(_) => 5,
        JsonlLine::CuriositySessionEvent(_) => 6,
        JsonlLine::ResearchRequest(_) => 7,
        JsonlLine::ResearchRequestEvent(_) => 8,
        JsonlLine::Knowledge(_) => 9,
        JsonlLine::Evidence(_) => 10,
        JsonlLine::KnowledgeEvidence(_) => 11,
        JsonlLine::AuditEvent(_) => 12,
        JsonlLine::Footer(_) => 13,
    }
}

fn valid_claim_support(value: &str) -> bool {
    matches!(
        value,
        "candidate" | "supported" | "corroborated" | "contested" | "refuted"
    )
}

fn valid_lifecycle(value: &str) -> bool {
    matches!(value, "active" | "superseded" | "archived")
}

fn valid_evidence_origin(value: &str) -> bool {
    matches!(
        value,
        "user_input"
            | "document"
            | "web"
            | "tool_output"
            | "model_output"
            | "task_outcome"
            | "system_generated"
    )
}

fn valid_trust_zone(value: &str) -> bool {
    matches!(value, "untrusted" | "curated" | "quarantined")
}

fn valid_evidence_relation(value: &str) -> bool {
    matches!(value, "supports" | "contradicts" | "contextualizes")
}

fn validate_jsonl_text(value: &str, field: &str, max_chars: usize) -> Result<()> {
    if value.trim().is_empty() {
        return Err(anyhow!("JSONL field '{field}' cannot be empty"));
    }
    if value.chars().count() > max_chars {
        return Err(anyhow!(
            "JSONL field '{field}' exceeds {max_chars} characters"
        ));
    }
    Ok(())
}

fn validate_jsonl_hash(value: &str) -> Result<()> {
    if value.len() != 64 || !value.chars().all(|character| character.is_ascii_hexdigit()) {
        return Err(anyhow!(
            "JSONL content_sha256 must contain 64 hexadecimal characters"
        ));
    }
    Ok(())
}

fn read_jsonl_line<R: BufRead>(reader: &mut R, buffer: &mut Vec<u8>) -> Result<bool> {
    buffer.clear();
    loop {
        let available = reader.fill_buf().context("reading JSONL input buffer")?;
        if available.is_empty() {
            if buffer.is_empty() {
                return Ok(false);
            }
            return Err(anyhow!("JSONL file must end every record with LF"));
        }

        let newline_position = available.iter().position(|byte| *byte == b'\n');
        let chunk_len = newline_position.map_or(available.len(), |position| position + 1);
        if buffer
            .len()
            .checked_add(chunk_len)
            .is_none_or(|length| length > MAX_JSONL_LINE_BYTES)
        {
            return Err(anyhow!("JSONL line exceeds the 2 MiB limit"));
        }

        buffer.extend_from_slice(&available[..chunk_len]);
        reader.consume(chunk_len);
        if newline_position.is_some() {
            return Ok(true);
        }
    }
}

