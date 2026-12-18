use crate::curiosity::{
    CuriosityCandidate, CuriosityPolicy, PersistedJobState, PersistedSessionState,
};

fn validate_curiosity_session_record(record: &JsonlCuriositySession) -> Result<()> {
    validate_jsonl_text(&record.id, "curiosity_session.id", 128)?;
    PersistedSessionState::parse(&record.status).map_err(|error| anyhow!(error))?;
    if record.created_at_ms < 0
        || record.updated_at_ms < record.created_at_ms
        || record.max_compute_units < 0
        || record.max_wall_time_ms <= 0
        || record.max_model_calls < 0
        || record.max_evidence_items < 0
        || record.used_compute_units < 0
        || record.used_wall_time_ms < 0
        || record.used_model_calls < 0
        || record.used_evidence_items < 0
        || record.max_queue <= 0
        || record.max_jobs <= 0
        || record.dispatched_jobs < 0
        || record.dispatched_jobs > record.max_jobs
        || record.max_depth < 0
        || record.max_depth > u8::MAX as i64
        || record.version <= 0
    {
        return Err(anyhow!("invalid curiosity session limits, counters, or timestamps"));
    }
    let policy: CuriosityPolicy = serde_json::from_str(&record.policy_json)?;
    policy.validate().map_err(|error| anyhow!(error))?;
    if record.policy_version != 1 {
        return Err(anyhow!("unsupported curiosity scoring policy version"));
    }
    if usize::try_from(record.max_queue)? != policy.max_queue
        || usize::try_from(record.max_jobs)? != policy.max_jobs_per_session
        || u8::try_from(record.max_depth)? != policy.max_depth
    {
        return Err(anyhow!("curiosity session columns do not match its persisted policy"));
    }
    Ok(())
}

