use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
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
    #[serde(default)]
    pub auto_approve_cmds: BTreeSet<String>,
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
            auto_approve_cmds: BTreeSet::new(),
        }
    }
}

impl LensConfig {
    /// Returns true if `cmd` is in the exact-match auto-approve set.
    /// Matching is exact only: no prefix, substring, or wildcard matching.
    pub fn is_auto_approved(&self, cmd: &str) -> bool {
        self.auto_approve_cmds.contains(cmd)
    }

    /// Adds `cmd` to the auto-approve set. Rejects empty or whitespace-only
    /// entries. Returns an error message on rejection.
    pub fn add_auto_approved(&mut self, cmd: &str) -> Result<(), String> {
        if cmd.trim().is_empty() {
            return Err("Cannot auto-approve an empty command".to_string());
        }
        self.auto_approve_cmds.insert(cmd.to_string());
        Ok(())
    }

    /// Removes `cmd` from the auto-approve set. Returns true if it was present.
    pub fn remove_auto_approved(&mut self, cmd: &str) -> bool {
        self.auto_approve_cmds.remove(cmd)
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

/// Applies a provider preset or raw `http(s)://` endpoint target.
///
/// A raw `http(s)://` URL sets `provider = "custom"`. Custom endpoints do not
/// map to a provider-specific environment variable: authenticate with
/// `LENS_API_KEY` or persist a key under `cfg.api_keys["custom"]`
/// (`/apikey custom <key>`, or the optional key argument after the URL).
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

/// Resolves the bearer token for `stream_chat` and `list_models`.
///
/// A non-empty `cfg.api_keys` entry keyed by lowercased `cfg.provider` wins;
/// otherwise provider-specific environment variables are used. For a `custom`
/// endpoint (`apply_endpoint_target` with an `http(s)://` URL), the provider
/// name is `"custom"`, so provider-specific variables such as `OPENAI_API_KEY`
/// or `GLB_OMLX_API_KEY` are **not** consulted: set `LENS_API_KEY`, or store the
/// key as `cfg.api_keys["custom"]` via `/apikey custom <key>`.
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
    use std::sync::Mutex;
    use tempfile::tempdir;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    /// Restores the previous value of an environment variable on drop so tests
    /// never leak overrides into other unit tests.
    struct EnvOverride {
        var: &'static str,
        previous: Option<String>,
    }

    impl EnvOverride {
        fn set(var: &'static str, value: &str) -> Self {
            let previous = std::env::var(var).ok();
            std::env::set_var(var, value);
            Self { var, previous }
        }

        fn clear(var: &'static str) -> Self {
            let previous = std::env::var(var).ok();
            std::env::remove_var(var);
            Self { var, previous }
        }
    }

    impl Drop for EnvOverride {
        fn drop(&mut self) {
            match &self.previous {
                Some(value) => std::env::set_var(self.var, value),
                None => std::env::remove_var(self.var),
            }
        }
    }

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

    #[test]
    fn auto_approve_defaults_empty() {
        let cfg = LensConfig::default();
        assert!(cfg.auto_approve_cmds.is_empty());
        assert!(!cfg.is_auto_approved("ls"));
    }

    #[test]
    fn auto_approve_deserializes_without_field() {
        // Backward compatibility: old configs without autoApprove_cmds.
        let raw = r#"{"provider":"ollama","model":"qwen3.5:9b-mlx"}"#;
        let cfg: LensConfig = serde_json::from_str(raw).unwrap();
        assert!(cfg.auto_approve_cmds.is_empty());
        assert_eq!(cfg.provider, "ollama");
    }

    #[test]
    fn auto_approve_save_reload_round_trip() {
        let tmp = tempdir().unwrap();
        let mut cfg = LensConfig::default();
        cfg.add_auto_approved("git status").unwrap();
        cfg.add_auto_approved("ls -la").unwrap();
        save_config_to(tmp.path(), &cfg).unwrap();

        let reloaded = load_config_from(tmp.path());
        assert!(reloaded.is_auto_approved("git status"));
        assert!(reloaded.is_auto_approved("ls -la"));
        assert_eq!(reloaded, cfg);
    }

    #[test]
    fn auto_approve_rejects_empty_entries() {
        let mut cfg = LensConfig::default();
        assert!(cfg.add_auto_approved("").is_err());
        assert!(cfg.add_auto_approved("   ").is_err());
        assert!(cfg.auto_approve_cmds.is_empty());
    }

    #[test]
    fn auto_approve_exact_match_only() {
        let mut cfg = LensConfig::default();
        cfg.add_auto_approved("git status").unwrap();
        // Exact match only: no prefix, substring, or wildcard matches.
        assert!(cfg.is_auto_approved("git status"));
        assert!(!cfg.is_auto_approved("git"));
        assert!(!cfg.is_auto_approved("git status --short"));
        assert!(!cfg.is_auto_approved("git status --short extra"));
        assert!(!cfg.is_auto_approved("status"));
        assert!(!cfg.is_auto_approved("git status*"));
        assert!(!cfg.is_auto_approved("*"));
        assert!(!cfg.is_auto_approved("GIT STATUS"));
        assert!(cfg.remove_auto_approved("git status"));
        assert!(!cfg.is_auto_approved("git status"));
        assert!(!cfg.remove_auto_approved("git status"));
    }

    #[test]
    fn resolve_api_key_custom_provider_uses_lens_api_key_or_config() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut cfg = LensConfig::default();
        apply_endpoint_target(&mut cfg, "https://example.invalid/v1", None, None).unwrap();
        assert_eq!(cfg.provider, "custom");

        let env_key = EnvOverride::set("LENS_API_KEY", "isolated-env-custom-key");
        assert_eq!(
            resolve_api_key(&cfg).as_deref(),
            Some("isolated-env-custom-key")
        );

        // cfg.api_keys["custom"] takes precedence over LENS_API_KEY.
        cfg.api_keys
            .insert("custom".to_string(), "configured-custom-key".to_string());
        assert_eq!(
            resolve_api_key(&cfg).as_deref(),
            Some("configured-custom-key")
        );

        // Without either, custom endpoints resolve no key (provider-specific
        // env vars are not consulted for the custom provider).
        cfg.api_keys.remove("custom");
        drop(env_key);
        let _cleared = EnvOverride::clear("LENS_API_KEY");
        assert_eq!(resolve_api_key(&cfg), None);
    }
}
