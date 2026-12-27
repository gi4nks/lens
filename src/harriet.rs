use crate::policy::audit_log;
use crate::safety::redact_secrets;
use serde::Deserialize;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HarrietDecision {
    Pass,
    Block(String),
    Context(String),
    /// Policy decision could not be established; callers must fail closed.
    Unavailable(String),
}

#[derive(Deserialize)]
struct HarrietActionJson {
    #[serde(default, rename = "ruleId")]
    rule_id: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    text: Option<String>,
}

#[derive(Deserialize)]
struct HarrietToolEvalJson {
    #[serde(default)]
    decision: Option<String>,
    #[serde(default)]
    actions: Vec<HarrietActionJson>,
}

#[derive(Deserialize)]
struct HarrietTurnEvalJson {
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    band: Option<String>,
    #[serde(default)]
    decision: Option<String>,
    #[serde(default)]
    actions: Option<Vec<HarrietActionJson>>,
}

/// Fail closed with a redacted, single-line audit record.
fn unavailable(reason: &str) -> HarrietDecision {
    let clean = redact_secrets(&reason.replace(['\r', '\n'], " "));
    audit_log("harriet-unavailable", &clean);
    HarrietDecision::Unavailable(clean)
}

pub fn harriet_binary() -> Option<String> {
    if let Ok(override_path) = std::env::var("LENS_HARRIET_BIN") {
        let trimmed = override_path.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("harriet");
            if candidate.is_file() {
                return Some(candidate.display().to_string());
            }
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let local = Path::new(&home).join(".local/bin/harriet");
        if local.is_file() {
            return Some(local.display().to_string());
        }
    }
    None
}

pub fn parse_tool_eval_json(raw: &str) -> HarrietDecision {
    let Ok(parsed) = serde_json::from_str::<HarrietToolEvalJson>(raw.trim()) else {
        return unavailable("invalid Harriet tool eval JSON");
    };
    match parsed.decision.as_deref() {
        Some("pass") => HarrietDecision::Pass,
        Some("block") => {
            let reasons: Vec<String> = parsed
                .actions
                .iter()
                .filter_map(|a| {
                    a.reason
                        .clone()
                        .or_else(|| a.text.clone())
                        .or_else(|| a.rule_id.clone())
                })
                .collect();
            let msg = if reasons.is_empty() {
                "Blocked by Harriet policy".to_string()
            } else {
                reasons.join("; ")
            };
            HarrietDecision::Block(msg)
        }
        Some(other) => unavailable(&format!("unknown Harriet tool decision: {}", other)),
        None => unavailable("missing Harriet tool decision"),
    }
}

pub fn parse_turn_eval_json(raw: &str) -> HarrietDecision {
    let Ok(parsed) = serde_json::from_str::<HarrietTurnEvalJson>(raw.trim()) else {
        return unavailable("invalid Harriet turn eval JSON");
    };
    if parsed.kind.is_none()
        && parsed.band.is_none()
        && parsed.decision.is_none()
        && parsed.actions.is_none()
    {
        return unavailable("unexpected Harriet turn eval JSON shape");
    }
    if let Some(band) = parsed.band.as_deref() {
        if !matches!(band, "pass" | "nudge" | "block") {
            return unavailable(&format!("unknown Harriet turn band: {}", band));
        }
    }
    match parsed.decision.as_deref() {
        Some("pass") | None => {}
        Some("block") => {
            let reasons: Vec<String> = parsed
                .actions
                .as_deref()
                .unwrap_or_default()
                .iter()
                .filter_map(|a| a.reason.clone().or_else(|| a.text.clone()))
                .collect();
            let msg = if reasons.is_empty() {
                "Blocked by Harriet policy".to_string()
            } else {
                reasons.join("; ")
            };
            return HarrietDecision::Block(msg);
        }
        Some(other) => return unavailable(&format!("unknown Harriet turn decision: {}", other)),
    }
    let actions = parsed.actions.unwrap_or_default();
    let blocks: Vec<String> = actions
        .iter()
        .filter(|a| matches!(a.kind.as_deref(), Some("gate_deny") | Some("block")))
        .filter_map(|a| a.reason.clone().or_else(|| a.text.clone()))
        .collect();
    if !blocks.is_empty() {
        return HarrietDecision::Block(blocks.join("; "));
    }
    let contexts: Vec<String> = actions
        .iter()
        .filter_map(|a| a.text.clone().or_else(|| a.reason.clone()))
        .collect();
    if !contexts.is_empty() {
        return HarrietDecision::Context(contexts.join("\n"));
    }
    HarrietDecision::Pass
}

