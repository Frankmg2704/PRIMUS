use super::super::research_request::{ResearchRequest, ResearchRequestStatus};
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use uuid::Uuid;

const MAX_REQUEST_TEXT_CHARS: usize = 2_000;
const MAX_REQUEST_EVENTS_PER_ROW: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResearchRequestEvent {
    pub event_id: String,
    pub request_id: String,
    pub event_type: String,
    pub actor: String,
    pub occurred_at_ms: u64,
    pub details_json: String,
}

fn validate_request(request: &ResearchRequest) -> Result<()> {
    if request.id.trim().is_empty() || request.id.len() > 128 {
        return Err(anyhow!(
            "research request ID is required and must be at most 128 bytes"
        ));
    }
    if request.candidate_id.trim().is_empty() || request.candidate_id.len() > 128 {
        return Err(anyhow!(
            "research candidate ID is required and must be at most 128 bytes"
        ));
    }
    if request.question.trim().is_empty()
        || request.question.chars().count() > MAX_REQUEST_TEXT_CHARS
    {
        return Err(anyhow!(
            "research question is required and must be at most 2000 characters"
        ));
    }
    if request.rationale.trim().is_empty()
        || request.rationale.chars().count() > MAX_REQUEST_TEXT_CHARS
    {
        return Err(anyhow!(
            "research rationale is required and must be at most 2000 characters"
        ));
    }
    if request.expires_at_ms <= request.requested_at_ms
        || request.expires_at_ms - request.requested_at_ms
            > super::super::MAX_RESEARCH_REQUEST_LIFETIME_MS
    {
        return Err(anyhow!(
            "research request expiry must be within 30 days of creation"
        ));
    }
    if request.status != ResearchRequestStatus::Pending
        || request.updated_at_ms != request.requested_at_ms
        || request.version != 1
    {
        return Err(anyhow!(
            "new research requests must be pending at version 1"
        ));
    }
    i64::try_from(request.requested_at_ms)?;
    i64::try_from(request.expires_at_ms)?;
    Ok(())
}

fn load_request(conn: &Connection, request_id: &str) -> Result<Option<ResearchRequest>> {
    let raw = conn
        .query_row(
            "SELECT id, candidate_id, question, rationale, requested_at_ms,
                    expires_at_ms, updated_at_ms, version, status
             FROM curiosity_research_requests WHERE id = ?1",
            [request_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, i64>(6)?,
                    row.get::<_, i64>(7)?,
                    row.get::<_, String>(8)?,
                ))
            },
        )
        .optional()?;
    raw.map(
        |(id, candidate_id, question, rationale, requested, expires, updated, version, status)| {
            Ok(ResearchRequest {
                id,
                candidate_id,
                question,
                rationale,
                requested_at_ms: u64::try_from(requested)?,
                expires_at_ms: u64::try_from(expires)?,
                updated_at_ms: u64::try_from(updated)?,
                version: u64::try_from(version)?,
                status: ResearchRequestStatus::parse(&status).map_err(|error| anyhow!(error))?,
            })
        },
    )
    .transpose()
}

fn insert_request_event(
    tx: &Transaction<'_>,
    request_id: &str,
    event_type: &str,
    actor: &str,
    now_ms: u64,
    details: serde_json::Value,
) -> Result<()> {
    let details_json = serde_json::to_string(&details)?;
    if details_json.len() > 16_384 {
        return Err(anyhow!(
            "research request event details exceed the size limit"
        ));
    }
    tx.execute(
        "INSERT INTO curiosity_research_request_events(
            event_id, request_id, event_type, actor, occurred_at_ms, details_json
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            Uuid::new_v4().to_string(),
            request_id,
            event_type,
            actor,
            i64::try_from(now_ms)?,
            details_json
        ],
    )?;
    Ok(())
}