fn validate_curiosity_job_record(
    record: &JsonlCuriosityJob,
    session: &JsonlCuriositySession,
    idempotency_keys: &mut HashSet<(String, String)>,
    active_dedupe: &mut HashSet<(String, String)>,
) -> Result<()> {
    validate_jsonl_text(&record.id, "curiosity_job.id", 128)?;
    validate_jsonl_text(&record.session_id, "curiosity_job.session_id", 128)?;
    validate_jsonl_text(&record.idempotency_key, "curiosity_job.idempotency_key", 128)?;
    validate_jsonl_text(&record.dedupe_key, "curiosity_job.dedupe_key", 256)?;
    validate_jsonl_text(&record.question, "curiosity_job.question", 2_000)?;
    validate_jsonl_text(&record.origin, "curiosity_job.origin", 64)?;
    validate_jsonl_text(&record.candidate_json, "curiosity_job.candidate_json", 32_768)?;
    let state = PersistedJobState::parse(&record.state).map_err(|error| anyhow!(error))?;
    if !matches!(
        record.origin.as_str(),
        "blocking_unknown" | "contradiction" | "stale_claim" | "recurring_failure"
            | "procedure_uncertainty" | "discriminating_experiment" | "user_requested"
    ) {
        return Err(anyhow!("invalid curiosity job origin"));
    }
    if !record.score.is_finite()
        || record.estimated_compute_units < 0
        || record.estimated_wall_time_ms <= 0
        || record.estimated_model_calls < 0
        || record.estimated_evidence_items < 0
        || record.created_at_ms < 0
        || record.updated_at_ms < record.created_at_ms
        || record.deadline_ms <= record.created_at_ms
        || !matches!(record.cancel_requested, 0 | 1)
    {
        return Err(anyhow!("invalid curiosity job score, costs, flags, or timestamps"));
    }
    let actual_cost_fields = [
        record.actual_compute_units.is_some(),
        record.actual_wall_time_ms.is_some(),
        record.actual_model_calls.is_some(),
        record.actual_evidence_items.is_some(),
    ];
    if actual_cost_fields.iter().any(|value| *value)
        && actual_cost_fields.iter().any(|value| !*value)
    {
        return Err(anyhow!("curiosity job contains a partial actual-cost record"));
    }
    for value in [
        record.actual_compute_units,
        record.actual_wall_time_ms,
        record.actual_model_calls,
        record.actual_evidence_items,
    ]
    .into_iter()
    .flatten()
    {
        if value < 0 {
            return Err(anyhow!("curiosity job actual costs cannot be negative"));
        }
    }
    if state == PersistedJobState::Running {
        if record.lease_token.as_deref().is_none_or(str::is_empty)
            || record.lease_expires_at_ms.is_none_or(|value| value < 0)
        {
            return Err(anyhow!("running curiosity job requires a valid lease"));
        }
    } else if record.lease_token.is_some() || record.lease_expires_at_ms.is_some() {
        return Err(anyhow!("non-running curiosity job cannot retain a lease"));
    }
    if let Some(result) = &record.result_json {
        if result.len() > 65_536 {
            return Err(anyhow!("curiosity job result exceeds its size limit"));
        }
        serde_json::from_str::<serde_json::Value>(result)?;
    }
    if record.error_code.as_ref().is_some_and(|value| value.len() > 128) {
        return Err(anyhow!("curiosity job error code exceeds its size limit"));
    }

    let candidate: CuriosityCandidate = serde_json::from_str(&record.candidate_json)?;
    candidate.validate(u8::try_from(session.max_depth)?).map_err(|error| anyhow!(error))?;
    if candidate.question != record.question
        || candidate.origin.as_str() != record.origin
        || candidate.dedupe_key != record.dedupe_key
        || candidate.deadline_ms != u64::try_from(record.deadline_ms)?
        || candidate.estimated_cost.compute_units != u64::try_from(record.estimated_compute_units)?
        || candidate.estimated_cost.wall_time_ms != u64::try_from(record.estimated_wall_time_ms)?
        || candidate.estimated_cost.model_calls != u32::try_from(record.estimated_model_calls)?
        || candidate.estimated_cost.evidence_items != u32::try_from(record.estimated_evidence_items)?
    {
        return Err(anyhow!("curiosity job columns do not match its candidate payload"));
    }
    let idempotency = (record.session_id.clone(), record.idempotency_key.clone());
    if !idempotency_keys.insert(idempotency) {
        return Err(anyhow!("duplicate curiosity job idempotency key"));
    }
    if matches!(state, PersistedJobState::Queued | PersistedJobState::Running)
        && !active_dedupe.insert((record.session_id.clone(), record.dedupe_key.clone()))
    {
        return Err(anyhow!("multiple active curiosity jobs share a dedupe key"));
    }
    Ok(())
}

fn validate_curiosity_cooldown_record(record: &JsonlCuriosityCooldown) -> Result<()> {
    validate_jsonl_text(&record.session_id, "curiosity_cooldown.session_id", 128)?;
    validate_jsonl_text(&record.dedupe_key, "curiosity_cooldown.dedupe_key", 256)?;
    validate_jsonl_text(&record.reason, "curiosity_cooldown.reason", 128)?;
    if record.expires_at_ms < 0 {
        return Err(anyhow!("curiosity cooldown expiry cannot be negative"));
    }
    if let Some(job_id) = &record.last_job_id {
        validate_jsonl_text(job_id, "curiosity_cooldown.last_job_id", 128)?;
    }
    Ok(())
}

fn validate_curiosity_event_fields(
    event_id: &str,
    event_type: &str,
    actor: &str,
    details_json: &str,
) -> Result<()> {
    validate_jsonl_text(event_id, "curiosity_event.event_id", 128)?;
    validate_jsonl_text(event_type, "curiosity_event.event_type", 128)?;
    validate_jsonl_text(actor, "curiosity_event.actor", 128)?;
    if details_json.len() > 16_384 {
        return Err(anyhow!("curiosity event details exceed the size limit"));
    }
    serde_json::from_str::<serde_json::Value>(details_json)?;
    Ok(())
}