/// Build the argv for `harriet eval --tool ...` (without the binary name).
/// Working-directory context is passed via `Command::current_dir`, not a flag.
pub fn harriet_eval_tool_args(tool: &str, cmd: Option<&str>, path: Option<&str>) -> Vec<String> {
    let mut args = vec!["eval".to_string(), "--tool".to_string(), tool.to_string()];
    if let Some(command) = cmd {
        args.push("--cmd".to_string());
        args.push(command.to_string());
    }
    if let Some(file_path) = path {
        args.push("--path".to_string());
        args.push(file_path.to_string());
    }
    args.push("--json".to_string());
    args
}

/// Build the argv for `harriet eval --event ...` (without the binary name).
pub fn harriet_eval_turn_args(event: &str, prompt_or_reply: &str) -> Vec<String> {
    vec![
        "eval".to_string(),
        "--event".to_string(),
        event.to_string(),
        "--prompt".to_string(),
        prompt_or_reply.to_string(),
        "--json".to_string(),
    ]
}

/// Default-binary convenience wrapper; kept as a public helper (`enforce_policy`
/// calls `eval_tool_with_binary` directly).
#[allow(dead_code)]
pub fn eval_tool(tool: &str, cmd: Option<&str>, path: Option<&str>, cwd: &Path) -> HarrietDecision {
    eval_tool_with_binary(None, tool, cmd, path, cwd)
}

