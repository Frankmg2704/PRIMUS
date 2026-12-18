use super::super::super::persistence_types::{
    PersistedSessionState, PersistentEnqueueResult, PersistentEnqueueStatus,
};
use super::super::super::CuriosityCandidate;
use super::super::shared::{insert_job_event, load_job, load_session};
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde_json::json;
use uuid::Uuid;

pub fn enqueue_curiosity_job(
    conn: &Connection,
    session_id: &str,
    idempotency_key: &str,
    candidate: CuriosityCandidate,
    now_ms: u64,
) -> Result<PersistentEnqueueResult> {
    enqueue_curiosity_job_internal(conn, session_id, idempotency_key, candidate, now_ms, None)
}

pub fn retry_interrupted_curiosity_job(
    conn: &Connection,
    parent_job_id: &str,
    idempotency_key: &str,
    now_ms: u64,
) -> Result<PersistentEnqueueResult> {
    let parent = load_job(conn, parent_job_id)?
        .ok_or_else(|| anyhow!("interrupted curiosity parent job does not exist"))?;
    if parent.state != super::super::super::persistence_types::PersistedJobState::Interrupted {
        return Err(anyhow!("only interrupted curiosity jobs can be retried"));
    }
    let mut candidate = parent.candidate.clone();
    candidate.id = Uuid::new_v4().to_string();
    candidate.created_at_ms = now_ms;
    enqueue_curiosity_job_internal(
        conn,
        &parent.session_id,
        idempotency_key,
        candidate,
        now_ms,
        Some(parent_job_id),
    )
}

fn enqueue_curiosity_job_internal(
    conn: &Connection,
    session_id: &str,
    idempotency_key: &str,
    candidate: CuriosityCandidate,
    now_ms: u64,
    parent_job_id: Option<&str>,
) -> Result<PersistentEnqueueResult> {
    if idempotency_key.trim().is_empty() || idempotency_key.len() > 128 {
        return Err(anyhow!(
            "idempotency key is required and must be at most 128 bytes"
        ));
    }
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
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
    if session.state != PersistedSessionState::Active {
        return Err(anyhow!("curiosity session is not active"));
    }
    if let Some(parent_id) = parent_job_id {
        let parent = load_job(&tx, parent_id)?
            .ok_or_else(|| anyhow!("curiosity retry parent does not exist"))?;
        if parent.session_id != session_id
            || parent.state
                != super::super::super::persistence_types::PersistedJobState::Interrupted
        {
            return Err(anyhow!(
                "curiosity retry parent must be interrupted in the same session"
            ));
        }
    }
    candidate
        .validate(session.max_depth)
        .map_err(|error| anyhow!(error))?;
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
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'queued', ?10, ?11, ?12, ?13, ?14, ?14, ?15)",
        params![
            job_id,
            session_id,
            parent_job_id,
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
        json!({ "score": score, "idempotency_key": idempotency_key, "parent_job_id": parent_job_id }),
    )?;
    tx.commit()?;
    Ok(PersistentEnqueueResult {
        status: PersistentEnqueueStatus::Created,
        job: load_job(conn, &job_id)?,
    })
}
