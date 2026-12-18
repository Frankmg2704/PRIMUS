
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
    assert!(prompt.contains("formula una solicitud concreta al usuario"));
    assert!(prompt.contains("espera a que te proporcione la información"));
    assert!(prompt.contains("Está prohibido buscar por tu cuenta"));
    assert!(prompt.contains("La curiosidad solo puede solicitar información"));
}
