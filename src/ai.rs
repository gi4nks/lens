use crate::config::{resolve_api_key, resolve_endpoint, LensConfig};
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::{json, Value};
use std::sync::OnceLock;
use std::time::Duration;

fn shared_stream_client() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(120))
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiProvider {
    Ollama,
    Omlx,
    Opencode,
    Openai,
    Anthropic,
    Gemini,
}

impl AiProvider {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_lowercase().as_str() {
            "ollama" => Some(Self::Ollama),
            "omlx" => Some(Self::Omlx),
            "opencode" => Some(Self::Opencode),
            "openai" => Some(Self::Openai),
            "anthropic" | "claude" => Some(Self::Anthropic),
            "gemini" | "google" => Some(Self::Gemini),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Ollama => "ollama",
            Self::Omlx => "omlx",
            Self::Opencode => "opencode",
            Self::Openai => "openai",
            Self::Anthropic => "anthropic",
            Self::Gemini => "gemini",
        }
    }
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
        .map(|s| s.to_string())
}

pub fn parse_anthropic_sse_data(data: &str) -> Option<String> {
    let v: Value = serde_json::from_str(data).ok()?;
    if v.get("type")?.as_str()? != "content_block_delta" {
        return None;
    }
    v.get("delta")?
        .get("text")?
        .as_str()
        .map(|s| s.to_string())
}

pub fn parse_gemini_sse_data(data: &str) -> Option<String> {
    let v: Value = serde_json::from_str(data).ok()?;
    v.get("candidates")?
        .get(0)?
        .get("content")?
        .get("parts")?
        .get(0)?
        .get("text")?
        .as_str()
        .map(|s| s.to_string())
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
    let provider = AiProvider::parse(&cfg.provider).unwrap_or(AiProvider::Ollama);
    let endpoint = resolve_endpoint(cfg);
    let api_key = resolve_api_key(cfg);
    let client = shared_stream_client();

    let resp = match provider {
        AiProvider::Ollama | AiProvider::Omlx | AiProvider::Opencode | AiProvider::Openai => {
            let url = format!("{}/chat/completions", endpoint);
            let mut req = client.post(&url).json(&json!({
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
            req.send().await.map_err(|e| format!("Request error ({}): {}", url, e))?
        }
        AiProvider::Anthropic => {
            let key = api_key.ok_or_else(|| "Missing ANTHROPIC_API_KEY".to_string())?;
            let url = format!("{}/messages", endpoint);
            client
                .post(&url)
                .header("x-api-key", key)
                .header("anthropic-version", "2023-06-01")
                .json(&json!({
                    "model": cfg.model,
                    "max_tokens": 2048,
                    "stream": true,
                    "system": system_prompt,
                    "messages": [{ "role": "user", "content": user_prompt }]
                }))
                .send()
                .await
                .map_err(|e| format!("Request error ({}): {}", url, e))?
        }
        AiProvider::Gemini => {
            let key = api_key.ok_or_else(|| "Missing GEMINI_API_KEY".to_string())?;
            let url = format!(
                "{}/models/{}:streamGenerateContent?alt=sse&key={}",
                endpoint, cfg.model, key
            );
            client
                .post(&url)
                .json(&json!({
                    "systemInstruction": { "parts": [{ "text": system_prompt }] },
                    "contents": [{ "role": "user", "parts": [{ "text": user_prompt }] }]
                }))
                .send()
                .await
                .map_err(|e| format!("Request error: {}", e))?
        }
    };

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("AI HTTP {}: {}", status, body));
    }

    let mut full = String::new();
    let mut buf = String::new();
    let mut stream = resp.bytes_stream();

    while let Some(chunk_res) = stream.next().await {
        let bytes = chunk_res.map_err(|e| format!("Stream read error: {}", e))?;
        buf.push_str(&String::from_utf8_lossy(&bytes));

        while let Some(pos) = buf.find('\n') {
            let line = buf[..pos].trim_end_matches('\r').to_string();
            buf.drain(..=pos);

            if let Some(data) = line.strip_prefix("data:").map(str::trim) {
                let piece = match provider {
                    AiProvider::Anthropic => parse_anthropic_sse_data(data),
                    AiProvider::Gemini => parse_gemini_sse_data(data),
                    _ => parse_openai_sse_data(data),
                };
                if let Some(text) = piece {
                    if !text.is_empty() {
                        on_chunk(&text);
                        full.push_str(&text);
                    }
                }
            }
        }
    }

    Ok(full)
}

pub async fn list_models(cfg: &LensConfig) -> Result<Vec<String>, String> {
    let provider = AiProvider::parse(&cfg.provider).unwrap_or(AiProvider::Ollama);
    let endpoint = resolve_endpoint(cfg);
    let api_key = resolve_api_key(cfg);
    let client = shared_api_client();

    match provider {
        AiProvider::Ollama | AiProvider::Omlx | AiProvider::Opencode | AiProvider::Openai => {
            let url = format!("{}/models", endpoint);
            let mut req = client.get(&url);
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
            let v: Value = resp.json().await.map_err(|e| format!("JSON error: {}", e))?;
            let ids = v
                .get("data")
                .and_then(|d| d.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|m| m.get("id").and_then(|id| id.as_str()).map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            Ok(ids)
        }
        AiProvider::Anthropic => Ok(vec![
            "claude-sonnet-4-20250514".into(),
            "claude-3-5-haiku-20241022".into(),
        ]),
        AiProvider::Gemini => Ok(vec![
            "gemini-2.5-flash".into(),
            "gemini-2.5-pro".into(),
        ]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_openai_sse_chunks_and_done() {
        assert_eq!(parse_openai_sse_data("[DONE]"), None);
        let chunk = r#"{"choices":[{"delta":{"content":"hello "}}]}"#;
        assert_eq!(parse_openai_sse_data(chunk).as_deref(), Some("hello "));
    }

    #[test]
    fn parses_anthropic_sse_chunks() {
        let ping = r#"{"type":"ping"}"#;
        assert_eq!(parse_anthropic_sse_data(ping), None);
        let delta = r#"{"type":"content_block_delta","delta":{"type":"text_delta","text":"world"}}"#;
        assert_eq!(parse_anthropic_sse_data(delta).as_deref(), Some("world"));
    }

    #[test]
    fn parses_gemini_sse_chunks() {
        let chunk = r#"{"candidates":[{"content":{"parts":[{"text":"ciao"}]}}]}"#;
        assert_eq!(parse_gemini_sse_data(chunk).as_deref(), Some("ciao"));
    }
}
