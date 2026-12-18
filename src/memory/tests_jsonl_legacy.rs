#[test]
fn legacy_jsonl_v2_schema_v3_imports_into_current_schema_v4() {
    let temp = tempfile::tempdir().unwrap();
    let source_path = temp.path().join("source-v4.db");
    let current_path = temp.path().join("current-v3.jsonl");
    let legacy_path = temp.path().join("legacy-v2.jsonl");
    let imported_path = temp.path().join("legacy-v2-imported.db");

    let source = open_database(&source_path).unwrap();
    let claim = add_record(
        &source,
        "fact",
        "Legacy JSONL v2 claim remains available",
        "provisional",
        "test:legacy-v2",
        None,
    )
    .unwrap();
    export_jsonl_database(&source, &current_path).unwrap();
    drop(source);

    let raw = fs::read_to_string(&current_path).unwrap();
    let mut records = raw
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .collect::<Vec<_>>();
    let mut header = records.remove(0);
    let mut footer = records.pop().unwrap();
    let body = records
        .into_iter()
        .filter(|record| {
            let kind = record["type"].as_str().unwrap_or_default();
            !((kind == "schema_migration" && record["version"] == 4)
                || (kind == "audit_event"
                    && record["entity_type"] == "schema"
                    && record["entity_id"] == "4")
                || kind == "research_request"
                || kind == "research_request_event")
        })
        .collect::<Vec<_>>();

    header["format_version"] = serde_json::json!(2);
    header["schema_version"] = serde_json::json!(3);
    footer["counts"] = header["counts"].clone();
    for key in ["curiosity_research_requests", "curiosity_research_request_events"] {
        header["counts"].as_object_mut().unwrap().remove(key);
        footer["counts"].as_object_mut().unwrap().remove(key);
    }

    let count_keys = [
        ("schema_migrations", "schema_migration"),
        ("knowledge", "knowledge"),
        ("evidence", "evidence"),
        ("knowledge_evidence", "knowledge_evidence"),
        ("audit_events", "audit_event"),
        ("curiosity_sessions", "curiosity_session"),
        ("curiosity_jobs", "curiosity_job"),
        ("curiosity_cooldowns", "curiosity_cooldown"),
        ("curiosity_job_events", "curiosity_job_event"),
        ("curiosity_session_events", "curiosity_session_event"),
    ];
    for (count_key, record_type) in count_keys {
        let count = body
            .iter()
            .filter(|record| record["type"] == record_type)
            .count() as u64;
        header["counts"][count_key] = serde_json::json!(count);
        footer["counts"][count_key] = serde_json::json!(count);
    }

    let mut digest = Sha256State::new();
    for record in &body {
        let encoded = serde_json::to_vec(record).unwrap();
        digest.update(&encoded);
        digest.update(b"\n");
    }
    footer["sha256"] = serde_json::json!(digest.finish_hex());

    let mut legacy_lines = vec![serde_json::to_vec(&header).unwrap()];
    legacy_lines.extend(body.iter().map(|record| serde_json::to_vec(record).unwrap()));
    legacy_lines.push(serde_json::to_vec(&footer).unwrap());
    let mut bytes = Vec::new();
    for line in legacy_lines {
        bytes.extend_from_slice(&line);
        bytes.push(b'\n');
    }
    fs::write(&legacy_path, bytes).unwrap();

    import_jsonl_database(&legacy_path, &imported_path).unwrap();
    let imported = open_database(&imported_path).unwrap();
    assert_eq!(schema_version(&imported).unwrap(), 4);
    assert_eq!(
        get_record(&imported, &claim.id).unwrap().unwrap().text,
        "Legacy JSONL v2 claim remains available"
    );
    assert_eq!(
        imported
            .query_row("SELECT COUNT(*) FROM curiosity_research_requests", [], |row| row.get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        imported
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |row| row.get::<_, i64>(0))
            .unwrap(),
        4
    );
}

#[test]
fn jsonl_import_rejects_research_request_status_event_mismatch() {
    let temp = tempfile::tempdir().unwrap();
    let source_path = temp.path().join("research-source.db");
    let export_path = temp.path().join("research.jsonl");
    let tampered_path = temp.path().join("research-tampered.jsonl");
    let imported_path = temp.path().join("must-not-import-research.db");
    let tampered_actor_path = temp.path().join("research-tampered-actor.jsonl");
    let imported_actor_path = temp.path().join("must-not-import-research-actor.db");
    let tampered_trust_path = temp.path().join("research-tampered-trust.jsonl");
    let imported_trust_path = temp.path().join("must-not-import-research-trust.db");

    let source = open_database(&source_path).unwrap();
    let candidate = CuriosityCandidate {
        id: "tamper-candidate".to_owned(),
        dedupe_key: "tamper-request".to_owned(),
        question: "Provide the missing measurement.".to_owned(),
        origin: CandidateOrigin::BlockingUnknown,
        relevance: 0.8,
        uncertainty: 0.8,
        expected_learning_progress: 0.8,
        success_probability: 0.9,
        risk: 0.1,
        interruption_cost: 0.1,
        user_priority: 2,
        depth: 0,
        created_at_ms: 1_000,
        deadline_ms: 10_000,
        estimated_cost: CuriosityCost {
            compute_units: 10,
            wall_time_ms: 500,
            model_calls: 0,
            evidence_items: 0,
        },
    };
    let request = ResearchRequest::from_candidate(
        "tamper-request-1",
        &candidate,
        "The measurement is needed before a conclusion.",
        1_000,
        5_000,
    )
    .unwrap();
    create_research_request(&source, &request).unwrap();
    submit_research_request_response(
        &source,
        &request.id,
        "User response for request tamper validation.",
        2_000,
    )
    .unwrap();
    export_jsonl_database(&source, &export_path).unwrap();

    rewrite_jsonl_entity_field(
        &export_path,
        &tampered_path,
        "research_request",
        0,
        "status",
        "declined",
    );
    assert!(import_jsonl_database(&tampered_path, &imported_path).is_err());
    assert!(!imported_path.exists());

    // A decision event cannot be relabelled as a system action if the user
    // actually supplied the response. The recomputed JSONL digest is valid,
    // but the actor/status ledger is semantically inconsistent.
    rewrite_jsonl_entity_field(
        &export_path,
        &tampered_actor_path,
        "research_request_event",
        1,
        "actor",
        "system",
    );
    assert!(import_jsonl_database(&tampered_actor_path, &imported_actor_path).is_err());
    assert!(!imported_actor_path.exists());

    // The digest may be correct while the trust label has been forged.
    rewrite_jsonl_entity_field(
        &export_path,
        &tampered_trust_path,
        "research_request_event",
        1,
        "trust_state",
        "curated",
    );
    assert!(import_jsonl_database(&tampered_trust_path, &imported_trust_path).is_err());
    assert!(!imported_trust_path.exists());
}

