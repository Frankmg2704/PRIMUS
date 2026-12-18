fn test_policy() -> CuriosityPolicy {
    CuriosityPolicy {
        minimum_score: 0.0,
        cooldown_ms: 1_000,
        max_queue: 8,
        max_jobs_per_session: 4,
        max_depth: 3,
    }
}

fn test_budget() -> CuriosityBudget {
    CuriosityBudget::new(CuriosityCost {
        compute_units: 100,
        wall_time_ms: 10_000,
        model_calls: 4,
        evidence_items: 20,
    })
}

fn candidate(id: &str, key: &str) -> CuriosityCandidate {
    CuriosityCandidate {
        id: id.into(),
        dedupe_key: key.into(),
        question: format!("Investigate {key}"),
        origin: CandidateOrigin::BlockingUnknown,
        relevance: 0.9,
        uncertainty: 0.9,
        expected_learning_progress: 0.9,
        success_probability: 0.9,
        risk: 0.05,
        interruption_cost: 0.05,
        user_priority: 1,
        depth: 1,
        created_at_ms: 10,
        deadline_ms: 9_000,
        estimated_cost: CuriosityCost {
            compute_units: 10,
            wall_time_ms: 1_000,
            model_calls: 1,
            evidence_items: 2,
        },
    }
}

#[test]
fn selects_highest_expected_value_deterministically() {
    let mut scheduler = CuriosityScheduler::new(test_policy(), test_budget()).unwrap();
    let mut low = candidate("low", "low");
    low.relevance = 0.2;
    let high = candidate("high", "high");
    assert_eq!(scheduler.enqueue(low, 20).unwrap(), EnqueueDecision::Queued);
    assert_eq!(scheduler.enqueue(high, 20).unwrap(), EnqueueDecision::Queued);

    let lease = scheduler.next_job(21).unwrap();
    assert_eq!(lease.id, "high");
    assert!(scheduler.has_active_job());
    assert!(scheduler.next_job(22).is_none());
}

#[test]
fn suppresses_duplicates_and_applies_cooldown_after_completion() {
    let mut scheduler = CuriosityScheduler::new(test_policy(), test_budget()).unwrap();
    assert_eq!(
        scheduler.enqueue(candidate("job-1", "same-question"), 20).unwrap(),
        EnqueueDecision::Queued
    );
    assert_eq!(
        scheduler.enqueue(candidate("job-2", "same-question"), 20).unwrap(),
        EnqueueDecision::Duplicate
    );
    let lease = scheduler.next_job(21).unwrap();
    let result = scheduler.finish(
        &lease.id,
        CuriosityOutcome::UsefulResult,
        lease.estimated_cost,
        30,
    ).unwrap();
    assert!(result.is_eligible_for_commit());

    assert_eq!(
        scheduler.enqueue(candidate("job-3", "same-question"), 500).unwrap(),
        EnqueueDecision::Cooldown
    );
    assert_eq!(
        scheduler.enqueue(candidate("job-4", "same-question"), 1_031).unwrap(),
        EnqueueDecision::Queued
    );
}

#[test]
fn reserves_all_resource_dimensions_before_dispatch() {
    let limits = CuriosityCost {
        compute_units: 10,
        wall_time_ms: 1_000,
        model_calls: 1,
        evidence_items: 2,
    };
    let mut scheduler = CuriosityScheduler::new(
        test_policy(),
        CuriosityBudget::new(limits),
    ).unwrap();
    let mut expensive = candidate("expensive", "expensive");
    expensive.estimated_cost.compute_units = 11;
    assert_eq!(
        scheduler.enqueue(expensive, 20).unwrap(),
        EnqueueDecision::Unaffordable
    );

    let mut affordable = candidate("affordable", "affordable");
    affordable.estimated_cost = limits;
    assert_eq!(
        scheduler.enqueue(affordable, 20).unwrap(),
        EnqueueDecision::Queued
    );
    let lease = scheduler.next_job(21).unwrap();
    assert_eq!(scheduler.remaining_budget(), CuriosityCost::default());
    scheduler.finish(
        &lease.id,
        CuriosityOutcome::NoProgress,
        limits,
        22,
    ).unwrap();
    assert!(scheduler.next_job(23).is_none());
}

