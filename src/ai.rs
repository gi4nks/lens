use crate::config::{resolve_api_key, resolve_endpoint, LensConfig};
use crate::safety::redact_secrets;
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::{json, Value};
use std::future::Future;
use std::sync::OnceLock;
use std::time::Duration;
use tokio::sync::watch;

const STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(120);
/// Default wall-clock cap for one streaming AI request.
pub const STREAM_TOTAL_TIMEOUT: Duration = Duration::from_secs(600);
const ERROR_BODY_TIMEOUT: Duration = Duration::from_secs(5);
/// Maximum length of a single newline-free SSE line, in bytes.
const MAX_SSE_LINE_BYTES: usize = 1024 * 1024;
/// Maximum accumulated length of one streamed answer, in bytes.
const MAX_ANSWER_BYTES: usize = 16 * 1024 * 1024;
/// Maximum length of a provider-supplied error/diagnostic message in an `Err`.
const MAX_PROVIDER_MESSAGE_BYTES: usize = 1024;
/// Maximum length of a `/models` discovery response body, in bytes.
const MAX_MODELS_BODY_BYTES: usize = 1024 * 1024;
/// Default wall-clock cap for `/models` discovery (120s, aligned with
/// `STREAM_IDLE_TIMEOUT`; replaces the former hard-coded 15s client timeout).
/// Override with `LENS_MODELS_TIMEOUT_SECS` (positive integer seconds).
pub const MODELS_TIMEOUT_DEFAULT: Duration = STREAM_IDLE_TIMEOUT;

/// Resolve the `/models` timeout override from an env var value, falling back
/// to [`MODELS_TIMEOUT_DEFAULT`] for unset, zero, or non-numeric values.
fn models_timeout_from_env(raw: Option<&str>) -> Duration {
    raw.and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&secs| secs > 0)
        .map(Duration::from_secs)
        .unwrap_or(MODELS_TIMEOUT_DEFAULT)
}

fn models_timeout() -> Duration {
    models_timeout_from_env(std::env::var("LENS_MODELS_TIMEOUT_SECS").ok().as_deref())
}

/// Cloneable cancellation flag backed by a `tokio::sync::watch` channel.
/// Callers obtain a `(sender, token)` pair via [`CancellationToken::pair`]
/// and signal cancellation by sending `true` on the sender.
#[derive(Clone)]
pub struct CancellationToken {
    // Retaining the sender keeps `changed()` pending instead of resolving with
    // a dropped-sender error until cancellation is explicitly signalled.
    _tx: watch::Sender<bool>,
    rx: watch::Receiver<bool>,
}

impl Default for CancellationToken {
    fn default() -> Self {
        Self::new()
    }
}

impl CancellationToken {
    pub fn new() -> Self {
        Self::pair().1
    }

    pub fn pair() -> (watch::Sender<bool>, Self) {
        let (tx, rx) = watch::channel(false);
        let token = Self {
            _tx: tx.clone(),
            rx,
        };
        (tx, token)
    }

    pub fn is_cancelled(&self) -> bool {
        *self.rx.borrow()
    }

    /// Resolves immediately once cancellation is signalled (or the sender is dropped).
    pub async fn cancelled(&self) {
        let mut rx = self.rx.clone();
        while !*rx.borrow() && rx.changed().await.is_ok() {}
    }
}

struct StreamBudget {
    deadline: tokio::time::Instant,
    total: Duration,
    idle: Duration,
    cancel: CancellationToken,
}

impl StreamBudget {
    fn new(cancel: CancellationToken, total_timeout: Duration) -> Self {
        Self {
            deadline: tokio::time::Instant::now() + total_timeout,
            total: total_timeout,
            idle: STREAM_IDLE_TIMEOUT,
            cancel,
        }
    }

    /// Await `fut` under both the per-phase `limit` and the total wall-clock
    /// deadline, short-circuiting if cancellation is signalled.
    async fn run<T, Fut>(&self, fut: Fut, limit: Duration, what: &str) -> Result<T, String>
    where
        Fut: Future<Output = T>,
    {
        if self.cancel.is_cancelled() {
            return Err("AI request cancelled".to_string());
        }
        let remaining = self
            .deadline
            .saturating_duration_since(tokio::time::Instant::now());
        let (budget, hit_total) = if remaining <= limit {
            (remaining, true)
        } else {
            (limit, false)
        };
        if budget.is_zero() {
            return Err(format!(
                "AI total timeout ({}s) exceeded before {}",
                self.total.as_secs(),
                what
            ));
        }
        tokio::select! {
            biased;
            _ = self.cancel.cancelled() => Err("AI request cancelled".to_string()),
            res = tokio::time::timeout(budget, fut) => match res {
                Ok(value) => Ok(value),
                Err(_) if hit_total => Err(format!(
                    "AI total timeout ({}s) exceeded during {}",
                    self.total.as_secs(),
                    what
                )),
                Err(_) => Err(format!(
                    "AI timeout ({}s): no {} within limit",
                    limit.as_secs(),
                    what
                )),
            },
        }
    }
}

fn shared_stream_client() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .build()
            .unwrap_or_else(|_| Client::new())
    })
}

fn shared_api_client() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .build()
            .unwrap_or_else(|_| Client::new())
    })
}

/// A single parsed SSE event, with strict error and termination semantics.
#[derive(Debug, PartialEq, Eq)]
enum SseFrame {
    /// Clean `[DONE]` terminator (whitespace/case/suffix normalized).
    Done,
    /// Renderable text delta from `choices[0].delta.content`.
    Content(String),
    /// Well-formed frame carrying no renderable text, with diagnostics for
    /// reasoning-only or non-string content streams.
    NoText {
        reasoning: bool,
        non_string_content: bool,
    },
}

