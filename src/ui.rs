use crate::config::{default_endpoint, LensConfig};
use owo_colors::OwoColorize;
use std::path::Path;

pub fn format_short_cwd(cwd: &Path) -> String {
    if let Ok(home) = std::env::var("HOME") {
        let home_path = Path::new(&home);
        if let Ok(rel) = cwd.strip_prefix(home_path) {
            if rel.as_os_str().is_empty() {
                return "~".to_string();
            }
            return format!("~/{}", rel.display());
        }
    }
    cwd.display().to_string()
}

pub fn build_prompt(
    cwd: &Path,
    branch: Option<&str>,
    running_tasks: usize,
    last_exit: i32,
    nl_auto: bool,
) -> String {
    let short = format_short_cwd(cwd);
    let mut parts = vec!["◈".cyan().bold().to_string()];

    if let Some(b) = branch {
        parts.push(format!("({})", b).magenta().to_string());
    }
    if running_tasks > 0 {
        parts.push(format!("(⚙{})", running_tasks).yellow().to_string());
    }
    if nl_auto {
        parts.push("(nl)".yellow().to_string());
    }
    if last_exit != 0 {
        parts.push(format!("[{}]", last_exit).red().bold().to_string());
    }
    parts.push(short.blue().bold().to_string());

    let arrow = if last_exit != 0 {
        "❯".red().bold().to_string()
    } else {
        "❯".green().bold().to_string()
    };
    format!("{} {} ", parts.join(" "), arrow)
}

pub fn format_version_summary(cfg: &LensConfig) -> String {
    let harriet_badge = if cfg.harriet_enabled {
        "harriet:on".green().to_string()
    } else {
        "harriet:off".yellow().to_string()
    };
    format!(
        "{} {}  {}  {}",
        "lens".cyan().bold(),
        format!("v{}", env!("CARGO_PKG_VERSION")).dimmed(),
        format!("{}/{}", cfg.provider, cfg.model).white().bold(),
        harriet_badge
    )
}

pub fn print_version(cfg: &LensConfig) {
    println!("{}", format_version_summary(cfg));
}

pub fn print_banner(cfg: &LensConfig) {
    println!(
        "{}  {}",
        format_version_summary(cfg),
        "| ? ask · /goal · /config · /help".dimmed()
    );
}

fn help_row(cmd: &str, args: &str, desc: &str) {
    let used = cmd.chars().count() + if args.is_empty() { 0 } else { 1 + args.chars().count() };
    let pad = " ".repeat(42usize.saturating_sub(used).max(2));
    if args.is_empty() {
        println!("  {}{}{}", cmd.bold(), pad, desc.dimmed());
    } else {
        println!("  {} {}{}{}", cmd.bold(), args.yellow(), pad, desc.dimmed());
    }
}

pub fn print_help() {
    println!("{}", "Lens — Inline Terminal Assistant".bright_white().bold());

    println!("\n{} {}", "▸".cyan().bold(), "AI & Agent".cyan().bold());
    help_row("/gpt | ? | cmd | ?", "<query>", "Ask AI or pipe command output (`cmd | ? ...`)");
    help_row("/goal", "<obj> | --resume <id>", "Run or resume budgeted agent loop");
    help_row("/goals", "[id]", "List saved goal runs or inspect one by ID");
    help_row("/fix", "", "Diagnose and fix the last failed command");
    help_row("/nl", "[on | off]", "Auto-route non-shell natural language to AI");

    println!("\n{} {}", "▸".magenta().bold(), "OpenAI-Compatible AI & Models".magenta().bold());
    help_row("/use", "<preset|url> [url|key]", "Switch preset (openrouter, omlx, ollama, openai) or URL");
    help_row("/openrouter | /omlx | /ollama", "[url] [key]", "Quick switch shortcut");
    help_row("/model | /models", "[name]", "Show, switch, or list available models");
    help_row("/endpoint | /apikey", "<url> | <p> <k>", "Set custom endpoint URL or API key");

    println!("\n{} {}", "▸".yellow().bold(), "History & Tasks".yellow().bold());
    help_row("/history", "[--failed|--cwd|--since] [q]", "Search history (or `clear confirm`)");
    help_row("/last", "[n] [--failed]", "Show last N commands (or failed only)");
    help_row("/rerun | !<id> | !!", "<id> [--dry-run]", "Re-run command by ID or last (!!)");
    help_row("/stats", "", "Command stats, success rate & alias suggestions");
    help_row("/bg | /tasks | /output | /kill", "<cmd|id>", "Run, inspect, and stop background tasks");

    println!("\n{} {}", "▸".green().bold(), "Policy, Memory & Config".green().bold());
    help_row("/harriet", "[on | off | doctor]", "Manage Harriet deterministic policy engine");
    help_row("/sapiens", "<url|scope|test|search|...>", "Query or remember personal memories");
    help_row("/alias", "[name <cmd> | rm <name>]", "List, set, or remove shell aliases");
    help_row("/config | /settings", "[set <k> <v>]", "Show or update all configurable options");
    help_row("/setup", "", "Run interactive setup wizard (~/.lens/config.json)");
    help_row("/export | /clear | /copy", "[file|id]", "Export Q&A, clear screen, or copy to clipboard");
    help_row("/edit", "", "Compose multi-line command/query in shell_editor");
    help_row("/help | /doctor | /version | /q", "", "Show help, diagnostics, version, or exit Lens");
}

