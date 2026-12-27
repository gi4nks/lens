//! Pre-LLM fast-path router for '?' mode queries.
//!
//! Deterministic, purely local matching of two fast paths:
//! - `Cmd`: explicit imperative shell command prefixes (IT/EN) that should
//!   immediately trigger the `<action type="cmd">` confirmation prompt.
//! - `FlowLoop`: resume/continue keywords when a `PLAN.md` with unchecked
//!   tasks (`- [ ]`) exists in the current directory.
//!
//! Anything unmatched returns `None` so the query proceeds to the LLM.

use std::io::Read;
use std::path::Path;

/// Deterministic fast-path result for a '?' mode query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FastPath {
    /// A shell command payload extracted after an imperative prefix.
    Cmd(String),
    /// Suggest running `flow loop` to resume the plan.
    FlowLoop,
}

/// Explicit imperative prefixes (IT/EN) that introduce a shell command,
/// longest-first so longer variants are never shadowed by shorter ones.
const CMD_PREFIXES: &[&str] = &[
    "esegui il comando",
    "esegui il",
    "controlla",
    "execute",
    "esegui",
    "lancia",
    "check",
    "start",
    "fai",
    "run",
];

/// Resume/continue keywords that may request the flow loop.
const RESUME_KEYWORDS: &[&str] = &["riprendi", "continua", "resume", "continue"];

/// Recognized request templates whose trailing prepositional clauses may be
/// stripped. Anything else passes through verbatim, preserving all arguments.
const KNOWN_COMMANDS: &[&str] = &[
    "git pull",
    "git fetch",
    "git status",
    "git rebase",
    "cargo check",
    "cargo test",
];

/// Trailing prepositional clauses (IT/EN) stripped only from recognized
/// templates unless the clause token matches a configured git remote.
const PREPOSITIONS: &[&str] = &[
    "da", "su", "con", "per", "dal", "dallo", "sulla", "sopra", "from", "on", "with", "for",
];

/// Wall-clock cap for the synchronous `git remote` check so a hung git process
/// cannot stall the REPL thread.
const GIT_REMOTE_TIMEOUT_SECS: u64 = 2;

/// Byte cap on `PLAN.md` reads when looking for unchecked tasks.
const MAX_PLAN_BYTES: u64 = 64 * 1024;

/// Match a query against the deterministic fast paths.
///
/// Returns `Some(FastPath)` only for explicit imperative command prefixes or
/// resume keywords backed by a `PLAN.md` with unchecked tasks; otherwise
/// `None` (proceed to the LLM). Case folding is used for prefix/keyword
/// recognition only: the extracted shell command is always verbatim from
/// `query`, preserving case and any trailing `?`.
pub fn match_fast_path(query: &str, cwd: &Path) -> Option<FastPath> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return None;
    }

    // (a) Cmd path: imperative prefix followed by a verbatim shell command.
    for prefix in CMD_PREFIXES {
        if let Some(rest) = strip_prefix_word(trimmed, prefix) {
            if !rest.is_empty() {
                return Some(FastPath::Cmd(extract_command(rest, cwd)));
            }
        }
    }

    // (b) FlowLoop path: resume keyword + PLAN.md with unchecked tasks.
    // A trailing `?` is only tolerated on the keyword, never on a payload.
    let keyword_query = trimmed.trim_end_matches('?').trim_end();
    for keyword in RESUME_KEYWORDS {
        if strip_prefix_word(keyword_query, keyword).is_some() {
            return plan_has_unchecked_tasks(cwd).then_some(FastPath::FlowLoop);
        }
    }

    None
}

/// If `text` starts with `prefix` (ASCII case-insensitive) followed by a word
/// boundary, return the verbatim trimmed remainder; otherwise `None`.
fn strip_prefix_word<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    if text.len() < prefix.len() || !text.is_char_boundary(prefix.len()) {
        return None;
    }
    if !text[..prefix.len()].eq_ignore_ascii_case(prefix) {
        return None;
    }
    let rest = &text[prefix.len()..];
    if rest.is_empty() {
        return Some("");
    }
    if rest.starts_with(char::is_whitespace) {
        Some(rest.trim_start())
    } else {
        None
    }
}

