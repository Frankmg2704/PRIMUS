#[derive(Debug, Clone, Copy)]
pub struct ChatOptions {
    pub threads: usize,
    pub context: usize,
    pub max_tokens: usize,
    pub timeout_secs: u64,
    pub delivery_words: usize,
    pub max_response_words: usize,
}

pub fn run_chat(
    conn: &Connection,
    model_path: &Path,
    server_override: Option<&Path>,
    options: ChatOptions,
) -> Result<()> {
    let ChatOptions {
        threads,
        context,
        max_tokens,
        timeout_secs,
        delivery_words,
        max_response_words,
    } = options;
    if !(1..=4).contains(&threads) {
        return Err(anyhow!(
            "--threads must be between 1 and 4 for this test profile"
        ));
    }
    if !(512..=8_192).contains(&context) {
        return Err(anyhow!("--context must be between 512 and 8192 tokens"));
    }
    if !(16..=512).contains(&max_tokens) || max_tokens >= context {
        return Err(anyhow!(
            "--max-tokens must be 16..512 and smaller than --context"
        ));
    }
    if !(30..=600).contains(&timeout_secs) {
        return Err(anyhow!("--timeout-secs must be between 30 and 600"));
    }
    if !(50..=1_000).contains(&delivery_words) {
        return Err(anyhow!("--delivery-words must be between 50 and 1000"));
    }
    if !(100..=3_000).contains(&max_response_words) || delivery_words > max_response_words {
        return Err(anyhow!("--max-response-words must be 100..3000 and at least --delivery-words"));
    }

    let model = validate_gguf(model_path)?;
    let server = resolve_server_path(server_override)?;
    println!("PRIMUS · Qwen3.5-0.8B · llama.cpp CPU");
    println!("Modelo: {}", model.display());
    println!("Hilos CPU: {threads} · Contexto: {context} · Máx. tokens/entrega: {max_tokens}");
    println!("Entregas: ~{delivery_words} palabras · Límite total: {max_response_words} palabras.");
    println!("Memoria conversacional: activa y persistente en SQLite.");

    let managed = start_server(&server, &model, threads, context)?;
    emit_desktop_event("MODEL_READY");
    let log_path = managed.log_path.clone();
    let address = managed.address.clone();
    println!("Servidor local iniciado. Escribe /ayuda para ver los comandos.");
    println!("Registro técnico: {}", log_path.display());

    let mut history = Vec::<ChatMessage>::new();
    let cancel_requested = Arc::new(AtomicBool::new(false));
    let exit_requested = Arc::new(AtomicBool::new(false));
    let (input_sender, input_receiver) = mpsc::channel::<String>();
    let reader_cancel = Arc::clone(&cancel_requested);
    let reader_exit = Arc::clone(&exit_requested);
    thread::spawn(move || {
        let stdin = io::stdin();
        let mut reader = stdin.lock();
        let mut line = String::new();
        loop {
            line.clear();
            let bytes = match reader.read_line(&mut line) {
                Ok(bytes) => bytes,
                Err(_) => break,
            };
            if bytes == 0 {
                break;
            }
            let command = line.trim().to_owned();
            match command.to_ascii_lowercase().as_str() {
                "/cancel" | "/cancelar" => {
                    reader_cancel.store(true, Ordering::SeqCst);
                }
                "/salir" | "/exit" | "/quit" => {
                    reader_exit.store(true, Ordering::SeqCst);
                    reader_cancel.store(true, Ordering::SeqCst);
                    break;
                }
                _ => {
                    if input_sender.send(command).is_err() {
                        break;
                    }
                }
            }
        }
    });

    loop {
        if exit_requested.load(Ordering::SeqCst) {
            break;
        }
        print!("\nTú> ");
        io::stdout().flush()?;
        let input = match input_receiver.recv() {
            Ok(input) => input,
            Err(_) => break,
        };
        if exit_requested.load(Ordering::SeqCst) {
            break;
        }
        let prompt = input.trim();
        if prompt.is_empty() {
            continue;
        }
        cancel_requested.store(false, Ordering::SeqCst);
        match prompt.to_ascii_lowercase().as_str() {
            "/salir" | "/exit" | "/quit" => break,
            "/ayuda" | "/help" => {
                println!("Comandos: /ayuda · /reiniciar · /salir");
                continue;
            }
            "/reiniciar" | "/reset" => {
                history.clear();
                println!("Contexto de esta sesión reiniciado. Los episodios guardados permanecen.");
                continue;
            }
            _ => {}
        }
        if prompt.chars().count() > MAX_INPUT_CHARS {
            println!("El mensaje supera el límite de {MAX_INPUT_CHARS} caracteres.");
            continue;
        }

        if let Some(answer) = build_memory_confirmation(prompt) {
            emit_desktop_event("GENERATION_STARTED");
            print!("PRIMUS> ");
            io::stdout().flush()?;

            if persist_chat_turn(conn, prompt, &answer) {
                println!("{answer}");
                history.push(ChatMessage::new("user", prompt));
                history.push(ChatMessage::new("assistant", answer));
                if history.len() > MAX_HISTORY_MESSAGES {
                    let remove = history.len() - MAX_HISTORY_MESSAGES;
                    history.drain(0..remove);
                }
            } else {
                println!("No pude guardar ese dato en la memoria local. Revisa el registro e inténtalo de nuevo.");
            }

            emit_desktop_event("GENERATION_FINISHED");
            continue;
        }

        let messages = assemble_chat_messages(
            make_system_prompt(),
            build_context_messages(conn, prompt)?,
            &history,
            prompt,
        )?;

        emit_desktop_event("GENERATION_STARTED");
        print!("PRIMUS> ");
        io::stdout().flush()?;
        let mut first_completion = true;
        let delivery_result = generate_bounded_response(
            &messages,
            DeliveryConfig {
                delivery_words,
                max_response_words,
                max_tokens_per_call: max_tokens,
                per_call_timeout: Duration::from_secs(timeout_secs),
                overall_timeout: Duration::from_secs(timeout_secs.saturating_mul(3).min(900)),
            },
            &cancel_requested,
            |request_messages, token_limit, call_timeout| {
                let mut completion = call_chat(
                    &address,
                    request_messages,
                    token_limit,
                    call_timeout,
                    &cancel_requested,
                )?;
                if first_completion {
                    completion.content = attribute_recalled_episode(
                        &completion.content,
                        &messages,
                        prompt,
                    );
                    first_completion = false;
                }
                Ok(completion)
            },
            |segment, index| {
                emit_desktop_event("GENERATION_SEGMENT");
                if index > 1 {
                    println!();
                }
                println!("{segment}");
            },
        );

        match delivery_result {
            Ok(result) => {
                if result.cancelled {
                    emit_desktop_event("GENERATION_CANCELLED");
                    println!("\n[PRIMUS] Respuesta detenida por el usuario.");
                }
                if result.limit_reached {
                    emit_desktop_event("GENERATION_LIMIT_REACHED");
                    println!("\n[PRIMUS] Se alcanzó un límite configurado para esta respuesta.");
                }
                if !result.cancelled {
                    if let Some(warning) = result.warning.as_deref() {
                        println!("\n[PRIMUS] {warning}");
                    }
                }
                if !result.answer.is_empty() {
                    history.push(ChatMessage::new("user", prompt));
                    history.push(ChatMessage::new("assistant", result.answer.clone()));
                    if history.len() > MAX_HISTORY_MESSAGES {
                        let remove = history.len() - MAX_HISTORY_MESSAGES;
                        history.drain(0..remove);
                    }
                    persist_chat_turn(conn, prompt, &result.answer);
                }
            }
            Err(error) => {
                println!("\nError de generación: {error:#}");
                println!("Puedes revisar el registro: {}", log_path.display());
            }
        }
        emit_desktop_event("GENERATION_FINISHED");
        cancel_requested.store(false, Ordering::SeqCst);
        if exit_requested.load(Ordering::SeqCst) {
            break;
        }
    }

    println!("\nCerrando el motor local de PRIMUS...");
    drop(managed);
    Ok(())
}