/// Persist a user-mediated request. Repeating an identical create call is idempotent.
pub fn create_research_request(
    conn: &Connection,
    request: &ResearchRequest,
) -> Result<ResearchRequest> {
    validate_request(request)?;
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    if let Some(existing) = load_request(&tx, &request.id)? {
        let matches = existing.candidate_id == request.candidate_id
            && existing.question == request.question
            && existing.rationale == request.rationale
            && existing.requested_at_ms == request.requested_at_ms
            && existing.expires_at_ms == request.expires_at_ms;
        if !matches {
            return Err(anyhow!(
                "research request ID already exists with a different payload"
            ));
        }
        tx.commit()?;
        return Ok(existing);
    }

    tx.execute(
        "INSERT INTO curiosity_research_requests(
            id, candidate_id, question, rationale, requested_at_ms,
            expires_at_ms, updated_at_ms, version, status
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?5, 1, 'pending')",
        params![
            request.id,
            request.candidate_id,
            request.question,
            request.rationale,
            i64::try_from(request.requested_at_ms)?,
            i64::try_from(request.expires_at_ms)?
        ],
    )?;
    insert_request_event(
        &tx,
        &request.id,
        "request_created",
        "host",
        request.requested_at_ms,
        serde_json::json!({
            "candidate_id": request.candidate_id,
            "expires_at_ms": request.expires_at_ms
        }),
    )?;
    tx.commit()?;
    load_request(conn, &request.id)?.ok_or_else(|| anyhow!("created research request disappeared"))
}

/// Reads materialize any due expirations before returning the request.
pub fn get_research_request(
    conn: &Connection,
    request_id: &str,
    now_ms: u64,
) -> Result<Option<ResearchRequest>> {
    expire_due_research_requests(conn, now_ms)?;
    load_request(conn, request_id)
}

pub fn list_research_requests(
    conn: &Connection,
    status: Option<ResearchRequestStatus>,
    now_ms: u64,
    limit: usize,
) -> Result<Vec<ResearchRequest>> {
    if limit == 0 || limit > 1_000 {
        return Err(anyhow!(
            "research request list limit must be between 1 and 1000"
        ));
    }
    expire_due_research_requests(conn, now_ms)?;
    let mut statement = conn.prepare(
        "SELECT id, candidate_id, question, rationale, requested_at_ms,
                expires_at_ms, updated_at_ms, version, status
         FROM curiosity_research_requests
         WHERE (?1 IS NULL OR status = ?1)
         ORDER BY requested_at_ms DESC, id ASC
         LIMIT ?2",
    )?;
    let rows = statement.query_map(
        params![
            status.map(ResearchRequestStatus::as_str),
            i64::try_from(limit)?
        ],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, i64>(6)?,
                row.get::<_, i64>(7)?,
                row.get::<_, String>(8)?,
            ))
        },
    )?;
    rows.map(|row| {
        let (id, candidate_id, question, rationale, requested, expires, updated, version, state) =
            row?;
        Ok(ResearchRequest {
            id,
            candidate_id,
            question,
            rationale,
            requested_at_ms: u64::try_from(requested)?,
            expires_at_ms: u64::try_from(expires)?,
            updated_at_ms: u64::try_from(updated)?,
            version: u64::try_from(version)?,
            status: ResearchRequestStatus::parse(&state).map_err(|error| anyhow!(error))?,
        })
    })
    .collect()
}

fn transition_request(
    conn: &Connection,
    request_id: &str,
    desired: ResearchRequestStatus,
    now_ms: u64,
    actor: &str,
    event_details: Option<serde_json::Value>,
) -> Result<bool> {
    if desired == ResearchRequestStatus::Pending {
        return Err(anyhow!(
            "research requests cannot transition back to pending"
        ));
    }
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let Some(current) = load_request(&tx, request_id)? else {
        tx.commit()?;
        return Ok(false);
    };
    if current.status != ResearchRequestStatus::Pending {
        tx.commit()?;
        return Ok(false);
    }
    if now_ms < current.requested_at_ms {
        return Err(anyhow!(
            "research request decision time precedes its creation"
        ));
    }

    let (next, event_type, successful) = if now_ms >= current.expires_at_ms {
        (ResearchRequestStatus::Expired, "request_expired", false)
    } else {
        let event_type = match desired {
            ResearchRequestStatus::Supplied => "request_supplied",
            ResearchRequestStatus::Declined => "request_declined",
            ResearchRequestStatus::Expired => "request_expired",
            ResearchRequestStatus::Pending => unreachable!(),
        };
        (desired, event_type, true)
    };

    let changed = tx.execute(
        "UPDATE curiosity_research_requests
         SET status = ?1, updated_at_ms = ?2, version = version + 1
         WHERE id = ?3 AND status = 'pending'",
        params![next.as_str(), i64::try_from(now_ms)?, request_id],
    )?;
    if changed == 1 {
        insert_request_event(
            &tx,
            request_id,
            event_type,
            actor,
            now_ms,
            match event_details {
                Some(mut details) => {
                    details["from"] = serde_json::json!("pending");
                    details["to"] = serde_json::json!(next.as_str());
                    details["requested_transition"] = serde_json::json!(desired.as_str());
                    details
                }
                None => serde_json::json!({
                    "from": "pending",
                    "to": next.as_str(),
                    "requested_transition": desired.as_str()
                }),
            },
        )?;
    }
    tx.commit()?;
    Ok(changed == 1 && successful)
}

