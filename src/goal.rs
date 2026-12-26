use crate::ai::{stream_chat_with_cancel, CancellationToken, STREAM_TOTAL_TIMEOUT};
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
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::runtime::Runtime;

const MAX_GOAL_STEPS: usize = 8;
/// Wall-clock cap for an entire goal run (one per-step stream budget per step).
pub const GOAL_TOTAL_TIMEOUT: Duration =
    Duration::from_secs(STREAM_TOTAL_TIMEOUT.as_secs() * MAX_GOAL_STEPS as u64);
const MAX_ID_BYTES: usize = 128;
const MAX_STATUS_BYTES: usize = 64;
const MAX_OBJECTIVE_BYTES: usize = 2048;
const MAX_TOOL_NAME_BYTES: usize = 128;
const MAX_TEXT_BYTES: usize = 2048;
const MAX_SUMMARY_BYTES: usize = 4096;
const MAX_ARGS_BYTES: usize = 4096;
const MAX_REPLY_BYTES: usize = 4096;
const MAX_TOOL_OUTPUT_BYTES: usize = 16 * 1024;
const MAX_PREVIEW_BYTES: usize = 2048;
const MAX_TRANSCRIPT_BYTES: usize = 64 * 1024;

fn truncate_goal_text(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while !s.is_char_boundary(end) && end > 0 {
        end -= 1;
    }
    format!("{}\n... [truncated]", &s[..end])
}

/// Redact known secrets and cap byte length while preserving newlines.
fn redact_bounded(s: &str, max_bytes: usize) -> String {
    truncate_goal_text(&redact_secrets(s), max_bytes)
}

/// Single-line redacted/bounded text for stderr, stdout, and one-line fields.
fn redact_goal_line(s: &str, max_bytes: usize) -> String {
    truncate_goal_text(&redact_secrets(s).replace(['\r', '\n'], " "), max_bytes)
}

