/// Restore a validated v2 backup into a new destination file.
/// Existing files are never replaced; callers must explicitly choose a new path.
pub fn restore_database(
    source_backup: impl AsRef<Path>,
    destination: impl AsRef<Path>,
) -> Result<PathBuf> {
    let source_backup = source_backup.as_ref();
    if !source_backup.is_file() {
        return Err(anyhow!(
            "backup source does not exist or is not a file: {}",
            source_backup.display()
        ));
    }
    if destination.as_ref().exists() {
        return Err(anyhow!(
            "restore destination already exists: {}",
            destination.as_ref().display()
        ));
    }

    let source = Connection::open_with_flags(source_backup, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("opening backup source {}", source_backup.display()))?;
    source.busy_timeout(std::time::Duration::from_secs(5))?;

    let integrity = integrity_check(&source)?;
    if integrity != "ok" {
        return Err(anyhow!(
            "restore source failed SQLite integrity_check: {integrity}"
        ));
    }
    let version = schema_version(&source)?;
    if version != SCHEMA_VERSION {
        return Err(anyhow!(
            "restore requires schema v{SCHEMA_VERSION}; source backup is schema v{version}"
        ));
    }

    source
        .query_row("SELECT COUNT(*) FROM knowledge_fts", [], |row| {
            row.get::<_, i64>(0)
        })
        .context("checking FTS5 index in restore source")?;
    let foreign_key_violations: i64 =
        source.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |row| {
            row.get(0)
        })?;
    if foreign_key_violations != 0 {
        return Err(anyhow!(
            "restore source contains {foreign_key_violations} foreign-key violations"
        ));
    }

    // Reuse the verified online backup path. It creates a new file and repeats
    // schema, FTS5, integrity, foreign-key, and content-table checks.
    backup_database(&source, destination)
        .context("restoring validated backup into a new destination")
}

fn database_content_counts(conn: &Connection) -> Result<(i64, i64, i64, i64)> {
    let knowledge: i64 = conn.query_row("SELECT COUNT(*) FROM knowledge", [], |row| row.get(0))?;
    let evidence: i64 = conn.query_row("SELECT COUNT(*) FROM evidence", [], |row| row.get(0))?;
    let links: i64 = conn.query_row("SELECT COUNT(*) FROM knowledge_evidence", [], |row| {
        row.get(0)
    })?;
    let audit: i64 = conn.query_row("SELECT COUNT(*) FROM audit_events", [], |row| row.get(0))?;
    Ok((knowledge, evidence, links, audit))
}

fn jsonl_counts(conn: &Connection) -> Result<JsonlCounts> {
    let schema_migrations: i64 =
        conn.query_row("SELECT COUNT(*) FROM schema_migrations", [], |row| {
            row.get(0)
        })?;
    let (knowledge, evidence, knowledge_evidence, audit_events) = database_content_counts(conn)?;
    Ok(JsonlCounts {
        schema_migrations: schema_migrations as u64,
        knowledge: knowledge as u64,
        evidence: evidence as u64,
        knowledge_evidence: knowledge_evidence as u64,
        audit_events: audit_events as u64,
    })
}

fn write_jsonl_line<W: Write>(
    writer: &mut W,
    line: &JsonlLine,
    digest: Option<&mut Sha256State>,
) -> Result<()> {
    let encoded = serde_json::to_vec(line).context("serializing JSONL record")?;
    if encoded.len().saturating_add(1) > MAX_JSONL_LINE_BYTES {
        return Err(anyhow!("JSONL record exceeds the 2 MiB line limit"));
    }
    writer.write_all(&encoded).context("writing JSONL record")?;
    writer
        .write_all(b"\n")
        .context("writing JSONL line ending")?;

    if let Some(digest) = digest {
        digest.update(&encoded);
        digest.update(b"\n");
    }
    Ok(())
}

fn publish_new_file(temporary_path: &Path, destination: &Path) -> Result<()> {
    if destination.exists() {
        return Err(anyhow!(
            "destination already exists: {}",
            destination.display()
        ));
    }

    // Both paths are siblings, so a hard link is an atomic, no-overwrite
    // publication on the target Windows NTFS filesystem and common local FSes.
    fs::hard_link(temporary_path, destination).with_context(|| {
        format!(
            "publishing new file {} without overwriting an existing destination",
            destination.display()
        )
    })?;
    let _ = fs::remove_file(temporary_path);
    Ok(())
}

fn remove_temporary_database(path: &Path) {
    let _ = fs::remove_file(path);
    let mut wal = path.as_os_str().to_os_string();
    wal.push("-wal");
    let _ = fs::remove_file(PathBuf::from(wal));
    let mut shm = path.as_os_str().to_os_string();
    shm.push("-shm");
    let _ = fs::remove_file(PathBuf::from(shm));
}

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

fn jsonl_record_order(line: &JsonlLine) -> u8 {
    match line {
        JsonlLine::Header(_) => 0,
        JsonlLine::SchemaMigration(_) => 1,
        JsonlLine::Knowledge(_) => 2,
        JsonlLine::Evidence(_) => 3,
        JsonlLine::KnowledgeEvidence(_) => 4,
        JsonlLine::AuditEvent(_) => 5,
        JsonlLine::Footer(_) => 6,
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

