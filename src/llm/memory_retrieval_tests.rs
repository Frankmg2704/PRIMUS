#[test]
fn retrieval_token_folding_normalizes_spanish_diacritics() {
    assert_eq!(fold_retrieval_token("Configuración"), "configuracion");
    assert_eq!(fold_retrieval_token("NIÑO"), "nino");
    assert_eq!(fold_retrieval_token("ÚLTIMA"), "ultima");
}

#[test]
fn ranked_memory_retrieval_finds_an_older_relevant_episode_beyond_the_latest_two() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("primus-ranked-memory.db");
    let conn = primus::open_database(database).unwrap();

    let marker = "INSTALADOR-ANTIGUO-44";
    persist_chat_turn(
        &conn,
        "Configuramos el instalador de PRIMUS para Windows con el botón detener. INSTALADOR-ANTIGUO-44.",
        "Acordamos que el instalador de Windows conservaría la memoria y permitiría detener el modelo. INSTALADOR-ANTIGUO-44.",
    );
    let updated = conn
        .execute(
            "UPDATE knowledge SET created_at = 1000 WHERE source = ?1 AND instr(text, ?2) > 0",
            rusqlite::params![CHAT_SOURCE, marker],
        )
        .unwrap();
    assert_eq!(updated, 1);

    for index in 0..8 {
        let recent_marker = format!("DISTRACTOR-WINDOWS-{index}");
        persist_chat_turn(
            &conn,
            &format!("Hoy hablamos de jardinería y plantas. {recent_marker}."),
            &format!("La conversación reciente trató sobre riego y semillas. {recent_marker}."),
        );
        let updated = conn
            .execute(
                "UPDATE knowledge SET created_at = ?1 WHERE source = ?2 AND instr(text, ?3) > 0",
                rusqlite::params![2_000 + index, CHAT_SOURCE, recent_marker],
            )
            .unwrap();
        assert_eq!(updated, 1);
    }

    let ranked = rank_recent_chat_episodes(
        &conn,
        "¿Qué acordamos sobre el instalador de Windows y el botón detener?",
        5,
    )
    .unwrap();

    assert!(!ranked.is_empty(), "the retrieval scan should produce candidates");
    assert!(
        ranked[0].text.contains(marker),
        "the older episode matching several query terms should outrank newer one-term distractors"
    );
    assert!(ranked[0].score > 0.0);
}

#[test]
fn ranked_memory_retrieval_does_not_invent_a_match_when_no_terms_overlap() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("primus-no-match.db");
    let conn = primus::open_database(database).unwrap();

    persist_chat_turn(
        &conn,
        "Hablamos de recetas de cocina y de preparar pan.",
        "La receta llevaba harina, agua y levadura.",
    );

    let ranked = rank_recent_chat_episodes(
        &conn,
        "¿Qué acordamos sobre ZAFIRO QUANTUM?",
        5,
    )
    .unwrap();
    assert!(ranked.is_empty());
}

#[test]
fn ranked_memory_retrieval_is_bounded_to_a_small_number_of_candidates() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("primus-bounded-memory.db");
    let conn = primus::open_database(database).unwrap();

    for index in 0..12 {
        let marker = format!("BOUND-MARKER-{index}");
        persist_chat_turn(
            &conn,
            &format!("Hablamos de PRIMUS y del sistema de memoria. {marker}."),
            &format!("Seguiremos trabajando en PRIMUS. {marker}."),
        );
    }

    let ranked = rank_recent_chat_episodes(
        &conn,
        "¿Qué hablamos sobre PRIMUS y el sistema de memoria?",
        3,
    )
    .unwrap();
    assert_eq!(ranked.len(), 3);
    assert!(ranked.iter().all(|episode| episode.score > 0.0));
}
