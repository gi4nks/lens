use crate::ai::{list_models, AiProvider};
use crate::config::{default_endpoint, load_config_from, save_config_to, LensConfig};
use owo_colors::OwoColorize;
use std::io::{self, BufRead, Write};
use std::path::Path;
use tokio::runtime::Runtime;

fn prompt_line<R: BufRead, W: Write>(
    reader: &mut R,
    writer: &mut W,
    label: &str,
    default: &str,
) -> Result<String, String> {
    if default.is_empty() {
        write!(writer, "{} ", label).map_err(|e| e.to_string())?;
    } else {
        write!(writer, "{} [{}]: ", label, default.dimmed()).map_err(|e| e.to_string())?;
    }
    writer.flush().map_err(|e| e.to_string())?;
    let mut buf = String::new();
    reader.read_line(&mut buf).map_err(|e| e.to_string())?;
    let trimmed = buf.trim();
    if trimmed.is_empty() {
        Ok(default.to_string())
    } else {
        Ok(trimmed.to_string())
    }
}

fn prompt_bool<R: BufRead, W: Write>(
    reader: &mut R,
    writer: &mut W,
    label: &str,
    default: bool,
) -> Result<bool, String> {
    let hint = if default { "Y/n" } else { "y/N" };
    write!(writer, "{} [{}]: ", label, hint).map_err(|e| e.to_string())?;
    writer.flush().map_err(|e| e.to_string())?;
    let mut buf = String::new();
    reader.read_line(&mut buf).map_err(|e| e.to_string())?;
    match buf.trim().to_lowercase().as_str() {
        "" => Ok(default),
        "y" | "yes" | "on" | "true" | "1" => Ok(true),
        "n" | "no" | "off" | "false" | "0" => Ok(false),
        _ => Ok(default),
    }
}

pub fn run_setup(home: &Path) -> Result<LensConfig, String> {
    let stdin = io::stdin();
    let mut reader = stdin.lock();
    let mut stdout = io::stdout();
    run_setup_with_io(home, &mut reader, &mut stdout, true)
}