fn validate_curiosity_references(
    sessions: &[JsonlCuriositySession],
    jobs: &[JsonlCuriosityJob],
    cooldowns: &[JsonlCuriosityCooldown],
    job_events: &[JsonlCuriosityJobEvent],
    session_events: &[JsonlCuriositySessionEvent],
) -> Result<()> {
    let session_map: HashMap<&str, &JsonlCuriositySession> =
        sessions.iter().map(|item| (item.id.as_str(), item)).collect();
    let job_map: HashMap<&str, &JsonlCuriosityJob> =
        jobs.iter().map(|item| (item.id.as_str(), item)).collect();
    for session in sessions {
        let queued = jobs
            .iter()
            .filter(|job| job.session_id == session.id && job.state == "queued")
            .count();
        let running: Vec<&JsonlCuriosityJob> = jobs
            .iter()
            .filter(|job| job.session_id == session.id && job.state == "running")
            .collect();
        if queued > usize::try_from(session.max_queue)? || running.len() > 1 {
            return Err(anyhow!("curiosity session exceeds queue or single-worker limits"));
        }
        if session.status == "completed" && (queued > 0 || !running.is_empty()) {
            return Err(anyhow!("completed curiosity session still has active jobs"));
        }
        if session.status == "cancelled"
            && (queued > 0 || running.iter().any(|job| job.cancel_requested != 1))
        {
            return Err(anyhow!("cancelled curiosity session has jobs without cancellation"));
        }
    }
    for job in jobs {
        if !session_map.contains_key(job.session_id.as_str()) {
            return Err(anyhow!("curiosity job references a missing session"));
        }
        if let Some(parent_id) = &job.parent_job_id {
            let parent = job_map
                .get(parent_id.as_str())
                .ok_or_else(|| anyhow!("curiosity retry references a missing parent job"))?;
            if parent.session_id != job.session_id || parent.state != "interrupted" {
                return Err(anyhow!("curiosity retry parent must be an interrupted job in the same session"));
            }
        }
    }
    for cooldown in cooldowns {
        if !session_map.contains_key(cooldown.session_id.as_str()) {
            return Err(anyhow!("curiosity cooldown references a missing session"));
        }
        if let Some(job_id) = &cooldown.last_job_id {
            let job = job_map
                .get(job_id.as_str())
                .ok_or_else(|| anyhow!("curiosity cooldown references a missing job"))?;
            if job.session_id != cooldown.session_id {
                return Err(anyhow!("curiosity cooldown job belongs to another session"));
            }
        }
    }
    for event in job_events {
        if !job_map.contains_key(event.job_id.as_str()) {
            return Err(anyhow!("curiosity job event references a missing job"));
        }
    }
    for event in session_events {
        if !session_map.contains_key(event.session_id.as_str()) {
            return Err(anyhow!("curiosity session event references a missing session"));
        }
    }
    Ok(())
}

struct JsonlReferenceValidation<'a> {
    sessions: &'a [JsonlCuriositySession],
    jobs: &'a [JsonlCuriosityJob],
    cooldowns: &'a [JsonlCuriosityCooldown],
    job_events: &'a [JsonlCuriosityJobEvent],
    session_events: &'a [JsonlCuriositySessionEvent],
    audit_events: &'a [JsonlAuditEvent],
    knowledge_ids: &'a HashSet<String>,
    evidence_ids: &'a HashSet<String>,
    schema_version: i64,
}

