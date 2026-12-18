use super::*;

#[test]
fn one_cycle_generates_enqueues_and_executes_at_most_one_local_job() {
    use crate::{add_record, open_database};
    use crate::curiosity::{
        create_curiosity_session, get_curiosity_job, list_curiosity_jobs, CuriosityBudget,
        CuriosityCost, CuriosityPolicy, CuriositySessionConfig, PersistedJobState,
    };
    use std::time::{SystemTime, UNIX_EPOCH};
    use tempfile::tempdir;

    let directory = tempdir().unwrap();
    let conn = open_database(directory.path().join("curiosity-cycle.db")).unwrap();
    let now_ms = u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap();

    let scheduler_policy = CuriosityPolicy {
        minimum_score: -1.0,
        cooldown_ms: 0,
        max_queue: 10,
        max_jobs_per_session: 10,
        max_depth: 2,
    };
    create_curiosity_session(
        &conn,
        &CuriositySessionConfig {
            id: "cycle-session".to_owned(),
            created_at_ms: now_ms,
            budget: CuriosityBudget::new(CuriosityCost {
                compute_units: 100,
                wall_time_ms: 120_000,
                model_calls: 0,
                evidence_items: 30,
            }),
            policy: scheduler_policy,
            policy_version: 1,
            max_queue: 10,
            max_jobs: 10,
            max_depth: 2,
        },
    )
    .unwrap();

    let first = add_record(
        &conn,
        "fact",
        "PRIMUS stores conversation history in a local SQLite database.",
        "provisional",
        "test:cycle-first",
        None,
    )
    .unwrap();
    let second = add_record(
        &conn,
        "fact",
        "PRIMUS retrieves stored episodes with bounded FTS5 lexical search.",
        "provisional",
        "test:cycle-second",
        None,
    )
    .unwrap();
    let knowledge_before: i64 = conn
        .query_row("SELECT COUNT(*) FROM knowledge", [], |row| row.get(0))
        .unwrap();
    let evidence_before: i64 = conn
        .query_row("SELECT COUNT(*) FROM evidence", [], |row| row.get(0))
        .unwrap();
    let audit_before: i64 = conn
        .query_row("SELECT COUNT(*) FROM audit_events", [], |row| row.get(0))
        .unwrap();

    let policy = CuriosityCyclePolicy::default();
    let first_cycle =
        run_local_curiosity_cycle(&conn, "cycle-session", now_ms, &policy).unwrap();
    assert_eq!(first_cycle.reflection.proposals.len(), 2);
    assert_eq!(first_cycle.questions.candidates.len(), 2);
    assert_eq!(first_cycle.enqueued, 2);
    assert_eq!(first_cycle.idempotent, 0);
    let first_execution = first_cycle.worker.unwrap();
    assert_eq!(first_execution.completion_state, "completed");
    assert!(!first_execution.commit_eligible);

    let jobs = list_curiosity_jobs(&conn, "cycle-session").unwrap();
    assert_eq!(jobs.len(), 2);
    assert_eq!(
        jobs.iter()
            .filter(|job| job.state == PersistedJobState::Completed)
            .count(),
        1
    );
    assert_eq!(
        jobs.iter()
            .filter(|job| job.state == PersistedJobState::Queued)
            .count(),
        1
    );

    let second_cycle =
        run_local_curiosity_cycle(&conn, "cycle-session", now_ms + 10, &policy).unwrap();
    assert_eq!(second_cycle.enqueued, 0);
    assert_eq!(second_cycle.idempotent, 2);
    assert!(second_cycle.worker.is_some());

    let third_cycle =
        run_local_curiosity_cycle(&conn, "cycle-session", now_ms + 20, &policy).unwrap();
    assert_eq!(third_cycle.enqueued, 0);
    assert_eq!(third_cycle.idempotent, 2);
    assert!(third_cycle.worker.is_none());

    let knowledge_after: i64 = conn
        .query_row("SELECT COUNT(*) FROM knowledge", [], |row| row.get(0))
        .unwrap();
    let evidence_after: i64 = conn
        .query_row("SELECT COUNT(*) FROM evidence", [], |row| row.get(0))
        .unwrap();
    let audit_after: i64 = conn
        .query_row("SELECT COUNT(*) FROM audit_events", [], |row| row.get(0))
        .unwrap();
    assert_eq!(knowledge_before, knowledge_after);
    assert_eq!(evidence_before, evidence_after);
    assert_eq!(audit_before, audit_after);

    for job in list_curiosity_jobs(&conn, "cycle-session").unwrap() {
        let persisted = get_curiosity_job(&conn, &job.id).unwrap().unwrap();
        assert_eq!(persisted.state, PersistedJobState::Completed);
        let result: serde_json::Value =
            serde_json::from_str(persisted.result_json.as_deref().unwrap()).unwrap();
        assert!(!result["commit_eligible"].as_bool().unwrap());
    }
    assert_ne!(first.id, second.id);
}

