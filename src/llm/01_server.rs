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
        println!("\n[PRIMUS_EVENT:{event}]");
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

