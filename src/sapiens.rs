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

pub fn canonical_facts_path(cfg: &LensConfig, keys: Option<&[&str]>, always_only: bool) -> String {
    let mut path = format!("/v1/facts/canonical?scope={}", resolved_scope(cfg));
    if always_only {
        path.push_str("&alwaysIncludeOnly=true");
    }
    if let Some(k) = keys {
        if !k.is_empty() {
            path.push_str(&format!("&keys={}", k.join(",")));
        }
    }
    path
}

pub async fn get_canonical_facts(cfg: &LensConfig, keys: Option<&[&str]>) -> Result<Value, String> {
    let path = canonical_facts_path(cfg, keys, false);
    send_sapiens_json(cfg, reqwest::Method::GET, &path, None).await
}

pub async fn set_canonical_fact(cfg: &LensConfig, key: &str, value: &str) -> Result<Value, String> {
    let key = key.trim();
    if key.is_empty() || key.contains('/') {
        return Err("Invalid canonical fact key".to_string());
    }
    send_sapiens_json(
        cfg,
        reqwest::Method::PUT,
        &format!("/v1/facts/canonical/{}", key),
        Some(json!({
            "scope": resolved_scope(cfg),
            "valueText": value.trim(),
            "alwaysInclude": true,
        })),
    )
    .await
}

pub async fn delete_canonical_fact(cfg: &LensConfig, key: &str) -> Result<(), String> {
    let key = key.trim();
    if key.is_empty() || key.contains('/') {
        return Err("Invalid canonical fact key".to_string());
    }
    let base = resolve_sapiens_url(cfg)
        .ok_or_else(|| "Sapiens URL not configured (use `/sapiens url <url>`)".to_string())?;
    let url = format!(
        "{}/v1/facts/canonical/{}?scope={}",
        base,
        key,
        resolved_scope(cfg)
    );
    let mut req = sapiens_client().delete(&url);
    if let Some(tok) = resolve_sapiens_token(cfg) {
        req = req.bearer_auth(tok);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Sapiens request failed: {}", e))?;
    let status = resp.status();
    if status.is_success() {
        Ok(())
    } else {
        let text = resp.text().await.unwrap_or_default();
        Err(format!("Sapiens HTTP {}: {}", status.as_u16(), text))
    }
}

pub fn format_canonical_facts_prompt(cfg: &LensConfig, rt: &tokio::runtime::Runtime) -> String {
    if resolve_sapiens_url(cfg).is_none() {
        return String::new();
    }
    let path = canonical_facts_path(cfg, None, true);
    let Ok(val) = rt.block_on(send_sapiens_json(cfg, reqwest::Method::GET, &path, None)) else {
        return String::new();
    };
    let Some(map) = val.get("facts").and_then(|v| v.as_object()) else {
        return String::new();
    };
    if map.is_empty() {
        return String::new();
    }
    let mut keys: Vec<&String> = map.keys().collect();
    keys.sort();
    let mut lines = vec![
        "[Sapiens Verified Canonical Facts (verbatim; never invent missing personal facts)]"
            .to_string(),
    ];
    for k in keys {
        if let Some(v) = map[k].get("value").and_then(|x| x.as_str()) {
            lines.push(format!("- {}: {}", k, v));
        }
    }
    lines.join("\n")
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

    #[test]
    fn builds_canonical_facts_path() {
        let cfg = LensConfig {
            sapiens_scope: Some("personal".to_string()),
            ..Default::default()
        };
        assert_eq!(
            canonical_facts_path(&cfg, None, true),
            "/v1/facts/canonical?scope=personal&alwaysIncludeOnly=true"
        );
        assert_eq!(
            canonical_facts_path(
                &cfg,
                Some(&["identity.full_name", "identity.residence_city"]),
                false
            ),
            "/v1/facts/canonical?scope=personal&keys=identity.full_name,identity.residence_city"
        );
    }
}
