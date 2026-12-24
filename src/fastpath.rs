//! Pre-LLM fast-path router for '?' mode queries.
//!
//! Deterministic, purely local matching of two fast paths:
//! - `Cmd`: explicit imperative shell command prefixes (IT/EN) that should
//!   immediately trigger the `<action type="cmd">` confirmation prompt.
//! - `FlowLoop`: resume/continue keywords when a `PLAN.md` with unchecked
//!   tasks (`- [ ]`) exists in the current directory.
//!
//! Anything unmatched returns `None` so the query proceeds to the LLM.

use std::path::Path;

/// Deterministic fast-path result for a '?' mode query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FastPath {
    /// A shell command payload extracted after an imperative prefix.
    Cmd(String),
    /// Suggest running `flow loop` to resume the plan.
    FlowLoop,
}

/// Explicit imperative prefixes (IT/EN) that introduce a shell command.
const CMD_PREFIXES: &[&str] = &[
    "fai",
    "esegui il comando",
    "esegui",
    "lancia",
    "controlla",
    "esegui il",
    "run",
    "execute",
    "check",
    "start",
];

/// Resume/continue keywords that may request the flow loop.
const RESUME_KEYWORDS: &[&str] = &["riprendi", "continua", "resume", "continue"];

/// Known command prefixes extracted from the remainder after an imperative
/// prefix. Anything else falls back to generic first-token passthrough.
const KNOWN_COMMANDS: &[&str] = &[
    "git pull",
    "git fetch",
    "git status",
    "git rebase",
    "cargo check",
    "cargo test",
];

/// Trailing prepositional clauses (IT/EN) stripped from the remainder unless
/// the clause token matches a configured git remote.
const PREPOSITIONS: &[&str] = &[
    "da", "su", "con", "per", "dal", "dallo", "sulla", "sopra", "from", "on", "with", "for",
];

/// Match a query against the deterministic fast paths.
///
/// Returns `Some(FastPath)` only for explicit imperative command prefixes or
/// resume keywords backed by a `PLAN.md` with unchecked tasks; otherwise
/// `None` (proceed to the LLM).
pub fn match_fast_path(query: &str, cwd: &Path) -> Option<FastPath> {
    let normalized = query.trim().to_lowercase();
    let normalized = normalized.strip_suffix('?').unwrap_or(&normalized).trim();
    if normalized.is_empty() {
        return None;
    }

    // (a) Cmd path: imperative prefix followed by a shell command.
    for prefix in CMD_PREFIXES {
        if let Some(rest) = strip_prefix_word(normalized, prefix) {
            if !rest.is_empty() {
                return Some(FastPath::Cmd(extract_command(rest, cwd)));
            }
        }
    }

    // (b) FlowLoop path: resume keyword + PLAN.md with unchecked tasks.
    for keyword in RESUME_KEYWORDS {
        if strip_prefix_word(normalized, keyword).is_some() {
            if plan_has_unchecked_tasks(cwd) {
                return Some(FastPath::FlowLoop);
            }
            return None;
        }
    }

    None
}

/// If `text` starts with `prefix` followed by a word boundary, return the
/// trimmed remainder; otherwise `None`.
fn strip_prefix_word<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let rest = text.strip_prefix(prefix)?;
    if rest.is_empty() {
        return Some("");
    }
    if rest.starts_with(char::is_whitespace) {
        Some(rest.trim_start())
    } else {
        None
    }
}

/// Extract a shell command from the remainder after an imperative prefix.
///
/// Known command prefixes (e.g. `git pull`, `cargo test`) are matched first;
/// otherwise the remainder passes through generically. Trailing IT/EN
/// prepositional clauses (`da github`, `from github`, `su origin`, …) are
/// stripped unless the clause token matches a configured git remote.
fn extract_command(rest: &str, cwd: &Path) -> String {
    let tokens: Vec<&str> = rest.split_whitespace().collect();

    // Known-command match at a word boundary.
    let known_len = KNOWN_COMMANDS
        .iter()
        .filter(|cmd| {
            tokens.len() >= cmd.split_whitespace().count()
                && cmd
                    .split_whitespace()
                    .zip(tokens.iter())
                    .all(|(a, b)| *a == **b)
        })
        .map(|cmd| cmd.split_whitespace().count())
        .max();

    let (head, tail): (String, Vec<&str>) = match known_len {
        Some(n) => (
            tokens[..n].join(" "),
            tokens[n..].iter().copied().collect(),
        ),
        None => (tokens[0].to_string(), tokens[1..].to_vec()),
    };

    if tail.is_empty() {
        return head;
    }

    // Strip a trailing prepositional clause unless it names a real remote.
    if PREPOSITIONS.contains(&tail[0]) {
        let clause_token = tail.get(1).copied().unwrap_or("");
        if !clause_token.is_empty() && git_remote_exists(clause_token, cwd) {
            return format!("{head} {}", tail.join(" "));
        }
        return head;
    }

    format!("{head} {}", tail.join(" "))
}

/// Best-effort check: true when `cwd` is a git repo with a remote named
/// `name` (case-insensitive). Returns `false` on any error.
fn git_remote_exists(name: &str, cwd: &Path) -> bool {
    let Ok(output) = std::process::Command::new("git")
        .arg("remote")
        .current_dir(cwd)
        .output()
    else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout
        .lines()
        .any(|line| line.trim().eq_ignore_ascii_case(name))
}

