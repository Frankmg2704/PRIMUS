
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
    fn system_prompt_requires_user_supplied_research_and_forbids_autonomous_search() {
        let prompt = make_system_prompt().content;
        assert!(prompt.contains("formula una solicitud concreta al usuario"));
        assert!(prompt.contains("espera a que te proporcione la información"));
        assert!(prompt.contains("Está prohibido buscar por tu cuenta"));
        assert!(prompt.contains("La curiosidad solo puede solicitar información"));
    }
