use crate::config::{default_endpoint, LensConfig};
use crate::theme::{Theme, THEME_NAMES};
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
    theme: &Theme,
) -> String {
    let short = format_short_cwd(cwd);
    let mut parts = vec!["◈".style(theme.accent).to_string()];

    if let Some(b) = branch {
        parts.push(format!("({})", b).style(theme.branch).to_string());
    }
    if running_tasks > 0 {
        parts.push(
            format!("(⚙{})", running_tasks)
                .style(theme.warn)
                .to_string(),
        );
    }
    if nl_auto {
        parts.push("(nl)".style(theme.warn).to_string());
    }
    if last_exit != 0 {
        parts.push(format!("[{}]", last_exit).style(theme.err).to_string());
    }
    parts.push(short.style(theme.path).to_string());

    let arrow = if last_exit != 0 {
        "❯".style(theme.err).to_string()
    } else {
        "❯".style(theme.ok).to_string()
    };
    format!("{} {} ", parts.join(" "), arrow)
}

pub fn format_version_summary(cfg: &LensConfig) -> String {
    let theme = Theme::resolve(&cfg.theme);
    let harriet_badge = if cfg.harriet_enabled {
        "harriet:on".style(theme.ok).to_string()
    } else {
        "harriet:off".style(theme.warn).to_string()
    };
    format!(
        "{} {}  {}  {}  {}",
        "lens".style(theme.accent),
        format!("v{}", env!("CARGO_PKG_VERSION")).style(theme.muted),
        format!("{}/{}", cfg.provider, cfg.model).style(theme.text),
        harriet_badge,
        format!("theme:{}", theme.name).style(theme.muted),
    )
}

pub fn print_version(cfg: &LensConfig) {
    println!("{}", format_version_summary(cfg));
}

pub fn print_banner(cfg: &LensConfig) {
    let theme = Theme::resolve(&cfg.theme);
    println!(
        "{}  {}",
        format_version_summary(cfg),
        "| ? ask · /help".style(theme.muted)
    );
}

fn help_row(cmd: &str, args: &str, desc: &str, theme: &Theme) {
    let used = cmd.chars().count()
        + if args.is_empty() {
            0
        } else {
            1 + args.chars().count()
        };
    let pad = " ".repeat(42usize.saturating_sub(used).max(2));
    if args.is_empty() {
        println!(
            "  {}{}{}",
            cmd.style(theme.text),
            pad,
            desc.style(theme.muted)
        );
    } else {
        println!(
            "  {} {}{}{}",
            cmd.style(theme.text),
            args.style(theme.warn),
            pad,
            desc.style(theme.muted)
        );
    }
}

