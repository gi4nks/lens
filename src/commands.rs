use crate::ai::list_models;
use crate::config::{apply_endpoint_target, default_endpoint, resolve_endpoint, save_config_to, LensConfig};
use crate::db::{HistoryFilter, LensDb};
use crate::goal::{load_goal_records, resume_goal, run_goal};
use crate::harriet::{harriet_binary, run_doctor as harriet_doctor};
use crate::repl::{handle_gpt, run_ai_stream};
use crate::safety::{confirm_stdin, redact_secrets, SafetyChecker};
use crate::sapiens::{
    decide_proposal, health_check as sapiens_health, list_proposals, propose_memory, query_sapiens,
};
use crate::setup::run_setup;
use crate::shell::execute_shell;
use crate::tasks::TaskManager;
use crate::ui::{print_full_config, print_help, print_version};
use owo_colors::OwoColorize;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::runtime::Runtime;

#[derive(Default)]
pub struct SlashOutcome {
    pub quit: bool,
    pub exit_code: Option<i32>,
}

fn parse_bool_toggle(key: &str, val: &str) -> Result<bool, String> {
    match val.trim().to_lowercase().as_str() {
        "on" | "true" | "1" | "yes" => Ok(true),
        "off" | "false" | "0" | "no" => Ok(false),
        _ => Err(format!("{} must be on|off (or true|false).", key)),
    }
}

