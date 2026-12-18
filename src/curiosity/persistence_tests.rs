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


#[test]
fn persistent_curiosity_survives_verified_sqlite_backup_and_restore() {
    let temp = tempfile::tempdir().unwrap();
    let source_path = temp.path().join("curiosity-backup-source.db");
    let backup_path = temp.path().join("curiosity-backup.db");
    let restored_path = temp.path().join("curiosity-backup-restored.db");
    let source = crate::open_database(&source_path).unwrap();
    create_curiosity_session(&source, &persisted_session_config("session-backup")).unwrap();
    let queued = enqueue_curiosity_job(
        &source, "session-backup", "backup-idem", candidate("backup-job", "backup-key"), 20,
    ).unwrap().job.unwrap();
    let lease = lease_next_curiosity_job(&source, "session-backup", 21, 500).unwrap().unwrap();
    finish_curiosity_job(
        &source,
        &queued.id,
        lease.lease_token.as_deref().unwrap(),
        CuriosityOutcome::UsefulResult,
        lease.estimated_cost,
        Some(r#"{"summary":"backup retained"}"#),
        30,
    ).unwrap();
    crate::backup_database(&source, &backup_path).unwrap();
    drop(source);

    crate::restore_database(&backup_path, &restored_path).unwrap();
    let restored = crate::open_database(&restored_path).unwrap();
    assert_eq!(
        get_curiosity_session(&restored, "session-backup").unwrap().unwrap().state,
        PersistedSessionState::Active
    );
    assert_eq!(
        get_curiosity_job(&restored, &queued.id).unwrap().unwrap().state,
        PersistedJobState::Completed
    );
}


#[test]
fn persistent_queue_capacity_is_enforced_by_session_and_sqlite() {
    let temp = tempfile::tempdir().unwrap();
    let db_path = temp.path().join("curiosity-queue-capacity.db");
    let conn = crate::open_database(&db_path).unwrap();
    let mut config = persisted_session_config("session-queue-cap");
    config.max_queue = 1;
    config.policy.max_queue = 1;
    create_curiosity_session(&conn, &config).unwrap();

    let first = enqueue_curiosity_job(
        &conn, "session-queue-cap", "queue-1", candidate("queue-1", "queue-key-1"), 20,
    ).unwrap();
    assert_eq!(first.status, PersistentEnqueueStatus::Created);
    let second = enqueue_curiosity_job(
        &conn, "session-queue-cap", "queue-2", candidate("queue-2", "queue-key-2"), 21,
    ).unwrap();
    assert_eq!(second.status, PersistentEnqueueStatus::QueueFull);
    assert_eq!(list_curiosity_jobs(&conn, "session-queue-cap").unwrap().len(), 1);
}


#[test]
fn persistent_curiosity_survives_portable_jsonl_export_and_import() {
    let temp = tempfile::tempdir().unwrap();
    let source_path = temp.path().join("curiosity-jsonl-source.db");
    let jsonl_path = temp.path().join("curiosity-portable.jsonl");
    let imported_path = temp.path().join("curiosity-jsonl-imported.db");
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
        Some(r#"{"summary":"portable curiosity result"}"#),
        30,
    ).unwrap();
    crate::export_jsonl_database(&source, &jsonl_path).unwrap();
    drop(source);

    crate::import_jsonl_database(&jsonl_path, &imported_path).unwrap();
    let imported = crate::open_database(&imported_path).unwrap();
    let session = get_curiosity_session(&imported, "session-jsonl").unwrap().unwrap();
    assert_eq!(session.state, PersistedSessionState::Active);
    assert_eq!(session.policy_version, 1);
    let job = get_curiosity_job(&imported, &queued.id).unwrap().unwrap();
    assert_eq!(job.state, PersistedJobState::Completed);
    assert_eq!(
        job.result_json.as_deref(),
        Some(r#"{"summary":"portable curiosity result"}"#)
    );
    assert!(job.lease_token.is_none());
}


#[test]
fn expired_lease_requires_explicit_child_retry_and_rejects_stale_worker() {
    let temp = tempfile::tempdir().unwrap();
    let db_path = temp.path().join("curiosity-recovery.db");
    let conn = crate::open_database(&db_path).unwrap();
    create_curiosity_session(&conn, &persisted_session_config("session-recovery")).unwrap();

    let parent = enqueue_curiosity_job(
        &conn,
        "session-recovery",
        "recovery-parent",
        candidate("recovery-parent", "recovery-key"),
        20,
    ).unwrap().job.unwrap();
    let lease = lease_next_curiosity_job(&conn, "session-recovery", 21, 50)
        .unwrap().unwrap();
    assert_eq!(lease.id, parent.id);
    assert_eq!(recover_expired_curiosity_leases(&conn, 72).unwrap(), 1);
    let interrupted = get_curiosity_job(&conn, &parent.id).unwrap().unwrap();
    assert_eq!(interrupted.state, PersistedJobState::Interrupted);
    assert!(interrupted.lease_token.is_none());
    assert!(lease_next_curiosity_job(&conn, "session-recovery", 73, 50).unwrap().is_none());

    assert!(finish_curiosity_job(
        &conn,
        &parent.id,
        lease.lease_token.as_deref().unwrap(),
        CuriosityOutcome::UsefulResult,
        lease.estimated_cost,
        Some(r#"{"late":true}"#),
        74,
    ).is_err());

    let retry = retry_interrupted_curiosity_job(&conn, &parent.id, "recovery-child", 1_073)
        .unwrap();
    assert_eq!(retry.status, PersistentEnqueueStatus::Created);
    let child = retry.job.unwrap();
    assert_ne!(child.id, parent.id);
    assert_eq!(child.parent_job_id.as_deref(), Some(parent.id.as_str()));
    assert_eq!(child.state, PersistedJobState::Queued);
    let retry_lease = lease_next_curiosity_job(&conn, "session-recovery", 1_074, 500)
        .unwrap().unwrap();
    assert_eq!(retry_lease.id, child.id);
}


#[test]
fn completion_at_deadline_is_expired_and_not_commit_eligible() {
    let temp = tempfile::tempdir().unwrap();
    let db_path = temp.path().join("curiosity-deadline-boundary.db");
    let conn = crate::open_database(&db_path).unwrap();
    create_curiosity_session(&conn, &persisted_session_config("session-deadline")).unwrap();
    let mut item = candidate("deadline-boundary", "deadline-boundary-key");
    item.deadline_ms = 1_000;
    let job = enqueue_curiosity_job(
        &conn, "session-deadline", "deadline-boundary", item, 20,
    ).unwrap().job.unwrap();
    let lease = lease_next_curiosity_job(&conn, "session-deadline", 21, 500)
        .unwrap().unwrap();
    let completion = finish_curiosity_job(
        &conn,
        &job.id,
        lease.lease_token.as_deref().unwrap(),
        CuriosityOutcome::UsefulResult,
        lease.estimated_cost,
        Some(r#"{"too_late":true}"#),
        1_000,
    ).unwrap();
    assert_eq!(completion.state, PersistedJobState::Expired);
    assert!(completion.deadline_exceeded);
    assert!(!completion.eligible_for_commit);
}


#[test]
fn concurrent_enqueue_race_creates_only_one_active_deduplicated_job() {
    use std::sync::{Arc, Barrier};

    let temp = tempfile::tempdir().unwrap();
    let db_path = temp.path().join("curiosity-concurrent-enqueue.db");
    let setup = crate::open_database(&db_path).unwrap();
    create_curiosity_session(&setup, &persisted_session_config("session-race")).unwrap();
    drop(setup);

    let barrier = Arc::new(Barrier::new(2));
    let connections = [
        crate::open_database(&db_path).unwrap(),
        crate::open_database(&db_path).unwrap(),
    ];
    let mut workers = Vec::new();
    for (index, conn) in connections.into_iter().enumerate() {
        let gate = Arc::clone(&barrier);
        workers.push(std::thread::spawn(move || {
            gate.wait();
            enqueue_curiosity_job(
                &conn,
                "session-race",
                &format!("race-idempotency-{index}"),
                candidate(&format!("race-{index}"), "one-shared-dedupe-key"),
                30,
            )
            .unwrap()
            .status
        }));
    }
    let statuses: Vec<_> = workers.into_iter().map(|worker| worker.join().unwrap()).collect();
    assert_eq!(
        statuses.iter().filter(|status| **status == PersistentEnqueueStatus::Created).count(),
        1
    );
    assert_eq!(
        statuses.iter().filter(|status| **status == PersistentEnqueueStatus::Duplicate).count(),
        1
    );

    let conn = crate::open_database(&db_path).unwrap();
    assert_eq!(list_curiosity_jobs(&conn, "session-race").unwrap().len(), 1);
}


#[test]
fn curiosity_audit_events_are_append_only() {
    let temp = tempfile::tempdir().unwrap();
    let db_path = temp.path().join("curiosity-audit-append-only.db");
    let conn = crate::open_database(&db_path).unwrap();
    create_curiosity_session(&conn, &persisted_session_config("session-audit")).unwrap();
    let job = enqueue_curiosity_job(
        &conn,
        "session-audit",
        "audit-idem",
        candidate("audit-job", "audit-key"),
        20,
    ).unwrap().job.unwrap();

    let job_event_id: String = conn.query_row(
        "SELECT event_id FROM curiosity_job_events WHERE job_id = ?1 LIMIT 1",
        [&job.id],
        |row| row.get(0),
    ).unwrap();
    let session_event_id: String = conn.query_row(
        "SELECT event_id FROM curiosity_session_events WHERE session_id = ?1 LIMIT 1",
        ["session-audit"],
        |row| row.get(0),
    ).unwrap();

    assert!(conn.execute(
        "UPDATE curiosity_job_events SET details_json = '{}' WHERE event_id = ?1",
        [&job_event_id],
    ).is_err());
    assert!(conn.execute(
        "DELETE FROM curiosity_job_events WHERE event_id = ?1",
        [&job_event_id],
    ).is_err());
    assert!(conn.execute(
        "UPDATE curiosity_session_events SET details_json = '{}' WHERE event_id = ?1",
        [&session_event_id],
    ).is_err());
    assert!(conn.execute(
        "DELETE FROM curiosity_session_events WHERE event_id = ?1",
        [&session_event_id],
    ).is_err());
}
