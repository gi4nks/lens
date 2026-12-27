use crate::ai::{stream_chat, CancellationToken, STREAM_TOTAL_TIMEOUT};
use crate::commands::{handle_slash_with_context, AppContext};
use crate::config::{lens_home_dir, save_config_to, LensConfig};
use crate::db::LensDb;
use crate::fastpath::{match_fast_path, FastPath};
use crate::helper::LensHelper;
use crate::markdown::AnsiMarkdownRenderer;
use crate::policy::{enforce_policy, ApprovalMode, PolicyDecision, PolicyRequest};
use crate::safety::{confirm_stdin, redact_secrets, SafetyChecker};
use crate::sapiens::format_canonical_facts_prompt;
use crate::shell::{capture_shell_with_env, execute_shell_with_env_and_theme, resolve_cd};
use crate::tasks::TaskManager;
use crate::theme::Theme;
use crate::tools::{
    build_cwd_context_with_docs, extract_mentioned_files_context, git_prompt_status,
};
use crate::ui::{build_prompt, print_banner};
use owo_colors::OwoColorize;
use rustyline::error::ReadlineError;
use rustyline::history::DefaultHistory;
use rustyline::Editor;
use std::collections::HashMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;
use tokio::runtime::Runtime;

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

pub fn split_ai_pipe(line: &str) -> Option<(&str, &str)> {
    let (left, right) = line.split_once("| ?")?;
    let cmd = left.trim();
    let q = right.trim();
    if cmd.is_empty() || q.is_empty() {
        return None;
    }
    Some((cmd, q))
}

pub fn handle_env_builtin(line: &str, env_vars: &mut HashMap<String, String>) -> Option<i32> {
    if line == "export" {
        let mut keys: Vec<_> = env_vars.keys().collect();
        keys.sort();
        for k in keys {
            println!("export {}={}", k, env_vars[k]);
        }
        return Some(0);
    }
    if let Some(rest) = line.strip_prefix("export ").map(str::trim) {
        if let Some((k, v)) = rest.split_once('=') {
            let key = k.trim();
            let val = v.trim().trim_matches('"').trim_matches('\'');
            if !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                env_vars.insert(key.to_string(), val.to_string());
                return Some(0);
            }
        }
    }
    if let Some(rest) = line.strip_prefix("unset ").map(str::trim) {
        for key in rest.split_whitespace() {
            env_vars.remove(key);
        }
        return Some(0);
    }
    None
}

/// Split `pending` into (emittable, held_back) so that a trailing fragment
/// which could still become an `<action ...>` tag is never printed.
///
/// Holds back the tail starting at the last `<` when it is a proper prefix of
/// `<action` or an incomplete opening tag without a closing `</action>`.
fn split_action_holdback(pending: &str) -> (&str, &str) {
    let Some(pos) = pending.rfind('<') else {
        return (pending, "");
    };
    let tail = &pending[pos..];
    if "<action".starts_with(tail) || (tail.starts_with("<action") && !tail.contains("</action>"))
    {
        (&pending[..pos], tail)
    } else {
        (pending, "")
    }
}

pub fn run_ai_stream(
    rt: &Runtime,
    cfg: &LensConfig,
    system_prompt: &str,
    user_prompt: &str,
) -> Option<String> {
    let mut stdout = io::stdout();
    let mut renderer = AnsiMarkdownRenderer::with_theme(Theme::resolve(&cfg.theme));
    let mut pending = String::new();
    let (cancel_tx, cancel) = CancellationToken::pair();
    let res = rt.block_on(async {
        tokio::select! {
            biased;
            _ = tokio::signal::ctrl_c() => {
                let _ = cancel_tx.send(true);
                None
            }
            r = stream_chat(
                cfg,
                system_prompt,
                user_prompt,
                |chunk| {
                    pending.push_str(&renderer.push_chunk(chunk));
                    // Drop fully-arrived <action> tags so they are never printed.
                    let cleaned = crate::action::strip_action(&pending);
                    if cleaned.len() != pending.len() {
                        pending = cleaned;
                    }
                    let (emit, hold) = split_action_holdback(&pending);
                    if !emit.is_empty() {
                        print!("{}", emit);
                        let _ = stdout.flush();
                    }
                    pending = hold.to_string();
                },
                cancel,
                STREAM_TOTAL_TIMEOUT,
            ) => Some(r),
        }
    });
    pending.push_str(&renderer.finish());
    if !pending.is_empty() {
        println!("{}", pending);
    } else {
        println!();
    }
    match res {
        Some(Ok(text)) => Some(text),
        Some(Err(e)) => {
            eprintln!("{} {}", "AI error:".red().bold(), e);
            None
        }
        None => {
            println!("{}", "[interrupted]".yellow().dimmed());
            None
        }
    }
}

