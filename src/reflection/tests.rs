#[test]
fn exact_duplicate_proposal_is_deterministic_and_does_not_mutate_memory() {
    let temp = tempdir().unwrap();
    let conn = open_database(temp.path().join("reflection-duplicates.db")).unwrap();
    let first = add_record(
        &conn,
        "fact",
        "The local cache expires after thirty minutes.",
        "provisional",
        "test:first",
        None,
    ).unwrap();
    let second = add_record(
        &conn,
        "fact",
        "  THE local cache expires after thirty minutes! ",
        "provisional",
        "test:second",
        None,
    ).unwrap();
    let policy = ReflectionPolicy {
        include_evidence_gaps: false,
        include_procedure_validation: false,
        include_aged_evidence: false,
        ..ReflectionPolicy::default()
    };

    let audit_before: i64 = conn
        .query_row("SELECT COUNT(*) FROM audit_events", [], |row| row.get(0))
        .unwrap();
    let first_report = propose_reflections(&conn, &policy, 2_000_000_000).unwrap();
    let second_report = propose_reflections(&conn, &policy, 2_000_000_000).unwrap();
    let audit_after: i64 = conn
        .query_row("SELECT COUNT(*) FROM audit_events", [], |row| row.get(0))
        .unwrap();
    assert_eq!(audit_before, audit_after, "reflection must not write audit events");
    assert_eq!(first_report, second_report);
    assert_eq!(first_report.proposals.len(), 1);
    let proposal = &first_report.proposals[0];
    assert_eq!(proposal.kind, ReflectionProposalKind::ExactDuplicate);
    let mut expected_ids = vec![first.id.clone(), second.id.clone()];
    expected_ids.sort();
    assert_eq!(proposal.subject_ids, expected_ids);
    assert!(proposal.confidence <= 1.0 && proposal.confidence >= 0.0);
    assert_eq!(get_record(&conn, &first.id).unwrap().unwrap().support_state, ClaimSupport::Candidate);
    assert_eq!(get_record(&conn, &second.id).unwrap().unwrap().support_state, ClaimSupport::Candidate);
}

#[test]
fn candidate_without_curated_support_produces_evidence_gap() {
    let temp = tempdir().unwrap();
    let conn = open_database(temp.path().join("reflection-evidence-gap.db")).unwrap();
    let record = add_record(
        &conn,
        "fact",
        "A sufficiently detailed claim that lacks any curated provenance.",
        "provisional",
        "test:evidence-gap",
        None,
    ).unwrap();
    let untrusted = add_evidence(&conn, &EvidenceInput {
        origin_type: EvidenceOrigin::Document,
        source_family: "unreviewed-source".into(),
        locator: None,
        title: Some("Unreviewed supporting text".into()),
        content_sha256: None,
        excerpt: Some("This text has not been curated.".into()),
        observed_at: None,
    }).unwrap();
    link_evidence(&conn, &record.id, &untrusted.id, EvidenceRelation::Supports).unwrap();
    let policy = ReflectionPolicy {
        include_exact_duplicates: false,
        include_procedure_validation: false,
        include_aged_evidence: false,
        ..ReflectionPolicy::default()
    };

    let report = propose_reflections(&conn, &policy, 2_000_000_000).unwrap();
    assert_eq!(report.proposals.len(), 1);
    assert_eq!(report.proposals[0].kind, ReflectionProposalKind::EvidenceGap);
    assert_eq!(report.proposals[0].subject_ids, vec![record.id]);
}

#[test]
fn contradictory_curated_evidence_produces_conflict_review() {
    let temp = tempdir().unwrap();
    let conn = open_database(temp.path().join("reflection-conflict.db")).unwrap();
    let record = add_record(
        &conn,
        "fact",
        "The service always stores data on the local disk.",
        "provisional",
        "test:conflict",
        None,
    ).unwrap();
    let evidence = add_evidence(&conn, &EvidenceInput {
        origin_type: EvidenceOrigin::Document,
        source_family: "test-documents".into(),
        locator: None,
        title: Some("Contradictory observation".into()),
        content_sha256: None,
        excerpt: Some("The service stores this data remotely.".into()),
        observed_at: None,
    }).unwrap();
    review_evidence(&conn, &evidence.id, EvidenceTrustZone::Curated, "curated test evidence").unwrap();
    link_evidence(&conn, &record.id, &evidence.id, EvidenceRelation::Contradicts).unwrap();

    let policy = ReflectionPolicy {
        include_evidence_gaps: false,
        include_exact_duplicates: false,
        include_procedure_validation: false,
        include_aged_evidence: false,
        ..ReflectionPolicy::default()
    };
    let report = propose_reflections(&conn, &policy, 2_000_000_000).unwrap();
    assert_eq!(report.proposals.len(), 1);
    assert_eq!(report.proposals[0].kind, ReflectionProposalKind::ContestedClaim);
    assert_eq!(report.proposals[0].evidence_ids, vec![evidence.id]);
}

