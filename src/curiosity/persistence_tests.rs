#[test]
fn persistent_pause_serializes_workers_and_session_cancel_is_audited() {
    let temp = tempfile::tempdir().unwrap();
    let db_path = temp.path().join("curiosity-session-state.db");
    let conn = crate::open_database(&db_path).unwrap();
    create_curiosity_session(&conn, &persisted_session_config("session-state")).unwrap();

    let first = enqueue_curiosity_job(
        &conn, "session-state", "state-1", candidate("state-1", "state-key-1"), 20,
    ).unwrap().job.unwrap();
    let second = enqueue_curiosity_job(
        &conn, "session-state", "state-2", candidate("state-2", "state-key-2"), 20,
    ).unwrap().job.unwrap();

    assert!(pause_curiosity_session(&conn, "session-state", 21).unwrap());
    assert!(lease_next_curiosity_job(&conn, "session-state", 22, 500).unwrap().is_none());
    assert!(resume_curiosity_session(&conn, "session-state", 23).unwrap());

    let lease = lease_next_curiosity_job(&conn, "session-state", 24, 500).unwrap().unwrap();
    assert!(lease.id == first.id || lease.id == second.id);
    assert!(lease_next_curiosity_job(&conn, "session-state", 25, 500).unwrap().is_none());

    assert!(cancel_curiosity_session(&conn, "session-state", 26).unwrap());
    assert_eq!(
        get_curiosity_session(&conn, "session-state").unwrap().unwrap().state,
        PersistedSessionState::Cancelled
    );
    let active = get_curiosity_job(&conn, &lease.id).unwrap().unwrap();
    assert!(active.cancel_requested);
    let queued_id = if lease.id == first.id { &second.id } else { &first.id };
    assert_eq!(
        get_curiosity_job(&conn, queued_id).unwrap().unwrap().state,
        PersistedJobState::Cancelled
    );

    let completion = finish_curiosity_job(
        &conn,
        &lease.id,
        lease.lease_token.as_deref().unwrap(),
        CuriosityOutcome::UsefulResult,
        lease.estimated_cost,
        Some(r#"{"discarded_after_session_cancel":true}"#),
        27,
    ).unwrap();
    assert_eq!(completion.state, PersistedJobState::Cancelled);
    assert!(!completion.eligible_for_commit);
    assert!(lease_next_curiosity_job(&conn, "session-state", 28, 500).unwrap().is_none());
}

#[test]
fn persistent_budget_overrun_blocks_commit_and_rejects_unaffordable_queue() {
    let temp = tempfile::tempdir().unwrap();
    let db_path = temp.path().join("curiosity-budget.db");
    let conn = crate::open_database(&db_path).unwrap();
    let mut config = persisted_session_config("session-budget");
    config.budget = CuriosityBudget::new(CuriosityCost {
        compute_units: 10,
        wall_time_ms: 1_000,
        model_calls: 1,
        evidence_items: 2,
    });
    create_curiosity_session(&conn, &config).unwrap();

    let first = enqueue_curiosity_job(
        &conn, "session-budget", "budget-1", candidate("budget-1", "budget-key-1"), 20,
    ).unwrap().job.unwrap();
    let lease = lease_next_curiosity_job(&conn, "session-budget", 21, 500).unwrap().unwrap();
    assert_eq!(lease.id, first.id);
    let completion = finish_curiosity_job(
        &conn,
        &first.id,
        lease.lease_token.as_deref().unwrap(),
        CuriosityOutcome::UsefulResult,
        CuriosityCost {
            compute_units: 20,
            wall_time_ms: 1_000,
            model_calls: 1,
            evidence_items: 2,
        },
        Some(r#"{"result":"too expensive"}"#),
        22,
    ).unwrap();
    assert!(completion.over_budget);
    assert!(!completion.eligible_for_commit);

    let queued = enqueue_curiosity_job(
        &conn, "session-budget", "budget-2", candidate("budget-2", "budget-key-2"), 23,
    ).unwrap().job.unwrap();
    assert!(lease_next_curiosity_job(&conn, "session-budget", 24, 500).unwrap().is_none());
    assert_eq!(
        get_curiosity_job(&conn, &queued.id).unwrap().unwrap().state,
        PersistedJobState::Rejected
    );
}