fn build_gpt_prompt(
    ai_turns: &[(String, String)],
    query: &str,
    piped_input: Option<&str>,
) -> String {
    let mut prompt = String::new();
    if !ai_turns.is_empty() {
        prompt.push_str("Previous conversation in this session:\n");
        for (q, a) in ai_turns {
            let short_a: String = a.chars().take(600).collect();
            prompt.push_str(&format!("User: {}\nAssistant: {}\n\n", q, short_a));
        }
    }
    if let Some(piped) = piped_input {
        let truncated: String = piped.chars().take(8000).collect();
        prompt.push_str(&format!(
            "Piped command output:\n```\n{}\n```\n\n",
            truncated
        ));
    }
    prompt.push_str(&format!("Current question: {}", query));
    prompt
}

/// Build the system prompt for ask-mode (`?`) queries.
///
/// Pure function: no I/O, no runtime access. Grounds the model on observed
/// files, piped output, and verified Sapiens canonical facts, and requires a
/// single structured action tag when a follow-up action is needed.
pub fn build_ask_system_prompt(os: &str, cwd_ctx: &str, file_ctx: &str, sapiens_facts: &str) -> String {
    format!(
        "You are Lens, a concise terminal assistant. OS: {os}. {cwd_ctx}\n{file_ctx}\n{sapiens_facts}\n\
Rules: Answer ONLY from observed files, piped output, verified Sapiens canonical facts, and context above. \
Never guess or invent personal facts or contents of files not shown.\n\
Never write defensive explanations about missing piped output, unavailable tools, or tool-execution limits. \
Never apologize for what you cannot run; instead propose the concrete action the user should take.\n\
If a follow-up action is needed, respond with at most ONE short sentence followed by exactly ONE structured tag:\n\
- <action type=\"cmd\">single shell command</action> for deterministic shell commands (e.g. git pull, cargo check, ls).\n\
- <action type=\"goal\">task description</action> for short single-file inspections or fixes via lens /goal.\n\
- <action type=\"flow\">goal description</action> for multi-step, branch-isolated, test-gated coding tasks via flow.\n\
- <action type=\"flow_analyze\">analysis topic</action> for read-only architectural or repo analysis via flow analyze.\n\
Never emit more than one tag, and never invent a tag type outside these four.\n\
Examples:\n\
User: fai git pull da github\n\
Assistant: <action type=\"cmd\">git pull</action>\n\
User: run the tests\n\
Assistant: <action type=\"flow\">run the test suite and fix failures</action>\n\
User: what does this repo do?\n\
Assistant: <action type=\"flow_analyze\">summarize the repository architecture</action>"
    )
}

