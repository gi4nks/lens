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

pub fn eval_tool(
    tool: &str,
    cmd: Option<&str>,
    path: Option<&str>,
    cwd: &Path,
) -> HarrietDecision {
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
    c.arg("eval").arg("--tool").arg(tool);
    if let Some(command) = cmd {
        c.arg("--cmd").arg(command);
    }
    if let Some(file_path) = path {
        c.arg("--path").arg(file_path);
    }
    c.arg("--cwd").arg(cwd).arg("--json");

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
        .arg("eval")
        .arg("--event")
        .arg(event)
        .arg("--prompt")
        .arg(prompt_or_reply)
        .arg("--cwd")
        .arg(cwd)
        .arg("--json")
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
        .arg("--cwd")
        .arg(cwd)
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
}
