use crate::tools::list_ssh_hosts;
use rustyline::completion::{Completer, FilenameCompleter, Pair};
use rustyline::highlight::{CmdKind, Highlighter};
use rustyline::hint::Hinter;
use rustyline::validate::Validator;
use rustyline::{Context, Helper};
use std::borrow::Cow;
use std::sync::{Arc, RwLock};

pub const SLASH_COMMANDS: &[&str] = &[
    "/alias",
    "/apikey",
    "/bg",
    "/clear",
    "/config",
    "/endpoint",
    "/export",
    "/fix",
    "/goal",
    "/goals",
    "/gpt",
    "/harriet",
    "/help",
    "/history",
    "/kill",
    "/last",
    "/model",
    "/models",
    "/nl",
    "/ollama",
    "/omlx",
    "/opencode",
    "/openrouter",
    "/output",
    "/provider",
    "/q",
    "/quit",
    "/rerun",
    "/sapiens",
    "/settings",
    "/setup",
    "/stats",
    "/tasks",
    "/use",
    "/version",
];

pub struct LensHelper {
    file_completer: FilenameCompleter,
    history_cache: Arc<RwLock<Vec<String>>>,
}

impl LensHelper {
    pub fn new(initial_history: Vec<String>) -> Self {
        Self {
            file_completer: FilenameCompleter::new(),
            history_cache: Arc::new(RwLock::new(initial_history)),
        }
    }

    pub fn push_history(&self, cmd: String) {
        if let Ok(mut guard) = self.history_cache.write() {
            if guard.first().map(|s| s.as_str()) != Some(cmd.as_str()) {
                guard.insert(0, cmd);
                if guard.len() > 500 {
                    guard.truncate(500);
                }
            }
        }
    }
}

impl Helper for LensHelper {}
impl Highlighter for LensHelper {
    fn highlight<'l>(&self, line: &'l str, _pos: usize) -> Cow<'l, str> {
        let trimmed = line.trim_start();
        if trimmed.starts_with('/') {
            Cow::Owned(format!("\x1b[36m{}\x1b[0m", line))
        } else if trimmed.starts_with('?') {
            Cow::Owned(format!("\x1b[32m{}\x1b[0m", line))
        } else if trimmed.starts_with('!') && trimmed[1..].chars().all(|c| c.is_ascii_digit()) && trimmed.len() > 1 {
            Cow::Owned(format!("\x1b[33m{}\x1b[0m", line))
        } else {
            Cow::Borrowed(line)
        }
    }

    fn highlight_hint<'h>(&self, hint: &'h str) -> Cow<'h, str> {
        Cow::Owned(format!("\x1b[90m{}\x1b[0m", hint))
    }

    fn highlight_char(&self, _line: &str, _pos: usize, _kind: CmdKind) -> bool {
        true
    }
}
impl Validator for LensHelper {}

fn subcommand_candidates(prefix: &str) -> Option<(usize, Vec<String>)> {
    let word_start = prefix.rfind(' ').map(|i| i + 1).unwrap_or(0);
    let current = &prefix[word_start..];
    let head = prefix[..word_start].trim_end();

    let pool: &[&str] = match head {
        "/use" | "/provider" => &["openrouter", "omlx", "ollama", "opencode", "openai", "gemini"],
        "/harriet" => &["on", "off", "doctor"],
        "/nl" => &["on", "off"],
        "/sapiens" => &[
            "url",
            "scope",
            "test",
            "search",
            "documents",
            "remember",
            "proposals",
            "confirm",
            "reject",
        ],
        "/config" | "/settings" => &["set"],
        "/config set" | "/settings set" => &[
            "llm_provider",
            "llm_model",
            "llm_endpoint",
            "shell_default",
            "shell_editor",
            "history_max",
            "history_show_id",
            "ai_nl_auto",
            "policy_harriet",
            "sapiens_url",
            "sapiens_scope",
            "sapiens_token",
        ],
        "/history" => &["--failed", "--cwd", "--since", "clear"],
        "ssh" => {
            let hosts: Vec<String> = list_ssh_hosts()
                .into_iter()
                .filter(|h| h.starts_with(current))
                .collect();
            return if hosts.is_empty() {
                None
            } else {
                Some((word_start, hosts))
            };
        }
        _ => return None,
    };

    let matches: Vec<String> = pool
        .iter()
        .filter(|item| item.starts_with(current))
        .map(|s| (*s).to_string())
        .collect();
    Some((word_start, matches))
}

impl Completer for LensHelper {
    type Candidate = Pair;

    fn complete(
        &self,
        line: &str,
        pos: usize,
        ctx: &Context<'_>,
    ) -> rustyline::Result<(usize, Vec<Pair>)> {
        let prefix = &line[..pos];
        if prefix.starts_with('/') && !prefix.contains(' ') {
            let matches = SLASH_COMMANDS
                .iter()
                .filter(|cmd| cmd.starts_with(prefix))
                .map(|cmd| Pair {
                    display: (*cmd).to_string(),
                    replacement: (*cmd).to_string(),
                })
                .collect();
            return Ok((0, matches));
        }
        if let Some((start, items)) = subcommand_candidates(prefix) {
            let matches = items
                .into_iter()
                .map(|item| Pair {
                    display: item.clone(),
                    replacement: item,
                })
                .collect();
            return Ok((start, matches));
        }
        self.file_completer.complete(line, pos, ctx)
    }
}

impl Hinter for LensHelper {
    type Hint = String;

    fn hint(&self, line: &str, pos: usize, _ctx: &Context<'_>) -> Option<String> {
        if line.is_empty() || pos < line.len() {
            return None;
        }
        let guard = self.history_cache.read().ok()?;
        for entry in guard.iter() {
            if entry.starts_with(line) && entry.len() > line.len() {
                return Some(entry[line.len()..].to_string());
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustyline::history::DefaultHistory;

    #[test]
    fn completes_slash_commands_and_hints_from_history() {
        let helper = LensHelper::new(vec!["cargo test --release".into(), "git status".into()]);
        let hist = DefaultHistory::new();
        let ctx = Context::new(&hist);

        let (start, matches) = helper.complete("/g", 2, &ctx).unwrap();
        assert_eq!(start, 0);
        let names: Vec<_> = matches.iter().map(|m| m.replacement.as_str()).collect();
        assert!(names.contains(&"/goal"));
        assert!(names.contains(&"/gpt"));

        assert_eq!(
            helper.hint("cargo ", 6, &ctx).as_deref(),
            Some("test --release")
        );
        assert_eq!(
            subcommand_candidates("/harriet d"),
            Some((9, vec!["doctor".to_string()]))
        );
        assert_eq!(
            subcommand_candidates("/config set sh"),
            Some((12, vec!["shell_default".to_string(), "shell_editor".to_string()]))
        );
    }
}
