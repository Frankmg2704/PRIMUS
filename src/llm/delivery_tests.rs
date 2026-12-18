    #[test]
    fn parses_finish_reason_for_stop_and_length() {
        let stopped = br#"{"choices":[{"message":{"content":"Listo."},"finish_reason":"stop"}]}"#;
        let limited = br#"{"choices":[{"message":{"content":"Sigue..."},"finish_reason":"length"}]}"#;
        let unknown = br#"{"choices":[{"message":{"content":"Tal vez."}}]}"#;
        assert_eq!(extract_chat_completion(stopped).unwrap().finish_reason, CompletionFinishReason::Stop);
        assert_eq!(extract_chat_completion(limited).unwrap().finish_reason, CompletionFinishReason::Length);
        assert_eq!(extract_chat_completion(unknown).unwrap().finish_reason, CompletionFinishReason::Unknown);
    }

    #[test]
    fn response_deliveries_preserve_text_and_respect_word_boundaries() {
        let input = "Uno dos tres cuatro cinco seis siete ocho nueve diez. Once doce trece catorce quince.";
        let chunks = split_response_deliveries(input, 10);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0], "Uno dos tres cuatro cinco seis siete ocho nueve diez.");
        assert_eq!(chunks[1], "Once doce trece catorce quince.");
        assert_eq!(chunks.iter().map(|chunk| count_response_words(chunk)).sum::<usize>(), 15);
    }

    #[test]
    fn response_overlap_removal_drops_repeated_continuation_prefix() {
        let previous = "uno dos tres cuatro cinco seis siete ocho nueve diez once doce";
        let next = "cinco seis siete ocho nueve diez once doce trece catorce quince";
        assert_eq!(remove_repeated_prefix(previous, next), "trece catorce quince");
    }

    #[test]
    fn continuation_context_is_compact_and_does_not_replay_full_history() {
        let history = [
            ChatMessage::new("system", "Instrucciones"),
            ChatMessage::new("user", "HISTORIAL_ANTERIOR"),
            ChatMessage::new("assistant", "RESPUESTA_ANTERIOR"),
            ChatMessage::new("user", "Explica un diseño largo con detalle."),
        ];
        let delivered = vec!["## Primera parte\nContenido ya entregado.".to_owned()];
        let next = compact_continuation_messages(
            "Reglas originales de PRIMUS.",
            "Explica un diseño largo con detalle.",
            &delivered,
            &delivered[0],
        );
        assert_eq!(next.len(), 2);
        assert!(next[0].content.contains("Reglas originales de PRIMUS."));
        assert!(next[0].content.contains('\n'));
        assert!(!next[0].content.contains("\\n"));
        assert!(!next[0].content.contains("Explica un diseño largo con detalle."));
        assert!(!next[0].content.contains("Primera parte"));
        assert!(next[1].content.contains("Explica un diseño largo con detalle."));
        assert!(next[1].content.contains("Primera parte"));
        assert!(!next.iter().any(|message| message.content.contains("HISTORIAL_ANTERIOR")));
        assert!(!next.iter().any(|message| message.content.contains("RESPUESTA_ANTERIOR")));
        assert_eq!(history.last().unwrap().content, "Explica un diseño largo con detalle.");
    }

    #[test]
    fn bounded_delivery_stops_after_model_reports_normal_completion() {
        let initial = vec![ChatMessage::new("user", "Responde brevemente.")];
        let mut calls = 0usize;
        let mut delivered = Vec::new();
        let result = generate_bounded_response(
            &initial,
            DeliveryConfig {
                delivery_words: 100,
                max_response_words: 200,
                max_tokens_per_call: 128,
                per_call_timeout: Duration::from_secs(10),
                overall_timeout: Duration::from_secs(20),
            },
            &AtomicBool::new(false),
            |_, _, _| {
                calls += 1;
                Ok(ChatCompletion {
                    content: "Respuesta terminada.".to_owned(),
                    finish_reason: CompletionFinishReason::Stop,
                })
            },
            |segment, index| delivered.push((index, segment.to_owned())),
        ).unwrap();
        assert_eq!(calls, 1);
        assert!(!result.limit_reached);
        assert_eq!(result.answer, "Respuesta terminada.");
        assert_eq!(delivered.len(), 1);
        assert_eq!(delivered[0].0, 1);
    }

    #[test]
    fn bounded_delivery_continues_only_after_length_finish_and_uses_compact_state() {
        let initial = vec![
            ChatMessage::new("system", "Instrucciones\n\nRETRIEVED_CONTEXT_INJECTION"),
            ChatMessage::new("user", "HISTORIAL_QUE_NO_DEBE_REPETIRSE"),
            ChatMessage::new("assistant", "RESPUESTA_ANTERIOR"),
            ChatMessage::new("user", "Explica la arquitectura con detalle."),
        ];
        let mut calls = 0usize;
        let mut second_prompt = Vec::new();
        let result = generate_bounded_response(
            &initial,
            DeliveryConfig {
                delivery_words: 100,
                max_response_words: 300,
                max_tokens_per_call: 128,
                per_call_timeout: Duration::from_secs(10),
                overall_timeout: Duration::from_secs(20),
            },
            &AtomicBool::new(false),
            |messages, _, _| {
                calls += 1;
                if calls == 1 {
                    Ok(ChatCompletion {
                        content: "Primera entrega con un cierre parcial.".to_owned(),
                        finish_reason: CompletionFinishReason::Length,
                    })
                } else {
                    second_prompt = messages.to_vec();
                    Ok(ChatCompletion {
                        content: "La continuación completa el tema.".to_owned(),
                        finish_reason: CompletionFinishReason::Stop,
                    })
                }
            },
            |_, _| {},
        ).unwrap();
        assert_eq!(calls, 2);
        assert!(result.answer.contains("Primera entrega"));
        assert!(result.answer.contains("La continuación"));
        assert!(second_prompt[0].content.contains("Instrucciones"));
        assert!(!second_prompt[0].content.contains("RETRIEVED_CONTEXT_INJECTION"));
        assert!(!second_prompt[0].content.contains("Primera entrega"));
        assert!(second_prompt[1].content.contains("Primera entrega"));
        assert!(second_prompt[1].content.contains("Explica la arquitectura con detalle."));
        assert!(!second_prompt.iter().any(|message| message.content.contains("HISTORIAL_QUE_NO_DEBE_REPETIRSE")));
        assert!(!second_prompt.iter().any(|message| message.content.contains("RESPUESTA_ANTERIOR")));
    }

    #[test]
    fn bounded_delivery_enforces_total_word_limit_even_if_model_returns_more() {
        let initial = vec![ChatMessage::new("user", "Dame una respuesta muy larga.")];
        let text = (0..240).map(|index| format!("palabra{index}")).collect::<Vec<_>>().join(" ");
        let result = generate_bounded_response(
            &initial,
            DeliveryConfig {
                delivery_words: 100,
                max_response_words: 150,
                max_tokens_per_call: 512,
                per_call_timeout: Duration::from_secs(10),
                overall_timeout: Duration::from_secs(20),
            },
            &AtomicBool::new(false),
            |_, _, _| Ok(ChatCompletion {
                content: text.clone(),
                finish_reason: CompletionFinishReason::Stop,
            }),
            |_, _| {},
        ).unwrap();
        assert_eq!(count_response_words(&result.answer), 150);
        assert!(result.limit_reached);
    }

    #[test]
    fn bounded_delivery_stops_conservatively_on_unknown_finish_reason() {
        let initial = vec![ChatMessage::new("user", "Continúa.")];
        let mut calls = 0usize;
        let result = generate_bounded_response(
            &initial,
            DeliveryConfig {
                delivery_words: 100,
                max_response_words: 300,
                max_tokens_per_call: 128,
                per_call_timeout: Duration::from_secs(10),
                overall_timeout: Duration::from_secs(20),
            },
            &AtomicBool::new(false),
            |_, _, _| {
                calls += 1;
                Ok(ChatCompletion {
                    content: "Contenido disponible.".to_owned(),
                    finish_reason: CompletionFinishReason::Unknown,
                })
            },
            |_, _| {},
        ).unwrap();
        assert_eq!(calls, 1);
        assert!(result.warning.unwrap().contains("no indicó"));
    }

    #[test]
    fn bounded_delivery_has_a_hard_cap_on_continuation_calls() {
        let initial = vec![ChatMessage::new("user", "Continúa indefinidamente.")];
        let mut calls = 0usize;
        let result = generate_bounded_response(
            &initial,
            DeliveryConfig {
                delivery_words: 100,
                max_response_words: 1200,
                max_tokens_per_call: 128,
                per_call_timeout: Duration::from_secs(10),
                overall_timeout: Duration::from_secs(20),
            },
            &AtomicBool::new(false),
            |_, _, _| {
                calls += 1;
                Ok(ChatCompletion {
                    content: format!("Entrega{calls}"),
                    finish_reason: CompletionFinishReason::Length,
                })
            },
            |_, _| {},
        ).unwrap();
        assert_eq!(calls, MAX_DELIVERY_CALLS);
        assert!(result.limit_reached);
    }

    #[test]
    fn bounded_delivery_respects_overall_deadline_before_starting_a_call() {
        let initial = vec![ChatMessage::new("user", "Responde.")];
        let mut calls = 0usize;
        let result = generate_bounded_response(
            &initial,
            DeliveryConfig {
                delivery_words: 100,
                max_response_words: 300,
                max_tokens_per_call: 128,
                per_call_timeout: Duration::from_secs(10),
                overall_timeout: Duration::ZERO,
            },
            &AtomicBool::new(false),
            |_, _, _| {
                calls += 1;
                Ok(ChatCompletion {
                    content: "No debería generarse.".to_owned(),
                    finish_reason: CompletionFinishReason::Stop,
                })
            },
            |_, _| {},
        ).unwrap();
        assert_eq!(calls, 0);
        assert!(result.limit_reached);
        assert!(result.warning.unwrap().contains("tiempo máximo"));
        assert!(result.answer.is_empty());
    }

    #[test]
    fn bounded_delivery_honors_cancellation_before_starting_another_call() {
        let initial = vec![ChatMessage::new("user", "Genera una respuesta extensa.")];
        let cancel = AtomicBool::new(true);
        let mut calls = 0usize;
        let result = generate_bounded_response(
            &initial,
            DeliveryConfig {
                delivery_words: 100,
                max_response_words: 300,
                max_tokens_per_call: 128,
                per_call_timeout: Duration::from_secs(10),
                overall_timeout: Duration::from_secs(20),
            },
            &cancel,
            |_, _, _| {
                calls += 1;
                Ok(ChatCompletion {
                    content: "No debería ejecutarse.".to_owned(),
                    finish_reason: CompletionFinishReason::Stop,
                })
            },
            |_, _| {},
        ).unwrap();
        assert_eq!(calls, 0);
        assert!(result.cancelled);
        assert!(result.answer.is_empty());
    }

    #[test]
    fn bounded_delivery_cancels_between_segments_and_keeps_delivered_text() {
        let initial = vec![ChatMessage::new("user", "Explica en varias entregas.")];
        let cancel = AtomicBool::new(false);
        let mut calls = 0usize;
        let result = generate_bounded_response(
            &initial,
            DeliveryConfig {
                delivery_words: 100,
                max_response_words: 300,
                max_tokens_per_call: 128,
                per_call_timeout: Duration::from_secs(10),
                overall_timeout: Duration::from_secs(20),
            },
            &cancel,
            |_, _, _| {
                calls += 1;
                Ok(ChatCompletion {
                    content: "Primera entrega ya visible para el usuario.".to_owned(),
                    finish_reason: CompletionFinishReason::Length,
                })
            },
            |_, _| cancel.store(true, Ordering::SeqCst),
        ).unwrap();
        assert_eq!(calls, 1);
        assert!(result.cancelled);
        assert!(result.answer.contains("Primera entrega"));
        assert_eq!(count_response_words(&result.answer), 7);
    }

    #[test]
    fn response_word_count_handles_spanish_punctuation_and_unicode() {
        let text = "¡Hola, mundo! ¿Qué tal estás? Café, acción y memoria.";
        assert_eq!(count_response_words(text), 9);
    }

    #[test]
    fn in_flight_http_generation_can_be_cancelled_without_waiting_for_timeout() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = [0u8; 1024];
            let _ = socket.read(&mut request);
            thread::sleep(Duration::from_millis(500));
        });

        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_writer = Arc::clone(&cancel);
        let canceller = thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            cancel_writer.store(true, Ordering::SeqCst);
        });
        let result = http_request_with_cancel(
            &address,
            "POST",
            "/v1/chat/completions",
            b"{}",
            Duration::from_secs(3),
            Some(&cancel),
        );
        assert!(result.unwrap_err().to_string().contains("cancelled"));
        canceller.join().unwrap();
        server.join().unwrap();
    }
