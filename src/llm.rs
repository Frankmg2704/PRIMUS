//! Local text-generation adapter for PRIMUS.
//!
//! PRIMUS owns the chat lifecycle and memory integration. llama.cpp is shipped
//! as a pinned CPU runtime beside primus.exe and is launched only for a chat
//! session. The model file remains a user-managed, replaceable GGUF asset.

use anyhow::{anyhow, Context, Result};
use primus::{add_record, search_answerable_records, search_records};
use rusqlite::Connection;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufRead, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const DEFAULT_STARTUP_TIMEOUT_SECS: u64 = 240;
const MAX_HISTORY_MESSAGES: usize = 8;
const MAX_INPUT_CHARS: usize = 8_000;
const CHAT_SOURCE: &str = "chat:qwen3.5-0.8b";

#[derive(Debug, Clone, Serialize)]
struct ChatMessage {
    role: String,
    content: String,
}

impl ChatMessage {
    fn new(role: &str, content: impl Into<String>) -> Self {
        Self {
            role: role.to_owned(),
            content: content.into(),
        }
    }
}

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'static str,
    messages: &'a [ChatMessage],
    temperature: f32,
    max_tokens: usize,
    stream: bool,
}

struct ManagedServer {
    child: Child,
    log_path: PathBuf,
    address: String,
}

impl Drop for ManagedServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn resolve_server_path(override_path: Option<&Path>) -> Result<PathBuf> {
    let candidate = if let Some(path) = override_path {
        path.to_path_buf()
    } else {
        let exe = std::env::current_exe().context("locating primus.exe")?;
        let parent = exe
            .parent()
            .ok_or_else(|| anyhow!("could not locate the PRIMUS application directory"))?;
        parent.join(if cfg!(windows) {
            "llama-server.exe"
        } else {
            "llama-server"
        })
    };

    let resolved = fs::canonicalize(&candidate).with_context(|| {
        format!(
            "llama.cpp server not found at {}. Keep llama-server.exe beside primus.exe or pass --llama-server.",
            candidate.display()
        )
    })?;
    if !resolved.is_file() {
        return Err(anyhow!(
            "llama.cpp server path is not a file: {}",
            resolved.display()
        ));
    }
    Ok(resolved)
}

fn validate_gguf(path: &Path) -> Result<PathBuf> {
    let model = fs::canonicalize(path)
        .with_context(|| format!("model file not found: {}", path.display()))?;
    let metadata = fs::metadata(&model)?;
    if !metadata.is_file() || metadata.len() < 100 * 1024 * 1024 {
        return Err(anyhow!(
            "model file is unexpectedly small; expected the Qwen3.5-0.8B Q4_K_M GGUF (~542 MB)"
        ));
    }

    let mut file = File::open(&model)?;
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic)
        .context("reading GGUF model header")?;
    if &magic != b"GGUF" {
        return Err(anyhow!(
            "invalid model file: GGUF header not found at {}",
            model.display()
        ));
    }
    Ok(model)
}

fn choose_local_port() -> Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .context("reserving a local loopback port for llama.cpp")?;
    Ok(listener.local_addr()?.port())
}

