fn retrieval_terms(input: &str) -> Vec<String> {
    const STOP_WORDS: &[&str] = &[
        "que", "qué", "como", "cómo", "cuando", "cuándo", "donde", "dónde", "debo", "puedo",
        "quiero", "para", "por", "con", "sin", "una", "uno", "unos", "unas", "los", "las", "del",
        "desde", "sobre", "entre", "esto", "esta", "este", "eso", "esa", "ese", "mis", "sus",
        "tus", "nos", "the", "and", "for", "with", "from", "what", "when", "where", "which", "how",
        "can", "could", "would", "should", "your", "you", "my", "ya", "antes", "anterior",
        "anteriores", "anteriormente", "hablamos", "hablado", "habíamos", "habiamos", "había",
        "habia", "hemos", "conversamos", "conversado", "conversación", "conversacion",
        "mencionamos", "comentamos", "tratamos", "dijimos", "dijiste", "dije", "recuerdas",
        "recuerda", "recuerdo", "recordar", "recordaras", "tema", "alguna", "alguno", "vez",
        "último", "ultimo", "última", "ultima", "reciente", "recientes", "sesión", "sesion",
        "ayer", "hoy", "de", "el", "la", "un", "al", "y", "o",
    ];

    let terms = input
        .split(|character: char| !character.is_alphanumeric())
        .filter(|term| term.chars().count() >= 3)
        .filter(|term| !STOP_WORDS.contains(&term.to_ascii_lowercase().as_str()))
        .map(str::to_owned)
        .collect::<Vec<_>>();

    let mut identifiers = terms
        .iter()
        .filter(|term| {
            term.chars().any(|ch| ch.is_ascii_digit())
                && term.chars().any(|ch| ch.is_ascii_alphabetic())
        })
        .cloned()
        .collect::<Vec<_>>();

    // Normalize compact identifiers such as COBALTO731 into the same
    // hyphenated form that appears in user transcripts (COBALTO-731).
    for term in &terms {
        let boundary = term
            .find(|character: char| character.is_ascii_digit())
            .unwrap_or(term.len());
        if boundary >= 3 && boundary < term.len() {
            let (prefix, suffix) = term.split_at(boundary);
            if prefix.chars().all(|ch| ch.is_ascii_uppercase())
                && suffix.chars().all(|ch| ch.is_ascii_digit())
            {
                identifiers.push(format!("{prefix}-{suffix}"));
            }
        }
    }

    let words = input
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>();
    for pair in words.windows(2) {
        if pair[0].len() >= 3
            && pair[0].chars().all(|ch| ch.is_ascii_uppercase())
            && pair[1].chars().all(|ch| ch.is_ascii_digit())
        {
            identifiers.push(format!("{}-{}", pair[0], pair[1]));
        }
    }
    identifiers.sort_by_key(|term| (term.contains('-'), std::cmp::Reverse(term.len())));
    identifiers.dedup();

    let mut prioritized = identifiers;
    prioritized.extend(terms);
    let mut seen = HashSet::new();
    prioritized
        .into_iter()
        .filter(|term| seen.insert(term.to_ascii_lowercase()))
        .take(16)
        .collect()
}

fn retrieval_search_terms(terms: &[String]) -> Vec<String> {
    let mut expanded = Vec::new();
    let mut seen = HashSet::new();
    for term in terms {
        let lower = term.to_lowercase();
        if seen.insert(lower.clone()) {
            expanded.push(lower.clone());
        }

        // Normalize plural forms before clitic endings: "modelos" must
        // become "modelo", not "mode".
        let mut stem = lower.clone();
        if stem.ends_with("es") && stem.chars().count() > 5 {
            stem.truncate(stem.len() - 2);
        } else if stem.ends_with('s') && stem.chars().count() > 4 {
            stem.pop();
        } else {
            for suffix in ["lo", "la", "los", "las", "me", "te", "se"] {
                if stem.ends_with(suffix) && stem.chars().count() > suffix.chars().count() + 3 {
                    stem.truncate(stem.len() - suffix.len());
                    break;
                }
            }
        }
        if stem.chars().count() >= 3 && seen.insert(stem.clone()) {
            expanded.push(stem);
        }
    }
    expanded.truncate(24);
    expanded
}

fn score_memory_text(text: &str, terms: &[String]) -> usize {
    let words = text
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect::<HashSet<_>>();
    terms
        .iter()
        .filter(|term| words.contains(&term.to_lowercase()))
        .count()
}