/// Bound and redact a provider-supplied message before placing it in an `Err`.
fn format_provider_message(raw: &str) -> String {
    let redacted = redact_secrets(raw);
    let mut out = String::new();
    for ch in redacted.chars() {
        if out.len().saturating_add(ch.len_utf8()) > MAX_PROVIDER_MESSAGE_BYTES {
            out.push_str("…[truncated]");
            break;
        }
        out.push(ch);
    }
    out.trim().to_string()
}

fn extract_error_message(v: &Value) -> Option<String> {
    let err = v.get("error")?;
    if err.is_null() {
        return None;
    }
    let raw = match err {
        Value::String(s) => s.clone(),
        Value::Object(obj) => obj
            .get("message")
            .or_else(|| obj.get("detail"))
            .or_else(|| obj.get("error"))
            .and_then(Value::as_str)
            .map(String::from)
            .unwrap_or_else(|| err.to_string()),
        other => other.to_string(),
    };
    let msg = format_provider_message(&raw);
    Some(if msg.is_empty() {
        "unknown provider error".to_string()
    } else {
        msg
    })
}

/// Parse one complete SSE event (`event:` plus `data:` lines) strictly.
/// Terminator variants are normalized; provider errors and malformed JSON
/// frames produce explicit `Err`s rather than silent empty answers.
fn parse_sse_frame(event: Option<&str>, payload: &str) -> Result<SseFrame, String> {
    if event == Some("error") {
        let msg = format_provider_message(payload);
        return Err(if msg.is_empty() {
            "AI SSE error event (no message)".to_string()
        } else {
            format!("AI SSE error event: {}", msg)
        });
    }
    let trimmed = payload.trim();
    let upper = trimmed.to_ascii_uppercase();
    if upper.starts_with("[DONE]") || event == Some("done") || event == Some("end") {
        return Ok(SseFrame::Done);
    }
    if upper.starts_with("[DONE") {
        return Err(format!(
            "AI SSE non-standard terminator: {}",
            format_provider_message(trimmed)
        ));
    }
    let v: Value = serde_json::from_str(trimmed).map_err(|_| {
        format!(
            "AI SSE malformed JSON frame: {}",
            format_provider_message(trimmed)
        )
    })?;
    if let Some(msg) = extract_error_message(&v) {
        return Err(format!("AI provider error: {}", msg));
    }
    let delta = v
        .get("choices")
        .and_then(|c| c.get(0))
        .and_then(|c| c.get("delta"));
    if let Some(content) = delta.and_then(|d| d.get("content")) {
        if let Some(text) = content.as_str() {
            return Ok(SseFrame::Content(text.to_string()));
        }
        if !content.is_null() {
            return Ok(SseFrame::NoText {
                reasoning: delta.and_then(|d| d.get("reasoning_content")).is_some(),
                non_string_content: true,
            });
        }
    }
    let reasoning = delta
        .and_then(|d| d.get("reasoning_content"))
        .map(|r| !r.is_null())
        .unwrap_or(false);
    Ok(SseFrame::NoText {
        reasoning,
        non_string_content: false,
    })
}

/// Compatibility helper returning the content delta of a single `data:` payload,
/// or `None` for terminators, errors, malformed JSON, and non-content frames.
/// Strict streaming uses [`parse_sse_frame`] instead.
#[allow(dead_code)]
pub fn parse_openai_sse_data(data: &str) -> Option<String> {
    match parse_sse_frame(None, data) {
        Ok(SseFrame::Content(text)) => Some(text),
        _ => None,
    }
}

/// Aggregates SSE field lines into complete events, dispatched on a blank line
/// or at end of stream.
#[derive(Default)]
struct SseFrameParser {
    event: Option<String>,
    data: Vec<String>,
    has_fields: bool,
}

impl SseFrameParser {
    fn push_line(&mut self, line: &str) -> Option<Result<SseFrame, String>> {
        if line.is_empty() {
            return self.dispatch();
        }
        if line.starts_with(':') {
            return None; // SSE comment / keepalive
        }
        if let Some(value) = line.strip_prefix("event:") {
            self.event = Some(value.trim().to_string());
            self.has_fields = true;
        } else if let Some(value) = line.strip_prefix("data:") {
            self.data
                .push(value.strip_prefix(' ').unwrap_or(value).to_string());
            self.has_fields = true;
        } else if line.trim_start().starts_with('{') {
            // Some providers send a plain JSON error body on HTTP 200 without SSE framing.
            if let Err(e) = parse_sse_frame(None, line.trim()) {
                return Some(Err(e));
            }
        }
        None
    }

    fn dispatch(&mut self) -> Option<Result<SseFrame, String>> {
        if !self.has_fields {
            return None;
        }
        let event = self.event.take();
        let data_lines = std::mem::take(&mut self.data);
        self.has_fields = false;
        let event = event.as_deref();
        if data_lines.is_empty() {
            if event == Some("error") {
                return Some(Err("AI SSE error event (no message)".to_string()));
            }
            if matches!(event, Some("done") | Some("end")) {
                return Some(Ok(SseFrame::Done));
            }
            return None;
        }
        Some(parse_sse_frame(event, &data_lines.join("\n")))
    }

    fn finish(mut self) -> Option<Result<SseFrame, String>> {
        self.dispatch()
    }
}

fn no_text_diagnostic(saw_reasoning: bool, saw_non_string_content: bool) -> Option<String> {
    match (saw_reasoning, saw_non_string_content) {
        (true, true) => Some("only reasoning_content and non-string content frames".to_string()),
        (true, false) => Some("only reasoning_content frames".to_string()),
        (false, true) => Some("only non-string content frames".to_string()),
        (false, false) => None,
    }
}

