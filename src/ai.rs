use crate::config::{resolve_api_key, resolve_endpoint, LensConfig};
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::{json, Value};
use std::sync::OnceLock;
use std::time::Duration;

const STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(120);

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

pub async fn stream_chat<F>(
    cfg: &LensConfig,
    system_prompt: &str,
    user_prompt: &str,
    mut on_chunk: F,
) -> Result<String, String>
where
    F: FnMut(&str),
{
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

    let resp = tokio::time::timeout(STREAM_IDLE_TIMEOUT, req.send())
        .await
        .map_err(|_| {
            format!(
                "Request timeout ({}): no response headers within {}s",
                url,
                STREAM_IDLE_TIMEOUT.as_secs()
            )
        })?
        .map_err(|e| format!("Request error ({}): {}", url, e))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp
            .text()
            .await
            .unwrap_or_else(|e| format!("<unreadable body: {}>", e));
        return Err(format!("AI HTTP {}: {}", status, body));
    }

    let mut full = String::new();
    let mut buf = String::new();
    let mut stream = resp.bytes_stream();

    loop {
        let next_chunk = tokio::time::timeout(STREAM_IDLE_TIMEOUT, stream.next())
            .await
            .map_err(|_| {
                format!(
                    "Stream idle timeout: no chunk within {}s",
                    STREAM_IDLE_TIMEOUT.as_secs()
                )
            })?;
        let Some(chunk_res) = next_chunk else {
            break;
        };
        let bytes = chunk_res.map_err(|e| format!("Stream read error: {}", e))?;
        buf.push_str(&String::from_utf8_lossy(&bytes));

        while let Some(pos) = buf.find('\n') {
            let line = buf[..pos].trim_end_matches('\r').to_string();
            buf.drain(..=pos);

            if let Some(data) = line.strip_prefix("data:") {
                let payload = data.trim();
                if let Some(piece) = parse_openai_sse_data(payload) {
                    full.push_str(&piece);
                    on_chunk(&piece);
                }
            }
        }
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
            parse_openai_sse_data(
                r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#
            ),
            None
        );
    }
}