fn start_server(
    server_path: &Path,
    model_path: &Path,
    threads: usize,
    context: usize,
) -> Result<ManagedServer> {
    let port = choose_local_port()?;
    let address = format!("127.0.0.1:{port}");
    let log_path = std::env::temp_dir().join(format!("primus-llama-{port}.log"));
    let stdout = File::create(&log_path)
        .with_context(|| format!("creating llama.cpp log at {}", log_path.display()))?;
    let stderr = stdout.try_clone()?;

    let mut command = Command::new(server_path);
    command
        .arg("--model")
        .arg(model_path)
        .arg("--host")
        .arg("127.0.0.1")
        .arg("--port")
        .arg(port.to_string())
        .arg("--ctx-size")
        .arg(context.to_string())
        .arg("--threads")
        .arg(threads.to_string())
        .arg("--threads-batch")
        .arg(threads.to_string())
        .arg("--n-gpu-layers")
        .arg("0")
        .arg("--jinja")
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr));

    let child = command
        .spawn()
        .with_context(|| format!("starting llama.cpp CPU runtime {}", server_path.display()))?;
    let mut managed = ManagedServer {
        child,
        log_path,
        address,
    };
    let deadline = Instant::now() + Duration::from_secs(DEFAULT_STARTUP_TIMEOUT_SECS);

    loop {
        if let Some(status) = managed.child.try_wait()? {
            let log = fs::read_to_string(&managed.log_path).unwrap_or_default();
            return Err(anyhow!(
                "llama.cpp exited during model startup ({status}). Log: {}\n{}",
                managed.log_path.display(),
                tail_text(&log, 5_000)
            ));
        }

        if let Ok((status, _)) = http_request(
            &managed.address,
            "GET",
            "/health",
            &[],
            Duration::from_secs(2),
        ) {
            if status == 200 {
                println!(
                    "Modelo cargado. llama.cpp escucha solo en {}.",
                    managed.address
                );
                return Ok(managed);
            }
        }

        if Instant::now() >= deadline {
            let log = fs::read_to_string(&managed.log_path).unwrap_or_default();
            return Err(anyhow!(
                "llama.cpp did not become ready within {} seconds. Log: {}\n{}",
                DEFAULT_STARTUP_TIMEOUT_SECS,
                managed.log_path.display(),
                tail_text(&log, 5_000)
            ));
        }
        thread::sleep(Duration::from_millis(500));
    }
}

fn emit_desktop_event(event: &str) {
    if std::env::var_os("PRIMUS_DESKTOP_EVENTS").is_some() {
        println!("\\n[PRIMUS_EVENT:{event}]");
        let _ = io::stdout().flush();
    }
}

fn tail_text(value: &str, max_chars: usize) -> String {
    let chars = value.chars().collect::<Vec<_>>();
    chars
        .iter()
        .skip(chars.len().saturating_sub(max_chars))
        .copied()
        .collect()
}

fn http_request(
    address: &str,
    method: &str,
    path: &str,
    body: &[u8],
    timeout: Duration,
) -> Result<(u16, Vec<u8>)> {
    let socket = address
        .parse()
        .with_context(|| format!("invalid local llama.cpp address: {address}"))?;
    let connect_timeout = timeout.min(Duration::from_secs(5));
    let mut stream = TcpStream::connect_timeout(&socket, connect_timeout)
        .with_context(|| format!("connecting to local llama.cpp at {address}"))?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;

    let headers = format!(
        "{method} {path} HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/json\r\nAccept: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    stream.write_all(headers.as_bytes())?;
    if !body.is_empty() {
        stream.write_all(body)?;
    }
    stream.flush()?;

    let mut response = Vec::new();
    stream
        .read_to_end(&mut response)
        .context("reading response from local llama.cpp")?;
    parse_http_response(&response)
}

fn parse_http_response(response: &[u8]) -> Result<(u16, Vec<u8>)> {
    let header_end = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| anyhow!("malformed HTTP response from llama.cpp"))?;
    let header_text = std::str::from_utf8(&response[..header_end])
        .context("llama.cpp returned invalid HTTP headers")?;
    let status_line = header_text.lines().next().unwrap_or_default();
    let status = status_line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| anyhow!("missing HTTP status from llama.cpp"))?
        .parse::<u16>()
        .context("invalid HTTP status from llama.cpp")?;
    let body_start = header_end + 4;
    let raw_body = &response[body_start..];

    let is_chunked = header_text.lines().any(|line| {
        line.to_ascii_lowercase().starts_with("transfer-encoding:")
            && line.to_ascii_lowercase().contains("chunked")
    });
    if is_chunked {
        return Ok((status, decode_chunked(raw_body)?));
    }

    if let Some(length) = header_text.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("content-length")
            .then(|| value.trim().parse::<usize>().ok())
            .flatten()
    }) {
        if raw_body.len() < length {
            return Err(anyhow!(
                "truncated HTTP response from llama.cpp: expected {length} bytes, received {}",
                raw_body.len()
            ));
        }
        return Ok((status, raw_body[..length].to_vec()));
    }

    Ok((status, raw_body.to_vec()))
}