#[test]
fn cancellation_reaches_worker_and_blocks_immediate_retry() {
    let mut scheduler = CuriosityScheduler::new(test_policy(), test_budget()).unwrap();
    scheduler.enqueue(candidate("cancel-me", "cancel-key"), 20).unwrap();
    let lease = scheduler.next_job(21).unwrap();
    assert!(!lease.is_cancelled());
    assert!(scheduler.cancel("cancel-me", 22));
    assert!(lease.is_cancelled());
    assert!(!scheduler.has_active_job());
    assert_eq!(
        scheduler.enqueue(candidate("retry", "cancel-key"), 23).unwrap(),
        EnqueueDecision::Cooldown
    );
}

#[test]
fn pause_prevents_dispatch_but_resume_restarts_queue() {
    let mut scheduler = CuriosityScheduler::new(test_policy(), test_budget()).unwrap();
    scheduler.enqueue(candidate("paused", "paused-key"), 20).unwrap();
    scheduler.pause();
    assert!(scheduler.is_paused());
    assert!(scheduler.next_job(21).is_none());
    scheduler.resume();
    assert!(scheduler.next_job(22).is_some());
}

#[test]
fn expired_candidates_and_session_job_cap_stop_dispatch() {
    let mut policy = test_policy();
    policy.max_jobs_per_session = 1;
    let mut scheduler = CuriosityScheduler::new(policy, test_budget()).unwrap();
    let mut expired = candidate("expired", "expired");
    expired.deadline_ms = 20;
    assert_eq!(
        scheduler.enqueue(expired, 21).unwrap(),
        EnqueueDecision::Expired
    );
    scheduler.enqueue(candidate("first", "first"), 21).unwrap();
    let lease = scheduler.next_job(22).unwrap();
    scheduler.finish(
        &lease.id,
        CuriosityOutcome::UsefulResult,
        lease.estimated_cost,
        23,
    ).unwrap();
    scheduler.enqueue(candidate("second", "second"), 24).unwrap();
    assert!(scheduler.next_job(25).is_none());
}

#[test]
fn actual_usage_overrun_is_recorded_and_exhausts_budget() {
    let mut scheduler = CuriosityScheduler::new(test_policy(), test_budget()).unwrap();
    scheduler.enqueue(candidate("overrun", "overrun"), 20).unwrap();
    let lease = scheduler.next_job(21).unwrap();
    let actual = CuriosityCost {
        compute_units: 101,
        wall_time_ms: 10_001,
        model_calls: 5,
        evidence_items: 21,
    };
    let result = scheduler.finish(
        &lease.id,
        CuriosityOutcome::Failed,
        actual,
        22,
    ).unwrap();
    assert!(result.over_budget);
    assert!(!result.is_eligible_for_commit());
    assert_eq!(scheduler.remaining_budget(), CuriosityCost::default());
}


#[test]
fn mismatched_completion_does_not_drop_the_active_lease() {
    let mut scheduler = CuriosityScheduler::new(test_policy(), test_budget()).unwrap();
    scheduler.enqueue(candidate("valid-job", "valid-key"), 20).unwrap();
    let lease = scheduler.next_job(21).unwrap();
    assert!(scheduler.finish(
        "wrong-job",
        CuriosityOutcome::UsefulResult,
        lease.estimated_cost,
        22,
    ).is_err());
    assert!(scheduler.has_active_job());
    scheduler.finish(
        &lease.id,
        CuriosityOutcome::UsefulResult,
        lease.estimated_cost,
        23,
    ).unwrap();
    assert!(!scheduler.has_active_job());
}

#[test]
fn enforces_queue_capacity_and_minimum_score() {
    let mut policy = test_policy();
    policy.max_queue = 1;
    policy.minimum_score = 0.5;
    let mut scheduler = CuriosityScheduler::new(policy, test_budget()).unwrap();
    let mut weak = candidate("weak", "weak");
    weak.relevance = 0.01;
    assert_eq!(
        scheduler.enqueue(weak, 20).unwrap(),
        EnqueueDecision::BelowThreshold
    );
    scheduler.enqueue(candidate("first", "first"), 20).unwrap();
    assert_eq!(
        scheduler.enqueue(candidate("second", "second"), 20).unwrap(),
        EnqueueDecision::QueueFull
    );
}


