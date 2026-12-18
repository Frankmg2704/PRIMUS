use super::super::super::persistence_types::PersistedJobState;
use super::super::shared::{apply_cooldown, insert_job_event, load_job, load_session};
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection, Transaction, TransactionBehavior};
use serde_json::json;

pub fn recover_expired_curiosity_leases(conn: &Connection, now_ms: u64) -> Result<usize> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let expired: Vec<String> = {
        let mut statement = tx.prepare(
            "SELECT id FROM curiosity_jobs
             WHERE state = 'running' AND lease_expires_at_ms <= ?1",
        )?;
        let rows = statement.query_map([i64::try_from(now_ms)?], |row| row.get(0))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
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
