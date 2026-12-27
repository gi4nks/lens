use crate::safety::SafetyChecker;
use crate::tools::list_ssh_hosts;
use rustyline::completion::{Completer, FilenameCompleter, Pair};
use rustyline::highlight::{CmdKind, Highlighter};
use rustyline::hint::Hinter;
use rustyline::validate::Validator;
use rustyline::{Context, Helper};
use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, OnceLock, RwLock};

pub use crate::registry::SLASH_COMMAND_NAMES as SLASH_COMMANDS;

pub struct LensHelper {
    file_completer: FilenameCompleter,
    history_cache: Arc<RwLock<Vec<String>>>,
    safety: SafetyChecker,
}

impl LensHelper {
    pub fn new(initial_history: Vec<String>) -> Self {
        Self {
            file_completer: FilenameCompleter::new(),
            history_cache: Arc::new(RwLock::new(initial_history)),
            safety: SafetyChecker::load_default(),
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
        } else if (trimmed == "!!")
            || (trimmed.starts_with('!')
                && trimmed[1..].chars().all(|c| c.is_ascii_digit())
                && trimmed.len() > 1)
        {
            Cow::Owned(format!("\x1b[33m{}\x1b[0m", line))
        } else if self.safety.check(trimmed).is_some() {
            Cow::Owned(format!("\x1b[1;31m{}\x1b[0m", line))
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

fn path_executables() -> &'static [String] {
    static EXECS: OnceLock<Vec<String>> = OnceLock::new();
    EXECS.get_or_init(|| {
        let mut names = BTreeSet::new();
        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                if let Ok(rd) = fs::read_dir(dir) {
                    for entry in rd.flatten() {
                        if entry.path().is_file() {
                            if let Some(s) = entry.file_name().to_str() {
                                names.insert(s.to_string());
                            }
                        }
                    }
                }
            }
        }
        names.into_iter().collect()
    })
}

fn git_branches() -> Vec<String> {
    let Ok(out) = Command::new("git")
        .args(["branch", "--format=%(refname:short)"])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

pub fn makefile_targets_from(raw: &str) -> Vec<String> {
    let mut targets = Vec::new();
    for line in raw.lines() {
        if line.starts_with('\t') || line.starts_with('#') || line.starts_with('.') {
            continue;
        }
        if let Some((left, _)) = line.split_once(':') {
            let name = left.trim();
            if !name.is_empty()
                && !name.contains('=')
                && !name.contains(' ')
                && !name.contains('%')
                && !name.contains('$')
            {
                targets.push(name.to_string());
            }
        }
    }
    targets
}

fn complete_dirs_only(word_start: usize, current: &str) -> (usize, Vec<String>) {
    let (dir_prefix, file_prefix) = match current.rfind('/') {
        Some(idx) => (&current[..=idx], &current[idx + 1..]),
        None => ("", current),
    };
    let search_dir = if dir_prefix.is_empty() {
        Path::new(".")
    } else {
        Path::new(dir_prefix)
    };
    let mut dirs = Vec::new();
    if let Ok(rd) = fs::read_dir(search_dir) {
        for entry in rd.flatten() {
            if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with(file_prefix)
                    && (!name.starts_with('.') || file_prefix.starts_with('.'))
                {
                    dirs.push(format!("{}{}/", dir_prefix, name));
                }
            }
        }
    }
    dirs.sort();
    (word_start, dirs)
}

