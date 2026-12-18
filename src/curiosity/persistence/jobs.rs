use super::shared::{
    apply_cooldown, insert_job_event, load_job, load_session,
};
use super::super::persistence_types::{
    PersistedCuriosityJob, PersistedJobState, PersistentCompletion, PersistentEnqueueResult,
    PersistentEnqueueStatus,
};
use super::super::{CuriosityCandidate, CuriosityCost, CuriosityOutcome};
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::json;
use uuid::Uuid;

pub fn enqueue_curiosity_job(
    conn: &Connection,
    session_id: &str,
    idempotency_key: &str,
    candidate: CuriosityCandidate,
    now_ms: u64,
) -> Result<PersistentEnqueueResult> {
    if idempotency_key.trim().is_empty() || idempotency_key.len() > 128 {
        return Err(anyhow!("idempotency key is required and must be at most 128 bytes"));
    }
    let tx = conn.unchecked_transaction()?;
    if let Some(existing_id) = tx
        .query_row(
            "SELECT id FROM curiosity_jobs WHERE session_id = ?1 AND idempotency_key = ?2",
            params![session_id, idempotency_key],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    {
        let job = load_job(&tx, &existing_id)?;
        return Ok(PersistentEnqueueResult {
            status: PersistentEnqueueStatus::ExistingIdempotencyKey,
            job,
        });
    }

    let Some(session) = load_session(&tx, session_id)? else {
        return Err(anyhow!("curiosity session does not exist"));
    };
    if session.state != super::super::persistence_types::PersistedSessionState::Active {
        return Err(anyhow!("curiosity session is not active"));
    }
    candidate.validate(session.max_depth).map_err(anyhow)?;
    if candidate.created_at_ms > now_ms || candidate.deadline_ms <= now_ms {
        return Ok(PersistentEnqueueResult {
            status: PersistentEnqueueStatus::Expired,
            job: None,
        });
    }
    if !session.budget.can_ever_fit(candidate.estimated_cost) {
        return Ok(PersistentEnqueueResult {
            status: PersistentEnqueueStatus::Unaffordable,
            job: None,
        });
    }
    if let Some(existing_id) = tx
        .query_row(
            "SELECT id FROM curiosity_jobs
             WHERE session_id = ?1 AND dedupe_key = ?2 AND state IN ('queued','running')",
            params![session_id, candidate.dedupe_key],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    {
        let job = load_job(&tx, &existing_id)?;
        return Ok(PersistentEnqueueResult {
            status: PersistentEnqueueStatus::Duplicate,
            job,
        });
    }
    let cooldown: Option<i64> = tx
        .query_row(
            "SELECT expires_at_ms FROM curiosity_cooldowns
             WHERE session_id = ?1 AND dedupe_key = ?2",
            params![session_id, candidate.dedupe_key],
            |row| row.get(0),
        )
        .optional()?;
    if cooldown.is_some_and(|expires| expires > i64::try_from(now_ms).unwrap_or(i64::MAX)) {
        return Ok(PersistentEnqueueResult {
            status: PersistentEnqueueStatus::Cooldown,
            job: None,
        });
    }
    let queue_count: i64 = tx.query_row(
        "SELECT COUNT(*) FROM curiosity_jobs WHERE session_id = ?1 AND state = 'queued'",
        [session_id],
        |row| row.get(0),
    )?;
    if usize::try_from(queue_count)? >= session.max_queue {
        return Ok(PersistentEnqueueResult {
            status: PersistentEnqueueStatus::QueueFull,
            job: None,
        });
    }
    let score = session.policy.score(&candidate, &session.budget);
    if score <= session.policy.minimum_score {
        return Ok(PersistentEnqueueResult {
            status: PersistentEnqueueStatus::BelowThreshold,
            job: None,
        });
    }

    let job_id = Uuid::new_v4().to_string();
    let candidate_json = serde_json::to_string(&candidate)?;
    tx.execute(
        "INSERT INTO curiosity_jobs(
            id, session_id, parent_job_id, idempotency_key, dedupe_key, question,
            origin, candidate_json, score, state,
            estimated_compute_units, estimated_wall_time_ms,
            estimated_model_calls, estimated_evidence_items,
            created_at_ms, updated_at_ms, deadline_ms
         ) VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6, ?7, ?8, 'queued', ?9, ?10, ?11, ?12, ?13, ?13, ?14)",
        params![
            job_id,
            session_id,
            idempotency_key,
            candidate.dedupe_key,
            candidate.question,
            candidate.origin.as_str(),
            candidate_json,
            score,
            i64::try_from(candidate.estimated_cost.compute_units)?,
            i64::try_from(candidate.estimated_cost.wall_time_ms)?,
            i64::from(candidate.estimated_cost.model_calls),
            i64::from(candidate.estimated_cost.evidence_items),
            i64::try_from(now_ms)?,
            i64::try_from(candidate.deadline_ms)?
        ],
    )?;
    insert_job_event(
        &tx,
        &job_id,
        "job_queued",
        "host",
        now_ms,
        json!({ "score": score, "idempotency_key": idempotency_key }),
    )?;
    tx.commit()?;
    Ok(PersistentEnqueueResult {
        status: PersistentEnqueueStatus::Created,
        job: load_job(conn, &job_id)?,
    })
}

