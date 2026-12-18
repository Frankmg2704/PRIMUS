//! Deterministic generation of bounded curiosity questions from review signals.
//!
//! This module converts read-only reflection proposals and repeated persisted job
//! failures into scheduler candidates. It does not call a model, perform research,
//! or modify memory. Candidate text derived from memory remains untrusted input.

use super::{
    CandidateOrigin, CuriosityCandidate, CuriosityCost, PersistedCuriosityJob, PersistedJobState,
};
use crate::{
    get_record,
    reflection::{ReflectionProposalKind, ReflectionReport},
};
use anyhow::Result;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestionGenerationPolicy {
    pub max_candidates: usize,
    pub minimum_recurring_failures: usize,
    pub max_failure_jobs: usize,
    pub failure_lookback_ms: u64,
    pub candidate_ttl_ms: u64,
    pub estimated_cost: CuriosityCost,
}

impl Default for QuestionGenerationPolicy {
    fn default() -> Self {
        Self {
            max_candidates: 50,
            minimum_recurring_failures: 2,
            max_failure_jobs: 500,
            failure_lookback_ms: 30 * 24 * 60 * 60 * 1_000,
            candidate_ttl_ms: 7 * 24 * 60 * 60 * 1_000,
            estimated_cost: CuriosityCost {
                compute_units: 10,
                wall_time_ms: 30_000,
                model_calls: 1,
                evidence_items: 3,
            },
        }
    }
}

