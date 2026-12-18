//! Executes one durable curiosity lease using only the bounded local research engine.
//!
//! No network, model, browser, shell, filesystem crawl, or memory mutation is available
//! to this worker. Results are persisted as reports, not promoted knowledge.

use super::{
    finish_curiosity_job, get_curiosity_job, lease_next_curiosity_job, CuriosityCost,
    CuriosityOutcome, PersistedJobState, PersistentCompletion,
};
use crate::research::{
    run_local_research_cancellable, LocalResearchPolicy, LocalResearchReport,
};
use anyhow::{anyhow, Result};
use rusqlite::Connection;
use serde::Serialize;
use std::time::Instant;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalResearchWorkerPolicy {
    pub lease_duration_ms: u64,
    pub research: LocalResearchPolicy,
}

impl Default for LocalResearchWorkerPolicy {
    fn default() -> Self {
        Self {
            lease_duration_ms: 60_000,
            research: LocalResearchPolicy {
                max_query_terms: 8,
                max_records: 3,
                max_evidence_per_record: 1,
                max_record_chars: 800,
                max_excerpt_chars: 400,
            },
        }
    }
}

impl LocalResearchWorkerPolicy {
    pub fn validate(&self) -> Result<()> {
        if !(1..=300_000).contains(&self.lease_duration_ms) {
            return Err(anyhow!("local research lease must be between 1 and 300000 ms"));
        }
        self.research.validate()?;
        if self.research.max_query_terms > 8
            || self.research.max_records > 3
            || self.research.max_evidence_per_record > 1
            || self.research.max_record_chars > 800
            || self.research.max_excerpt_chars > 400
        {
            return Err(anyhow!(
                "worker research limits exceed the bounded local worker profile"
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LocalResearchJobReport {
    pub job_id: String,
    pub outcome: String,
    pub completion_state: String,
    pub completion: PersistentCompletion,
    pub research: LocalResearchReport,
    /// Local retrieval is never directly eligible to create or update knowledge.
    pub commit_eligible: bool,
}

/// Lease and execute at most one queued job from an active persisted session.
///
/// Cancellation is checked between each FTS query and each knowledge-record evidence
/// batch. The lease token is required to persist completion, preventing stale workers
/// from overwriting a recovered or cancelled job.
pub fn run_next_local_research_job(
    conn: &Connection,
    session_id: &str,
    now_ms: u64,
    policy: &LocalResearchWorkerPolicy,
) -> Result<Option<LocalResearchJobReport>> {
    policy.validate()?;
    let Some(job) = lease_next_curiosity_job(
        conn,
        session_id,
        now_ms,
        policy.lease_duration_ms,
    )? else {
        return Ok(None);
    };
    let lease_token = job
        .lease_token
        .as_deref()
        .ok_or_else(|| anyhow!("leased curiosity job has no lease token"))?;
    let started = Instant::now();

    let research_result = run_local_research_cancellable(
        conn,
        &job.candidate.question,
        &policy.research,
        || {
            let current = get_curiosity_job(conn, &job.id)?;
            Ok(current.is_none_or(|current| {
                current.state != PersistedJobState::Running || current.cancel_requested
            }))
        },
    );

    let elapsed_ms = u64::try_from(started.elapsed().as_millis())
        .unwrap_or(u64::MAX)
        .max(1);
    let completed_at_ms = now_ms.saturating_add(elapsed_ms);

    let research = match research_result {
        Ok(report) => report,
        Err(error) => {
            let actual_cost = CuriosityCost {
                compute_units: 0,
                wall_time_ms: elapsed_ms,
                model_calls: 0,
                evidence_items: 0,
            };
            let result_json = serde_json::json!({
                "schema": "primus.local-research.v1",
                "commit_eligible": false,
                "error_code": "local_research_failed"
            })
            .to_string();
            finish_curiosity_job(
                conn,
                &job.id,
                lease_token,
                CuriosityOutcome::Failed,
                actual_cost,
                Some(&result_json),
                completed_at_ms,
            )?;
            return Err(error.context("bounded local curiosity research failed"));
        }
    };

    let evidence_items = research
        .records
        .iter()
        .map(|record| record.evidence.len())
        .sum::<usize>();
    let actual_cost = CuriosityCost {
        compute_units: u64::try_from(research.queries_executed).unwrap_or(u64::MAX),
        wall_time_ms: elapsed_ms,
        model_calls: 0,
        evidence_items: u32::try_from(evidence_items).unwrap_or(u32::MAX),
    };
    let outcome = if research.cancelled || research.records.is_empty() {
        CuriosityOutcome::NoProgress
    } else {
        CuriosityOutcome::UsefulResult
    };
    let outcome_label = format!("{outcome:?}");
    let result_json = serde_json::json!({
        "schema": "primus.local-research.v1",
        "commit_eligible": false,
        "report": research
    })
    .to_string();
    if result_json.len() > 65_536 {
        let failed = serde_json::json!({
            "schema": "primus.local-research.v1",
            "commit_eligible": false,
            "error_code": "result_size_limit"
        })
        .to_string();
        finish_curiosity_job(
            conn,
            &job.id,
            lease_token,
            CuriosityOutcome::Failed,
            actual_cost,
            Some(&failed),
            completed_at_ms,
        )?;
        return Err(anyhow!("bounded local research report exceeded persistence limit"));
    }

    let completion = finish_curiosity_job(
        conn,
        &job.id,
        lease_token,
        outcome,
        actual_cost,
        Some(&result_json),
        completed_at_ms,
    )?;
    Ok(Some(LocalResearchJobReport {
        job_id: job.id,
        outcome: outcome_label,
        completion_state: completion.state.as_str().to_owned(),
        completion,
        research,
        commit_eligible: false,
    }))
}

#[cfg(test)]
mod tests {
    include!("research_worker_tests.rs");
}