/// Extract a shell command verbatim from the remainder after an imperative
/// prefix.
///
/// Only recognized templates (e.g. `git pull`, `cargo test`) may have a
/// trailing IT/EN prepositional clause (`da github`, `from github`,
/// `su origin`, …) stripped, and even then only when the clause token does
/// not name a configured git remote. All other commands keep every argument.
fn extract_command(rest: &str, cwd: &Path) -> String {
    let tokens: Vec<&str> = rest.split_whitespace().collect();

    // Known-template match at a word boundary (case-insensitive recognition,
    // verbatim payload).
    let known_len = KNOWN_COMMANDS
        .iter()
        .filter(|cmd| {
            let cmd_tokens: Vec<&str> = cmd.split_whitespace().collect();
            tokens.len() >= cmd_tokens.len()
                && cmd_tokens
                    .iter()
                    .zip(tokens.iter())
                    .all(|(a, b)| a.eq_ignore_ascii_case(b))
        })
        .map(|cmd| cmd.split_whitespace().count())
        .max();

    let Some(n) = known_len else {
        return rest.to_string();
    };

    let head = tokens[..n].join(" ");
    let tail = &tokens[n..];
    if tail.is_empty() {
        return head;
    }

    // Only recognized templates may lose a trailing prepositional clause,
    // unless it names a real git remote.
    if PREPOSITIONS.iter().any(|p| p.eq_ignore_ascii_case(tail[0])) {
        let clause_token = tail.get(1).copied().unwrap_or("");
        if !clause_token.is_empty() && git_remote_exists(clause_token, cwd) {
            return format!("{head} {}", tail.join(" "));
        }
        return head;
    }

    format!("{head} {}", tail.join(" "))
}

/// Best-effort check: true when `cwd` is a git repo with a remote named
/// `name` (case-insensitive). Bounded by `GIT_REMOTE_TIMEOUT_SECS`; returns
/// `false` on timeout or any other error.
fn git_remote_exists(name: &str, cwd: &Path) -> bool {
    git_remote_exists_with_path(None, name, cwd)
}

/// Same as `git_remote_exists`, optionally with a scoped `PATH` override so
/// timeout behavior can be tested deterministically with a fake sleeping `git`
/// without mutating the process-wide environment.
fn git_remote_exists_with_path(path_override: Option<&Path>, name: &str, cwd: &Path) -> bool {
    let mut cmd = std::process::Command::new("git");
    cmd.arg("remote").current_dir(cwd);
    if let Some(path) = path_override {
        cmd.env("PATH", path);
    }
    let Ok((ok, output)) = crate::tools::run_with_timeout(cmd, GIT_REMOTE_TIMEOUT_SECS) else {
        return false;
    };
    if !ok {
        return false;
    }
    output
        .lines()
        .any(|line| line.trim().eq_ignore_ascii_case(name))
}

