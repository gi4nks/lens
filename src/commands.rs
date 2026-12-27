use crate::ai::list_models;
use crate::config::{
    apply_endpoint_target, default_endpoint, resolve_endpoint, save_config_to, LensConfig,
};
use crate::daemon::{send_request_with_timeout, DaemonRequest, PING_PROBE_TIMEOUT};
use crate::db::{HistoryFilter, LensDb};
use crate::goal::{load_goal_records, resume_goal, run_goal};
use crate::harriet::{harriet_binary, run_doctor as harriet_doctor};
use crate::policy::{enforce_policy, ApprovalMode, PolicyDecision, PolicyRequest};
use crate::repl::{handle_gpt, run_ai_stream};
use crate::safety::{confirm_stdin, redact_secrets, SafetyChecker};
use crate::sapiens::{
    decide_proposal, delete_canonical_fact, get_canonical_facts, health_check as sapiens_health,
    list_proposals, propose_memory, query_sapiens, resolve_sapiens_url, set_canonical_fact,
};
use crate::setup::run_setup;
use crate::shell::{capture_shell_with_env, execute_shell_with_env_and_theme};
use crate::tasks::TaskManager;
use crate::theme::{Theme, THEME_NAMES};
use crate::ui::{print_full_config, print_help, print_themes, print_version};
use owo_colors::OwoColorize;
use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::runtime::Runtime;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct SlashOutcome {
    pub quit: bool,
    pub exit_code: Option<i32>,
    pub edited_line: Option<String>,
}

fn parse_bool_toggle(key: &str, val: &str) -> Result<bool, String> {
    match val.trim().to_lowercase().as_str() {
        "on" | "true" | "1" | "yes" => Ok(true),
        "off" | "false" | "0" | "no" => Ok(false),
        _ => Err(format!("{} must be on|off (or true|false).", key)),
    }
}

/// Build the mandatory interactive policy gate request for a slash-handled command.
fn command_policy_request<'a>(
    command: &'a str,
    cwd: &'a Path,
    safety: &'a SafetyChecker,
    confirm_prompt: String,
) -> PolicyRequest<'a> {
    PolicyRequest {
        tool: "Bash",
        command: Some(command),
        path: None,
        cwd,
        safety,
        approval_mode: ApprovalMode::Interactive,
        confirm_prompt: Some(confirm_prompt),
        choice_confirm: false,
        auto_approved: false,
        harriet_binary: None,
    }
}

fn switch_provider_shortcut(provider: &str, args: &[&str], cfg: &mut LensConfig, home: &Path) {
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

fn copy_to_clipboard(text: &str) -> Result<(), String> {
    let candidates: &[(&str, &[&str])] = &[
        ("pbcopy", &[]),
        ("wl-copy", &[]),
        ("xclip", &["-selection", "clipboard"]),
    ];
    for (bin, args) in candidates {
        if let Ok(mut child) = Command::new(bin).args(*args).stdin(Stdio::piped()).spawn() {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            if child.wait().map(|s| s.success()).unwrap_or(false) {
                return Ok(());
            }
        }
    }
    Err("No clipboard utility found (tried pbcopy, wl-copy, xclip)".to_string())
}

/// Structured result for a single doctor section. Serializes to JSON when
/// `lens doctor --json` is requested; the human path keeps printing text.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum DoctorCheck {
    /// config.json present at `path`.
    Present { path: String },
    /// config.json missing (defaults in use).
    Missing,
    /// Operation succeeded; `detail` carries the human-readable result.
    Ok { detail: String },
    /// Operation succeeded with numeric DB stats.
    DbOk { entries: usize, success_rate: f64 },
    /// LLM endpoint unreachable (`endpoint` + error).
    Unreachable { endpoint: String, error: String },
    /// Section failed with an error message.
    Error { error: String },
    /// Section explicitly disabled by the user.
    Disabled,
    /// Section not configured.
    Unconfigured,
    /// Daemon socket exists but ping failed.
    StaleSocket,
    /// Daemon not running.
    Stopped,
}

/// Full `lens doctor --json` payload.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct DoctorReport {
    pub config: DoctorCheck,
    pub db: DoctorCheck,
    pub llm: DoctorCheck,
    pub harriet: DoctorCheck,
    pub sapiens: DoctorCheck,
    pub daemon: DoctorCheck,
}

