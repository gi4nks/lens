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
        if let Some(rest) = strip_prefix_word(&normalized, prefix) {
            if !rest.is_empty() {
                return Some(FastPath::Cmd(rest.to_string()));
            }
        }
    }

    // (b) FlowLoop path: resume keyword + PLAN.md with unchecked tasks.
    for keyword in RESUME_KEYWORDS {
        if strip_prefix_word(&normalized, keyword).is_some() {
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