#[test]
fn candidate_procedure_is_flagged_for_validation_not_promotion() {
    let temp = tempdir().unwrap();
    let conn = open_database(temp.path().join("reflection-procedure.db")).unwrap();
    let record = add_record(
        &conn,
        "procedure",
        "When condition A holds, perform steps B and C, then verify result D.",
        "provisional",
        "test:procedure",
        None,
    ).unwrap();
    let policy = ReflectionPolicy {
        include_evidence_gaps: false,
        include_exact_duplicates: false,
        include_aged_evidence: false,
        ..ReflectionPolicy::default()
    };

    let report = propose_reflections(&conn, &policy, 2_000_000_000).unwrap();
    assert_eq!(report.proposals.len(), 1);
    assert_eq!(report.proposals[0].kind, ReflectionProposalKind::ProcedureValidation);
    assert_eq!(get_record(&conn, &record.id).unwrap().unwrap().support_state, ClaimSupport::Candidate);
}

#[test]
fn only_old_curated_evidence_triggers_age_review() {
    let temp = tempdir().unwrap();
    let conn = open_database(temp.path().join("reflection-aged-evidence.db")).unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let record = add_record(
        &conn,
        "fact",
        "This claim has curated supporting evidence that can become outdated.",
        "provisional",
        "test:aged",
        None,
    ).unwrap();
    let evidence = add_evidence(&conn, &EvidenceInput {
        origin_type: EvidenceOrigin::Document,
        source_family: "test-aged-source".into(),
        locator: None,
        title: Some("Old evidence".into()),
        content_sha256: None,
        excerpt: Some("Supporting observation captured long ago.".into()),
        observed_at: Some(now - 200 * 24 * 60 * 60),
    }).unwrap();
    review_evidence(&conn, &evidence.id, EvidenceTrustZone::Curated, "curated test evidence").unwrap();
    link_evidence(&conn, &record.id, &evidence.id, EvidenceRelation::Supports).unwrap();

    let report = propose_reflections(&conn, &ReflectionPolicy::default(), now).unwrap();
    assert!(report.proposals.iter().any(|proposal| {
        proposal.kind == ReflectionProposalKind::AgedEvidenceReview
            && proposal.subject_ids == vec![record.id.clone()]
    }));
}

#[test]
fn reflection_scan_is_bounded_and_reports_truncation() {
    let temp = tempdir().unwrap();
    let conn = open_database(temp.path().join("reflection-bounds.db")).unwrap();
    for index in 0..3 {
        add_record(
            &conn,
            "fact",
            &format!("A distinct candidate memory statement number {index} with enough detail."),
            "provisional",
            "test:bounds",
            None,
        ).unwrap();
    }
    let policy = ReflectionPolicy {
        max_records: 2,
        max_proposals: 1,
        include_exact_duplicates: false,
        include_procedure_validation: false,
        include_aged_evidence: false,
        ..ReflectionPolicy::default()
    };
    let report = propose_reflections(&conn, &policy, 2_000_000_000).unwrap();
    assert_eq!(report.records_inspected, 2);
    assert_eq!(report.proposals.len(), 1);
    assert!(report.truncated);
}

#[test]
fn invalid_reflection_budgets_are_rejected() {
    let policy = ReflectionPolicy {
        max_records: 0,
        ..ReflectionPolicy::default()
    };
    assert!(policy.validate().is_err());
}


#[test]
fn archived_and_superseded_records_are_excluded_from_reflection_scans() {
    let temp = tempdir().unwrap();
    let conn = open_database(temp.path().join("reflection-lifecycle-filter.db")).unwrap();
    let archived = add_record(
        &conn,
        "fact",
        "Archived record that must not enter the reflection queue.",
        "provisional",
        "test:archived",
        None,
    ).unwrap();
    let superseded = add_record(
        &conn,
        "fact",
        "Superseded record that must not enter the reflection queue.",
        "provisional",
        "test:superseded",
        None,
    ).unwrap();
    conn.execute(
        "UPDATE knowledge SET lifecycle_state = 'archived' WHERE id = ?1",
        [&archived.id],
    ).unwrap();
    conn.execute(
        "UPDATE knowledge SET lifecycle_state = 'superseded' WHERE id = ?1",
        [&superseded.id],
    ).unwrap();

    let report = propose_reflections(&conn, &ReflectionPolicy::default(), 2_000_000_000).unwrap();
    assert_eq!(report.records_inspected, 0);
    assert!(report.proposals.is_empty());
}
