fn build_memory_confirmation(input: &str) -> Option<String> {
    // A question asks for retrieval; it must never be turned into a save
    // command merely because it contains the word "recuerda".
    let trimmed_input = input.trim();
    if trimmed_input.starts_with('¿') || trimmed_input.contains('?') {
        return None;
    }

    // Only treat a leading imperative as a memory command. A quoted command
    // elsewhere in a sentence is ordinary conversation, not an instruction.
    let mut command_input = trimmed_input;
    let mut normalized = command_input.to_lowercase();
    for polite_prefix in ["por favor, ", "por favor "] {
        if normalized.starts_with(polite_prefix) {
            command_input = command_input.get(polite_prefix.len()..)?;
            normalized = normalized.get(polite_prefix.len()..)?.to_owned();
            break;
        }
    }

    const COMMANDS: &[&str] = &[
        "no olvides",
        "ten presente",
        "acuérdate",
        "acuerdate",
        "recuerda",
        "memoriza",
        "registra",
        "anota",
        "apunta",
    ];
    let command = COMMANDS.iter().find(|command| {
        normalized.strip_prefix(**command).is_some_and(|tail| {
            tail.chars()
                .next()
                .is_none_or(|character| !character.is_alphanumeric())
        })
    })?;
    let mut value = command_input.get(command.len()..)?.trim();
    let normalized_value = value.to_lowercase();

    // These are references to conversation history, not instructions to save
    // a new fact. Keep them on the normal retrieval path.
    const RECALL_PREFIXES: &[&str] = &[
        "nuestra conversación",
        "nuestra conversacion",
        "la conversación anterior",
        "la conversacion anterior",
        "la palabra que te dije",
        "el código que te di",
        "el codigo que te di",
        "el dato que te dije",
        "la decisión que tomamos",
        "la decision que tomamos",
        "el tema que tratamos",
        "el tema que hablamos",
        "lo que hablamos",
        "lo que hemos hablado",
        "de lo que hablamos",
        "de lo que hemos hablado",
        "lo que dijimos",
        "qué hablamos",
        "que hablamos",
        "qué dijimos",
        "que dijimos",
        "qué fue",
        "que fue",
        "cuál fue",
        "cual fue",
    ];
    if RECALL_PREFIXES
        .iter()
        .any(|prefix| normalized_value.starts_with(prefix))
    {
        return None;
    }

    const FILLER_PREFIXES: &[&str] = &[
        "exactamente este código de prueba:",
        "exactamente este codigo de prueba:",
        "exactamente esta palabra de prueba:",
        "exactamente este código:",
        "exactamente este codigo:",
        "exactamente esta palabra:",
        "esta palabra de prueba:",
        "este código de prueba:",
        "este codigo de prueba:",
        "este código:",
        "este codigo:",
        "el código:",
        "el codigo:",
        "esta palabra:",
        "la palabra:",
        "este dato:",
        "lo siguiente:",
        "que:",
        "que ",
    ];
    for prefix in FILLER_PREFIXES {
        if normalized_value.starts_with(prefix) {
            value = value.get(prefix.len()..)?.trim();
            break;
        }
    }

    let value = value
        .split(['.', '!', '?', '\n'])
        .next()?
        .trim_matches(|character: char| {
            matches!(character, ':' | ';' | ',' | '"' | '\'' | '«' | '»')
        })
        .trim();
    if value.is_empty() {
        return None;
    }

    let bounded_value = value.chars().take(180).collect::<String>();
    Some(format!(
        "Entendido. Guardaré este dato en la memoria de conversación: «{bounded_value}»."
    ))
}