/// Incremental SSE line decoder operating on raw transport bytes.
/// Multibyte UTF-8 sequences split across TCP chunks are reassembled before
/// a whole line is decoded, so no replacement characters are introduced.
struct SseLineDecoder {
    raw: Vec<u8>,
}

impl SseLineDecoder {
    fn new() -> Self {
        Self { raw: Vec::new() }
    }

    fn push(&mut self, bytes: &[u8]) -> Result<Vec<String>, String> {
        self.raw.extend_from_slice(bytes);
        if self.raw.len() > MAX_SSE_LINE_BYTES {
            return Err(format!("AI SSE line exceeds {} bytes", MAX_SSE_LINE_BYTES));
        }
        let mut lines = Vec::new();
        while let Some(pos) = self.raw.iter().position(|&b| b == b'\n') {
            let mut line: Vec<u8> = self.raw.drain(..=pos).collect();
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            if line.len() > MAX_SSE_LINE_BYTES {
                return Err(format!("AI SSE line exceeds {} bytes", MAX_SSE_LINE_BYTES));
            }
            let text =
                String::from_utf8(line).map_err(|e| format!("AI SSE invalid UTF-8: {}", e))?;
            lines.push(text);
        }
        Ok(lines)
    }

    fn finish(mut self) -> Result<Option<String>, String> {
        if self.raw.is_empty() {
            return Ok(None);
        }
        if self.raw.last() == Some(&b'\r') {
            self.raw.pop();
        }
        if self.raw.len() > MAX_SSE_LINE_BYTES {
            return Err(format!("AI SSE line exceeds {} bytes", MAX_SSE_LINE_BYTES));
        }
        let text =
            String::from_utf8(self.raw).map_err(|e| format!("AI SSE invalid UTF-8: {}", e))?;
        Ok(Some(text))
    }
}

pub async fn stream_chat<F>(
    cfg: &LensConfig,
    system_prompt: &str,
    user_prompt: &str,
    mut on_chunk: F,
    cancel: CancellationToken,
    total_timeout: Duration,
) -> Result<String, String>
where
    F: FnMut(&str),
{
    let budget = StreamBudget::new(cancel, total_timeout);
    let endpoint = resolve_endpoint(cfg);
    let api_key = resolve_api_key(cfg);
    let url = format!("{}/chat/completions", endpoint);

    let mut req = shared_stream_client().post(&url).json(&json!({
        "model": cfg.model,
        "stream": true,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": user_prompt }
        ]
    }));
    if let Some(key) = &api_key {
        req = req.bearer_auth(key);
    }

    let resp = budget
        .run(req.send(), budget.idle, "response headers")
        .await?
        .map_err(|e| format!("Request error ({}): {}", url, e))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = match budget
            .run(resp.text(), ERROR_BODY_TIMEOUT, "error body")
            .await
        {
            Ok(Ok(text)) => text,
            Ok(Err(e)) => format!("<unreadable body: {}>", e),
            Err(e) => format!("<unreadable body: {}>", e),
        };
        return Err(format!("AI HTTP {}: {}", status, body));
    }

    let mut full = String::new();
    let mut decoder = SseLineDecoder::new();
    let mut parser = SseFrameParser::default();
    let mut stream = resp.bytes_stream();
    let mut clean_done = false;
    let mut saw_reasoning = false;
    let mut saw_non_string_content = false;

    let mut handle_frame = |frame: SseFrame, full: &mut String| -> Result<bool, String> {
        match frame {
            SseFrame::Done => Ok(true),
            SseFrame::Content(piece) => {
                if piece.is_empty() {
                    return Ok(false);
                }
                if full.len().saturating_add(piece.len()) > MAX_ANSWER_BYTES {
                    return Err(format!("AI answer exceeds {} bytes", MAX_ANSWER_BYTES));
                }
                full.push_str(&piece);
                on_chunk(&piece);
                Ok(false)
            }
            SseFrame::NoText {
                reasoning,
                non_string_content,
            } => {
                saw_reasoning |= reasoning;
                saw_non_string_content |= non_string_content;
                Ok(false)
            }
        }
    };

    'frames: loop {
        if budget.cancel.is_cancelled() {
            return Err("AI request cancelled".to_string());
        }
        let next_chunk = budget
            .run(stream.next(), budget.idle, "stream chunk")
            .await?;
        let Some(chunk_res) = next_chunk else {
            break 'frames;
        };
        let bytes = chunk_res.map_err(|e| format!("Stream read error: {}", e))?;
        for line in decoder.push(&bytes)? {
            if let Some(frame) = parser.push_line(&line) {
                if handle_frame(frame?, &mut full)? {
                    clean_done = true;
                    break 'frames;
                }
            }
        }
    }
    if !clean_done {
        if let Some(line) = decoder.finish()? {
            if let Some(frame) = parser.push_line(&line) {
                if handle_frame(frame?, &mut full)? {
                    clean_done = true;
                }
            }
        }
        if !clean_done {
            if let Some(frame) = parser.finish() {
                if handle_frame(frame?, &mut full)? {
                    clean_done = true;
                }
            }
        }
    }

    let diagnostic = if full.is_empty() {
        no_text_diagnostic(saw_reasoning, saw_non_string_content)
    } else {
        None
    };
    if !clean_done {
        if full.is_empty() {
            let detail = diagnostic
                .as_deref()
                .map(|d| format!(" ({}; no text rendered)", d))
                .unwrap_or_default();
            return Err(format!(
                "AI stream ended without [DONE] terminator (dropped connection or empty response{})",
                detail
            ));
        }
        eprintln!("[lens] AI stream ended without [DONE] terminator; response may be incomplete");
    } else if let Some(diagnostic) = diagnostic {
        eprintln!(
            "[lens] AI stream yielded no text: {}; no content rendered",
            diagnostic
        );
    }

    Ok(full)
}

