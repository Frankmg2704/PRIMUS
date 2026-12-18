pub fn run_chat(
    conn: &Connection,
    model_path: &Path,
    server_override: Option<&Path>,
    threads: usize,
    context: usize,
    max_tokens: usize,
    timeout_secs: u64,
) -> Result<()> {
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

    let model = validate_gguf(model_path)?;
    let server = resolve_server_path(server_override)?;
    println!("PRIMUS · Qwen3.5-0.8B · llama.cpp CPU");
    println!("Modelo: {}", model.display());
    println!("Hilos CPU: {threads} · Contexto: {context} · Máx. salida: {max_tokens}");
    println!("Memoria conversacional: activa y persistente en SQLite.");

    let managed = start_server(&server, &model, threads, context)?;
    emit_desktop_event("MODEL_READY");
    let log_path = managed.log_path.clone();
    let address = managed.address.clone();
    println!("Servidor local iniciado. Escribe /ayuda para ver los comandos.");
    println!("Registro técnico: {}", log_path.display());

    let mut history = Vec::<ChatMessage>::new();
    let stdin = io::stdin();
    let mut input = String::new();

    loop {
        print!("\nTú> ");
        io::stdout().flush()?;
        input.clear();
        let bytes = stdin.lock().read_line(&mut input)?;
        if bytes == 0 {
            break;
        }
        let prompt = input.trim();
        if prompt.is_empty() {
            continue;
        }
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
        match call_chat(
            &address,
            &messages,
            max_tokens,
            Duration::from_secs(timeout_secs),
        ) {
            Ok(answer) => {
                let answer = attribute_recalled_episode(&answer, &messages, prompt);
                println!("{answer}");
                history.push(ChatMessage::new("user", prompt));
                history.push(ChatMessage::new("assistant", answer.clone()));
                if history.len() > MAX_HISTORY_MESSAGES {
                    let remove = history.len() - MAX_HISTORY_MESSAGES;
                    history.drain(0..remove);
                }
                persist_chat_turn(conn, prompt, &answer);
            }
            Err(error) => {
                println!("\nError de generación: {error:#}");
                println!("Puedes revisar el registro: {}", log_path.display());
            }
        }
        emit_desktop_event("GENERATION_FINISHED");
    }

    println!("\nCerrando el motor local de PRIMUS...");
    drop(managed);
    Ok(())
}

