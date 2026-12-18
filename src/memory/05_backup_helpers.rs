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

fn optional_table_count(conn: &Connection, table: &str) -> Result<i64> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [table],
        |row| row.get(0),
    )?;
    if !exists {
        return Ok(0);
    }
    let sql = format!("SELECT COUNT(*) FROM {table}");
    Ok(conn.query_row(&sql, [], |row| row.get(0))?)
}

#[derive(Debug, PartialEq, Eq)]
struct DatabaseContentCounts {
    knowledge: i64,
    evidence: i64,
    knowledge_evidence: i64,
    audit_events: i64,
    curiosity_sessions: i64,
    curiosity_jobs: i64,
    curiosity_cooldowns: i64,
    curiosity_job_events: i64,
    curiosity_session_events: i64,
    curiosity_research_requests: i64,
    curiosity_research_request_events: i64,
}

fn database_content_counts(conn: &Connection) -> Result<DatabaseContentCounts> {
    Ok(DatabaseContentCounts {
        knowledge: conn.query_row("SELECT COUNT(*) FROM knowledge", [], |row| row.get(0))?,
        evidence: conn.query_row("SELECT COUNT(*) FROM evidence", [], |row| row.get(0))?,
        knowledge_evidence: conn.query_row("SELECT COUNT(*) FROM knowledge_evidence", [], |row| row.get(0))?,
        audit_events: conn.query_row("SELECT COUNT(*) FROM audit_events", [], |row| row.get(0))?,
        curiosity_sessions: optional_table_count(conn, "curiosity_sessions")?,
        curiosity_jobs: optional_table_count(conn, "curiosity_jobs")?,
        curiosity_cooldowns: optional_table_count(conn, "curiosity_cooldowns")?,
        curiosity_job_events: optional_table_count(conn, "curiosity_job_events")?,
        curiosity_session_events: optional_table_count(conn, "curiosity_session_events")?,
        curiosity_research_requests: optional_table_count(conn, "curiosity_research_requests")?,
        curiosity_research_request_events: optional_table_count(conn, "curiosity_research_request_events")?,
    })
}

fn jsonl_counts(conn: &Connection) -> Result<JsonlCounts> {
    let schema_migrations: i64 =
        conn.query_row("SELECT COUNT(*) FROM schema_migrations", [], |row| {
            row.get(0)
        })?;
    let counts = database_content_counts(conn)?;
    Ok(JsonlCounts {
        schema_migrations: schema_migrations as u64,
        knowledge: counts.knowledge as u64,
        evidence: counts.evidence as u64,
        knowledge_evidence: counts.knowledge_evidence as u64,
        audit_events: counts.audit_events as u64,
        curiosity_sessions: counts.curiosity_sessions as u64,
        curiosity_jobs: counts.curiosity_jobs as u64,
        curiosity_cooldowns: counts.curiosity_cooldowns as u64,
        curiosity_job_events: counts.curiosity_job_events as u64,
        curiosity_session_events: counts.curiosity_session_events as u64,
        curiosity_research_requests: counts.curiosity_research_requests as u64,
        curiosity_research_request_events: counts.curiosity_research_request_events as u64,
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