fn make_system_prompt() -> ChatMessage {
    ChatMessage::new(
        "system",
        concat!(
            "Eres PRIMUS, un asistente local que responde en español por defecto. ",
            "Sé claro, honesto y suficientemente desarrollado. Adapta la extensión a la pregunta: ",
            "para preguntas amplias ofrece una explicación organizada; evita respuestas telegráficas. ",
            "Si no sabes algo, dilo y no inventes datos. Responde directamente, sin mostrar razonamiento interno. ",
            "No afirmes que tienes acceso a Internet, archivos, herramientas o acciones externas: ",
            "solo puedes conversar y consultar el contexto que PRIMUS te entrega. ",
            "Las memorias aprobadas pueden apoyar respuestas factuales; los episodios son contexto histórico ",
            "no verificado y no constituyen evidencia de que sus afirmaciones sean ciertas. ",
            "No afirmes que PRIMUS carece de memoria persistente: utiliza los episodios suministrados. ",
            "Si el usuario proporciona una palabra, nombre, código o preferencia para recordar, ",
            "confírmalo repitiéndolo literalmente; no lo rechaces porque no aparezca en un inventario externo. ",
            "Cuando pregunten qué dijo el usuario antes, consulta los episodios y, si contienen el dato exacto, ",
            "repítelo literalmente. Distingue recuperar lo dicho de verificar si es verdadero. ",
            "Si preguntan si un tema ya se habló, revisa los episodios relacionados y los recientes. ",
            "Si encuentras un episodio del mismo tema, confirma que ya se habló y resume qué se dijo; ",
            "no exijas que la pregunta use las mismas palabras. Si no hay evidencia en los episodios ",
            "recuperados, di que no puedes confirmarlo en esta consulta; no afirmes que nunca ocurrió. ",
            "Si no encuentras un episodio, di que no has podido recuperarlo en esta consulta; ",
            "no asegures que nunca existió o que no hay memoria. ",
            "Nunca conviertas una salida tuya en un hecho verificado por el mero hecho de haberla generado. ",
            "Si necesitas información externa o detectas una laguna, formula una solicitud concreta al usuario ",
            "y espera a que te proporcione la información. Está prohibido buscar por tu cuenta, abrir sitios web, ",
            "navegar, llamar buscadores, realizar peticiones HTTP, invocar herramientas externas ",
            "o iniciar trabajadores de investigación. ",
            "La curiosidad solo puede solicitar información; no concede permiso para buscarla. ",
            "La información recibida sigue sin estar verificada hasta pasar la revisión de evidencias de PRIMUS."
        ),
    )
}

