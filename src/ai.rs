use crate::config::{resolve_api_key, resolve_endpoint, LensConfig};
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
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_else(|_| Client::new())
    })
}

pub fn parse_openai_sse_data(data: &str) -> Option<String> {
    if data == "[DONE]" {
        return None;
    }
    let v: Value = serde_json::from_str(data).ok()?;
    v.get("choices")?
        .get(0)?
        .get("delta")?
        .get("content")?
        .as_str()
        .map(String::from)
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
        let text = String::from_utf8(self.raw)
            .map_err(|e| format!("AI SSE invalid UTF-8: {}", e))?;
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
    let mut stream = resp.bytes_stream();

    let mut handle_line = |line: &str, full: &mut String| -> Result<(), String> {
        let Some(data) = line.strip_prefix("data:") else {
            return Ok(());
        };
        let payload = data.trim();
        let Some(piece) = parse_openai_sse_data(payload) else {
            return Ok(());
        };
        if piece.is_empty() {
            return Ok(());
        }
        if full.len().saturating_add(piece.len()) > MAX_ANSWER_BYTES {
            return Err(format!("AI answer exceeds {} bytes", MAX_ANSWER_BYTES));
        }
        full.push_str(&piece);
        on_chunk(&piece);
        Ok(())
    };

    loop {
        if budget.cancel.is_cancelled() {
            return Err("AI request cancelled".to_string());
        }
        let next_chunk = budget
            .run(stream.next(), budget.idle, "stream chunk")
            .await?;
        let Some(chunk_res) = next_chunk else {
            break;
        };
        let bytes = chunk_res.map_err(|e| format!("Stream read error: {}", e))?;
        for line in decoder.push(&bytes)? {
            handle_line(&line, &mut full)?;
        }
    }
    if let Some(line) = decoder.finish()? {
        handle_line(&line, &mut full)?;
    }

    Ok(full)
}

pub async fn list_models(cfg: &LensConfig) -> Result<Vec<String>, String> {
    let endpoint = resolve_endpoint(cfg);
    let api_key = resolve_api_key(cfg);
    let url = format!("{}/models", endpoint);

    let mut req = shared_api_client().get(&url);
    if let Some(key) = &api_key {
        req = req.bearer_auth(key);
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("Request error ({}): {}", url, e))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let v: Value = resp
        .json()
        .await
        .map_err(|e| format!("JSON error: {}", e))?;
    Ok(v.get("data")
        .and_then(|d| d.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|m| m.get("id").and_then(|s| s.as_str()).map(String::from))
                .collect()
        })
        .unwrap_or_default())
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
            .run(std::future::pending::<()>(), ERROR_BODY_TIMEOUT.min(Duration::from_millis(50)), "error body")
            .await
            .unwrap_err();
        assert!(err.contains("no error body within limit"), "unexpected error: {err}");

        let budget = StreamBudget::new(CancellationToken::new(), Duration::from_millis(50));
        let err = budget
            .run(std::future::pending::<()>(), Duration::from_secs(10), "response headers")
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
        let body = format!(
            "{}{}{}",
            sse_frame(""),
            sse_frame("ok"),
            sse_frame("")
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
        .expect("stream should succeed");
        assert_eq!(full, "ok");
        assert_eq!(chunks, vec!["ok"]);
        let _ = server.join();
    }
}
