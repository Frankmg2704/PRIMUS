    use super::*;
    use crate::{
        add_record, open_database,
        curiosity::{
            CandidateOrigin, CuriosityCandidate, CuriosityCost, PersistedCuriosityJob,
            PersistedJobState,
        },
        reflection::{ReflectionProposal, ReflectionProposalKind},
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

    #[test]
    fn propagates_reflection_truncation_to_generation_report() {
        let temp = tempdir().unwrap();
        let conn = open_database(temp.path().join("reflection-truncated.db")).unwrap();
        let report = generate_curiosity_questions(
            &conn,
            &ReflectionReport {
                records_inspected: 10,
                proposals: vec![],
                truncated: true,
            },
            &[],
            &QuestionGenerationPolicy::default(),
            500,
        )
        .unwrap();
        assert!(report.truncated);
    }

    #[test]
    fn bounded_failure_scan_prefers_newest_jobs_even_when_input_is_oldest_first() {
        let temp = tempdir().unwrap();
        let conn = open_database(temp.path().join("failure-newest-first.db")).unwrap();
        let mut old_one = failed_job("old-1", "old-group", PersistedJobState::Failed);
        old_one.updated_at_ms = 100;
        let mut old_two = failed_job("old-2", "old-group", PersistedJobState::Failed);
        old_two.updated_at_ms = 120;
        let mut recent_one = failed_job("recent-1", "recent-group", PersistedJobState::Failed);
        recent_one.updated_at_ms = 450;
        let mut recent_two = failed_job("recent-2", "recent-group", PersistedJobState::Failed);
        recent_two.updated_at_ms = 460;

        let report = generate_curiosity_questions(
            &conn,
            &ReflectionReport {
                records_inspected: 0,
                proposals: vec![],
                truncated: false,
            },
            &[old_one, old_two, recent_one, recent_two],
            &QuestionGenerationPolicy {
                max_failure_jobs: 2,
                failure_lookback_ms: 100,
                ..QuestionGenerationPolicy::default()
            },
            500,
        )
        .unwrap();
        assert_eq!(report.failure_jobs_inspected, 2);
        assert_eq!(report.candidates.len(), 1);
        assert!(report.candidates[0].dedupe_key.starts_with("recurring-failure:"));
        assert!(report.candidates[0].question.contains("2 fallos registrados"));
    }