#[allow(clippy::too_many_arguments)]
pub fn handle_gpt(
    rt: &Runtime,
    cfg: &LensConfig,
    db: &LensDb,
    cwd: &Path,
    query: &str,
    piped_input: Option<&str>,
    session_log: &mut Vec<String>,
    ai_turns: &mut Vec<(String, String)>,
    last_ai_answer: &mut Option<String>,
) -> Option<crate::action::Action> {
    println!("{} {}", "✦".cyan().bold(), query.bold());
    // Ground on the canonical workspace cwd so symlinked roots cannot resolve
    // context helpers outside the observed directory.
    let grounded_cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    let cwd_ctx = build_cwd_context_with_docs(&grounded_cwd, ai_turns.is_empty());
    let file_ctx = extract_mentioned_files_context(&grounded_cwd, query);
    let sapiens_facts = format_canonical_facts_prompt(cfg, rt);
    let sys = build_ask_system_prompt(
        std::env::consts::OS,
        &cwd_ctx,
        &file_ctx,
        &sapiens_facts,
    );
    let full_prompt = build_gpt_prompt(ai_turns, query, piped_input);
    let started = Instant::now();
    let mut ok = false;
    let action = match run_ai_stream(rt, cfg, &sys, &full_prompt) {
        Some(ans) => {
            ok = true;
            let action = crate::action::parse_action(&ans);
            let clean = crate::action::strip_action(&ans);
            session_log.push(format!("## ? {}\n\n{}\n", query, clean));
            *last_ai_answer = Some(clean.clone());
            ai_turns.push((query.to_string(), clean));
            if ai_turns.len() > 5 {
                ai_turns.remove(0);
            }
            action
        }
        None => None,
    };
    let duration_ms = started.elapsed().as_millis() as i64;
    let exit_code = if ok { 0 } else { 1 };
    let stored = redact_secrets(&format!("? {}", query));
    if let Ok(cmd_id) =
        db.record_command(&stored, &cwd.display().to_string(), exit_code, duration_ms)
    {
        if cfg.show_cmd_id {
            println!("{}", format!("[#{} · {}ms]", cmd_id, duration_ms).dimmed());
        }
    }
    let _ = db.prune(cfg.history_max);
    action
}

/// Build the mandatory interactive policy gate request for a shell command.
fn bash_policy_request<'a>(
    command: &'a str,
    cwd: &'a Path,
    safety: &'a SafetyChecker,
    confirm_prompt: Option<String>,
    choice_confirm: bool,
    auto_approved: bool,
) -> PolicyRequest<'a> {
    PolicyRequest {
        tool: "Bash",
        command: Some(command),
        path: None,
        cwd,
        safety,
        approval_mode: ApprovalMode::Interactive,
        confirm_prompt,
        choice_confirm,
        auto_approved,
        harriet_binary: None,
    }
}

/// Prompt shown to the user before executing an assistant-proposed command.
/// `a`/`always` permanently auto-approves the exact command (unless it was
/// flagged by Harriet or the safety checker).
pub fn cmd_action_prompt(cmd: &str) -> String {
    format!("[lens] Run `{}`? [y/N/a]: ", cmd)
}

/// Execute a `Cmd` action proposed by the assistant through the mandatory
/// policy gate (Harriet -> `SafetyChecker` -> interactive `y/N/a` confirmation),
/// then shell execution with redacted history recording. Exact-match
/// `a`/`always` auto-approval is only honoured and persisted when unflagged.
#[allow(clippy::too_many_arguments)]
fn run_cmd_action(
    action: &crate::action::Action,
    cwd: &Path,
    last_exit: &mut i32,
    db: &LensDb,
    cfg: &mut LensConfig,
    home: &Path,
    safety: &SafetyChecker,
    env_vars: &HashMap<String, String>,
) {
    let cmd = &action.payload;
    let decision = enforce_policy(&bash_policy_request(
        cmd,
        cwd,
        safety,
        Some(cmd_action_prompt(cmd)),
        true,
        cfg.is_auto_approved(cmd),
    ));
    match decision {
        PolicyDecision::Allow => {
            if cfg.is_auto_approved(cmd) {
                println!("{}", "[lens] Auto-approved".dimmed());
            }
        }
        PolicyDecision::Approved { always } => {
            if always {
                if let Err(e) = cfg.add_auto_approved(cmd) {
                    eprintln!("{}", e.red());
                } else if let Err(e) = save_config_to(home, cfg) {
                    eprintln!("{}", e.red());
                }
            }
        }
        PolicyDecision::Deny(reason) => {
            let note = if reason == "Declined by user." {
                "Action cancelled."
            } else {
                "Command cancelled."
            };
            println!("{}", note.dimmed());
            *last_exit = 1;
            return;
        }
    }
    let theme = Theme::resolve(&cfg.theme);
    let res = execute_shell_with_env_and_theme(cmd, cwd, &cfg.default_shell, env_vars, &theme);
    *last_exit = res.exit_code;
    let safe_cmd = redact_secrets(cmd);
    if let Ok(cmd_id) = db.record_command(
        &safe_cmd,
        &cwd.display().to_string(),
        res.exit_code,
        res.duration_ms,
    ) {
        if cfg.show_cmd_id {
            println!(
                "{}",
                format!("[#{} · {}ms]", cmd_id, res.duration_ms).dimmed()
            );
        }
    }
    let _ = db.prune(cfg.history_max);
}

