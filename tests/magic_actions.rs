//! Smoke/integration tests for the 4 real-world magic action scenarios of
//! '?' mode. This file currently covers Scenario 1 (fast-path `cmd`).
//!
//! Every test isolates state via a temporary `LENS_HOME` so the real
//! `~/.lens` config/DB is never touched, and drives the real `lens` binary
//! with piped stdin for end-to-end coverage.

use std::path::PathBuf;
use std::process::Command;

use lens::action::{parse_action, strip_action, ActionKind};
use lens::fastpath::{match_fast_path, FastPath};
use lens::harriet::{parse_tool_eval_json, HarrietDecision};
use lens::repl::cmd_action_prompt;
use lens::safety::SafetyChecker;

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
    harriet_bin: PathBuf,
}

impl Sandbox {
    fn new() -> Self {
        let root = tempfile::tempdir().expect("failed to create temp dir");
        let home = root.path().join("home");
        let cwd = root.path().join("work");
        std::fs::create_dir_all(&home).expect("failed to create home");
        std::fs::create_dir_all(&cwd).expect("failed to create cwd");
        // Deterministic Harriet pass stub: the host's harriet CLI may not
        // implement Lens's `eval --tool --cmd --json` contract, which would
        // fail closed on every command and mask the gate under test. The real
        // `enforce_policy` gate and local `SafetyChecker` still run.
        let harriet_bin = root.path().join("harriet-mock.sh");
        std::fs::write(
            &harriet_bin,
            "#!/bin/sh\nprintf '%s' '{\"kind\":\"tool\",\"decision\":\"pass\",\"actions\":[]}'\n",
        )
        .expect("failed to write mock harriet");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&harriet_bin, std::fs::Permissions::from_mode(0o755))
                .expect("failed to chmod mock harriet");
        }
        Self {
            _root: root,
            home,
            cwd,
            harriet_bin,
        }
    }

    /// A `Command` for the `lens` binary with `LENS_HOME` isolation and the
    /// sandbox as working directory.
    fn cmd(&self) -> Command {
        let mut c = Command::new(bin());
        c.current_dir(&self.cwd);
        c.env("LENS_HOME", &self.home);
        c.env("LENS_HARRIET_BIN", &self.harriet_bin);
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
        Some(FastPath::Cmd("git pull".to_string())),
        "'fai git pull da github' must match the Cmd fast path with the trailing clause stripped"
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
        prompt.contains("[y/N/a]"),
        "prompt must offer y/n/always and default to No, got: {prompt:?}"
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
    assert_eq!(
        out.matches("[y/N/a]").count(),
        1,
        "confirmation prompt must be rendered exactly once, got:\n{out}"
    );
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

// ---------------------------------------------------------------------------
// Scenario 1b: exact-match auto-approval (`a`/`always` answer)
// ---------------------------------------------------------------------------

#[test]
fn scenario1b_e2e_always_persists_and_auto_approves_next_run() {
    let sb = Sandbox::new();
    // First run: answer `a` to the confirmation prompt.
    let (out, _) = sb.run(&[], "? run echo lens-always-marker\na\n");
    assert!(
        out.contains("lens-always-marker"),
        "always-approved command must execute, got:\n{out}"
    );
    // The exact command must be persisted in the isolated config.
    let cfg_path = sb.home.join("config.json");
    let cfg_text = std::fs::read_to_string(&cfg_path).expect("config.json must exist");
    assert!(
        cfg_text.contains("lens-always-marker"),
        "always-approved command must be persisted in config.json, got:\n{cfg_text}"
    );
    // Second run: same command must auto-run without any confirmation prompt.
    let (out2, _) = sb.run(&[], "? run echo lens-always-marker\n");
    assert!(
        out2.contains("Auto-approved"),
        "second run must print the auto-approved notice, got:\n{out2}"
    );
    assert!(
        out2.contains("lens-always-marker"),
        "second run must execute the auto-approved command, got:\n{out2}"
    );
    assert!(
        !out2.contains("[y/N/a]"),
        "auto-approved command must not prompt for confirmation, got:\n{out2}"
    );
}

#[test]
fn scenario1b_always_approval_is_exact_match_only() {
    let sb = Sandbox::new();
    // Approve `echo lens-exact` with `a`.
    let (out, _) = sb.run(&[], "? run echo lens-exact\na\n");
    assert!(out.contains("lens-exact"), "first run must execute: {out}");
    // A different command must still prompt (no prefix/substring auto-approval).
    let (out2, _) = sb.run(&[], "? run echo lens-extra-$(echo marker)\nn\n");
    assert!(
        out2.contains("[y/N/a]"),
        "a different command must still be gated by the confirmation prompt, got:\n{out2}"
    );
    assert!(
        out2.contains("Action cancelled."),
        "declining the different command must cancel it, got:\n{out2}"
    );
    assert!(
        !out2.contains("lens-extra-marker"),
        "declined command must not execute, got:\n{out2}"
    );
}

// ---------------------------------------------------------------------------
// Scenario 2: safety/harriet gating on risky cmd — blocked before execution
// ---------------------------------------------------------------------------

#[test]
fn scenario2_parse_tool_eval_json_block_decision() {
    let block_json = r#"{"kind":"tool","decision":"block","actions":[{"ruleId":"deny-destructive-shell","reason":"Blocked by safety gate"}]}"#;
    assert_eq!(
        parse_tool_eval_json(block_json),
        HarrietDecision::Block("Blocked by safety gate".to_string()),
        "a block decision JSON must yield HarrietDecision::Block with the reason"
    );
}

#[test]
fn scenario2_parse_tool_eval_json_malformed_fails_closed() {
    for raw in [
        "not json at all",
        "{",
        "",
        "{\"decision\":",
        r#"{"unexpected":"shape"}"#,
        r#"{"decision":"allow"}"#,
    ] {
        assert!(
            matches!(parse_tool_eval_json(raw), HarrietDecision::Unavailable(_)),
            "malformed or unknown tool eval {raw:?} must fail closed to Unavailable"
        );
    }
}

#[test]
fn scenario2_safety_checker_blocks_risky_and_allows_safe_commands() {
    let checker = SafetyChecker::load_default();
    assert!(
        checker.check("rm -rf /").is_some(),
        "'rm -rf /' must be flagged by the safety checker"
    );
    assert!(
        checker.check("git push --force origin main").is_some(),
        "'git push --force' must be flagged by the safety checker"
    );
    assert!(
        checker.check("git status").is_none(),
        "'git status' must NOT be flagged"
    );
    assert!(
        checker.check("cargo test").is_none(),
        "'cargo test' must NOT be flagged"
    );
}

#[test]
fn scenario2_e2e_risky_cmd_is_gated_and_cancelled() {
    let sb = Sandbox::new();
    // `git push --force` matches a builtin safety rule; declining the
    // "[safety] … Run anyway?" prompt must cancel before any execution.
    let (out, _) = sb.run(&[], "? run git push --force origin main\nn\n");
    assert!(
        out.contains("[safety]"),
        "risky command must trigger the safety gate, got:\n{out}"
    );
    assert!(
        out.contains("Command cancelled."),
        "declining the safety prompt must cancel the command, got:\n{out}"
    );
    let hist = sb.history();
    assert!(
        !hist.contains("git push --force"),
        "cancelled risky command must not be recorded in history, got:\n{hist}"
    );
}

#[test]
fn scenario2_e2e_flagged_cmd_is_never_auto_approved_or_persisted() {
    let sb = Sandbox::new();
    // Pre-seed the config so the risky command is already "auto-approved".
    // The safety gate must still fire and the command must never run.
    let cfg_path = sb.home.join("config.json");
    std::fs::write(
        &cfg_path,
        r#"{"auto_approve_cmds": ["git push --force origin main"]}"#,
    )
    .expect("failed to seed config");
    let (out, _) = sb.run(&[], "? run git push --force origin main\nn\n");
    assert!(
        out.contains("[safety]"),
        "safety gate must fire even for a pre-approved risky command, got:\n{out}"
    );
    assert!(
        out.contains("Command cancelled."),
        "declining at the safety gate must cancel, got:\n{out}"
    );
    assert!(
        !out.contains("Auto-approved"),
        "flagged command must never be auto-approved, got:\n{out}"
    );
    assert!(
        !out.contains("[y/N/a]"),
        "flagged command must not reach the cmd confirmation prompt, got:\n{out}"
    );
    let hist = sb.history();
    assert!(
        !hist.contains("git push --force"),
        "flagged cancelled command must not be recorded in history, got:\n{hist}"
    );
}

#[test]
fn scenario2_e2e_always_answer_on_flagged_cmd_is_not_persisted() {
    let sb = Sandbox::new();
    // `git push --force` is flagged by the safety checker; answering `a` at
    // the safety gate is not a yes, so the command is cancelled and nothing
    // is persisted as auto-approved.
    let (out, _) = sb.run(&[], "? run git push --force origin main\na\n");
    assert!(
        out.contains("[safety]"),
        "safety gate must fire, got:\n{out}"
    );
    assert!(
        out.contains("Command cancelled."),
        "non-yes answer at the safety gate must cancel, got:\n{out}"
    );
    let cfg_path = sb.home.join("config.json");
    let cfg_text = std::fs::read_to_string(&cfg_path).unwrap_or_default();
    assert!(
        !cfg_text.contains("git push --force"),
        "flagged command must never be persisted as auto-approved, got:\n{cfg_text}"
    );
}

// ---------------------------------------------------------------------------
// Scenario 3: routing & parsing for goal / flow / flow_analyze payloads
// ---------------------------------------------------------------------------

#[test]
fn scenario3_parse_action_valid_goal_flow_flow_analyze() {
    let goal = parse_action("<action type=\"goal\">fix the build</action>").unwrap();
    assert_eq!(goal.kind, ActionKind::Goal);
    assert_eq!(goal.payload, "fix the build");

    let flow = parse_action("<action type=\"flow\">run tests</action>").unwrap();
    assert_eq!(flow.kind, ActionKind::Flow);
    assert_eq!(flow.payload, "run tests");

    let analyze = parse_action("<action type=\"flow_analyze\">src/main.rs</action>").unwrap();
    assert_eq!(analyze.kind, ActionKind::FlowAnalyze);
    assert_eq!(analyze.payload, "src/main.rs");
}

#[test]
fn scenario3_parse_action_multiline_and_extra_whitespace() {
    let multiline = parse_action(
        "Sure.\n<action type=\"flow\">\n  step one\n  step two\n</action>\nDone.",
    )
    .unwrap();
    assert_eq!(multiline.kind, ActionKind::Flow);
    assert_eq!(multiline.payload, "step one\n  step two");

    let padded = parse_action("<action type=\"goal\">   fix it   </action>").unwrap();
    assert_eq!(padded.payload, "fix it", "payload must be trimmed");
}

#[test]
fn scenario3_strip_action_removes_raw_tags() {
    let text = "Before.\n<action type=\"flow\">run tests</action>\nAfter.";
    let stripped = strip_action(text);
    assert!(
        !stripped.contains("<action") && !stripped.contains("</action>"),
        "raw tags must be stripped from displayed output, got: {stripped:?}"
    );
    assert!(stripped.contains("Before."));
    assert!(stripped.contains("After."));
    assert_eq!(stripped, "Before.\n\nAfter.");
}

#[test]
fn scenario3_malformed_or_unknown_tags_return_none_and_leave_text_unchanged() {
    for text in [
        // unknown type
        "<action type=\"delete\">rm -rf /</action>",
        // missing type attribute
        "<action>ls</action>",
        // unclosed tag
        "<action type=\"goal\">fix the build",
        // empty payload
        "<action type=\"flow\">   </action>",
        // no tag at all
        "just prose, nothing to run",
    ] {
        assert_eq!(
            parse_action(text),
            None,
            "malformed/unknown tag {text:?} must parse to None"
        );
        assert_eq!(
            strip_action(text),
            text,
            "text with unparsable tag must be left unchanged"
        );
    }
}// ---------------------------------------------------------------------------
// Scenario 4: PLAN.md resume fast-path — FlowLoop suggestion
// ---------------------------------------------------------------------------

#[test]
fn scenario4_flow_loop_when_plan_has_unchecked_tasks() {
    let sb = Sandbox::new();
    std::fs::write(
        sb.cwd.join("PLAN.md"),
        "# Plan\n\n- [x] done task\n- [ ] next task\n- [ ] another task\n",
    )
    .expect("failed to write PLAN.md");
    for q in ["riprendi", "continua il piano", "resume", "continue?"] {
        assert_eq!(
            match_fast_path(q, &sb.cwd),
            Some(FastPath::FlowLoop),
            "resume query {q:?} with unchecked tasks must yield FlowLoop"
        );
    }
}

#[test]
fn scenario4_no_flow_loop_without_plan_or_with_only_checked_tasks() {
    let sb = Sandbox::new();
    // No PLAN.md at all.
    for q in ["riprendi", "continua", "resume", "continue"] {
        assert_eq!(
            match_fast_path(q, &sb.cwd),
            None,
            "resume query {q:?} without PLAN.md must NOT match a fast path"
        );
    }
    // PLAN.md with only checked tasks.
    std::fs::write(sb.cwd.join("PLAN.md"), "# Plan\n\n- [x] done\n- [x] all done\n")
        .expect("failed to write PLAN.md");
    for q in ["riprendi", "continua", "resume", "continue?"] {
        assert_eq!(
            match_fast_path(q, &sb.cwd),
            None,
            "resume query {q:?} with only checked tasks must NOT match a fast path"
        );
    }
}

#[test]
fn scenario4_edge_cases_whitespace_and_negative_queries() {
    let sb = Sandbox::new();
    std::fs::write(sb.cwd.join("PLAN.md"), "# Plan\n\n- [ ] pending\n").expect("write PLAN.md");

    // Extra whitespace / mixed case around resume keywords still matches.
    for q in ["  Riprendi  ", "CONTINUA", "  resume  ", "Continue ?"] {
        assert_eq!(
            match_fast_path(q, &sb.cwd),
            Some(FastPath::FlowLoop),
            "normalized resume query {q:?} must still yield FlowLoop"
        );
    }

    // Negative fast-path queries must reach the LLM even with a PLAN.md.
    for q in [
        "what is rust?",
        "how do I install cargo?",
        "explain this error",
        "maybe resume later",
        "resuming the plan sounds good",
    ] {
        assert_eq!(
            match_fast_path(q, &sb.cwd),
            None,
            "general question {q:?} must NOT match a fast path"
        );
    }
}