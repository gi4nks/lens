use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LensConfig {
    #[serde(default = "default_provider")]
    pub provider: String,
    #[serde(default = "default_model")]
    pub model: String,
    #[serde(default)]
    pub endpoint: Option<String>,
    #[serde(default = "default_shell")]
    pub default_shell: String,
    #[serde(default = "default_editor")]
    pub editor: String,
    #[serde(default = "default_history_max")]
    pub history_max: usize,
    #[serde(default)]
    pub api_keys: HashMap<String, String>,
    #[serde(default)]
    pub aliases: HashMap<String, String>,
    #[serde(default)]
    pub sapiens_url: Option<String>,
    #[serde(default)]
    pub sapiens_scope: Option<String>,
    #[serde(default)]
    pub sapiens_token: Option<String>,
    #[serde(default)]
    pub nl_auto: bool,
    #[serde(default = "default_harriet_enabled")]
    pub harriet_enabled: bool,
    #[serde(default = "default_harriet_enabled")]
    pub show_cmd_id: bool,
    #[serde(default = "default_theme")]
    pub theme: String,
}

fn default_theme() -> String {
    "default".to_string()
}

fn default_harriet_enabled() -> bool {
    true
}

fn default_provider() -> String {
    "ollama".to_string()
}

fn default_model() -> String {
    "qwen3.5:9b-mlx".to_string()
}

fn default_shell() -> String {
    std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_string())
}

fn default_editor() -> String {
    std::env::var("EDITOR").unwrap_or_else(|_| "vim".to_string())
}

fn default_history_max() -> usize {
    5000
}

impl Default for LensConfig {
    fn default() -> Self {
        Self {
            provider: default_provider(),
            model: default_model(),
            endpoint: None,
            default_shell: default_shell(),
            editor: default_editor(),
            history_max: default_history_max(),
            api_keys: HashMap::new(),
            aliases: HashMap::new(),
            sapiens_url: None,
            sapiens_scope: None,
            sapiens_token: None,
            nl_auto: false,
            harriet_enabled: true,
            show_cmd_id: true,
            theme: default_theme(),
        }
    }
}

pub fn lens_home_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("LENS_HOME") {
        return PathBuf::from(override_dir);
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".lens");
    }
    PathBuf::from(".lens")
}

pub fn load_config_from(dir: &Path) -> LensConfig {
    let path = dir.join("config.json");
    if !path.exists() {
        return LensConfig::default();
    }
    match fs::read_to_string(&path) {
        Ok(raw) => serde_json::from_str::<LensConfig>(&raw).unwrap_or_default(),
        Err(_) => LensConfig::default(),
    }
}

pub fn save_config_to(dir: &Path, cfg: &LensConfig) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("Failed to create config dir: {}", e))?;
    let path = dir.join("config.json");
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| format!("Failed to serialize config: {}", e))?;
    fs::write(&path, json).map_err(|e| format!("Failed to write {}: {}", path.display(), e))
}

pub fn default_endpoint(provider: &str) -> &'static str {
    match provider.to_lowercase().as_str() {
        "openrouter" => "https://openrouter.ai/api/v1",
        "ollama" => "http://localhost:11434/v1",
        "omlx" => "http://localhost:8001/v1",
        "opencode" => "http://localhost:4096/v1",
        "openai" => "https://api.openai.com/v1",
        "gemini" => "https://generativelanguage.googleapis.com/v1beta/openai",
        _ => "http://localhost:11434/v1",
    }
}

pub fn is_known_preset(name: &str) -> bool {
    matches!(
        name.trim().to_lowercase().as_str(),
        "openrouter" | "omlx" | "ollama" | "opencode" | "openai" | "gemini"
    )
}

pub fn apply_endpoint_target(
    cfg: &mut LensConfig,
    target: &str,
    arg1: Option<&str>,
    arg2: Option<&str>,
) -> Result<(), String> {
    let trimmed = target.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        cfg.provider = "custom".to_string();
        cfg.endpoint = Some(trimmed.trim_end_matches('/').to_string());
        if let Some(key) = arg1.filter(|s| !s.trim().is_empty()) {
            cfg.api_keys
                .insert("custom".to_string(), key.trim().to_string());
        }
        return Ok(());
    }
    let lower = trimmed.to_lowercase();
    if !is_known_preset(&lower) {
        return Err(format!(
            "Unknown preset `{}`. Use: openrouter, omlx, ollama, opencode, openai, gemini, or an http(s):// URL.",
            trimmed
        ));
    }
    cfg.provider = lower.clone();
    match arg1.map(str::trim).filter(|s| !s.is_empty()) {
        Some(v) if v.starts_with("http://") || v.starts_with("https://") => {
            cfg.endpoint = Some(v.trim_end_matches('/').to_string());
            if let Some(key) = arg2.map(str::trim).filter(|s| !s.is_empty()) {
                cfg.api_keys.insert(lower, key.to_string());
            }
        }
        Some(key) => {
            cfg.endpoint = None;
            cfg.api_keys.insert(lower, key.to_string());
        }
        None => {
            cfg.endpoint = None;
        }
    }
    Ok(())
}

pub fn resolve_endpoint(cfg: &LensConfig) -> String {
    cfg.endpoint
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default_endpoint(&cfg.provider))
        .trim_end_matches('/')
        .to_string()
}

pub fn resolve_api_key(cfg: &LensConfig) -> Option<String> {
    let key_name = cfg.provider.to_lowercase();
    if let Some(k) = cfg.api_keys.get(&key_name).filter(|s| !s.trim().is_empty()) {
        return Some(k.trim().to_string());
    }
    let env_vars: &[&str] = match key_name.as_str() {
        "openrouter" => &["OPENROUTER_API_KEY"],
        "openai" => &["OPENAI_API_KEY"],
        "gemini" => &["GEMINI_API_KEY", "GOOGLE_API_KEY"],
        "omlx" => &["GLB_OMLX_API_KEY", "OMLX_API_KEY"],
        "opencode" => &["OPENCODE_API_KEY"],
        _ => &["LENS_API_KEY"],
    };
    for var in env_vars {
        if let Ok(val) = std::env::var(var) {
            if !val.trim().is_empty() {
                return Some(val.trim().to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn loads_defaults_when_missing() {
        let tmp = tempdir().unwrap();
        let cfg = load_config_from(tmp.path());
        assert_eq!(cfg.provider, "ollama");
        assert_eq!(cfg.history_max, 5000);
    }

    #[test]
    fn saves_and_reloads_config() {
        let tmp = tempdir().unwrap();
        let mut cfg = LensConfig {
            provider: "omlx".to_string(),
            model: "qwen3.5:9b-mlx".to_string(),
            ..Default::default()
        };
        cfg.api_keys
            .insert("omlx".to_string(), "secret".to_string());
        save_config_to(tmp.path(), &cfg).unwrap();

        let reloaded = load_config_from(tmp.path());
        assert_eq!(reloaded, cfg);
        assert_eq!(resolve_endpoint(&reloaded), "http://localhost:8001/v1");
        assert_eq!(resolve_api_key(&reloaded).as_deref(), Some("secret"));
    }
}
