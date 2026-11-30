use crate::config::LensConfig;
use reqwest::Client;
use serde_json::{json, Value};
use std::sync::OnceLock;
use std::time::Duration;

fn sapiens_client() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_else(|_| Client::new())
    })
}

pub fn resolve_sapiens_url(cfg: &LensConfig) -> Option<String> {
    cfg.sapiens_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.trim_end_matches('/').to_string())
        .or_else(|| {
            std::env::var("SAPIENS_URL")
                .ok()
                .map(|s| s.trim().trim_end_matches('/').to_string())
                .filter(|s| !s.is_empty())
        })
}

pub fn resolve_sapiens_token(cfg: &LensConfig) -> Option<String> {
    cfg.sapiens_token
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| {
            std::env::var("SAPIENS_TOKEN")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
}

pub async fn health_check(cfg: &LensConfig) -> Result<String, String> {
    let base = resolve_sapiens_url(cfg)
        .ok_or_else(|| "Sapiens URL not configured (use `/sapiens url <url>`)".to_string())?;
    let url = format!("{}/live", base);
    let resp = sapiens_client()
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Sapiens request failed: {}", e))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if status.is_success() {
        Ok(format!("HTTP {} {}", status.as_u16(), body.trim()))
    } else {
        Err(format!("HTTP {}: {}", status.as_u16(), body.trim()))
    }
}

fn resolved_scope(cfg: &LensConfig) -> &str {
    cfg.sapiens_scope.as_deref().unwrap_or("personal")
}

async fn send_sapiens_json(
    cfg: &LensConfig,
    method: reqwest::Method,
    path: &str,
    body: Option<Value>,
) -> Result<Value, String> {
    let base = resolve_sapiens_url(cfg)
        .ok_or_else(|| "Sapiens URL not configured (use `/sapiens url <url>`)".to_string())?;
    let url = format!("{}{}", base, path);
    let mut req = sapiens_client().request(method, &url);
    if let Some(payload) = body {
        req = req.json(&payload);
    }
    if let Some(tok) = resolve_sapiens_token(cfg) {
        req = req.bearer_auth(tok);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Sapiens request failed: {}", e))?;
    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("Sapiens HTTP {}: {}", status.as_u16(), text));
    }
    resp.json::<Value>()
        .await
        .map_err(|e| format!("Invalid Sapiens JSON: {}", e))
}

pub async fn query_sapiens(cfg: &LensConfig, kind: &str, query: &str) -> Result<Value, String> {
    let path = match kind {
        "documents" => "/v1/documents/search",
        _ => "/v1/memories/search",
    };
    send_sapiens_json(
        cfg,
        reqwest::Method::POST,
        path,
        Some(json!({
            "query": query,
            "scope": resolved_scope(cfg),
            "limit": 5
        })),
    )
    .await
}

pub fn build_proposal_payload(cfg: &LensConfig, text: &str) -> Value {
    json!({
        "text": text,
        "scope": resolved_scope(cfg),
    })
}

pub fn proposal_decision_path(id: &str, decision: &str) -> Result<String, String> {
    let trimmed = id.trim();
    if trimmed.is_empty() || trimmed.contains('/') {
        return Err("Invalid proposal id".to_string());
    }
    match decision {
        "confirm" | "reject" => Ok(format!("/v1/memories/proposals/{}/{}", trimmed, decision)),
        _ => Err(format!("Unsupported proposal decision: {}", decision)),
    }
}

pub async fn propose_memory(cfg: &LensConfig, text: &str) -> Result<Value, String> {
    send_sapiens_json(
        cfg,
        reqwest::Method::POST,
        "/v1/memories/proposals",
        Some(build_proposal_payload(cfg, text)),
    )
    .await
}

pub async fn list_proposals(cfg: &LensConfig) -> Result<Value, String> {
    send_sapiens_json(cfg, reqwest::Method::GET, "/v1/memories/proposals", None).await
}

pub async fn decide_proposal(cfg: &LensConfig, id: &str, decision: &str) -> Result<Value, String> {
    let path = proposal_decision_path(id, decision)?;
    send_sapiens_json(cfg, reqwest::Method::POST, &path, Some(json!({}))).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_configured_url_and_token() {
        let cfg = LensConfig {
            sapiens_url: Some("http://localhost:8787/".to_string()),
            sapiens_token: Some("tok_123".to_string()),
            ..Default::default()
        };
        assert_eq!(
            resolve_sapiens_url(&cfg).as_deref(),
            Some("http://localhost:8787")
        );
        assert_eq!(resolve_sapiens_token(&cfg).as_deref(), Some("tok_123"));
    }

    #[test]
    fn builds_proposal_payload_and_decision_paths() {
        let cfg = LensConfig {
            sapiens_scope: Some("work".to_string()),
            ..Default::default()
        };
        let payload = build_proposal_payload(&cfg, "remember this");
        assert_eq!(payload["text"], "remember this");
        assert_eq!(payload["scope"], "work");

        assert_eq!(
            proposal_decision_path("prop-42", "confirm").unwrap(),
            "/v1/memories/proposals/prop-42/confirm"
        );
        assert_eq!(
            proposal_decision_path("prop-42", "reject").unwrap(),
            "/v1/memories/proposals/prop-42/reject"
        );
        assert!(proposal_decision_path("bad/id", "confirm").is_err());
        assert!(proposal_decision_path("prop-42", "delete").is_err());
    }
}