#[test]
fn late_completion_is_not_eligible_for_knowledge_commit() {
    let mut scheduler = CuriosityScheduler::new(test_policy(), test_budget()).unwrap();
    let mut late = candidate("late", "late-key");
    late.deadline_ms = 100;
    scheduler.enqueue(late, 20).unwrap();
    let lease = scheduler.next_job(21).unwrap();
    let result = scheduler.finish(
        &lease.id,
        CuriosityOutcome::UsefulResult,
        lease.estimated_cost,
        101,
    ).unwrap();
    assert!(result.deadline_exceeded);
    assert!(!result.is_eligible_for_commit());
}

#[test]
fn rejects_invalid_scores_and_investigation_depth() {
    let mut scheduler = CuriosityScheduler::new(test_policy(), test_budget()).unwrap();
    let mut invalid = candidate("invalid", "invalid");
    invalid.risk = f64::NAN;
    assert!(scheduler.enqueue(invalid, 20).is_err());

    let mut too_deep = candidate("deep", "deep");
    too_deep.depth = 4;
    assert!(scheduler.enqueue(too_deep, 20).is_err());
}


fn persisted_session_config(id: &str) -> CuriositySessionConfig {
    CuriositySessionConfig {
        id: id.into(),
        created_at_ms: 20,
        budget: test_budget(),
        policy: test_policy(),
        policy_version: 1,
        max_queue: 8,
        max_jobs: 4,
        max_depth: 3,
    }
}

