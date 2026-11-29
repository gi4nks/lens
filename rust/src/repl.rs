use crate::ai::{list_models, stream_chat, AiProvider};
use crate::config::{default_endpoint, lens_home_dir, save_config_to, LensConfig};
use crate::db::LensDb;
use crate::goal::run_goal;
use crate::safety::{confirm_stdin, SafetyChecker};
use crate::sapiens::{health_check as sapiens_health, query_sapiens};
use crate::shell::{execute_shell, resolve_cd};
use owo_colors::OwoColorize;
use rustyline::error::ReadlineError;
use rustyline::DefaultEditor;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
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

fn build_prompt(cwd: &Path, last_exit: i32) -> String {
    let short = format_short_cwd(cwd);
    if last_exit != 0 {
        format!(
            "{} {} {} ",
            "lens".cyan().bold(),
            short.blue().bold(),
            format!("[{}] ❯", last_exit).red().bold()
        )
    } else {
        format!(
            "{} {} {} ",
            "lens".cyan().bold(),
            short.blue().bold(),
            "❯".green().bold()
        )
    }
}

fn print_help() {
    println!("{}", "Lens (Rust inline terminal)".bold());
    println!("  /gpt <query>                      Ask AI (streaming inline)");
    println!("  /goal <objective>                 Run budgeted agent loop with workspace tools & safety gate");
    println!("  /fix                              Analyze and suggest a fix for last failed command");
    println!("  /provider [name]                  Show or switch AI provider (ollama, omlx, opencode, openai, anthropic, gemini)");
    println!("  /model [name]                     Show or switch AI model");
    println!("  /models                           List models from active provider");
    println!("  /endpoint [url]                   Show or set provider endpoint URL");
    println!("  /apikey <provider> <key>          Save provider API key");
    println!("  /sapiens <url|scope|test|search|documents>  Query Sapiens personal memory");
    println!("  /history [query | clear confirm]  Search or clear SQLite FTS5 history");
    println!("  /last                             Show last failed command");
    println!("  /config                           Show current configuration");
    println!("  /help                             Show this help");
    println!("  cd [path]                         Change directory");
    println!("  exit | quit                       Exit Lens");
}

pub fn run_ai_stream(rt: &Runtime, cfg: &LensConfig, system_prompt: &str, user_prompt: &str) {
    let mut stdout = io::stdout();
    let res = rt.block_on(stream_chat(cfg, system_prompt, user_prompt, |chunk| {
        print!("{}", chunk);
        let _ = stdout.flush();
    }));
    println!();
    if let Err(e) = res {
        eprintln!("{} {}", "AI error:".red().bold(), e);
    }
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
            println!("{} {}", "✦".cyan().bold(), query.bold());
            let sys = format!(
                "You are Lens, a concise terminal assistant. OS: {}. CWD: {}. Give direct, practical shell/code answers.",
                std::env::consts::OS,
                cwd.display()
            );
            run_ai_stream(rt, cfg, &sys, query);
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
                _ => {
                    println!("Usage: /sapiens <url <u...> | scope <s> | test | search <q> | documents <q>>");
                }
            }
        }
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

    let mut rl = DefaultEditor::new()?;
    let _ = rl.load_history(&rl_history_path);

    let mut cwd: PathBuf = std::env::current_dir()?;
    let mut prev_dir: Option<PathBuf> = None;
    let mut last_exit: i32 = 0;

    loop {
        let prompt = build_prompt(&cwd, last_exit);
        match rl.readline(&prompt) {
            Ok(raw) => {
                let line = raw.trim();
                if line.is_empty() {
                    continue;
                }
                let _ = rl.add_history_entry(line);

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

                if line.starts_with('/') {
                    handle_slash(line, &cwd, &db, &mut cfg, &home, &rt, &safety);
                    last_exit = 0;
                    continue;
                }

                if let Some(hit) = safety.check(line) {
                    let msg = format!("{} {} — Run anyway?", "[safety]".yellow().bold(), hit.reason);
                    if !confirm_stdin(&msg) {
                        println!("{}", "Command cancelled.".dimmed());
                        last_exit = 1;
                        continue;
                    }
                }

                let res = execute_shell(line, &cwd, &cfg.default_shell);
                last_exit = res.exit_code;
                let _ = db.record_command(line, &cwd.display().to_string(), res.exit_code, res.duration_ms);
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
