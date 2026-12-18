const RECENT_EPISODE_SCAN_LIMIT: usize = 256;
const MAX_RETRIEVED_EPISODES: usize = 4;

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

    let mut query_terms = retrieval_terms(input)
        .into_iter()
        .map(|term| fold_retrieval_token(&term))
        .filter(|term| !term.is_empty())
        .collect::<Vec<_>>();
    query_terms.sort_unstable();
    query_terms.dedup();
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