/// Read a response body under the request's total budget, phase limit, and byte cap.
async fn read_bounded_body(
    resp: reqwest::Response,
    budget: &StreamBudget,
    max_bytes: usize,
    phase_limit: Duration,
    what: &str,
) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    let mut stream = resp.bytes_stream();
    loop {
        let next = budget.run(stream.next(), phase_limit, what).await?;
        let Some(chunk) = next else { break };
        let chunk = chunk.map_err(|e| format!("Stream read error: {}", e))?;
        if body.len().saturating_add(chunk.len()) > max_bytes {
            return Err(format!("AI {} exceeds {} bytes", what, max_bytes));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// Discover models with an explicit wall-clock timeout (see [`MODELS_TIMEOUT_DEFAULT`]).
pub async fn list_models_with_timeout(
    cfg: &LensConfig,
    total_timeout: Duration,
) -> Result<Vec<String>, String> {
    let budget = StreamBudget::new(CancellationToken::new(), total_timeout);
    let endpoint = resolve_endpoint(cfg);
    let api_key = resolve_api_key(cfg);
    let url = format!("{}/models", endpoint);

    let mut req = shared_api_client().get(&url);
    if let Some(key) = &api_key {
        req = req.bearer_auth(key);
    }

    let resp = budget
        .run(req.send(), budget.idle, "models response headers")
        .await?
        .map_err(|e| format!("Request error ({}): {}", url, e))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = match read_bounded_body(
            resp,
            &budget,
            MAX_PROVIDER_MESSAGE_BYTES * 4,
            ERROR_BODY_TIMEOUT,
            "models error body",
        )
        .await
        {
            Ok(bytes) => format_provider_message(&String::from_utf8_lossy(&bytes)),
            Err(e) => format!("<unreadable body: {}>", format_provider_message(&e)),
        };
        let body = if body.is_empty() {
            "no message".to_string()
        } else {
            body
        };
        return Err(format!("AI HTTP {}: {}", status, body));
    }
    let bytes = read_bounded_body(
        resp,
        &budget,
        MAX_MODELS_BODY_BYTES,
        budget.idle,
        "models response body",
    )
    .await?;
    let text = String::from_utf8(bytes).map_err(|e| {
        format!(
            "AI /models invalid UTF-8: {}",
            format_provider_message(&e.to_string())
        )
    })?;
    let v: Value = serde_json::from_str(&text).map_err(|_| {
        format!(
            "AI /models malformed JSON: {}",
            format_provider_message(&text)
        )
    })?;
    if let Some(msg) = extract_error_message(&v) {
        return Err(format!("AI provider error: {}", msg));
    }
    let data = v
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| "AI /models malformed schema: missing data array".to_string())?;
    let mut models = Vec::with_capacity(data.len());
    for (idx, entry) in data.iter().enumerate() {
        let id = entry
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                format!(
                    "AI /models malformed schema: data[{}] missing string id",
                    idx
                )
            })?;
        models.push(id.to_string());
    }
    Ok(models)
}