fn setting_row(key: &str, val: &str, hint: &str, on_badge: Option<bool>) {
    let rendered_val = match on_badge {
        Some(true) => format!("{:<28}", val).green().bold().to_string(),
        Some(false) => format!("{:<28}", val).yellow().to_string(),
        None if val == "unset" || val == "none" => format!("{:<28}", val).dimmed().to_string(),
        None => format!("{:<28}", val).bright_white().to_string(),
    };
    println!("  {:<18} {} {}", key.bold(), rendered_val, hint.dimmed());
}

pub fn print_full_config(cfg: &LensConfig, home: &Path) {
    let cfg_file = home.join("config.json");
    println!(
        "{} {}",
        "Lens Configuration".bright_white().bold(),
        format!("({})", cfg_file.display()).dimmed()
    );
    let mut key_names: Vec<_> = cfg.api_keys.keys().cloned().collect();
    key_names.sort();
    let keys_display = if key_names.is_empty() {
        "none".to_string()
    } else {
        key_names.join(", ")
    };

    println!("\n{} {}", "▸".cyan().bold(), "LLM".cyan().bold());
    setting_row("llm_provider", &cfg.provider, "→ /use <openrouter|omlx|ollama|openai|url>", None);
    setting_row("llm_model", &cfg.model, "→ /model <name> (list: /models)", None);
    setting_row(
        "llm_endpoint",
        cfg.endpoint
            .as_deref()
            .unwrap_or_else(|| default_endpoint(&cfg.provider)),
        "→ /endpoint <url>",
        None,
    );
    setting_row("llm_api_keys", &keys_display, "→ /apikey <provider> <key>", None);

    println!("\n{} {}", "▸".yellow().bold(), "Shell & History".yellow().bold());
    setting_row("shell_default", &cfg.default_shell, "→ /config set shell_default <path>", None);
    setting_row("shell_editor", &cfg.editor, "→ /config set shell_editor <cmd>", None);
    setting_row("history_max", &cfg.history_max.to_string(), "→ /config set history_max <n>", None);
    setting_row(
        "history_show_id",
        if cfg.show_cmd_id { "on" } else { "off" },
        "→ /config set history_show_id <on|off>",
        Some(cfg.show_cmd_id),
    );
    setting_row("aliases", &format!("{} defined", cfg.aliases.len()), "→ /alias [name <cmd> | rm <name>]", None);

    println!("\n{} {}", "▸".green().bold(), "AI & Policy".green().bold());
    setting_row(
        "ai_nl_auto",
        if cfg.nl_auto { "on" } else { "off" },
        "→ /nl <on|off>",
        Some(cfg.nl_auto),
    );
    setting_row(
        "policy_harriet",
        if cfg.harriet_enabled { "on" } else { "off" },
        "→ /harriet <on|off|doctor>",
        Some(cfg.harriet_enabled),
    );

    println!("\n{} {}", "▸".magenta().bold(), "Sapiens Memory".magenta().bold());
    setting_row("sapiens_url", cfg.sapiens_url.as_deref().unwrap_or("unset"), "→ /sapiens url <url>", None);
    setting_row("sapiens_scope", cfg.sapiens_scope.as_deref().unwrap_or("personal"), "→ /sapiens scope <scope>", None);
    setting_row(
        "sapiens_token",
        if cfg.sapiens_token.is_some() { "saved" } else { "unset" },
        "→ /config set sapiens_token <token>",
        None,
    );
}
