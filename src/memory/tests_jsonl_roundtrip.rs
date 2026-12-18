use crate::curiosity::{
    create_research_request, get_research_request, list_research_request_events,
    submit_research_request_response, CandidateOrigin, CuriosityCandidate, CuriosityCost,
    ResearchRequest, ResearchRequestStatus,
};

    #[test]
    fn jsonl_line_reader_enforces_limit_before_extending_buffer() {
        let oversized = vec![b'x'; MAX_JSONL_LINE_BYTES + 1];
        let mut reader = std::io::Cursor::new(oversized);
        let mut buffer = Vec::new();

        let error = read_jsonl_line(&mut reader, &mut buffer).unwrap_err();
        assert!(error.to_string().contains("2 MiB limit"));
        assert!(buffer.is_empty());
    }

    #[test]
    fn jsonl_line_reader_rejects_missing_final_lf() {
        let mut reader = std::io::Cursor::new(b"{\"type\":\"footer\"}".to_vec());
        let mut buffer = Vec::new();

        let error = read_jsonl_line(&mut reader, &mut buffer).unwrap_err();
        assert!(error.to_string().contains("end every record with LF"));
    }

    #[test]
    fn jsonl_round_trip_preserves_claims_evidence_audit_and_retrieval() {
        let source_dir = tempfile::tempdir().unwrap();
        let export_dir = tempfile::tempdir().unwrap();
        let import_dir = tempfile::tempdir().unwrap();
        let source_path = source_dir.path().join("source.db");
        let export_path = export_dir.path().join("primus-export.jsonl");
        let imported_path = import_dir.path().join("primus-imported.db");

        let source = open_database(&source_path).unwrap();
        let request_candidate = CuriosityCandidate {
            id: "jsonl-research-candidate".to_owned(),
            dedupe_key: "jsonl-research-request".to_owned(),
            question: "¿Cuál es la versión exacta que falta confirmar?".to_owned(),
            origin: CandidateOrigin::BlockingUnknown,
            relevance: 0.8,
            uncertainty: 0.7,
            expected_learning_progress: 0.9,
            success_probability: 0.85,
            risk: 0.1,
            interruption_cost: 0.1,
            user_priority: 3,
            depth: 0,
            created_at_ms: 1_000,
            deadline_ms: 10_000,
            estimated_cost: CuriosityCost {
                compute_units: 100,
                wall_time_ms: 1_000,
                model_calls: 1,
                evidence_items: 0,
            },
        };
        let research_request = ResearchRequest::from_candidate(
            "jsonl-research-request-1",
            &request_candidate,
            "A missing detail blocks a reliable conclusion.",
            1_000,
            5_000,
        )
        .unwrap();
        create_research_request(&source, &research_request).unwrap();
        assert!(submit_research_request_response(
            &source,
            &research_request.id,
            "El dato aportado sigue siendo no confiable.",
            2_000,
        )
        .unwrap());

        let supported = add_record(
            &source,
            "fact",
            "JSONL supported citrus claim is preserved",
            "verified",
            "legacy:jsonl-supported",
            None,
        )
        .unwrap();
        let supporting = add_evidence(
            &source,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Document,
                source_family: "jsonl-primary-source".to_owned(),
                locator: Some("local:jsonl-primary".to_owned()),
                title: Some("JSONL primary source".to_owned()),
                content_sha256: Some(
                    "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".to_owned(),
                ),
                excerpt: Some("A source excerpt for export/import.".to_owned()),
                observed_at: Some(1_700_000_000),
            },
        )
        .unwrap();
        link_evidence(
            &source,
            &supported.id,
            &supporting.id,
            EvidenceRelation::Supports,
        )
        .unwrap();
        review_evidence(
            &source,
            &supporting.id,
            EvidenceTrustZone::Curated,
            "Reviewed before JSONL export.",
        )
        .unwrap();

        let corroborated = add_record(
            &source,
            "fact",
            "JSONL corroborated mango claim is preserved",
            "provisional",
            "legacy:jsonl-corroborated",
            None,
        )
        .unwrap();
        for (family, relation) in [
            ("jsonl-family-a", EvidenceRelation::Supports),
            ("jsonl-family-b", EvidenceRelation::Supports),
        ] {
            let item = add_evidence(
                &source,
                &EvidenceInput {
                    origin_type: EvidenceOrigin::Web,
                    source_family: family.to_owned(),
                    locator: None,
                    title: Some(family.to_owned()),
                    content_sha256: None,
                    excerpt: None,
                    observed_at: None,
                },
            )
            .unwrap();
            link_evidence(&source, &corroborated.id, &item.id, relation).unwrap();
            review_evidence(
                &source,
                &item.id,
                EvidenceTrustZone::Curated,
                "Reviewed as an independent source family.",
            )
            .unwrap();
        }

        let contested = add_record(
            &source,
            "fact",
            "JSONL contested papaya claim is preserved",
            "provisional",
            "legacy:jsonl-contested",
            None,
        )
        .unwrap();
        for (family, relation) in [
            ("jsonl-contested-support", EvidenceRelation::Supports),
            ("jsonl-contested-counter", EvidenceRelation::Contradicts),
        ] {
            let item = add_evidence(
                &source,
                &EvidenceInput {
                    origin_type: EvidenceOrigin::Document,
                    source_family: family.to_owned(),
                    locator: None,
                    title: None,
                    content_sha256: None,
                    excerpt: None,
                    observed_at: None,
                },
            )
            .unwrap();
            link_evidence(&source, &contested.id, &item.id, relation).unwrap();
            review_evidence(
                &source,
                &item.id,
                EvidenceTrustZone::Curated,
                "Reviewed for the contested JSONL claim.",
            )
            .unwrap();
        }

        let refuted = add_record(
            &source,
            "fact",
            "JSONL refuted guava claim is preserved",
            "provisional",
            "legacy:jsonl-refuted",
            None,
        )
        .unwrap();
        let counter = add_evidence(
            &source,
            &EvidenceInput {
                origin_type: EvidenceOrigin::Document,
                source_family: "jsonl-refutation-source".to_owned(),
                locator: None,
                title: None,
                content_sha256: None,
                excerpt: None,
                observed_at: None,
            },
        )
        .unwrap();
        link_evidence(
            &source,
            &refuted.id,
            &counter.id,
            EvidenceRelation::Contradicts,
        )
        .unwrap();
        review_evidence(
            &source,
            &counter.id,
            EvidenceTrustZone::Curated,
            "Reviewed counter-evidence.",
        )
        .unwrap();
        set_claim_refuted(&source, &refuted.id, "Accepted counter-evidence.").unwrap();

        let predecessor = add_record(
            &source,
            "fact",
            "JSONL predecessor fact",
            "provisional",
            "legacy:jsonl-predecessor",
            None,
        )
        .unwrap();
        let successor = add_record(
            &source,
            "fact",
            "JSONL successor fact",
            "verified",
            "legacy:jsonl-successor",
            Some(&predecessor.id),
        )
        .unwrap();

        let candidate = add_record(
            &source,
            "question",
            "JSONL unsupported candidate question",
            "hypothesis",
            "legacy:jsonl-candidate",
            None,
        )
        .unwrap();

        let before_counts = jsonl_counts(&source).unwrap();
        let before_rowid: i64 = source
            .query_row(
                "SELECT rowid FROM knowledge WHERE id = ?1",
                [&supported.id],
                |row| row.get(0),
            )
            .unwrap();

        export_jsonl_database(&source, &export_path).unwrap();
        assert!(export_path.is_file());
        assert!(export_jsonl_database(&source, &export_path).is_err());
        drop(source);

        import_jsonl_database(&export_path, &imported_path).unwrap();
        let imported = open_database(&imported_path).unwrap();

        assert_eq!(jsonl_counts(&imported).unwrap(), before_counts);
        assert_eq!(schema_version(&imported).unwrap(), 4);
        assert_eq!(integrity_check(&imported).unwrap(), "ok");

        let restored_request = get_research_request(
            &imported,
            &research_request.id,
            3_000,
        )
        .unwrap()
        .unwrap();
        assert_eq!(restored_request.status, ResearchRequestStatus::Supplied);
        assert_eq!(restored_request.version, 2);
        let restored_request_events =
            list_research_request_events(&imported, &research_request.id).unwrap();
        assert_eq!(restored_request_events.len(), 2);
        assert_eq!(restored_request_events[0].event_type, "request_created");
        assert_eq!(restored_request_events[1].event_type, "request_supplied");
        let submission: serde_json::Value =
            serde_json::from_str(&restored_request_events[1].details_json).unwrap();
        assert_eq!(
            submission["response_text"],
            "El dato aportado sigue siendo no confiable."
        );
        assert_eq!(submission["trust_state"], "untrusted");

        assert_eq!(
            get_record(&imported, &supported.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Supported
        );
        assert_eq!(
            get_record(&imported, &corroborated.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Corroborated
        );
        assert_eq!(
            get_record(&imported, &contested.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Contested
        );
        assert_eq!(
            get_record(&imported, &refuted.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Refuted
        );
        assert_eq!(
            get_record(&imported, &predecessor.id)
                .unwrap()
                .unwrap()
                .lifecycle_state,
            MemoryLifecycle::Superseded
        );
        assert_eq!(
            get_record(&imported, &successor.id)
                .unwrap()
                .unwrap()
                .supersedes_id
                .as_deref(),
            Some(predecessor.id.as_str())
        );
        assert_eq!(
            get_record(&imported, &candidate.id)
                .unwrap()
                .unwrap()
                .support_state,
            ClaimSupport::Candidate
        );

        let imported_rowid: i64 = imported
            .query_row(
                "SELECT rowid FROM knowledge WHERE id = ?1",
                [&supported.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(imported_rowid, before_rowid);

        let linked = list_evidence_for_claim(&imported, &supported.id).unwrap();
        assert_eq!(linked.len(), 1);
        assert_eq!(linked[0].evidence.trust_zone, EvidenceTrustZone::Curated);
        assert_eq!(
            linked[0].evidence.content_sha256.as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );

        assert_eq!(
            search_answerable_records(&imported, "supported citrus claim", 10)
                .unwrap()
                .len(),
            1
        );
        assert!(
            search_answerable_records(&imported, "contested papaya claim", 10)
                .unwrap()
                .is_empty()
        );
        assert!(
            search_answerable_records(&imported, "refuted guava claim", 10)
                .unwrap()
                .is_empty()
        );
        let audit_count: i64 = imported
            .query_row("SELECT COUNT(*) FROM audit_events", [], |row| row.get(0))
            .unwrap();
        assert_eq!(audit_count as u64, before_counts.audit_events);
    }



#[test]
fn legacy_jsonl_v1_schema_v2_imports_into_current_schema_v4() {
    let temp = tempfile::tempdir().unwrap();
    let source_path = temp.path().join("legacy-source.db");
    let legacy_path = temp.path().join("legacy-v1.jsonl");
    let imported_path = temp.path().join("legacy-imported.db");
    let source = open_database(&source_path).unwrap();
    add_record(
        &source,
        "fact",
        "legacy claim preserved through v1 import",
        "verified",
        "legacy:jsonl-v1-claim",
        None,
    )
    .unwrap();
    let current_path = temp.path().join("current-v2.jsonl");
    export_jsonl_database(&source, &current_path).unwrap();

    let raw = std::fs::read_to_string(&current_path).unwrap();
    let mut lines: Vec<String> = raw.lines().map(str::to_owned).collect();
    let mut header: serde_json::Value = serde_json::from_str(&lines[0]).unwrap();
    let mut footer: serde_json::Value =
        serde_json::from_str(lines.last().unwrap()).unwrap();
    header["format_version"] = serde_json::json!(1);
    header["schema_version"] = serde_json::json!(2);
    for key in [
        "curiosity_sessions",
        "curiosity_jobs",
        "curiosity_cooldowns",
        "curiosity_job_events",
        "curiosity_session_events",
        "curiosity_research_requests",
        "curiosity_research_request_events",
    ] {
        header["counts"].as_object_mut().unwrap().remove(key);
        footer["counts"].as_object_mut().unwrap().remove(key);
    }
    header["counts"]["schema_migrations"] = serde_json::json!(2);
    footer["counts"]["schema_migrations"] = serde_json::json!(2);
    header["counts"]["audit_events"] = serde_json::json!(2);
    footer["counts"]["audit_events"] = serde_json::json!(2);

    let mut middle = Vec::new();
    let footer_index = lines.len() - 1;
    for line in lines.drain(1..footer_index) {
        let value: serde_json::Value = serde_json::from_str(&line).unwrap();
        if (value["type"] == "schema_migration" && value["version"] == 3)
            || (value["type"] == "schema_migration" && value["version"] == 4)
            || (value["type"] == "audit_event"
                && value["entity_type"] == "schema"
                && matches!(value["entity_id"].as_str(), Some("3") | Some("4")))
        {
            continue;
        }
        middle.push(line);
    }
    let mut digest = Sha256State::new();
    for line in &middle {
        digest.update(line.as_bytes());
        digest.update(b"\n");
    }
    footer["sha256"] = serde_json::json!(digest.finish_hex());
    let mut legacy_lines = vec![serde_json::to_string(&header).unwrap()];
    legacy_lines.extend(middle);
    legacy_lines.push(serde_json::to_string(&footer).unwrap());
    std::fs::write(&legacy_path, format!("{}\n", legacy_lines.join("\n"))).unwrap();

    import_jsonl_database(&legacy_path, &imported_path).unwrap();
    let imported = open_database(&imported_path).unwrap();
    assert_eq!(schema_version(&imported).unwrap(), 4);
    let preserved_text: String = imported
        .query_row(
            "SELECT text FROM knowledge WHERE source = 'legacy:jsonl-v1-claim'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(preserved_text, "legacy claim preserved through v1 import");
    let curiosity_sessions: i64 = imported
        .query_row("SELECT COUNT(*) FROM curiosity_sessions", [], |row| row.get(0))
        .unwrap();
    assert_eq!(curiosity_sessions, 0);
}