pub fn run_setup_with_io<R: BufRead, W: Write>(
    home: &Path,
    reader: &mut R,
    writer: &mut W,
    discover_models: bool,
) -> Result<LensConfig, String> {
    let mut cfg = load_config_from(home);
    let cfg_path = home.join("config.json");

    writeln!(
        writer,
        "{}\n{}",
        "Lens Interactive Setup".cyan().bold(),
        format!("Config file: {} (press Enter to keep [default])", cfg_path.display()).dimmed()
    )
    .map_err(|e| e.to_string())?;

    // 1. AI Provider
    loop {
        let p = prompt_line(
            reader,
            writer,
            "1. AI provider (ollama, omlx, opencode, openai, anthropic, gemini)",
            &cfg.provider,
        )?;
        if let Some(parsed) = AiProvider::parse(&p) {
            if parsed.as_str() != cfg.provider {
                cfg.endpoint = None;
            }
            cfg.provider = parsed.as_str().to_string();
            break;
        }
        writeln!(writer, "Unknown provider `{}`. Try again.", p).map_err(|e| e.to_string())?;
    }

    // 2. Endpoint URL
    let ep_default = cfg
        .endpoint
        .clone()
        .unwrap_or_else(|| default_endpoint(&cfg.provider).to_string());
    let ep = prompt_line(reader, writer, "2. Provider endpoint URL", &ep_default)?;
    if ep == default_endpoint(&cfg.provider) {
        cfg.endpoint = None;
    } else {
        cfg.endpoint = Some(ep);
    }

    // 3. API Key
    let key_hint = if cfg.api_keys.contains_key(&cfg.provider) {
        "saved (Enter to keep)"
    } else {
        "optional"
    };
    let key_prompt = format!("3. API key for `{}` [{}]:", cfg.provider, key_hint);
    let key_input = prompt_line(reader, writer, &key_prompt, "")?;
    if !key_input.is_empty() {
        cfg.api_keys.insert(cfg.provider.clone(), key_input);
    }

    // 4. Model (with optional live model discovery)
    let mut model_default = cfg.model.clone();
    if discover_models {
        if let Ok(rt) = Runtime::new() {
            if let Ok(models) = rt.block_on(list_models(&cfg)) {
                if !models.is_empty() {
                    let _ = writeln!(writer, "   Available models for `{}`:", cfg.provider);
                    for m in models.iter().take(10) {
                        let _ = writeln!(writer, "     - {}", m);
                    }
                    if !models.contains(&model_default) {
                        model_default = models[0].clone();
                    }
                }
            }
        }
    }
    cfg.model = prompt_line(reader, writer, "4. Default AI model", &model_default)?;

    // 5. Shell & Editor
    cfg.default_shell = prompt_line(reader, writer, "5. Default shell", &cfg.default_shell)?;
    cfg.editor = prompt_line(reader, writer, "6. Preferred editor", &cfg.editor)?;

    // 6. Toggles
    cfg.harriet_enabled = prompt_bool(
        reader,
        writer,
        "7. Enable Harriet deterministic policy engine?",
        cfg.harriet_enabled,
    )?;
    cfg.nl_auto = prompt_bool(
        reader,
        writer,
        "8. Enable automatic natural-language routing (/nl)?",
        cfg.nl_auto,
    )?;
    cfg.show_cmd_id = prompt_bool(
        reader,
        writer,
        "9. Print [#id · ms] badge after each command?",
        cfg.show_cmd_id,
    )?;

    // 7. Sapiens (optional)
    let sap_default = cfg.sapiens_url.clone().unwrap_or_default();
    let sap_label = if sap_default.is_empty() {
        "10. Sapiens URL (optional, e.g. http://platone:8787):"
    } else {
        "10. Sapiens URL"
    };
    let sap_url = prompt_line(reader, writer, sap_label, &sap_default)?;
    if sap_url.trim().is_empty() {
        cfg.sapiens_url = None;
    } else {
        cfg.sapiens_url = Some(sap_url);
        let scope_default = cfg
            .sapiens_scope
            .clone()
            .unwrap_or_else(|| "personal".to_string());
        cfg.sapiens_scope = Some(prompt_line(reader, writer, "    Sapiens scope", &scope_default)?);
        let tok_hint = if cfg.sapiens_token.is_some() {
            "saved (Enter to keep)"
        } else {
            "optional"
        };
        let tok_prompt = format!("    Sapiens Bearer token [{}]:", tok_hint);
        let tok = prompt_line(reader, writer, &tok_prompt, "")?;
        if !tok.is_empty() {
            cfg.sapiens_token = Some(tok);
        }
    }

    save_config_to(home, &cfg)?;

    writeln!(
        writer,
        "\n{} Saved to {}\n{}",
        "✓ Setup complete!".green().bold(),
        cfg_path.display().to_string().cyan(),
        "Next: run `lens`, `/models`, `/harriet doctor`, or `/config`.".dimmed()
    )
    .map_err(|e| e.to_string())?;

    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use tempfile::tempdir;

    #[test]
    fn runs_interactive_setup_and_persists_config() {
        let tmp = tempdir().unwrap();
        let input = "\
omlx
http://parmenide:8001/v1
sk-test-123
qwen3.5:9b-mlx
/bin/zsh
nvim
y
y
n
http://platone:8787
work
sap-tok-1
";
        let mut reader = Cursor::new(input.as_bytes());
        let mut out = Vec::new();
        let cfg = run_setup_with_io(tmp.path(), &mut reader, &mut out, false).unwrap();

        assert_eq!(cfg.provider, "omlx");
        assert_eq!(cfg.endpoint, None);
        assert_eq!(cfg.api_keys.get("omlx").map(String::as_str), Some("sk-test-123"));
        assert_eq!(cfg.model, "qwen3.5:9b-mlx");
        assert_eq!(cfg.editor, "nvim");
        assert!(cfg.harriet_enabled);
        assert!(cfg.nl_auto);
        assert!(!cfg.show_cmd_id);
        assert_eq!(cfg.sapiens_url.as_deref(), Some("http://platone:8787"));
        assert_eq!(cfg.sapiens_scope.as_deref(), Some("work"));
        assert_eq!(cfg.sapiens_token.as_deref(), Some("sap-tok-1"));

        let reloaded = load_config_from(tmp.path());
        assert_eq!(reloaded, cfg);
    }
}
