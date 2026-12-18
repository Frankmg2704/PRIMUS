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
