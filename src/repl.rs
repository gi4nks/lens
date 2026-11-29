use crate::ai::{list_models, stream_chat, AiProvider};
use crate::config::{default_endpoint, lens_home_dir, save_config_to, LensConfig};
use crate::db::{HistoryFilter, LensDb};
use crate::goal::{load_goal_records, resume_goal, run_goal};
use crate::harriet::{eval_tool, harriet_binary, run_doctor as harriet_doctor, HarrietDecision};
use crate::helper::LensHelper;
use crate::markdown::AnsiMarkdownRenderer;
use crate::safety::{confirm_stdin, redact_secrets, SafetyChecker};
use crate::sapiens::{
    decide_proposal, health_check as sapiens_health, list_proposals, propose_memory, query_sapiens,
};
use crate::setup::run_setup;
use crate::shell::{execute_shell, resolve_cd};
use crate::tasks::TaskManager;
use crate::tools::build_cwd_context;
use owo_colors::OwoColorize;
use rustyline::error::ReadlineError;
use rustyline::history::DefaultHistory;
use rustyline::Editor;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tokio::runtime::Runtime;

fn format_short_cwd(cwd: &Path) -> String {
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

fn current_git_branch(cwd: &Path) -> Option<String> {
    let out = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(cwd)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let branch = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if branch.is_empty() {
        None
    } else {
        Some(branch)
    }
}

fn build_prompt(cwd: &Path, branch: Option<&str>, last_exit: i32, nl_auto: bool) -> String {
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

fn print_banner(cfg: &LensConfig) {
    let harriet_badge = if cfg.harriet_enabled {
        "harriet:on".green().to_string()
    } else {
        "harriet:off".yellow().to_string()
    };
    println!(
        "{} {}  {}  {}  {}",
        "lens".cyan().bold(),
        format!("v{}", env!("CARGO_PKG_VERSION")).dimmed(),
        format!("{}/{}", cfg.provider, cfg.model).white().bold(),
        harriet_badge,
        "| ? ask · /goal · /config · /help".dimmed()
    );
}

pub fn expand_alias(line: &str, cfg: &LensConfig) -> String {
    let mut parts = line.splitn(2, char::is_whitespace);
    let head = parts.next().unwrap_or("");
    let tail = parts.next().unwrap_or("");
    if let Some(target) = cfg.aliases.get(head) {
        if tail.is_empty() {
            target.clone()
        } else {
            format!("{} {}", target, tail)
        }
    } else {
        line.to_string()
    }
}

fn print_help() {
    println!("{}", "Lens — Inline Terminal Assistant".cyan().bold());
    println!("\n{}", "AI & Agent".bold().underline());
    println!("  {:<36} {}", "/gpt <query> | ? <query>".cyan(), "Ask AI (streaming ANSI Markdown)");
    println!("  {:<36} {}", "/goal <obj> | /goal --resume <id>".cyan(), "Run or resume budgeted agent loop");
    println!("  {:<36} {}", "/goals [id]".cyan(), "List saved goal runs or inspect one by ID");
    println!("  {:<36} {}", "/fix".cyan(), "Diagnose and fix the last failed command");
    println!("  {:<36} {}", "/nl [on | off]".cyan(), "Auto-route non-shell natural language to AI");

    println!("\n{}", "Providers & Models".bold().underline());
    println!("  {:<36} {}", "/provider [name]".cyan(), "Switch provider (ollama, omlx, opencode, openai, anthropic, gemini)");
    println!("  {:<36} {}", "/omlx | /ollama | /opencode".cyan(), "Quick switch (optional [url] [key])");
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
    println!("  {:<36} {}", "/help | / | /q | /quit".cyan(), "Show this help or exit Lens");
}

pub fn run_ai_stream(rt: &Runtime, cfg: &LensConfig, system_prompt: &str, user_prompt: &str) -> Option<String> {
    let mut stdout = io::stdout();
    let mut renderer = AnsiMarkdownRenderer::new();
    let res = rt.block_on(stream_chat(cfg, system_prompt, user_prompt, |chunk| {
        let formatted = renderer.push_chunk(chunk);
        if !formatted.is_empty() {
            print!("{}", formatted);
            let _ = stdout.flush();
        }
    }));
    let tail = renderer.finish();
    if !tail.is_empty() {
        println!("{}", tail);
    } else {
        println!();
    }
    match res {
        Ok(text) => Some(text),
        Err(e) => {
            eprintln!("{} {}", "AI error:".red().bold(), e);
            None
        }
    }
}

fn build_gpt_prompt(ai_turns: &[(String, String)], query: &str) -> String {
    if ai_turns.is_empty() {
        return query.to_string();
    }
    let mut prompt = String::from("Previous conversation in this session:\n");
    for (q, a) in ai_turns {
        let short_a: String = a.chars().take(600).collect();
        prompt.push_str(&format!("User: {}\nAssistant: {}\n\n", q, short_a));
    }
    prompt.push_str(&format!("Current question: {}", query));
    prompt
}

fn handle_gpt(
    rt: &Runtime,
    cfg: &LensConfig,
    db: &LensDb,
    cwd: &Path,
    query: &str,
    session_log: &mut Vec<String>,
    ai_turns: &mut Vec<(String, String)>,
) {
    println!("{} {}", "✦".cyan().bold(), query.bold());
    let cwd_ctx = build_cwd_context(cwd);
    let sys = format!(
        "You are Lens, a concise terminal assistant. OS: {}. {}\nAnswer directly using the observed CWD entries above; do not invent files or folders not listed.",
        std::env::consts::OS,
        cwd_ctx
    );
    let full_prompt = build_gpt_prompt(ai_turns, query);
    let started = Instant::now();
    let ok = match run_ai_stream(rt, cfg, &sys, &full_prompt) {
        Some(ans) => {
            session_log.push(format!("## ? {}\n\n{}\n", query, ans));
            ai_turns.push((query.to_string(), ans));
            if ai_turns.len() > 5 {
                ai_turns.remove(0);
            }
            true
        }
        None => false,
    };
    let duration_ms = started.elapsed().as_millis() as i64;
    let exit_code = if ok { 0 } else { 1 };
    let stored = redact_secrets(&format!("? {}", query));
    if let Ok(cmd_id) = db.record_command(&stored, &cwd.display().to_string(), exit_code, duration_ms) {
        if cfg.show_cmd_id {
            println!("{}", format!("[#{} · {}ms]", cmd_id, duration_ms).dimmed());
        }
    }
    let _ = db.prune(cfg.history_max);
}

fn switch_provider_shortcut(
    provider: &str,
    args: &[&str],
    cfg: &mut LensConfig,
    home: &Path,
) {
    cfg.provider = provider.to_string();
    if let Some(url) = args.first().copied().filter(|s| !s.is_empty()) {
        cfg.endpoint = Some(url.to_string());
    } else {
        cfg.endpoint = None;
    }
    if let Some(key) = args.get(1).copied().filter(|s| !s.is_empty()) {
        cfg.api_keys.insert(provider.to_string(), key.to_string());
    }
    if let Err(e) = save_config_to(home, cfg) {
        eprintln!("{}", e.red());
    } else {
        println!(
            "Provider switched to {} ({})",
            cfg.provider.cyan().bold(),
            cfg.endpoint.as_deref().unwrap_or_else(|| default_endpoint(&cfg.provider))
        );
    }
}

fn print_full_config(cfg: &LensConfig, home: &Path) {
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
        "→ /provider <name> | /omlx | /ollama | /opencode".dimmed()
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

#[allow(clippy::too_many_arguments)]
fn handle_slash(
    line: &str,
    cwd: &Path,
    db: &LensDb,
    cfg: &mut LensConfig,
    home: &Path,
    rt: &Runtime,
    safety: &SafetyChecker,
    tasks: &mut TaskManager,
    session_log: &mut Vec<String>,
    ai_turns: &mut Vec<(String, String)>,
) -> bool {
    let parts: Vec<&str> = line.split_whitespace().collect();
    match parts.first().copied().unwrap_or("") {
        "/" | "/help" => print_help(),
        "/setup" => match run_setup(home) {
            Ok(new_cfg) => *cfg = new_cfg,
            Err(e) => eprintln!("Setup error: {}", e),
        },
        "/config" | "/settings" => {
            if parts.get(1) == Some(&"set") && parts.len() >= 4 {
                let key = parts[2];
                let val = parts[3..].join(" ");
                let mut ok = true;
                match key {
                    "shell" | "default_shell" => cfg.default_shell = val.clone(),
                    "editor" => cfg.editor = val.clone(),
                    "history_max" => match val.parse::<usize>() {
                        Ok(n) => cfg.history_max = n,
                        Err(_) => {
                            eprintln!("history_max must be a positive integer.");
                            ok = false;
                        }
                    },
                    "show_cmd_id" => match val.to_lowercase().as_str() {
                        "on" | "true" | "1" => cfg.show_cmd_id = true,
                        "off" | "false" | "0" => cfg.show_cmd_id = false,
                        _ => {
                            eprintln!("show_cmd_id must be on|off (or true|false).");
                            ok = false;
                        }
                    },
                    _ => {
                        eprintln!("Unknown key `{}`. Configurable via /config set: shell, editor, history_max, show_cmd_id", key);
                        ok = false;
                    }
                }
                if ok {
                    if let Err(e) = save_config_to(home, cfg) {
                        eprintln!("{}", e.red());
                    } else {
                        println!("Set {} = {}", key.cyan().bold(), val);
                    }
                }
            } else {
                print_full_config(cfg, home);
            }
        }
        "/alias" => {
            if parts.len() == 1 {
                if cfg.aliases.is_empty() {
                    println!("No aliases defined.");
                } else {
                    let mut keys: Vec<_> = cfg.aliases.keys().collect();
                    keys.sort();
                    for k in keys {
                        println!("  {} = {}", k.cyan().bold(), cfg.aliases[k]);
                    }
                }
            } else if parts.get(1) == Some(&"rm") && parts.len() >= 3 {
                if cfg.aliases.remove(parts[2]).is_some() {
                    let _ = save_config_to(home, cfg);
                    println!("Removed alias {}", parts[2]);
                } else {
                    println!("Alias `{}` not found.", parts[2]);
                }
            } else if parts.len() >= 3 {
                let name = parts[1].to_string();
                let target = parts[2..].join(" ");
                cfg.aliases.insert(name.clone(), target.clone());
                if let Err(e) = save_config_to(home, cfg) {
                    eprintln!("{}", e.red());
                } else {
                    println!("Alias {} = {}", name.cyan().bold(), target);
                }
            } else {
                println!("Usage: /alias [name <cmd> | rm <name>]");
            }
        }
        "/provider" => {
            if let Some(name) = parts.get(1) {
                if let Some(p) = AiProvider::parse(name) {
                    cfg.provider = p.as_str().to_string();
                    cfg.endpoint = None;
                    if let Err(e) = save_config_to(home, cfg) {
                        eprintln!("{}", e.red());
                    } else {
                        println!(
                            "Provider switched to {} ({})",
                            cfg.provider.cyan().bold(),
                            default_endpoint(&cfg.provider)
                        );
                    }
                } else {
                    eprintln!("Unknown provider: {}. Valid: ollama, omlx, opencode, openai, anthropic, gemini", name);
                }
            } else {
                println!("Active provider: {} ({})", cfg.provider, default_endpoint(&cfg.provider));
            }
        }
        "/model" => {
            if let Some(m) = parts.get(1) {
                cfg.model = (*m).to_string();
                if let Err(e) = save_config_to(home, cfg) {
                    eprintln!("{}", e.red());
                } else {
                    println!("Model switched to {}", cfg.model.cyan().bold());
                }
            } else {
                println!("Active model: {}", cfg.model);
            }
        }
        "/endpoint" => {
            if let Some(url) = parts.get(1) {
                cfg.endpoint = Some((*url).to_string());
                if let Err(e) = save_config_to(home, cfg) {
                    eprintln!("{}", e.red());
                } else {
                    println!("Endpoint set to {}", url.cyan().bold());
                }
            } else {
                println!(
                    "Endpoint: {}",
                    cfg.endpoint.as_deref().unwrap_or_else(|| default_endpoint(&cfg.provider))
                );
            }
        }
        "/apikey" => {
            if parts.len() >= 3 {
                let p = parts[1].to_lowercase();
                let key = parts[2..].join(" ");
                cfg.api_keys.insert(p.clone(), key);
                if let Err(e) = save_config_to(home, cfg) {
                    eprintln!("{}", e.red());
                } else {
                    println!("API key saved for {}", p.cyan().bold());
                }
            } else {
                println!("Usage: /apikey <provider> <key>");
            }
        }
        "/models" => match rt.block_on(list_models(cfg)) {
            Ok(models) if models.is_empty() => println!("No models returned."),
            Ok(models) => {
                for m in models {
                    if m == cfg.model {
                        println!("* {}", m.cyan().bold());
                    } else {
                        println!("  {}", m);
                    }
                }
            }
            Err(e) => eprintln!("{} {}", "Error listing models:".red(), e),
        },
        "/gpt" => {
            let query = line.strip_prefix("/gpt").unwrap_or("").trim();
            if query.is_empty() {
                println!("Usage: /gpt <question or task>");
                return false;
            }
            handle_gpt(rt, cfg, db, cwd, query, session_log, ai_turns);
        }
        "/goal" => {
            let desc = line.strip_prefix("/goal").unwrap_or("").trim();
            if desc.is_empty() {
                println!("Usage: /goal <objective> | /goal --resume <id> [note]");
                return false;
            }
            if let Some(rest) = desc.strip_prefix("--resume").map(str::trim) {
                let mut rparts = rest.splitn(2, char::is_whitespace);
                let Some(id) = rparts.next().filter(|s| !s.is_empty()) else {
                    println!("Usage: /goal --resume <id> [note]");
                    return false;
                };
                let note = rparts.next().map(str::trim).filter(|s| !s.is_empty());
                resume_goal(rt, cfg, id, note, cwd, safety);
            } else {
                run_goal(rt, cfg, desc, cwd, safety);
            }
        }
        "/goals" => {
            let target_id = parts.get(1).copied();
            let runs = load_goal_records(home);
            let filtered: Vec<_> = match target_id {
                Some(id) => runs.into_iter().filter(|r| r.id == id).collect(),
                None => runs.into_iter().take(15).collect(),
            };
            if filtered.is_empty() {
                println!("No saved goal runs.");
            } else {
                for r in filtered {
                    println!(
                        "{} {} ({} steps) — {}",
                        r.status.to_uppercase().cyan().bold(),
                        r.id,
                        r.steps,
                        r.objective
                    );
                    println!("  {}", r.summary.dimmed());
                }
            }
        }
        "/ollama" => switch_provider_shortcut("ollama", &parts[1..], cfg, home),
        "/omlx" => switch_provider_shortcut("omlx", &parts[1..], cfg, home),
        "/opencode" => switch_provider_shortcut("opencode", &parts[1..], cfg, home),
        "/bg" => {
            let cmd = line.strip_prefix("/bg").unwrap_or("").trim();
            if cmd.is_empty() {
                println!("Usage: /bg <command>");
                return false;
            }
            if let Some(hit) = safety.check(cmd) {
                let msg = format!("{} {} — Run in background anyway?", "[safety]".yellow().bold(), hit.reason);
                if !confirm_stdin(&msg) {
                    println!("{}", "Command cancelled.".dimmed());
                    return false;
                }
            }
            match tasks.spawn(cmd, cwd, &cfg.default_shell) {
                Ok(id) => println!("Started background task #{}: {}", id, cmd.cyan()),
                Err(e) => eprintln!("{}", e.red()),
            }
        }
        "/tasks" => {
            let list = tasks.list();
            if list.is_empty() {
                println!("No background tasks.");
            } else {
                for (id, cmd, code, task_cwd) in list {
                    let status = match code {
                        None => "running".cyan().to_string(),
                        Some(0) => "done(0)".green().to_string(),
                        Some(c) => format!("exit({})", c).red().to_string(),
                    };
                    println!("#{} [{}] {} {}", id, status, cmd, format!("({})", task_cwd).dimmed());
                }
            }
        }
        "/output" => {
            let Some(id) = parts.get(1).and_then(|s| s.parse::<usize>().ok()) else {
                println!("Usage: /output <task_id>");
                return false;
            };
            match tasks.output(id) {
                Ok((code, text)) => {
                    let state = code.map(|c| format!("exit {}", c)).unwrap_or_else(|| "running".into());
                    println!("{} #{} ({})", "Task".cyan().bold(), id, state);
                    if text.trim().is_empty() {
                        println!("{}", "(no output yet)".dimmed());
                    } else {
                        print!("{}", text);
                        if !text.ends_with('\n') {
                            println!();
                        }
                    }
                }
                Err(e) => eprintln!("{}", e.red()),
            }
        }
        "/kill" => {
            let Some(id) = parts.get(1).and_then(|s| s.parse::<usize>().ok()) else {
                println!("Usage: /kill <task_id>");
                return false;
            };
            match tasks.kill(id) {
                Ok(msg) => println!("{}", msg.yellow()),
                Err(e) => eprintln!("{}", e.red()),
            }
        }
        "/clear" => {
            ai_turns.clear();
            print!("\x1b[2J\x1b[H");
            let _ = io::stdout().flush();
        }
        "/q" | "/quit" => return true,
        "/export" => {
            if session_log.is_empty() {
                println!("Nothing to export yet in this session.");
                return false;
            }
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let target = parts
                .get(1)
                .map(|p| PathBuf::from(p))
                .unwrap_or_else(|| cwd.join(format!("lens-export-{}.md", ts)));
            let content = format!("# Lens Session Export\n\n{}", session_log.join("\n---\n\n"));
            match fs::write(&target, content) {
                Ok(()) => println!("Exported session to {}", target.display().to_string().cyan().bold()),
                Err(e) => eprintln!("Export failed: {}", e),
            }
        }
        "/sapiens" => {
            let sub = parts.get(1).copied().unwrap_or("");
            match sub {
                "url" if parts.len() >= 3 => {
                    cfg.sapiens_url = Some(parts[2].to_string());
                    if let Err(e) = save_config_to(home, cfg) {
                        eprintln!("{}", e.red());
                    } else {
                        println!("Sapiens URL set to {}", parts[2].cyan().bold());
                    }
                }
                "scope" if parts.len() >= 3 => {
                    cfg.sapiens_scope = Some(parts[2].to_string());
                    if let Err(e) = save_config_to(home, cfg) {
                        eprintln!("{}", e.red());
                    } else {
                        println!("Sapiens scope set to {}", parts[2].cyan().bold());
                    }
                }
                "test" => match rt.block_on(sapiens_health(cfg)) {
                    Ok(msg) => println!("{} {}", "✓ Sapiens:".green().bold(), msg),
                    Err(e) => eprintln!("{} {}", "Sapiens error:".red().bold(), e),
                },
                "search" | "documents" if parts.len() >= 3 => {
                    let q = parts[2..].join(" ");
                    match rt.block_on(query_sapiens(cfg, sub, &q)) {
                        Ok(val) => println!("{}", serde_json::to_string_pretty(&val).unwrap_or_default()),
                        Err(e) => eprintln!("{} {}", "Sapiens error:".red().bold(), e),
                    }
                }
                "remember" if parts.len() >= 3 => {
                    let text = parts[2..].join(" ");
                    if !confirm_stdin(&format!("Propose Sapiens memory \"{}\"?", text)) {
                        println!("{}", "Cancelled.".dimmed());
                        return false;
                    }
                    match rt.block_on(propose_memory(cfg, &text)) {
                        Ok(val) => println!("{}", serde_json::to_string_pretty(&val).unwrap_or_default()),
                        Err(e) => eprintln!("{} {}", "Sapiens error:".red().bold(), e),
                    }
                }
                "proposals" => match rt.block_on(list_proposals(cfg)) {
                    Ok(val) => println!("{}", serde_json::to_string_pretty(&val).unwrap_or_default()),
                    Err(e) => eprintln!("{} {}", "Sapiens error:".red().bold(), e),
                },
                "confirm" | "reject" if parts.len() >= 3 => {
                    let id = parts[2];
                    if !confirm_stdin(&format!("{} Sapiens proposal `{}`?", sub, id)) {
                        println!("{}", "Cancelled.".dimmed());
                        return false;
                    }
                    match rt.block_on(decide_proposal(cfg, id, sub)) {
                        Ok(val) => println!("{}", serde_json::to_string_pretty(&val).unwrap_or_default()),
                        Err(e) => eprintln!("{} {}", "Sapiens error:".red().bold(), e),
                    }
                }
                _ => {
                    println!("Usage: /sapiens <url <u...> | scope <s> | test | search <q> | documents <q> | remember <text> | proposals | confirm <id> | reject <id>>");
                }
            }
        }
        "/nl" => match parts.get(1).copied() {
            Some("on") => {
                cfg.nl_auto = true;
                if let Err(e) = save_config_to(home, cfg) {
                    eprintln!("{}", e.red());
                } else {
                    println!("Smart natural-language routing: {}", "on".green().bold());
                }
            }
            Some("off") => {
                cfg.nl_auto = false;
                if let Err(e) = save_config_to(home, cfg) {
                    eprintln!("{}", e.red());
                } else {
                    println!("Smart natural-language routing: {}", "off".yellow().bold());
                }
            }
            None => {
                println!(
                    "Smart natural-language routing: {} (use `/nl on` or `/nl off`)",
                    if cfg.nl_auto { "on" } else { "off" }
                );
            }
            _ => println!("Usage: /nl [on | off]"),
        },
        "/harriet" => match parts.get(1).copied() {
            Some("on") => {
                cfg.harriet_enabled = true;
                if let Err(e) = save_config_to(home, cfg) {
                    eprintln!("{}", e.red());
                } else {
                    println!("Harriet policy engine: {}", "on".green().bold());
                }
            }
            Some("off") => {
                cfg.harriet_enabled = false;
                if let Err(e) = save_config_to(home, cfg) {
                    eprintln!("{}", e.red());
                } else {
                    println!("Harriet policy engine: {}", "off".yellow().bold());
                }
            }
            Some("doctor") => match harriet_doctor(cwd) {
                Ok(out) => println!("{}", out),
                Err(e) => eprintln!("{}", e.red()),
            },
            None => {
                let bin = harriet_binary().unwrap_or_else(|| "not found".into());
                println!(
                    "Harriet policy engine: {} (binary: {})",
                    if cfg.harriet_enabled { "on" } else { "off" },
                    bin
                );
            }
            _ => println!("Usage: /harriet [on | off | doctor]"),
        },
        "/fix" => match db.last_failed() {
            Ok(Some(entry)) => {
                println!(
                    "{} [exit {}] {}",
                    "✦ Fixing:".cyan().bold(),
                    entry.exit_code,
                    entry.command.bold()
                );
                let sys = "You are Lens, a concise terminal debugging assistant. Provide the exact cause and the fixed command.";
                let prompt = format!(
                    "Command `{}` failed with exit code {} in directory `{}`. What went wrong and what command should I run instead?",
                    entry.command, entry.exit_code, entry.cwd
                );
                run_ai_stream(rt, cfg, sys, &prompt);
            }
            Ok(None) => println!("No failed commands recorded."),
            Err(e) => eprintln!("DB error: {}", e),
        },
        "/last" => {
            let mut limit = 1usize;
            let mut failed_only = false;
            for arg in &parts[1..] {
                if *arg == "--failed" || *arg == "-f" {
                    failed_only = true;
                } else if let Ok(n) = arg.parse::<usize>() {
                    limit = n.max(1).min(50);
                }
            }
            if parts.len() == 1 {
                failed_only = true;
            }
            match db.query_history(&HistoryFilter {
                failed_only,
                limit,
                ..Default::default()
            }) {
                Ok(entries) if entries.is_empty() => {
                    println!("{}", if failed_only { "No failed commands recorded." } else { "No commands recorded." });
                }
                Ok(entries) => {
                    for e in entries.into_iter().rev() {
                        let tag = if e.exit_code == 0 {
                            "✓".green().to_string()
                        } else {
                            format!("✗{}", e.exit_code).red().to_string()
                        };
                        println!(
                            "{:>5} {} {:>6}  {} {}",
                            format!("#{}", e.id).cyan(),
                            tag,
                            format!("{}ms", e.duration_ms).dimmed(),
                            e.command,
                            format!("({})", e.cwd).dimmed()
                        );
                    }
                }
                Err(e) => eprintln!("DB error: {}", e),
            }
        }
        "/rerun" => {
            let mut target_id: Option<i64> = None;
            let mut dry_run = false;
            for arg in &parts[1..] {
                if *arg == "--dry-run" {
                    dry_run = true;
                } else if let Ok(id) = arg.trim_start_matches('#').parse::<i64>() {
                    target_id = Some(id);
                }
            }
            let Some(id) = target_id else {
                println!("Usage: /rerun <id> [--dry-run]");
                return false;
            };
            match db.get_by_id(id) {
                Ok(Some(entry)) => {
                    if dry_run {
                        println!("{} #{} `{}` (cwd: {})", "[dry-run]".cyan().bold(), entry.id, entry.command, entry.cwd);
                        return false;
                    }
                    if let Some(hit) = safety.check(&entry.command) {
                        let msg = format!("{} {} — Run anyway?", "[safety]".yellow().bold(), hit.reason);
                        if !confirm_stdin(&msg) {
                            println!("{}", "Command cancelled.".dimmed());
                            return false;
                        }
                    }
                    println!("{} #{} {}", "↻".cyan().bold(), entry.id, entry.command.bold());
                    if let Some(q) = entry
                        .command
                        .strip_prefix("? ")
                        .or_else(|| entry.command.strip_prefix("/gpt "))
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        handle_gpt(rt, cfg, db, cwd, q, session_log, ai_turns);
                    } else {
                        let res = execute_shell(&entry.command, cwd, &cfg.default_shell);
                        let safe_cmd = redact_secrets(&entry.command);
                        if let Ok(cmd_id) = db.record_command(&safe_cmd, &cwd.display().to_string(), res.exit_code, res.duration_ms) {
                            if cfg.show_cmd_id {
                                println!("{}", format!("[#{} · {}ms]", cmd_id, res.duration_ms).dimmed());
                            }
                        }
                        let _ = db.prune(cfg.history_max);
                    }
                }
                Ok(None) => println!("No history entry with id #{}.", id),
                Err(e) => eprintln!("DB error: {}", e),
            }
        }
        "/stats" => match db.stats() {
            Ok(st) => {
                println!(
                    "History stats: {} total ({} ok, {} failed, {:.1}% success)",
                    st.total, st.succeeded, st.failed, st.success_rate
                );
                if !st.top_commands.is_empty() {
                    println!("{}", "Top commands:".bold());
                    for (cmd, cnt) in &st.top_commands {
                        println!("  {:>4}x  {}", cnt, cmd);
                    }
                }
                if !st.alias_suggestions.is_empty() {
                    println!("{}", "Suggested aliases:".cyan().bold());
                    for (cmd, cnt) in &st.alias_suggestions {
                        println!("  ({}x) {}", cnt, cmd);
                    }
                }
            }
            Err(e) => eprintln!("DB error: {}", e),
        },
        "/history" => {
            if parts.get(1) == Some(&"clear") {
                if parts.get(2) == Some(&"confirm") {
                    match db.clear() {
                        Ok(n) => println!("Cleared {} history entries.", n),
                        Err(e) => eprintln!("DB error: {}", e),
                    }
                } else {
                    println!("Run `/history clear confirm` to wipe history.");
                }
                return false;
            }
            let mut filter = HistoryFilter {
                limit: 20,
                ..Default::default()
            };
            let mut query_terms: Vec<&str> = Vec::new();
            let mut i = 1;
            while i < parts.len() {
                match parts[i] {
                    "--failed" | "-f" => filter.failed_only = true,
                    "--cwd" => filter.cwd = Some(cwd.display().to_string()),
                    "--since" if i + 1 < parts.len() => {
                        i += 1;
                        filter.since_secs = parse_duration_secs(parts[i]);
                    }
                    other => query_terms.push(other),
                }
                i += 1;
            }
            if !query_terms.is_empty() {
                filter.query = Some(query_terms.join(" "));
            }
            match db.query_history(&filter) {
                Ok(entries) if entries.is_empty() => println!("No matching history entries."),
                Ok(entries) => {
                    for e in entries.into_iter().rev() {
                        let status = if e.exit_code == 0 {
                            "✓".green().to_string()
                        } else {
                            format!("✗{}", e.exit_code).red().to_string()
                        };
                        println!(
                            "{:>5} {} {:>6}  {} {}",
                            format!("#{}", e.id).cyan(),
                            status,
                            format!("{}ms", e.duration_ms).dimmed(),
                            e.command,
                            format!("({})", e.cwd).dimmed()
                        );
                    }
                }
                Err(err) => eprintln!("DB error: {}", err),
            }
        }
        other => {
            println!("Unknown command `{}`. Type /help for available commands.", other);
        }
    }
    false
}

pub fn run_repl(mut cfg: LensConfig) -> Result<(), Box<dyn std::error::Error>> {
    let home = lens_home_dir();
    let db = LensDb::open(&home.join("lens.db"))?;
    let rl_history_path = home.join("rust_history.txt");
    let rt = Runtime::new()?;
    let safety = SafetyChecker::load_default();

    let recent_cmds = db
        .recent(200)
        .unwrap_or_default()
        .into_iter()
        .map(|e| e.command)
        .collect();
    let helper = LensHelper::new(recent_cmds);
    let mut rl: Editor<LensHelper, DefaultHistory> = Editor::new()?;
    rl.set_helper(Some(helper));
    let _ = rl.load_history(&rl_history_path);

    let mut cwd: PathBuf = std::env::current_dir()?;
    let mut prev_dir: Option<PathBuf> = None;
    let mut last_exit: i32 = 0;
    let mut tasks = TaskManager::new();
    let mut session_log: Vec<String> = Vec::new();
    let mut ai_turns: Vec<(String, String)> = Vec::new();

    print_banner(&cfg);

    loop {
        let branch = current_git_branch(&cwd);
        let prompt = build_prompt(&cwd, branch.as_deref(), last_exit, cfg.nl_auto);
        match rl.readline(&prompt) {
            Ok(raw) => {
                let line = raw.trim();
                if line.is_empty() {
                    continue;
                }
                let redacted_line = redact_secrets(line);
                let _ = rl.add_history_entry(&redacted_line);
                if let Some(h) = rl.helper() {
                    h.push_history(redacted_line);
                }

                if line == "exit" || line == "quit" {
                    break;
                }

                if line == "cd" || line.starts_with("cd ") {
                    let target = line.strip_prefix("cd").map(str::trim).filter(|s| !s.is_empty());
                    match resolve_cd(target, &cwd, prev_dir.as_deref()) {
                        Ok(new_dir) => {
                            prev_dir = Some(cwd);
                            cwd = new_dir;
                            let _ = std::env::set_current_dir(&cwd);
                            last_exit = 0;
                        }
                        Err(e) => {
                            eprintln!("{}", e.red());
                            last_exit = 1;
                        }
                    }
                    continue;
                }

                if let Some(q) = line.strip_prefix('?').map(str::trim).filter(|s| !s.is_empty()) {
                    handle_gpt(&rt, &cfg, &db, &cwd, q, &mut session_log, &mut ai_turns);
                    last_exit = 0;
                    continue;
                }

                if line == "!!" {
                    match db.recent(1) {
                        Ok(entries) if !entries.is_empty() => {
                            let rerun_cmd = format!("/rerun {}", entries[0].id);
                            handle_slash(
                                &rerun_cmd,
                                &cwd,
                                &db,
                                &mut cfg,
                                &home,
                                &rt,
                                &safety,
                                &mut tasks,
                                &mut session_log,
                                &mut ai_turns,
                            );
                        }
                        Ok(_) => println!("No commands recorded yet."),
                        Err(e) => eprintln!("DB error: {}", e),
                    }
                    continue;
                }

                if let Some(id_str) = line.strip_prefix('!').map(str::trim).filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())) {
                    let rerun_cmd = format!("/rerun {}", id_str);
                    handle_slash(
                        &rerun_cmd,
                        &cwd,
                        &db,
                        &mut cfg,
                        &home,
                        &rt,
                        &safety,
                        &mut tasks,
                        &mut session_log,
                        &mut ai_turns,
                    );
                    last_exit = 0;
                    continue;
                }

                if line.starts_with('/') {
                    let should_quit = handle_slash(
                        line,
                        &cwd,
                        &db,
                        &mut cfg,
                        &home,
                        &rt,
                        &safety,
                        &mut tasks,
                        &mut session_log,
                        &mut ai_turns,
                    );
                    last_exit = 0;
                    if should_quit {
                        break;
                    }
                    continue;
                }

                if cfg.nl_auto && !is_likely_shell_command(line, &cfg) {
                    handle_gpt(&rt, &cfg, &db, &cwd, line, &mut session_log, &mut ai_turns);
                    last_exit = 0;
                    continue;
                }

                let expanded = expand_alias(line, &cfg);
                if cfg.harriet_enabled {
                    if let HarrietDecision::Block(reason) = eval_tool("Bash", Some(&expanded), None, &cwd) {
                        let msg = format!("{} {} — Run anyway?", "[harriet]".red().bold(), reason);
                        if !confirm_stdin(&msg) {
                            println!("{}", "Command cancelled.".dimmed());
                            last_exit = 1;
                            continue;
                        }
                    }
                }
                if let Some(hit) = safety.check(&expanded) {
                    let msg = format!("{} {} — Run anyway?", "[safety]".yellow().bold(), hit.reason);
                    if !confirm_stdin(&msg) {
                        println!("{}", "Command cancelled.".dimmed());
                        last_exit = 1;
                        continue;
                    }
                }

                let res = execute_shell(&expanded, &cwd, &cfg.default_shell);
                last_exit = res.exit_code;
                let safe_cmd = redact_secrets(&expanded);
                if let Ok(cmd_id) = db.record_command(&safe_cmd, &cwd.display().to_string(), res.exit_code, res.duration_ms) {
                    if cfg.show_cmd_id {
                        println!("{}", format!("[#{} · {}ms]", cmd_id, res.duration_ms).dimmed());
                    }
                }
                let _ = db.prune(cfg.history_max);
            }
            Err(ReadlineError::Interrupted) => {
                last_exit = 130;
                continue;
            }
            Err(ReadlineError::Eof) => break,
            Err(e) => {
                eprintln!("Readline error: {}", e);
                break;
            }
        }
    }

    let _ = rl.save_history(&rl_history_path);
    Ok(())
}

