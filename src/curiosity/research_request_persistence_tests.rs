#[test]
fn research_request_and_decision_history_survive_database_reopen() {
    let temp = tempfile::tempdir().unwrap();
    let db_path = temp.path().join("research-request.db");
    let candidate = candidate("request-source", "request-key");
    let request = ResearchRequest::from_candidate(
        "research-request-1",
        &candidate,
        "The missing detail is needed to evaluate the claim.",
        1_000,
        500,
    )
    .unwrap();

    {
        let conn = crate::open_database(&db_path).unwrap();
        let created = create_research_request(&conn, &request).unwrap();
        assert_eq!(created.status, ResearchRequestStatus::Pending);
        assert_eq!(created.updated_at_ms, request.requested_at_ms);
        assert_eq!(created.version, 1);

        // Retrying the same ID and payload is idempotent and does not duplicate
        // the creation event.
        let retried = create_research_request(&conn, &request).unwrap();
        assert_eq!(retried, created);
        assert_eq!(
            list_research_request_events(&conn, &request.id)
                .unwrap()
                .len(),
            1
        );
    }

    let reopened = crate::open_database(&db_path).unwrap();
    let loaded = get_research_request(&reopened, &request.id, 1_100)
        .unwrap()
        .unwrap();
    assert_eq!(loaded, request);
    assert!(mark_research_request_supplied(&reopened, &request.id, 1_200).unwrap());

    let supplied = get_research_request(&reopened, &request.id, 1_201)
        .unwrap()
        .unwrap();
    assert_eq!(supplied.status, ResearchRequestStatus::Supplied);
    assert_eq!(supplied.updated_at_ms, 1_200);
    assert_eq!(supplied.version, 2);
    assert!(!decline_research_request(&reopened, &request.id, 1_300).unwrap());

    let events = list_research_request_events(&reopened, &request.id).unwrap();
    assert_eq!(
        events.iter().map(|event| event.event_type.as_str()).collect::<Vec<_>>(),
        vec!["request_created", "request_supplied"]
    );
}

#[test]
fn research_request_decline_and_expiry_are_terminal_audited_transitions() {
    let temp = tempfile::tempdir().unwrap();
    let conn = crate::open_database(temp.path().join("research-request-states.db")).unwrap();
    let candidate = candidate("request-states", "request-states-key");

    let mut declined = ResearchRequest::from_candidate(
        "request-declined",
        &candidate,
        "Optional context is missing.",
        10,
        100,
    )
    .unwrap();
    declined.rationale = "The user may decline this request.".to_owned();
    create_research_request(&conn, &declined).unwrap();
    assert!(decline_research_request(&conn, &declined.id, 50).unwrap());
    assert_eq!(
        get_research_request(&conn, &declined.id, 51)
            .unwrap()
            .unwrap()
            .status,
        ResearchRequestStatus::Declined
    );

    let expired = ResearchRequest::from_candidate(
        "request-expired",
        &candidate,
        "This request has a short deadline.",
        100,
        20,
    )
    .unwrap();
    create_research_request(&conn, &expired).unwrap();

    // The expiry boundary is inclusive; a decision at expires_at_ms is late.
    assert!(!mark_research_request_supplied(&conn, &expired.id, 120).unwrap());
    assert_eq!(
        get_research_request(&conn, &expired.id, 121)
            .unwrap()
            .unwrap()
            .status,
        ResearchRequestStatus::Expired
    );

    let events = list_research_request_events(&conn, &expired.id).unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(events[1].event_type, "request_expired");
    assert!(!decline_research_request(&conn, &expired.id, 122).unwrap());
    assert_eq!(expire_due_research_requests(&conn, 500).unwrap(), 0);
}

#[test]
fn research_request_listing_materializes_expiry_and_filters_terminal_states() {
    let temp = tempfile::tempdir().unwrap();
    let conn = crate::open_database(temp.path().join("research-request-list.db")).unwrap();
    let candidate = candidate("request-list", "request-list-key");

    for (id, requested, lifetime) in [
        ("request-pending", 100, 500),
        ("request-due", 200, 10),
    ] {
        let request = ResearchRequest::from_candidate(
            id,
            &candidate,
            "Listing test request.",
            requested,
            lifetime,
        )
        .unwrap();
        create_research_request(&conn, &request).unwrap();
    }

    let pending = list_research_requests(
        &conn,
        Some(ResearchRequestStatus::Pending),
        210,
        10,
    )
    .unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, "request-pending");

    let expired = list_research_requests(
        &conn,
        Some(ResearchRequestStatus::Expired),
        210,
        10,
    )
    .unwrap();
    assert_eq!(expired.len(), 1);
    assert_eq!(expired[0].id, "request-due");
}

#[test]
fn research_request_records_are_immutable_except_for_one_valid_state_transition() {
    let temp = tempfile::tempdir().unwrap();
    let conn = crate::open_database(temp.path().join("research-request-immutable.db")).unwrap();
    let candidate = candidate("request-immutable", "request-immutable-key");
    let request = ResearchRequest::from_candidate(
        "request-immutable-1",
        &candidate,
        "Immutable event test.",
        100,
        1_000,
    )
    .unwrap();
    create_research_request(&conn, &request).unwrap();

    assert!(
        conn.execute(
            "UPDATE curiosity_research_requests SET question = 'tampered' WHERE id = ?1",
            [&request.id],
        )
        .is_err()
    );
    assert!(
        conn.execute(
            "DELETE FROM curiosity_research_requests WHERE id = ?1",
            [&request.id],
        )
        .is_err()
    );
    let event = list_research_request_events(&conn, &request.id)
        .unwrap()
        .remove(0);
    assert!(
        conn.execute(
            "UPDATE curiosity_research_request_events SET actor = 'tampered' WHERE event_id = ?1",
            [&event.event_id],
        )
        .is_err()
    );
    assert!(
        conn.execute(
            "DELETE FROM curiosity_research_request_events WHERE event_id = ?1",
            [&event.event_id],
        )
        .is_err()
    );
}

#[test]
fn research_request_history_is_preserved_by_sqlite_backup_and_restore() {
    let temp = tempfile::tempdir().unwrap();
    let source_path = temp.path().join("research-source.db");
    let backup_path = temp.path().join("research-backup.db");
    let restored_path = temp.path().join("research-restored.db");
    let candidate = candidate("request-backup", "request-backup-key");

    {
        let source = crate::open_database(&source_path).unwrap();
        let request = ResearchRequest::from_candidate(
            "request-backup-1",
            &candidate,
            "Backup/restore request.",
            1_000,
            500,
        )
        .unwrap();
        create_research_request(&source, &request).unwrap();
        mark_research_request_supplied(&source, &request.id, 1_200).unwrap();
        crate::backup_database(&source, &backup_path).unwrap();
    }

    crate::restore_database(&backup_path, &restored_path).unwrap();
    let restored = crate::open_database(&restored_path).unwrap();
    let request = get_research_request(&restored, "request-backup-1", 1_300)
        .unwrap()
        .unwrap();
    assert_eq!(request.status, ResearchRequestStatus::Supplied);
    assert_eq!(list_research_request_events(&restored, &request.id).unwrap().len(), 2);
}