/// True when `cwd/PLAN.md` exists and contains at least one `- [ ]` line.
fn plan_has_unchecked_tasks(cwd: &Path) -> bool {
    let Ok(content) = std::fs::read_to_string(cwd.join("PLAN.md")) else {
        return false;
    };
    content.lines().any(|line| {
        let trimmed = line.trim_start();
        trimmed.starts_with("- [ ]")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lens-fastpath-test-{}-{}",
            name,
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn matches_it_imperative_prefixes() {
        let cwd = temp_dir("it");
        for (q, expected) in [
            ("fai git pull", "git pull"),
            ("lancia cargo test", "cargo test"),
            ("controlla git status", "git status"),
            ("esegui ls -la", "ls -la"),
            ("esegui il comando make build", "make build"),
        ] {
            assert_eq!(
                match_fast_path(q, &cwd),
                Some(FastPath::Cmd(expected.to_string())),
                "failed for: {q}"
            );
        }
        let _ = fs::remove_dir_all(&cwd);
    }

    #[test]
    fn matches_en_imperative_prefixes() {
        let cwd = temp_dir("en");
        for (q, expected) in [
            ("run git status", "git status"),
            ("execute npm install", "npm install"),
            ("check disk usage", "disk usage"),
            ("start the server", "the server"),
        ] {
            assert_eq!(
                match_fast_path(q, &cwd),
                Some(FastPath::Cmd(expected.to_string())),
                "failed for: {q}"
            );
        }
        let _ = fs::remove_dir_all(&cwd);
    }

    #[test]
    fn strips_trailing_question_mark_and_is_case_insensitive() {
        let cwd = temp_dir("qmark");
        assert_eq!(
            match_fast_path("Run Git Status?", &cwd),
            Some(FastPath::Cmd("git status".to_string()))
        );
        let _ = fs::remove_dir_all(&cwd);
    }

    #[test]
    fn flow_loop_when_plan_has_unchecked_tasks() {
        let cwd = temp_dir("flow");
        fs::write(cwd.join("PLAN.md"), "# Plan\n\n- [x] done\n- [ ] next task\n").unwrap();
        for q in ["riprendi", "continua il piano", "resume", "continue?"] {
            assert_eq!(
                match_fast_path(q, &cwd),
                Some(FastPath::FlowLoop),
                "failed for: {q}"
            );
        }
        let _ = fs::remove_dir_all(&cwd);
    }

    #[test]
    fn strips_trailing_prepositional_clauses() {
        let cwd = temp_dir("clause");
        assert_eq!(
            match_fast_path("fai git pull da github", &cwd),
            Some(FastPath::Cmd("git pull".to_string()))
        );
        assert_eq!(
            match_fast_path("run git status", &cwd),
            Some(FastPath::Cmd("git status".to_string()))
        );
        assert_eq!(
            match_fast_path("esegui cargo test from local", &cwd),
            Some(FastPath::Cmd("cargo test".to_string()))
        );
        let _ = fs::remove_dir_all(&cwd);
    }

    #[test]
    fn preserves_clause_matching_real_git_remote() {
        let cwd = temp_dir("remote");
        let status = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&cwd)
            .status();
        if status.map(|s| s.success()).unwrap_or(false) {
            let _ = std::process::Command::new("git")
                .args(["remote", "add", "origin", "https://example.com/repo.git"])
                .current_dir(&cwd)
                .status();
            assert!(git_remote_exists("origin", &cwd));
            assert_eq!(
                match_fast_path("run git pull da origin", &cwd),
                Some(FastPath::Cmd("git pull da origin".to_string()))
            );
            assert!(!git_remote_exists("github", &cwd));
        }
        let _ = fs::remove_dir_all(&cwd);
    }

    #[test]
    fn plain_questions_return_none() {
        let cwd = temp_dir("plain");
        for q in [
            "what is rust?",
            "how do I install cargo?",
            "explain this error",
        ] {
            assert_eq!(match_fast_path(q, &cwd), None, "failed for: {q}");
        }
        let _ = fs::remove_dir_all(&cwd);
    }

    #[test]
    fn unknown_verbs_return_none() {
        let cwd = temp_dir("unknown");
        for q in ["runner the tests", "executing", "checking", "maybe run"] {
            assert_eq!(match_fast_path(q, &cwd), None, "failed for: {q}");
        }
        let _ = fs::remove_dir_all(&cwd);
    }

    #[test]
    fn bare_prefix_without_command_returns_none() {
        let cwd = temp_dir("bare");
        assert_eq!(match_fast_path("run", &cwd), None);
        assert_eq!(match_fast_path("fai", &cwd), None);
        let _ = fs::remove_dir_all(&cwd);
    }

    #[test]
    fn resume_without_plan_returns_none() {
        let cwd = temp_dir("noplan");
        for q in ["riprendi", "continua", "resume", "continue"] {
            assert_eq!(match_fast_path(q, &cwd), None, "failed for: {q}");
        }
        let _ = fs::remove_dir_all(&cwd);
    }

    #[test]
    fn resume_with_only_checked_tasks_returns_none() {
        let cwd = temp_dir("checked");
        fs::write(cwd.join("PLAN.md"), "# Plan\n\n- [x] done\n- [x] all done\n").unwrap();
        assert_eq!(match_fast_path("resume", &cwd), None);
        let _ = fs::remove_dir_all(&cwd);
    }
}