fn parse_duration_secs(spec: &str) -> Option<i64> {
    let trimmed = spec.trim();
    if let Some(d) = trimmed.strip_suffix('d') {
        return d.parse::<i64>().ok().map(|v| v * 86_400);
    }
    if let Some(h) = trimmed.strip_suffix('h') {
        return h.parse::<i64>().ok().map(|v| v * 3_600);
    }
    if let Some(m) = trimmed.strip_suffix('m') {
        return m.parse::<i64>().ok().map(|v| v * 60);
    }
    trimmed.parse::<i64>().ok()
}

const SHELL_BUILTINS: &[&str] = &[
    "alias", "bg", "break", "builtin", "cd", "command", "continue", "echo", "eval", "exec",
    "export", "false", "fg", "hash", "jobs", "kill", "local", "printf", "pwd", "read", "return",
    "set", "shift", "source", "test", "true", "type", "ulimit", "umask", "unalias", "unset",
    "wait", "[", "[[",
];

fn command_in_path(cmd: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| {
        let candidate = dir.join(cmd);
        candidate.is_file()
    })
}

pub fn is_likely_shell_command(line: &str, cfg: &LensConfig) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.contains('|')
        || trimmed.contains("&&")
        || trimmed.contains("||")
        || trimmed.contains(';')
        || trimmed.contains('>')
        || trimmed.contains('<')
    {
        return true;
    }

    let first = trimmed.split_whitespace().next().unwrap_or("");
    if cfg.aliases.contains_key(first) || SHELL_BUILTINS.contains(&first) {
        return true;
    }
    if first.starts_with("./")
        || first.starts_with("../")
        || first.starts_with('/')
        || first.starts_with('~')
    {
        return true;
    }
    if let Some((var, _)) = first.split_once('=') {
        if !var.is_empty() && var.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return true;
        }
    }
    command_in_path(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_configured_aliases() {
        let mut cfg = LensConfig::default();
        cfg.aliases.insert("gs".into(), "git status".into());
        assert_eq!(expand_alias("gs", &cfg), "git status");
        assert_eq!(expand_alias("gs -s", &cfg), "git status -s");
        assert_eq!(expand_alias("ls -la", &cfg), "ls -la");
    }

    #[test]
    fn classifies_shell_commands_vs_natural_language() {
        let mut cfg = LensConfig::default();
        cfg.aliases.insert("gs".into(), "git status".into());
        assert!(is_likely_shell_command("ls -la", &cfg));
        assert!(is_likely_shell_command("gs", &cfg));
        assert!(is_likely_shell_command("./lens", &cfg));
        assert!(is_likely_shell_command("FOO=bar env", &cfg));
        assert!(is_likely_shell_command("echo hi | wc -l", &cfg));
        assert!(!is_likely_shell_command("cosa contiene questa cartella?", &cfg));
        assert!(!is_likely_shell_command("explain why the build failed", &cfg));
    }
}