fn validate_all_jsonl_references(input: JsonlReferenceValidation<'_>) -> Result<()> {
    let JsonlReferenceValidation {
        sessions,
        jobs,
        cooldowns,
        job_events,
        session_events,
        audit_events,
        knowledge_ids,
        evidence_ids,
        schema_version,
    } = input;
    validate_curiosity_references(sessions, jobs, cooldowns, job_events, session_events)?;
    for event in audit_events {
        match event.entity_type.as_str() {
            "knowledge" if !knowledge_ids.contains(&event.entity_id) => {
                return Err(anyhow!("JSONL audit event references missing knowledge"));
            }
            "evidence" if !evidence_ids.contains(&event.entity_id) => {
                return Err(anyhow!("JSONL audit event references missing evidence"));
            }
            "schema" => {
                let version = event.entity_id.parse::<i64>()?;
                if !(1..=schema_version).contains(&version) {
                    return Err(anyhow!("JSONL audit event references an unknown schema version"));
                }
            }
            "knowledge" | "evidence" => {}
            _ => return Err(anyhow!("JSONL audit event has an unsupported entity type")),
        }
    }
    Ok(())
}


#[derive(Default)]
struct CuriosityJsonlAccumulator {
    sessions: Vec<JsonlCuriositySession>,
    jobs: Vec<JsonlCuriosityJob>,
    cooldowns: Vec<JsonlCuriosityCooldown>,
    job_events: Vec<JsonlCuriosityJobEvent>,
    session_events: Vec<JsonlCuriositySessionEvent>,
    session_ids: HashSet<String>,
    job_ids: HashSet<String>,
    idempotency_keys: HashSet<(String, String)>,
    active_dedupe: HashSet<(String, String)>,
    cooldown_keys: HashSet<(String, String)>,
    job_event_ids: HashSet<String>,
    session_event_ids: HashSet<String>,
}

impl CuriosityJsonlAccumulator {
    fn push_session(&mut self, record: JsonlCuriositySession) -> Result<()> {
        validate_curiosity_session_record(&record)?;
        if !self.session_ids.insert(record.id.clone()) {
            return Err(anyhow!("duplicate curiosity session ID"));
        }
        self.sessions.push(record);
        Ok(())
    }

    fn push_job(&mut self, record: JsonlCuriosityJob) -> Result<()> {
        let session = self
            .sessions
            .iter()
            .find(|session| session.id == record.session_id)
            .ok_or_else(|| anyhow!("curiosity job appears before its session record"))?;
        validate_curiosity_job_record(
            &record,
            session,
            &mut self.idempotency_keys,
            &mut self.active_dedupe,
        )?;
        if !self.job_ids.insert(record.id.clone()) {
            return Err(anyhow!("duplicate curiosity job ID"));
        }
        self.jobs.push(record);
        Ok(())
    }

    fn push_cooldown(&mut self, record: JsonlCuriosityCooldown) -> Result<()> {
        validate_curiosity_cooldown_record(&record)?;
        if !self
            .cooldown_keys
            .insert((record.session_id.clone(), record.dedupe_key.clone()))
        {
            return Err(anyhow!("duplicate curiosity cooldown key"));
        }
        self.cooldowns.push(record);
        Ok(())
    }

    fn push_job_event(&mut self, record: JsonlCuriosityJobEvent) -> Result<()> {
        validate_curiosity_event_fields(
            &record.event_id,
            &record.event_type,
            &record.actor,
            &record.details_json,
        )?;
        validate_jsonl_text(&record.job_id, "curiosity_job_event.job_id", 128)?;
        if record.occurred_at_ms < 0 || !self.job_event_ids.insert(record.event_id.clone()) {
            return Err(anyhow!("invalid or duplicate curiosity job event"));
        }
        self.job_events.push(record);
        Ok(())
    }

    fn push_session_event(&mut self, record: JsonlCuriositySessionEvent) -> Result<()> {
        validate_curiosity_event_fields(
            &record.event_id,
            &record.event_type,
            &record.actor,
            &record.details_json,
        )?;
        validate_jsonl_text(&record.session_id, "curiosity_session_event.session_id", 128)?;
        if record.occurred_at_ms < 0 || !self.session_event_ids.insert(record.event_id.clone()) {
            return Err(anyhow!("invalid or duplicate curiosity session event"));
        }
        self.session_events.push(record);
        Ok(())
    }
}