/// Prompt shown to the user before starting an assistant-proposed `/goal` run.
pub fn goal_action_prompt() -> String {
    "[lens] Start /goal? [y/N]: ".to_string()
}

/// Execute a `Goal` action proposed by the assistant: confirm via
/// `[lens] Start /goal? [y/N]: ` then delegate to the existing `/goal` loop.
fn run_goal_action(
    action: &crate::action::Action,
    rt: &Runtime,
    cfg: &LensConfig,
    cwd: &Path,
    safety: &SafetyChecker,
) {
    if !confirm_stdin(&goal_action_prompt()) {
        println!("{}", "Goal cancelled.".dimmed());
        return;
    }
    crate::goal::run_goal(rt, cfg, &action.payload, cwd, safety);
}

/// Prompt shown before launching an assistant-proposed `flow` run in the
/// background (mirrors the `/bg` flow).
pub fn flow_action_prompt() -> String {
    "[lens] Start flow in background (/bg)? [y/N]: ".to_string()
}

/// Prompt shown before launching an assistant-proposed `flow analyze` run.
pub fn flow_analyze_action_prompt() -> String {
    "[lens] Run flow analyze? [y/N]: ".to_string()
}

/// Prompt shown before launching the `flow loop` fast path in the background
/// (mirrors the `/bg` flow).
pub fn flow_loop_action_prompt() -> String {
    "[lens] Start flow loop in background (/bg)? [y/N]: ".to_string()
}

/// Policy-gate + confirm a background command through the mandatory gate,
/// then spawn it via `tasks`. Mirrors the `/bg` handler in `src/commands.rs`.
fn spawn_bg_action(
    prompt: &str,
    cancel_note: &str,
    command: &str,
    cwd: &Path,
    cfg: &LensConfig,
    safety: &SafetyChecker,
    tasks: &mut TaskManager,
) {
    let decision = enforce_policy(&bash_policy_request(
        command,
        cwd,
        safety,
        Some(prompt.to_string()),
        false,
        false,
    ));
    if let PolicyDecision::Deny(reason) = decision {
        let note = if reason == "Declined by user." {
            cancel_note
        } else {
            "Command cancelled."
        };
        println!("{}", note.dimmed());
        return;
    }
    match tasks.spawn(command, cwd, &cfg.default_shell) {
        Ok(id) => println!("Started background task #{}: {}", id, command.cyan()),
        Err(e) => eprintln!("{}", e.red()),
    }
}

/// Execute a `Flow` action proposed by the assistant: confirm then launch
/// `flow "<payload>"` as a background task.
fn run_flow_action(
    action: &crate::action::Action,
    cwd: &Path,
    cfg: &LensConfig,
    safety: &SafetyChecker,
    tasks: &mut TaskManager,
) {
    let command = format!("flow \"{}\"", action.payload);
    spawn_bg_action(
        &flow_action_prompt(),
        "Flow cancelled.",
        &command,
        cwd,
        cfg,
        safety,
        tasks,
    );
}