fn retrieval_terms(input: &str) -> Vec<String> {
    const STOP_WORDS: &[&str] = &[
        "que", "qué", "como", "cómo", "cuando", "cuándo", "donde", "dónde", "debo", "puedo",
        "quiero", "para", "por", "con", "sin", "una", "uno", "unos", "unas", "los", "las", "del",
        "desde", "sobre", "entre", "esto", "esta", "este", "eso", "esa", "ese", "mis", "sus",
        "tus", "nos", "the", "and", "for", "with", "from", "what", "when", "where", "which", "how",
        "can", "could", "would", "should", "your", "you", "my",
    ];
    let terms = input
        .split(|character: char| !character.is_alphanumeric())
        .filter(|term| term.chars().count() >= 3)
        .filter(|term| !STOP_WORDS.contains(&term.to_ascii_lowercase().as_str()))
        .map(str::to_owned)
        .collect::<Vec<_>>();

    // Exact identifiers (e.g. COBALTO731 or MEMORYPROBE2026) must be
    // searched before broad natural-language terms, otherwise common words
    // can fill the episode limit before the unique marker is examined.
    let mut identifiers = terms
        .iter()
        .filter(|term| {
            term.chars().any(|ch| ch.is_ascii_digit())
                && term.chars().any(|ch| ch.is_ascii_alphabetic())
        })
        .cloned()
        .collect::<Vec<_>>();

    // Also normalize identifiers written without a separator (COBALTO731)
    // to a hyphenated search alternative (COBALTO-731).
    for term in &terms {
        let digit_start = term
            .char_indices()
            .find(|(_, character)| character.is_ascii_digit())
            .map(|(index, _)| index);
        if let Some(index) = digit_start {
            let (prefix, suffix) = term.split_at(index);
            if prefix.len() >= 3
                && prefix.chars().all(|character| character.is_ascii_uppercase())
                && suffix.chars().all(|character| character.is_ascii_digit())
            {
                identifiers.push(format!("{prefix}-{suffix}"));
            }
        }
    }

    // Preserve hyphenated test codes such as COBALTO-731 as a compound FTS
    // query (the FTS builder will safely split it into both required terms).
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
    // Keep the exact user-written identifier ahead of normalized variants.
    // The later case-insensitive deduplication preserves this priority.

    let mut prioritized = identifiers;
    prioritized.extend(terms);
    let mut seen = HashSet::new();
    prioritized
        .into_iter()
        .filter(|term| seen.insert(term.to_ascii_lowercase()))
        .take(16)
        .collect()
}

fn make_system_prompt() -> ChatMessage {
    ChatMessage::new(
        "system",
        "Eres PRIMUS, un asistente local que responde en español. Sé claro, útil y honesto. \
         La memoria persistente la administra el backend de PRIMUS: guarda cada intercambio como episodio en SQLite y te entrega los episodios recuperados dentro del contexto. No accedes directamente a SQLite ni consultas la base de datos por tu cuenta. \
         Distingue dos fuentes: los registros de memoria aprobados pueden respaldar hechos; los episodios de conversación solo son testimonios de lo que el usuario y el asistente dijeron. Un episodio NO demuestra que su contenido sea verdadero, verificado, aprobado, único ni que exista como registro factual en la base de datos. \
         Cuando respondas usando un episodio, atribuye explícitamente el origen: di, por ejemplo, «En nuestra conversación anterior me dijiste que…» o «En el episodio anterior mencionamos…». Repite literalmente el dato relevante. Nunca transformes un recuerdo conversacional en una afirmación factual, ni digas que algo está verificado, aprobado, es único o está en la base de datos basándote solo en un episodio. \
         Los candidatos de conversaciones recientes sin coincidencia textual tienen baja confianza: compara su significado con la pregunta, úsalos solo si realmente son pertinentes y no fuerces una relación. Si no encuentras un episodio relevante, di que no pudiste recuperar ese intercambio en este contexto; no asegures que nunca existió. \
         Las órdenes explícitas para recordar un dato las gestiona el backend, que solo confirma después de persistir el episodio. No afirmes que una memoria conversacional es un hecho aprobado. \
         No inventes datos ni muestres razonamiento interno. Si necesitas información externa o detectas una laguna, solicita la información al usuario y espera. Está prohibido buscar por tu cuenta, navegar, abrir sitios web, llamar buscadores, realizar peticiones HTTP, invocar herramientas externas o iniciar trabajadores de investigación. La curiosidad solo puede solicitar información; no concede permiso para buscarla.",
    )
}