fn build_doctor_report(cfg: &LensConfig, home: &Path, cwd: &Path, rt: &Runtime) -> DoctorReport {
    let cfg_path = home.join("config.json");
    let config = if cfg_path.exists() {
        DoctorCheck::Present {
            path: cfg_path.display().to_string(),
        }
    } else {
        DoctorCheck::Missing
    };

    let db = match LensDb::open(&home.join("lens.db")).and_then(|db| db.stats()) {
        Ok(st) => DoctorCheck::DbOk {
            entries: st.total,
            success_rate: st.success_rate,
        },
        Err(e) => DoctorCheck::Error {
            error: e.to_string(),
        },
    };

    let ep = resolve_endpoint(cfg);
    let llm = match rt.block_on(list_models(cfg)) {
        Ok(models) => DoctorCheck::Ok {
            detail: format!("{} ({} models)", ep, models.len()),
        },
        Err(e) => DoctorCheck::Unreachable {
            endpoint: ep,
            error: e,
        },
    };

    let harriet = if !cfg.harriet_enabled {
        DoctorCheck::Disabled
    } else {
        match harriet_doctor(cwd) {
            Ok(out) => DoctorCheck::Ok {
                detail: out.lines().next().unwrap_or("OK").to_string(),
            },
            Err(e) => DoctorCheck::Error { error: e },
        }
    };

    let sapiens = if resolve_sapiens_url(cfg).is_none() {
        DoctorCheck::Unconfigured
    } else {
        match rt.block_on(sapiens_health(cfg)) {
            Ok(msg) => DoctorCheck::Ok { detail: msg },
            Err(e) => DoctorCheck::Error { error: e },
        }
    };

    let sock = home.join("lens-rust.sock");
    let daemon = if sock.exists() {
        match rt.block_on(send_request_with_timeout(
            &sock,
            &DaemonRequest::Ping,
            PING_PROBE_TIMEOUT,
        )) {
            Ok(resp) if resp.ok => DoctorCheck::Ok {
                detail: "running".to_string(),
            },
            _ => DoctorCheck::StaleSocket,
        }
    } else {
        DoctorCheck::Stopped
    };

    DoctorReport {
        config,
        db,
        llm,
        harriet,
        sapiens,
        daemon,
    }
}

pub fn run_lens_doctor(cfg: &LensConfig, home: &Path, cwd: &Path, rt: &Runtime, json: bool) {
    if json {
        let report = build_doctor_report(cfg, home, cwd, rt);
        match serde_json::to_string_pretty(&report) {
            Ok(text) => println!("{}", text),
            Err(e) => eprintln!("{}", format!("doctor JSON error: {}", e).red()),
        }
        return;
    }
    println!("{}", "Lens System Doctor".bright_white().bold());

    let cfg_path = home.join("config.json");
    println!(
        "  {:<14} {}",
        "config.json",
        if cfg_path.exists() {
            cfg_path.display().to_string().green().to_string()
        } else {
            "missing (using defaults; run `lens setup`)"
                .yellow()
                .to_string()
        }
    );

    match LensDb::open(&home.join("lens.db")).and_then(|db| db.stats()) {
        Ok(st) => println!(
            "  {:<14} {} entries ({:.1}% ok)",
            "lens.db", st.total, st.success_rate
        ),
        Err(e) => println!("  {:<14} {}", "lens.db", format!("error: {}", e).red()),
    }

    let ep = resolve_endpoint(cfg);
    match rt.block_on(list_models(cfg)) {
        Ok(models) => println!(
            "  {:<14} {} ({}, {} models)",
            "llm_endpoint",
            "reachable".green(),
            ep,
            models.len()
        ),
        Err(e) => println!(
            "  {:<14} {} ({}: {})",
            "llm_endpoint",
            "unreachable".red(),
            ep,
            e
        ),
    }

    if cfg.harriet_enabled {
        match harriet_doctor(cwd) {
            Ok(out) => {
                let first_line = out.lines().next().unwrap_or("OK");
                println!("  {:<14} {}", "harriet", first_line.green());
            }
            Err(e) => println!("  {:<14} {}", "harriet", e.yellow()),
        }
    } else {
        println!(
            "  {:<14} {}",
            "harriet",
            "disabled (policy_harriet off)".yellow()
        );
    }

    if let Some(sap) = resolve_sapiens_url(cfg) {
        match rt.block_on(sapiens_health(cfg)) {
            Ok(msg) => println!("  {:<14} {} ({})", "sapiens", msg.green(), sap),
            Err(e) => println!("  {:<14} {} ({})", "sapiens", e.red(), sap),
        }
    } else {
        println!("  {:<14} {}", "sapiens", "unconfigured".dimmed());
    }

    let sock = home.join("lens-rust.sock");
    if sock.exists() {
        match rt.block_on(send_request_with_timeout(
            &sock,
            &DaemonRequest::Ping,
            PING_PROBE_TIMEOUT,
        )) {
            Ok(resp) if resp.ok => println!("  {:<14} {}", "daemon", "running".green()),
            _ => println!("  {:<14} {}", "daemon", "stale socket".yellow()),
        }
    } else {
        println!("  {:<14} {}", "daemon", "stopped".dimmed());
    }
}