/// Execute a `FlowAnalyze` action proposed by the assistant: confirm then
/// launch `flow analyze "<payload>"` as a background task.
fn run_flow_analyze_action(
    action: &crate::action::Action,
    cwd: &Path,
    cfg: &LensConfig,
    safety: &SafetyChecker,
    tasks: &mut TaskManager,
) {
    let command = format!("flow analyze \"{}\"", action.payload);
    spawn_bg_action(
        &flow_analyze_action_prompt(),
        "Flow analyze cancelled.",
        &command,
        cwd,
        cfg,
        safety,
        tasks,
    );
}

/// If the assistant proposed a `Cmd`, `Goal`, `Flow`, or `FlowAnalyze`
/// action, run it through the gated confirmation flow. Returns `true` when
/// the action was handled.
#[allow(clippy::too_many_arguments)]
fn maybe_run_cmd_action(
    action: Option<crate::action::Action>,
    rt: &Runtime,
    cwd: &Path,
    last_exit: &mut i32,
    db: &LensDb,
    cfg: &mut LensConfig,
    home: &Path,
    safety: &SafetyChecker,
    env_vars: &HashMap<String, String>,
    tasks: &mut TaskManager,
) -> bool {
    match action {
        Some(a) if a.kind == crate::action::ActionKind::Cmd => {
            run_cmd_action(&a, cwd, last_exit, db, cfg, home, safety, env_vars);
            true
        }
        Some(a) if a.kind == crate::action::ActionKind::Goal => {
            run_goal_action(&a, rt, cfg, cwd, safety);
            true
        }
        Some(a) if a.kind == crate::action::ActionKind::Flow => {
            run_flow_action(&a, cwd, cfg, safety, tasks);
            true
        }
        Some(a) if a.kind == crate::action::ActionKind::FlowAnalyze => {
            run_flow_analyze_action(&a, cwd, cfg, safety, tasks);
            true
        }
        Some(_) => false,
        None => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn dispatch_line(
    line: &str,
    cwd: &mut PathBuf,
    prev_dir: &mut Option<PathBuf>,
    last_exit: &mut i32,
    db: &LensDb,
    cfg: &mut LensConfig,
    home: &Path,
    rt: &Runtime,
    safety: &SafetyChecker,
    tasks: &mut TaskManager,
    session_log: &mut Vec<String>,
    ai_turns: &mut Vec<(String, String)>,
    env_vars: &mut HashMap<String, String>,
    last_ai_answer: &mut Option<String>,
) -> bool {
    if line == "exit" || line == "quit" {
        return true;
    }

    if line == "cd" || line.starts_with("cd ") {
        let target = line
            .strip_prefix("cd")
            .map(str::trim)
            .filter(|s| !s.is_empty());
        match resolve_cd(target, cwd, prev_dir.as_deref()) {
            Ok(new_dir) => {
                *prev_dir = Some(cwd.clone());
                *cwd = new_dir;
                let _ = std::env::set_current_dir(&*cwd);
                *last_exit = 0;
            }
            Err(e) => {
                eprintln!("{}", e.red());
                *last_exit = 1;
            }
        }
        return false;
    }

    if let Some(code) = handle_env_builtin(line, env_vars) {
        *last_exit = code;
        return false;
    }

    if let Some((cmd, query)) = split_ai_pipe(line) {
        let expanded = expand_alias(cmd, cfg);
        if let PolicyDecision::Deny(_) = enforce_policy(&bash_policy_request(
            &expanded, cwd, safety, None, false, false,
        )) {
            println!("{}", "Command cancelled.".dimmed());
            *last_exit = 1;
            return false;
        }
        let (code, output) = capture_shell_with_env(&expanded, cwd, &cfg.default_shell, env_vars);
        *last_exit = code;
        let action = handle_gpt(
            rt,
            cfg,
            db,
            cwd,
            query,
            Some(&output),
            session_log,
            ai_turns,
            last_ai_answer,
        );
        maybe_run_cmd_action(
            action,
            rt,
            cwd,
            last_exit,
            db,
            cfg,
            home,
            safety,
            env_vars,
            tasks,
        );
        return false;
    }

    if let Some(q) = line
        .strip_prefix('?')
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        // Deterministic fast paths skip the LLM entirely:
        // - `Cmd`: imperative shell commands go straight through the gated
        //   confirmation flow.
        // - `FlowLoop`: resume/continue queries with an open PLAN.md suggest
        //   `flow loop` via the background-task confirmation prompt.
        if let Some(fp) = match_fast_path(q, cwd) {
            println!("{} {}", "✦".cyan().bold(), q.bold());
            match fp {
                FastPath::Cmd(cmd) => {
                    // Show the exact extracted command (F-25) before the
                    // policy/confirmation gate so preposition stripping or
                    // case/punctuation preservation is visible to the user.
                    println!(
                        "{} {}",
                        "[lens] Command:".cyan().bold(),
                        redact_secrets(&cmd).bold()
                    );
                    let action = crate::action::Action {
                        kind: crate::action::ActionKind::Cmd,
                        payload: cmd,
                    };
                    if !maybe_run_cmd_action(
                        Some(action),
                        rt,
                        cwd,
                        last_exit,
                        db,
                        cfg,
                        home,
                        safety,
                        env_vars,
                        tasks,
                    ) {
                        *last_exit = 0;
                    }
                }
                FastPath::FlowLoop => {
                    spawn_bg_action(
                        &flow_loop_action_prompt(),
                        "Flow loop cancelled.",
                        "flow loop",
                        cwd,
                        cfg,
                        safety,
                        tasks,
                    );
                    *last_exit = 0;
                }
            }
            return false;
        }
        let action = handle_gpt(
            rt,
            cfg,
            db,
            cwd,
            q,
            None,
            session_log,
            ai_turns,
            last_ai_answer,
        );
        if !maybe_run_cmd_action(
            action,
            rt,
            cwd,
            last_exit,
            db,
            cfg,
            home,
            safety,
            env_vars,
            tasks,
        ) {
            *last_exit = 0;
        }
        return false;
    }

    if line == "!!" {
        match db.recent(1) {
            Ok(entries) if !entries.is_empty() => {
                let rerun_cmd = format!("/rerun {}", entries[0].id);
                let out = handle_slash_with_context(
                    &mut AppContext {
                        cwd: cwd.as_path(),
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
                    },
                    &rerun_cmd,
                );
                if let Some(code) = out.exit_code {
                    *last_exit = code;
                }
            }
            Ok(_) => println!("No commands recorded yet."),
            Err(e) => eprintln!("DB error: {}", e),
        }
        return false;
    }

    if let Some(id_str) = line
        .strip_prefix('!')
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
    {
        let rerun_cmd = format!("/rerun {}", id_str);
        let out = handle_slash_with_context(
            &mut AppContext {
                cwd: cwd.as_path(),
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
            },
            &rerun_cmd,
        );
        if let Some(code) = out.exit_code {
            *last_exit = code;
        }
        return false;
    }

    if line.starts_with('/') {
        let out = handle_slash_with_context(
            &mut AppContext {
                cwd: cwd.as_path(),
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
            },
            line,
        );
        *last_exit = out.exit_code.unwrap_or(0);
        if let Some(edited) = out.edited_line {
            return dispatch_line(
                &edited,
                cwd,
                prev_dir,
                last_exit,
                db,
                cfg,
                home,
                rt,
                safety,
                tasks,
                session_log,
                ai_turns,
                env_vars,
                last_ai_answer,
            );
        }
        return out.quit;
    }

    if cfg.nl_auto && !is_likely_shell_command(line, cfg) {
        let action = handle_gpt(
            rt,
            cfg,
            db,
            cwd,
            line,
            None,
            session_log,
            ai_turns,
            last_ai_answer,
        );
        if !maybe_run_cmd_action(
            action,
            rt,
            cwd,
            last_exit,
            db,
            cfg,
            home,
            safety,
            env_vars,
            tasks,
        ) {
            *last_exit = 0;
        }
        return false;
    }

    let expanded = expand_alias(line, cfg);
    if let PolicyDecision::Deny(_) = enforce_policy(&bash_policy_request(
        &expanded, cwd, safety, None, false, false,
    )) {
        println!("{}", "Command cancelled.".dimmed());
        *last_exit = 1;
        return false;
    }

    let theme = Theme::resolve(&cfg.theme);
    let res =
        execute_shell_with_env_and_theme(&expanded, cwd, &cfg.default_shell, env_vars, &theme);
    *last_exit = res.exit_code;
    let safe_cmd = redact_secrets(&expanded);
    if let Ok(cmd_id) = db.record_command(
        &safe_cmd,
        &cwd.display().to_string(),
        res.exit_code,
        res.duration_ms,
    ) {
        if cfg.show_cmd_id {
            println!(
                "{}",
                format!("[#{} · {}ms]", cmd_id, res.duration_ms).dimmed()
            );
        }
    }
    let _ = db.prune(cfg.history_max);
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
    let mut env_vars: HashMap<String, String> = HashMap::new();
    let mut last_ai_answer: Option<String> = None;

    // Explicitly ask terminal emulators (e.g. Rex) not to translate scroll wheel into Up/Down arrows.
    print!("\x1b[?1007l");
    let _ = io::stdout().flush();
    print_banner(&cfg);

    loop {
        let branch = git_prompt_status(&cwd);
        let running_tasks = tasks.running_count();
        let theme = Theme::resolve(&cfg.theme);
        let prompt = build_prompt(
            &cwd,
            branch.as_deref(),
            running_tasks,
            last_exit,
            cfg.nl_auto,
            &theme,
        );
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

                if dispatch_line(
                    line,
                    &mut cwd,
                    &mut prev_dir,
                    &mut last_exit,
                    &db,
                    &mut cfg,
                    &home,
                    &rt,
                    &safety,
                    &mut tasks,
                    &mut session_log,
                    &mut ai_turns,
                    &mut env_vars,
                    &mut last_ai_answer,
                ) {
                    break;
                }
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

    if rl_history_path.exists() {
        let _ = rl.append_history(&rl_history_path);
    } else {
        let _ = rl.save_history(&rl_history_path);
    }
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
    std::env::split_paths(&path_var).any(|dir| dir.join(cmd).is_file())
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
    fn ask_system_prompt_contains_grounding_and_tags() {
        let prompt = build_ask_system_prompt("linux", "cwd ctx", "file ctx", "facts");
        assert!(prompt.contains("linux"));
        assert!(prompt.contains("cwd ctx"));
        assert!(prompt.contains("file ctx"));
        assert!(prompt.contains("facts"));
        assert!(prompt.contains("Never write defensive explanations"));
        for tag in ["cmd", "goal", "flow", "flow_analyze"] {
            assert!(prompt.contains(&format!("<action type=\"{tag}\">")));
        }
        assert!(prompt.contains("fai git pull da github"));
        assert!(prompt.contains("<action type=\"cmd\">git pull</action>"));
        assert!(prompt.contains("<action type=\"flow\">run the test suite and fix failures</action>"));
    }

    #[test]
    fn ask_system_prompt_enforces_one_sentence_one_tag_rule() {
        let prompt = build_ask_system_prompt("linux", "cwd ctx", "file ctx", "facts");
        assert!(prompt.contains("at most ONE short sentence followed by exactly ONE structured tag"));
        assert!(prompt.contains("Never emit more than one tag"));
        assert!(prompt.contains("never invent a tag type outside these four"));
    }

    #[test]
    fn ask_system_prompt_action_tags_are_well_formed() {
        let prompt = build_ask_system_prompt("linux", "cwd ctx", "file ctx", "facts");
        let allowed = ["cmd", "goal", "flow", "flow_analyze"];
        let mut rest = prompt.as_str();
        let mut checked = 0;
        while let Some(start) = rest.find("<action") {
            let after = &rest[start..];
            let open_end = after
                .find('>')
                .expect("opening <action tag must be closed with '>'");
            let open_tag = &after[..=open_end];
            let type_attr = open_tag
                .split("type=\"")
                .nth(1)
                .and_then(|s| s.split('"').next())
                .unwrap_or_else(|| panic!("action tag missing type attribute: {open_tag}"));
            assert!(
                allowed.contains(&type_attr),
                "action tag uses disallowed type: {type_attr}"
            );
            let close_tag = "</action>";
            let content_start = start + open_end + 1;
            let content = &rest[content_start..];
            let Some(close) = content.find(close_tag) else {
                panic!("action tag not properly closed: {open_tag}");
            };
            let inner = &content[..close];
            assert!(!inner.is_empty(), "action tag must have non-empty content");
            assert!(!inner.contains('<'), "action content must not contain tags");
            checked += 1;
            rest = &rest[content_start + close + close_tag.len()..];
        }
        assert!(checked >= 4, "expected at least four action tags in prompt");
    }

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
        assert!(!is_likely_shell_command(
            "cosa contiene questa cartella?",
            &cfg
        ));
        assert!(!is_likely_shell_command(
            "explain why the build failed",
            &cfg
        ));
    }

    #[test]
    fn flow_loop_prompt_matches_bg_style() {
        assert_eq!(
            flow_loop_action_prompt(),
            "[lens] Start flow loop in background (/bg)? [y/N]: "
        );
    }

    #[test]
    fn holdback_defers_potential_action_tag_fragments() {
        assert_eq!(split_action_holdback("hello "), ("hello ", ""));
        assert_eq!(split_action_holdback("hello <"), ("hello ", "<"));
        assert_eq!(split_action_holdback("hello <act"), ("hello ", "<act"));
        assert_eq!(
            split_action_holdback("x <action type=\"cmd\">"),
            ("x ", "<action type=\"cmd\">")
        );
        assert_eq!(split_action_holdback("a <b> c"), ("a <b> c", ""));
        assert_eq!(
            split_action_holdback("done <action type=\"cmd\">ls</action>"),
            ("done <action type=\"cmd\">ls</action>", "")
        );
    }

    #[test]
    fn splits_ai_pipe_and_persists_export_unset() {
        assert_eq!(
            split_ai_pipe("git diff | ? write commit msg"),
            Some(("git diff", "write commit msg"))
        );
        assert_eq!(split_ai_pipe("echo hi | grep hi"), None);

        let mut env = HashMap::new();
        assert_eq!(handle_env_builtin("export FOO=\"bar\"", &mut env), Some(0));
        assert_eq!(env.get("FOO").map(String::as_str), Some("bar"));
        assert_eq!(handle_env_builtin("unset FOO", &mut env), Some(0));
        assert!(!env.contains_key("FOO"));
    }

    #[test]
    fn cmd_action_prompt_formats_command() {
        assert_eq!(
            cmd_action_prompt("git pull"),
            "[lens] Run `git pull`? [y/N/a]: "
        );
    }

    #[test]
    fn cmd_action_prompt_includes_full_command() {
        let cmd = "cargo test --all 2>&1 | tail -5";
        let prompt = cmd_action_prompt(cmd);
        assert!(prompt.starts_with("[lens] Run `"));
        assert!(prompt.contains(cmd));
        assert!(prompt.ends_with("`? [y/N/a]: "));
    }

    #[test]
    fn cmd_action_prompt_renders_single_confirmation() {
        let prompt = cmd_action_prompt("git pull");
        assert_eq!(prompt.matches("[y/N/a]").count(), 1);
    }

    #[test]
    fn goal_action_prompt_is_fixed_confirmation() {
        assert_eq!(goal_action_prompt(), "[lens] Start /goal? [y/N]: ");
    }
}