#[test]
fn persistent_jobs_enforce_idempotency_dedupe_budget_and_cooldown() {
    let temp = tempfile::tempdir().unwrap();
    let db_path = temp.path().join("curiosity.db");
    let conn = crate::open_database(&db_path).unwrap();
    create_curiosity_session(&conn, &persisted_session_config("session-persist")).unwrap();

    let first = enqueue_curiosity_job(
        &conn, "session-persist", "idem-1", candidate("persist-1", "persist-key"), 20,
    ).unwrap();
    assert_eq!(first.status, PersistentEnqueueStatus::Created);
    let job_id = first.job.as_ref().unwrap().id.clone();

    let retry = enqueue_curiosity_job(
        &conn, "session-persist", "idem-1", candidate("persist-1", "persist-key"), 21,
    ).unwrap();
    assert_eq!(retry.status, PersistentEnqueueStatus::ExistingIdempotencyKey);
    assert_eq!(retry.job.as_ref().unwrap().id, job_id);

    let duplicate = enqueue_curiosity_job(
        &conn, "session-persist", "idem-2", candidate("persist-2", "persist-key"), 22,
    ).unwrap();
    assert_eq!(duplicate.status, PersistentEnqueueStatus::Duplicate);

    let lease = lease_next_curiosity_job(&conn, "session-persist", 23, 500).unwrap().unwrap();
    assert_eq!(lease.id, job_id);
    assert_eq!(lease.state, PersistedJobState::Running);
    assert_eq!(
        get_curiosity_session(&conn, "session-persist").unwrap().unwrap().budget.used,
        lease.estimated_cost
    );

    let completed = finish_curiosity_job(
        &conn,
        &job_id,
        lease.lease_token.as_deref().unwrap(),
        CuriosityOutcome::UsefulResult,
        lease.estimated_cost,
        Some(r#"{"summary":"validated locally"}"#),
        30,
    ).unwrap();
    assert!(completed.eligible_for_commit);
    assert_eq!(completed.state, PersistedJobState::Completed);
    assert_eq!(
        get_curiosity_job(&conn, &job_id).unwrap().unwrap().state,
        PersistedJobState::Completed
    );
    let cooldown = enqueue_curiosity_job(
        &conn, "session-persist", "idem-3", candidate("persist-3", "persist-key"), 31,
    ).unwrap();
    assert_eq!(cooldown.status, PersistentEnqueueStatus::Cooldown);
}

#[test]
fn persistent_cancel_and_crash_recovery_never_auto_requeue() {
    let temp = tempfile::tempdir().unwrap();
    let db_path = temp.path().join("curiosity-recovery.db");
    let conn = crate::open_database(&db_path).unwrap();
    create_curiosity_session(&conn, &persisted_session_config("session-recovery")).unwrap();

    let queued = enqueue_curiosity_job(
        &conn, "session-recovery", "cancel-queued", candidate("queued", "queued-key"), 20,
    ).unwrap().job.unwrap();
    assert!(request_curiosity_job_cancel(&conn, &queued.id, 21).unwrap());
    assert_eq!(
        get_curiosity_job(&conn, &queued.id).unwrap().unwrap().state,
        PersistedJobState::Cancelled
    );

    let running = enqueue_curiosity_job(
        &conn, "session-recovery", "cancel-running", candidate("running", "running-key"), 22,
    ).unwrap().job.unwrap();
    let lease = lease_next_curiosity_job(&conn, "session-recovery", 23, 50).unwrap().unwrap();
    assert_eq!(lease.id, running.id);
    assert!(request_curiosity_job_cancel(&conn, &running.id, 24).unwrap());
    assert!(get_curiosity_job(&conn, &running.id).unwrap().unwrap().cancel_requested);
    let cancelled = finish_curiosity_job(
        &conn,
        &running.id,
        lease.lease_token.as_deref().unwrap(),
        CuriosityOutcome::UsefulResult,
        lease.estimated_cost,
        Some(r#"{"discarded":true}"#),
        25,
    ).unwrap();
    assert_eq!(cancelled.state, PersistedJobState::Cancelled);
    assert!(!cancelled.eligible_for_commit);

    let crashed = enqueue_curiosity_job(
        &conn, "session-recovery", "crash-job", candidate("crashed", "crash-key"), 26,
    ).unwrap().job.unwrap();
    let crash_lease = lease_next_curiosity_job(&conn, "session-recovery", 27, 50).unwrap().unwrap();
    assert_eq!(crash_lease.id, crashed.id);
    assert_eq!(recover_expired_curiosity_leases(&conn, 78).unwrap(), 1);
    let interrupted = get_curiosity_job(&conn, &crashed.id).unwrap().unwrap();
    assert_eq!(interrupted.state, PersistedJobState::Interrupted);
    assert!(interrupted.lease_token.is_none());
    assert!(lease_next_curiosity_job(&conn, "session-recovery", 79, 50).unwrap().is_none());

    let too_soon = retry_interrupted_curiosity_job(
        &conn,
        &crashed.id,
        "retry-too-soon",
        79,
    )
    .unwrap();
    assert_eq!(too_soon.status, PersistentEnqueueStatus::Cooldown);

    let retry = retry_interrupted_curiosity_job(
        &conn,
        &crashed.id,
        "retry-after-cooldown",
        1_100,
    )
    .unwrap();
    assert_eq!(retry.status, PersistentEnqueueStatus::Created);
    let retry_job = retry.job.unwrap();
    assert_eq!(retry_job.parent_job_id.as_deref(), Some(crashed.id.as_str()));
    assert_eq!(retry_job.state, PersistedJobState::Queued);
}

#[test]
fn persistent_curiosity_round_trips_through_jsonl_v2_and_restart() {
    let temp = tempfile::tempdir().unwrap();
    let source_path = temp.path().join("curiosity-source.db");
    let export_path = temp.path().join("curiosity.jsonl");
    let imported_path = temp.path().join("curiosity-imported.db");
    let source = crate::open_database(&source_path).unwrap();
    create_curiosity_session(&source, &persisted_session_config("session-jsonl")).unwrap();

    let queued = enqueue_curiosity_job(
        &source, "session-jsonl", "jsonl-idem", candidate("jsonl-job", "jsonl-key"), 20,
    ).unwrap().job.unwrap();
    let lease = lease_next_curiosity_job(&source, "session-jsonl", 21, 500).unwrap().unwrap();
    finish_curiosity_job(
        &source,
        &queued.id,
        lease.lease_token.as_deref().unwrap(),
        CuriosityOutcome::UsefulResult,
        lease.estimated_cost,
        Some(r#"{"summary":"portable result"}"#),
        30,
    ).unwrap();
    assert!(complete_curiosity_session(&source, "session-jsonl", 31).unwrap());
    crate::export_jsonl_database(&source, &export_path).unwrap();
    crate::import_jsonl_database(&export_path, &imported_path).unwrap();

    let imported = crate::open_database(&imported_path).unwrap();
    assert_eq!(crate::schema_version(&imported).unwrap(), 3);
    let session = get_curiosity_session(&imported, "session-jsonl").unwrap().unwrap();
    assert_eq!(session.state, PersistedSessionState::Completed);
    let jobs = list_curiosity_jobs(&imported, "session-jsonl").unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].id, queued.id);
    assert_eq!(jobs[0].state, PersistedJobState::Completed);
    assert_eq!(jobs[0].result_json.as_deref(), Some(r#"{"summary":"portable result"}"#));
}