/// True when `cwd/PLAN.md` exists and contains at least one `- [ ]` line
/// within the first `MAX_PLAN_BYTES`.
fn plan_has_unchecked_tasks(cwd: &Path) -> bool {
    let Ok(file) = std::fs::File::open(cwd.join("PLAN.md")) else {
        return false;
    };
    let mut content = String::new();
    if file
        .take(MAX_PLAN_BYTES)
        .read_to_string(&mut content)
        .is_err()
    {
        return false;
    }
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
    fn preserves_payload_case_and_trailing_question_mark() {
        let cwd = temp_dir("qmark");
        assert_eq!(
            match_fast_path("Run Git Status?", &cwd),
            Some(FastPath::Cmd("Git Status?".to_string()))
        );
        assert_eq!(
            match_fast_path("FAI Echo MixedCase?", &cwd),
            Some(FastPath::Cmd("Echo MixedCase?".to_string()))
        );
        let _ = fs::remove_dir_all(&cwd);
    }

    #[test]
    fn longer_prefixes_win_over_shorter_ones() {
        let cwd = temp_dir("order");
        assert_eq!(
            match_fast_path("ESEGUI IL COMANDO make build", &cwd),
            Some(FastPath::Cmd("make build".to_string()))
        );
        assert_eq!(
            match_fast_path("esegui il make test", &cwd),
            Some(FastPath::Cmd("make test".to_string()))
        );
        assert_eq!(
            match_fast_path("esegui ls -la", &cwd),
            Some(FastPath::Cmd("ls -la".to_string()))
        );
        let _ = fs::remove_dir_all(&cwd);
    }

    #[test]
    fn flow_loop_when_plan_has_unchecked_tasks() {
        let cwd = temp_dir("flow");
        fs::write(
            cwd.join("PLAN.md"),
            "# Plan\n\n- [x] done\n- [ ] next task\n",
        )
        .unwrap();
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
    fn strips_trailing_prepositional_clauses_only_for_known_templates() {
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
        assert_eq!(
            match_fast_path("FAI GIT PULL DA github", &cwd),
            Some(FastPath::Cmd("GIT PULL".to_string()))
        );
        // Arbitrary commands never lose arguments that happen to be prepositions.
        for (q, expected) in [
            ("run echo hello from Paris", "echo hello from Paris"),
            ("fai grep pattern da cartella", "grep pattern da cartella"),
            ("esegui ls with color", "ls with color"),
            ("controlla echo done for today", "echo done for today"),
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
        fs::write(
            cwd.join("PLAN.md"),
            "# Plan\n\n- [x] done\n- [x] all done\n",
        )
        .unwrap();
        assert_eq!(match_fast_path("resume", &cwd), None);
        let _ = fs::remove_dir_all(&cwd);
    }

    #[cfg(unix)]
    #[test]
    fn sleeping_git_remote_fails_closed_within_timeout() {
        use std::os::unix::fs::PermissionsExt;
        let cwd = temp_dir("git-sleep-cwd");
        let bin = temp_dir("git-sleep-bin");
        let fake_git = bin.join("git");
        fs::write(&fake_git, "#!/bin/sh\nsleep 30\n").unwrap();
        fs::set_permissions(&fake_git, fs::Permissions::from_mode(0o755)).unwrap();

        // Keep system directories after the temp dir so the fake script's
        // `sleep` resolves while `git` resolves to the sleeping fake.
        let scoped_path = std::path::PathBuf::from(format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        ));
        let started = std::time::Instant::now();
        assert!(!git_remote_exists_with_path(
            Some(&scoped_path),
            "origin",
            &cwd
        ));
        let elapsed = started.elapsed();
        assert!(
            elapsed >= std::time::Duration::from_secs(GIT_REMOTE_TIMEOUT_SECS),
            "expected the sleeping git to hit the wall-clock bound"
        );
        assert!(
            elapsed < std::time::Duration::from_secs(GIT_REMOTE_TIMEOUT_SECS + 3),
            "git remote check exceeded its wall-clock bound"
        );
        let _ = fs::remove_dir_all(&cwd);
        let _ = fs::remove_dir_all(&bin);
    }

    #[test]
    fn plan_read_stops_at_byte_cap() {
        let cwd = temp_dir("plan-cap");

        // Unchecked task placed beyond the read cap must not trigger FlowLoop.
        let mut beyond = "# Plan\n".to_string();
        beyond.push_str(&"x".repeat(MAX_PLAN_BYTES as usize));
        beyond.push_str("\n- [ ] deferred task\n");
        fs::write(cwd.join("PLAN.md"), beyond).unwrap();
        assert_eq!(match_fast_path("resume", &cwd), None);

        // An unchecked task inside the cap still triggers FlowLoop.
        let mut inside = "# Plan\n\n- [x] done\n".to_string();
        let tail = "- [ ] next task\n";
        inside.push_str(&"x".repeat(MAX_PLAN_BYTES as usize - inside.len() - tail.len() - 1));
        inside.push('\n');
        inside.push_str(tail);
        fs::write(cwd.join("PLAN.md"), inside).unwrap();
        assert_eq!(match_fast_path("resume", &cwd), Some(FastPath::FlowLoop));

        let _ = fs::remove_dir_all(&cwd);
    }
}
