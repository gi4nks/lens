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

pub fn build_prompt(cwd: &Path, branch: Option<&str>, last_exit: i32, nl_auto: bool) -> String {
    let short = format_short_cwd(cwd);
    let branch_part = match branch {
        Some(b) => format!(" {}", format!("({})", b).magenta()),
        None => String::new(),
    };
    let nl_part = if nl_auto {
        format!(" {}", "[nl]".yellow())
    } else {
        String::new()
    };
    if last_exit != 0 {
        format!(
            "{} {}{}{} {} ",
            "lens".cyan().bold(),
            short.blue().bold(),
            branch_part,
            nl_part,
            format!("[{}] ❯", last_exit).red().bold()
        )
    } else {
        format!(
            "{} {}{}{} {} ",
            "lens".cyan().bold(),
            short.blue().bold(),
            branch_part,
            nl_part,
            "❯".green().bold()
        )
    }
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

pub fn print_help() {
    println!("{}", "Lens — Inline Terminal Assistant".cyan().bold());
    println!("\n{}", "AI & Agent".bold().underline());
    println!("  {:<36} {}", "/gpt <query> | ? <query>".cyan(), "Ask AI (streaming ANSI Markdown)");
    println!("  {:<36} {}", "/goal <obj> | /goal --resume <id>".cyan(), "Run or resume budgeted agent loop");
    println!("  {:<36} {}", "/goals [id]".cyan(), "List saved goal runs or inspect one by ID");
    println!("  {:<36} {}", "/fix".cyan(), "Diagnose and fix the last failed command");
    println!("  {:<36} {}", "/nl [on | off]".cyan(), "Auto-route non-shell natural language to AI");

    println!("\n{}", "OpenAI-Compatible AI & Models".bold().underline());
    println!("  {:<36} {}", "/use <preset|url> [url|key]".cyan(), "Switch preset (openrouter, omlx, ollama, opencode, openai) or URL");
    println!("  {:<36} {}", "/openrouter | /omlx | /ollama".cyan(), "Quick switch shortcut (optional [url] [key])");
    println!("  {:<36} {}", "/model [name] | /models".cyan(), "Show, switch, or list models");
    println!("  {:<36} {}", "/endpoint [url] | /apikey <p> <k>".cyan(), "Set custom endpoint URL or API key");

    println!("\n{}", "History & Tasks".bold().underline());
    println!("  {:<36} {}", "/history [flags] [query]".cyan(), "Search (--failed, --cwd, --since 24h|7d, clear confirm)");
    println!("  {:<36} {}", "/last [n] [--failed]".cyan(), "Show last N commands (or failed only)");
    println!("  {:<36} {}", "/rerun <id> [--dry-run] | !<id> | !!".cyan(), "Re-run command by ID or last (!!)");
    println!("  {:<36} {}", "/stats".cyan(), "Command stats, success rate & alias suggestions");
    println!("  {:<36} {}", "/bg <cmd> | /tasks | /output | /kill".cyan(), "Run, inspect, and stop background tasks");

    println!("\n{}", "Policy, Memory & Config".bold().underline());
    println!("  {:<36} {}", "/harriet [on | off | doctor]".cyan(), "Manage Harriet deterministic policy engine");
    println!("  {:<36} {}", "/sapiens <subcmd>".cyan(), "url | scope | test | search | documents | remember | proposals | confirm | reject");
    println!("  {:<36} {}", "/alias [name <cmd> | rm <name>]".cyan(), "List, set, or remove shell aliases");
    println!("  {:<36} {}", "/config | /settings".cyan(), "Show all configurable options (/config set <k> <v>)");
    println!("  {:<36} {}", "/setup".cyan(), "Run interactive setup wizard (~/.lens/config.json)");
    println!("  {:<36} {}", "/export [file] | /clear".cyan(), "Export session Q&A to Markdown or clear screen");
    println!("  {:<36} {}", "/help | / | /version | /q | /quit".cyan(), "Show help, version banner, or exit Lens");
}

pub fn print_full_config(cfg: &LensConfig, home: &Path) {
    let cfg_file = home.join("config.json");
    println!(
        "{} ({})",
        "Lens Configuration".bold(),
        cfg_file.display().to_string().dimmed()
    );
    let mut key_names: Vec<_> = cfg.api_keys.keys().cloned().collect();
    key_names.sort();
    let keys_display = if key_names.is_empty() {
        "none".to_string()
    } else {
        key_names.join(", ")
    };
    println!(
        "  {:<16} {:<28} {}",
        "provider",
        cfg.provider.cyan().bold(),
        "→ /use <openrouter|omlx|ollama|openai|url>".dimmed()
    );
    println!(
        "  {:<16} {:<28} {}",
        "model",
        cfg.model.cyan().bold(),
        "→ /model <name> (list: /models)".dimmed()
    );
    println!(
        "  {:<16} {:<28} {}",
        "endpoint",
        cfg.endpoint
            .as_deref()
            .unwrap_or_else(|| default_endpoint(&cfg.provider)),
        "→ /endpoint <url>".dimmed()
    );
    println!(
        "  {:<16} {:<28} {}",
        "api_keys",
        keys_display,
        "→ /apikey <provider> <key>".dimmed()
    );
    println!(
        "  {:<16} {:<28} {}",
        "default_shell",
        cfg.default_shell,
        "→ /config set shell <path>".dimmed()
    );
    println!(
        "  {:<16} {:<28} {}",
        "editor",
        cfg.editor,
        "→ /config set editor <cmd>".dimmed()
    );
    println!(
        "  {:<16} {:<28} {}",
        "history_max",
        cfg.history_max,
        "→ /config set history_max <n>".dimmed()
    );
    println!(
        "  {:<16} {:<28} {}",
        "nl_auto",
        if cfg.nl_auto { "on" } else { "off" },
        "→ /nl <on|off>".dimmed()
    );
    println!(
        "  {:<16} {:<28} {}",
        "harriet_enabled",
        if cfg.harriet_enabled { "on" } else { "off" },
        "→ /harriet <on|off|doctor>".dimmed()
    );
    println!(
        "  {:<16} {:<28} {}",
        "show_cmd_id",
        if cfg.show_cmd_id { "on" } else { "off" },
        "→ /config set show_cmd_id <on|off>".dimmed()
    );
    println!(
        "  {:<16} {:<28} {}",
        "sapiens_url",
        cfg.sapiens_url.as_deref().unwrap_or("unset"),
        "→ /sapiens url <url>".dimmed()
    );
    println!(
        "  {:<16} {:<28} {}",
        "sapiens_scope",
        cfg.sapiens_scope.as_deref().unwrap_or("personal"),
        "→ /sapiens scope <scope>".dimmed()
    );
    println!(
        "  {:<16} {:<28} {}",
        "aliases",
        format!("{} defined", cfg.aliases.len()),
        "→ /alias [name <cmd> | rm <name>]".dimmed()
    );
}
