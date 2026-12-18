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

    let failure_scan = recent_jobs.iter().take(policy.max_failure_jobs);
    report.failure_jobs_inspected = recent_jobs.len().min(policy.max_failure_jobs);
    if recent_jobs.len() > policy.max_failure_jobs {
        report.truncated = true;
    }
    let oldest_failure_ms = now_ms.saturating_sub(policy.failure_lookback_ms);
    let mut seen_failure_ids = std::collections::HashSet::new();
    let mut failure_groups = BTreeMap::<String, Vec<&PersistedCuriosityJob>>::new();
    for job in failure_scan {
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
    use super::*;
    use crate::{
        add_record, open_database, reflection::ReflectionProposalKind, CandidateOrigin,
        CuriosityCandidate, CuriosityCost, PersistedCuriosityJob, PersistedJobState,
    };
    use tempfile::tempdir;

    fn proposal(kind: ReflectionProposalKind, id: &str) -> crate::reflection::ReflectionProposal {
        ReflectionProposal {
            key: format!("{}:{id}", kind.as_str()),
            kind,
            subject_ids: vec![id.to_owned()],
            evidence_ids: Vec::new(),
            priority: 4,
            confidence: 0.8,
            rationale: "test proposal".into(),
        }
    }

    fn failed_job(id: &str, dedupe: &str, state: PersistedJobState) -> PersistedCuriosityJob {
        let candidate = CuriosityCandidate {
            id: format!("candidate-{id}"),
            dedupe_key: dedupe.into(),
            question: "Inspect why the local task failed".into(),
            origin: CandidateOrigin::BlockingUnknown,
            relevance: 0.8,
            uncertainty: 0.8,
            expected_learning_progress: 0.8,
            success_probability: 0.8,
            risk: 0.1,
            interruption_cost: 0.1,
            user_priority: 1,
            depth: 1,
            created_at_ms: 100,
            deadline_ms: 10_000,
            estimated_cost: CuriosityCost {
                compute_units: 1,
                wall_time_ms: 100,
                model_calls: 1,
                evidence_items: 1,
            },
        };
        PersistedCuriosityJob {
            id: id.into(),
            session_id: "session-test".into(),
            parent_job_id: None,
            idempotency_key: format!("idem-{id}"),
            candidate,
            score: 0.5,
            state,
            estimated_cost: CuriosityCost {
                compute_units: 1,
                wall_time_ms: 100,
                model_calls: 1,
                evidence_items: 1,
            },
            actual_cost: None,
            created_at_ms: 100,
            updated_at_ms: 200,
            deadline_ms: 10_000,
            lease_token: None,
            lease_expires_at_ms: None,
            cancel_requested: false,
            result_json: None,
            error_code: Some("test_failure".into()),
        }
    }

    #[test]
    fn generates_questions_for_evidence_gaps_conflicts_stale_claims_and_procedures() {
        let temp = tempdir().unwrap();
        let conn = open_database(temp.path().join("questions.db")).unwrap();
        let fact = add_record(
            &conn,
            "fact",
            "A local cache expires after thirty minutes.",
            "provisional",
            "test",
            None,
        )
        .unwrap();
        let conflict = add_record(
            &conn,
            "fact",
            "The service always stores data locally.",
            "provisional",
            "test",
            None,
        )
        .unwrap();
        let stale = add_record(
            &conn,
            "fact",
            "The endpoint uses protocol version two.",
            "provisional",
            "test",
            None,
        )
        .unwrap();
        let procedure = add_record(
            &conn,
            "procedure",
            "When condition A holds, perform steps B and C.",
            "provisional",
            "test",
            None,
        )
        .unwrap();
        let report = ReflectionReport {
            records_inspected: 4,
            proposals: vec![
                proposal(ReflectionProposalKind::EvidenceGap, &fact.id),
                proposal(ReflectionProposalKind::ContestedClaim, &conflict.id),
                proposal(ReflectionProposalKind::AgedEvidenceReview, &stale.id),
                proposal(ReflectionProposalKind::ProcedureValidation, &procedure.id),
            ],
            truncated: false,
        };
        let generated = generate_curiosity_questions(
            &conn,
            &report,
            &[],
            &QuestionGenerationPolicy::default(),
            1_000,
        )
        .unwrap();
        assert_eq!(generated.candidates.len(), 4);
        assert!(generated
            .candidates
            .iter()
            .any(|item| item.origin == CandidateOrigin::BlockingUnknown));
        assert!(generated
            .candidates
            .iter()
            .any(|item| item.origin == CandidateOrigin::Contradiction));
        assert!(generated
            .candidates
            .iter()
            .any(|item| item.origin == CandidateOrigin::StaleClaim));
        assert!(generated
            .candidates
            .iter()
            .any(|item| item.origin == CandidateOrigin::ProcedureUncertainty));
        for item in generated.candidates {
            item.validate(3).unwrap();
            assert_eq!(item.created_at_ms, 1_000);
            assert_eq!(
                item.deadline_ms,
                1_000 + QuestionGenerationPolicy::default().candidate_ttl_ms
            );
        }
    }

    #[test]
    fn recurring_failure_question_requires_multiple_explicit_failed_jobs() {
        let temp = tempdir().unwrap();
        let conn = open_database(temp.path().join("recurring.db")).unwrap();
        let jobs = vec![
            failed_job("one", "same-task", PersistedJobState::Failed),
            failed_job("two", "same-task", PersistedJobState::Failed),
            failed_job("cancelled", "other-task", PersistedJobState::Cancelled),
            failed_job("interrupted", "other-task", PersistedJobState::Interrupted),
        ];
        let generated = generate_curiosity_questions(
            &conn,
            &ReflectionReport {
                records_inspected: 0,
                proposals: vec![],
                truncated: false,
            },
            &jobs,
            &QuestionGenerationPolicy::default(),
            500,
        )
        .unwrap();
        assert_eq!(generated.candidates.len(), 1);
        assert_eq!(
            generated.candidates[0].origin,
            CandidateOrigin::RecurringFailure
        );
        assert!(generated.candidates[0]
            .question
            .contains("2 fallos registrados"));
        generated.candidates[0].validate(3).unwrap();
    }

    #[test]
    fn ignores_single_failures_and_exact_duplicate_proposals() {
        let temp = tempdir().unwrap();
        let conn = open_database(temp.path().join("ignore.db")).unwrap();
        let jobs = vec![failed_job("one", "single", PersistedJobState::Failed)];
        let duplicate = ReflectionProposal {
            key: "duplicate:one:two".into(),
            kind: ReflectionProposalKind::ExactDuplicate,
            subject_ids: vec!["missing".into()],
            evidence_ids: vec![],
            priority: 3,
            confidence: 0.9,
            rationale: "duplicate review".into(),
        };
        let generated = generate_curiosity_questions(
            &conn,
            &ReflectionReport {
                records_inspected: 0,
                proposals: vec![duplicate],
                truncated: false,
            },
            &jobs,
            &QuestionGenerationPolicy::default(),
            500,
        )
        .unwrap();
        assert!(generated.candidates.is_empty());
        assert_eq!(generated.skipped_non_actionable, 1);
    }

    #[test]
    fn candidate_generation_is_deterministic_bounded_and_does_not_mutate_memory() {
        let temp = tempdir().unwrap();
        let conn = open_database(temp.path().join("bounded.db")).unwrap();
        let record = add_record(
            &conn,
            "fact",
            "A sufficiently long candidate claim needs evidence.",
            "provisional",
            "test",
            None,
        )
        .unwrap();
        let report = ReflectionReport {
            records_inspected: 1,
            proposals: vec![proposal(ReflectionProposalKind::EvidenceGap, &record.id)],
            truncated: false,
        };
        let before: i64 = conn
            .query_row("SELECT COUNT(*) FROM audit_events", [], |row| row.get(0))
            .unwrap();
        let first = generate_curiosity_questions(
            &conn,
            &report,
            &[],
            &QuestionGenerationPolicy::default(),
            500,
        )
        .unwrap();
        let second = generate_curiosity_questions(
            &conn,
            &report,
            &[],
            &QuestionGenerationPolicy::default(),
            500,
        )
        .unwrap();
        let after: i64 = conn
            .query_row("SELECT COUNT(*) FROM audit_events", [], |row| row.get(0))
            .unwrap();
        assert_eq!(first, second);
        assert_eq!(before, after);
        assert_eq!(first.candidates.len(), 1);
    }

    #[test]
    fn recurring_failure_scan_is_bounded_deduplicated_and_limited_to_recent_failures() {
        let temp = tempdir().unwrap();
        let conn = open_database(temp.path().join("failure-bounds.db")).unwrap();
        let mut old = failed_job("old", "same", PersistedJobState::Failed);
        old.updated_at_ms = 100;
        let mut fresh = failed_job("fresh", "same", PersistedJobState::Failed);
        fresh.updated_at_ms = 450;
        let mut duplicate = fresh.clone();
        duplicate.id = fresh.id.clone();
        let generated = generate_curiosity_questions(
            &conn,
            &ReflectionReport {
                records_inspected: 0,
                proposals: vec![],
                truncated: false,
            },
            &[old, fresh, duplicate],
            &QuestionGenerationPolicy {
                failure_lookback_ms: 100,
                ..QuestionGenerationPolicy::default()
            },
            500,
        )
        .unwrap();
        assert!(
            generated.candidates.is_empty(),
            "a duplicate job ID must not count twice"
        );

        let jobs = vec![
            failed_job("fresh-1", "repeat", PersistedJobState::Failed),
            failed_job("fresh-2", "repeat", PersistedJobState::Failed),
            failed_job("fresh-3", "repeat", PersistedJobState::Failed),
        ];
        let bounded = generate_curiosity_questions(
            &conn,
            &ReflectionReport {
                records_inspected: 0,
                proposals: vec![],
                truncated: false,
            },
            &jobs,
            &QuestionGenerationPolicy {
                max_failure_jobs: 2,
                ..QuestionGenerationPolicy::default()
            },
            500,
        )
        .unwrap();
        assert_eq!(bounded.failure_jobs_inspected, 2);
        assert!(bounded.truncated);
        assert_eq!(bounded.candidates.len(), 1);
    }
}
