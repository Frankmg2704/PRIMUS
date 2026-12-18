//! Host-triggered orchestration for one bounded local curiosity cycle.
//!
//! The cycle performs reflection, deterministic question generation, idempotent
//! persistence, and at most one local worker execution. It never starts a loop.

use super::{
    enqueue_curiosity_job, generate_curiosity_questions, get_curiosity_session,
    list_recent_curiosity_jobs, run_next_local_research_job, LocalResearchJobReport,
    LocalResearchWorkerPolicy, PersistedSessionState, PersistentEnqueueStatus,
    QuestionGenerationPolicy, QuestionGenerationReport,
};
use crate::reflection::{propose_reflections, ReflectionPolicy, ReflectionReport};
use anyhow::{anyhow, Result};
use rusqlite::Connection;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuriosityCyclePolicy {
    pub reflection: ReflectionPolicy,
    pub questions: QuestionGenerationPolicy,
    pub worker: LocalResearchWorkerPolicy,
    pub max_recent_jobs: usize,
}

impl Default for CuriosityCyclePolicy {
    fn default() -> Self {
        let mut questions = QuestionGenerationPolicy::default();
        // The local worker performs no model inference.
        questions.estimated_cost.model_calls = 0;
        Self {
            reflection: ReflectionPolicy::default(),
            questions,
            worker: LocalResearchWorkerPolicy::default(),
            max_recent_jobs: 500,
        }
    }
}

impl CuriosityCyclePolicy {
    pub fn validate(&self) -> Result<()> {
        self.reflection.validate().map_err(anyhow::Error::msg)?;
        self.questions.validate().map_err(anyhow::Error::msg)?;
        self.worker.validate()?;
        if !(1..=1_000).contains(&self.max_recent_jobs) {
            return Err(anyhow!(
                "curiosity cycle recent-job limit must be between 1 and 1000"
            ));
        }
        if self.max_recent_jobs < self.questions.max_failure_jobs {
            return Err(anyhow!(
                "recent-job window must cover the configured failure scan limit"
            ));
        }
        if self.questions.estimated_cost.model_calls != 0 {
            return Err(anyhow!(
                "local-only curiosity cycles must estimate zero model calls"
            ));
        }
        let minimum_compute = u64::try_from(self.worker.research.max_query_terms)?;
        let minimum_evidence = self
            .worker
            .research
            .max_records
            .checked_mul(self.worker.research.max_evidence_per_record)
            .ok_or_else(|| anyhow!("worker evidence limit overflow"))?;
        if self.questions.estimated_cost.compute_units < minimum_compute
            || usize::try_from(self.questions.estimated_cost.evidence_items)?
                < minimum_evidence
            || self.questions.estimated_cost.wall_time_ms > self.worker.lease_duration_ms
        {
            return Err(anyhow!(
                "question estimates must cover the configured local worker bounds and lease"
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CuriosityCycleReport {
    pub session_id: String,
    pub reflection: ReflectionReport,
    pub questions: QuestionGenerationReport,
    pub enqueued: usize,
    pub idempotent: usize,
    pub rejected: usize,
    /// At most one queued job is executed per explicit cycle call.
    pub worker: Option<LocalResearchJobReport>,
}

/// Runs one explicit curiosity cycle for an already-created active session.
///
/// The caller controls when this function is invoked. It does not create sessions,
/// poll in the background, retry interrupted jobs, access external sources, or
/// promote research reports into knowledge.
pub fn run_local_curiosity_cycle(
    conn: &Connection,
    session_id: &str,
    now_ms: u64,
    policy: &CuriosityCyclePolicy,
) -> Result<CuriosityCycleReport> {
    policy.validate()?;
    let session = get_curiosity_session(conn, session_id)?
        .ok_or_else(|| anyhow!("curiosity session does not exist"))?;
    if session.state != PersistedSessionState::Active {
        return Err(anyhow!("curiosity cycle requires an active session"));
    }
    if session.max_depth < 1 {
        return Err(anyhow!(
            "curiosity cycle requires a session depth limit of at least one"
        ));
    }

    let now_unix_seconds = i64::try_from(now_ms / 1_000)?;
    let reflection = propose_reflections(conn, &policy.reflection, now_unix_seconds)?;
    let recent_jobs =
        list_recent_curiosity_jobs(conn, session_id, policy.max_recent_jobs)?;
    let questions = generate_curiosity_questions(
        conn,
        &reflection,
        &recent_jobs,
        &policy.questions,
        now_ms,
    )?;

    let mut enqueued = 0;
    let mut idempotent = 0;
    let mut rejected = 0;
    for candidate in questions.candidates.iter().cloned() {
        // Candidate IDs are deterministic across repeated snapshots and therefore
        // serve as stable per-session idempotency keys.
        let result = enqueue_curiosity_job(
            conn,
            session_id,
            &candidate.id,
            candidate,
            now_ms,
        )?;
        match result.status {
            PersistentEnqueueStatus::Created => enqueued += 1,
            PersistentEnqueueStatus::ExistingIdempotencyKey
            | PersistentEnqueueStatus::Duplicate => idempotent += 1,
            PersistentEnqueueStatus::Cooldown
            | PersistentEnqueueStatus::BelowThreshold
            | PersistentEnqueueStatus::QueueFull
            | PersistentEnqueueStatus::Expired
            | PersistentEnqueueStatus::Unaffordable => rejected += 1,
        }
    }

    let worker = run_next_local_research_job(conn, session_id, now_ms, &policy.worker)?;
    Ok(CuriosityCycleReport {
        session_id: session_id.to_owned(),
        reflection,
        questions,
        enqueued,
        idempotent,
        rejected,
        worker,
    })
}

#[cfg(test)]
mod tests {
    include!("cycle_tests.rs");
}
