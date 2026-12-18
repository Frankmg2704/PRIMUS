fn read_validated_jsonl(path: &Path) -> Result<ValidatedJsonl> {
    let metadata = fs::metadata(path)
        .with_context(|| format!("reading JSONL metadata from {}", path.display()))?;
    if !metadata.is_file() {
        return Err(anyhow!("JSONL source is not a regular file"));
    }
    if metadata.len() > MAX_JSONL_FILE_BYTES {
        return Err(anyhow!(
            "JSONL file exceeds the {} MiB import limit",
            MAX_JSONL_FILE_BYTES / (1024 * 1024)
        ));
    }

    let file =
        File::open(path).with_context(|| format!("opening JSONL source {}", path.display()))?;
    let mut reader = BufReader::new(file);
    let mut raw_line = Vec::new();
    let mut total_bytes = 0u64;
    let mut records_seen = 0usize;
    let mut last_order = 0u8;
    let mut header: Option<JsonlHeader> = None;
    let mut footer: Option<JsonlFooter> = None;
    let mut actual_counts = JsonlCounts {
        schema_migrations: 0,
        knowledge: 0,
        evidence: 0,
        knowledge_evidence: 0,
        audit_events: 0,
    };
    let mut digest = Sha256State::new();

    let mut schema_migrations = Vec::new();
    let mut knowledge = Vec::new();
    let mut evidence = Vec::new();
    let mut links = Vec::new();
    let mut audit_events = Vec::new();

    let mut migration_versions = HashSet::new();
    let mut knowledge_ids = HashSet::new();
    let mut knowledge_rowids = HashSet::new();
    let mut evidence_ids = HashSet::new();
    let mut audit_ids = HashSet::new();
    let mut link_keys = HashSet::new();
    let mut supersedes = HashMap::<String, Option<String>>::new();
    let mut lifecycle_by_knowledge = HashMap::<String, String>::new();
    let mut curated_support_families = HashMap::<String, HashSet<String>>::new();
    let mut curated_contradictions = HashSet::<String>::new();

    loop {
        if !read_jsonl_line(&mut reader, &mut raw_line)? {
            break;
        }
        let bytes_read = raw_line.len();

        total_bytes = total_bytes.saturating_add(bytes_read as u64);
        if total_bytes > MAX_JSONL_FILE_BYTES {
            return Err(anyhow!("JSONL file exceeds the import size limit"));
        }

        let line_bytes = &raw_line[..raw_line.len() - 1];
        if line_bytes.is_empty() || line_bytes.contains(&b'\r') {
            return Err(anyhow!("JSONL lines must be non-empty and use LF newlines"));
        }

        let line: JsonlLine = serde_json::from_slice(line_bytes).context("parsing JSONL record")?;

        if header.is_none() {
            match line {
                JsonlLine::Header(value) => {
                    if value.format != "primus-jsonl"
                        || value.format_version != JSONL_FORMAT_VERSION
                        || value.schema_version != SCHEMA_VERSION
                    {
                        return Err(anyhow!("unsupported JSONL format or schema version"));
                    }
                    header = Some(value);
                    continue;
                }
                _ => return Err(anyhow!("JSONL file must begin with one header record")),
            }
        }

        if footer.is_some() {
            return Err(anyhow!("JSONL footer must be the final record"));
        }

        let order = jsonl_record_order(&line);
        if order == 0 {
            return Err(anyhow!("JSONL file contains more than one header"));
        }
        if order < last_order {
            return Err(anyhow!("JSONL entity records are not in canonical order"));
        }
        last_order = order;

        match line {
            JsonlLine::Header(_) => {
                return Err(anyhow!("JSONL file contains more than one header"));
            }
            JsonlLine::Footer(value) => {
                footer = Some(value);
            }
            JsonlLine::SchemaMigration(record) => {
                if record.version <= 0 || record.version > SCHEMA_VERSION {
                    return Err(anyhow!("unsupported schema migration version"));
                }
                if !migration_versions.insert(record.version) {
                    return Err(anyhow!("duplicate JSONL schema migration version"));
                }
                actual_counts.schema_migrations += 1;
                schema_migrations.push(record);
            }
            JsonlLine::Knowledge(record) => {
                if record.rowid <= 0 || !knowledge_rowids.insert(record.rowid) {
                    return Err(anyhow!("invalid or duplicate JSONL knowledge rowid"));
                }
                validate_jsonl_text(&record.id, "knowledge.id", 256)?;
                validate_kind(&record.kind)?;
                validate_status(&record.status)?;
                validate_status(&record.legacy_status)?;
                validate_jsonl_text(&record.text, "knowledge.text", 100_000)?;
                validate_jsonl_text(&record.source, "knowledge.source", 4_096)?;
                if !valid_claim_support(&record.support_state)
                    || !valid_lifecycle(&record.lifecycle_state)
                {
                    return Err(anyhow!("invalid JSONL claim support or lifecycle state"));
                }
                if let Some(previous) = &record.supersedes_id {
                    validate_jsonl_text(previous, "knowledge.supersedes_id", 256)?;
                }
                if !knowledge_ids.insert(record.id.clone()) {
                    return Err(anyhow!("duplicate JSONL knowledge ID"));
                }
                supersedes.insert(record.id.clone(), record.supersedes_id.clone());
                lifecycle_by_knowledge.insert(record.id.clone(), record.lifecycle_state.clone());
                actual_counts.knowledge += 1;
                knowledge.push(record);
            }
            JsonlLine::Evidence(record) => {
                validate_jsonl_text(&record.id, "evidence.id", 256)?;
                validate_jsonl_text(&record.source_family, "evidence.source_family", 4_096)?;
                if record.source_family != record.source_family.trim().to_lowercase() {
                    return Err(anyhow!(
                        "JSONL evidence source_family must be trimmed and lowercase"
                    ));
                }
                if !valid_evidence_origin(&record.origin_type)
                    || !valid_trust_zone(&record.trust_zone)
                {
                    return Err(anyhow!("invalid JSONL evidence origin or trust zone"));
                }
                if let Some(hash) = &record.content_sha256 {
                    validate_jsonl_hash(hash)?;
                }
                if record
                    .excerpt
                    .as_ref()
                    .is_some_and(|value| value.chars().count() > 4_000)
                {
                    return Err(anyhow!("JSONL evidence excerpt exceeds 4000 characters"));
                }
                if record
                    .title
                    .as_ref()
                    .is_some_and(|value| value.chars().count() > 8_192)
                    || record
                        .locator
                        .as_ref()
                        .is_some_and(|value| value.chars().count() > 16_384)
                    || record
                        .review_note
                        .as_ref()
                        .is_some_and(|value| value.chars().count() > 8_192)
                {
                    return Err(anyhow!("JSONL evidence metadata exceeds its size limit"));
                }
                if !evidence_ids.insert(record.id.clone()) {
                    return Err(anyhow!("duplicate JSONL evidence ID"));
                }
                actual_counts.evidence += 1;
                evidence.push(record);
            }
            JsonlLine::KnowledgeEvidence(record) => {
                validate_jsonl_text(&record.knowledge_id, "link.knowledge_id", 256)?;
                validate_jsonl_text(&record.evidence_id, "link.evidence_id", 256)?;
                if !valid_evidence_relation(&record.relation) {
                    return Err(anyhow!("invalid JSONL evidence relation"));
                }
                let key = (
                    record.knowledge_id.clone(),
                    record.evidence_id.clone(),
                    record.relation.clone(),
                );
                if !link_keys.insert(key) {
                    return Err(anyhow!("duplicate JSONL knowledge/evidence link"));
                }
                actual_counts.knowledge_evidence += 1;
                links.push(record);
            }
            JsonlLine::AuditEvent(record) => {
                validate_jsonl_text(&record.id, "audit.id", 256)?;
                validate_jsonl_text(&record.entity_type, "audit.entity_type", 128)?;
                validate_jsonl_text(&record.entity_id, "audit.entity_id", 256)?;
                validate_jsonl_text(&record.event_type, "audit.event_type", 128)?;
                validate_jsonl_text(&record.actor, "audit.actor", 256)?;
                validate_jsonl_text(&record.reason, "audit.reason", 16_384)?;
                if record
                    .from_value
                    .as_ref()
                    .is_some_and(|value| value.chars().count() > 16_384)
                    || record
                        .to_value
                        .as_ref()
                        .is_some_and(|value| value.chars().count() > 16_384)
                {
                    return Err(anyhow!("JSONL audit value exceeds its size limit"));
                }
                if !audit_ids.insert(record.id.clone()) {
                    return Err(anyhow!("duplicate JSONL audit event ID"));
                }
                actual_counts.audit_events += 1;
                audit_events.push(record);
            }
        }

        records_seen += 1;
        if records_seen > MAX_JSONL_RECORDS {
            return Err(anyhow!("JSONL file exceeds the record-count limit"));
        }
        if order != 6 {
            digest.update(&raw_line);
        }
    }

    let header = header.ok_or_else(|| anyhow!("JSONL header is missing"))?;
    let footer = footer.ok_or_else(|| anyhow!("JSONL footer is missing"))?;
    if header.counts != actual_counts || footer.counts != actual_counts {
        return Err(anyhow!(
            "JSONL header/footer counts do not match actual records"
        ));
    }
    if footer.sha256.len() != 64
        || !footer
            .sha256
            .chars()
            .all(|character| character.is_ascii_hexdigit())
        || !footer.sha256.eq_ignore_ascii_case(&digest.finish_hex())
    {
        return Err(anyhow!("JSONL SHA-256 digest mismatch"));
    }
    if migration_versions != HashSet::from([1, 2]) {
        return Err(anyhow!(
            "JSONL export must include schema migrations 1 and 2"
        ));
    }

    let mut superseded_ids = HashSet::new();
    for (knowledge_id, previous_id) in &supersedes {
        if let Some(previous_id) = previous_id {
            if previous_id == knowledge_id || !knowledge_ids.contains(previous_id) {
                return Err(anyhow!(
                    "JSONL supersession link references an invalid knowledge ID"
                ));
            }
            superseded_ids.insert(previous_id.clone());
            if lifecycle_by_knowledge.get(previous_id).map(String::as_str) != Some("superseded") {
                return Err(anyhow!(
                    "JSONL predecessor lifecycle must be superseded when a successor references it"
                ));
            }
        }
    }
    for (knowledge_id, lifecycle) in &lifecycle_by_knowledge {
        if lifecycle == "superseded" && !superseded_ids.contains(knowledge_id) {
            return Err(anyhow!(
                "JSONL superseded knowledge must have at least one successor"
            ));
        }
    }

    // Refuse cycles in the supersession chain instead of importing an invalid
    // correction graph that could later confuse lifecycle and retrieval logic.
    for start in supersedes.keys() {
        let mut visited = HashSet::new();
        let mut current = Some(start.as_str());
        while let Some(id) = current {
            if !visited.insert(id.to_owned()) {
                return Err(anyhow!("JSONL contains a supersession cycle"));
            }
            current = supersedes.get(id).and_then(|previous| previous.as_deref());
        }
    }

    let evidence_by_id: HashMap<&str, &JsonlEvidence> = evidence
        .iter()
        .map(|item| (item.id.as_str(), item))
        .collect();

    for link in &links {
        if !knowledge_ids.contains(&link.knowledge_id) || !evidence_ids.contains(&link.evidence_id)
        {
            return Err(anyhow!(
                "JSONL evidence link references a missing claim or evidence record"
            ));
        }
        let source = evidence_by_id
            .get(link.evidence_id.as_str())
            .ok_or_else(|| anyhow!("JSONL evidence link references missing evidence"))?;
        if source.trust_zone == "curated" {
            match link.relation.as_str() {
                "supports" => {
                    curated_support_families
                        .entry(link.knowledge_id.clone())
                        .or_default()
                        .insert(source.source_family.clone());
                }
                "contradicts" => {
                    curated_contradictions.insert(link.knowledge_id.clone());
                }
                _ => {}
            }
        }
    }

    for record in &knowledge {
        let support_families = curated_support_families
            .get(&record.id)
            .map(HashSet::len)
            .unwrap_or(0);
        let has_contradiction = curated_contradictions.contains(&record.id);
        match record.support_state.as_str() {
            "candidate" if support_families > 0 || has_contradiction => {
                return Err(anyhow!(
                    "JSONL candidate claim conflicts with curated supporting or contradictory evidence"
                ));
            }
            "supported" if support_families != 1 || has_contradiction => {
                return Err(anyhow!(
                    "JSONL supported claim requires exactly one curated supporting family and no contradiction"
                ));
            }
            "corroborated" if support_families < 2 || has_contradiction => {
                return Err(anyhow!(
                    "JSONL corroborated claim requires at least two independent curated supporting families and no contradiction"
                ));
            }
            "contested" if !has_contradiction => {
                return Err(anyhow!(
                    "JSONL contested claim requires curated contradictory evidence"
                ));
            }
            "refuted" if !has_contradiction => {
                return Err(anyhow!(
                    "JSONL refuted claim requires curated contradictory evidence"
                ));
            }
            _ => {}
        }
    }

    for event in &audit_events {
        match event.entity_type.as_str() {
            "knowledge" if !knowledge_ids.contains(&event.entity_id) => {
                return Err(anyhow!("JSONL audit event references missing knowledge"));
            }
            "evidence" if !evidence_ids.contains(&event.entity_id) => {
                return Err(anyhow!("JSONL audit event references missing evidence"));
            }
            "schema" if event.entity_id != "1" && event.entity_id != "2" => {
                return Err(anyhow!(
                    "JSONL audit event references an unknown schema version"
                ));
            }
            "schema" | "knowledge" | "evidence" => {}
            _ => return Err(anyhow!("JSONL audit event has an unsupported entity type")),
        }
    }

    Ok(ValidatedJsonl {
        header,
        schema_migrations,
        knowledge,
        evidence,
        links,
        audit_events,
    })
}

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

