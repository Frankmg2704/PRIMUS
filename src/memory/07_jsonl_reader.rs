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
        curiosity_sessions: 0,
        curiosity_jobs: 0,
        curiosity_cooldowns: 0,
        curiosity_job_events: 0,
        curiosity_session_events: 0,
    };
    let mut digest = Sha256State::new();

    let mut schema_migrations = Vec::new();
    let mut knowledge = Vec::new();
    let mut evidence = Vec::new();
    let mut links = Vec::new();
    let mut audit_events = Vec::new();
    let mut curiosity_sessions = Vec::new();
    let mut curiosity_jobs = Vec::new();
    let mut curiosity_cooldowns = Vec::new();
    let mut curiosity_job_events = Vec::new();
    let mut curiosity_session_events = Vec::new();

    let mut curiosity_session_ids = HashSet::new();
    let mut curiosity_job_ids = HashSet::new();
    let mut curiosity_idempotency_keys = HashSet::new();
    let mut curiosity_active_dedupe = HashSet::new();
    let mut curiosity_cooldown_keys = HashSet::new();
    let mut curiosity_job_event_ids = HashSet::new();
    let mut curiosity_session_event_ids = HashSet::new();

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
                    let supported = matches!(
                        (value.format_version, value.schema_version),
                        (1, 2) | (2, 3)
                    );
                    if value.format != "primus-jsonl" || !supported {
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

        let format_version = header.as_ref().map(|value| value.format_version).unwrap_or(0);
        let order = jsonl_record_order(&line, format_version);
        let is_footer = matches!(&line, JsonlLine::Footer(_));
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
            JsonlLine::CuriositySession(record) => {
                if format_version != 2 {
                    return Err(anyhow!("legacy JSONL v1 cannot contain curiosity records"));
                }
                validate_curiosity_session_record(&record)?;
                if !curiosity_session_ids.insert(record.id.clone()) {
                    return Err(anyhow!("duplicate curiosity session ID"));
                }
                actual_counts.curiosity_sessions += 1;
                curiosity_sessions.push(record);
            }
            JsonlLine::CuriosityJob(record) => {
                if format_version != 2 {
                    return Err(anyhow!("legacy JSONL v1 cannot contain curiosity records"));
                }
                let session = curiosity_sessions
                    .iter()
                    .find(|session| session.id == record.session_id)
                    .ok_or_else(|| anyhow!("curiosity job appears before its session record"))?;
                validate_curiosity_job_record(
                    &record,
                    session,
                    &mut curiosity_idempotency_keys,
                    &mut curiosity_active_dedupe,
                )?;
                if !curiosity_job_ids.insert(record.id.clone()) {
                    return Err(anyhow!("duplicate curiosity job ID"));
                }
                actual_counts.curiosity_jobs += 1;
                curiosity_jobs.push(record);
            }
            JsonlLine::CuriosityCooldown(record) => {
                if format_version != 2 {
                    return Err(anyhow!("legacy JSONL v1 cannot contain curiosity records"));
                }
                validate_curiosity_cooldown_record(&record)?;
                if !curiosity_cooldown_keys.insert((
                    record.session_id.clone(),
                    record.dedupe_key.clone(),
                )) {
                    return Err(anyhow!("duplicate curiosity cooldown key"));
                }
                actual_counts.curiosity_cooldowns += 1;
                curiosity_cooldowns.push(record);
            }
            JsonlLine::CuriosityJobEvent(record) => {
                if format_version != 2 {
                    return Err(anyhow!("legacy JSONL v1 cannot contain curiosity records"));
                }
                validate_curiosity_event_fields(
                    &record.event_id,
                    &record.event_type,
                    &record.actor,
                    &record.details_json,
                )?;
                validate_jsonl_text(&record.job_id, "curiosity_job_event.job_id", 128)?;
                if record.occurred_at_ms < 0
                    || !curiosity_job_event_ids.insert(record.event_id.clone())
                {
                    return Err(anyhow!("invalid or duplicate curiosity job event"));
                }
                actual_counts.curiosity_job_events += 1;
                curiosity_job_events.push(record);
            }
            JsonlLine::CuriositySessionEvent(record) => {
                if format_version != 2 {
                    return Err(anyhow!("legacy JSONL v1 cannot contain curiosity records"));
                }
                validate_curiosity_event_fields(
                    &record.event_id,
                    &record.event_type,
                    &record.actor,
                    &record.details_json,
                )?;
                validate_jsonl_text(&record.session_id, "curiosity_session_event.session_id", 128)?;
                if record.occurred_at_ms < 0
                    || !curiosity_session_event_ids.insert(record.event_id.clone())
                {
                    return Err(anyhow!("invalid or duplicate curiosity session event"));
                }
                actual_counts.curiosity_session_events += 1;
                curiosity_session_events.push(record);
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
        if !is_footer {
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
    let expected_migrations: HashSet<i64> = (1..=header.schema_version).collect();
    if migration_versions != expected_migrations {
        return Err(anyhow!(
            "JSONL export must include every schema migration through version {}",
            header.schema_version
        ));
    }
    if header.format_version == 1 && header.schema_version != 2 {
        return Err(anyhow!("legacy JSONL v1 must declare schema v2"));
    }
    if header.format_version == 2 && header.schema_version != 3 {
        return Err(anyhow!("JSONL v2 must declare schema v3"));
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

    validate_curiosity_references(
        &curiosity_sessions,
        &curiosity_jobs,
        &curiosity_cooldowns,
        &curiosity_job_events,
        &curiosity_session_events,
    )?;

    for event in &audit_events {
        match event.entity_type.as_str() {
            "knowledge" if !knowledge_ids.contains(&event.entity_id) => {
                return Err(anyhow!("JSONL audit event references missing knowledge"));
            }
            "evidence" if !evidence_ids.contains(&event.entity_id) => {
                return Err(anyhow!("JSONL audit event references missing evidence"));
            }
            "schema" if !matches!(event.entity_id.as_str(), "1" | "2" | "3") => {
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
        curiosity_sessions,
        curiosity_jobs,
        curiosity_cooldowns,
        curiosity_job_events,
        curiosity_session_events,
    })
}

