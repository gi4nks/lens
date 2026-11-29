use crate::config::LensConfig;
use reqwest::Client;
use serde_json::{json, Value};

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
    let resp = Client::new()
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

pub async fn query_sapiens(cfg: &LensConfig, kind: &str, query: &str) -> Result<Value, String> {
    let base = resolve_sapiens_url(cfg)
        .ok_or_else(|| "Sapiens URL not configured (use `/sapiens url <url>`)".to_string())?;
    let path = match kind {
        "documents" => "/v1/documents/search",
        _ => "/v1/memories/search",
    };
    let url = format!("{}{}", base, path);
    let mut req = Client::new().post(&url).json(&json!({
        "query": query,
        "scope": cfg.sapiens_scope.as_deref().unwrap_or("personal"),
        "limit": 5
    }));
    if let Some(tok) = resolve_sapiens_token(cfg) {
        req = req.bearer_auth(tok);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Sapiens request failed: {}", e))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Sapiens HTTP {}: {}", status.as_u16(), body));
    }
    resp.json::<Value>()
        .await
        .map_err(|e| format!("Invalid Sapiens JSON: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_configured_url_and_token() {
        let mut cfg = LensConfig::default();
        cfg.sapiens_url = Some("http://platone:8787/".to_string());
        cfg.sapiens_token = Some("tok_123".to_string());
        assert_eq!(
            resolve_sapiens_url(&cfg).as_deref(),
            Some("http://platone:8787")
        );
        assert_eq!(resolve_sapiens_token(&cfg).as_deref(), Some("tok_123"));
    }
}
