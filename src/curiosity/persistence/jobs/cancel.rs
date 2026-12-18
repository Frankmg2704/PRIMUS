use super::super::super::persistence_types::PersistedJobState;
use super::super::shared::{apply_cooldown, insert_job_event, load_job, load_session};
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection, Transaction, TransactionBehavior};
use serde_json::json;

pub fn request_curiosity_job_cancel(conn: &Connection, job_id: &str, now_ms: u64) -> Result<bool> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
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