pub fn mark_research_request_supplied(
    conn: &Connection,
    request_id: &str,
    now_ms: u64,
) -> Result<bool> {
    transition_request(
        conn,
        request_id,
        ResearchRequestStatus::Supplied,
        now_ms,
        "user",
        None,
    )
}

pub fn decline_research_request(conn: &Connection, request_id: &str, now_ms: u64) -> Result<bool> {
    transition_request(
        conn,
        request_id,
        ResearchRequestStatus::Declined,
        now_ms,
        "user",
        None,
    )
}

/// Store a bounded response supplied by the user as untrusted, append-only request history.
///
/// The response is not parsed, promoted to evidence, or added to answerable knowledge.
pub fn submit_research_request_response(
    conn: &Connection,
    request_id: &str,
    response_text: &str,
    now_ms: u64,
) -> Result<bool> {
    let response = response_text.trim();
    if response.is_empty() {
        return Err(anyhow!("research request response cannot be empty"));
    }
    if response.len() > 8_000 || response.chars().count() > 5_000 {
        return Err(anyhow!(
            "research request response exceeds the 8000-byte/5000-character limit"
        ));
    }

    transition_request(
        conn,
        request_id,
        ResearchRequestStatus::Supplied,
        now_ms,
        "user",
        Some(serde_json::json!({
            "from": "pending",
            "to": "supplied",
            "requested_transition": "supplied",
            "response_text": response,
            "content_type": "text/plain; charset=utf-8",
            "trust_state": "untrusted"
        })),
    )
}

pub fn expire_due_research_requests(conn: &Connection, now_ms: u64) -> Result<usize> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let due_ids = {
        let mut statement = tx.prepare(
            "SELECT id FROM curiosity_research_requests
             WHERE status = 'pending' AND expires_at_ms <= ?1
             ORDER BY expires_at_ms ASC, id ASC",
        )?;
        let rows = statement.query_map([i64::try_from(now_ms)?], |row| row.get::<_, String>(0))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };

    let mut transitioned = 0usize;
    for request_id in &due_ids {
        let changed = tx.execute(
            "UPDATE curiosity_research_requests
             SET status = 'expired', updated_at_ms = ?1, version = version + 1
             WHERE id = ?2 AND status = 'pending' AND expires_at_ms <= ?1",
            params![i64::try_from(now_ms)?, request_id],
        )?;
        if changed == 1 {
            transitioned += 1;
            insert_request_event(
                &tx,
                request_id,
                "request_expired",
                "system",
                now_ms,
                serde_json::json!({ "from": "pending", "to": "expired" }),
            )?;
        }
    }
    tx.commit()?;
    Ok(transitioned)
}

pub fn list_research_request_events(
    conn: &Connection,
    request_id: &str,
) -> Result<Vec<ResearchRequestEvent>> {
    let mut statement = conn.prepare(
        "SELECT event_id, request_id, event_type, actor, occurred_at_ms, details_json
         FROM curiosity_research_request_events
         WHERE request_id = ?1
         ORDER BY occurred_at_ms ASC,
                  CASE event_type WHEN 'request_created' THEN 0 ELSE 1 END ASC,
                  event_id ASC",
    )?;
    let rows = statement.query_map([request_id], |row| {
        Ok(ResearchRequestEvent {
            event_id: row.get(0)?,
            request_id: row.get(1)?,
            event_type: row.get(2)?,
            actor: row.get(3)?,
            occurred_at_ms: u64::try_from(row.get::<_, i64>(4)?)
                .map_err(|_| rusqlite::Error::IntegralValueOutOfRange(4, -1))?,
            details_json: row.get(5)?,
        })
    })?;
    let events = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    if events.len() > MAX_REQUEST_EVENTS_PER_ROW {
        return Err(anyhow!(
            "research request has an unexpected number of audit events"
        ));
    }
    Ok(events)
}
