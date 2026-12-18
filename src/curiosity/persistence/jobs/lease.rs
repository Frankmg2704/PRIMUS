use super::super::super::persistence_types::{
    PersistedCuriosityJob, PersistedCuriositySession, PersistedSessionState,
};
use super::super::shared::{apply_cooldown, insert_job_event, load_job, load_session};
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection, Transaction, TransactionBehavior};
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
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let Some(session) = load_session(&tx, session_id)? else {
        return Err(anyhow!("curiosity session does not exist"));
    };
    if session.state != PersistedSessionState::Active {
        tx.commit()?;
        return Ok(None);
    }

    let expired_jobs: Vec<(String, String)> = {
        let mut statement = tx.prepare(
            "SELECT id, dedupe_key FROM curiosity_jobs
             WHERE session_id = ?1 AND state = 'queued' AND deadline_ms <= ?2",
        )?;
        let rows = statement.query_map(params![session_id, i64::try_from(now_ms)?], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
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

    let running_count: i64 = tx.query_row(
        "SELECT COUNT(*) FROM curiosity_jobs WHERE session_id = ?1 AND state = 'running'",
        [session_id],
        |row| row.get(0),
    )?;
    if running_count > 0 {
        tx.commit()?;
        return Ok(None);
    }
    if session.dispatched_jobs >= session.max_jobs {
        reject_queued_jobs(&tx, &session, now_ms, "session_job_limit")?;
        tx.commit()?;
        return Ok(None);
    }

    let queued_ids: Vec<String> = {
        let mut statement = tx.prepare(
            "SELECT id FROM curiosity_jobs
             WHERE session_id = ?1 AND state = 'queued'
             ORDER BY score DESC, created_at_ms ASC, id ASC",
        )?;
        let rows = statement.query_map([session_id], |row| row.get(0))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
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
        reject_queued_jobs(&tx, &session, now_ms, "budget_exhausted")?;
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
         WHERE id = ?6 AND status = 'active' AND dispatched_jobs < max_jobs
           AND NOT EXISTS (
               SELECT 1 FROM curiosity_jobs WHERE session_id = ?7 AND state = 'running'
           )",
        params![
            i64::try_from(budget.used.compute_units)?,
            i64::try_from(budget.used.wall_time_ms)?,
            i64::from(budget.used.model_calls),
            i64::from(budget.used.evidence_items),
            i64::try_from(now_ms)?,
            session_id,
            session_id
        ],
    )?;
    if updated != 1 {
        return Err(anyhow!(
            "curiosity session changed while reserving its budget"
        ));
    }

    let lease_token = Uuid::new_v4().to_string();
    let leased = tx.execute(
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
    if leased != 1 {
        return Err(anyhow!("curiosity job changed before lease acquisition"));
    }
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
    load_job(conn, &job.id).map(|job| job)
}

fn reject_queued_jobs(
    conn: &Connection,
    session: &PersistedCuriositySession,
    now_ms: u64,
    reason: &str,
) -> Result<()> {
    let queued: Vec<(String, String)> = {
        let mut statement = conn.prepare(
            "SELECT id, dedupe_key FROM curiosity_jobs
             WHERE session_id = ?1 AND state = 'queued'",
        )?;
        let rows =
            statement.query_map([&session.id], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (job_id, dedupe_key) in queued {
        conn.execute(
            "UPDATE curiosity_jobs SET state = 'rejected', error_code = ?1, updated_at_ms = ?2
             WHERE id = ?3 AND state = 'queued'",
            params![reason, i64::try_from(now_ms)?, job_id],
        )?;
        apply_cooldown(
            conn,
            &session.id,
            &dedupe_key,
            now_ms.saturating_add(session.policy.cooldown_ms),
            reason,
            &job_id,
        )?;
        insert_job_event(
            conn,
            &job_id,
            "job_rejected",
            "scheduler",
            now_ms,
            json!({ "reason": reason }),
        )?;
    }
    Ok(())
}
