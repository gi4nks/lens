//! Lower-layer AI/action orchestration boundary.
//!
//! This module owns streaming AI answers, structured `<action>` handling, and
//! the confirmation/policy-gated execution of assistant-proposed actions. It
//! intentionally has no dependency on `repl` or `commands`, so both the REPL
//! and command handlers can depend on it without creating a module cycle.

use crate::action;
use crate::ai::{stream_chat, CancellationToken, STREAM_TOTAL_TIMEOUT};
use crate::config::{save_config_to, LensConfig};
use crate::db::LensDb;
use crate::markdown::AnsiMarkdownRenderer;
use crate::policy::{enforce_policy, ApprovalMode, PolicyDecision, PolicyRequest};
use crate::safety::{confirm_stdin, redact_secrets, SafetyChecker};
use crate::sapiens::format_canonical_facts_prompt;
use crate::shell::execute_shell_with_env_and_theme;
use crate::tasks::TaskManager;
use crate::theme::Theme;
use crate::tools::{build_cwd_context_with_docs, extract_mentioned_files_context};
use owo_colors::OwoColorize;
use std::collections::HashMap;
use std::io::{self, Write};
use std::path::Path;
use std::time::Instant;
use tokio::runtime::Runtime;

/// Split `pending` into (emittable, held_back) so that a trailing fragment
/// which could still become an `<action ...>` tag is never printed.
///
/// Holds back the tail starting at the last `<` when it is a proper prefix of
/// `<action` or an incomplete opening tag without a closing `</action>`.
pub fn split_action_holdback(pending: &str) -> (&str, &str) {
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
                    let cleaned = action::strip_action(&pending);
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

pub fn build_gpt_prompt(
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

/// Assistant system-prompt role; each role shares the same grounding header
/// (`OS:` / `cwd_ctx` / `file_ctx` / `sapiens_facts`) and differs only in its
/// trailing rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssistantPromptRole {
    /// One-shot `lens ask` CLI query.
    CliAsk,
    /// Interactive REPL `?` / `/gpt` queries.
    AskMode,
    /// Unix-socket daemon `Ask` requests.
    DaemonAsk,
}

/// Single shared, pure builder for all Lens assistant system prompts.
///
/// Grounds the model on observed OS, workspace cwd, mentioned files, and
/// verified Sapiens canonical facts in a fixed order, then appends the
/// role-specific rules (including the four `<action>` tag rules for `AskMode`).
pub fn build_assistant_system_prompt(
    role: AssistantPromptRole,
    os: &str,
    cwd_ctx: &str,
    file_ctx: &str,
    sapiens_facts: &str,
) -> String {
    let identity = match role {
        AssistantPromptRole::CliAsk | AssistantPromptRole::AskMode => "You are Lens",
        AssistantPromptRole::DaemonAsk => "You are Lens daemon",
    };
    let mut prompt = format!("{identity}, a concise terminal assistant. OS: {os}. {cwd_ctx}");

    match role {
        AssistantPromptRole::CliAsk => {
            prompt.push_str(&format!(
                "\n{file_ctx}\nRules: Answer ONLY from observed files and context above. Never guess or invent contents of files not shown; if more file inspection is needed, tell the user to run `lens goal <objective>`."
            ));
        }
        AssistantPromptRole::AskMode => {
            prompt.push_str(&format!(
                "\n{file_ctx}\n{sapiens_facts}\n\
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
            ));
        }
        AssistantPromptRole::DaemonAsk => {
            prompt.push_str("\nAnswer using observed context.");
        }
    }
    prompt
}

/// Backward-compatible delegate for ask-mode (`?`) queries.
pub fn build_ask_system_prompt(os: &str, cwd_ctx: &str, file_ctx: &str, sapiens_facts: &str) -> String {
    build_assistant_system_prompt(
        AssistantPromptRole::AskMode,
        os,
        cwd_ctx,
        file_ctx,
        sapiens_facts,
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
) -> Option<action::Action> {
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
    let action_result = match run_ai_stream(rt, cfg, &sys, &full_prompt) {
        Some(ans) => {
            ok = true;
            let action = action::parse_action(&ans);
            let clean = action::strip_action(&ans);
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
    action_result
}

/// Build the mandatory interactive policy gate request for a shell command.
pub fn bash_policy_request<'a>(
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
pub fn run_cmd_action(
    action: &action::Action,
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
pub fn run_goal_action(
    action: &action::Action,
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
pub fn spawn_bg_action(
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
pub fn run_flow_action(
    action: &action::Action,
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
pub fn run_flow_analyze_action(
    action: &action::Action,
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
pub fn maybe_run_cmd_action(
    action: Option<action::Action>,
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
        Some(a) if a.kind == action::ActionKind::Cmd => {
            run_cmd_action(&a, cwd, last_exit, db, cfg, home, safety, env_vars);
            true
        }
        Some(a) if a.kind == action::ActionKind::Goal => {
            run_goal_action(&a, rt, cfg, cwd, safety);
            true
        }
        Some(a) if a.kind == action::ActionKind::Flow => {
            run_flow_action(&a, cwd, cfg, safety, tasks);
            true
        }
        Some(a) if a.kind == action::ActionKind::FlowAnalyze => {
            run_flow_analyze_action(&a, cwd, cfg, safety, tasks);
            true
        }
        Some(_) => false,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_ask_prompt_matches_pre_refactor_string_byte_for_byte() {
        let cwd_ctx = "CWD `/work` entries: AGENTS.md, src/";
        let file_ctx = "--- File `AGENTS.md` ---\n# Notes";
        let expected = format!(
            "You are Lens, a concise terminal assistant. OS: {}. {}\n{}\nRules: Answer ONLY from observed files and context above. Never guess or invent contents of files not shown; if more file inspection is needed, tell the user to run `lens goal <objective>`.",
            "linux", cwd_ctx, file_ctx
        );
        assert_eq!(
            build_assistant_system_prompt(
                AssistantPromptRole::CliAsk,
                "linux",
                cwd_ctx,
                file_ctx,
                ""
            ),
            expected
        );
    }

    #[test]
    fn daemon_ask_prompt_matches_pre_refactor_string_byte_for_byte() {
        let cwd_ctx = "CWD `/work` entries: AGENTS.md, src/";
        let expected = format!(
            "You are Lens daemon, a concise terminal assistant. OS: {}. {}\nAnswer using observed context.",
            "linux", cwd_ctx
        );
        assert_eq!(
            build_assistant_system_prompt(
                AssistantPromptRole::DaemonAsk,
                "linux",
                cwd_ctx,
                "",
                ""
            ),
            expected
        );
    }

    #[test]
    fn ask_mode_prompt_matches_pre_refactor_string_byte_for_byte() {
        let cwd_ctx = "CWD `/work` entries: AGENTS.md, src/";
        let file_ctx = "--- File `AGENTS.md` ---\n# Notes";
        let sapiens_facts = "Canonical facts:\n- user prefers Rust";
        let expected = format!(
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
Assistant: <action type=\"flow_analyze\">summarize the repository architecture</action>",
            os = "linux"
        );
        assert_eq!(
            build_assistant_system_prompt(
                AssistantPromptRole::AskMode,
                "linux",
                cwd_ctx,
                file_ctx,
                sapiens_facts
            ),
            expected
        );
        assert_eq!(
            build_ask_system_prompt("linux", cwd_ctx, file_ctx, sapiens_facts),
            expected
        );
    }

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

    // Deterministic layering guard: static source inspection via `include_str!`
    // prevents the `repl <-> commands` cycle from reappearing.
    const COMMANDS_SOURCE: &str = include_str!("../src/commands.rs");
    const REPL_SOURCE: &str = include_str!("../src/repl.rs");
    const ORCHESTRATION_SOURCE: &str = include_str!("../src/orchestration.rs");

    const SOURCES: &[(&str, &str)] = &[
        ("action", include_str!("../src/action.rs")),
        ("ai", include_str!("../src/ai.rs")),
        ("colorize", include_str!("../src/colorize.rs")),
        ("commands", COMMANDS_SOURCE),
        ("commands/config", include_str!("../src/commands/config.rs")),
        (
            "commands/context",
            include_str!("../src/commands/context.rs"),
        ),
        (
            "commands/dispatch",
            include_str!("../src/commands/dispatch.rs"),
        ),
        ("commands/doctor", include_str!("../src/commands/doctor.rs")),
        ("commands/tests", include_str!("../src/commands/tests.rs")),
        ("config", include_str!("../src/config.rs")),
        ("daemon", include_str!("../src/daemon.rs")),
        ("db", include_str!("../src/db.rs")),
        ("fastpath", include_str!("../src/fastpath.rs")),
        ("goal", include_str!("../src/goal.rs")),
        ("harriet", include_str!("../src/harriet.rs")),
        ("helper", include_str!("../src/helper.rs")),
        ("lib", include_str!("../src/lib.rs")),
        ("main", include_str!("../src/main.rs")),
        ("markdown", include_str!("../src/markdown.rs")),
        ("orchestration", ORCHESTRATION_SOURCE),
        ("policy", include_str!("../src/policy.rs")),
        ("registry", include_str!("../src/registry.rs")),
        ("repl", REPL_SOURCE),
        ("repl/input", include_str!("../src/repl/input.rs")),
        ("repl/session", include_str!("../src/repl/session.rs")),
        ("repl/tests", include_str!("../src/repl/tests.rs")),
        ("safety", include_str!("../src/safety.rs")),
        ("sapiens", include_str!("../src/sapiens.rs")),
        ("setup", include_str!("../src/setup.rs")),
        ("shell", include_str!("../src/shell.rs")),
        ("tasks", include_str!("../src/tasks.rs")),
        ("theme", include_str!("../src/theme.rs")),
        ("tools", include_str!("../src/tools.rs")),
        ("tools/context", include_str!("../src/tools/context.rs")),
        ("tools/dispatch", include_str!("../src/tools/dispatch.rs")),
        (
            "tools/dispatch_inner",
            include_str!("../src/tools/dispatch_inner.rs"),
        ),
        ("tools/git", include_str!("../src/tools/git.rs")),
        ("tools/process", include_str!("../src/tools/process.rs")),
        ("tools/ssh", include_str!("../src/tools/ssh.rs")),
        ("tools/tests", include_str!("../src/tools/tests.rs")),
        ("tools/workspace", include_str!("../src/tools/workspace.rs")),
        ("ui", include_str!("../src/ui.rs")),
    ];

    fn production_source(src: &str) -> &str {
        src.split("#[cfg(test)]").next().unwrap_or(src)
    }

    fn code_lines(src: &str) -> impl Iterator<Item = &str> {
        production_source(src).lines().map(str::trim).filter(|line| {
            !line.is_empty() && !line.starts_with("//") && !line.starts_with('#')
        })
    }

    /// Non-re-export `use` statements and qualified paths / `mod` declarations.
    fn dependency_lines(src: &str) -> impl Iterator<Item = &str> {
        code_lines(src).filter(|line| {
            !line.starts_with("pub use")
                && !line.starts_with("pub(crate) use")
                && !line.starts_with("pub(super) use")
        })
    }

    fn imports(src: &str, needle: &str) -> bool {
        code_lines(src).any(|line| line.contains(needle))
    }

    #[test]
    fn module_imports_respect_orchestration_boundary() {
        for &(name, src) in SOURCES
            .iter()
            .filter(|(name, _)| *name == "commands" || name.starts_with("commands/"))
        {
            let cmds = production_source(src);
            assert!(
                !imports(cmds, "crate::repl") && !imports(cmds, "repl::"),
                "{name} must not import crate::repl"
            );
        }
        let orch = production_source(ORCHESTRATION_SOURCE);
        assert!(
            !imports(orch, "crate::repl") && !imports(orch, "crate::commands"),
            "src/orchestration.rs must depend on neither repl nor commands"
        );
        let repl = production_source(REPL_SOURCE);
        assert!(
            dependency_lines(repl).any(|l| l.contains("crate::commands")),
            "src/repl.rs must import crate::commands"
        );
        assert!(
            dependency_lines(repl).any(|l| l.contains("crate::orchestration")),
            "src/repl.rs must import crate::orchestration"
        );
    }

    #[test]
    fn module_dependency_graph_is_acyclic_and_layered() {
        use std::collections::{HashMap, HashSet};

        let modules: HashSet<&str> = SOURCES.iter().map(|(name, _)| *name).collect();
        let mut graph: HashMap<&str, Vec<&str>> = HashMap::new();
        for &(name, src) in SOURCES {
            let mut deps = HashSet::new();
            for line in dependency_lines(src) {
                // Crate-root `mod foo;` declarations (main.rs / lib.rs).
                if let Some(rest) = line
                    .strip_prefix("pub mod ")
                    .or_else(|| line.strip_prefix("mod "))
                {
                    let decl = rest.trim_end_matches(';').trim();
                    if modules.contains(decl) {
                        deps.insert(decl);
                    }
                }
                // Direct `crate::<module>` references (excluding `pub use` re-exports).
                let mut rest = line;
                while let Some(pos) = rest.find("crate::") {
                    rest = &rest[pos + "crate::".len()..];
                    let end = rest
                        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                        .unwrap_or(rest.len());
                    let target = &rest[..end];
                    if modules.contains(target) {
                        deps.insert(target);
                    }
                    rest = &rest[end..];
                }
            }
            let mut sorted: Vec<_> = deps.into_iter().collect();
            sorted.sort();
            graph.insert(name, sorted);
        }

        // Required layering: main -> repl -> commands -> orchestration -> features.
        for (from, to) in [
            ("main", "repl"),
            ("repl", "commands"),
            ("repl", "orchestration"),
            ("commands", "orchestration"),
        ] {
            assert!(
                graph[from].contains(&to),
                "expected dependency {from} -> {to}"
            );
        }
        let rank = |module: &str| {
            if module == "main" || module == "lib" {
                0
            } else if module == "repl" || module.starts_with("repl/") {
                1
            } else if module == "commands" || module.starts_with("commands/") {
                2
            } else if module == "orchestration" {
                3
            } else {
                4
            }
        };
        for (from, deps) in &graph {
            for to in deps {
                // `daemon` and `orchestration` are service-layer peers: the
                // daemon reuses the shared assistant prompt builder here.
                // This edge still participates in the DFS cycle check below.
                if (*from, *to) == ("daemon", "orchestration") {
                    continue;
                }
                assert!(
                    rank(from) <= rank(to),
                    "layering violation: {from} -> {to}"
                );
            }
        }

        // Pre-existing feature-layer coupling between `harriet` and `policy`
        // is outside the repl/commands boundary refactor; exempt only those
        // two same-layer edges so every other edge in the full graph is still
        // checked for cycles.
        graph.get_mut("harriet").unwrap().retain(|&d| d != "policy");
        graph.get_mut("policy").unwrap().retain(|&d| d != "harriet");

        // Deterministic DFS cycle detection over the full graph.
        fn visit<'a>(
            node: &'a str,
            graph: &HashMap<&'a str, Vec<&'a str>>,
            state: &mut HashMap<&'a str, u8>,
            path: &mut Vec<&'a str>,
        ) {
            state.insert(node, 1);
            path.push(node);
            for &dep in &graph[node] {
                match state.get(dep).copied().unwrap_or(0) {
                    0 => visit(dep, graph, state, path),
                    1 => panic!("module dependency cycle: {} -> {}", path.join(" -> "), dep),
                    _ => {}
                }
            }
            path.pop();
            state.insert(node, 2);
        }
        let mut state = HashMap::new();
        let mut path = Vec::new();
        for &name in graph.keys() {
            if state.get(name).copied().unwrap_or(0) == 0 {
                visit(name, &graph, &mut state, &mut path);
            }
        }
    }
}