pub fn print_help(theme: &Theme) {
    println!("{}", "Lens — Inline Terminal Assistant".style(theme.text));

    println!(
        "\n{} {}",
        "▸".style(theme.accent),
        "AI & Agent".style(theme.accent)
    );
    help_row(
        "/gpt | ? | cmd | ?",
        "<query>",
        "Ask AI or pipe command output (`cmd | ? ...`)",
        theme,
    );
    help_row(
        "/goal",
        "<obj> | --resume <id>",
        "Run or resume budgeted agent loop",
        theme,
    );
    help_row(
        "/goals",
        "[id]",
        "List saved goal runs or inspect one by ID",
        theme,
    );
    help_row(
        "/fix",
        "",
        "Diagnose and fix the last failed command",
        theme,
    );
    help_row(
        "/nl",
        "[on | off]",
        "Auto-route non-shell natural language to AI",
        theme,
    );

    println!(
        "\n{} {}",
        "▸".style(theme.branch),
        "OpenAI-Compatible AI & Models".style(theme.branch)
    );
    help_row(
        "/use",
        "<preset|url> [url|key]",
        "Switch preset (openrouter, omlx, ollama, openai) or URL",
        theme,
    );
    help_row(
        "/openrouter | /omlx | /ollama",
        "[url] [key]",
        "Quick switch shortcut",
        theme,
    );
    help_row(
        "/model | /models",
        "[name]",
        "Show, switch, or list available models",
        theme,
    );
    help_row(
        "/endpoint | /apikey",
        "<url> | <p> <k>",
        "Set custom endpoint URL or API key",
        theme,
    );

    println!(
        "\n{} {}",
        "▸".style(theme.warn),
        "History & Tasks".style(theme.warn)
    );
    help_row(
        "/history",
        "[--failed|--cwd|--since] [q]",
        "Search history (or `clear confirm`)",
        theme,
    );
    help_row(
        "/last",
        "[n] [--failed]",
        "Show last N commands (or failed only)",
        theme,
    );
    help_row(
        "/rerun | !<id> | !!",
        "<id> [--dry-run]",
        "Re-run command by ID or last (!!)",
        theme,
    );
    help_row(
        "/stats",
        "",
        "Command stats, success rate & alias suggestions",
        theme,
    );
    help_row(
        "/bg | /tasks | /output | /kill",
        "<cmd|id>",
        "Run, inspect, and stop background tasks",
        theme,
    );

    println!(
        "\n{} {}",
        "▸".style(theme.ok),
        "Policy, Memory & Config".style(theme.ok)
    );
    help_row(
        "/harriet",
        "[on | off | doctor]",
        "Manage Harriet deterministic policy engine",
        theme,
    );
    help_row(
        "/sapiens",
        "<url|scope|test|search|...>",
        "Query or remember personal memories",
        theme,
    );
    help_row(
        "/allow",
        "[list | add <cmd> | rm <cmd> | clear]",
        "Manage exact-match auto-approved commands",
        theme,
    );
    help_row(
        "/alias",
        "[name <cmd> | rm <name>]",
        "List, set, or remove shell aliases",
        theme,
    );
    help_row("/theme", "[name]", "Preview and switch color theme", theme);
    help_row(
        "/config | /settings",
        "[set <k> <v>]",
        "Show or update all configurable options",
        theme,
    );
    help_row(
        "/setup",
        "",
        "Run interactive setup wizard (~/.lens/config.json)",
        theme,
    );
    help_row(
        "/export | /clear | /copy",
        "[file|id]",
        "Export Q&A, clear screen, or copy to clipboard",
        theme,
    );
    help_row(
        "/edit",
        "",
        "Compose multi-line command/query in shell_editor",
        theme,
    );
    help_row(
        "/help | /doctor | /version | /q",
        "",
        "Show help, diagnostics, version, or exit Lens",
        theme,
    );
}

fn setting_row(key: &str, val: &str, hint: &str, on_badge: Option<bool>, theme: &Theme) {
    let rendered_val = match on_badge {
        Some(true) => format!("{:<28}", val).style(theme.ok).to_string(),
        Some(false) => format!("{:<28}", val).style(theme.warn).to_string(),
        None if val == "unset" || val == "none" => {
            format!("{:<28}", val).style(theme.muted).to_string()
        }
        None => format!("{:<28}", val).style(theme.text).to_string(),
    };
    println!(
        "  {:<18} {} {}",
        key.style(theme.text),
        rendered_val,
        hint.style(theme.muted)
    );
}

pub fn print_themes(active_name: &str) {
    let current = Theme::resolve(active_name);
    println!(
        "{} {}",
        "Available Themes".style(current.text),
        "(use `/theme <name>`)".style(current.muted)
    );
    let sample_dir = Path::new("/tmp/project");
    for name in THEME_NAMES {
        let t = Theme::resolve(name);
        let mark = if t.name == current.name {
            "✓".style(current.ok).to_string()
        } else {
            " ".to_string()
        };
        let preview_prompt = build_prompt(sample_dir, Some("main"), 0, 0, false, &t);
        let badges = format!(
            "{} {} {}",
            "ok".style(t.ok),
            "warn".style(t.warn),
            "err".style(t.err),
        );
        println!(
            "  {} {:<18} {} {}",
            mark,
            name.style(t.text),
            preview_prompt.trim_end(),
            badges
        );
    }
}

