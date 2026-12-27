use super::dispatch_line;
use crate::config::{lens_home_dir, LensConfig};
use crate::db::LensDb;
use crate::helper::LensHelper;
use crate::safety::{redact_secrets, SafetyChecker};
use crate::tasks::TaskManager;
use crate::theme::Theme;
use crate::tools::git_prompt_status;
use crate::ui::{build_prompt, print_banner};
use rustyline::error::ReadlineError;
use rustyline::history::DefaultHistory;
use rustyline::Editor;
use std::collections::HashMap;
use std::io::{self, Write};
use std::path::PathBuf;
use tokio::runtime::Runtime;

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