#[test]
fn cycle_requires_an_active_session_and_a_model_free_worker_estimate() {
    use crate::open_database;
    use crate::curiosity::{
        create_curiosity_session, pause_curiosity_session, CuriosityBudget, CuriosityCost,
        CuriosityPolicy, CuriositySessionConfig,
    };
    use tempfile::tempdir;

    let directory = tempdir().unwrap();
    let conn = open_database(directory.path().join("curiosity-cycle-policy.db")).unwrap();
    let scheduler_policy = CuriosityPolicy {
        minimum_score: 0.0,
        cooldown_ms: 0,
        max_queue: 2,
        max_jobs_per_session: 2,
        max_depth: 1,
    };
    create_curiosity_session(
        &conn,
        &CuriositySessionConfig {
            id: "paused-cycle".to_owned(),
            created_at_ms: 10,
            budget: CuriosityBudget::new(CuriosityCost {
                compute_units: 100,
                wall_time_ms: 60_000,
                model_calls: 0,
                evidence_items: 10,
            }),
            policy: scheduler_policy,
            policy_version: 1,
            max_queue: 2,
            max_jobs: 2,
            max_depth: 1,
        },
    )
    .unwrap();
    assert!(pause_curiosity_session(&conn, "paused-cycle", 11).unwrap());
    assert!(run_local_curiosity_cycle(
        &conn,
        "paused-cycle",
        12,
        &CuriosityCyclePolicy::default()
    )
    .is_err());

    let defaults = CuriosityCyclePolicy::default();
    let mut invalid_questions = defaults.questions.clone();
    invalid_questions.estimated_cost.model_calls = 1;
    let invalid = CuriosityCyclePolicy {
        questions: invalid_questions,
        ..defaults.clone()
    };
    assert!(invalid.validate().is_err());

    let mut under_budgeted_questions = defaults.questions.clone();
    under_budgeted_questions.estimated_cost.compute_units = 1;
    let under_budgeted = CuriosityCyclePolicy {
        questions: under_budgeted_questions,
        ..defaults.clone()
    };
    assert!(under_budgeted.validate().is_err());

    let short_history = CuriosityCyclePolicy {
        max_recent_jobs: 10,
        ..defaults.clone()
    };
    assert!(short_history.validate().is_err());

    let short_lease = CuriosityCyclePolicy {
        worker: LocalResearchWorkerPolicy {
            lease_duration_ms: 1_000,
            ..defaults.worker.clone()
        },
        ..defaults
    };
    assert!(short_lease.validate().is_err());
}


#[test]
fn recent_job_history_is_newest_first_and_hard_bounded() {
    use crate::open_database;
    use crate::curiosity::{
        create_curiosity_session, enqueue_curiosity_job, list_recent_curiosity_jobs,
        CandidateOrigin, CuriosityBudget, CuriosityCandidate, CuriosityCost, CuriosityPolicy,
        CuriositySessionConfig,
    };
    use tempfile::tempdir;

    let directory = tempdir().unwrap();
    let conn = open_database(directory.path().join("recent-curiosity-jobs.db")).unwrap();
    let scheduler_policy = CuriosityPolicy {
        minimum_score: -1.0,
        cooldown_ms: 0,
        max_queue: 10,
        max_jobs_per_session: 10,
        max_depth: 1,
    };
    create_curiosity_session(
        &conn,
        &CuriositySessionConfig {
            id: "recent-session".to_owned(),
            created_at_ms: 10,
            budget: CuriosityBudget::new(CuriosityCost {
                compute_units: 100,
                wall_time_ms: 60_000,
                model_calls: 0,
                evidence_items: 10,
            }),
            policy: scheduler_policy,
            policy_version: 1,
            max_queue: 10,
            max_jobs: 10,
            max_depth: 1,
        },
    )
    .unwrap();

    for index in 0..3 {
        let now_ms = 20 + index;
        let candidate = CuriosityCandidate {
            id: format!("recent-candidate-{index}"),
            dedupe_key: format!("recent-key-{index}"),
            question: format!("Find local SQLite evidence for item {index}."),
            origin: CandidateOrigin::BlockingUnknown,
            relevance: 0.9,
            uncertainty: 0.9,
            expected_learning_progress: 0.9,
            success_probability: 0.9,
            risk: 0.1,
            interruption_cost: 0.1,
            user_priority: 2,
            depth: 1,
            created_at_ms: now_ms,
            deadline_ms: 10_000,
            estimated_cost: CuriosityCost {
                compute_units: 10,
                wall_time_ms: 30_000,
                model_calls: 0,
                evidence_items: 3,
            },
        };
        enqueue_curiosity_job(
            &conn,
            "recent-session",
            &format!("recent-idem-{index}"),
            candidate,
            now_ms,
        )
        .unwrap();
    }

    let recent = list_recent_curiosity_jobs(&conn, "recent-session", 2).unwrap();
    assert_eq!(recent.len(), 2);
    assert_eq!(recent[0].candidate.id, "recent-candidate-2");
    assert_eq!(recent[1].candidate.id, "recent-candidate-1");
    assert!(list_recent_curiosity_jobs(&conn, "recent-session", 0).is_err());
    assert!(list_recent_curiosity_jobs(&conn, "recent-session", 1_001).is_err());
}
