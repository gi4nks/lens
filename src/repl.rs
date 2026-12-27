pub mod input;
pub mod session;

pub use self::input::{expand_alias, handle_env_builtin, is_likely_shell_command, split_ai_pipe};
pub use self::session::run_repl;

use crate::commands::{handle_slash, AppContext};
use crate::config::LensConfig;
use crate::db::LensDb;
use crate::fastpath::{match_fast_path, FastPath};
use crate::orchestration::{handle_gpt, maybe_run_cmd_action, spawn_bg_action};
use crate::policy::{enforce_policy, PolicyDecision};
use crate::safety::{redact_secrets, SafetyChecker};
use crate::shell::{capture_shell_with_env, execute_shell_with_env_and_theme, resolve_cd};
use crate::tasks::TaskManager;
use crate::theme::Theme;
use owo_colors::OwoColorize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tokio::runtime::Runtime;

// Temporary compatibility re-exports: the shared AI/action orchestration
// boundary lives in `crate::orchestration` (no `repl`/`commands` dependency).
// In the binary crate these re-exports are intentionally kept for the public
// library surface even when `src/main.rs` calls `orchestration` directly.
// Public compatibility surface for the moved orchestration symbols; internal
// callers in `dispatch_line` consume `crate::orchestration` directly above.
#[allow(unused_imports)]
pub use crate::orchestration::{
    bash_policy_request, build_ask_system_prompt, build_gpt_prompt, cmd_action_prompt,
    flow_action_prompt, flow_analyze_action_prompt, flow_loop_action_prompt, goal_action_prompt,
    run_ai_stream, run_cmd_action, run_flow_action, run_flow_analyze_action, run_goal_action,
    split_action_holdback,
};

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
                let out = handle_slash(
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
        let out = handle_slash(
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
        let out = handle_slash(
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

#[cfg(test)]
mod tests;
