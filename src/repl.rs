use crate::ai::stream_chat;
use crate::commands::handle_slash;
use crate::config::{lens_home_dir, LensConfig};
use crate::db::LensDb;
use crate::harriet::{eval_tool, HarrietDecision};
use crate::helper::LensHelper;
use crate::markdown::AnsiMarkdownRenderer;
use crate::safety::{confirm_stdin, redact_secrets, SafetyChecker};
use crate::shell::{execute_shell, resolve_cd};
use crate::tasks::TaskManager;
use crate::tools::{build_cwd_context_with_docs, extract_mentioned_files_context, git_prompt_status};
use crate::ui::{build_prompt, print_banner};
use owo_colors::OwoColorize;
use rustyline::error::ReadlineError;
use rustyline::history::DefaultHistory;
use rustyline::Editor;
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

pub fn run_ai_stream(
    rt: &Runtime,
    cfg: &LensConfig,
    system_prompt: &str,
    user_prompt: &str,
) -> Option<String> {
    let mut stdout = io::stdout();
    let mut renderer = AnsiMarkdownRenderer::new();
    let res = rt.block_on(async {
        tokio::select! {
            r = stream_chat(cfg, system_prompt, user_prompt, |chunk| {
                let formatted = renderer.push_chunk(chunk);
                if !formatted.is_empty() {
                    print!("{}", formatted);
                    let _ = stdout.flush();
                }
            }) => Some(r),
            _ = tokio::signal::ctrl_c() => None,
        }
    });
    let tail = renderer.finish();
    if !tail.is_empty() {
        println!("{}", tail);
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

pub fn handle_gpt(
    rt: &Runtime,
    cfg: &LensConfig,
    db: &LensDb,
    cwd: &Path,
    query: &str,
    session_log: &mut Vec<String>,
    ai_turns: &mut Vec<(String, String)>,
) {
    println!("{} {}", "✦".cyan().bold(), query.bold());
    let cwd_ctx = build_cwd_context_with_docs(cwd, ai_turns.is_empty());
    let file_ctx = extract_mentioned_files_context(cwd, query);
    let sys = format!(
        "You are Lens, a concise terminal assistant. OS: {}. {}\n{}\nRules: Answer ONLY from observed files and context above. Never guess or invent the contents of files not shown; if more file inspection is needed, tell the user to run `/goal <objective>`.",
        std::env::consts::OS,
        cwd_ctx,
        file_ctx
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
    if let Ok(cmd_id) =
        db.record_command(&stored, &cwd.display().to_string(), exit_code, duration_ms)
    {
        if cfg.show_cmd_id {
            println!("{}", format!("[#{} · {}ms]", cmd_id, duration_ms).dimmed());
        }
    }
    let _ = db.prune(cfg.history_max);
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

    // Explicitly ask terminal emulators (e.g. Rex) not to translate scroll wheel into Up/Down arrows.
    print!("\x1b[?1007l");
    let _ = io::stdout().flush();
    print_banner(&cfg);

    loop {
        let branch = git_prompt_status(&cwd);
        let running_tasks = tasks.running_count();
        let prompt = build_prompt(&cwd, branch.as_deref(), running_tasks, last_exit, cfg.nl_auto);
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
                            let out = handle_slash(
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
                            if let Some(code) = out.exit_code {
                                last_exit = code;
                            }
                        }
                        Ok(_) => println!("No commands recorded yet."),
                        Err(e) => eprintln!("DB error: {}", e),
                    }
                    continue;
                }

                if let Some(id_str) = line
                    .strip_prefix('!')
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
                {
                    let rerun_cmd = format!("/rerun {}", id_str);
                    let out = handle_slash(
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
                    if let Some(code) = out.exit_code {
                        last_exit = code;
                    }
                    continue;
                }

                if line.starts_with('/') {
                    let out = handle_slash(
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
                    last_exit = out.exit_code.unwrap_or(0);
                    if out.quit {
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
                    if let HarrietDecision::Block(reason) =
                        eval_tool("Bash", Some(&expanded), None, &cwd)
                    {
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
                if let Ok(cmd_id) = db.record_command(
                    &safe_cmd,
                    &cwd.display().to_string(),
                    res.exit_code,
                    res.duration_ms,
                ) {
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
        assert!(!is_likely_shell_command("cosa contiene questa cartella?", &cfg));
        assert!(!is_likely_shell_command("explain why the build failed", &cfg));
    }
}