const RECENT_EPISODE_SCAN_LIMIT: usize = 256;
const MAX_RETRIEVED_EPISODES: usize = 5;

#[derive(Clone, Debug)]
struct RankedEpisode {
    id: String,
    text: String,
    created_at: i64,
    score: f64,
}

fn fold_retrieval_token(value: &str) -> String {
    value
        .chars()
        .flat_map(|character| character.to_lowercase())
        .map(|character| match character {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            other => other,
        })
        .collect()
}

fn lexical_tokens(input: &str) -> Vec<String> {
    const STOP_WORDS: &[&str] = &[
        "que", "como", "cuando", "donde", "para", "por", "con", "sin", "una", "uno",
        "unos", "unas", "los", "las", "del", "desde", "sobre", "entre", "esto", "esta",
        "este", "eso", "esa", "ese", "mis", "sus", "tus", "nos", "the", "and", "for",
        "with", "from", "what", "when", "where", "which", "how", "can", "could",
        "would", "should", "your", "you", "my",
    ];

    input
        .split(|character: char| !character.is_alphanumeric())
        .map(fold_retrieval_token)
        .filter(|term| term.chars().count() >= 3)
        .filter(|term| !STOP_WORDS.contains(&term.as_str()))
        .collect()
}

/// Ranks a bounded window of prior conversation episodes using an inexpensive
/// BM25-style lexical score. This is a candidate generator, not a semantic
/// truth detector: the chat model must still judge whether a candidate fits.
fn rank_recent_chat_episodes(
    conn: &Connection,
    input: &str,
    limit: usize,
) -> Result<Vec<RankedEpisode>> {
    if limit == 0 {
        return Ok(Vec::new());
    }

    let query_terms = retrieval_terms(input)
        .iter()
        .map(|term| fold_retrieval_token(term))
        .filter(|term| !term.is_empty())
        .collect::<HashSet<_>>();
    if query_terms.is_empty() {
        return Ok(Vec::new());
    }

    let mut statement = conn.prepare(
        "SELECT id, substr(text, 1, 1800), created_at
         FROM knowledge
         WHERE kind = 'episode'
           AND source = ?1
           AND lifecycle_state = 'active'
         ORDER BY created_at DESC, id DESC
         LIMIT ?2",
    )?;
    let rows = statement
        .query_map(
            (CHAT_SOURCE, RECENT_EPISODE_SCAN_LIMIT as i64),
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    if rows.is_empty() {
        return Ok(Vec::new());
    }

    let mut document_frequency: HashMap<String, usize> = HashMap::new();
    let mut documents = Vec::with_capacity(rows.len());
    let mut total_tokens = 0usize;

    for (id, text, created_at) in rows {
        let tokens = lexical_tokens(&text);
        let mut frequencies: HashMap<String, usize> = HashMap::new();
        for token in &tokens {
            *frequencies.entry(token.clone()).or_insert(0) += 1;
        }
        for token in frequencies.keys() {
            *document_frequency.entry(token.clone()).or_insert(0) += 1;
        }
        total_tokens += tokens.len();
        documents.push((
            RankedEpisode {
                id,
                text,
                created_at,
                score: 0.0,
            },
            frequencies,
            tokens.len(),
        ));
    }

    let corpus_size = documents.len() as f64;
    let average_length = (total_tokens as f64 / corpus_size).max(1.0);

    let mut ranked = Vec::new();
    for (mut episode, frequencies, document_length) in documents {
        let length_norm = 1.2 * (0.25 + 0.75 * document_length as f64 / average_length);
        let mut score = 0.0;
        let mut matched_terms = 0usize;

        for term in &query_terms {
            let Some(frequency) = frequencies.get(term) else {
                continue;
            };
            matched_terms += 1;
            let document_frequency = *document_frequency.get(term).unwrap_or(&0) as f64;
            let inverse_frequency =
                (1.0 + (corpus_size - document_frequency + 0.5) / (document_frequency + 0.5))
                    .ln();
            let term_frequency = *frequency as f64;
            score += inverse_frequency * (term_frequency * 2.2) / (term_frequency + length_norm);
        }

        if matched_terms == 0 {
            continue;
        }

        let coverage = matched_terms as f64 / query_terms.len() as f64;
        episode.score = score * (0.5 + 0.5 * coverage);
        ranked.push(episode);
    }

    ranked.sort_by(|left, right| {
        right
            .score
            .partial_cmp(&left.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| right.created_at.cmp(&left.created_at))
            .then_with(|| left.id.cmp(&right.id))
    });
    ranked.truncate(limit);
    Ok(ranked)
}

fn build_context_messages(conn: &Connection, input: &str) -> Result<Vec<ChatMessage>> {
    let terms = retrieval_terms(input);

    // Trusted claims and conversation episodes remain separate trust domains.
    let mut trusted = Vec::new();
    let mut trusted_ids = HashSet::new();
    for term in &terms {
        for record in search_answerable_records(conn, term, 4)? {
            if trusted_ids.insert(record.id.clone()) {
                trusted.push(record);
            }
            if trusted.len() == 4 {
                break;
            }
        }
        if trusted.len() == 4 {
            break;
        }
    }

    let mut messages = Vec::new();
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

    // First retain exact full-history FTS matches. Then enrich them with a
    // bounded BM25-style ranking over recent episodes, so older relevant turns
    // are not lost merely because they are no longer among the last two.
    let mut episodes = Vec::new();
    let mut episode_ids = HashSet::new();
    for term in &terms {
        for record in search_records(conn, term, 8)? {
            if record.kind == "episode"
                && record.source == CHAT_SOURCE
                && episode_ids.insert(record.id.clone())
            {
                episodes.push(record.text);
            }
            if episodes.len() >= 2 {
                break;
            }
        }
        if episodes.len() >= 2 {
            break;
        }
    }

    for candidate in rank_recent_chat_episodes(conn, input, MAX_RETRIEVED_EPISODES)? {
        if episode_ids.insert(candidate.id) {
            episodes.push(candidate.text);
        }
        if episodes.len() >= MAX_RETRIEVED_EPISODES {
            break;
        }
    }

    let has_related_episodes = !episodes.is_empty();
    if has_related_episodes {
        let mut context = String::from(
            "Episodios de conversaciones anteriores recuperados por coincidencia textual y ranking léxico. Son testimonios de lo que se dijo; no prueban verdad, verificación, aprobación ni unicidad. El ranking solo propone candidatos: compara su significado con la pregunta, usa únicamente los realmente pertinentes y atribuye explícitamente el recuerdo a la conversación anterior:\n",
        );
        for episode in episodes {
            let excerpt = episode.chars().take(900).collect::<String>();
            context.push_str("- ");
            context.push_str(&excerpt);
            context.push('\n');
        }
        messages.push(ChatMessage::new("system", context));
    }

    // For deictic/history questions, or when lexical retrieval has no match,
    // provide a small recent window for the model to resolve conversational
    // references such as “eso”, “aquella decisión” or “esa pieza”.
    let recent_limit = if is_recent_history_query(input) {
        4
    } else if !has_related_episodes {
        4
    } else {
        0
    };
    if recent_limit > 0 {
        let recent = load_recent_chat_episodes(conn, recent_limit)?;
        if !recent.is_empty() {
            let label = if is_recent_history_query(input) {
                "Episodios de conversación más recientes solicitados por el usuario"
            } else {
                "Candidatos recientes sin coincidencia léxica"
            };
            let mut context = format!(
                "{label}. Son testimonios no verificados de lo que se dijo, no hechos aprobados ni datos únicos. Úsalos solo si el tema realmente coincide; no fuerces una relación y, si no son pertinentes, responde sin atribuírtelos:\n"
            );
            for episode in recent {
                context.push_str("- ");
                context.push_str(&episode.chars().take(650).collect::<String>());
                context.push('\n');
            }
            messages.push(ChatMessage::new("system", context));
        }
    }

    Ok(messages)
}

fn load_recent_chat_episodes(conn: &Connection, limit: usize) -> Result<Vec<String>> {
    let mut statement = conn.prepare(
        "SELECT text FROM knowledge
         WHERE kind = 'episode'
           AND source = ?1
           AND lifecycle_state = 'active'
         ORDER BY created_at DESC, id DESC
         LIMIT ?2",
    )?;
    let episodes = statement
        .query_map((CHAT_SOURCE, limit as i64), |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(episodes)
}

fn is_recent_history_query(input: &str) -> bool {
    let normalized = input.to_lowercase();
    let asks_recency = ["último", "ultimo", "última", "ultima", "más reciente", "mas reciente"]
        .iter()
        .any(|needle| normalized.contains(needle));
    let asks_conversation = [
        "hablamos", "habíamos hablado", "habiamos hablado", "hemos hablado",
        "conversamos", "dijimos", "tratamos", "conversación", "conversacion",
    ]
    .iter()
    .any(|needle| normalized.contains(needle));
    let refers_to_prior_context = [
        "ya hablamos", "ya lo hablamos", "hablamos antes", "lo hablamos antes",
        "lo que hablamos", "lo habíamos hablado", "lo habiamos hablado", "de eso",
        "sobre eso", "ese tema", "esa conversación", "esa conversacion",
        "me dijiste", "te dije", "qué te pregunté", "que te pregunte",
        "ya lo vimos", "lo vimos antes", "retomemos", "retomar",
        "continuar donde", "seguir donde",
    ]
    .iter()
    .any(|needle| normalized.contains(needle));

    (asks_recency && asks_conversation)
        || refers_to_prior_context
        || normalized.contains("conversación anterior")
        || normalized.contains("conversacion anterior")
        || normalized.contains("sesión anterior")
        || normalized.contains("sesion anterior")
}

fn attribute_recalled_episode(answer: &str, messages: &[ChatMessage]) -> String {
    let Some(system_message) = messages.iter().find(|message| message.role == "system") else {
        return answer.to_owned();
    };

    const EPISODE_SECTION_LABELS: &[&str] = &[
        "Episodios de conversaciones anteriores encontrados por coincidencia textual.",
        "Episodios de conversación más recientes solicitados por el usuario.",
        "Candidatos de conversaciones recientes sin coincidencia textual.",
    ];
    let episode_start = EPISODE_SECTION_LABELS
        .iter()
        .filter_map(|label| system_message.content.find(label))
        .min();
    let Some(episode_start) = episode_start else {
        return answer.to_owned();
    };
    let episode_context = &system_message.content[episode_start..];

    // Only normalize an identifier when the model returned the exact same
    // alphanumeric marker that appears inside retrieved conversation episodes.
    // A marker found only in approved factual memory is deliberately not handled
    // here, because that source has a different epistemic status.
    for marker in answer.split(|character: char| {
        !(character.is_alphanumeric() || character == '-' || character == '_')
    }) {
        let has_letters = marker.chars().any(char::is_alphabetic);
        let has_digits = marker.chars().any(|character| character.is_ascii_digit());
        if marker.len() >= 4 && has_letters && has_digits && episode_context.contains(marker) {
            return format!(
                "En el episodio de conversación anterior aparece el identificador «{marker}». Este recuerdo refleja lo que se dijo; no confirma que el dato sea verdadero, esté verificado o sea único."
            );
        }
    }

    answer.to_owned()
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

fn persist_chat_turn(conn: &Connection, input: &str, answer: &str) -> bool {
    let episode = format!(
        "Pregunta del usuario: {}\nRespuesta de PRIMUS (no verificada): {}",
        input.trim(),
        answer.trim()
    );
    match add_record(conn, "episode", &episode, "provisional", CHAT_SOURCE, None) {
        Ok(_) => true,
        Err(error) => {
            eprintln!("Aviso: no se pudo guardar este episodio en la memoria: {error:#}");
            false
        }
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

