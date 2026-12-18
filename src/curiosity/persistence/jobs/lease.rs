use super::super::shared::{apply_cooldown, insert_job_event, load_job, load_session};
use super::super::super::persistence_types::{PersistedCuriosityJob, PersistedJobState, PersistedSessionState};
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection};
use serde_json::json;
use uuid::Uuid;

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
