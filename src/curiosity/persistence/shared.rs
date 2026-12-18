use super::super::persistence_types::{
    PersistedCuriosityJob, PersistedCuriositySession, PersistedJobState, PersistedSessionState,
};
use super::super::{CuriosityBudget, CuriosityCandidate, CuriosityCost, CuriosityPolicy};
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;

pub(super) struct RawSession {
    pub id: String,
    pub state: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub max_compute_units: i64,
    pub max_wall_time_ms: i64,
    pub max_model_calls: i64,
    pub max_evidence_items: i64,
    pub used_compute_units: i64,
    pub used_wall_time_ms: i64,
    pub used_model_calls: i64,
    pub used_evidence_items: i64,
    pub max_queue: i64,
    pub max_jobs: i64,
    pub dispatched_jobs: i64,
    pub max_depth: i64,
    pub version: i64,
    pub policy_json: String,
    pub policy_version: i64,
}

pub(super) struct RawJob {
    pub id: String,
    pub session_id: String,
    pub parent_job_id: Option<String>,
    pub idempotency_key: String,
    pub candidate_json: String,
    pub score: f64,
    pub state: String,
    pub estimated_compute_units: i64,
    pub estimated_wall_time_ms: i64,
    pub estimated_model_calls: i64,
    pub estimated_evidence_items: i64,
    pub actual_compute_units: Option<i64>,
    pub actual_wall_time_ms: Option<i64>,
    pub actual_model_calls: Option<i64>,
    pub actual_evidence_items: Option<i64>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub deadline_ms: i64,
    pub lease_token: Option<String>,
    pub lease_expires_at_ms: Option<i64>,
    pub cancel_requested: i64,
    pub result_json: Option<String>,
    pub error_code: Option<String>,
}

fn as_u64(value: i64, field: &str) -> Result<u64> {
    u64::try_from(value).map_err(|_| anyhow!("database field {field} is negative"))
}

fn as_u32(value: i64, field: &str) -> Result<u32> {
    u32::try_from(value).map_err(|_| anyhow!("database field {field} is out of range"))
}

pub(super) fn load_session(
    conn: &Connection,
    session_id: &str,
) -> Result<Option<PersistedCuriositySession>> {
    let raw = conn
        .query_row(
            "SELECT id, status, created_at_ms, updated_at_ms,
                max_compute_units, max_wall_time_ms, max_model_calls, max_evidence_items,
                used_compute_units, used_wall_time_ms, used_model_calls, used_evidence_items,
                max_queue, max_jobs, dispatched_jobs, max_depth, version, policy_json, policy_version
             FROM curiosity_sessions WHERE id = ?1",
            [session_id],
            |row| {
                Ok(RawSession {
                    id: row.get(0)?,
                    state: row.get(1)?,
                    created_at_ms: row.get(2)?,
                    updated_at_ms: row.get(3)?,
                    max_compute_units: row.get(4)?,
                    max_wall_time_ms: row.get(5)?,
                    max_model_calls: row.get(6)?,
                    max_evidence_items: row.get(7)?,
                    used_compute_units: row.get(8)?,
                    used_wall_time_ms: row.get(9)?,
                    used_model_calls: row.get(10)?,
                    used_evidence_items: row.get(11)?,
                    max_queue: row.get(12)?,
                    max_jobs: row.get(13)?,
                    dispatched_jobs: row.get(14)?,
                    max_depth: row.get(15)?,
                    version: row.get(16)?,
                    policy_json: row.get(17)?,
                    policy_version: row.get(18)?,
                })
            },
        )
        .optional()?;
    raw.map(raw_to_session).transpose()
}

fn raw_to_session(raw: RawSession) -> Result<PersistedCuriositySession> {
    let policy: CuriosityPolicy = serde_json::from_str(&raw.policy_json)?;
    Ok(PersistedCuriositySession {
        id: raw.id,
        state: PersistedSessionState::parse(&raw.state).map_err(|error| anyhow!(error))?,
        created_at_ms: as_u64(raw.created_at_ms, "created_at_ms")?,
        updated_at_ms: as_u64(raw.updated_at_ms, "updated_at_ms")?,
        budget: CuriosityBudget {
            limit: CuriosityCost {
                compute_units: as_u64(raw.max_compute_units, "max_compute_units")?,
                wall_time_ms: as_u64(raw.max_wall_time_ms, "max_wall_time_ms")?,
                model_calls: as_u32(raw.max_model_calls, "max_model_calls")?,
                evidence_items: as_u32(raw.max_evidence_items, "max_evidence_items")?,
            },
            used: CuriosityCost {
                compute_units: as_u64(raw.used_compute_units, "used_compute_units")?,
                wall_time_ms: as_u64(raw.used_wall_time_ms, "used_wall_time_ms")?,
                model_calls: as_u32(raw.used_model_calls, "used_model_calls")?,
                evidence_items: as_u32(raw.used_evidence_items, "used_evidence_items")?,
            },
        },
        policy,
        policy_version: u32::try_from(raw.policy_version)?,
        max_queue: usize::try_from(raw.max_queue)?,
        max_jobs: usize::try_from(raw.max_jobs)?,
        dispatched_jobs: usize::try_from(raw.dispatched_jobs)?,
        max_depth: u8::try_from(raw.max_depth)?,
        version: as_u64(raw.version, "version")?,
    })
}

