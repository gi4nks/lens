use crate::commands::{handle_slash, AppContext};
use crate::config::{lens_home_dir, LensConfig};
use crate::db::LensDb;
use crate::fastpath::{match_fast_path, FastPath};
use crate::helper::LensHelper;
use crate::orchestration::{handle_gpt, maybe_run_cmd_action, spawn_bg_action};
use crate::policy::{enforce_policy, PolicyDecision};
use crate::safety::{redact_secrets, SafetyChecker};
use crate::shell::{capture_shell_with_env, execute_shell_with_env_and_theme, resolve_cd};
use crate::tasks::TaskManager;
use crate::theme::Theme;
use crate::tools::git_prompt_status;
use crate::ui::{build_prompt, print_banner};
use owo_colors::OwoColorize;
use rustyline::error::ReadlineError;
use rustyline::history::DefaultHistory;
use rustyline::Editor;
use std::collections::HashMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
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

}