fn subcommand_candidates(prefix: &str) -> Option<(usize, Vec<String>)> {
    let word_start = prefix.rfind(' ').map(|i| i + 1).unwrap_or(0);
    let current = &prefix[word_start..];
    let head = prefix[..word_start].trim_end();

    if head.is_empty() && !current.is_empty() && !current.starts_with('/') && !current.contains('/')
    {
        let cmds: Vec<String> = path_executables()
            .iter()
            .filter(|c| c.starts_with(current))
            .take(50)
            .cloned()
            .collect();
        if !cmds.is_empty() {
            return Some((0, cmds));
        }
    }

    if let Some(static_pools) = crate::registry::subcommand_completion(prefix) {
        return Some(static_pools);
    }

    match head {
        "cd" => Some(complete_dirs_only(word_start, current)),
        "make" => {
            let raw = fs::read_to_string("Makefile").ok()?;
            let targets: Vec<String> = makefile_targets_from(&raw)
                .into_iter()
                .filter(|t| t.starts_with(current))
                .collect();
            if targets.is_empty() {
                None
            } else {
                Some((word_start, targets))
            }
        }
        "git checkout" | "git switch" | "git merge" | "git branch" => {
            let branches: Vec<String> = git_branches()
                .into_iter()
                .filter(|b| b.starts_with(current))
                .collect();
            if branches.is_empty() {
                None
            } else {
                Some((word_start, branches))
            }
        }
        "ssh" => {
            let hosts: Vec<String> = list_ssh_hosts()
                .into_iter()
                .filter(|h| h.starts_with(current))
                .collect();
            if hosts.is_empty() {
                None
            } else {
                Some((word_start, hosts))
            }
        }
        _ => None,
    }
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
            Some((
                12,
                vec!["shell_default".to_string(), "shell_editor".to_string()]
            ))
        );
        assert_eq!(
            makefile_targets_from(".PHONY: build\nbuild:\n\tcargo build\ntest:\n\tcargo test\n"),
            vec!["build", "test"]
        );
    }

    #[test]
    fn completion_snapshot_matches_registry_outputs() {
        let helper = LensHelper::new(Vec::new());
        let hist = DefaultHistory::new();
        let ctx = Context::new(&hist);

        // Exact pre-refactor slash command completion candidates (all 40 names).
        let (start, matches) = helper.complete("/", 1, &ctx).unwrap();
        assert_eq!(start, 0);
        let names: Vec<_> = matches.iter().map(|m| m.replacement.as_str()).collect();
        assert_eq!(names, crate::registry::SLASH_COMMAND_NAMES);
        assert_eq!(names.len(), 40);
        assert_eq!(names.first(), Some(&"/alias"));
        assert_eq!(names.last(), Some(&"/version"));

        let (start, matches) = helper.complete("/g", 2, &ctx).unwrap();
        assert_eq!(start, 0);
        assert_eq!(
            matches
                .iter()
                .map(|m| m.replacement.as_str())
                .collect::<Vec<_>>(),
            ["/goal", "/goals", "/gpt"]
        );

        // Exact pre-refactor static subcommand pools, cross-checked against registry.
        let cases = [
            (
                "/use ",
                5,
                vec![
                    "openrouter",
                    "omlx",
                    "ollama",
                    "opencode",
                    "openai",
                    "gemini",
                ],
            ),
            (
                "/provider o",
                10,
                vec!["openrouter", "omlx", "ollama", "opencode", "openai"],
            ),
            ("/harriet d", 9, vec!["doctor"]),
            ("/nl ", 4, vec!["on", "off"]),
            ("/sapiens f", 9, vec!["facts", "fact-set", "fact-del"]),
            ("/theme to", 7, vec!["tokyo-night"]),
            ("/config set theme de", 18, vec!["default"]),
            ("/settings set ui_theme to", 23, vec!["tokyo-night"]),
            ("/config ", 8, vec!["set"]),
            ("/settings ", 10, vec!["set"]),
            ("/config set sh", 12, vec!["shell_default", "shell_editor"]),
            (
                "/settings set ",
                14,
                vec![
                    "ui_theme",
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
            ),
            ("/history --", 9, vec!["--failed", "--cwd", "--since"]),
            ("/history c", 9, vec!["clear"]),
        ];
        for (prefix, expected_start, expected) in cases {
            assert_eq!(
                subcommand_candidates(prefix),
                Some((
                    expected_start,
                    expected.iter().map(|s| (*s).to_string()).collect()
                )),
                "prefix: {prefix}"
            );
            assert_eq!(
                crate::registry::subcommand_completion(prefix),
                subcommand_candidates(prefix),
                "registry mismatch for {prefix}"
            );
            let (start, pairs) = helper.complete(prefix, prefix.len(), &ctx).unwrap();
            assert_eq!(start, expected_start, "complete start for {prefix}");
            assert_eq!(
                pairs
                    .iter()
                    .map(|p| p.replacement.as_str())
                    .collect::<Vec<_>>(),
                expected,
                "complete candidates for {prefix}"
            );
        }
        // Dynamic pools stay in the helper, not the registry.
        assert_eq!(crate::registry::subcommand_completion("cd "), None);
        assert_eq!(crate::registry::subcommand_completion("make "), None);
        assert_eq!(crate::registry::subcommand_completion("git branch "), None);
        assert_eq!(crate::registry::subcommand_completion("ssh "), None);
    }
}