impl QuestionGenerationPolicy {
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=500).contains(&self.max_candidates) {
            return Err("question candidate limit must be between 1 and 500".into());
        }
        if !(2..=10).contains(&self.minimum_recurring_failures) {
            return Err("recurring failure threshold must be between 2 and 10".into());
        }
        if !(1..=1_000).contains(&self.max_failure_jobs) {
            return Err("failure job scan limit must be between 1 and 1000".into());
        }
        if self.failure_lookback_ms == 0 || self.failure_lookback_ms > 365 * 24 * 60 * 60 * 1_000 {
            return Err("failure lookback must be between 1 ms and 365 days".into());
        }
        if self.candidate_ttl_ms == 0 || self.candidate_ttl_ms > 30 * 24 * 60 * 60 * 1_000 {
            return Err("candidate lifetime must be between 1 ms and 30 days".into());
        }
        if self.estimated_cost.wall_time_ms == 0 {
            return Err("estimated investigation wall time must be positive".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuestionGenerationReport {
    pub candidates: Vec<CuriosityCandidate>,
    pub reflection_proposals_seen: usize,
    pub recurring_failure_groups_seen: usize,
    pub failure_jobs_inspected: usize,
    pub skipped_non_actionable: usize,
    pub skipped_missing_subjects: usize,
    pub truncated: bool,
}

/// Generates scheduler-ready questions from a bounded reflection snapshot and
/// caller-supplied persisted jobs (normally one bounded curiosity-session history).
///
/// Only jobs in the explicit `failed` state count as failures. Cancelled,
/// interrupted, expired, and no-progress jobs are not treated as recurring failures.
pub fn generate_curiosity_questions(
    conn: &rusqlite::Connection,
    reflection: &ReflectionReport,
    recent_jobs: &[PersistedCuriosityJob],
    policy: &QuestionGenerationPolicy,
    now_ms: u64,
) -> Result<QuestionGenerationReport> {
    policy.validate().map_err(anyhow::Error::msg)?;
    let deadline_ms = now_ms
        .checked_add(policy.candidate_ttl_ms)
        .ok_or_else(|| anyhow::anyhow!("candidate deadline overflow"))?;
    let mut report = QuestionGenerationReport {
        reflection_proposals_seen: reflection.proposals.len(),
        truncated: reflection.truncated,
        ..QuestionGenerationReport::default()
    };
    let mut candidates = BTreeMap::<String, CuriosityCandidate>::new();

    for proposal in &reflection.proposals {
        let Some((origin, template, relevance, uncertainty, progress, success, priority)) =
            proposal_template(proposal.kind)
        else {
            report.skipped_non_actionable += 1;
            continue;
        };
        let Some(subject_id) = proposal.subject_ids.first() else {
            report.skipped_non_actionable += 1;
            continue;
        };
        let Some(record) = get_record(conn, subject_id)? else {
            report.skipped_missing_subjects += 1;
            continue;
        };
        if record.lifecycle_state != crate::MemoryLifecycle::Active
            || record.support_state == crate::ClaimSupport::Refuted
        {
            report.skipped_non_actionable += 1;
            continue;
        }
        let subject = truncate_chars(record.text.trim(), 600);
        let question = template.replace("{subject}", &subject);
        let key = format!(
            "reflection:{}:{}",
            proposal.kind.as_str(),
            stable_hash(&proposal.key)
        );
        let candidate = make_candidate(
            &key,
            &question,
            origin,
            relevance,
            uncertainty,
            progress,
            success,
            priority,
            now_ms,
            deadline_ms,
            policy.estimated_cost,
        );
        candidates.entry(key).or_insert(candidate);
    }

    // The persistence query returns jobs oldest-first. Sort newest-first before
    // applying the scan limit so a large history cannot hide recent failures.
    let mut ordered_jobs = recent_jobs.iter().collect::<Vec<_>>();
    ordered_jobs.sort_by(|left, right| {
        right
            .updated_at_ms
            .cmp(&left.updated_at_ms)
            .then_with(|| right.id.cmp(&left.id))
    });
    report.failure_jobs_inspected = ordered_jobs.len().min(policy.max_failure_jobs);
    if ordered_jobs.len() > policy.max_failure_jobs {
        report.truncated = true;
    }
    let oldest_failure_ms = now_ms.saturating_sub(policy.failure_lookback_ms);
    let mut seen_failure_ids = std::collections::HashSet::new();
    let mut failure_groups = BTreeMap::<String, Vec<&PersistedCuriosityJob>>::new();
    for job in ordered_jobs.into_iter().take(policy.max_failure_jobs) {
        if job.state == PersistedJobState::Failed
            && job.updated_at_ms >= oldest_failure_ms
            && job.updated_at_ms <= now_ms
            && seen_failure_ids.insert(job.id.as_str())
        {
            failure_groups
                .entry(job.candidate.dedupe_key.clone())
                .or_default()
                .push(job);
        }
    }
    report.recurring_failure_groups_seen = failure_groups.len();

    for (original_key, mut jobs) in failure_groups {
        if jobs.len() < policy.minimum_recurring_failures {
            continue;
        }
        jobs.sort_by(|left, right| {
            left.created_at_ms
                .cmp(&right.created_at_ms)
                .then_with(|| left.id.cmp(&right.id))
        });
        let Some(latest) = jobs.last() else { continue };
        let source_question = truncate_chars(latest.candidate.question.trim(), 700);
        let question = format!(
            "¿Qué factor común explica los {} fallos registrados al investigar esta tarea: «{}»? Compara los resultados y códigos de error disponibles; no supongas una causa sin evidencia.",
            jobs.len(),
            source_question
        );
        let fingerprint = stable_hash(&original_key);
        let key = format!("recurring-failure:{fingerprint}");
        let candidate = make_candidate(
            &key,
            &question,
            CandidateOrigin::RecurringFailure,
            0.85,
            0.95,
            0.80,
            0.60,
            2,
            now_ms,
            deadline_ms,
            policy.estimated_cost,
        );
        candidates.entry(key).or_insert(candidate);
    }

    let mut values = candidates.into_values().collect::<Vec<_>>();
    values.sort_by(|left, right| {
        right
            .user_priority
            .cmp(&left.user_priority)
            .then_with(|| left.dedupe_key.cmp(&right.dedupe_key))
    });
    if values.len() > policy.max_candidates {
        values.truncate(policy.max_candidates);
        report.truncated = true;
    }
    report.candidates = values;
    Ok(report)
}

fn proposal_template(
    kind: ReflectionProposalKind,
) -> Option<(CandidateOrigin, &'static str, f64, f64, f64, f64, u8)> {
    match kind {
        ReflectionProposalKind::EvidenceGap => Some((
            CandidateOrigin::BlockingUnknown,
            "¿Qué evidencia independiente y curada respalda o refuta esta afirmación: «{subject}»?",
            0.85, 0.90, 0.80, 0.65, 3,
        )),
        ReflectionProposalKind::ContestedClaim => Some((
            CandidateOrigin::Contradiction,
            "¿Qué evidencia verificable permite resolver —o delimitar— el conflicto sobre esta afirmación: «{subject}»?",
            0.95, 0.95, 0.90, 0.60, 5,
        )),
        ReflectionProposalKind::AgedEvidenceReview => Some((
            CandidateOrigin::StaleClaim,
            "¿Sigue vigente esta afirmación y qué evidencia reciente permite comprobarlo: «{subject}»?",
            0.75, 0.80, 0.70, 0.70, 2,
        )),
        ReflectionProposalKind::ProcedureValidation => Some((
            CandidateOrigin::ProcedureUncertainty,
            "¿En qué condiciones es aplicable este procedimiento, cuáles son sus límites y cómo puede validarse sin causar efectos no deseados: «{subject}»?",
            0.85, 0.90, 0.85, 0.60, 3,
        )),
        ReflectionProposalKind::ExactDuplicate => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn make_candidate(
    key: &str,
    question: &str,
    origin: CandidateOrigin,
    relevance: f64,
    uncertainty: f64,
    progress: f64,
    success: f64,
    user_priority: u8,
    now_ms: u64,
    deadline_ms: u64,
    estimated_cost: CuriosityCost,
) -> CuriosityCandidate {
    let fingerprint = stable_hash(key);
    CuriosityCandidate {
        id: format!("qgen-{fingerprint}"),
        dedupe_key: key.to_owned(),
        question: question.to_owned(),
        origin,
        relevance,
        uncertainty,
        expected_learning_progress: progress,
        success_probability: success,
        risk: 0.10,
        interruption_cost: 0.10,
        user_priority,
        depth: 1,
        created_at_ms: now_ms,
        deadline_ms,
        estimated_cost,
    }
}

fn stable_hash(value: &str) -> String {
    // Fixed FNV-1a variant: deterministic across processes and Rust versions.
    let mut hash = 0xcbf29ce484222325u64;
    for byte in value.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn truncate_chars(value: &str, maximum: usize) -> String {
    let mut output = value.chars().take(maximum).collect::<String>();
    if value.chars().count() > maximum {
        output.push_str("…");
    }
    output
}

#[cfg(test)]
mod tests {
    include!("question_generation_tests.rs");
}
