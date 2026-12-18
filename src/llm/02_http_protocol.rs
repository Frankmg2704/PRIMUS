fn http_request(
    address: &str,
    method: &str,
    path: &str,
    body: &[u8],
    timeout: Duration,
) -> Result<(u16, Vec<u8>)> {
    http_request_with_cancel(address, method, path, body, timeout, None)
}

fn http_request_with_cancel(
    address: &str,
    method: &str,
    path: &str,
    body: &[u8],
    timeout: Duration,
    cancel: Option<&AtomicBool>,
) -> Result<(u16, Vec<u8>)> {
    let socket = address
        .parse()
        .with_context(|| format!("invalid local llama.cpp address: {address}"))?;
    let connect_timeout = timeout.min(Duration::from_secs(5));
    let mut stream = TcpStream::connect_timeout(&socket, connect_timeout)
        .with_context(|| format!("connecting to local llama.cpp at {address}"))?;
    stream.set_read_timeout(Some(if cancel.is_some() {
        Duration::from_millis(200)
    } else {
        timeout
    }))?;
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
    if let Some(cancel_flag) = cancel {
        let started = Instant::now();
        let mut buffer = [0u8; 8_192];
        loop {
            if cancel_flag.load(Ordering::SeqCst) {
                return Err(anyhow!("generation cancelled by user"));
            }
            match stream.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => response.extend_from_slice(&buffer[..read]),
                Err(error)
                    if error.kind() == io::ErrorKind::WouldBlock
                        || error.kind() == io::ErrorKind::TimedOut =>
                {
                    if started.elapsed() >= timeout {
                        return Err(anyhow!("timed out reading response from local llama.cpp"));
                    }
                }
                Err(error) => return Err(error).context("reading response from local llama.cpp"),
            }
        }
    } else {
        stream
            .read_to_end(&mut response)
            .context("reading response from local llama.cpp")?;
    }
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

fn extract_chat_completion(response: &[u8]) -> Result<ChatCompletion> {
    let value: Value =
        serde_json::from_slice(response).context("parsing llama.cpp chat-completion JSON")?;
    let content = value
        .pointer("/choices/0/message/content")
        .ok_or_else(|| anyhow!("llama.cpp returned no assistant message: {}", value))?;

    let answer = if let Some(text) = content.as_str() {
        text.trim().to_owned()
    } else if let Some(parts) = content.as_array() {
        parts
            .iter()
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("")
            .trim()
            .to_owned()
    } else {
        return Err(anyhow!(
            "llama.cpp returned assistant content in an unsupported format"
        ));
    };
    if answer.is_empty() {
        return Err(anyhow!("llama.cpp returned an empty assistant response"));
    }

    let finish_reason = match value
        .pointer("/choices/0/finish_reason")
        .and_then(Value::as_str)
    {
        Some("stop") => CompletionFinishReason::Stop,
        Some("length") => CompletionFinishReason::Length,
        _ => CompletionFinishReason::Unknown,
    };
    Ok(ChatCompletion { content: answer, finish_reason })
}

#[cfg(test)]
fn extract_assistant_content(response: &[u8]) -> Result<String> {
    extract_chat_completion(response).map(|completion| completion.content)
}


fn call_chat(
    address: &str,
    messages: &[ChatMessage],
    max_tokens: usize,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<ChatCompletion> {
    let request = ChatRequest {
        model: "qwen3.5-0.8b",
        messages,
        temperature: 0.2,
        max_tokens,
        stream: false,
    };
    let body = serde_json::to_vec(&request)?;
    let (status, response) = http_request_with_cancel(
        address, "POST", "/v1/chat/completions", &body, timeout, Some(cancel),
    )?;
    if !(200..300).contains(&status) {
        let message = String::from_utf8_lossy(&response);
        return Err(anyhow!(
            "llama.cpp returned HTTP {status}: {}",
            message.chars().take(2_000).collect::<String>()
        ));
    }
    extract_chat_completion(&response)
}