fn decode_chunked(mut input: &[u8]) -> Result<Vec<u8>> {
    let mut output = Vec::new();
    loop {
        let line_end = input
            .windows(2)
            .position(|window| window == b"\r\n")
            .ok_or_else(|| anyhow!("malformed chunked HTTP response"))?;
        let size_text = std::str::from_utf8(&input[..line_end])?
            .split(';')
            .next()
            .unwrap_or_default()
            .trim();
        let size = usize::from_str_radix(size_text, 16).context("invalid HTTP chunk length")?;
        input = &input[line_end + 2..];
        if size == 0 {
            break;
        }
        if input.len() < size + 2 || &input[size..size + 2] != b"\r\n" {
            return Err(anyhow!("truncated chunked HTTP response"));
        }
        output.extend_from_slice(&input[..size]);
        input = &input[size + 2..];
    }
    Ok(output)
}

fn extract_assistant_content(response: &[u8]) -> Result<String> {
    let value: Value =
        serde_json::from_slice(response).context("parsing llama.cpp chat-completion JSON")?;
    let content = value
        .pointer("/choices/0/message/content")
        .ok_or_else(|| anyhow!("llama.cpp returned no assistant message: {}", value))?;

    if let Some(text) = content.as_str() {
        return Ok(text.trim().to_owned());
    }
    if let Some(parts) = content.as_array() {
        let joined = parts
            .iter()
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("");
        if !joined.trim().is_empty() {
            return Ok(joined.trim().to_owned());
        }
    }
    Err(anyhow!(
        "llama.cpp returned assistant content in an unsupported format"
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
    input
        .split(|character: char| !character.is_alphanumeric())
        .filter(|term| term.chars().count() >= 3)
        .filter(|term| !STOP_WORDS.contains(&term.to_ascii_lowercase().as_str()))
        .take(5)
        .map(str::to_owned)
        .collect()
}

fn make_system_prompt() -> ChatMessage {
    ChatMessage::new(
        "system",
        "Eres PRIMUS, un asistente local que responde en español por defecto. \
         Sé claro, honesto y breve. Si no sabes algo, dilo y no inventes datos. \
         No afirmes que tienes acceso a Internet, archivos, herramientas o acciones externas: \
         en esta versión solo puedes conversar y consultar el contexto que PRIMUS te entrega. \
         Las memorias aprobadas pueden apoyar respuestas factuales; los episodios de conversación \
         son solo contexto histórico y no constituyen evidencia de que sus afirmaciones sean ciertas. \
         Nunca conviertas una salida tuya en un hecho verificado por el mero hecho de haberla generado.",
    )
}

fn build_context_messages(conn: &Connection, input: &str) -> Result<Vec<ChatMessage>> {
    let terms = retrieval_terms(input);
    if terms.is_empty() {
        return Ok(Vec::new());
    }

    // Query one meaningful term at a time and merge by ID. The core FTS query
    // intentionally uses AND semantics; per-term retrieval avoids losing a
    // relevant fact just because the user phrased the question differently.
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

    let mut episodes = Vec::new();
    let mut episode_ids = HashSet::new();
    for term in &terms {
        for record in search_records(conn, term, 8)? {
            if record.kind == "episode"
                && record.source == CHAT_SOURCE
                && episode_ids.insert(record.id.clone())
            {
                episodes.push(record);
            }
            if episodes.len() == 2 {
                break;
            }
        }
        if episodes.len() == 2 {
            break;
        }
    }
    if !episodes.is_empty() {
        let mut context = String::from(
            "Episodios anteriores relacionados. Son transcripciones no verificadas; úsalas solo para continuidad conversacional, nunca como prueba de hechos:\n",
        );
        for episode in episodes {
            let excerpt = episode.text.chars().take(1_200).collect::<String>();
            context.push_str("- ");
            context.push_str(&excerpt);
            context.push('\n');
        }
        messages.push(ChatMessage::new("system", context));
    }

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

        let mut messages = vec![make_system_prompt()];
        messages.extend(build_context_messages(conn, prompt)?);
        messages.extend(history.iter().cloned());
        messages.push(ChatMessage::new("user", prompt));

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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn retrieval_terms_drop_question_words_and_keep_searchable_terms() {
        assert_eq!(
            retrieval_terms("¿Qué idioma debo usar para responderme en español?"),
            vec!["idioma", "usar", "responderme", "español"]
        );
    }
}
