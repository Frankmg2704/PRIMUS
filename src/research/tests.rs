#[test]
fn quoted_spanish_question_returns_local_matches_and_preserves_trust() {
    use crate::{
        add_evidence, add_record, link_evidence, open_database, EvidenceInput, EvidenceOrigin,
        EvidenceRelation,
    };
    use tempfile::tempdir;

    let directory = tempdir().unwrap();
    let conn = open_database(directory.path().join("local-research.db")).unwrap();
    let record = add_record(
        &conn,
        "fact",
        "El servicio local conserva el historial de conversaciones en SQLite.",
        "provisional",
        "test:local-memory",
        None,
    )
    .unwrap();
    let evidence = add_evidence(
        &conn,
        &EvidenceInput {
            origin_type: EvidenceOrigin::UserInput,
            source_family: "owner-notes".to_owned(),
            locator: None,
            title: Some("Nota local".to_owned()),
            content_sha256: None,
            excerpt: Some("El historial se conserva en SQLite.".to_owned()),
            observed_at: None,
        },
    )
    .unwrap();
    link_evidence(
        &conn,
        &record.id,
        &evidence.id,
        EvidenceRelation::Supports,
    )
    .unwrap();

    let audit_before: i64 = conn
        .query_row("SELECT COUNT(*) FROM audit_events", [], |row| row.get(0))
        .unwrap();
    let report = run_local_research(
        &conn,
        "¿Qué evidencia independiente respalda esta afirmación: «El servicio local conserva el historial de conversaciones en SQLite»?",
        &LocalResearchPolicy::default(),
    )
    .unwrap();
    let audit_after: i64 = conn
        .query_row("SELECT COUNT(*) FROM audit_events", [], |row| row.get(0))
        .unwrap();

    assert_eq!(report.focus, "El servicio local conserva el historial de conversaciones en SQLite");
    assert!(report.query_terms.contains(&"sqlite".to_owned()));
    assert_eq!(report.records.len(), 1);
    assert_eq!(report.records[0].id, record.id);
    assert_eq!(report.records[0].support_state, "candidate");
    assert_eq!(report.records[0].evidence.len(), 1);
    assert_eq!(report.records[0].evidence[0].id, evidence.id);
    assert_eq!(report.records[0].evidence[0].relation, "supports");
    assert_eq!(report.records[0].evidence[0].trust_zone, "untrusted");
    assert_eq!(audit_before, audit_after, "local research must not write audit rows");
}

#[test]
fn local_research_enforces_record_and_evidence_caps() {
    use crate::{
        add_evidence, add_record, link_evidence, open_database, EvidenceInput, EvidenceOrigin,
        EvidenceRelation,
    };
    use tempfile::tempdir;

    let directory = tempdir().unwrap();
    let conn = open_database(directory.path().join("local-research-bounds.db")).unwrap();
    for index in 0..3 {
        let record = add_record(
            &conn,
            "fact",
            &format!("SQLite local research bounded record number {index}."),
            "provisional",
            "test:bounded",
            None,
        )
        .unwrap();
        for evidence_index in 0..2 {
            let evidence = add_evidence(
                &conn,
                &EvidenceInput {
                    origin_type: EvidenceOrigin::Document,
                    source_family: format!("local-source-{evidence_index}"),
                    locator: None,
                    title: Some(format!("Evidence {evidence_index}")),
                    content_sha256: None,
                    excerpt: Some("SQLite evidence excerpt.".to_owned()),
                    observed_at: None,
                },
            )
            .unwrap();
            link_evidence(
                &conn,
                &record.id,
                &evidence.id,
                EvidenceRelation::Contextualizes,
            )
            .unwrap();
        }
    }

    let policy = LocalResearchPolicy {
        max_query_terms: 1,
        max_records: 1,
        max_evidence_per_record: 1,
        ..LocalResearchPolicy::default()
    };
    let report = run_local_research(&conn, "SQLite", &policy).unwrap();

    assert_eq!(report.records.len(), 1);
    assert!(report.records_truncated);
    assert!(report.records[0].evidence_truncated);
    assert_eq!(report.records[0].evidence.len(), 1);
    assert!(report.truncated);
}

#[test]
fn local_research_rejects_empty_oversized_questions_and_invalid_limits() {
    use crate::open_database;
    use tempfile::tempdir;

    let directory = tempdir().unwrap();
    let conn = open_database(directory.path().join("local-research-validation.db")).unwrap();

    assert!(run_local_research(&conn, "  ", &LocalResearchPolicy::default()).is_err());
    assert!(run_local_research(
        &conn,
        &"x".repeat(2_001),
        &LocalResearchPolicy::default()
    )
    .is_err());
    let invalid = LocalResearchPolicy {
        max_records: 21,
        ..LocalResearchPolicy::default()
    };
    assert!(run_local_research(&conn, "SQLite", &invalid).is_err());
}
