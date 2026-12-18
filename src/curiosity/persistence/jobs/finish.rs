use super::super::super::persistence_types::{PersistedJobState, PersistentCompletion};
use super::super::super::{CuriosityCost, CuriosityOutcome};
use super::super::shared::{apply_cooldown, insert_job_event, load_job, load_session};
use anyhow::{anyhow, Context, Result};
use rusqlite::{params, Connection, Transaction, TransactionBehavior};
use serde_json::json;

pub fn finish_curiosity_job(
    conn: &Connection,
    job_id: &str,
    lease_token: &str,
    outcome: CuriosityOutcome,
    actual_cost: CuriosityCost,
    result_json: Option<&str>,
    now_ms: u64,
) -> Result<PersistentCompletion> {
    let result_commit_eligible = if let Some(value) = result_json {
        if value.len() > 65_536 {
            return Err(anyhow!("curiosity result exceeds 65536 bytes"));
        }
        let parsed = serde_json::from_str::<serde_json::Value>(value)
            .context("curiosity result must be valid JSON")?;
        parsed
            .get("commit_eligible")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true)
    } else {
        true
    };
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let job = load_job(&tx, job_id)?.ok_or_else(|| anyhow!("curiosity job does not exist"))?;
    if job.state != PersistedJobState::Running || job.lease_token.as_deref() != Some(lease_token) {
        return Err(anyhow!("curiosity job lease is stale or no longer active"));
    }
    let session = load_session(&tx, &job.session_id)?
        .ok_or_else(|| anyhow!("curiosity job session is missing"))?;
    let mut budget = session.budget;
    budget.settle(job.estimated_cost, actual_cost);
    let over_budget = !budget.is_within_limit();
    let deadline_exceeded = now_ms >= job.deadline_ms;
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
        && result_json.is_some()
        && result_commit_eligible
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
            if over_budget {
                Some("budget_overrun")
            } else if deadline_exceeded {
                Some("deadline_exceeded")
            } else {
                None
            },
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
