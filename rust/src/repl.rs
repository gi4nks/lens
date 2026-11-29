use crate::ai::{list_models, stream_chat, AiProvider};
use crate::config::{default_endpoint, lens_home_dir, save_config_to, LensConfig};
use crate::db::LensDb;
use crate::goal::run_goal;
use crate::helper::LensHelper;
use crate::markdown::AnsiMarkdownRenderer;
use crate::safety::{confirm_stdin, SafetyChecker};
use crate::sapiens::{
    decide_proposal, health_check as sapiens_health, list_proposals, propose_memory, query_sapiens,
};
use crate::shell::{execute_shell, resolve_cd};
use crate::tools::build_cwd_context;
use owo_colors::OwoColorize;
use rustyline::error::ReadlineError;
use rustyline::history::DefaultHistory;
use rustyline::Editor;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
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

fn build_prompt(cwd: &Path, branch: Option<&str>, last_exit: i32) -> String {
    let short = format_short_cwd(cwd);
    let branch_part = match branch {
        Some(b) => format!(" {}", format!("({})", b).magenta()),
        None => String::new(),
    };
    if last_exit != 0 {
        format!(
            "{} {}{} {} ",
            "lens".cyan().bold(),
            short.blue().bold(),
            branch_part,
            format!("[{}] ❯", last_exit).red().bold()
        )
    } else {
        format!(
            "{} {}{} {} ",
            "lens".cyan().bold(),
            short.blue().bold(),
            branch_part,
            "❯".green().bold()
        )
    }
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
    println!("{}", "Lens (Rust inline terminal)".bold());
    println!("  /gpt <query> | ? <query>          Ask AI (streaming ANSI Markdown)");
    println!("  /goal <objective>                 Run budgeted agent loop with workspace tools & safety gate");
    println!("  /fix                              Analyze and suggest a fix for last failed command");
    println!("  /provider [name]                  Show or switch AI provider (ollama, omlx, opencode, openai, anthropic, gemini)");
    println!("  /model [name]                     Show or switch AI model");
    println!("  /models                           List models from active provider");
    println!("  /endpoint [url]                   Show or set provider endpoint URL");
    println!("  /apikey <provider> <key>          Save provider API key");
    println!("  /alias [name <cmd> | rm <name>]   List, set, or remove shell aliases");
    println!("  /nl [on | off]                    Toggle smart natural-language routing when input is not a shell command");
    println!("  /sapiens <url|scope|test|search|documents|remember|proposals|confirm|reject>");
    println!("  /history [query | clear confirm]  Search or clear SQLite FTS5 history");
    println!("  /last                             Show last failed command");
    println!("  /config                           Show current configuration");
    println!("  /help                             Show this help");
    println!("  cd [path]                         Change directory");
    println!("  exit | quit                       Exit Lens");
}

pub fn run_ai_stream(rt: &Runtime, cfg: &LensConfig, system_prompt: &str, user_prompt: &str) {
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
    if let Err(e) = res {
        eprintln!("{} {}", "AI error:".red().bold(), e);
    }
}

fn handle_gpt(rt: &Runtime, cfg: &LensConfig, cwd: &Path, query: &str) {
    println!("{} {}", "✦".cyan().bold(), query.bold());
    let cwd_ctx = build_cwd_context(cwd);
    let sys = format!(
        "You are Lens, a concise terminal assistant. OS: {}. {}\nAnswer directly using the observed CWD entries above; do not invent files or folders not listed.",
        std::env::consts::OS,
        cwd_ctx
    );
    run_ai_stream(rt, cfg, &sys, query);
}

fn handle_slash(
    line: &str,
    cwd: &Path,
    db: &LensDb,
    cfg: &mut LensConfig,
    home: &Path,
    rt: &Runtime,
    safety: &SafetyChecker,
) {
    let parts: Vec<&str> = line.split_whitespace().collect();
    match parts.first().copied().unwrap_or("") {
        "/help" => print_help(),
        "/config" => {
            println!("provider: {}", cfg.provider);
            println!("model:    {}", cfg.model);
            println!("shell:    {}", cfg.default_shell);
            println!(
                "endpoint: {}",
                cfg.endpoint.as_deref().unwrap_or_else(|| default_endpoint(&cfg.provider))
            );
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
                return;
            }
            handle_gpt(rt, cfg, cwd, query);
        }
        "/goal" => {
            let desc = line.strip_prefix("/goal").unwrap_or("").trim();
            if desc.is_empty() {
                println!("Usage: /goal <objective>");
                return;
            }
            run_goal(rt, cfg, desc, cwd, safety);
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
                        return;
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
                        return;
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
        "/last" => match db.last_failed() {
            Ok(Some(entry)) => {
                println!(
                    "{} [exit {}] {} ({})",
                    "Last failed:".red().bold(),
                    entry.exit_code,
                    entry.command,
                    entry.cwd
                );
            }
            Ok(None) => println!("No failed commands recorded."),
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
                return;
            }
            let query = parts[1..].join(" ");
            let res = if query.is_empty() {
                db.recent(20)
            } else {
                db.search(&query, 20)
            };
            match res {
                Ok(entries) if entries.is_empty() => println!("No matching history entries."),
                Ok(entries) => {
                    for e in entries.into_iter().rev() {
                        let status = if e.exit_code == 0 {
                            "✓".green().to_string()
                        } else {
                            format!("✗{}", e.exit_code).red().to_string()
                        };
                        println!("{} {} {}", status, e.command, format!("({})", e.cwd).dimmed());
                    }
                }
                Err(err) => eprintln!("DB error: {}", err),
            }
        }
        other => {
            println!("Unknown command `{}`. Type /help for available commands.", other);
        }
    }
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

    loop {
        let branch = current_git_branch(&cwd);
        let prompt = build_prompt(&cwd, branch.as_deref(), last_exit);
        match rl.readline(&prompt) {
            Ok(raw) => {
                let line = raw.trim();
                if line.is_empty() {
                    continue;
                }
                let _ = rl.add_history_entry(line);
                if let Some(h) = rl.helper() {
                    h.push_history(line.to_string());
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
                    handle_gpt(&rt, &cfg, &cwd, q);
                    last_exit = 0;
                    continue;
                }

                if line.starts_with('/') {
                    handle_slash(line, &cwd, &db, &mut cfg, &home, &rt, &safety);
                    last_exit = 0;
                    continue;
                }

                if cfg.nl_auto && !is_likely_shell_command(line, &cfg) {
                    handle_gpt(&rt, &cfg, &cwd, line);
                    last_exit = 0;
                    continue;
                }

                let expanded = expand_alias(line, &cfg);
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
                let _ = db.record_command(&expanded, &cwd.display().to_string(), res.exit_code, res.duration_ms);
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
