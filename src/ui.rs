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
    help_row("/gpt | ?", "<query>", "Ask AI (streaming ANSI Markdown)");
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
    help_row("/export | /clear", "[file]", "Export session Q&A to Markdown or clear screen");
    help_row("/help | / | /version | /q", "", "Show help, version summary, or exit Lens");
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
        "llm_provider",
        cfg.provider.cyan().bold(),
        "→ /use <openrouter|omlx|ollama|openai|url>".dimmed()
    );
    println!(
        "  {:<16} {:<28} {}",
        "llm_model",
        cfg.model.cyan().bold(),
        "→ /model <name> (list: /models)".dimmed()
    );
    println!(
        "  {:<16} {:<28} {}",
        "llm_endpoint",
        cfg.endpoint
            .as_deref()
            .unwrap_or_else(|| default_endpoint(&cfg.provider)),
        "→ /endpoint <url>".dimmed()
    );
    println!(
        "  {:<16} {:<28} {}",
        "llm_api_keys",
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
