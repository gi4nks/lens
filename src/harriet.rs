use serde::Deserialize;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HarrietDecision {
    Pass,
    Block(String),
    Context(String),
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
    decision: String,
    #[serde(default)]
    actions: Vec<HarrietActionJson>,
}

#[derive(Deserialize)]
struct HarrietTurnEvalJson {
    #[serde(default)]
    actions: Vec<HarrietActionJson>,
}

pub fn harriet_binary() -> Option<String> {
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
        return HarrietDecision::Pass;
    };
    if parsed.decision == "block" {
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
        return HarrietDecision::Block(msg);
    }
    HarrietDecision::Pass
}

pub fn parse_turn_eval_json(raw: &str) -> HarrietDecision {
    let Ok(parsed) = serde_json::from_str::<HarrietTurnEvalJson>(raw.trim()) else {
        return HarrietDecision::Pass;
    };
    let blocks: Vec<String> = parsed
        .actions
        .iter()
        .filter(|a| matches!(a.kind.as_deref(), Some("gate_deny") | Some("block")))
        .filter_map(|a| a.reason.clone().or_else(|| a.text.clone()))
        .collect();
    if !blocks.is_empty() {
        return HarrietDecision::Block(blocks.join("; "));
    }
    let contexts: Vec<String> = parsed
        .actions
        .iter()
        .filter_map(|a| a.text.clone().or_else(|| a.reason.clone()))
        .collect();
    if !contexts.is_empty() {
        return HarrietDecision::Context(contexts.join("\n"));
    }
    HarrietDecision::Pass
}

pub fn is_trivial_readonly_command(cmd: &str) -> bool {
    let trimmed = cmd.trim();
    if trimmed.is_empty()
        || trimmed.contains('|')
        || trimmed.contains("&&")
        || trimmed.contains("||")
        || trimmed.contains(';')
        || trimmed.contains('>')
        || trimmed.contains('<')
        || trimmed.contains('`')
        || trimmed.contains("$(")
    {
        return false;
    }
    let mut parts = trimmed.split_whitespace();
    let Some(first) = parts.next() else {
        return false;
    };
    if matches!(
        first,
        "ls" | "pwd" | "echo" | "cat" | "head" | "tail" | "wc" | "which" | "whoami" | "date"
    ) {
        return true;
    }
    if first == "git" {
        if let Some(sub) = parts.next() {
            return matches!(sub, "status" | "log" | "diff" | "branch" | "show");
        }
    }
    false
}

/// Build the argv for `harriet eval --tool ...` (without the binary name).
/// Working-directory context is passed via `Command::current_dir`, not a flag.
pub fn harriet_eval_tool_args(
    tool: &str,
    cmd: Option<&str>,
    path: Option<&str>,
) -> Vec<String> {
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

pub fn eval_tool(tool: &str, cmd: Option<&str>, path: Option<&str>, cwd: &Path) -> HarrietDecision {
    if tool == "Bash" {
        if let Some(command) = cmd {
            if is_trivial_readonly_command(command) {
                return HarrietDecision::Pass;
            }
        }
    }
    let Some(bin) = harriet_binary() else {
        return HarrietDecision::Pass;
    };
    let mut c = Command::new(bin);
    c.args(harriet_eval_tool_args(tool, cmd, path));
    c.current_dir(cwd);

    let Ok(out) = c.output() else {
        return HarrietDecision::Pass;
    };
    if !out.status.success() {
        return HarrietDecision::Pass;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    parse_tool_eval_json(&stdout)
}

pub fn eval_turn(event: &str, prompt_or_reply: &str, cwd: &Path) -> HarrietDecision {
    let Some(bin) = harriet_binary() else {
        return HarrietDecision::Pass;
    };
    let Ok(out) = Command::new(bin)
        .args(harriet_eval_turn_args(event, prompt_or_reply))
        .current_dir(cwd)
        .output()
    else {
        return HarrietDecision::Pass;
    };
    if !out.status.success() {
        return HarrietDecision::Pass;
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

        assert_eq!(parse_tool_eval_json("not json"), HarrietDecision::Pass);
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
    }

    #[test]
    fn skips_harriet_spawn_only_for_trivial_readonly_commands() {
        assert!(is_trivial_readonly_command("ls -la"));
        assert!(is_trivial_readonly_command("git status"));
        assert!(!is_trivial_readonly_command("rm -rf /"));
        assert!(!is_trivial_readonly_command("ls -la | rm -rf /"));
        assert!(!is_trivial_readonly_command("echo hi && rm -rf /"));
    }

    #[test]
    fn eval_tool_args_match_supported_cli_flags() {
        assert_eq!(
            harriet_eval_tool_args("Bash", Some("rm -rf /tmp/x"), Some("/tmp/x"), ),
            vec![
                "eval", "--tool", "Bash", "--cmd", "rm -rf /tmp/x", "--path", "/tmp/x", "--json"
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
            vec!["eval", "--event", "prompt", "--prompt", "fix the bug", "--json"]
        );
    }

    #[test]
    fn argv_helpers_never_emit_unsupported_cwd_flag() {
        let tool_args = harriet_eval_tool_args("Bash", Some("rm -rf /tmp/x"), Some("/tmp/x"));
        let turn_args = harriet_eval_turn_args("stop", "done");
        for arg in tool_args.iter().chain(turn_args.iter()) {
            assert_ne!(arg, "--cwd");
            assert!(!arg.starts_with("--cwd"), "unexpected --cwd flag in {:?}", arg);
        }
        // `run_doctor` invokes the binary with only the `doctor` subcommand.
        let doctor_args = vec!["doctor".to_string()];
        assert!(!doctor_args.iter().any(|a| a == "--cwd"));
    }

    #[test]
    fn parsers_fail_open_on_unexpected_output() {
        // Malformed JSON, empty output, and unexpected shapes must all fall
        // open to Pass so harriet outages never block tool use.
        assert_eq!(parse_tool_eval_json(""), HarrietDecision::Pass);
        assert_eq!(parse_tool_eval_json("{"), HarrietDecision::Pass);
        assert_eq!(
            parse_tool_eval_json(r#"{"unexpected":"shape"}"#),
            HarrietDecision::Pass
        );
        assert_eq!(
            parse_tool_eval_json(r#"{"decision":"allow"}"#),
            HarrietDecision::Pass
        );

        assert_eq!(parse_turn_eval_json(""), HarrietDecision::Pass);
        assert_eq!(parse_turn_eval_json("not json at all"), HarrietDecision::Pass);
        assert_eq!(
            parse_turn_eval_json(r#"{"unexpected":"shape"}"#),
            HarrietDecision::Pass
        );
        assert_eq!(
            parse_turn_eval_json(r#"{"actions":[{"kind":"inject_context","reason":"nudge"}]}"#),
            HarrietDecision::Context("nudge".into())
        );
    }

    #[test]
    fn eval_paths_fail_open_when_harriet_is_unavailable() {
        // With no `harriet` binary on PATH, eval_tool/eval_turn must return
        // Pass rather than error, and run_doctor must report a clean error
        // (not panic) when the binary is missing.
        let cwd = std::path::Path::new(".");
        if harriet_binary().is_none() {
            assert_eq!(
                eval_tool("Bash", Some("rm -rf /tmp/x"), None, cwd),
                HarrietDecision::Pass
            );
            assert_eq!(eval_turn("prompt", "hello", cwd), HarrietDecision::Pass);
            assert!(run_doctor(cwd).is_err());
        }
    }
}
