
    #[test]
    fn parses_http_content_length_response() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\n{\"ok\":1}";
        let (status, body) = parse_http_response(raw).unwrap();
        assert_eq!(status, 200);
        assert_eq!(body, br#"{"ok":1}"#);
    }

    #[test]
    fn parses_chunked_http_response() {
        let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\ntest\r\n0\r\n\r\n";
        let (status, body) = parse_http_response(raw).unwrap();
        assert_eq!(status, 200);
        assert_eq!(body, b"test");
    }

    #[test]
    fn extracts_assistant_message() {
        let raw = br#"{"choices":[{"message":{"role":"assistant","content":"Hola desde Qwen"}}]}"#;
        assert_eq!(extract_assistant_content(raw).unwrap(), "Hola desde Qwen");
    }

    #[test]
    fn rejects_empty_assistant_response() {
        let raw = br#"{ "choices": [{ "message": { "role": "assistant", "content": "" } }] }"#;
        assert!(extract_assistant_content(raw).is_err());
    }

    #[test]
    fn retrieval_terms_drop_question_words_and_keep_searchable_terms() {
        assert_eq!(
            retrieval_terms("¿Qué idioma debo usar para responderme en español?"),
            vec!["idioma", "usar", "responderme", "español"]
        );
    }
    #[test]
    fn retrieval_terms_keep_late_exact_identifiers_for_memory_lookup() {
        let terms = retrieval_terms(
            "¿Qué significa memoria persistente? Repite literalmente MEMORYPROBE2026 y explica por qué se relaciona con la pregunta anterior."
        );
        assert!(terms.iter().any(|term| term == "MEMORYPROBE2026"));
        assert!(terms.len() > 5);
    }

    #[test]
    fn recent_history_intent_detects_last_conversation_questions() {
        assert!(is_recent_history_query("¿Qué fue lo último que hablamos?"));
        assert!(is_recent_history_query("Recuerda nuestra conversación anterior"));
        assert!(!is_recent_history_query("Explícame qué es memoria persistente"));
    }

    #[test]
    fn retrieval_terms_prioritize_exact_alphanumeric_identifiers() {
        let terms = retrieval_terms(
            "¿Qué significa memoria persistente? Repite literalmente MEMORYPROBE2026 y COBALTO731."
        );
        assert_eq!(terms.first().map(String::as_str), Some("MEMORYPROBE2026"));
        assert!(terms.iter().any(|term| term == "COBALTO731"));
        assert!(terms.iter().any(|term| term == "COBALTO-731"));
        assert!(terms.len() > 5);
    }

    #[test]
    fn chat_assembly_keeps_exactly_one_system_message_at_the_beginning() {
        let history = vec![
            ChatMessage::new("user", "Hola"),
            ChatMessage::new("assistant", "Hola, ¿qué tal?"),
        ];
        let messages = assemble_chat_messages(
            ChatMessage::new("system", "Instrucciones principales"),
            vec![
                ChatMessage::new("system", "Memoria verificada"),
                ChatMessage::new("system", "Episodios no verificados"),
            ],
            &history,
            "¿Qué recuerdas?",
        )
        .unwrap();

        assert_eq!(messages.first().unwrap().role, "system");
        assert_eq!(messages.iter().filter(|message| message.role == "system").count(), 1);
        assert!(messages[0].content.contains("Instrucciones principales"));
        assert!(messages[0].content.contains("Memoria verificada"));
        assert!(messages[0].content.contains("Episodios no verificados"));
        assert_eq!(messages[1].role, "user");
        assert_eq!(messages[2].role, "assistant");
        assert_eq!(messages[3].role, "user");
        assert_eq!(messages[3].content, "¿Qué recuerdas?");
    }

    #[test]
    fn chat_assembly_rejects_non_system_retrieval_context() {
        let result = assemble_chat_messages(
            ChatMessage::new("system", "Instrucciones"),
            vec![ChatMessage::new("user", "unexpected role")],
            &[],
            "Hola",
        );
        assert!(result.is_err());
    }


    #[test]
    fn retrieves_same_session_episode_with_natural_language_question() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("primus-test.db");
        let conn = primus::open_database(database).unwrap();

        persist_chat_turn(
            &conn,
            "Recuerda esta palabra de prueba: NARANJA-731.",
            "La palabra de prueba es NARANJA-731.",
        );

        let context = build_context_messages(
            &conn,
            "¿Qué palabra te dije que recordaras?",
        )
        .unwrap();
        assert!(
            context.iter().any(|message| message.content.contains("NARANJA-731")),
            "same-session retrieval context must include the saved test marker"
        );
    }

    #[test]
    fn retrieves_previous_conversation_episode_by_temporal_intent() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("primus-test.db");
        let conn = primus::open_database(database).unwrap();

        persist_chat_turn(
            &conn,
            "Recuerda esta palabra de prueba: NARANJA-731.",
            "La palabra de prueba es NARANJA-731.",
        );

        let context = build_context_messages(
            &conn,
            "¿Qué palabra de prueba te dije en la conversación anterior?",
        )
        .unwrap();
        assert!(
            context.iter().any(|message| message.content.contains("NARANJA-731")),
            "previous-conversation retrieval must include the most recent saved episode"
        );
    }


    #[test]
    fn system_prompt_requires_user_supplied_research_and_forbids_autonomous_search() {
        let prompt = make_system_prompt().content;
        assert!(prompt.contains("solicita la información al usuario y espera"));
        assert!(prompt.contains("Está prohibido buscar por tu cuenta"));
        assert!(prompt.contains("La curiosidad solo puede solicitar información"));
        assert!(prompt.contains("No accedes directamente a SQLite"));
        assert!(prompt.contains("guarda cada intercambio como episodio en SQLite"));
        assert!(prompt.contains("episodios de conversación solo son testimonios"));
        assert!(prompt.contains("Nunca transformes un recuerdo conversacional en una afirmación factual"));
    }

    #[test]
    fn retrieves_recent_episodes_for_referential_questions_without_topic_terms() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("primus-test.db");
        let conn = primus::open_database(database).unwrap();

        persist_chat_turn(
            &conn,
            "Acordamos conservar la memoria local de PRIMUS en SQLite: REFERENCIA-PRIMUS-204.",
            "Sí, mantendremos esa memoria local. REFERENCIA-PRIMUS-204.",
        );

        let context = build_context_messages(&conn, "¿Eso ya lo hablamos?").unwrap();
        assert!(
            context.iter().any(|message| message.content.contains("REFERENCIA-PRIMUS-204")),
            "a referential question must receive recent conversation context even without topic keywords"
        );
    }

    #[test]
    fn automatically_checks_related_history_for_an_ordinary_topic_question() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("primus-test.db");
        let conn = primus::open_database(database).unwrap();

        persist_chat_turn(
            &conn,
            "Configuramos el instalador de PRIMUS para Windows y acordamos incluir el botón Detener modelo.",
            "El instalador incluirá el botón Detener modelo para poder cambiar hilos y contexto.",
        );
        persist_chat_turn(
            &conn,
            "Hoy hablamos de otra cosa completamente distinta: recetas de cocina.",
            "La conversación de hoy fue sobre recetas.",
        );

        let context = build_context_messages(
            &conn,
            "¿Cómo dejamos el instalador de PRIMUS para Windows?",
        )
        .unwrap();
        assert!(
            context.iter().any(|message| message.content.contains("botón Detener modelo")),
            "ordinary topic questions must search earlier matching episodes, not only the latest turn"
        );
    }

    #[test]
    fn recalls_persisted_user_information_after_database_reopen() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("primus-test.db");

        {
            let conn = primus::open_database(&database).unwrap();
            persist_chat_turn(
                &conn,
                "Recuerda este código personal de prueba: RECUERDO-8842.",
                "He guardado en el episodio el código RECUERDO-8842.",
            );
        }

        let reopened = primus::open_database(&database).unwrap();
        let context = build_context_messages(
            &reopened,
            "¿Qué código de prueba te pedí que recordaras?",
        )
        .unwrap();
        assert!(
            context.iter().any(|message| message.content.contains("RECUERDO-8842")),
            "a new database connection must retrieve the previous session's saved conversation"
        );
    }

    #[test]
    fn history_intent_recognizes_deictic_and_recall_phrases() {
        assert!(is_recent_history_query("¿Eso ya lo hablamos?"));
        assert!(is_recent_history_query("¿Qué me dijiste anteriormente?"));
        assert!(is_recent_history_query("Retomemos lo que hablamos sobre PRIMUS."));
        assert!(!is_recent_history_query("Explícame cómo funciona SQLite."));
    }

    #[test]
    fn retrieves_recent_candidate_episode_for_a_paraphrase_without_shared_terms() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("primus-test.db");
        let conn = primus::open_database(database).unwrap();

        persist_chat_turn(
            &conn,
            "El identificador asignado a la rutina de archivado es LUMBRE-9.",
            "Queda registrado el identificador LUMBRE-9 para la rutina de archivado.",
        );

        let context = build_context_messages(&conn, "¿Cómo bautizamos esa pieza?").unwrap();
        assert!(
            context.iter().any(|message| message.content.contains("LUMBRE-9")),
            "when lexical search has no shared terms, recent episodes should be supplied as bounded candidates"
        );
        assert!(
            context.iter().any(|message| message.content.contains("Candidatos de conversaciones recientes sin coincidencia textual")),
            "the model must be told this is candidate context, not a confirmed topic match"
        );
    }

    #[test]
    fn matching_old_topic_does_not_add_unrelated_recent_candidate_context() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("primus-test.db");
        let conn = primus::open_database(database).unwrap();

        persist_chat_turn(
            &conn,
            "Configuramos el instalador de PRIMUS para Windows y acordamos incluir el botón Detener modelo.",
            "El instalador incluirá el botón Detener modelo para poder cambiar hilos y contexto.",
        );
        persist_chat_turn(
            &conn,
            "Hoy hablamos de recetas de cocina y postres.",
            "La conversación reciente fue sobre recetas.",
        );

        let context = build_context_messages(
            &conn,
            "¿Cómo dejamos el instalador de PRIMUS para Windows?",
        )
        .unwrap();
        assert!(
            context.iter().any(|message| message.content.contains("botón Detener modelo")),
            "the older topic should be found by lexical retrieval"
        );
        assert!(
            !context.iter().any(|message| message.content.contains("Candidatos de conversaciones recientes sin coincidencia textual")),
            "a lexical match should avoid injecting unrelated recent episodes"
        );
    }

    #[test]
    fn explicit_memory_command_returns_exact_backend_confirmation() {
        let answer = build_memory_confirmation(
            "Memoriza exactamente este código: NARANJA-731. Es el identificador de prueba.",
        )
        .unwrap();

        assert_eq!(
            answer,
            "Entendido. Guardaré este dato en la memoria de conversación: «NARANJA-731»."
        );
    }

    #[test]
    fn remember_fact_command_preserves_the_user_supplied_statement() {
        let answer = build_memory_confirmation("Recuerda que mi perro se llama Rex.").unwrap();
        assert!(answer.contains("mi perro se llama Rex"));
    }

    #[test]
    fn recall_questions_are_not_misclassified_as_save_commands() {
        assert!(build_memory_confirmation("¿Recuerdas la palabra NARANJA-731?").is_none());
        assert!(build_memory_confirmation("Recuerda la palabra que te dije para el instalador.").is_none());
        assert!(build_memory_confirmation("¿Recuerda la palabra NARANJA-731?").is_none());
        assert!(build_memory_confirmation("Recuerda nuestra conversación anterior.").is_none());
        assert!(build_memory_confirmation("Recuerda lo que hablamos sobre PRIMUS.").is_none());
        assert!(build_memory_confirmation("Ten presente lo que hablamos de la instalación.").is_none());
        assert!(build_memory_confirmation("Guarda el archivo del instalador en Descargas.").is_none());
        assert!(build_memory_confirmation("En la nota aparece la palabra recuerda, seguida de un código.").is_none());
        assert!(build_memory_confirmation("Por favor, memoriza este código: NARANJA-731.").is_some());
    }

    #[test]
    fn deterministic_memory_confirmation_is_persisted_and_retrievable() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("primus-test.db");
        let conn = primus::open_database(database).unwrap();
        let input = "Memoriza exactamente este código: NARANJA-731.";
        let answer = build_memory_confirmation(input).unwrap();

        assert!(persist_chat_turn(&conn, input, &answer));
        let context = build_context_messages(
            &conn,
            "¿Qué código me pediste que recordara?",
        )
        .unwrap();

        assert!(
            context.iter().any(|message| message.content.contains("NARANJA-731")),
            "the backend-confirmed value must be present in retrieved SQLite episode context"
        );
    }

    #[test]
    fn attributes_identifier_returned_from_recent_episode_context() {
        let messages = vec![ChatMessage::new(
            "system",
            "Instrucciones.\n\nCandidatos de conversaciones recientes sin coincidencia textual.\n- Pregunta del usuario: El identificador acordado fue NARANJA-731.\nRespuesta de PRIMUS: NARANJA-731.",
        )];

        let answer = attribute_recalled_episode("NARANJA-731", &messages);
        assert_eq!(
            answer,
            "En el episodio de conversación anterior aparece el identificador «NARANJA-731». Este recuerdo refleja lo que se dijo; no confirma que el dato sea verdadero, esté verificado o sea único."
        );
    }

    #[test]
    fn episode_attribution_replaces_unsupported_verified_or_unique_claims() {
        let messages = vec![ChatMessage::new(
            "system",
            "Candidatos de conversaciones recientes sin coincidencia textual.\n- Pregunta del usuario: El código de la rutina es NARANJA-731.",
        )];

        let answer = attribute_recalled_episode(
            "NARANJA-731 es un dato verificado y el único código registrado.",
            &messages,
        );
        assert!(answer.starts_with("En el episodio de conversación anterior"));
        assert!(answer.contains("no confirma que el dato sea verdadero"));
        assert!(!answer.contains("dato verificado"));
        assert!(!answer.contains("único código registrado"));
    }

    #[test]
    fn episode_attribution_does_not_invent_identifiers_absent_from_episode_context() {
        let messages = vec![ChatMessage::new(
            "system",
            "Candidatos de conversaciones recientes sin coincidencia textual.\n- Pregunta del usuario: El código fue NARANJA-731.",
        )];

        let answer = attribute_recalled_episode("AZUL-999", &messages);
        assert_eq!(answer, "AZUL-999");
    }

    #[test]
    fn approved_fact_context_is_not_relabelled_as_a_conversation_episode() {
        let messages = vec![ChatMessage::new(
            "system",
            "Memoria PRIMUS con evidencias revisadas: código NARANJA-731.",
        )];

        let answer = attribute_recalled_episode("NARANJA-731", &messages);
        assert_eq!(answer, "NARANJA-731");
    }

    #[test]
    fn ordinary_answer_is_unchanged_when_episode_context_is_present() {
        let messages = vec![ChatMessage::new(
            "system",
            "Candidatos de conversaciones recientes sin coincidencia textual.\n- Hablamos del instalador de PRIMUS.",
        )];

        let answer = attribute_recalled_episode(
            "El instalador de PRIMUS usa Inno Setup.",
            &messages,
        );
        assert_eq!(answer, "El instalador de PRIMUS usa Inno Setup.");
    }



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
