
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
        assert!(is_recent_history_query("¿Ya hablamos de esa palabra?"));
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
    assert!(prompt.contains("formula una solicitud concreta al usuario"));
    assert!(prompt.contains("espera a que te proporcione la información"));
    assert!(prompt.contains("Está prohibido buscar por tu cuenta"));
    assert!(prompt.contains("La curiosidad solo puede solicitar información"));
    assert!(prompt.contains("Si preguntan si un tema ya se habló"));
    assert!(prompt.contains("confirma que ya se habló y resume qué se dijo"));
}

#[test]
fn spanish_plural_queries_expand_to_singular_memory_terms() {
    let terms = retrieval_search_terms(&retrieval_terms("¿Ya hablamos de modelos ligeros y servidores locales?"));
    assert!(terms.iter().any(|term| term == "modelos"));
    assert!(terms.iter().any(|term| term == "modelo"));
    assert!(terms.iter().any(|term| term == "ligeros"));
    assert!(terms.iter().any(|term| term == "ligero"));
}

#[test]
fn vague_reference_to_prior_conversation_loads_recent_episodes() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("primus-test.db");
    let conn = primus::open_database(database).unwrap();

    persist_chat_turn(
        &conn,
        "Hablamos del identificador TOPIC-QWEN-2048 para la prueba.",
        "El identificador TOPIC-QWEN-2048 quedó guardado en la conversación.",
    );

    assert!(is_recent_history_query("¿Ya hablamos de eso?"));
    let context = build_context_messages(&conn, "¿Ya hablamos de eso?").unwrap();
    assert!(
        context.iter().any(|message| message.content.contains("TOPIC-QWEN-2048")),
        "a vague reference must receive recent conversation episodes even without topic keywords"
    );
}

#[test]
fn ranks_topic_matches_above_generic_episode_hits() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("primus-test.db");
    let conn = primus::open_database(database).unwrap();

    persist_chat_turn(
        &conn,
        "La configuración general del proyecto tiene varias opciones.",
        "Comentamos la configuración de la ventana principal.",
    );
    persist_chat_turn(
        &conn,
        "La configuración de la aplicación permite guardar preferencias.",
        "La configuración queda guardada localmente.",
    );
    persist_chat_turn(
        &conn,
        "La configuración visual controla el tamaño de las ventanas.",
        "La configuración visual no cambia el motor.",
    );
    persist_chat_turn(
        &conn,
        "Acordamos que Qwen usaría 2 hilos de CPU y un contexto de 2048 tokens.",
        "La configuración acordada para Qwen es 2 hilos y contexto 2048.",
    );

    let context = build_context_messages(
        &conn,
        "¿Qué configuración acordamos para Qwen y cuántos hilos?",
    )
    .unwrap();
    let episode_context = context
        .iter()
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(episode_context.contains("Qwen"));
    assert!(episode_context.contains("2048"));
    assert!(episode_context.contains("2 hilos"));
}

#[test]
fn episodic_recall_survives_closing_and_reopening_database() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("primus-persistent-recall.db");
    {
        let conn = primus::open_database(&database).unwrap();
        persist_chat_turn(
            &conn,
            "Recuerda esta palabra de prueba: NARANJA-731.",
            "He guardado literalmente NARANJA-731 como palabra de prueba.",
        );
    }

    let reopened = primus::open_database(&database).unwrap();
    let context = build_context_messages(
        &reopened,
        "¿Qué palabra de prueba te pedí que recordaras en la conversación anterior?",
    )
    .unwrap();
    assert!(
        context.iter().any(|message| message.content.contains("NARANJA-731")),
        "recall after closing and reopening SQLite must include the exact user-provided marker"
    );
}


#[test]
fn recognizes_topic_when_user_asks_if_already_discussed_it() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("primus-topic-history.db");
    let conn = primus::open_database(database).unwrap();

    persist_chat_turn(
        &conn,
        "Recuerda esta palabra de prueba: NARANJA-731.",
        "La palabra de prueba que acordamos es NARANJA-731.",
    );

    let context = build_context_messages(&conn, "¿Ya hablamos de esa palabra?").unwrap();
    assert!(
        context.iter().any(|message| message.content.contains("NARANJA-731")),
        "topic-history intent should retrieve the prior episode even when the user paraphrases the question"
    );
}