pub fn print_full_config(cfg: &LensConfig, home: &Path) {
    let theme = Theme::resolve(&cfg.theme);
    let cfg_file = home.join("config.json");
    println!(
        "{} {}",
        "Lens Configuration".style(theme.text),
        format!("({})", cfg_file.display()).style(theme.muted)
    );
    let mut key_names: Vec<_> = cfg.api_keys.keys().cloned().collect();
    key_names.sort();
    let keys_display = if key_names.is_empty() {
        "none".to_string()
    } else {
        key_names.join(", ")
    };

    println!(
        "\n{} {}",
        "▸".style(theme.accent),
        "LLM".style(theme.accent)
    );
    setting_row(
        "llm_provider",
        &cfg.provider,
        "→ /use <openrouter|omlx|ollama|openai|url>",
        None,
        &theme,
    );
    setting_row(
        "llm_model",
        &cfg.model,
        "→ /model <name> (list: /models)",
        None,
        &theme,
    );
    setting_row(
        "llm_endpoint",
        cfg.endpoint
            .as_deref()
            .unwrap_or_else(|| default_endpoint(&cfg.provider)),
        "→ /endpoint <url>",
        None,
        &theme,
    );
    setting_row(
        "llm_api_keys",
        &keys_display,
        "→ /apikey <provider> <key>",
        None,
        &theme,
    );

    println!(
        "\n{} {}",
        "▸".style(theme.warn),
        "Shell & Appearance".style(theme.warn)
    );
    setting_row("ui_theme", theme.name, "→ /theme <name>", None, &theme);
    setting_row(
        "shell_default",
        &cfg.default_shell,
        "→ /config set shell_default <path>",
        None,
        &theme,
    );
    setting_row(
        "shell_editor",
        &cfg.editor,
        "→ /config set shell_editor <cmd>",
        None,
        &theme,
    );
    setting_row(
        "history_max",
        &cfg.history_max.to_string(),
        "→ /config set history_max <n>",
        None,
        &theme,
    );
    setting_row(
        "history_show_id",
        if cfg.show_cmd_id { "on" } else { "off" },
        "→ /config set history_show_id <on|off>",
        Some(cfg.show_cmd_id),
        &theme,
    );
    setting_row(
        "aliases",
        &format!("{} defined", cfg.aliases.len()),
        "→ /alias [name <cmd> | rm <name>]",
        None,
        &theme,
    );

    println!(
        "\n{} {}",
        "▸".style(theme.ok),
        "AI & Policy".style(theme.ok)
    );
    setting_row(
        "ai_nl_auto",
        if cfg.nl_auto { "on" } else { "off" },
        "→ /nl <on|off>",
        Some(cfg.nl_auto),
        &theme,
    );
    setting_row(
        "policy_harriet",
        if cfg.harriet_enabled { "on" } else { "off" },
        "→ /harriet <on|off|doctor>",
        Some(cfg.harriet_enabled),
        &theme,
    );

    println!(
        "\n{} {}",
        "▸".style(theme.branch),
        "Sapiens Memory".style(theme.branch)
    );
    setting_row(
        "sapiens_url",
        cfg.sapiens_url.as_deref().unwrap_or("unset"),
        "→ /sapiens url <url>",
        None,
        &theme,
    );
    setting_row(
        "sapiens_scope",
        cfg.sapiens_scope.as_deref().unwrap_or("personal"),
        "→ /sapiens scope <scope>",
        None,
        &theme,
    );
    setting_row(
        "sapiens_token",
        if cfg.sapiens_token.is_some() {
            "saved"
        } else {
            "unset"
        },
        "→ /config set sapiens_token <token>",
        None,
        &theme,
    );
}