/// Evaluate a tool call with an explicit Harriet binary override (for mock tests).
pub fn eval_tool_with_binary(
    binary: Option<&str>,
    tool: &str,
    cmd: Option<&str>,
    path: Option<&str>,
    cwd: &Path,
) -> HarrietDecision {
    let Some(bin) = binary.map(str::to_string).or_else(harriet_binary) else {
        return unavailable("harriet binary unavailable");
    };
    let mut c = Command::new(&bin);
    c.args(harriet_eval_tool_args(tool, cmd, path));
    c.current_dir(cwd);

    let out = match c.output() {
        Ok(out) => out,
        Err(e) => return unavailable(&format!("harriet spawn failed: {}", e)),
    };
    if !out.status.success() {
        return unavailable(&format!("harriet eval exited with status {}", out.status));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    parse_tool_eval_json(&stdout)
}

/// Default-binary convenience wrapper; goal runs use `eval_turn_with_binary`
/// so an optional private override can make policy checks deterministic.
#[allow(dead_code)]
pub fn eval_turn(event: &str, prompt_or_reply: &str, cwd: &Path) -> HarrietDecision {
    eval_turn_with_binary(None, event, prompt_or_reply, cwd)
}

/// Evaluate a turn event with an explicit Harriet binary override (for mock tests).
/// Goal runs thread an optional private override here for both `prompt` and
/// every `stop` check so policy decisions remain deterministic in tests.
pub fn eval_turn_with_binary(
    binary: Option<&str>,
    event: &str,
    prompt_or_reply: &str,
    cwd: &Path,
) -> HarrietDecision {
    let Some(bin) = binary.map(str::to_string).or_else(harriet_binary) else {
        return unavailable("harriet binary unavailable");
    };
    let out = match Command::new(&bin)
        .args(harriet_eval_turn_args(event, prompt_or_reply))
        .current_dir(cwd)
        .output()
    {
        Ok(out) => out,
        Err(e) => return unavailable(&format!("harriet spawn failed: {}", e)),
    };
    if !out.status.success() {
        return unavailable(&format!("harriet eval exited with status {}", out.status));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    parse_turn_eval_json(&stdout)
}

pub fn run_doctor(cwd: &Path) -> Result<String, String> {
    let bin = harriet_binary().ok_or_else(|| "`harriet` binary not found in PATH".to_string())?;
    let out = Command::new(bin)
        .arg("doctor")
        .current_dir(cwd)
        .output()
        .map_err(|e| format!("Failed to run harriet doctor: {}", e))?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(text.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tool_block_and_pass_decisions() {
        let block_json = r#"{"kind":"tool","decision":"block","actions":[{"ruleId":"deny-destructive-shell","reason":"Blocked by safety gate"}]}"#;
        assert_eq!(
            parse_tool_eval_json(block_json),
            HarrietDecision::Block("Blocked by safety gate".into())
        );

        let pass_json = r#"{"kind":"tool","decision":"pass","actions":[]}"#;
        assert_eq!(parse_tool_eval_json(pass_json), HarrietDecision::Pass);

        assert!(matches!(
            parse_tool_eval_json("not json"),
            HarrietDecision::Unavailable(_)
        ));
    }

    #[test]
    fn parses_turn_eval_context_and_block() {
        let ctx_json = r#"{"kind":"prompt","band":"nudge","actions":[{"kind":"inject_context","text":"Run tests before claiming done."}]}"#;
        assert_eq!(
            parse_turn_eval_json(ctx_json),
            HarrietDecision::Context("Run tests before claiming done.".into())
        );

        let empty_json = r#"{"kind":"stop","band":"pass","actions":[]}"#;
        assert_eq!(parse_turn_eval_json(empty_json), HarrietDecision::Pass);

        let deny_json = r#"{"kind":"stop","band":"block","actions":[{"kind":"gate_deny","reason":"Verified result required"}]}"#;
        assert_eq!(
            parse_turn_eval_json(deny_json),
            HarrietDecision::Block("Verified result required".into())
        );
    }

    #[test]
    fn eval_tool_args_match_supported_cli_flags() {
        assert_eq!(
            harriet_eval_tool_args("Bash", Some("rm -rf /tmp/x"), Some("/tmp/x"),),
            vec![
                "eval",
                "--tool",
                "Bash",
                "--cmd",
                "rm -rf /tmp/x",
                "--path",
                "/tmp/x",
                "--json"
            ]
        );
        assert_eq!(
            harriet_eval_tool_args("Edit", None, Some("src/main.rs")),
            vec!["eval", "--tool", "Edit", "--path", "src/main.rs", "--json"]
        );
    }

    #[test]
    fn eval_turn_args_match_supported_cli_flags() {
        assert_eq!(
            harriet_eval_turn_args("prompt", "fix the bug"),
            vec![
                "eval",
                "--event",
                "prompt",
                "--prompt",
                "fix the bug",
                "--json"
            ]
        );
    }

    #[test]
    fn argv_helpers_never_emit_unsupported_cwd_flag() {
        let tool_args = harriet_eval_tool_args("Bash", Some("rm -rf /tmp/x"), Some("/tmp/x"));
        let turn_args = harriet_eval_turn_args("stop", "done");
        for arg in tool_args.iter().chain(turn_args.iter()) {
            assert_ne!(arg, "--cwd");
            assert!(
                !arg.starts_with("--cwd"),
                "unexpected --cwd flag in {:?}",
                arg
            );
        }
        // `run_doctor` invokes the binary with only the `doctor` subcommand.
        let doctor_args = ["doctor".to_string()];
        assert!(!doctor_args.iter().any(|a| a == "--cwd"));
    }

    #[test]
    fn parsers_fail_closed_on_unexpected_output() {
        // Malformed JSON, empty output, and unexpected shapes must all yield
        // Unavailable so callers cannot silently bypass Harriet.
        for raw in [
            "",
            "{",
            r#"{"unexpected":"shape"}"#,
            r#"{"decision":"allow"}"#,
            r#"{"actions":[]}"#,
        ] {
            assert!(
                matches!(parse_tool_eval_json(raw), HarrietDecision::Unavailable(_)),
                "tool eval {raw:?} must fail closed"
            );
        }

        for raw in [
            "",
            "not json at all",
            r#"{"unexpected":"shape"}"#,
            r#"{"kind":"stop","band":"unknown","actions":[]}"#,
            r#"{"kind":"stop","band":"pass","decision":"maybe","actions":[]}"#,
        ] {
            assert!(
                matches!(parse_turn_eval_json(raw), HarrietDecision::Unavailable(_)),
                "turn eval {raw:?} must fail closed"
            );
        }
        assert_eq!(
            parse_turn_eval_json(r#"{"actions":[{"kind":"inject_context","reason":"nudge"}]}"#),
            HarrietDecision::Context("nudge".into())
        );
    }

    #[cfg(unix)]
    fn mock_harriet(dir: &std::path::Path, name: &str, body: &str) -> String {
        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        fs::write(&path, format!("#!/bin/sh\n{}\n", body)).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path.display().to_string()
    }

    #[cfg(unix)]
    #[test]
    fn eval_tool_with_binary_covers_pass_block_invalid_nonzero_and_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let cwd = tmp.path();
        let missing = Some("/nonexistent/lens-mock-harriet-binary");

        let pass = mock_harriet(
            cwd,
            "pass.sh",
            r#"printf '%s' '{"kind":"tool","decision":"pass","actions":[]}'"#,
        );
        assert_eq!(
            eval_tool_with_binary(Some(&pass), "Bash", Some("ls -la"), None, cwd),
            HarrietDecision::Pass,
            "trivial readonly-looking commands must not bypass Harriet"
        );

        let block = mock_harriet(
            cwd,
            "block.sh",
            r#"printf '%s' '{"kind":"tool","decision":"block","actions":[{"reason":"Mock deny"}]}'"#,
        );
        assert_eq!(
            eval_tool_with_binary(Some(&block), "Bash", Some("ls -la"), None, cwd),
            HarrietDecision::Block("Mock deny".into())
        );

        let invalid = mock_harriet(cwd, "invalid.sh", "printf '%s' 'not json'");
        assert!(matches!(
            eval_tool_with_binary(Some(&invalid), "Bash", Some("echo hi"), None, cwd),
            HarrietDecision::Unavailable(_)
        ));

        let nonzero = mock_harriet(cwd, "nonzero.sh", "exit 2");
        assert!(matches!(
            eval_tool_with_binary(Some(&nonzero), "Bash", Some("echo hi"), None, cwd),
            HarrietDecision::Unavailable(_)
        ));

        assert!(matches!(
            eval_tool_with_binary(missing, "Bash", Some("echo hi"), None, cwd),
            HarrietDecision::Unavailable(_)
        ));
    }

    #[cfg(unix)]
    #[test]
    fn eval_turn_with_binary_handles_valid_and_failed_evaluations() {
        let tmp = tempfile::tempdir().unwrap();
        let cwd = tmp.path();

        let pass = mock_harriet(
            cwd,
            "turn-pass.sh",
            r#"printf '%s' '{"kind":"stop","band":"pass","decision":"pass","actions":[]}'"#,
        );
        assert_eq!(
            eval_turn_with_binary(Some(&pass), "stop", "done", cwd),
            HarrietDecision::Pass
        );

        let block = mock_harriet(
            cwd,
            "turn-block.sh",
            r#"printf '%s' '{"kind":"stop","band":"block","actions":[{"kind":"gate_deny","reason":"Verify first"}]}'"#,
        );
        assert_eq!(
            eval_turn_with_binary(Some(&block), "stop", "done", cwd),
            HarrietDecision::Block("Verify first".into())
        );

        let invalid = mock_harriet(cwd, "turn-invalid.sh", "printf '%s' '{'");
        assert!(matches!(
            eval_turn_with_binary(Some(&invalid), "prompt", "hello", cwd),
            HarrietDecision::Unavailable(_)
        ));

        assert!(matches!(
            eval_turn_with_binary(
                Some("/nonexistent/lens-mock-harriet-binary"),
                "prompt",
                "hello",
                cwd
            ),
            HarrietDecision::Unavailable(_)
        ));
    }

    #[test]
    fn eval_paths_fail_closed_when_harriet_is_unavailable() {
        // Missing binary must yield Unavailable (never Pass), and run_doctor
        // must report a clean error (not panic) when no binary is present.
        let cwd = std::path::Path::new(".");
        let missing = Some("/nonexistent/lens-mock-harriet-binary");
        assert!(matches!(
            eval_tool_with_binary(missing, "Bash", Some("rm -rf /tmp/x"), None, cwd),
            HarrietDecision::Unavailable(_)
        ));
        assert!(matches!(
            eval_turn_with_binary(missing, "prompt", "hello", cwd),
            HarrietDecision::Unavailable(_)
        ));
        if harriet_binary().is_none() {
            assert!(run_doctor(cwd).is_err());
        }
    }
}