pub(super) fn load_job(conn: &Connection, job_id: &str) -> Result<Option<PersistedCuriosityJob>> {
    let raw = conn
        .query_row(
            "SELECT id, session_id, parent_job_id, idempotency_key, candidate_json, score, state,
                estimated_compute_units, estimated_wall_time_ms, estimated_model_calls,
                estimated_evidence_items, actual_compute_units, actual_wall_time_ms,
                actual_model_calls, actual_evidence_items, created_at_ms, updated_at_ms,
                deadline_ms, lease_token, lease_expires_at_ms, cancel_requested,
                result_json, error_code
             FROM curiosity_jobs WHERE id = ?1",
            [job_id],
            |row| {
                Ok(RawJob {
                    id: row.get(0)?,
                    session_id: row.get(1)?,
                    parent_job_id: row.get(2)?,
                    idempotency_key: row.get(3)?,
                    candidate_json: row.get(4)?,
                    score: row.get(5)?,
                    state: row.get(6)?,
                    estimated_compute_units: row.get(7)?,
                    estimated_wall_time_ms: row.get(8)?,
                    estimated_model_calls: row.get(9)?,
                    estimated_evidence_items: row.get(10)?,
                    actual_compute_units: row.get(11)?,
                    actual_wall_time_ms: row.get(12)?,
                    actual_model_calls: row.get(13)?,
                    actual_evidence_items: row.get(14)?,
                    created_at_ms: row.get(15)?,
                    updated_at_ms: row.get(16)?,
                    deadline_ms: row.get(17)?,
                    lease_token: row.get(18)?,
                    lease_expires_at_ms: row.get(19)?,
                    cancel_requested: row.get(20)?,
                    result_json: row.get(21)?,
                    error_code: row.get(22)?,
                })
            },
        )
        .optional()?;
    raw.map(raw_to_job).transpose()
}

fn raw_to_job(raw: RawJob) -> Result<PersistedCuriosityJob> {
    let candidate: CuriosityCandidate = serde_json::from_str(&raw.candidate_json)?;
    let actual_cost = match (
        raw.actual_compute_units,
        raw.actual_wall_time_ms,
        raw.actual_model_calls,
        raw.actual_evidence_items,
    ) {
        (Some(compute), Some(wall), Some(calls), Some(evidence)) => Some(CuriosityCost {
            compute_units: as_u64(compute, "actual_compute_units")?,
            wall_time_ms: as_u64(wall, "actual_wall_time_ms")?,
            model_calls: as_u32(calls, "actual_model_calls")?,
            evidence_items: as_u32(evidence, "actual_evidence_items")?,
        }),
        (None, None, None, None) => None,
        _ => return Err(anyhow!("curiosity job has a partial actual-cost record")),
    };
    Ok(PersistedCuriosityJob {
        id: raw.id,
        session_id: raw.session_id,
        parent_job_id: raw.parent_job_id,
        idempotency_key: raw.idempotency_key,
        candidate,
        score: raw.score,
        state: PersistedJobState::parse(&raw.state).map_err(|error| anyhow!(error))?,
        estimated_cost: CuriosityCost {
            compute_units: as_u64(raw.estimated_compute_units, "estimated_compute_units")?,
            wall_time_ms: as_u64(raw.estimated_wall_time_ms, "estimated_wall_time_ms")?,
            model_calls: as_u32(raw.estimated_model_calls, "estimated_model_calls")?,
            evidence_items: as_u32(raw.estimated_evidence_items, "estimated_evidence_items")?,
        },
        actual_cost,
        created_at_ms: as_u64(raw.created_at_ms, "created_at_ms")?,
        updated_at_ms: as_u64(raw.updated_at_ms, "updated_at_ms")?,
        deadline_ms: as_u64(raw.deadline_ms, "deadline_ms")?,
        lease_token: raw.lease_token,
        lease_expires_at_ms: raw
            .lease_expires_at_ms
            .map(|value| as_u64(value, "lease_expires_at_ms"))
            .transpose()?,
        cancel_requested: raw.cancel_requested != 0,
        result_json: raw.result_json,
        error_code: raw.error_code,
    })
}

pub(super) fn insert_job_event(
    conn: &Connection,
    job_id: &str,
    event_type: &str,
    actor: &str,
    now_ms: u64,
    details: serde_json::Value,
) -> Result<()> {
    conn.execute(
        "INSERT INTO curiosity_job_events(event_id, job_id, event_type, actor, occurred_at_ms, details_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            Uuid::new_v4().to_string(),
            job_id,
            event_type,
            actor,
            i64::try_from(now_ms)?,
            serde_json::to_string(&details)?
        ],
    )?;
    Ok(())
}

pub(super) fn insert_session_event(
    conn: &Connection,
    session_id: &str,
    event_type: &str,
    actor: &str,
    now_ms: u64,
    details: serde_json::Value,
) -> Result<()> {
    conn.execute(
        "INSERT INTO curiosity_session_events(event_id, session_id, event_type, actor, occurred_at_ms, details_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            Uuid::new_v4().to_string(),
            session_id,
            event_type,
            actor,
            i64::try_from(now_ms)?,
            serde_json::to_string(&details)?
        ],
    )?;
    Ok(())
}

pub(super) fn apply_cooldown(
    conn: &Connection,
    session_id: &str,
    dedupe_key: &str,
    expires_at_ms: u64,
    reason: &str,
    job_id: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO curiosity_cooldowns(session_id, dedupe_key, expires_at_ms, reason, last_job_id)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(session_id, dedupe_key) DO UPDATE SET
            expires_at_ms = excluded.expires_at_ms,
            reason = excluded.reason,
            last_job_id = excluded.last_job_id",
        params![
            session_id,
            dedupe_key,
            i64::try_from(expires_at_ms)?,
            reason,
            job_id
        ],
    )?;
    Ok(())
}