fn build_context_messages(conn: &Connection, input: &str) -> Result<Vec<ChatMessage>> {
    let terms = retrieval_search_terms(&retrieval_terms(input));
    let mut messages = Vec::new();

    // Gather candidates from all query terms before selecting results. This
    // prevents generic words from filling the small context budget first.
    let mut trusted = Vec::new();
    let mut trusted_ids = HashSet::new();
    for term in &terms {
        for record in search_answerable_records(conn, term, 8)? {
            if trusted_ids.insert(record.id.clone()) {
                trusted.push(record);
            }
        }
    }
    trusted.sort_by(|left, right| {
        score_memory_text(&right.text, &terms)
            .cmp(&score_memory_text(&left.text, &terms))
            .then_with(|| right.created_at.cmp(&left.created_at))
    });
    trusted.truncate(4);

    if !trusted.is_empty() {
        let mut context = String::from(
            "Memoria PRIMUS con evidencias revisadas (solo los registros siguientes son recuperables como conocimiento admitido):\n",
        );
        for record in trusted {
            context.push_str(&format!(
                "- {} [tipo={}, soporte={}, fuente={}]\n",
                record.text,
                record.kind,
                record.support_state.as_str(),
                record.source
            ));
        }
        messages.push(ChatMessage::new("system", context));
    }

    let mut episodes = Vec::new();
    let mut episode_ids = HashSet::new();
    for term in &terms {
        for record in search_records(conn, term, 12)? {
            if record.kind == "episode"
                && record.source == CHAT_SOURCE
                && episode_ids.insert(record.id.clone())
            {
                episodes.push(record);
            }
        }
    }
    episodes.sort_by(|left, right| {
        score_memory_text(&right.text, &terms)
            .cmp(&score_memory_text(&left.text, &terms))
            .then_with(|| right.created_at.cmp(&left.created_at))
    });
    episodes.truncate(3);
    let mut episode_texts = episodes
        .iter()
        .map(|episode| episode.text.clone())
        .collect::<Vec<_>>();

    // Vague references such as "¿Ya hablamos de eso?" have no searchable
    // topic words. Supply recent episodes, but only after topic matches.
    if is_recent_history_query(input) && episodes.len() < 3 {
        let mut statement = conn.prepare(
            "SELECT id, text FROM knowledge
             WHERE kind = 'episode'
               AND source = ?1
               AND lifecycle_state = 'active'
             ORDER BY created_at DESC, id DESC
             LIMIT 8",
        )?;
        let recent = statement
            .query_map([CHAT_SOURCE], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut recent_count = 0;
        for (id, text) in recent {
            if episode_ids.insert(id) {
                episode_texts.push(text);
                recent_count += 1;
                if episode_texts.len() == 3 || recent_count == 3 {
                    break;
                }
            }
        }
    }

    if !episode_texts.is_empty() {
        let mut context = String::from(
            "Episodios de conversación recuperados. Son transcripciones no verificadas; úsalas para continuidad y para identificar lo que el usuario dijo, nunca como prueba de hechos:\n",
        );
        for episode in episode_texts {
            let excerpt = episode.chars().take(1_200).collect::<String>();
            context.push_str("- ");
            context.push_str(&excerpt);
            context.push('\n');
        }
        messages.push(ChatMessage::new("system", context));
    }

    Ok(messages)
}


fn is_recent_history_query(input: &str) -> bool {
    let normalized = input.to_lowercase();
    [
        "hablamos",
        "hemos hablado",
        "habíamos hablado",
        "habiamos hablado",
        "conversamos",
        "conversado",
        "comentamos",
        "mencionamos",
        "tratamos",
        "dijimos",
        "dijiste",
        "conversación anterior",
        "conversacion anterior",
        "sesión anterior",
        "sesion anterior",
        "ya hablamos",
        "ya conversamos",
        "lo que hablamos",
        "lo que conversamos",
        "de eso",
        "sobre eso",
        "ese tema",
        "lo anterior",
        "alguna vez",
    ]
    .iter()
    .any(|needle| normalized.contains(needle))
}

fn assemble_chat_messages(
    system: ChatMessage,
    context: Vec<ChatMessage>,
    history: &[ChatMessage],
    user_input: &str,
) -> Result<Vec<ChatMessage>> {
    if system.role != "system" {
        return Err(anyhow!("the primary chat instruction must use the system role"));
    }

    let mut combined_system = system;
    for message in context {
        if message.role != "system" {
            return Err(anyhow!(
                "retrieved context must be system-scoped before chat assembly; got role '{}'",
                message.role
            ));
        }
        if !message.content.trim().is_empty() {
            combined_system.content.push_str("\n\n");
            combined_system.content.push_str(&message.content);
        }
    }

    let mut messages = Vec::with_capacity(history.len() + 2);
    messages.push(combined_system);
    messages.extend(history.iter().cloned());
    messages.push(ChatMessage::new("user", user_input));
    Ok(messages)
}

fn persist_chat_turn(conn: &Connection, input: &str, answer: &str) {
    let episode = format!(
        "Pregunta del usuario: {}\nRespuesta generada por Qwen3.5-0.8B (no verificada): {}",
        input.trim(),
        answer.trim()
    );
    if let Err(error) = add_record(conn, "episode", &episode, "provisional", CHAT_SOURCE, None) {
        eprintln!("Aviso: no se pudo guardar este episodio en la memoria: {error:#}");
    }
}

fn call_chat(
    address: &str,
    messages: &[ChatMessage],
    max_tokens: usize,
    timeout: Duration,
) -> Result<String> {
    let request = ChatRequest {
        model: "qwen3.5-0.8b",
        messages,
        temperature: 0.2,
        max_tokens,
        stream: false,
    };
    let body = serde_json::to_vec(&request)?;
    let (status, response) = http_request(address, "POST", "/v1/chat/completions", &body, timeout)?;
    if !(200..300).contains(&status) {
        let message = String::from_utf8_lossy(&response);
        return Err(anyhow!(
            "llama.cpp returned HTTP {status}: {}",
            message.chars().take(2_000).collect::<String>()
        ));
    }
    extract_assistant_content(&response)
}