/// Shared resources and mutable session state threaded through slash commands.
///
/// Groups the arguments historically passed one-by-one to `handle_slash` so
/// command handlers can access them through one cohesive context handle.
pub struct AppContext<'a> {
    /// Current working directory of the interactive session.
    pub cwd: &'a Path,
    /// Lens home directory holding config, database, and daemon socket files.
    pub home: &'a Path,
    /// SQLite history database.
    pub db: &'a LensDb,
    /// Mutable Lens configuration persisted by config-mutating slash commands.
    pub cfg: &'a mut LensConfig,
    /// Tokio runtime used for async AI, daemon, and Sapiens calls.
    pub rt: &'a Runtime,
    /// Built-in safety checker used by the policy gate.
    pub safety: &'a SafetyChecker,
    /// Background shell task manager.
    pub tasks: &'a mut TaskManager,
    /// Environment variables inherited by executed shell commands.
    pub env_vars: &'a HashMap<String, String>,
    /// Transcribed session lines available to `/export`.
    pub session_log: &'a mut Vec<String>,
    /// Conversation turns sent to the AI provider.
    pub ai_turns: &'a mut Vec<(String, String)>,
    /// Most recent AI answer, used by `/copy`.
    pub last_ai_answer: &'a mut Option<String>,
}

/// Dispatch a slash command against a bundled [`AppContext`].
pub fn handle_slash_with_context(ctx: &mut AppContext<'_>, line: &str) -> SlashOutcome {
    let mut outcome = SlashOutcome::default();
    let parts: Vec<&str> = line.split_whitespace().collect();
    match parts.first().copied().unwrap_or("") {
        "/" | "/help" => print_help(&Theme::resolve(&ctx.cfg.theme)),
        "/version" => print_version(ctx.cfg),
        "/theme" => {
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
        "/doctor" => run_lens_doctor(ctx.cfg, ctx.home, ctx.cwd, ctx.rt, false),
        "/copy" => {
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
        "/edit" => {
            let buf_path = ctx.home.join(format!("edit_buf_{}.txt", std::process::id()));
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
        "/setup" => match run_setup(ctx.home) {
            Ok(new_cfg) => *ctx.cfg = new_cfg,
            Err(e) => eprintln!("Setup error: {}", e),
        },
        "/config" | "/settings" => {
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
                    "shell_default" | "shell" | "default_shell" => ctx.cfg.default_shell = val.clone(),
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
        "/alias" => {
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
        "/use" | "/provider" => {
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
        "/model" => {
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
        "/endpoint" => {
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
                    ctx.cfg.endpoint
                        .as_deref()
                        .unwrap_or_else(|| default_endpoint(&ctx.cfg.provider))
                );
            }
        }
        "/apikey" => {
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
        "/models" => match ctx.rt.block_on(list_models(ctx.cfg)) {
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
        "/gpt" => {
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
                resume_goal(ctx.rt, ctx.cfg, id, note, ctx.cwd, ctx.safety);
            } else {
                run_goal(ctx.rt, ctx.cfg, desc, ctx.cwd, ctx.safety);
            }
        }
        "/goals" => {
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
        "/openrouter" => switch_provider_shortcut("openrouter", &parts[1..], ctx.cfg, ctx.home),
        "/ollama" => switch_provider_shortcut("ollama", &parts[1..], ctx.cfg, ctx.home),
        "/omlx" => switch_provider_shortcut("omlx", &parts[1..], ctx.cfg, ctx.home),
        "/opencode" => switch_provider_shortcut("opencode", &parts[1..], ctx.cfg, ctx.home),
        "/bg" => {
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
        "/tasks" => {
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
        "/output" => {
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
        "/kill" => {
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
        "/clear" => {
            ctx.ai_turns.clear();
            print!("\x1b[2J\x1b[H");
            let _ = io::stdout().flush();
        }
        "/q" | "/quit" => {
            outcome.quit = true;
            return outcome;
        }
        "/export" => {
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
            let content = format!("# Lens Session Export\n\n{}", ctx.session_log.join("\n---\n\n"));
            match fs::write(&target, content) {
                Ok(()) => println!(
                    "Exported session to {}",
                    target.display().to_string().cyan().bold()
                ),
                Err(e) => eprintln!("Export failed: {}", e),
            }
        }
        "/allow" => {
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
                        PolicyDecision::Deny(reason) => eprintln!(
                            "Refusing to auto-approve command: {}",
                            reason.red()
                        ),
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
        "/sapiens" => {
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
        "/nl" => match parts.get(1).copied() {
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
        "/harriet" => match parts.get(1).copied() {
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
        "/fix" => match ctx.db.last_failed() {
            Ok(Some(entry)) => {
                println!(
                    "{} [exit {}] {}",
                    "✦ Fixing:".cyan().bold(),
                    entry.exit_code,
                    entry.command.bold()
                );
                let captured_err = if let PolicyDecision::Deny(_) = enforce_policy(
                    &command_policy_request(
                        &entry.command,
                        ctx.cwd,
                        ctx.safety,
                        format!("Re-run `{}` to capture stderr for AI? [y/N]: ", entry.command),
                    ),
                ) {
                    None
                } else {
                    let (code, output) =
                        capture_shell_with_env(&entry.command, ctx.cwd, &ctx.cfg.default_shell, ctx.env_vars);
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
        "/stats" => match ctx.db.stats() {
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
        other => {
            println!(
                "Unknown command `{}`. Type /help for available commands.",
                other
            );
        }
    }
    outcome
}

/// Temporary delegating shim kept while call sites migrate to [`handle_slash_with_context`].
/// Only the shim-equivalence unit test still calls it now that production call sites use `AppContext`.
#[cfg(test)]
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
    env_vars: &HashMap<String, String>,
    last_ai_answer: &mut Option<String>,
) -> SlashOutcome {
    let mut ctx = AppContext {
        cwd,
        home,
        db,
        cfg,
        rt,
        safety,
        tasks,
        env_vars,
        session_log,
        ai_turns,
        last_ai_answer,
    };
    handle_slash_with_context(&mut ctx, line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::LensConfig;
    use crate::db::LensDb;
    use crate::safety::SafetyChecker;
    use crate::tasks::TaskManager;
    use tempfile::TempDir;

    struct Fixture {
        dir: TempDir,
        db: LensDb,
        cfg: LensConfig,
        safety: SafetyChecker,
        tasks: TaskManager,
        rt: Runtime,
        session_log: Vec<String>,
        ai_turns: Vec<(String, String)>,
        last_ai_answer: Option<String>,
        env_vars: HashMap<String, String>,
    }

    fn confirm(answers: &[&str]) {
        crate::policy::set_test_confirmations(answers);
    }

    fn clear_confirmations() {
        crate::policy::clear_test_confirmations();
    }

    fn fixture() -> Fixture {
        crate::policy::clear_test_confirmations();
        let dir = TempDir::new().expect("temp dir");
        let db = LensDb::open(&dir.path().join("lens.db")).expect("open db");
        Fixture {
            dir,
            db,
            cfg: LensConfig::default(),
            safety: SafetyChecker::load_default(),
            tasks: TaskManager::default(),
            rt: Runtime::new().expect("tokio runtime"),
            session_log: Vec::new(),
            ai_turns: Vec::new(),
            last_ai_answer: None,
            env_vars: HashMap::new(),
        }
    }

    fn run(fx: &mut Fixture, line: &str) -> SlashOutcome {
        let mut ctx = AppContext {
            cwd: fx.dir.path(),
            home: fx.dir.path(),
            db: &fx.db,
            cfg: &mut fx.cfg,
            rt: &fx.rt,
            safety: &fx.safety,
            tasks: &mut fx.tasks,
            env_vars: &fx.env_vars,
            session_log: &mut fx.session_log,
            ai_turns: &mut fx.ai_turns,
            last_ai_answer: &mut fx.last_ai_answer,
        };
        handle_slash_with_context(&mut ctx, line)
    }

    fn run_with_confirmations(fx: &mut Fixture, line: &str, answers: &[&str]) -> SlashOutcome {
        confirm(answers);
        let outcome = run(fx, line);
        clear_confirmations();
        outcome
    }

    #[test]
    fn dispatch_routes_help_version_config_and_empty_history() {
        let mut fx = fixture();
        // /help
        let out = run(&mut fx, "/help");
        assert!(!out.quit);
        // /version
        let out = run(&mut fx, "/version");
        assert!(!out.quit);
        // /config (show)
        let out = run(&mut fx, "/config");
        assert!(!out.quit);
        assert_eq!(out.exit_code, None);
        // /history with an empty DB
        let out = run(&mut fx, "/history");
        assert!(!out.quit);
        assert_eq!(out.exit_code, None);
    }

    #[test]
    fn doctor_json_report_serializes_expected_structure() {
        let mut fx = fixture();
        fx.cfg.harriet_enabled = false;
        let report = build_doctor_report(&fx.cfg, fx.dir.path(), fx.dir.path(), &fx.rt);
        let value = serde_json::to_value(&report).expect("serialize report");
        // All six sections are present in the JSON payload.
        for section in ["config", "db", "llm", "harriet", "sapiens", "daemon"] {
            assert!(value.get(section).is_some(), "missing section {}", section);
        }
        // With a temp home: config missing, empty DB, harriet disabled, sapiens
        // unconfigured, daemon stopped.
        assert_eq!(value["config"], serde_json::json!("missing"));
        assert_eq!(
            value["db"],
            serde_json::json!({"db_ok": {"entries": 0, "success_rate": 0.0}})
        );
        assert_eq!(value["sapiens"], serde_json::json!("unconfigured"));
        assert_eq!(value["daemon"], serde_json::json!("stopped"));
        assert_eq!(value["harriet"], serde_json::json!("disabled"));
        // Default-config LLM endpoint is unreachable in tests: serialized with endpoint+error.
        assert!(value["llm"].get("unreachable").is_some());
    }

    #[test]
    fn doctor_json_report_parses_back_via_from_str() {
        let mut fx = fixture();
        fx.cfg.harriet_enabled = false;
        let report = build_doctor_report(&fx.cfg, fx.dir.path(), fx.dir.path(), &fx.rt);
        let text = serde_json::to_string(&report).expect("serialize report to string");
        // Round-trip: the emitted JSON carries all six keys and parses back
        // into an identical DoctorReport via serde_json::from_str.
        let parsed: DoctorReport = serde_json::from_str(&text).expect("parse report back");
        assert_eq!(parsed, report);
        let value: serde_json::Value = serde_json::from_str(&text).expect("parse to value");
        let keys = value.as_object().expect("report is a JSON object");
        for section in ["config", "db", "llm", "harriet", "sapiens", "daemon"] {
            assert!(keys.contains_key(section), "missing section {}", section);
        }
        assert_eq!(keys.len(), 6, "expected exactly six sections");
    }

    #[test]
    fn doctor_json_report_serializes_db_ok_shape() {
        let check = DoctorCheck::DbOk {
            entries: 7,
            success_rate: 71.4,
        };
        let value = serde_json::to_value(&check).expect("serialize");
        assert_eq!(
            value,
            serde_json::json!({"db_ok": {"entries": 7, "success_rate": 71.4}})
        );
    }

    #[test]
    fn doctor_default_path_is_backward_compatible() {
        // json=false keeps the legacy text path (must not panic or emit JSON).
        let mut fx = fixture();
        fx.cfg.harriet_enabled = false;
        run_lens_doctor(&fx.cfg, fx.dir.path(), fx.dir.path(), &fx.rt, false);
    }

    #[cfg(unix)]
    #[test]
    fn doctor_ping_paths_use_bounded_probe_timeout() {
        use tokio::io::AsyncReadExt;
        use tokio::net::UnixListener;

        let mut fx = fixture();
        fx.cfg.harriet_enabled = false;
        let sock = fx.dir.path().join("lens-rust.sock");
        fx.rt.block_on(async {
            let listener = UnixListener::bind(&sock).unwrap();
            tokio::spawn(async move {
                while let Ok((mut stream, _)) = listener.accept().await {
                    tokio::spawn(async move {
                        let mut buf = [0u8; 1024];
                        let _ = stream.read(&mut buf).await;
                        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                    });
                }
            });
        });

        let started = std::time::Instant::now();
        let report = build_doctor_report(&fx.cfg, fx.dir.path(), fx.dir.path(), &fx.rt);
        assert_eq!(report.daemon, DoctorCheck::StaleSocket);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "doctor JSON ping exceeded bounded probe budget: {:?}",
            started.elapsed()
        );

        let started = std::time::Instant::now();
        run_lens_doctor(&fx.cfg, fx.dir.path(), fx.dir.path(), &fx.rt, false);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "doctor text ping exceeded bounded probe budget: {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn unknown_command_is_graceful() {
        let mut fx = fixture();
        let out = run(&mut fx, "/definitely-not-a-command");
        assert!(!out.quit);
        assert_eq!(out.exit_code, None);
        assert_eq!(out.edited_line, None);
        // An empty line and a whitespace-only line must not panic either.
        let out = run(&mut fx, "");
        assert!(!out.quit);
        let out = run(&mut fx, "   \t  ");
        assert!(!out.quit);
    }

    #[test]
    fn allow_command_manages_auto_approve_list() {
        let mut fx = fixture();
        // List when empty.
        run(&mut fx, "/allow");
        run(&mut fx, "/allow list");
        // Add a safe command through the mandatory gate; it persists to the config file.
        let out = run_with_confirmations(&mut fx, "/allow add git status", &["y"; 8]);
        assert!(!out.quit);
        assert!(fx.cfg.is_auto_approved("git status"));
        // Multi-word and single-word entries.
        run_with_confirmations(&mut fx, "/allow add ls -la", &["y"; 8]);
        assert!(fx.cfg.is_auto_approved("ls -la"));
        // Reload from disk to prove persistence via save_config_to.
        let reloaded =
            crate::config::load_config_from(fx.dir.path());
        assert!(reloaded.is_auto_approved("git status"));
        assert!(reloaded.is_auto_approved("ls -la"));
        // Remove an entry.
        run(&mut fx, "/allow rm git status");
        assert!(!fx.cfg.is_auto_approved("git status"));
        assert!(fx.cfg.is_auto_approved("ls -la"));
        // Removing a missing entry is graceful.
        run(&mut fx, "/allow rm nonexistent cmd");
        // Clear wipes the rest.
        run(&mut fx, "/allow clear");
        assert!(fx.cfg.auto_approve_cmds.is_empty());
        let reloaded =
            crate::config::load_config_from(fx.dir.path());
        assert!(reloaded.auto_approve_cmds.is_empty());
        // Unknown subcommand and usage are graceful.
        run(&mut fx, "/allow bogus");
        run(&mut fx, "/allow add");
    }

    #[test]
    fn allow_add_refuses_unsafe_commands() {
        let mut fx = fixture();
        let unsafe_cmd = "rm -rf /";
        // SafetyChecker must flag it, and /allow add must refuse to persist it.
        assert!(fx.safety.check(unsafe_cmd).is_some(), "fixture expects safety rule");
        let out = run_with_confirmations(
            &mut fx,
            &format!("/allow add {}", unsafe_cmd),
            &["n"; 8],
        );
        assert!(!out.quit);
        assert!(!fx.cfg.is_auto_approved(unsafe_cmd));
        let reloaded =
            crate::config::load_config_from(fx.dir.path());
        assert!(!reloaded.is_auto_approved(unsafe_cmd));
    }

    #[test]
    fn argument_parsing_handles_spaces_and_flags() {
        let mut fx = fixture();
        // Multi-space arguments are collapsed by split_whitespace.
        let out = run(&mut fx, "/config    set    llm_model    test-model");
        assert!(!out.quit);
        assert_eq!(fx.cfg.model, "test-model");
        // Unknown key inside `set` is rejected gracefully (config unchanged).
        run(&mut fx, "/config set bogus_key value");
        assert_eq!(fx.cfg.model, "test-model");
        // /history tolerates flags, junk terms, and missing flag values.
        let out = run(&mut fx, "/history   --failed   foo   bar   --since");
        assert!(!out.quit);
        // Duration parsing used by --since.
        assert_eq!(parse_duration_secs("10"), Some(10));
        assert_eq!(parse_duration_secs("2h"), Some(7_200));
        assert_eq!(parse_duration_secs("1d"), Some(86_400));
        assert_eq!(parse_duration_secs("bogus"), None);
    }

    /// Minimal local SSE endpoint that captures the JSON request body.
    fn mock_ai_server() -> (
        String,
        std::sync::mpsc::Receiver<String>,
        std::thread::JoinHandle<()>,
    ) {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock AI server");
        let addr = listener.local_addr().expect("local addr");
        let (tx, rx) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                loop {
                    match stream.read(&mut tmp) {
                        Ok(0) => break,
                        Ok(n) => {
                            buf.extend_from_slice(&tmp[..n]);
                            let Some(head_end) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                            else {
                                continue;
                            };
                            let headers = String::from_utf8_lossy(&buf[..head_end]).to_string();
                            let len = headers
                                .lines()
                                .find_map(|line| {
                                    let (key, value) = line.split_once(':')?;
                                    key.eq_ignore_ascii_case("content-length")
                                        .then(|| value.trim().parse::<usize>().ok())
                                        .flatten()
                                })
                                .unwrap_or(0);
                            if buf.len() >= head_end + 4 + len {
                                let body = String::from_utf8_lossy(
                                    &buf[head_end + 4..head_end + 4 + len],
                                )
                                .to_string();
                                let _ = tx.send(body);
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                let response = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: [DONE]\r\n\r\n";
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        (format!("http://{}", addr), rx, handle)
    }

    #[test]
    fn fix_gate_redacts_captured_output_before_ai_prompt() {
        let mut fx = fixture();
        let secret = "sk-abcdefghijklmnopqrstuvwx";
        let marker = fx.dir.path().join("fix-marker");
        // Split the secret literal so the recorded command itself cannot leak it.
        let cmd = format!(
            "printf 'sk-%s' 'abcdefghijklmnopqrstuvwx'; printf ok > {}; exit 1",
            marker.display()
        );
        let cwd = fx.dir.path().display().to_string();
        fx.db.record_command(&cmd, &cwd, 1, 1).expect("record failure");

        fx.cfg.endpoint = Some("http://127.0.0.1:1/v1".into());
        let _ = run_with_confirmations(&mut fx, "/fix", &["n"; 8]);
        assert!(
            !marker.exists(),
            "declined /fix must not re-run the failed command"
        );

        let (endpoint, rx, server) = mock_ai_server();
        fx.cfg.endpoint = Some(endpoint);
        let _ = run_with_confirmations(&mut fx, "/fix", &["y"; 8]);
        assert!(marker.exists(), "approved /fix re-ran the command");
        let body = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("AI request body");
        assert!(
            !body.contains(secret),
            "captured secret leaked into AI prompt: {}",
            body
        );
        assert!(
            body.contains("[REDACTED]"),
            "expected redacted captured output in AI prompt"
        );
        server.join().expect("mock AI server thread");
    }

    #[test]
    fn app_context_state_mutations_and_clear_preserves_session_log() {
        let mut fx = fixture();
        fx.session_log.push("echo session-line".to_string());
        fx.ai_turns
            .push(("question".to_string(), "answer".to_string()));
        fx.last_ai_answer = Some("last answer".to_string());

        let out = run(&mut fx, "/config set llm_model ctx-model");
        assert!(!out.quit);
        assert_eq!(fx.cfg.model, "ctx-model");

        let out = run(&mut fx, "/theme nord");
        assert!(!out.quit);
        assert_eq!(fx.cfg.theme, "nord");

        let out = run(&mut fx, "/clear");
        assert!(!out.quit);
        assert!(fx.ai_turns.is_empty(), "/clear must clear ai_turns");
        assert_eq!(
            fx.session_log,
            vec!["echo session-line".to_string()],
            "/clear must preserve session_log"
        );
        assert_eq!(fx.last_ai_answer.as_deref(), Some("last answer"));
    }

    #[test]
    fn app_context_allow_add_honors_confirmation_answers() {
        let mut fx = fixture();
        let declined = run_with_confirmations(&mut fx, "/allow add git status", &["n"; 8]);
        assert!(!declined.quit);
        assert!(!fx.cfg.is_auto_approved("git status"));

        let approved = run_with_confirmations(&mut fx, "/allow add git status", &["y"; 8]);
        assert!(!approved.quit);
        assert!(fx.cfg.is_auto_approved("git status"));
        let reloaded = crate::config::load_config_from(fx.dir.path());
        assert!(reloaded.is_auto_approved("git status"));
    }

    #[test]
    fn app_context_export_history_quit_and_benign_rerun() {
        let mut fx = fixture();
        fx.session_log
            .push("echo exported-session-line".to_string());
        let export_path = fx.dir.path().join("session-export.md");
        let out = run(&mut fx, &format!("/export {}", export_path.display()));
        assert!(!out.quit);
        let content = fs::read_to_string(&export_path).expect("exported session log");
        assert!(content.contains("# Lens Session Export"));
        assert!(content.contains("echo exported-session-line"));

        let cwd = fx.dir.path().display().to_string();
        let id = fx
            .db
            .record_command("printf lens-rerun-ok", &cwd, 0, 1)
            .expect("record benign command");
        let out = run(&mut fx, "/history");
        assert!(!out.quit);
        assert_eq!(out.exit_code, None);

        let out = run_with_confirmations(&mut fx, &format!("/rerun {}", id), &["y"; 8]);
        assert!(!out.quit);
        assert_eq!(out.exit_code, Some(0), "benign /rerun must succeed");
        assert_eq!(
            fx.db.stats().expect("stats").total,
            2,
            "/rerun must record the executed command"
        );

        let out = run(&mut fx, "/q");
        assert!(out.quit);
    }

    #[test]
    fn shim_matches_context_handler_for_representative_commands() {
        for command in [
            "/config set llm_model test-model",
            "/theme nord",
            "/clear",
            "/q",
        ] {
            let mut fx_shim = fixture();
            let mut fx_ctx = fixture();

            let initial_log = vec!["echo hello".to_string()];
            let initial_turns = vec![("question".to_string(), "answer".to_string())];
            let initial_answer = Some("last answer".to_string());
            for fx in [&mut fx_shim, &mut fx_ctx] {
                fx.session_log = initial_log.clone();
                fx.ai_turns = initial_turns.clone();
                fx.last_ai_answer = initial_answer.clone();
            }

            let shim_outcome = handle_slash(
                command,
                fx_shim.dir.path(),
                &fx_shim.db,
                &mut fx_shim.cfg,
                fx_shim.dir.path(),
                &fx_shim.rt,
                &fx_shim.safety,
                &mut fx_shim.tasks,
                &mut fx_shim.session_log,
                &mut fx_shim.ai_turns,
                &fx_shim.env_vars,
                &mut fx_shim.last_ai_answer,
            );

            let ctx_outcome = run(&mut fx_ctx, command);

            assert_eq!(shim_outcome, ctx_outcome, "outcome drift for {}", command);
            assert_eq!(fx_shim.cfg, fx_ctx.cfg, "config drift for {}", command);
            assert_eq!(
                fx_shim.session_log, fx_ctx.session_log,
                "session_log drift for {}",
                command
            );
            assert_eq!(
                fx_shim.ai_turns, fx_ctx.ai_turns,
                "ai_turns drift for {}",
                command
            );
            assert_eq!(
                fx_shim.last_ai_answer, fx_ctx.last_ai_answer,
                "last_ai_answer drift for {}",
                command
            );
            assert_eq!(
                fs::read_to_string(fx_shim.dir.path().join("config.json")).ok(),
                fs::read_to_string(fx_ctx.dir.path().join("config.json")).ok(),
                "persisted config drift for {}",
                command
            );
        }
    }
}
