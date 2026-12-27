use super::config::{parse_bool_toggle, switch_provider_shortcut};
use super::context::{
    command_policy_request, copy_to_clipboard, parse_duration_secs, AppContext, SlashOutcome,
};
use super::doctor::run_lens_doctor;
use crate::ai::list_models;
use crate::config::{apply_endpoint_target, default_endpoint, resolve_endpoint, save_config_to};
use crate::db::HistoryFilter;
use crate::goal::{load_goal_records, resume_goal, run_goal};
use crate::harriet::{harriet_binary, run_doctor as harriet_doctor};
use crate::orchestration::{handle_gpt, run_ai_stream};
use crate::policy::{enforce_policy, PolicyDecision};
use crate::registry::{find_slash_command, SlashHandler};
use crate::safety::{confirm_stdin, redact_secrets};
use crate::sapiens::{
    decide_proposal, delete_canonical_fact, get_canonical_facts, health_check as sapiens_health,
    list_proposals, propose_memory, query_sapiens, set_canonical_fact,
};
use crate::setup::run_setup;
use crate::shell::{capture_shell_with_env, execute_shell_with_env_and_theme};
use crate::theme::{Theme, THEME_NAMES};
use crate::ui::{print_full_config, print_help, print_themes, print_version};
use owo_colors::OwoColorize;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// Dispatch a slash command against a bundled [`AppContext`].
pub fn handle_slash(ctx: &mut AppContext<'_>, line: &str) -> SlashOutcome {
    let mut outcome = SlashOutcome::default();
    let parts: Vec<&str> = line.split_whitespace().collect();
    let first = parts.first().copied().unwrap_or("");
    let Some(command) = find_slash_command(first) else {
        println!(
            "Unknown command `{}`. Type /help for available commands.",
            first
        );
        return outcome;
    };
    match command.handler {
        SlashHandler::Help => print_help(&Theme::resolve(&ctx.cfg.theme)),
        SlashHandler::Version => print_version(ctx.cfg),
        SlashHandler::Theme => {
            if let Some(name) = parts.get(1) {
                if !Theme::is_valid(name) {
                    eprintln!(
                        "Unknown theme `{}`. Valid themes: {}",
                        name,
                        THEME_NAMES.join(", ")
                    );
                } else {
                    let resolved = Theme::resolve(name);
                    ctx.cfg.theme = resolved.name.to_string();
                    if let Err(e) = save_config_to(ctx.home, ctx.cfg) {
                        eprintln!("{}", e.red());
                    } else {
                        println!("Theme switched to {}", resolved.name.style(resolved.accent));
                    }
                }
            } else {
                print_themes(&ctx.cfg.theme);
            }
        }
        SlashHandler::Doctor => run_lens_doctor(ctx.cfg, ctx.home, ctx.cwd, ctx.rt, false),
        SlashHandler::Copy => {
            let text_to_copy = if let Some(id_arg) = parts.get(1) {
                let Ok(id) = id_arg.trim_start_matches('#').parse::<i64>() else {
                    println!("Usage: /copy [history_id]");
                    return outcome;
                };
                match ctx.db.get_by_id(id) {
                    Ok(Some(entry)) => entry.command,
                    Ok(None) => {
                        println!("No history entry #{}.", id);
                        return outcome;
                    }
                    Err(e) => {
                        eprintln!("DB error: {}", e);
                        return outcome;
                    }
                }
            } else if let Some(ans) = ctx.last_ai_answer.as_ref() {
                ans.clone()
            } else {
                println!("Nothing to copy yet (ask AI first or pass `/copy <id>`).");
                return outcome;
            };
            match copy_to_clipboard(&text_to_copy) {
                Ok(()) => println!("{}", "✓ Copied to clipboard.".green()),
                Err(e) => eprintln!("{}", e.red()),
            }
        }
        SlashHandler::Edit => {
            let buf_path = ctx
                .home
                .join(format!("edit_buf_{}.txt", std::process::id()));
            let _ = fs::create_dir_all(ctx.home);
            let _ = fs::write(&buf_path, "");
            match Command::new(&ctx.cfg.editor).arg(&buf_path).status() {
                Ok(s) if s.success() => {
                    if let Ok(content) = fs::read_to_string(&buf_path) {
                        let trimmed = content.trim().to_string();
                        if !trimmed.is_empty() {
                            outcome.edited_line = Some(trimmed);
                        }
                    }
                }
                Ok(s) => eprintln!("Editor exited with status {}", s),
                Err(e) => eprintln!("Failed to launch editor `{}`: {}", ctx.cfg.editor, e),
            }
            let _ = fs::remove_file(&buf_path);
        }
        SlashHandler::Setup => match run_setup(ctx.home) {
            Ok(new_cfg) => *ctx.cfg = new_cfg,
            Err(e) => eprintln!("Setup error: {}", e),
        },
        SlashHandler::Config => {
            if parts.get(1) == Some(&"set") && parts.len() >= 4 {
                let key = parts[2];
                let val = parts[3..].join(" ");
                let mut ok = true;
                match key {
                    "ui_theme" | "theme" => {
                        if !Theme::is_valid(&val) {
                            eprintln!(
                                "Unknown theme `{}`. Valid themes: {}",
                                val,
                                THEME_NAMES.join(", ")
                            );
                            ok = false;
                        } else {
                            ctx.cfg.theme = Theme::resolve(&val).name.to_string();
                        }
                    }
                    "llm_provider" | "provider" => {
                        if let Err(e) = apply_endpoint_target(ctx.cfg, &val, None, None) {
                            eprintln!("{}", e.red());
                            ok = false;
                        }
                    }
                    "llm_model" | "model" => ctx.cfg.model = val.clone(),
                    "llm_endpoint" | "endpoint" => {
                        ctx.cfg.endpoint = if val == "unset" || val == "default" {
                            None
                        } else {
                            Some(val.clone())
                        };
                    }
                    "shell_default" | "shell" | "default_shell" => {
                        ctx.cfg.default_shell = val.clone()
                    }
                    "shell_editor" | "editor" => ctx.cfg.editor = val.clone(),
                    "history_max" => match val.parse::<usize>() {
                        Ok(n) => ctx.cfg.history_max = n,
                        Err(_) => {
                            eprintln!("history_max must be a positive integer.");
                            ok = false;
                        }
                    },
                    "ai_nl_auto" | "nl_auto" => match parse_bool_toggle(key, &val) {
                        Ok(b) => ctx.cfg.nl_auto = b,
                        Err(e) => {
                            eprintln!("{}", e);
                            ok = false;
                        }
                    },
                    "policy_harriet" | "harriet_enabled" => match parse_bool_toggle(key, &val) {
                        Ok(b) => ctx.cfg.harriet_enabled = b,
                        Err(e) => {
                            eprintln!("{}", e);
                            ok = false;
                        }
                    },
                    "history_show_id" | "show_cmd_id" => match parse_bool_toggle(key, &val) {
                        Ok(b) => ctx.cfg.show_cmd_id = b,
                        Err(e) => {
                            eprintln!("{}", e);
                            ok = false;
                        }
                    },
                    "sapiens_url" => {
                        ctx.cfg.sapiens_url = if val == "unset" {
                            None
                        } else {
                            Some(val.clone())
                        };
                    }
                    "sapiens_scope" => ctx.cfg.sapiens_scope = Some(val.clone()),
                    "sapiens_token" => {
                        ctx.cfg.sapiens_token = if val == "unset" {
                            None
                        } else {
                            Some(val.clone())
                        };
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
                    if let Err(e) = save_config_to(ctx.home, ctx.cfg) {
                        eprintln!("{}", e.red());
                    } else {
                        println!("Set {} = {}", key.cyan().bold(), val);
                    }
                }
            } else {
                print_full_config(ctx.cfg, ctx.home);
            }
        }
        SlashHandler::Alias => {
            if parts.len() == 1 {
                if ctx.cfg.aliases.is_empty() {
                    println!("No aliases defined.");
                } else {
                    let mut keys: Vec<_> = ctx.cfg.aliases.keys().collect();
                    keys.sort();
                    for k in keys {
                        println!("  {} = {}", k.cyan().bold(), ctx.cfg.aliases[k]);
                    }
                }
            } else if parts.get(1) == Some(&"rm") && parts.len() >= 3 {
                if ctx.cfg.aliases.remove(parts[2]).is_some() {
                    let _ = save_config_to(ctx.home, ctx.cfg);
                    println!("Removed alias {}", parts[2]);
                } else {
                    println!("Alias `{}` not found.", parts[2]);
                }
            } else if parts.len() >= 3 {
                let name = parts[1].to_string();
                let target = parts[2..].join(" ");
                ctx.cfg.aliases.insert(name.clone(), target.clone());
                if let Err(e) = save_config_to(ctx.home, ctx.cfg) {
                    eprintln!("{}", e.red());
                } else {
                    println!("Alias {} = {}", name.cyan().bold(), target);
                }
            } else {
                println!("Usage: /alias [name <cmd> | rm <name>]");
            }
        }
        SlashHandler::Provider => {
            if let Some(target) = parts.get(1) {
                switch_provider_shortcut(target, &parts[2..], ctx.cfg, ctx.home);
            } else {
                println!(
                    "Active endpoint: {} ({})",
                    ctx.cfg.provider,
                    resolve_endpoint(ctx.cfg)
                );
            }
        }
        SlashHandler::Model => {
            if let Some(m) = parts.get(1) {
                ctx.cfg.model = (*m).to_string();
                if let Err(e) = save_config_to(ctx.home, ctx.cfg) {
                    eprintln!("{}", e.red());
                } else {
                    println!("Model switched to {}", ctx.cfg.model.cyan().bold());
                }
            } else {
                println!("Active model: {}", ctx.cfg.model);
            }
        }
        SlashHandler::Endpoint => {
            if let Some(url) = parts.get(1) {
                ctx.cfg.endpoint = Some((*url).to_string());
                if let Err(e) = save_config_to(ctx.home, ctx.cfg) {
                    eprintln!("{}", e.red());
                } else {
                    println!("Endpoint set to {}", url.cyan().bold());
                }
            } else {
                println!(
                    "Endpoint: {}",
                    ctx.cfg
                        .endpoint
                        .as_deref()
                        .unwrap_or_else(|| default_endpoint(&ctx.cfg.provider))
                );
            }
        }
        SlashHandler::ApiKey => {
            if parts.len() >= 3 {
                let p = parts[1].to_lowercase();
                let key = parts[2..].join(" ");
                ctx.cfg.api_keys.insert(p.clone(), key);
                if let Err(e) = save_config_to(ctx.home, ctx.cfg) {
                    eprintln!("{}", e.red());
                } else {
                    println!("API key saved for {}", p.cyan().bold());
                }
            } else {
                println!("Usage: /apikey <provider> <key>");
            }
        }
        SlashHandler::Models => match ctx.rt.block_on(list_models(ctx.cfg)) {
            Ok(models) if models.is_empty() => println!("No models returned."),
            Ok(models) => {
                for m in models {
                    if m == ctx.cfg.model {
                        println!("* {}", m.cyan().bold());
                    } else {
                        println!("  {}", m);
                    }
                }
            }
            Err(e) => eprintln!("{} {}", "Error listing models:".red(), e),
        },
        SlashHandler::Gpt => {
            let query = line.strip_prefix("/gpt").unwrap_or("").trim();
            if query.is_empty() {
                println!("Usage: /gpt <question or task>");
                return outcome;
            }
            handle_gpt(
                ctx.rt,
                ctx.cfg,
                ctx.db,
                ctx.cwd,
                query,
                None,
                ctx.session_log,
                ctx.ai_turns,
                ctx.last_ai_answer,
            );
        }
        SlashHandler::Goal => {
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
                resume_goal(ctx.rt, ctx.cfg, id, note, ctx.cwd, ctx.safety);
            } else {
                run_goal(ctx.rt, ctx.cfg, desc, ctx.cwd, ctx.safety);
            }
        }
        SlashHandler::Goals => {
            let target_id = parts.get(1).copied();
            let runs = load_goal_records(ctx.home);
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
        SlashHandler::Preset => {
            let preset = command
                .preset
                .expect("preset slash command must declare a provider preset");
            switch_provider_shortcut(preset, &parts[1..], ctx.cfg, ctx.home);
        }
        SlashHandler::Bg => {
            let cmd = line.strip_prefix("/bg").unwrap_or("").trim();
            if cmd.is_empty() {
                println!("Usage: /bg <command>");
                return outcome;
            }
            let decision = enforce_policy(&command_policy_request(
                cmd,
                ctx.cwd,
                ctx.safety,
                format!("[lens] Run `{}` in background? [y/N]: ", cmd),
            ));
            if let PolicyDecision::Deny(_) = decision {
                println!("{}", "Command cancelled.".dimmed());
                return outcome;
            }
            match ctx.tasks.spawn(cmd, ctx.cwd, &ctx.cfg.default_shell) {
                Ok(id) => println!("Started background task #{}: {}", id, cmd.cyan()),
                Err(e) => eprintln!("{}", e.red()),
            }
        }
        SlashHandler::Tasks => {
            let list = ctx.tasks.list();
            if list.is_empty() {
                println!("No background tasks.");
            } else {
                for (id, cmd, code, task_cwd) in list {
                    let status = match code {
                        None => "running".cyan().to_string(),
                        Some(0) => "done(0)".green().to_string(),
                        Some(c) => format!("exit({})", c).red().to_string(),
                    };
                    println!(
                        "#{} [{}] {} {}",
                        id,
                        status,
                        cmd,
                        format!("({})", task_cwd).dimmed()
                    );
                }
            }
        }
        SlashHandler::Output => {
            let Some(id) = parts.get(1).and_then(|s| s.parse::<usize>().ok()) else {
                println!("Usage: /output <task_id>");
                return outcome;
            };
            match ctx.tasks.output(id) {
                Ok((code, text)) => {
                    let state = code
                        .map(|c| format!("exit {}", c))
                        .unwrap_or_else(|| "running".into());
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
        SlashHandler::Kill => {
            let Some(id) = parts.get(1).and_then(|s| s.parse::<usize>().ok()) else {
                println!("Usage: /kill <task_id>");
                return outcome;
            };
            match ctx.tasks.kill(id) {
                Ok(msg) => println!("{}", msg.yellow()),
                Err(e) => {
                    eprintln!("{}", e.red());
                    outcome.exit_code = Some(1);
                }
            }
        }
        SlashHandler::Clear => {
            ctx.ai_turns.clear();
            print!("\x1b[2J\x1b[H");
            let _ = io::stdout().flush();
        }
        SlashHandler::Quit => {
            outcome.quit = true;
            return outcome;
        }
        SlashHandler::Export => {
            if ctx.session_log.is_empty() {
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
                .unwrap_or_else(|| ctx.cwd.join(format!("lens-export-{}.md", ts)));
            let content = format!(
                "# Lens Session Export\n\n{}",
                ctx.session_log.join("\n---\n\n")
            );
            match fs::write(&target, content) {
                Ok(()) => println!(
                    "Exported session to {}",
                    target.display().to_string().cyan().bold()
                ),
                Err(e) => eprintln!("Export failed: {}", e),
            }
        }
        SlashHandler::Allow => {
            let sub = parts.get(1).copied().unwrap_or("");
            match sub {
                "" | "list" => {
                    if ctx.cfg.auto_approve_cmds.is_empty() {
                        println!("No auto-approved commands. Use /allow add <cmd>.");
                    } else {
                        for c in &ctx.cfg.auto_approve_cmds {
                            println!("  {}", c.cyan());
                        }
                    }
                }
                "add" if parts.len() >= 3 => {
                    let cmd = parts[2..].join(" ");
                    let decision = enforce_policy(&command_policy_request(
                        &cmd,
                        ctx.cwd,
                        ctx.safety,
                        format!("[lens] Allow auto-approval of `{}`? [y/N]: ", cmd),
                    ));
                    // Even an interactive override of a policy block must never
                    // persist a permanent auto-approval for an unsafe command.
                    match decision {
                        PolicyDecision::Deny(reason) => {
                            eprintln!("Refusing to auto-approve command: {}", reason.red())
                        }
                        _ => match ctx.safety.check(&cmd) {
                            Some(m) => eprintln!(
                                "Refusing to auto-approve unsafe command: {}",
                                m.reason.red()
                            ),
                            None => match ctx.cfg.add_auto_approved(&cmd) {
                                Err(e) => eprintln!("{}", e.red()),
                                Ok(()) => {
                                    if let Err(e) = save_config_to(ctx.home, ctx.cfg) {
                                        eprintln!("{}", e.red());
                                    } else {
                                        println!("Auto-approved: {}", cmd.cyan().bold());
                                    }
                                }
                            },
                        },
                    }
                }
                "rm" if parts.len() >= 3 => {
                    let cmd = parts[2..].join(" ");
                    if ctx.cfg.remove_auto_approved(&cmd) {
                        if let Err(e) = save_config_to(ctx.home, ctx.cfg) {
                            eprintln!("{}", e.red());
                        } else {
                            println!("Removed auto-approval for {}", cmd);
                        }
                    } else {
                        println!("Command not in allow list: {}", cmd);
                    }
                }
                "clear" => {
                    ctx.cfg.auto_approve_cmds.clear();
                    if let Err(e) = save_config_to(ctx.home, ctx.cfg) {
                        eprintln!("{}", e.red());
                    } else {
                        println!("Auto-approval list cleared.");
                    }
                }
                _ => {
                    println!("Usage: /allow [list | add <cmd> | rm <cmd> | clear]");
                }
            }
        }
        SlashHandler::Sapiens => {
            let sub = parts.get(1).copied().unwrap_or("");
            match sub {
                "url" if parts.len() >= 3 => {
                    ctx.cfg.sapiens_url = Some(parts[2].to_string());
                    if let Err(e) = save_config_to(ctx.home, ctx.cfg) {
                        eprintln!("{}", e.red());
                    } else {
                        println!("Sapiens URL set to {}", parts[2].cyan().bold());
                    }
                }
                "scope" if parts.len() >= 3 => {
                    ctx.cfg.sapiens_scope = Some(parts[2].to_string());
                    if let Err(e) = save_config_to(ctx.home, ctx.cfg) {
                        eprintln!("{}", e.red());
                    } else {
                        println!("Sapiens scope set to {}", parts[2].cyan().bold());
                    }
                }
                "test" => match ctx.rt.block_on(sapiens_health(ctx.cfg)) {
                    Ok(msg) => println!("{} {}", "✓ Sapiens:".green().bold(), msg),
                    Err(e) => eprintln!("{} {}", "Sapiens error:".red().bold(), e),
                },
                "search" | "documents" if parts.len() >= 3 => {
                    let q = parts[2..].join(" ");
                    match ctx.rt.block_on(query_sapiens(ctx.cfg, sub, &q)) {
                        Ok(val) => {
                            println!("{}", serde_json::to_string_pretty(&val).unwrap_or_default())
                        }
                        Err(e) => eprintln!("{} {}", "Sapiens error:".red().bold(), e),
                    }
                }
                "remember" if parts.len() >= 3 => {
                    let text = parts[2..].join(" ");
                    if !confirm_stdin(&format!("Propose Sapiens memory \"{}\"?", text)) {
                        println!("{}", "Cancelled.".dimmed());
                        return outcome;
                    }
                    match ctx.rt.block_on(propose_memory(ctx.cfg, &text)) {
                        Ok(val) => {
                            println!("{}", serde_json::to_string_pretty(&val).unwrap_or_default())
                        }
                        Err(e) => eprintln!("{} {}", "Sapiens error:".red().bold(), e),
                    }
                }
                "proposals" => match ctx.rt.block_on(list_proposals(ctx.cfg)) {
                    Ok(val) => {
                        println!("{}", serde_json::to_string_pretty(&val).unwrap_or_default())
                    }
                    Err(e) => eprintln!("{} {}", "Sapiens error:".red().bold(), e),
                },
                "confirm" | "reject" if parts.len() >= 3 => {
                    let id = parts[2];
                    if !confirm_stdin(&format!("{} Sapiens proposal `{}`?", sub, id)) {
                        println!("{}", "Cancelled.".dimmed());
                        return outcome;
                    }
                    match ctx.rt.block_on(decide_proposal(ctx.cfg, id, sub)) {
                        Ok(val) => {
                            println!("{}", serde_json::to_string_pretty(&val).unwrap_or_default())
                        }
                        Err(e) => eprintln!("{} {}", "Sapiens error:".red().bold(), e),
                    }
                }
                "facts" => {
                    let keys_vec: Vec<&str> = parts.iter().skip(2).copied().collect();
                    let keys = if keys_vec.is_empty() {
                        None
                    } else {
                        Some(keys_vec.as_slice())
                    };
                    match ctx.rt.block_on(get_canonical_facts(ctx.cfg, keys)) {
                        Ok(val) => {
                            println!("{}", serde_json::to_string_pretty(&val).unwrap_or_default())
                        }
                        Err(e) => eprintln!("{} {}", "Sapiens error:".red().bold(), e),
                    }
                }
                "fact-set" if parts.len() >= 4 => {
                    let key = parts[2];
                    let value = parts[3..].join(" ");
                    if !confirm_stdin(&format!("Set canonical fact `{}` = \"{}\"?", key, value)) {
                        println!("{}", "Cancelled.".dimmed());
                        return outcome;
                    }
                    match ctx.rt.block_on(set_canonical_fact(ctx.cfg, key, &value)) {
                        Ok(val) => {
                            println!("{}", serde_json::to_string_pretty(&val).unwrap_or_default())
                        }
                        Err(e) => eprintln!("{} {}", "Sapiens error:".red().bold(), e),
                    }
                }
                "fact-del" if parts.len() >= 3 => {
                    let key = parts[2];
                    if !confirm_stdin(&format!("Delete canonical fact `{}`?", key)) {
                        println!("{}", "Cancelled.".dimmed());
                        return outcome;
                    }
                    match ctx.rt.block_on(delete_canonical_fact(ctx.cfg, key)) {
                        Ok(()) => println!(
                            "{} Deleted canonical fact `{}`.",
                            "✓ Sapiens:".green().bold(),
                            key
                        ),
                        Err(e) => eprintln!("{} {}", "Sapiens error:".red().bold(), e),
                    }
                }
                _ => {
                    println!("Usage: /sapiens <url <u...> | scope <s> | test | search <q> | documents <q> | remember <text> | proposals | confirm <id> | reject <id> | facts [keys...] | fact-set <key> <value...> | fact-del <key>>");
                }
            }
        }
        SlashHandler::Nl => match parts.get(1).copied() {
            Some("on") => {
                ctx.cfg.nl_auto = true;
                if let Err(e) = save_config_to(ctx.home, ctx.cfg) {
                    eprintln!("{}", e.red());
                } else {
                    println!("Smart natural-language routing: {}", "on".green().bold());
                }
            }
            Some("off") => {
                ctx.cfg.nl_auto = false;
                if let Err(e) = save_config_to(ctx.home, ctx.cfg) {
                    eprintln!("{}", e.red());
                } else {
                    println!("Smart natural-language routing: {}", "off".yellow().bold());
                }
            }
            None => {
                println!(
                    "Smart natural-language routing: {} (use `/nl on` or `/nl off`)",
                    if ctx.cfg.nl_auto { "on" } else { "off" }
                );
            }
            _ => println!("Usage: /nl [on | off]"),
        },
        SlashHandler::Harriet => match parts.get(1).copied() {
            Some("on") => {
                ctx.cfg.harriet_enabled = true;
                if let Err(e) = save_config_to(ctx.home, ctx.cfg) {
                    eprintln!("{}", e.red());
                } else {
                    println!("Harriet policy engine: {}", "on".green().bold());
                }
            }
            Some("off") => {
                ctx.cfg.harriet_enabled = false;
                if let Err(e) = save_config_to(ctx.home, ctx.cfg) {
                    eprintln!("{}", e.red());
                } else {
                    println!("Harriet policy engine: {}", "off".yellow().bold());
                }
            }
            Some("doctor") => match harriet_doctor(ctx.cwd) {
                Ok(out) => println!("{}", out),
                Err(e) => eprintln!("{}", e.red()),
            },
            None => {
                let bin = harriet_binary().unwrap_or_else(|| "not found".into());
                println!(
                    "Harriet policy engine: {} (binary: {})",
                    if ctx.cfg.harriet_enabled { "on" } else { "off" },
                    bin
                );
            }
            _ => println!("Usage: /harriet [on | off | doctor]"),
        },
        SlashHandler::Fix => match ctx.db.last_failed() {
            Ok(Some(entry)) => {
                println!(
                    "{} [exit {}] {}",
                    "✦ Fixing:".cyan().bold(),
                    entry.exit_code,
                    entry.command.bold()
                );
                let captured_err = if let PolicyDecision::Deny(_) =
                    enforce_policy(&command_policy_request(
                        &entry.command,
                        ctx.cwd,
                        ctx.safety,
                        format!(
                            "Re-run `{}` to capture stderr for AI? [y/N]: ",
                            entry.command
                        ),
                    )) {
                    None
                } else {
                    let (code, output) = capture_shell_with_env(
                        &entry.command,
                        ctx.cwd,
                        &ctx.cfg.default_shell,
                        ctx.env_vars,
                    );
                    Some((code, redact_secrets(&output)))
                };
                let sys = "You are Lens, a concise terminal debugging assistant. Provide the exact root cause and the fixed command.";
                let prompt = match captured_err {
                    Some((code, out)) => format!(
                        "Command `{}` failed with exit code {} in `{}`.\nCaptured output:\n{}",
                        entry.command, code, entry.cwd, out
                    ),
                    None => format!(
                        "Command `{}` failed with exit code {} in directory `{}`. What went wrong and what command should I run instead?",
                        entry.command, entry.exit_code, entry.cwd
                    ),
                };
                if let Some(ans) = run_ai_stream(ctx.rt, ctx.cfg, sys, &prompt) {
                    *ctx.last_ai_answer = Some(ans);
                }
            }
            Ok(None) => println!("No failed commands recorded."),
            Err(e) => eprintln!("DB error: {}", e),
        },
        SlashHandler::Last => {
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
            match ctx.db.query_history(&HistoryFilter {
                failed_only,
                limit,
                ..Default::default()
            }) {
                Ok(entries) if entries.is_empty() => {
                    println!(
                        "{}",
                        if failed_only {
                            "No failed commands recorded."
                        } else {
                            "No commands recorded."
                        }
                    );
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
        SlashHandler::Rerun => {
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
            match ctx.db.get_by_id(id) {
                Ok(Some(entry)) => {
                    if dry_run {
                        println!(
                            "{} #{} `{}` (cwd: {})",
                            "[dry-run]".cyan().bold(),
                            entry.id,
                            entry.command,
                            entry.cwd
                        );
                        return outcome;
                    }
                    if let PolicyDecision::Deny(_) = enforce_policy(&command_policy_request(
                        &entry.command,
                        ctx.cwd,
                        ctx.safety,
                        format!("[lens] Run `{}`? [y/N]: ", entry.command),
                    )) {
                        println!("{}", "Command cancelled.".dimmed());
                        outcome.exit_code = Some(1);
                        return outcome;
                    }
                    println!(
                        "{} #{} {}",
                        "↻".cyan().bold(),
                        entry.id,
                        entry.command.bold()
                    );
                    if let Some(q) = entry
                        .command
                        .strip_prefix("? ")
                        .or_else(|| entry.command.strip_prefix("/gpt "))
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        handle_gpt(
                            ctx.rt,
                            ctx.cfg,
                            ctx.db,
                            ctx.cwd,
                            q,
                            None,
                            ctx.session_log,
                            ctx.ai_turns,
                            ctx.last_ai_answer,
                        );
                        outcome.exit_code = Some(0);
                    } else {
                        let theme = Theme::resolve(&ctx.cfg.theme);
                        let res = execute_shell_with_env_and_theme(
                            &entry.command,
                            ctx.cwd,
                            &ctx.cfg.default_shell,
                            ctx.env_vars,
                            &theme,
                        );
                        let safe_cmd = redact_secrets(&entry.command);
                        if let Ok(cmd_id) = ctx.db.record_command(
                            &safe_cmd,
                            &ctx.cwd.display().to_string(),
                            res.exit_code,
                            res.duration_ms,
                        ) {
                            if ctx.cfg.show_cmd_id {
                                println!(
                                    "{}",
                                    format!("[#{} · {}ms]", cmd_id, res.duration_ms).dimmed()
                                );
                            }
                        }
                        let _ = ctx.db.prune(ctx.cfg.history_max);
                        outcome.exit_code = Some(res.exit_code);
                    }
                }
                Ok(None) => println!("No history entry with id #{}.", id),
                Err(e) => eprintln!("DB error: {}", e),
            }
        }
        SlashHandler::Stats => match ctx.db.stats() {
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
        SlashHandler::History => {
            if parts.get(1) == Some(&"clear") {
                if parts.get(2) == Some(&"confirm") {
                    match ctx.db.clear() {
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
                    "--cwd" => filter.cwd = Some(ctx.cwd.display().to_string()),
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
            match ctx.db.query_history(&filter) {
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
    }
    outcome
}