pub fn lease_next_curiosity_job(
    conn: &Connection,
    session_id: &str,
    now_ms: u64,
    lease_duration_ms: u64,
) -> Result<Option<PersistedCuriosityJob>> {
    if lease_duration_ms == 0 {
        return Err(anyhow!("lease duration must be greater than zero"));
    }
    let lease_expires = now_ms.saturating_add(lease_duration_ms);
    let tx = conn.unchecked_transaction()?;
    let Some(session) = load_session(&tx, session_id)? else {
        return Err(anyhow!("curiosity session does not exist"));
    };
    if session.state != super::super::persistence_types::PersistedSessionState::Active
        || session.dispatched_jobs >= session.max_jobs
    {
        tx.commit()?;
        return Ok(None);
    }

    let expired_jobs: Vec<(String, String)> = {
        let mut statement = tx.prepare(
            "SELECT id, dedupe_key FROM curiosity_jobs
             WHERE session_id = ?1 AND state = 'queued' AND deadline_ms <= ?2",
        )?;
        statement
            .query_map(params![session_id, i64::try_from(now_ms)?], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (job_id, dedupe_key) in &expired_jobs {
        tx.execute(
            "UPDATE curiosity_jobs SET state = 'expired', updated_at_ms = ?1
             WHERE id = ?2 AND state = 'queued'",
            params![i64::try_from(now_ms)?, job_id],
        )?;
        apply_cooldown(
            &tx,
            session_id,
            dedupe_key,
            now_ms.saturating_add(session.policy.cooldown_ms),
            "expired",
            job_id,
        )?;
        insert_job_event(
            &tx,
            job_id,
            "job_expired",
            "scheduler",
            now_ms,
            json!({ "reason": "deadline_elapsed_before_dispatch" }),
        )?;
    }

    let queued_ids: Vec<String> = {
        let mut statement = tx.prepare(
            "SELECT id FROM curiosity_jobs
             WHERE session_id = ?1 AND state = 'queued'
             ORDER BY score DESC, created_at_ms ASC, id ASC",
        )?;
        statement
            .query_map([session_id], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut selected = None;
    for id in queued_ids {
        let Some(job) = load_job(&tx, &id)? else {
            continue;
        };
        if session.budget.can_reserve(job.estimated_cost) {
            selected = Some(job);
            break;
        }
    }
    let Some(job) = selected else {
        tx.commit()?;
        return Ok(None);
    };

    let mut budget = session.budget;
    budget.reserve(job.estimated_cost);
    let updated = tx.execute(
        "UPDATE curiosity_sessions
         SET used_compute_units = ?1, used_wall_time_ms = ?2,
             used_model_calls = ?3, used_evidence_items = ?4,
             dispatched_jobs = dispatched_jobs + 1,
             updated_at_ms = ?5, version = version + 1
         WHERE id = ?6 AND status = 'active' AND dispatched_jobs < max_jobs",
        params![
            i64::try_from(budget.used.compute_units)?,
            i64::try_from(budget.used.wall_time_ms)?,
            i64::from(budget.used.model_calls),
            i64::from(budget.used.evidence_items),
            i64::try_from(now_ms)?,
            session_id
        ],
    )?;
    if updated != 1 {
        return Err(anyhow!("curiosity session changed while reserving its budget"));
    }

    let lease_token = Uuid::new_v4().to_string();
    tx.execute(
        "UPDATE curiosity_jobs
         SET state = 'running', lease_token = ?1, lease_expires_at_ms = ?2, updated_at_ms = ?3
         WHERE id = ?4 AND state = 'queued'",
        params![
            lease_token,
            i64::try_from(lease_expires)?,
            i64::try_from(now_ms)?,
            job.id
        ],
    )?;
    insert_job_event(
        &tx,
        &job.id,
        "job_leased",
        "scheduler",
        now_ms,
        json!({
            "lease_expires_at_ms": lease_expires,
            "reserved_cost": job.estimated_cost
        }),
    )?;
    tx.commit()?;
    load_job(conn, &job.id)
        .map(|job| job)
}

pub fn request_curiosity_job_cancel(
    conn: &Connection,
    job_id: &str,
    now_ms: u64,
) -> Result<bool> {
    let tx = conn.unchecked_transaction()?;
    let Some(job) = load_job(&tx, job_id)? else {
        return Ok(false);
    };
    let changed = match job.state {
        PersistedJobState::Queued => {
            let session = load_session(&tx, &job.session_id)?
                .ok_or_else(|| anyhow!("curiosity job session is missing"))?;
            tx.execute(
                "UPDATE curiosity_jobs SET state = 'cancelled', updated_at_ms = ?1
                 WHERE id = ?2 AND state = 'queued'",
                params![i64::try_from(now_ms)?, job_id],
            )?;
            apply_cooldown(
                &tx,
                &job.session_id,
                &job.candidate.dedupe_key,
                now_ms.saturating_add(session.policy.cooldown_ms),
                "cancelled",
                job_id,
            )?;
            insert_job_event(
                &tx,
                job_id,
                "job_cancelled",
                "host",
                now_ms,
                json!({ "state": "queued" }),
            )?;
            true
        }
        PersistedJobState::Running => {
            tx.execute(
                "UPDATE curiosity_jobs SET cancel_requested = 1, updated_at_ms = ?1
                 WHERE id = ?2 AND state = 'running'",
                params![i64::try_from(now_ms)?, job_id],
            )?;
            insert_job_event(
                &tx,
                job_id,
                "job_cancel_requested",
                "host",
                now_ms,
                json!({}),
            )?;
            true
        }
        _ => false,
    };
    tx.commit()?;
    Ok(changed)
}

pub fn finish_curiosity_job(
    conn: &Connection,
    job_id: &str,
    lease_token: &str,
    outcome: CuriosityOutcome,
    actual_cost: CuriosityCost,
    result_json: Option<&str>,
    now_ms: u64,
) -> Result<PersistentCompletion> {
    if let Some(value) = result_json {
        if value.len() > 65_536 {
            return Err(anyhow!("curiosity result exceeds 65536 bytes"));
        }
        serde_json::from_str::<serde_json::Value>(value)
            .context("curiosity result must be valid JSON")?;
    }
    let tx = conn.unchecked_transaction()?;
    let job = load_job(&tx, job_id)?
        .ok_or_else(|| anyhow!("curiosity job does not exist"))?;
    if job.state != PersistedJobState::Running
        || job.lease_token.as_deref() != Some(lease_token)
    {
        return Err(anyhow!("curiosity job lease is stale or no longer active"));
    }
    let session = load_session(&tx, &job.session_id)?
        .ok_or_else(|| anyhow!("curiosity job session is missing"))?;
    let mut budget = session.budget;
    budget.settle(job.estimated_cost, actual_cost);
    let over_budget = !budget.is_within_limit();
    let deadline_exceeded = now_ms > job.deadline_ms;
    let state = if job.cancel_requested {
        PersistedJobState::Cancelled
    } else if deadline_exceeded {
        PersistedJobState::Expired
    } else if outcome == CuriosityOutcome::Failed {
        PersistedJobState::Failed
    } else {
        PersistedJobState::Completed
    };
    let eligible_for_commit = outcome == CuriosityOutcome::UsefulResult
        && state == PersistedJobState::Completed
        && !over_budget;

    tx.execute(
        "UPDATE curiosity_sessions
         SET used_compute_units = ?1, used_wall_time_ms = ?2,
             used_model_calls = ?3, used_evidence_items = ?4,
             updated_at_ms = ?5, version = version + 1
         WHERE id = ?6",
        params![
            i64::try_from(budget.used.compute_units)?,
            i64::try_from(budget.used.wall_time_ms)?,
            i64::from(budget.used.model_calls),
            i64::from(budget.used.evidence_items),
            i64::try_from(now_ms)?,
            job.session_id
        ],
    )?;
    tx.execute(
        "UPDATE curiosity_jobs
         SET state = ?1, actual_compute_units = ?2, actual_wall_time_ms = ?3,
             actual_model_calls = ?4, actual_evidence_items = ?5,
             updated_at_ms = ?6, lease_token = NULL, lease_expires_at_ms = NULL,
             result_json = ?7, error_code = ?8
         WHERE id = ?9 AND state = 'running' AND lease_token = ?10",
        params![
            state.as_str(),
            i64::try_from(actual_cost.compute_units)?,
            i64::try_from(actual_cost.wall_time_ms)?,
            i64::from(actual_cost.model_calls),
            i64::from(actual_cost.evidence_items),
            i64::try_from(now_ms)?,
            result_json,
            if over_budget { Some("budget_overrun") } else if deadline_exceeded { Some("deadline_exceeded") } else { None },
            job_id,
            lease_token
        ],
    )?;
    apply_cooldown(
        &tx,
        &job.session_id,
        &job.candidate.dedupe_key,
        now_ms.saturating_add(session.policy.cooldown_ms),
        state.as_str(),
        job_id,
    )?;
    insert_job_event(
        &tx,
        job_id,
        "job_finished",
        "worker",
        now_ms,
        json!({
            "outcome": format!("{outcome:?}"),
            "state": state.as_str(),
            "over_budget": over_budget,
            "deadline_exceeded": deadline_exceeded,
            "eligible_for_commit": eligible_for_commit
        }),
    )?;
    tx.commit()?;
    Ok(PersistentCompletion {
        state,
        over_budget,
        deadline_exceeded,
        eligible_for_commit,
    })
}

pub fn recover_expired_curiosity_leases(
    conn: &Connection,
    now_ms: u64,
) -> Result<usize> {
    let tx = conn.unchecked_transaction()?;
    let expired: Vec<String> = {
        let mut statement = tx.prepare(
            "SELECT id FROM curiosity_jobs
             WHERE state = 'running' AND lease_expires_at_ms <= ?1",
        )?;
        statement
            .query_map([i64::try_from(now_ms)?], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for job_id in &expired {
        let Some(job) = load_job(&tx, job_id)? else {
            continue;
        };
        let session = load_session(&tx, &job.session_id)?
            .ok_or_else(|| anyhow!("interrupted job session is missing"))?;
        let state = if job.cancel_requested {
            PersistedJobState::Cancelled
        } else if job.deadline_ms <= now_ms {
            PersistedJobState::Expired
        } else {
            PersistedJobState::Interrupted
        };
        tx.execute(
            "UPDATE curiosity_jobs
             SET state = ?1, lease_token = NULL, lease_expires_at_ms = NULL, updated_at_ms = ?2
             WHERE id = ?3 AND state = 'running'",
            params![state.as_str(), i64::try_from(now_ms)?, job_id],
        )?;
        apply_cooldown(
            &tx,
            &job.session_id,
            &job.candidate.dedupe_key,
            now_ms.saturating_add(session.policy.cooldown_ms),
            state.as_str(),
            job_id,
        )?;
        insert_job_event(
            &tx,
            job_id,
            "job_interrupted",
            "recovery",
            now_ms,
            json!({ "state": state.as_str(), "budget_reservation_retained": true }),
        )?;
    }
    tx.commit()?;
    Ok(expired.len())
}

pub fn get_curiosity_job(
    conn: &Connection,
    job_id: &str,
) -> Result<Option<PersistedCuriosityJob>> {
    load_job(conn, job_id)
}

pub fn list_curiosity_jobs(
    conn: &Connection,
    session_id: &str,
) -> Result<Vec<PersistedCuriosityJob>> {
    let ids: Vec<String> = {
        let mut statement = conn.prepare(
            "SELECT id FROM curiosity_jobs WHERE session_id = ?1 ORDER BY created_at_ms ASC, id ASC",
        )?;
        statement
            .query_map([session_id], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    ids.iter()
        .filter_map(|id| load_job(conn, id).transpose())
        .collect()
}