fn sanitize_goal_record(rec: &mut GoalRecord) {
    rec.id = redact_goal_line(&rec.id, MAX_ID_BYTES);
    rec.status = redact_goal_line(&rec.status, MAX_STATUS_BYTES);
    rec.objective = redact_bounded(&rec.objective, MAX_OBJECTIVE_BYTES);
    rec.cwd = redact_goal_line(&rec.cwd, MAX_TEXT_BYTES);
    rec.summary = redact_goal_line(&rec.summary, MAX_SUMMARY_BYTES);
    rec.transcript = redact_bounded(&rec.transcript, MAX_TRANSCRIPT_BYTES);
}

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
    sanitize_goal_record(&mut sanitized);
    let mut records = load_goal_records(home);
    for existing in &mut records {
        sanitize_goal_record(existing);
    }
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

    fn sanitize_action(action: GoalAction) -> GoalAction {
        match action {
            GoalAction::Tool {
                tool,
                args,
                thought,
            } => GoalAction::Tool {
                tool: redact_goal_line(&tool, MAX_TOOL_NAME_BYTES),
                args,
                thought: thought.map(|t| redact_goal_line(&t, MAX_TEXT_BYTES)),
            },
            GoalAction::Done { summary } => GoalAction::Done {
                summary: redact_goal_line(&summary, MAX_SUMMARY_BYTES),
            },
        }
    }

    if let Ok(action) = serde_json::from_str::<GoalAction>(cleaned) {
        return Ok(sanitize_action(action));
    }
    if let (Some(start), Some(end)) = (cleaned.find('{'), cleaned.rfind('}')) {
        if start < end {
            if let Ok(action) = serde_json::from_str::<GoalAction>(&cleaned[start..=end]) {
                return Ok(sanitize_action(action));
            }
        }
    }
    Err(format!(
        "Invalid JSON action from model: {}",
        redact_goal_line(cleaned, MAX_REPLY_BYTES)
    ))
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
        eprintln!("Goal run `{}` not found.", redact_goal_line(id, MAX_ID_BYTES));
        return;
    };
    let target_cwd = if Path::new(&existing.cwd).is_dir() {
        std::path::PathBuf::from(&existing.cwd)
    } else {
        fallback_cwd.to_path_buf()
    };
    let safe_objective = redact_bounded(&existing.objective, MAX_OBJECTIVE_BYTES);
    let safe_id = redact_goal_line(&existing.id, MAX_ID_BYTES);
    let mut transcript = if existing.transcript.trim().is_empty() {
        format!(
            "Goal: {}\nPrevious summary: {}\n",
            safe_objective,
            redact_bounded(&existing.summary, MAX_SUMMARY_BYTES)
        )
    } else {
        redact_bounded(&existing.transcript, MAX_TRANSCRIPT_BYTES)
    };
    if let Some(note) = extra_note.map(str::trim).filter(|s| !s.is_empty()) {
        transcript.push_str(&format!(
            "\nUser guidance on resume: {}\n",
            redact_bounded(note, MAX_TEXT_BYTES)
        ));
    } else {
        transcript.push_str("\nSystem: Resuming goal. Continue from the progress above.\n");
    }
    println!(
        "{} {} ({})",
        "↻ Resuming Goal:".cyan().bold(),
        safe_id,
        safe_objective.bold()
    );
    let rec = rt.block_on(execute_goal_loop_with_approval(
        cfg,
        existing.id,
        &safe_objective,
        &target_cwd,
        safety,
        transcript,
        ApprovalMode::Interactive,
        CancellationToken::new(),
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
    run_goal_async_with_approval_cancellable(cfg, goal_desc, cwd, safety, approval_mode, None).await
}

/// Cancellable goal entry point. An optional external `cancel` token (e.g. a
/// daemon client disconnect) and a wall-clock budget token are combined so an
/// in-flight provider stream or inter-step wait cannot outlive either one.
pub async fn run_goal_async_with_approval_cancellable(
    cfg: &LensConfig,
    goal_desc: &str,
    cwd: &Path,
    safety: &SafetyChecker,
    approval_mode: ApprovalMode,
    cancel: Option<CancellationToken>,
) -> GoalRecord {
    let (deadline_tx, deadline_token) = CancellationToken::pair();
    let (combined_tx, effective) = CancellationToken::pair();
    // Propagate an already-cancelled caller token synchronously so the first
    // step check cannot race the forwarding task.
    if cancel.as_ref().is_some_and(CancellationToken::is_cancelled) {
        let _ = combined_tx.send(true);
    }
    let deadline_task = {
        let deadline_tx = deadline_tx.clone();
        let combined_tx = combined_tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(GOAL_TOTAL_TIMEOUT).await;
            let _ = deadline_tx.send(true);
            let _ = combined_tx.send(true);
        })
    };
    let external_task = cancel.map(|token| {
        let combined_tx = combined_tx.clone();
        tokio::spawn(async move {
            token.cancelled().await;
            let _ = combined_tx.send(true);
        })
    });

    let mut rec = run_goal_async_with_approval_inner(
        cfg,
        goal_desc,
        cwd,
        safety,
        approval_mode,
        effective,
    )
    .await;
    deadline_task.abort();
    if let Some(task) = external_task {
        task.abort();
    }
    if rec.status == "cancelled" && deadline_token.is_cancelled() {
        rec.summary = format!(
            "Goal wall-clock budget ({}s) exceeded.",
            GOAL_TOTAL_TIMEOUT.as_secs()
        );
    }
    rec
}