fn switch_provider_shortcut(
    provider: &str,
    args: &[&str],
    cfg: &mut LensConfig,
    home: &Path,
) {
    let a1 = args.first().copied();
    let a2 = args.get(1).copied();
    if let Err(e) = apply_endpoint_target(cfg, provider, a1, a2) {
        eprintln!("{}", e.red());
        return;
    }
    if let Err(e) = save_config_to(home, cfg) {
        eprintln!("{}", e.red());
    } else {
        println!(
            "Endpoint switched to {} ({})",
            cfg.provider.cyan().bold(),
            resolve_endpoint(cfg)
        );
    }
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

#[allow(clippy::too_many_arguments)]
pub fn handle_slash(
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
) -> SlashOutcome {
    let mut outcome = SlashOutcome::default();
    let parts: Vec<&str> = line.split_whitespace().collect();
    match parts.first().copied().unwrap_or("") {
        "/" | "/help" => print_help(),
        "/version" => print_version(cfg),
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
                    "llm_provider" | "provider" => {
                        if let Err(e) = apply_endpoint_target(cfg, &val, None, None) {
                            eprintln!("{}", e.red());
                            ok = false;
                        }
                    }
                    "llm_model" | "model" => cfg.model = val.clone(),
                    "llm_endpoint" | "endpoint" => {
                        cfg.endpoint = if val == "unset" || val == "default" {
                            None
                        } else {
                            Some(val.clone())
                        };
                    }
                    "shell_default" | "shell" | "default_shell" => cfg.default_shell = val.clone(),
                    "shell_editor" | "editor" => cfg.editor = val.clone(),
                    "history_max" => match val.parse::<usize>() {
                        Ok(n) => cfg.history_max = n,
                        Err(_) => {
                            eprintln!("history_max must be a positive integer.");
                            ok = false;
                        }
                    },
                    "ai_nl_auto" | "nl_auto" => match parse_bool_toggle(key, &val) {
                        Ok(b) => cfg.nl_auto = b,
                        Err(e) => {
                            eprintln!("{}", e);
                            ok = false;
                        }
                    },
                    "policy_harriet" | "harriet_enabled" => match parse_bool_toggle(key, &val) {
                        Ok(b) => cfg.harriet_enabled = b,
                        Err(e) => {
                            eprintln!("{}", e);
                            ok = false;
                        }
                    },
                    "history_show_id" | "show_cmd_id" => match parse_bool_toggle(key, &val) {
                        Ok(b) => cfg.show_cmd_id = b,
                        Err(e) => {
                            eprintln!("{}", e);
                            ok = false;
                        }
                    },
                    "sapiens_url" => {
                        cfg.sapiens_url = if val == "unset" { None } else { Some(val.clone()) };
                    }
                    "sapiens_scope" => cfg.sapiens_scope = Some(val.clone()),
                    "sapiens_token" => {
                        cfg.sapiens_token = if val == "unset" { None } else { Some(val.clone()) };
                    }
                    _ => {
                        eprintln!(
                            "Unknown key `{}`. Valid keys: llm_provider, llm_model, llm_endpoint, shell, editor, history_max, nl_auto, harriet_enabled, show_cmd_id, sapiens_url, sapiens_scope, sapiens_token",
                            key
                        );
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
        "/use" | "/provider" => {
            if let Some(target) = parts.get(1) {
                switch_provider_shortcut(target, &parts[2..], cfg, home);
            } else {
                println!("Active endpoint: {} ({})", cfg.provider, resolve_endpoint(cfg));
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
                return outcome;
            }
            handle_gpt(rt, cfg, db, cwd, query, session_log, ai_turns);
        }
        "/goal" => {
            let desc = line.strip_prefix("/goal").unwrap_or("").trim();
            if desc.is_empty() {
                println!("Usage: /goal <objective> | /goal --resume <id> [note]");
                return outcome;
            }
            if let Some(rest) = desc.strip_prefix("--resume").map(str::trim) {
                let mut rparts = rest.splitn(2, char::is_whitespace);
                let Some(id) = rparts.next().filter(|s| !s.is_empty()) else {
                    println!("Usage: /goal --resume <id> [note]");
                    return outcome;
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
        "/openrouter" => switch_provider_shortcut("openrouter", &parts[1..], cfg, home),
        "/ollama" => switch_provider_shortcut("ollama", &parts[1..], cfg, home),
        "/omlx" => switch_provider_shortcut("omlx", &parts[1..], cfg, home),
        "/opencode" => switch_provider_shortcut("opencode", &parts[1..], cfg, home),
        "/bg" => {
            let cmd = line.strip_prefix("/bg").unwrap_or("").trim();
            if cmd.is_empty() {
                println!("Usage: /bg <command>");
                return outcome;
            }
            if let Some(hit) = safety.check(cmd) {
                let msg = format!("{} {} — Run in background anyway?", "[safety]".yellow().bold(), hit.reason);
                if !confirm_stdin(&msg) {
                    println!("{}", "Command cancelled.".dimmed());
                    return outcome;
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
                return outcome;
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
                return outcome;
            };
            match tasks.kill(id) {
                Ok(msg) => println!("{}", msg.yellow()),
                Err(e) => {
                    eprintln!("{}", e.red());
                    outcome.exit_code = Some(1);
                }
            }
        }
        "/clear" => {
            ai_turns.clear();
            print!("\x1b[2J\x1b[H");
            let _ = io::stdout().flush();
        }
        "/q" | "/quit" => {
            outcome.quit = true;
            return outcome;
        }
        "/export" => {
            if session_log.is_empty() {
                println!("Nothing to export yet in this session.");
                return outcome;
            }
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let target = parts
                .get(1)
                .map(PathBuf::from)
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
                        return outcome;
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
                        return outcome;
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
                    limit = n.clamp(1, 50);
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
                return outcome;
            };
            match db.get_by_id(id) {
                Ok(Some(entry)) => {
                    if dry_run {
                        println!("{} #{} `{}` (cwd: {})", "[dry-run]".cyan().bold(), entry.id, entry.command, entry.cwd);
                        return outcome;
                    }
                    if let Some(hit) = safety.check(&entry.command) {
                        let msg = format!("{} {} — Run anyway?", "[safety]".yellow().bold(), hit.reason);
                        if !confirm_stdin(&msg) {
                            println!("{}", "Command cancelled.".dimmed());
                            outcome.exit_code = Some(1);
                            return outcome;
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
                        outcome.exit_code = Some(0);
                    } else {
                        let res = execute_shell(&entry.command, cwd, &cfg.default_shell);
                        let safe_cmd = redact_secrets(&entry.command);
                        if let Ok(cmd_id) = db.record_command(&safe_cmd, &cwd.display().to_string(), res.exit_code, res.duration_ms) {
                            if cfg.show_cmd_id {
                                println!("{}", format!("[#{} · {}ms]", cmd_id, res.duration_ms).dimmed());
                            }
                        }
                        let _ = db.prune(cfg.history_max);
                        outcome.exit_code = Some(res.exit_code);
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
                return outcome;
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
    outcome
}
