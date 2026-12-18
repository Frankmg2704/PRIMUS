use super::*;

#[test]
fn persisted_local_research_worker_stores_provenance_without_promoting_memory() {
    use super::*;
    use crate::{
        add_evidence, add_record, link_evidence, open_database, EvidenceInput, EvidenceOrigin,
        EvidenceRelation,
    };
    use crate::curiosity::{
        create_curiosity_session, enqueue_curiosity_job, get_curiosity_job, CandidateOrigin,
        CuriosityBudget, CuriosityCandidate, CuriosityCost, CuriosityPolicy,
        CuriositySessionConfig, PersistedJobState,
    };
    use std::time::{SystemTime, UNIX_EPOCH};
    use tempfile::tempdir;

    let directory = tempdir().unwrap();
    let conn = open_database(directory.path().join("worker-local-research.db")).unwrap();
    let now_ms = u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap();

    let policy = CuriosityPolicy {
        minimum_score: -1.0,
        cooldown_ms: 0,
        max_queue: 10,
        max_jobs_per_session: 10,
        max_depth: 2,
    };
    create_curiosity_session(
        &conn,
        &CuriositySessionConfig {
            id: "worker-session".to_owned(),
            created_at_ms: now_ms,
            budget: CuriosityBudget::new(CuriosityCost {
                compute_units: 100,
                wall_time_ms: 60_000,
                model_calls: 10,
                evidence_items: 10,
            }),
            policy,
            policy_version: 1,
            max_queue: 10,
            max_jobs: 10,
            max_depth: 2,
        },
    )
    .unwrap();

    let record = add_record(
        &conn,
        "fact",
        "El historial local de conversaciones se conserva en SQLite.",
        "provisional",
        "test:local-worker",
        None,
    )
    .unwrap();
    let evidence = add_evidence(
        &conn,
        &EvidenceInput {
            origin_type: EvidenceOrigin::Document,
            source_family: "local-fixture".to_owned(),
            locator: None,
            title: Some("Local database note".to_owned()),
            content_sha256: None,
            excerpt: Some("Conversation history is stored in SQLite.".to_owned()),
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

    let candidate = CuriosityCandidate {
        id: "worker-candidate".to_owned(),
        dedupe_key: "worker-local-sqlite".to_owned(),
        question: "¿Qué evidencia respalda «El historial local de conversaciones se conserva en SQLite»?".to_owned(),
        origin: CandidateOrigin::BlockingUnknown,
        relevance: 0.9,
        uncertainty: 0.9,
        expected_learning_progress: 0.9,
        success_probability: 0.9,
        risk: 0.1,
        interruption_cost: 0.1,
        user_priority: 3,
        depth: 1,
        created_at_ms: now_ms,
        deadline_ms: now_ms + 120_000,
        estimated_cost: CuriosityCost {
            compute_units: 10,
            wall_time_ms: 30_000,
            model_calls: 1,
            evidence_items: 3,
        },
    };
    let queued = enqueue_curiosity_job(
        &conn,
        "worker-session",
        "worker-idempotency",
        candidate,
        now_ms,
    )
    .unwrap()
    .job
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

    let execution = run_next_local_research_job(
        &conn,
        "worker-session",
        now_ms + 1,
        &LocalResearchWorkerPolicy::default(),
    )
    .unwrap()
    .unwrap();

    assert_eq!(execution.job_id, queued.id);
    assert_eq!(execution.completion_state, "completed");
    assert!(!execution.commit_eligible);
    assert!(!execution.completion.eligible_for_commit);
    assert_eq!(execution.research.records.len(), 1);
    assert_eq!(execution.research.records[0].id, record.id);
    assert_eq!(execution.research.records[0].evidence[0].trust_zone, "untrusted");
    assert_eq!(execution.research.records[0].evidence[0].id, evidence.id);

    let persisted = get_curiosity_job(&conn, &queued.id).unwrap().unwrap();
    assert_eq!(persisted.state, PersistedJobState::Completed);
    let result: serde_json::Value =
        serde_json::from_str(persisted.result_json.as_deref().unwrap()).unwrap();
    assert_eq!(result["commit_eligible"], false);
    assert_eq!(result["schema"], "primus.local-research.v1");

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
}

#[test]
fn worker_returns_none_when_no_queued_job_is_available() {
    use crate::open_database;
    use crate::curiosity::{
        create_curiosity_session, CuriosityBudget, CuriosityCost, CuriosityPolicy,
        CuriositySessionConfig,
    };
    use tempfile::tempdir;

    let directory = tempdir().unwrap();
    let conn = open_database(directory.path().join("worker-empty.db")).unwrap();
    let policy = CuriosityPolicy {
        minimum_score: 0.0,
        cooldown_ms: 0,
        max_queue: 2,
        max_jobs_per_session: 2,
        max_depth: 1,
    };
    create_curiosity_session(
        &conn,
        &CuriositySessionConfig {
            id: "empty-session".to_owned(),
            created_at_ms: 10,
            budget: CuriosityBudget::new(CuriosityCost {
                compute_units: 10,
                wall_time_ms: 10_000,
                model_calls: 2,
                evidence_items: 2,
            }),
            policy,
            policy_version: 1,
            max_queue: 2,
            max_jobs: 2,
            max_depth: 1,
        },
    )
    .unwrap();

    assert!(run_next_local_research_job(
        &conn,
        "empty-session",
        11,
        &LocalResearchWorkerPolicy::default()
    )
    .unwrap()
    .is_none());
}

#[test]
fn local_research_cancellation_stops_between_query_checkpoints() {
    use crate::{open_database, research::{run_local_research_cancellable, LocalResearchPolicy}};
    use tempfile::tempdir;

    let directory = tempdir().unwrap();
    let conn = open_database(directory.path().join("worker-cancel.db")).unwrap();
    let mut checks = 0;
    let report = run_local_research_cancellable(
        &conn,
        "SQLite persistent conversation memory research",
        &LocalResearchPolicy::default(),
        || {
            checks += 1;
            Ok(checks > 1)
        },
    )
    .unwrap();

    assert!(report.cancelled);
    assert_eq!(report.queries_executed, 1);
}

#[test]
fn worker_rejects_limits_that_exceed_its_resource_profile() {
    let policy = LocalResearchWorkerPolicy {
        research: LocalResearchPolicy {
            max_records: 4,
            ..LocalResearchPolicy::default()
        },
        ..LocalResearchWorkerPolicy::default()
    };
    assert!(policy.validate().is_err());
}