pub async fn list_models(cfg: &LensConfig) -> Result<Vec<String>, String> {
    list_models_with_timeout(cfg, models_timeout()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_openai_sse_chunks_and_done() {
        let line = r#"{"choices":[{"delta":{"content":"hello "}}]}"#;
        assert_eq!(parse_openai_sse_data(line).as_deref(), Some("hello "));
        assert_eq!(parse_openai_sse_data("[DONE]"), None);
    }

    #[test]
    fn parse_openai_sse_data_edge_cases() {
        // Malformed or truncated JSON → None, no panic.
        assert_eq!(parse_openai_sse_data("{not json"), None);
        assert_eq!(
            parse_openai_sse_data(r#"{"choices":[{"delta":{"content":"hi"})"#),
            None
        );

        // Empty / whitespace-only string → None, no panic.
        assert_eq!(parse_openai_sse_data(""), None);
        assert_eq!(parse_openai_sse_data("   "), None);

        // Valid JSON but missing "choices" / empty choices array → None.
        assert_eq!(parse_openai_sse_data(r#"{"id":"x"}"#), None);
        assert_eq!(parse_openai_sse_data(r#"{"choices":[]}"#), None);

        // delta missing "content" field → None.
        assert_eq!(
            parse_openai_sse_data(r#"{"choices":[{"delta":{"role":"assistant"}}]}"#),
            None
        );

        // content is null → None (as_str() fails).
        assert_eq!(
            parse_openai_sse_data(r#"{"choices":[{"delta":{"content":null}}]}"#),
            None
        );

        // content present but empty string → Some(""), still streamed.
        assert_eq!(
            parse_openai_sse_data(r#"{"choices":[{"delta":{"content":""}}]}"#).as_deref(),
            Some("")
        );

        // Non-string content (number) → None.
        assert_eq!(
            parse_openai_sse_data(r#"{"choices":[{"delta":{"content":42}}]}"#),
            None
        );

        // finish_reason-only chunk (no delta) → None.
        assert_eq!(
            parse_openai_sse_data(r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#),
            None
        );
    }

    fn cfg_for(endpoint: String) -> LensConfig {
        LensConfig {
            endpoint: Some(endpoint),
            ..LensConfig::default()
        }
    }

    fn sse_body(piece: &str, repeat: usize) -> String {
        let frame = format!(
            "data: {{\"choices\":[{{\"delta\":{{\"content\":\"{}\"}}}}]}}\n\n",
            piece
        );
        frame.repeat(repeat)
    }

    fn mock_http_server(
        response: String,
        trickle: Option<Duration>,
    ) -> (String, std::thread::JoinHandle<()>) {
        mock_http_server_chunks(response, trickle, 24)
    }

    fn mock_http_server_chunks(
        response: String,
        trickle: Option<Duration>,
        chunk_size: usize,
    ) -> (String, std::thread::JoinHandle<()>) {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let addr = listener.local_addr().expect("local addr");
        let handle = std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut req_buf = [0u8; 4096];
            let _ = stream.read(&mut req_buf);
            match trickle {
                Some(delay) => {
                    for piece in response.as_bytes().chunks(chunk_size) {
                        if stream.write_all(piece).is_err() {
                            break;
                        }
                        let _ = stream.flush();
                        std::thread::sleep(delay);
                    }
                }
                None => {
                    let _ = stream.write_all(response.as_bytes());
                }
            }
        });
        (format!("http://{}", addr), handle)
    }

    #[tokio::test]
    async fn stream_chat_streams_full_text() {
        let body = sse_body("a", 3);
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let (endpoint, server) = mock_http_server(response, None);
        let cfg = cfg_for(endpoint);
        let mut chunks = Vec::new();
        let full = stream_chat(
            &cfg,
            "sys",
            "usr",
            |c| chunks.push(c.to_string()),
            CancellationToken::new(),
            Duration::from_secs(5),
        )
        .await
        .expect("stream should succeed");
        assert_eq!(full, "aaa");
        assert_eq!(chunks, vec!["a", "a", "a"]);
        let _ = server.join();
    }

    #[tokio::test]
    async fn cancellation_short_circuits_before_request() {
        let (tx, cancel) = CancellationToken::pair();
        let _ = tx.send(true);
        let cfg = cfg_for("http://127.0.0.1:1".to_string());
        let mut chunks = Vec::new();
        let res = tokio::time::timeout(
            Duration::from_secs(2),
            stream_chat(
                &cfg,
                "sys",
                "usr",
                |c| chunks.push(c.to_string()),
                cancel,
                Duration::from_secs(5),
            ),
        )
        .await
        .expect("cancelled request must not hang");
        assert_eq!(res.unwrap_err(), "AI request cancelled");
        assert!(chunks.is_empty());
    }

    #[tokio::test]
    async fn cancel_token_aborts_inflight_stream() {
        let body = sse_body("x", 40);
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let (endpoint, server) = mock_http_server(response, Some(Duration::from_millis(30)));
        let cfg = cfg_for(endpoint);
        let (tx, cancel) = CancellationToken::pair();
        let mut chunks = Vec::new();
        let res = tokio::time::timeout(
            Duration::from_secs(3),
            stream_chat(
                &cfg,
                "sys",
                "usr",
                |c| {
                    chunks.push(c.to_string());
                    let _ = tx.send(true);
                },
                cancel,
                Duration::from_secs(10),
            ),
        )
        .await
        .expect("cancelled stream must not hang");
        assert_eq!(res.unwrap_err(), "AI request cancelled");
        assert_eq!(chunks.len(), 1);
        let _ = server.join();
    }

    #[tokio::test]
    async fn total_deadline_aborts_trickling_stream() {
        let body = sse_body("a", 40);
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let (endpoint, server) = mock_http_server(response, Some(Duration::from_millis(20)));
        let cfg = cfg_for(endpoint);
        let mut chunks = Vec::new();
        let res = tokio::time::timeout(
            Duration::from_secs(3),
            stream_chat(
                &cfg,
                "sys",
                "usr",
                |c| chunks.push(c.to_string()),
                CancellationToken::new(),
                Duration::from_millis(300),
            ),
        )
        .await
        .expect("trickling stream must not hang");
        let err = res.expect_err("total deadline must fire");
        assert!(err.contains("total timeout"), "unexpected error: {err}");
        assert!(
            !chunks.is_empty(),
            "expected at least one chunk before deadline"
        );
        let _ = server.join();
    }

    #[tokio::test]
    async fn error_body_read_is_bounded_by_total_deadline() {
        let body = "x".repeat(4096);
        let response = format!(
            "HTTP/1.1 500 Internal Server Error\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let (endpoint, server) = mock_http_server(response, Some(Duration::from_millis(40)));
        let cfg = cfg_for(endpoint);
        let res = tokio::time::timeout(
            Duration::from_secs(3),
            stream_chat(
                &cfg,
                "sys",
                "usr",
                |_| {},
                CancellationToken::new(),
                Duration::from_millis(200),
            ),
        )
        .await
        .expect("error body read must not hang");
        let err = res.expect_err("500 must return an error");
        assert!(err.contains("AI HTTP 500"), "unexpected error: {err}");
        let _ = server.join();
    }

    #[tokio::test]
    async fn total_deadline_aborts_stalling_headers_inside_idle_timeout() {
        let response = "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello".to_string();
        // Each trickled chunk arrives well inside the 120s idle timeout, so
        // only the short total deadline can terminate this request.
        let (endpoint, server) = mock_http_server(response, Some(Duration::from_millis(400)));
        let cfg = cfg_for(endpoint);
        let res = tokio::time::timeout(
            Duration::from_secs(2),
            stream_chat(
                &cfg,
                "sys",
                "usr",
                |_| {},
                CancellationToken::new(),
                Duration::from_millis(120),
            ),
        )
        .await
        .expect("stalling headers must not hang");
        let err = res.expect_err("total deadline must fire");
        assert!(err.contains("total timeout"), "unexpected error: {err}");
        let _ = server.join();
    }

    #[tokio::test]
    async fn stalling_headers_are_bounded_by_total_deadline() {
        use std::io::Read;
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let addr = listener.local_addr().expect("local addr");
        let server = std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut req_buf = [0u8; 4096];
            let _ = stream.read(&mut req_buf);
            // Never send headers: only the total deadline can end this request.
            std::thread::sleep(Duration::from_secs(2));
        });
        let cfg = cfg_for(format!("http://{}", addr));
        let res = tokio::time::timeout(
            Duration::from_secs(2),
            stream_chat(
                &cfg,
                "sys",
                "usr",
                |_| {},
                CancellationToken::new(),
                Duration::from_millis(150),
            ),
        )
        .await
        .expect("stalling headers must not hang");
        let err = res.expect_err("total deadline must fire");
        assert!(err.contains("total timeout"), "unexpected error: {err}");
        let _ = server.join();
    }

    #[tokio::test]
    async fn budget_enforces_phase_limit_and_total_deadline() {
        let budget = StreamBudget::new(CancellationToken::new(), Duration::from_secs(10));
        let err = budget
            .run(
                std::future::pending::<()>(),
                ERROR_BODY_TIMEOUT.min(Duration::from_millis(50)),
                "error body",
            )
            .await
            .unwrap_err();
        assert!(
            err.contains("no error body within limit"),
            "unexpected error: {err}"
        );

        let budget = StreamBudget::new(CancellationToken::new(), Duration::from_millis(50));
        let err = budget
            .run(
                std::future::pending::<()>(),
                Duration::from_secs(10),
                "response headers",
            )
            .await
            .unwrap_err();
        assert!(err.contains("total timeout"), "unexpected error: {err}");
    }

    fn sse_frame(content: &str) -> String {
        format!(
            "data: {{\"choices\":[{{\"delta\":{{\"content\":{}}}}}]}}\n\n",
            serde_json::to_string(content).expect("serialize content")
        )
    }

    #[tokio::test]
    async fn stream_chat_preserves_split_multibyte_utf8() {
        let pieces = ["caffè", " — ", "日本語", " 🚀"];
        let body: String = pieces.iter().map(|p| sse_frame(p)).collect();
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        // 1-byte writes split every multibyte UTF-8 sequence across TCP reads.
        let (endpoint, server) =
            mock_http_server_chunks(response, Some(Duration::from_millis(1)), 1);
        let cfg = cfg_for(endpoint);
        let mut chunks = Vec::new();
        let full = stream_chat(
            &cfg,
            "sys",
            "usr",
            |c| chunks.push(c.to_string()),
            CancellationToken::new(),
            Duration::from_secs(10),
        )
        .await
        .expect("split UTF-8 stream should succeed");
        assert_eq!(full, "caffè — 日本語 🚀");
        assert_eq!(chunks, pieces);
        let _ = server.join();
    }

    #[tokio::test]
    async fn oversized_sse_line_returns_error() {
        let body = format!(
            "data: {{\"choices\":[{{\"delta\":{{\"content\":\"{}\"}}}}]}}\n\n",
            "a".repeat(MAX_SSE_LINE_BYTES)
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let (endpoint, server) = mock_http_server(response, None);
        let cfg = cfg_for(endpoint);
        let mut chunks = Vec::new();
        let res = tokio::time::timeout(
            Duration::from_secs(5),
            stream_chat(
                &cfg,
                "sys",
                "usr",
                |c| chunks.push(c.to_string()),
                CancellationToken::new(),
                Duration::from_secs(10),
            ),
        )
        .await
        .expect("oversized line must not hang");
        let err = res.expect_err("oversized line must fail");
        assert!(err.contains("SSE line exceeds"), "unexpected error: {err}");
        assert!(chunks.is_empty());
        let _ = server.join();
    }

    #[tokio::test]
    async fn oversized_answer_returns_error() {
        let piece = "a".repeat(64 * 1024);
        let body = sse_frame(&piece).repeat(MAX_ANSWER_BYTES / piece.len() + 2);
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let (endpoint, server) = mock_http_server(response, None);
        let cfg = cfg_for(endpoint);
        let mut chunks = 0usize;
        let res = tokio::time::timeout(
            Duration::from_secs(10),
            stream_chat(
                &cfg,
                "sys",
                "usr",
                |_| chunks += 1,
                CancellationToken::new(),
                Duration::from_secs(20),
            ),
        )
        .await
        .expect("oversized answer must not hang");
        let err = res.expect_err("oversized answer must fail");
        assert!(err.contains("answer exceeds"), "unexpected error: {err}");
        assert!(chunks > 0);
        let _ = server.join();
    }

    #[tokio::test]
    async fn empty_content_pieces_are_not_emitted() {
        let body = format!("{}{}{}", sse_frame(""), sse_frame("ok"), sse_frame(""));
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let (endpoint, server) = mock_http_server(response, None);
        let cfg = cfg_for(endpoint);
        let mut chunks = Vec::new();
        let full = stream_chat(
            &cfg,
            "sys",
            "usr",
            |c| chunks.push(c.to_string()),
            CancellationToken::new(),
            Duration::from_secs(5),
        )
        .await
        .expect("stream should succeed");
        assert_eq!(full, "ok");
        assert_eq!(chunks, vec!["ok"]);
        let _ = server.join();
    }

    #[tokio::test]
    async fn done_terminator_with_whitespace_and_suffix_is_clean() {
        // Trailing whitespace/suffix and case variations are normalized as a
        // clean terminator; frames arriving after [DONE] are never parsed.
        let body = format!(
            "{}data: [DONE]   \n\ndata: {{not json}}\n\n",
            sse_frame("hello")
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let (endpoint, server) = mock_http_server(response, None);
        let cfg = cfg_for(endpoint);
        let mut chunks = Vec::new();
        let full = stream_chat(
            &cfg,
            "sys",
            "usr",
            |c| chunks.push(c.to_string()),
            CancellationToken::new(),
            Duration::from_secs(5),
        )
        .await
        .expect("normalized [DONE] must terminate cleanly");
        assert_eq!(full, "hello");
        assert_eq!(chunks, vec!["hello"]);
        let _ = server.join();
    }

    #[tokio::test]
    async fn event_error_frame_returns_bounded_redacted_message() {
        let secret = "sk-abcdefghijklmnopqrstuvwxyz1234";
        let body = format!(
            "{}event: error\ndata: {{\"message\":\"upstream failed for api_key={} Bearer supersecrettoken {}\"}}\n\n",
            sse_frame("partial "),
            secret,
            "y".repeat(3000)
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let (endpoint, server) = mock_http_server(response, None);
        let cfg = cfg_for(endpoint);
        let mut chunks = Vec::new();
        let err = stream_chat(
            &cfg,
            "sys",
            "usr",
            |c| chunks.push(c.to_string()),
            CancellationToken::new(),
            Duration::from_secs(5),
        )
        .await
        .expect_err("event: error must fail");
        assert!(
            err.contains("AI SSE error event"),
            "unexpected error: {err}"
        );
        assert!(err.contains("[REDACTED]"), "unexpected error: {err}");
        assert!(err.contains("Bearer [REDACTED]"), "unexpected error: {err}");
        assert!(!err.contains(secret), "secret leaked in error: {err}");
        assert!(
            !err.contains("supersecrettoken"),
            "secret leaked in error: {err}"
        );
        assert!(err.contains("[truncated]"), "message not bounded: {err}");
        assert!(err.len() < 1200, "message not bounded: {}", err.len());
        assert_eq!(chunks, vec!["partial "]);
        let _ = server.join();
    }

    #[tokio::test]
    async fn top_level_error_frame_is_bounded_and_redacted() {
        let secret = "sk-abcdefghijklmnopqrstuvwxyz1234";
        let body = format!(
            "data: {{\"error\":{{\"message\":\"quota exceeded api_key={} {}\"}}}}\n\n",
            secret,
            "x".repeat(3000)
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let (endpoint, server) = mock_http_server(response, None);
        let cfg = cfg_for(endpoint);
        let err = stream_chat(
            &cfg,
            "sys",
            "usr",
            |_| {},
            CancellationToken::new(),
            Duration::from_secs(5),
        )
        .await
        .expect_err("top-level error object must fail");
        assert!(err.contains("AI provider error"), "unexpected error: {err}");
        assert!(err.contains("quota exceeded"), "unexpected error: {err}");
        assert!(err.contains("[REDACTED]"), "unexpected error: {err}");
        assert!(!err.contains(secret), "secret leaked in error: {err}");
        assert!(err.contains("[truncated]"), "message not bounded: {err}");
        assert!(err.len() < 1200, "message not bounded: {}", err.len());
        let _ = server.join();
    }

    #[tokio::test]
    async fn raw_json_error_body_on_200_is_reported() {
        let body = r#"{"error":{"message":"model unavailable Bearer supersecrettoken"}}"#;
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let (endpoint, server) = mock_http_server(response, None);
        let cfg = cfg_for(endpoint);
        let err = stream_chat(
            &cfg,
            "sys",
            "usr",
            |_| {},
            CancellationToken::new(),
            Duration::from_secs(5),
        )
        .await
        .expect_err("raw JSON error must fail");
        assert!(err.contains("AI provider error"), "unexpected error: {err}");
        assert!(
            !err.contains("supersecrettoken"),
            "secret leaked in error: {err}"
        );
        let _ = server.join();
    }

    #[tokio::test]
    async fn truncated_json_frame_returns_error_without_panic() {
        let body = format!(
            "{}data: {{\"choices\":[{{\"delta\":{{\"content\":\"hi\"}}}}\n\n",
            sse_frame("ok")
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let (endpoint, server) = mock_http_server(response, None);
        let cfg = cfg_for(endpoint);
        let mut chunks = Vec::new();
        let err = stream_chat(
            &cfg,
            "sys",
            "usr",
            |c| chunks.push(c.to_string()),
            CancellationToken::new(),
            Duration::from_secs(5),
        )
        .await
        .expect_err("malformed JSON frame must fail");
        assert!(
            err.contains("AI SSE malformed JSON frame"),
            "unexpected error: {err}"
        );
        assert_eq!(chunks, vec!["ok"]);
        let _ = server.join();
    }

    #[tokio::test]
    async fn non_standard_done_terminator_returns_error() {
        let body = format!("{}data: [DONE\n\n", sse_frame("ok"));
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let (endpoint, server) = mock_http_server(response, None);
        let cfg = cfg_for(endpoint);
        let err = stream_chat(
            &cfg,
            "sys",
            "usr",
            |_| {},
            CancellationToken::new(),
            Duration::from_secs(5),
        )
        .await
        .expect_err("truncated terminator must fail");
        assert!(
            err.contains("non-standard terminator"),
            "unexpected error: {err}"
        );
        let _ = server.join();
    }

    #[tokio::test]
    async fn only_reasoning_and_non_string_frames_emit_diagnostic() {
        assert_eq!(
            no_text_diagnostic(true, false).as_deref(),
            Some("only reasoning_content frames")
        );
        assert_eq!(
            no_text_diagnostic(false, true).as_deref(),
            Some("only non-string content frames")
        );
        assert!(no_text_diagnostic(false, false).is_none());

        let body = concat!(
            "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"thinking\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":42}}]}\n\n",
            "data: [DONE]\n\n"
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let (endpoint, server) = mock_http_server(response, None);
        let cfg = cfg_for(endpoint);
        let mut chunks = Vec::new();
        let full = stream_chat(
            &cfg,
            "sys",
            "usr",
            |c| chunks.push(c.to_string()),
            CancellationToken::new(),
            Duration::from_secs(5),
        )
        .await
        .expect("clean reasoning-only stream succeeds with diagnostic");
        assert_eq!(full, "");
        assert!(chunks.is_empty());
        let _ = server.join();

        // Without a terminator the same stream is explicitly reported as
        // dropped/empty, including the reasoning-only diagnostic.
        let body = "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"thinking\"}}]}\n\n";
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let (endpoint, server) = mock_http_server(response, None);
        let cfg = cfg_for(endpoint);
        let err = stream_chat(
            &cfg,
            "sys",
            "usr",
            |_| {},
            CancellationToken::new(),
            Duration::from_secs(5),
        )
        .await
        .expect_err("unterminated reasoning-only stream must fail");
        assert!(
            err.contains("without [DONE] terminator") && err.contains("reasoning_content"),
            "unexpected error: {err}"
        );
        let _ = server.join();
    }

    #[test]
    fn models_timeout_default_is_configurable_and_aligned_with_streaming() {
        assert_eq!(MODELS_TIMEOUT_DEFAULT, STREAM_IDLE_TIMEOUT);
        assert_eq!(models_timeout_from_env(None), Duration::from_secs(120));
        assert_eq!(
            models_timeout_from_env(Some("  30 ")),
            Duration::from_secs(30)
        );
        for invalid in [Some(""), Some("0"), Some("-5"), Some("abc"), Some("1.5")] {
            assert_eq!(
                models_timeout_from_env(invalid),
                MODELS_TIMEOUT_DEFAULT,
                "invalid override should fall back: {invalid:?}"
            );
        }
    }

    fn mock_models_response(
        body: &str,
        status_line: &str,
    ) -> (String, std::thread::JoinHandle<()>) {
        let response = format!(
            "{}\r\nContent-Length: {}\r\n\r\n{}",
            status_line,
            body.len(),
            body
        );
        mock_http_server(response, None)
    }

    #[tokio::test]
    async fn list_models_returns_ids_and_distinguishes_empty_data() {
        let (endpoint, server) = mock_models_response(
            r#"{"data":[{"id":"qwen3.5:9b-mlx"},{"id":"gemma4:12b-mlx"}]}"#,
            "HTTP/1.1 200 OK",
        );
        let models = list_models(&cfg_for(endpoint))
            .await
            .expect("valid model list must succeed");
        assert_eq!(models, vec!["qwen3.5:9b-mlx", "gemma4:12b-mlx"]);
        let _ = server.join();

        // A genuinely empty list is valid, not a schema error.
        let (endpoint, server) = mock_models_response(r#"{"data":[]}"#, "HTTP/1.1 200 OK");
        let models = list_models(&cfg_for(endpoint))
            .await
            .expect("empty data array must return an empty list");
        assert!(models.is_empty());
        let _ = server.join();
    }

    #[tokio::test]
    async fn list_models_rejects_malformed_schema_and_json() {
        let bad_bodies = [
            r#"{"models":["a"]}"#,
            r#"{"data":{}}"#,
            r#"{"data":["qwen"]}"#,
            r#"{"data":[{"name":"qwen"}]}"#,
            r#"{"data":[{"id":42}]}"#,
            r#"{"data":[{"id":""}]}"#,
            r#"{"data":[{"id":"ok"},{}]}"#,
            r#"{"error":{"message":"model service unavailable"}}"#,
        ];
        for body in bad_bodies {
            let (endpoint, server) = mock_models_response(body, "HTTP/1.1 200 OK");
            let err = list_models(&cfg_for(endpoint))
                .await
                .expect_err("malformed /models response must fail");
            assert!(
                err.contains("malformed schema") || err.contains("AI provider error"),
                "unexpected error for {body}: {err}"
            );
            let _ = server.join();
        }

        let (endpoint, server) = mock_models_response("{not json", "HTTP/1.1 200 OK");
        let err = list_models(&cfg_for(endpoint))
            .await
            .expect_err("invalid JSON must fail");
        assert!(err.contains("malformed JSON"), "unexpected error: {err}");
        let _ = server.join();
    }

    #[tokio::test]
    async fn list_models_non_success_body_is_bounded_and_redacted() {
        let secret = "sk-abcdefghijklmnopqrstuvwxyz1234";
        let body = format!(
            r#"{{"error":{{"message":"denied for api_key={} {}"}}}}"#,
            secret,
            "x".repeat(3000)
        );
        let (endpoint, server) = mock_models_response(&body, "HTTP/1.1 401 Unauthorized");
        let err = list_models(&cfg_for(endpoint))
            .await
            .expect_err("401 must return an error");
        assert!(err.contains("AI HTTP 401"), "unexpected error: {err}");
        assert!(err.contains("[REDACTED]"), "unexpected error: {err}");
        assert!(err.contains("[truncated]"), "message not bounded: {err}");
        assert!(!err.contains(secret), "secret leaked in error: {err}");
        assert!(err.len() < 1400, "message not bounded: {}", err.len());
        let _ = server.join();
    }

    #[tokio::test]
    async fn list_models_honors_configured_timeout() {
        use std::io::Read;
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let addr = listener.local_addr().expect("local addr");
        let server = std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut req_buf = [0u8; 4096];
            let _ = stream.read(&mut req_buf);
            // Never send headers: only the configured total timeout can end this.
            std::thread::sleep(Duration::from_secs(1));
        });
        let cfg = cfg_for(format!("http://{}", addr));
        let res = tokio::time::timeout(
            Duration::from_secs(2),
            list_models_with_timeout(&cfg, Duration::from_millis(150)),
        )
        .await
        .expect("discovery must not hang");
        let err = res.expect_err("stalling /models must time out");
        assert!(err.contains("total timeout"), "unexpected error: {err}");
        let _ = server.join();
    }
}
