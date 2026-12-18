use super::super::persistence_types::{
    CuriositySessionConfig, PersistedCuriositySession, PersistedSessionState,
};
use super::shared::{apply_cooldown, insert_job_event, insert_session_event, load_session};
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection, Transaction, TransactionBehavior};

pub fn create_curiosity_session(
    conn: &Connection,
    config: &CuriositySessionConfig,
) -> Result<PersistedCuriositySession> {
    config.validate().map_err(|error| anyhow!(error))?;
    let policy_json = serde_json::to_string(&config.policy)?;
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let now = i64::try_from(config.created_at_ms)?;
    tx.execute(
        "INSERT INTO curiosity_sessions(
            id, status, created_at_ms, updated_at_ms,
            max_compute_units, max_wall_time_ms, max_model_calls, max_evidence_items,
            used_compute_units, used_wall_time_ms, used_model_calls, used_evidence_items,
            max_queue, max_jobs, dispatched_jobs, max_depth, version, policy_json, policy_version
         ) VALUES (?1, 'active', ?2, ?2, ?3, ?4, ?5, ?6, 0, 0, 0, 0, ?7, ?8, 0, ?9, 1, ?10, ?11)",
        params![
            config.id,
            now,
            i64::try_from(config.budget.limit.compute_units)?,
            i64::try_from(config.budget.limit.wall_time_ms)?,
            i64::from(config.budget.limit.model_calls),
            i64::from(config.budget.limit.evidence_items),
            i64::try_from(config.max_queue)?,
            i64::try_from(config.max_jobs)?,
            i64::from(config.max_depth),
            policy_json,
            i64::from(config.policy_version)
        ],
    )?;
    insert_session_event(
        &tx,
        &config.id,
        "session_created",
        "host",
        config.created_at_ms,
        serde_json::json!({
            "max_queue": config.max_queue,
            "max_jobs": config.max_jobs,
            "max_depth": config.max_depth,
            "policy": &config.policy,
            "policy_version": config.policy_version
        }),
    )?;
    tx.commit()?;
    load_session(conn, &config.id)?.ok_or_else(|| anyhow!("created curiosity session disappeared"))
}

pub fn get_curiosity_session(
    conn: &Connection,
    session_id: &str,
) -> Result<Option<PersistedCuriositySession>> {
    load_session(conn, session_id)
}

pub fn pause_curiosity_session(conn: &Connection, session_id: &str, now_ms: u64) -> Result<bool> {
    transition_session(
        conn,
        session_id,
        "active",
        "paused",
        "session_paused",
        now_ms,
    )
}

pub fn resume_curiosity_session(conn: &Connection, session_id: &str, now_ms: u64) -> Result<bool> {
    transition_session(
        conn,
        session_id,
        "paused",
        "active",
        "session_resumed",
        now_ms,
    )
}

fn transition_session(
    conn: &Connection,
    session_id: &str,
    expected: &str,
    next: &str,
    event: &str,
    now_ms: u64,
) -> Result<bool> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let changed = tx.execute(
        "UPDATE curiosity_sessions
         SET status = ?1, updated_at_ms = ?2, version = version + 1
         WHERE id = ?3 AND status = ?4",
        params![next, i64::try_from(now_ms)?, session_id, expected],
    )?;
    if changed == 1 {
        insert_session_event(
            &tx,
            session_id,
            event,
            "host",
            now_ms,
            serde_json::json!({ "from": expected, "to": next }),
        )?;
    }
    tx.commit()?;
    Ok(changed == 1)
}

pub fn complete_curiosity_session(
    conn: &Connection,
    session_id: &str,
    now_ms: u64,
) -> Result<bool> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let active_jobs: i64 = tx.query_row(
        "SELECT COUNT(*) FROM curiosity_jobs
         WHERE session_id = ?1 AND state IN ('queued','running')",
        [session_id],
        |row| row.get(0),
    )?;
    if active_jobs != 0 {
        return Err(anyhow!(
            "cannot complete a curiosity session with queued or running jobs"
        ));
    }
    let changed = tx.execute(
        "UPDATE curiosity_sessions
         SET status = 'completed', updated_at_ms = ?1, version = version + 1
         WHERE id = ?2 AND status IN ('active','paused')",
        params![i64::try_from(now_ms)?, session_id],
    )?;
    if changed == 1 {
        insert_session_event(
            &tx,
            session_id,
            "session_completed",
            "host",
            now_ms,
            serde_json::json!({}),
        )?;
    }
    tx.commit()?;
    Ok(changed == 1)
}

pub fn cancel_curiosity_session(conn: &Connection, session_id: &str, now_ms: u64) -> Result<bool> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let Some(session) = load_session(&tx, session_id)? else {
        return Ok(false);
    };
    if !matches!(
        session.state,
        PersistedSessionState::Active | PersistedSessionState::Paused
    ) {
        return Ok(false);
    }
    let changed = tx.execute(
        "UPDATE curiosity_sessions
         SET status = 'cancelled', updated_at_ms = ?1, version = version + 1
         WHERE id = ?2 AND status IN ('active','paused')",
        params![i64::try_from(now_ms)?, session_id],
    )?;
    if changed == 0 {
        tx.commit()?;
        return Ok(false);
    }

    let queued: Vec<(String, String)> = {
        let mut statement = tx.prepare(
            "SELECT id, dedupe_key FROM curiosity_jobs WHERE session_id = ?1 AND state = 'queued'",
        )?;
        let rows = statement.query_map([session_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (job_id, dedupe_key) in queued {
        tx.execute(
            "UPDATE curiosity_jobs SET state = 'cancelled', updated_at_ms = ?1
             WHERE id = ?2 AND state = 'queued'",
            params![i64::try_from(now_ms)?, job_id],
        )?;
        apply_cooldown(
            &tx,
            session_id,
            &dedupe_key,
            now_ms.saturating_add(session.policy.cooldown_ms),
            "session_cancelled",
            &job_id,
        )?;
        insert_job_event(
            &tx,
            &job_id,
            "job_cancelled_by_session",
            "host",
            now_ms,
            serde_json::json!({}),
        )?;
    }

    let running: Vec<String> = {
        let mut statement = tx
            .prepare("SELECT id FROM curiosity_jobs WHERE session_id = ?1 AND state = 'running'")?;
        let rows = statement.query_map([session_id], |row| row.get(0))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for job_id in running {
        tx.execute(
            "UPDATE curiosity_jobs SET cancel_requested = 1, updated_at_ms = ?1
             WHERE id = ?2 AND state = 'running'",
            params![i64::try_from(now_ms)?, job_id],
        )?;
        insert_job_event(
            &tx,
            &job_id,
            "job_cancel_requested_by_session",
            "host",
            now_ms,
            serde_json::json!({}),
        )?;
    }
    insert_session_event(
        &tx,
        session_id,
        "session_cancelled",
        "host",
        now_ms,
        serde_json::json!({}),
    )?;
    tx.commit()?;
    Ok(true)
}

pub fn curiosity_session_state(
    conn: &Connection,
    session_id: &str,
) -> Result<Option<PersistedSessionState>> {
    Ok(load_session(conn, session_id)?.map(|session| session.state))
}