async fn run_goal_async_with_approval_inner(
    cfg: &LensConfig,
    goal_desc: &str,
    cwd: &Path,
    safety: &SafetyChecker,
    approval_mode: ApprovalMode,
    cancel: CancellationToken,
) -> GoalRecord {
    let id = format!("goal-{}-{}", now_secs(), std::process::id());
    let safe_desc = redact_bounded(goal_desc, MAX_OBJECTIVE_BYTES);
    println!("{} {}", "🎯 Goal:".cyan().bold(), safe_desc.bold());
    let mut transcript = format!("Goal: {}\n", safe_desc);
    if cfg.harriet_enabled {
        match eval_turn("prompt", goal_desc, cwd) {
            HarrietDecision::Context(ctx) => {
                let safe_ctx = redact_goal_line(&ctx, MAX_TEXT_BYTES);
                println!("{} {}", "[harriet]".cyan().bold(), safe_ctx.dimmed());
                transcript.push_str(&format!("System (Harriet): {}\n", safe_ctx));
            }
            HarrietDecision::Unavailable(reason) => {
                let safe_reason = redact_goal_line(&reason, MAX_TEXT_BYTES);
                eprintln!(
                    "{} {}",
                    "[harriet unavailable]".yellow().bold(),
                    safe_reason.dimmed()
                );
                transcript.push_str(&format!("System (Harriet unavailable): {}\n", safe_reason));
            }
            HarrietDecision::Pass | HarrietDecision::Block(_) => {}
        }
    }
    execute_goal_loop_with_approval(
        cfg,
        id,
        &safe_desc,
        cwd,
        safety,
        transcript,
        approval_mode,
        cancel,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn execute_goal_loop_with_approval(
    cfg: &LensConfig,
    id: String,
    goal_desc: &str,
    cwd: &Path,
    safety: &SafetyChecker,
    transcript: String,
    approval_mode: ApprovalMode,
    cancel: CancellationToken,
) -> GoalRecord {
    let mut rec = execute_goal_loop_inner(
        cfg,
        id,
        goal_desc,
        cwd,
        safety,
        transcript,
        approval_mode,
        cancel,
    )
    .await;
    sanitize_goal_record(&mut rec);
    rec
}

fn cancelled_goal_record(
    id: String,
    goal_desc: &str,
    cwd: &Path,
    steps: usize,
    ts: u64,
    transcript: &str,
) -> GoalRecord {
    GoalRecord {
        id,
        status: "cancelled".into(),
        objective: goal_desc.into(),
        cwd: cwd.display().to_string(),
        steps,
        summary: "Goal cancelled.".into(),
        timestamp: ts,
        transcript: redact_bounded(transcript, MAX_TRANSCRIPT_BYTES),
    }
}

#[allow(clippy::too_many_arguments)]
async fn execute_goal_loop_inner(
    cfg: &LensConfig,
    id: String,
    goal_desc: &str,
    cwd: &Path,
    safety: &SafetyChecker,
    mut transcript: String,
    approval_mode: ApprovalMode,
    cancel: CancellationToken,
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
        redact_goal_line(&cwd.display().to_string(), MAX_TEXT_BYTES),
        std::env::consts::OS
    );

    let mut seen_calls: HashSet<String> = HashSet::new();
    let mut repeat_warnings = 0usize;
    let mut steps_taken = 0usize;
    let mut harriet_stop_checked = false;

    for step in 1..=MAX_GOAL_STEPS {
        if cancel.is_cancelled() {
            return cancelled_goal_record(id, goal_desc, cwd, steps_taken, ts, &transcript);
        }
        steps_taken = step;
        let reply = match stream_chat_with_cancel(
            cfg,
            &system_prompt,
            &transcript,
            |_| {},
            cancel.clone(),
            STREAM_TOTAL_TIMEOUT,
        )
        .await
        {
            Ok(r) => r,
            Err(e) => {
                if cancel.is_cancelled() {
                    return cancelled_goal_record(id, goal_desc, cwd, steps_taken, ts, &transcript);
                }
                let safe_err = redact_goal_line(&e.to_string(), MAX_SUMMARY_BYTES);
                eprintln!("{} {}", "Goal AI error:".red().bold(), safe_err);
                return GoalRecord {
                    id,
                    status: "failed".into(),
                    objective: goal_desc.into(),
                    cwd: cwd.display().to_string(),
                    steps: steps_taken,
                    summary: format!("Goal AI error: {}", safe_err),
                    timestamp: ts,
                    transcript: redact_bounded(&transcript, MAX_TRANSCRIPT_BYTES),
                };
            }
        };
        if cancel.is_cancelled() {
            return cancelled_goal_record(id, goal_desc, cwd, steps_taken, ts, &transcript);
        }

        let action = match parse_goal_action(&reply) {
            Ok(a) => a,
            Err(err) => {
                let safe_err = redact_goal_line(&err, MAX_REPLY_BYTES);
                eprintln!("{} {}", "[goal parse error]".yellow(), safe_err);
                transcript.push_str(&format!(
                    "\nSystem: {}\nRespond ONLY with valid JSON.\n",
                    safe_err
                ));
                transcript = redact_bounded(&transcript, MAX_TRANSCRIPT_BYTES);
                continue;
            }
        };

        match action {
            GoalAction::Done { summary } => {
                if cancel.is_cancelled() {
                    return cancelled_goal_record(id, goal_desc, cwd, steps_taken, ts, &transcript);
                }
                let summary = redact_goal_line(&summary, MAX_SUMMARY_BYTES);
                if cfg.harriet_enabled && !harriet_stop_checked && step < MAX_GOAL_STEPS {
                    harriet_stop_checked = true;
                    match eval_turn("stop", &summary, cwd) {
                        HarrietDecision::Block(msg)
                        | HarrietDecision::Context(msg)
                        | HarrietDecision::Unavailable(msg) => {
                            let safe_msg = redact_goal_line(&msg, MAX_TEXT_BYTES);
                            println!("{} {}", "[harriet verify]".yellow().bold(), safe_msg);
                            transcript.push_str(&format!(
                                "\nSystem (Harriet verification): {}\nVerify or run checks before returning done.\n",
                                safe_msg
                            ));
                            transcript = redact_bounded(&transcript, MAX_TRANSCRIPT_BYTES);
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
                    transcript: redact_bounded(&transcript, MAX_TRANSCRIPT_BYTES),
                };
            }
            GoalAction::Tool {
                tool,
                args,
                thought,
            } => {
                let safe_tool = redact_goal_line(&tool, MAX_TOOL_NAME_BYTES);
                let safe_args = redact_goal_line(&args.to_string(), MAX_ARGS_BYTES);
                let sig = format!("{}:{}", safe_tool, safe_args);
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
                            transcript: redact_bounded(&transcript, MAX_TRANSCRIPT_BYTES),
                        };
                    }
                    transcript.push_str(&format!(
                        "\nSystem: You already called `{}` with `{}` and received its result above. Do NOT repeat it. Either call a different tool or return {{\"action\":\"done\",\"summary\":\"...\"}}.\n",
                        safe_tool, safe_args
                    ));
                    transcript = redact_bounded(&transcript, MAX_TRANSCRIPT_BYTES);
                    continue;
                }

                if let Some(t) = thought {
                    let safe_thought = redact_goal_line(&t, MAX_TEXT_BYTES);
                    println!(
                        "  {} {}",
                        format!("[{}/{}]", step, MAX_GOAL_STEPS).dimmed(),
                        safe_thought.dimmed()
                    );
                }
                println!(
                    "  {} {} {}",
                    "→".cyan(),
                    safe_tool.bold(),
                    safe_args.dimmed()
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
                    redact_bounded(&out.output, MAX_TOOL_OUTPUT_BYTES)
                };
                let preview: String = redact_goal_line(
                    &display_out.lines().take(6).collect::<Vec<_>>().join("\n"),
                    MAX_PREVIEW_BYTES,
                );
                println!("{}", preview.dimmed());
                transcript.push_str(&format!(
                    "\nStep {} tool `{}` ({}) -> ok={}\nOutput:\n{}\n",
                    step, safe_tool, safe_args, out.ok, display_out
                ));
                transcript = redact_bounded(&transcript, MAX_TRANSCRIPT_BYTES);
                if cancel.is_cancelled() {
                    return cancelled_goal_record(id, goal_desc, cwd, steps_taken, ts, &transcript);
                }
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
        transcript: redact_bounded(&transcript, MAX_TRANSCRIPT_BYTES),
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

    #[test]
    fn parse_error_is_bounded_and_redacted() {
        let api_key = "sk-abcdefghijklmnopqrstuvwxyz1234";
        let bearer = "Bearer mysecrettoken12345";
        let password = "password=hunter2secret";
        let raw = format!(
            "invalid model reply {} {} {} {}",
            api_key,
            bearer,
            password,
            "x".repeat(20_000)
        );
        let err = parse_goal_action(&raw).unwrap_err();
        assert!(err.contains("[REDACTED]"), "expected redaction: {}", err);
        assert!(!err.contains(api_key));
        assert!(!err.contains("mysecrettoken12345"));
        assert!(!err.contains("hunter2secret"));
        assert!(
            err.len() <= MAX_REPLY_BYTES + 128,
            "parse error must be bounded, got {} bytes",
            err.len()
        );
    }

    #[test]
    fn parsed_action_strings_are_redacted() {
        let api_key = "sk-abcdefghijklmnopqrstuvwxyz1234";
        let done = parse_goal_action(&format!(
            r#"{{"action":"done","summary":"finished {} with password=hunter2secret"}}"#,
            api_key
        ))
        .unwrap();
        assert_eq!(
            done,
            GoalAction::Done {
                summary: "finished [REDACTED] with password=[REDACTED]".into()
            }
        );

        let tool = parse_goal_action(&format!(
            r#"{{"action":"tool","tool":"git.status","args":{{}},"thought":"use Bearer tokensecret999 and {}"}}"#,
            api_key
        ))
        .unwrap();
        match tool {
            GoalAction::Tool { thought, .. } => {
                let thought = thought.unwrap_or_default();
                assert!(thought.contains("[REDACTED]"));
                assert!(!thought.contains(api_key));
                assert!(!thought.contains("tokensecret999"));
            }
            other => panic!("expected tool action, got {:?}", other),
        }
    }

    #[test]
    fn printed_and_transcript_payloads_redact_and_bound_secrets() {
        let api_key = "sk-abcdefghijklmnopqrstuvwxyz1234";
        let payloads = [
            "{\"command\":\"curl -H 'Authorization: Bearer mysecrettoken123' -d password=hunter2secret\"}".to_string(),
            format!("Harriet verification: {} Bearer mysecrettoken123", api_key),
            format!("AI error: {} password=hunter2secret", api_key),
            format!("tool output: {} Bearer mysecrettoken123", api_key),
        ];
        for raw in payloads {
            let line = redact_goal_line(&raw, MAX_ARGS_BYTES);
            let bounded = redact_bounded(&raw, MAX_TOOL_OUTPUT_BYTES);
            for sanitized in [&line, &bounded] {
                assert!(!sanitized.contains(api_key));
                assert!(!sanitized.contains("mysecrettoken123"));
                assert!(!sanitized.contains("hunter2secret"));
                assert!(sanitized.contains("[REDACTED]"));
            }
        }
        let huge = "x".repeat(20_000);
        assert!(redact_goal_line(&huge, MAX_TEXT_BYTES).len() <= MAX_TEXT_BYTES + 32);
        assert!(redact_bounded(&huge, MAX_TRANSCRIPT_BYTES).len() <= MAX_TRANSCRIPT_BYTES + 32);
    }

    #[test]
    fn save_goal_record_redacts_all_string_fields_and_goal_json() {
        let tmp = tempfile::tempdir().unwrap();
        let api_key = "sk-abcdefghijklmnopqrstuvwxyz1234";
        let bearer = "Bearer mysecrettoken12345";
        let password = "password=hunter2secret";
        let secret_cwd = format!("/tmp/{}", api_key);

        // Seed a pre-existing record so the rewritten goals.json must also be clean.
        let existing = format!(
            r#"[{{"id":"goal-old-{}","status":"completed","objective":"old {}","cwd":"{}","steps":1,"summary":"old {}","timestamp":1,"transcript":"old {}"}}]"#,
            api_key, api_key, secret_cwd, bearer, password
        );
        fs::write(tmp.path().join("goals.json"), existing).unwrap();

        let rec = GoalRecord {
            id: format!("goal-{}", api_key),
            status: format!("completed {}", bearer),
            objective: format!("deploy {} {}", api_key, password),
            cwd: secret_cwd.clone(),
            steps: 2,
            summary: format!("summary {} {} {}", api_key, bearer, password),
            timestamp: 2,
            transcript: format!("transcript {} {} {}", api_key, bearer, password),
        };
        save_goal_record(tmp.path(), &rec);

        let raw = fs::read_to_string(tmp.path().join("goals.json")).unwrap();
        for secret in [api_key, "mysecrettoken12345", "hunter2secret"] {
            assert!(!raw.contains(secret), "goals.json leaked {}: {}", secret, raw);
        }
        assert!(raw.contains("[REDACTED]"));

        let loaded = load_goal_records(tmp.path());
        assert_eq!(loaded.len(), 2);
        for entry in &loaded {
            for field in [
                &entry.id,
                &entry.status,
                &entry.objective,
                &entry.cwd,
                &entry.summary,
                &entry.transcript,
            ] {
                assert!(!field.contains(api_key));
                assert!(!field.contains("mysecrettoken12345"));
                assert!(!field.contains("hunter2secret"));
            }
        }
        assert_eq!(loaded[0].id, "goal-[REDACTED]");
        assert_eq!(loaded[0].steps, rec.steps);
    }

    #[tokio::test]
    async fn cancellation_short_circuits_goal_before_provider_call() {
        let (tx, cancel) = CancellationToken::pair();
        let _ = tx.send(true);
        let cfg = LensConfig {
            endpoint: Some("http://127.0.0.1:1".to_string()),
            ..LensConfig::default()
        };
        let tmp = tempfile::tempdir().unwrap();
        let safety = SafetyChecker::load(None);
        let rec = run_goal_async_with_approval_cancellable(
            &cfg,
            "say hello",
            tmp.path(),
            &safety,
            ApprovalMode::NonInteractiveStrict,
            Some(cancel),
        )
        .await;
        assert_eq!(rec.status, "cancelled");
        assert_eq!(rec.steps, 0);
        assert_eq!(rec.summary, "Goal cancelled.");
    }
}
