use crate::ai::stream_chat;
use crate::config::LensConfig;
use crate::safety::SafetyChecker;
use crate::tools::execute_tool;
use owo_colors::OwoColorize;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;
use std::path::Path;
use tokio::runtime::Runtime;

const MAX_GOAL_STEPS: usize = 8;

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum GoalAction {
    Tool {
        tool: String,
        #[serde(default)]
        args: Value,
        #[serde(default)]
        thought: Option<String>,
    },
    Done {
        summary: String,
    },
}

pub fn parse_goal_action(raw: &str) -> Result<GoalAction, String> {
    let trimmed = raw.trim();
    let cleaned = if let Some(rest) = trimmed.strip_prefix("```json") {
        rest.trim_end_matches("```").trim()
    } else if let Some(rest) = trimmed.strip_prefix("```") {
        rest.trim_end_matches("```").trim()
    } else {
        trimmed
    };

    if let Ok(action) = serde_json::from_str::<GoalAction>(cleaned) {
        return Ok(action);
    }
    if let (Some(start), Some(end)) = (cleaned.find('{'), cleaned.rfind('}')) {
        if start < end {
            if let Ok(action) = serde_json::from_str::<GoalAction>(&cleaned[start..=end]) {
                return Ok(action);
            }
        }
    }
    Err(format!("Invalid JSON action from model: {}", cleaned))
}

pub fn run_goal(
    rt: &Runtime,
    cfg: &LensConfig,
    goal_desc: &str,
    cwd: &Path,
    safety: &SafetyChecker,
) {
    println!("{} {}", "🎯 Goal:".cyan().bold(), goal_desc.bold());

    let system_prompt = format!(
        "You are Lens Goal Executor in directory `{}` (OS: {}).\n\
         Available tools:\n\
         - fs.list_dir {{ \"path\"?: string }}\n\
         - fs.read_file {{ \"path\": string }}\n\
         - fs.read_many {{ \"paths\": string[] }}\n\
         - fs.apply_patch {{ \"path\": string, \"search\": string, \"replace\": string }}\n\
         - fs.grep {{ \"pattern\": string }}\n\
         - project.inspect {{}}\n\
         - test.run {{}}\n\
         - git.status {{}}\n\
         - git.diff {{}}\n\
         - git.log {{}}\n\
         - ssh.list_hosts {{}}\n\
         - ssh.inspect_host {{ \"host\": string, \"check\"?: \"uptime\"|\"uname\"|\"df\" }}\n\
         - run_command {{ \"command\": string }}\n\n\
         Respond with ONLY a single JSON object:\n\
         {{\"action\":\"tool\",\"tool\":\"<name>\",\"args\":{{...}},\"thought\":\"<brief reason>\"}}\n\
         OR when the goal is verified complete:\n\
         {{\"action\":\"done\",\"summary\":\"<concise summary>\"}}",
        cwd.display(),
        std::env::consts::OS
    );

    let mut transcript = format!("Goal: {}\n", goal_desc);
    let mut seen_calls: HashSet<String> = HashSet::new();
    let mut repeat_warnings = 0usize;

    for step in 1..=MAX_GOAL_STEPS {
        let reply = match rt.block_on(stream_chat(cfg, &system_prompt, &transcript, |_| {})) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("{} {}", "Goal AI error:".red().bold(), e);
                return;
            }
        };

        let action = match parse_goal_action(&reply) {
            Ok(a) => a,
            Err(err) => {
                eprintln!("{} {}", "[goal parse error]".yellow(), err);
                transcript.push_str(&format!("\nSystem: {}\nRespond ONLY with valid JSON.\n", err));
                continue;
            }
        };

        match action {
            GoalAction::Done { summary } => {
                println!("{} {}", "✓ Goal complete:".green().bold(), summary);
                return;
            }
            GoalAction::Tool { tool, args, thought } => {
                let sig = format!("{}:{}", tool, args);
                if !seen_calls.insert(sig) {
                    repeat_warnings += 1;
                    if repeat_warnings >= 2 {
                        eprintln!("{}", "⚠ Stagnation detected (repeated tool call). Stopping goal.".yellow().bold());
                        return;
                    }
                    transcript.push_str(&format!(
                        "\nSystem: You already called `{}` with `{}` and received its result above. Do NOT repeat it. Either call a different tool or return {{\"action\":\"done\",\"summary\":\"...\"}}.\n",
                        tool, args
                    ));
                    continue;
                }

                if let Some(t) = thought {
                    println!("  {} {}", format!("[{}/{}]", step, MAX_GOAL_STEPS).dimmed(), t.dimmed());
                }
                println!("  {} {} {}", "→".cyan(), tool.bold(), args.to_string().dimmed());

                let out = execute_tool(&tool, &args, cwd, &cfg.default_shell, safety);
                let display_out = if out.output.trim().is_empty() {
                    "(no output)".to_string()
                } else {
                    out.output.clone()
                };
                let preview: String = display_out.lines().take(6).collect::<Vec<_>>().join("\n");
                println!("{}", preview.dimmed());
                transcript.push_str(&format!(
                    "\nStep {} tool `{}` ({}) -> ok={}\nOutput:\n{}\n",
                    step, tool, args, out.ok, display_out
                ));
            }
        }
    }

    eprintln!(
        "{}",
        format!("⚠ Goal budget exhausted after {} steps.", MAX_GOAL_STEPS).yellow().bold()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tool_and_done_json_with_or_without_fences() {
        let tool = parse_goal_action(
            "```json\n{\"action\":\"tool\",\"tool\":\"git.status\",\"args\":{},\"thought\":\"check repo\"}\n```",
        )
        .unwrap();
        assert!(matches!(tool, GoalAction::Tool { .. }));

        let done = parse_goal_action(r#"{"action":"done","summary":"All checks pass"}"#).unwrap();
        assert_eq!(
            done,
            GoalAction::Done {
                summary: "All checks pass".into()
            }
        );
    }
}
