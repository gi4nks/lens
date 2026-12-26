use crate::ai::stream_chat;
use crate::config::{lens_home_dir, LensConfig};
use crate::harriet::{eval_turn, HarrietDecision};
use crate::policy::ApprovalMode;
use crate::safety::{redact_secrets, SafetyChecker};
use crate::tools::execute_tool_with_approval;
use owo_colors::OwoColorize;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::runtime::Runtime;

const MAX_GOAL_STEPS: usize = 8;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GoalRecord {
    pub id: String,
    pub status: String,
    pub objective: String,
    pub cwd: String,
    pub steps: usize,
    pub summary: String,
    pub timestamp: u64,
    #[serde(default)]
    pub transcript: String,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn load_goal_records(home: &Path) -> Vec<GoalRecord> {
    let path = home.join("goals.json");
    let Ok(raw) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_goal_record(home: &Path, record: &GoalRecord) {
    if let Err(e) = fs::create_dir_all(home) {
        eprintln!("lens: failed to create {}: {}", home.display(), e);
        return;
    }
    let mut sanitized = record.clone();
    sanitized.summary = redact_secrets(&sanitized.summary);
    sanitized.transcript = redact_secrets(&sanitized.transcript);
    let mut records = load_goal_records(home);
    records.retain(|r| r.id != sanitized.id);
    records.insert(0, sanitized);
    records.truncate(50);
    match serde_json::to_string_pretty(&records) {
        Ok(json) => {
            let target = home.join("goals.json");
            let tmp = home.join(format!("goals.json.tmp.{}", std::process::id()));
            if let Err(e) = fs::write(&tmp, json) {
                eprintln!("lens: failed to write {}: {}", tmp.display(), e);
                return;
            }
            if let Err(e) = fs::rename(&tmp, &target) {
                eprintln!("lens: failed to replace {}: {}", target.display(), e);
                let _ = fs::remove_file(&tmp);
            }
        }
        Err(e) => eprintln!("lens: failed to serialize goals.json: {}", e),
    }
}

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
    run_goal_with_approval(rt, cfg, goal_desc, cwd, safety, ApprovalMode::Interactive);
}

/// Approval-mode shim; T5 threads `NonInteractiveStrict` through daemon goals.
pub fn run_goal_with_approval(
    rt: &Runtime,
    cfg: &LensConfig,
    goal_desc: &str,
    cwd: &Path,
    safety: &SafetyChecker,
    approval_mode: ApprovalMode,
) {
    let rec = rt.block_on(run_goal_async_with_approval(
        cfg,
        goal_desc,
        cwd,
        safety,
        approval_mode,
    ));
    save_goal_record(&lens_home_dir(), &rec);
}

pub fn resume_goal(
    rt: &Runtime,
    cfg: &LensConfig,
    id: &str,
    extra_note: Option<&str>,
    fallback_cwd: &Path,
    safety: &SafetyChecker,
) {
    let home = lens_home_dir();
    let records = load_goal_records(&home);
    let Some(existing) = records.into_iter().find(|r| r.id == id) else {
        eprintln!("Goal run `{}` not found.", id);
        return;
    };
    let target_cwd = if Path::new(&existing.cwd).is_dir() {
        std::path::PathBuf::from(&existing.cwd)
    } else {
        fallback_cwd.to_path_buf()
    };
    let mut transcript = if existing.transcript.trim().is_empty() {
        format!(
            "Goal: {}\nPrevious summary: {}\n",
            existing.objective, existing.summary
        )
    } else {
        existing.transcript.clone()
    };
    if let Some(note) = extra_note.map(str::trim).filter(|s| !s.is_empty()) {
        transcript.push_str(&format!("\nUser guidance on resume: {}\n", note));
    } else {
        transcript.push_str("\nSystem: Resuming goal. Continue from the progress above.\n");
    }
    println!(
        "{} {} ({})",
        "↻ Resuming Goal:".cyan().bold(),
        existing.id,
        existing.objective.bold()
    );
    let rec = rt.block_on(execute_goal_loop_with_approval(
        cfg,
        existing.id,
        &existing.objective,
        &target_cwd,
        safety,
        transcript,
        ApprovalMode::Interactive,
    ));
    save_goal_record(&home, &rec);
}

/// Interactive async goal entry point (library API; daemon goals use
/// `run_goal_async_with_approval` with `NonInteractiveStrict`).
#[allow(dead_code)]
pub async fn run_goal_async(
    cfg: &LensConfig,
    goal_desc: &str,
    cwd: &Path,
    safety: &SafetyChecker,
) -> GoalRecord {
    run_goal_async_with_approval(cfg, goal_desc, cwd, safety, ApprovalMode::Interactive).await
}

pub async fn run_goal_async_with_approval(
    cfg: &LensConfig,
    goal_desc: &str,
    cwd: &Path,
    safety: &SafetyChecker,
    approval_mode: ApprovalMode,
) -> GoalRecord {
    let id = format!("goal-{}-{}", now_secs(), std::process::id());
    println!("{} {}", "🎯 Goal:".cyan().bold(), goal_desc.bold());
    let mut transcript = format!("Goal: {}\n", goal_desc);
    if cfg.harriet_enabled {
        match eval_turn("prompt", goal_desc, cwd) {
            HarrietDecision::Context(ctx) => {
                println!("{} {}", "[harriet]".cyan().bold(), ctx.dimmed());
                transcript.push_str(&format!("System (Harriet): {}\n", ctx));
            }
            HarrietDecision::Unavailable(reason) => {
                eprintln!("{} {}", "[harriet unavailable]".yellow().bold(), reason.dimmed());
                transcript.push_str(&format!("System (Harriet unavailable): {}\n", reason));
            }
            HarrietDecision::Pass | HarrietDecision::Block(_) => {}
        }
    }
    execute_goal_loop_with_approval(cfg, id, goal_desc, cwd, safety, transcript, approval_mode)
        .await
}

async fn execute_goal_loop_with_approval(
    cfg: &LensConfig,
    id: String,
    goal_desc: &str,
    cwd: &Path,
    safety: &SafetyChecker,
    mut transcript: String,
    approval_mode: ApprovalMode,
) -> GoalRecord {
    let ts = now_secs();

    let system_prompt = format!(
        "You are Lens Goal Executor in directory `{}` (OS: {}).\n\
         Available tools:\n\
         - fs.list_dir {{ \"path\"?: string }}\n\
         - fs.read_file {{ \"path\": string }}\n\
         - fs.read_many {{ \"paths\": string[] }}\n\
         - fs.apply_patch {{ \"path\": string, \"search\": string, \"replace\": string }}\n\
         - fs.write_file {{ \"path\": string, \"content\": string }}\n\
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

    let mut seen_calls: HashSet<String> = HashSet::new();
    let mut repeat_warnings = 0usize;
    let mut steps_taken = 0usize;
    let mut harriet_stop_checked = false;

    for step in 1..=MAX_GOAL_STEPS {
        steps_taken = step;
        let reply = match stream_chat(cfg, &system_prompt, &transcript, |_| {}).await {
            Ok(r) => r,
            Err(e) => {
                eprintln!("{} {}", "Goal AI error:".red().bold(), e);
                return GoalRecord {
                    id,
                    status: "failed".into(),
                    objective: goal_desc.into(),
                    cwd: cwd.display().to_string(),
                    steps: steps_taken,
                    summary: format!("Goal AI error: {}", e),
                    timestamp: ts,
                    transcript,
                };
            }
        };

        let action = match parse_goal_action(&reply) {
            Ok(a) => a,
            Err(err) => {
                eprintln!("{} {}", "[goal parse error]".yellow(), err);
                transcript.push_str(&format!(
                    "\nSystem: {}\nRespond ONLY with valid JSON.\n",
                    err
                ));
                continue;
            }
        };

        match action {
            GoalAction::Done { summary } => {
                if cfg.harriet_enabled && !harriet_stop_checked && step < MAX_GOAL_STEPS {
                    harriet_stop_checked = true;
                    match eval_turn("stop", &summary, cwd) {
                        HarrietDecision::Block(msg)
                        | HarrietDecision::Context(msg)
                        | HarrietDecision::Unavailable(msg) => {
                            println!("{} {}", "[harriet verify]".yellow().bold(), msg);
                            transcript.push_str(&format!(
                                "\nSystem (Harriet verification): {}\nVerify or run checks before returning done.\n",
                                msg
                            ));
                            continue;
                        }
                        HarrietDecision::Pass => {}
                    }
                }
                println!("{} {}", "✓ Goal complete:".green().bold(), summary);
                return GoalRecord {
                    id,
                    status: "completed".into(),
                    objective: goal_desc.into(),
                    cwd: cwd.display().to_string(),
                    steps: steps_taken,
                    summary,
                    timestamp: ts,
                    transcript,
                };
            }
            GoalAction::Tool {
                tool,
                args,
                thought,
            } => {
                let sig = format!("{}:{}", tool, args);
                if !seen_calls.insert(sig) {
                    repeat_warnings += 1;
                    if repeat_warnings >= 2 {
                        let msg = "Stagnation detected (repeated tool call).".to_string();
                        eprintln!("{}", format!("⚠ {} Stopping goal.", msg).yellow().bold());
                        return GoalRecord {
                            id,
                            status: "stagnated".into(),
                            objective: goal_desc.into(),
                            cwd: cwd.display().to_string(),
                            steps: steps_taken,
                            summary: msg,
                            timestamp: ts,
                            transcript,
                        };
                    }
                    transcript.push_str(&format!(
                        "\nSystem: You already called `{}` with `{}` and received its result above. Do NOT repeat it. Either call a different tool or return {{\"action\":\"done\",\"summary\":\"...\"}}.\n",
                        tool, args
                    ));
                    continue;
                }

                if let Some(t) = thought {
                    println!(
                        "  {} {}",
                        format!("[{}/{}]", step, MAX_GOAL_STEPS).dimmed(),
                        t.dimmed()
                    );
                }
                println!(
                    "  {} {} {}",
                    "→".cyan(),
                    tool.bold(),
                    args.to_string().dimmed()
                );

                let out = execute_tool_with_approval(
                    &tool,
                    &args,
                    cwd,
                    &cfg.default_shell,
                    safety,
                    approval_mode,
                );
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

    let msg = format!("Goal budget exhausted after {} steps.", MAX_GOAL_STEPS);
    eprintln!("{}", format!("⚠ {}", msg).yellow().bold());
    GoalRecord {
        id,
        status: "budget_exhausted".into(),
        objective: goal_desc.into(),
        cwd: cwd.display().to_string(),
        steps: steps_taken,
        summary: msg,
        timestamp: ts,
        transcript,
    }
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

    #[test]
    fn saves_and_loads_goal_records() {
        let tmp = tempfile::tempdir().unwrap();
        let rec = GoalRecord {
            id: "goal-1".into(),
            status: "completed".into(),
            objective: "check status".into(),
            cwd: "/tmp".into(),
            steps: 2,
            summary: "clean".into(),
            timestamp: 1,
            transcript: "Goal: check status".into(),
        };
        save_goal_record(tmp.path(), &rec);
        let loaded = load_goal_records(tmp.path());
        assert_eq!(loaded, vec![rec]);
    }

    #[test]
    fn strict_approval_mode_denies_dangerous_tool_without_prompting() {
        let tmp = tempfile::tempdir().unwrap();
        let safety = SafetyChecker::load(None);
        // Even interactive answers queued for tests must not be consumed in
        // NonInteractiveStrict: every gated call fails closed without stdin.
        crate::policy::set_test_confirmations(&["y", "y", "a"]);
        let out = crate::tools::execute_tool_with_approval(
            "run_command",
            &serde_json::json!({"command": "rm -rf /"}),
            tmp.path(),
            "/bin/sh",
            &safety,
            ApprovalMode::NonInteractiveStrict,
        );
        crate::policy::clear_test_confirmations();
        assert!(!out.ok, "dangerous tool must be denied in strict mode");
        assert!(
            out.output.contains("Blocked") || out.output.contains("unavailable"),
            "expected structured policy denial, got: {}",
            out.output
        );
    }
}
