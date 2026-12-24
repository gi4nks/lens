//! Smoke/integration tests for the 4 real-world magic action scenarios of
//! '?' mode. This file currently covers Scenario 1 (fast-path `cmd`).
//!
//! Every test isolates state via a temporary `LENS_HOME` so the real
//! `~/.lens` config/DB is never touched, and drives the real `lens` binary
//! with piped stdin for end-to-end coverage.

use std::path::PathBuf;
use std::process::Command;

use lens::fastpath::{match_fast_path, FastPath};
use lens::repl::cmd_action_prompt;

/// Path to the `lens` binary built for this test run.
fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_lens")
}

/// An isolated sandbox: a temp dir root with separate `home` (LENS_HOME) and
/// `cwd` (working directory for the binary) subdirectories.
struct Sandbox {
    _root: tempfile::TempDir,
    home: PathBuf,
    cwd: PathBuf,
}

impl Sandbox {
    fn new() -> Self {
        let root = tempfile::tempdir().expect("failed to create temp dir");
        let home = root.path().join("home");
        let cwd = root.path().join("work");
        std::fs::create_dir_all(&home).expect("failed to create home");
        std::fs::create_dir_all(&cwd).expect("failed to create cwd");
        Self { _root: root, home, cwd }
    }

    /// A `Command` for the `lens` binary with `LENS_HOME` isolation and the
    /// sandbox as working directory.
    fn cmd(&self) -> Command {
        let mut c = Command::new(bin());
        c.current_dir(&self.cwd);
        c.env("LENS_HOME", &self.home);
        c
    }

    /// Run the `lens` binary with the given CLI args and piped stdin,
    /// returning (stdout+stderr combined, exit code).
    fn run(&self, args: &[&str], stdin_input: &str) -> (String, Option<i32>) {
        use std::io::Write;
        use std::process::Stdio;

        let mut child = self
            .cmd()
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("failed to spawn lens");
        child
            .stdin
            .as_mut()
            .expect("piped stdin")
            .write_all(stdin_input.as_bytes())
            .expect("failed to write stdin");
        drop(child.stdin.take());
        let out = child.wait_with_output().expect("failed to wait on lens");
        let mut text = String::from_utf8_lossy(&out.stdout).to_string();
        text.push_str(&String::from_utf8_lossy(&out.stderr));
        (text, out.status.code())
    }

    /// Run `lens history` against the same isolated home and return stdout.
    fn history(&self) -> String {
        let (text, _) = self.run(&["history"], "");
        text
    }
}

// ---------------------------------------------------------------------------
// Scenario 1: fast-path `cmd` — local matching, prompt text, e2e confirm/decline
// ---------------------------------------------------------------------------

#[test]
fn scenario1_fast_path_matches_cmd_prefixes() {
    let sb = Sandbox::new();
    assert_eq!(
        match_fast_path("fai git pull da github", &sb.cwd),
        Some(FastPath::Cmd("git pull da github".to_string())),
        "'fai git pull da github' must match the Cmd fast path"
    );
    assert_eq!(
        match_fast_path("run git status", &sb.cwd),
        Some(FastPath::Cmd("git status".to_string())),
        "'run git status' must match the Cmd fast path"
    );
}

#[test]
fn scenario1_negative_queries_reach_the_llm() {
    let sb = Sandbox::new();
    for q in [
        "what is rust?",
        "how do I install cargo?",
        "explain this error",
        "maybe run the tests",
        "runner the tests",
    ] {
        assert_eq!(
            match_fast_path(q, &sb.cwd),
            None,
            "general question {q:?} must NOT match a fast path"
        );
    }
}

#[test]
fn scenario1_cmd_action_prompt_text() {
    let prompt = cmd_action_prompt("git pull");
    assert!(
        prompt.contains("[lens] Run `git pull`?"),
        "prompt must contain the confirmation text, got: {prompt:?}"
    );
    assert!(
        prompt.contains("[y/N]"),
        "prompt must default to No, got: {prompt:?}"
    );
}

#[test]
fn scenario1_e2e_decline_cancels_and_records_nothing() {
    let sb = Sandbox::new();
    let (out, _) = sb.run(&[], "? run echo lens-e2e-$(echo marker)\nn\n");
    assert!(
        out.contains("Action cancelled."),
        "declining must print 'Action cancelled.', got:\n{out}"
    );
    assert!(
        !out.contains("lens-e2e-marker"),
        "declined command must not execute, got:\n{out}"
    );
    let hist = sb.history();
    assert!(
        !hist.contains("lens-e2e"),
        "declined command must not be recorded in history, got:\n{hist}"
    );
}

#[test]
fn scenario1_e2e_confirm_executes_and_records() {
    let sb = Sandbox::new();
    let (out, _) = sb.run(&[], "? run echo lens-e2e-$(echo marker)\ny\n");
    assert!(
        out.contains("lens-e2e-marker"),
        "confirmed command must execute and print its output, got:\n{out}"
    );
    let hist = sb.history();
    assert!(
        hist.contains("lens-e2e-$(echo marker)"),
        "confirmed command must be recorded in history, got:\n{hist}"
    );
}