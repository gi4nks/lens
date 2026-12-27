use crate::config::LensConfig;
use crate::db::LensDb;
use crate::policy::{ApprovalMode, PolicyRequest};
use crate::safety::SafetyChecker;
use crate::tasks::TaskManager;
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use tokio::runtime::Runtime;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct SlashOutcome {
    pub quit: bool,
    pub exit_code: Option<i32>,
    pub edited_line: Option<String>,
}

/// Build the mandatory interactive policy gate request for a slash-handled command.
pub(super) fn command_policy_request<'a>(
    command: &'a str,
    cwd: &'a Path,
    safety: &'a SafetyChecker,
    confirm_prompt: String,
) -> PolicyRequest<'a> {
    PolicyRequest {
        tool: "Bash",
        command: Some(command),
        path: None,
        cwd,
        safety,
        approval_mode: ApprovalMode::Interactive,
        confirm_prompt: Some(confirm_prompt),
        choice_confirm: false,
        auto_approved: false,
        harriet_binary: None,
    }
}

pub(super) fn parse_duration_secs(spec: &str) -> Option<i64> {
    let trimmed = spec.trim();
    if let Some(d) = trimmed.strip_suffix('d') {
        return d.parse::<i64>().ok().map(|v| v * 86_400);
    }
    if let Some(h) = trimmed.strip_suffix('h') {
        return h.parse::<i64>().ok().map(|v| v * 3_600);
    }
    if let Some(m) = trimmed.strip_suffix('m') {
        return m.parse::<i64>().ok().map(|v| v * 60);
    }
    trimmed.parse::<i64>().ok()
}

pub(super) fn copy_to_clipboard(text: &str) -> Result<(), String> {
    let candidates: &[(&str, &[&str])] = &[
        ("pbcopy", &[]),
        ("wl-copy", &[]),
        ("xclip", &["-selection", "clipboard"]),
    ];
    for (bin, args) in candidates {
        if let Ok(mut child) = Command::new(bin).args(*args).stdin(Stdio::piped()).spawn() {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            if child.wait().map(|s| s.success()).unwrap_or(false) {
                return Ok(());
            }
        }
    }
    Err("No clipboard utility found (tried pbcopy, wl-copy, xclip)".to_string())
}

/// Shared resources and mutable session state threaded through slash commands.
///
/// Groups the arguments historically passed one-by-one to `handle_slash` so
/// command handlers can access them through one cohesive context handle.
pub struct AppContext<'a> {
    /// Current working directory of the interactive session.
    pub cwd: &'a Path,
    /// Lens home directory holding config, database, and daemon socket files.
    pub home: &'a Path,
    /// SQLite history database.
    pub db: &'a LensDb,
    /// Mutable Lens configuration persisted by config-mutating slash commands.
    pub cfg: &'a mut LensConfig,
    /// Tokio runtime used for async AI, daemon, and Sapiens calls.
    pub rt: &'a Runtime,
    /// Built-in safety checker used by the policy gate.
    pub safety: &'a SafetyChecker,
    /// Background shell task manager.
    pub tasks: &'a mut TaskManager,
    /// Environment variables inherited by executed shell commands.
    pub env_vars: &'a HashMap<String, String>,
    /// Transcribed session lines available to `/export`.
    pub session_log: &'a mut Vec<String>,
    /// Conversation turns sent to the AI provider.
    pub ai_turns: &'a mut Vec<(String, String)>,
    /// Most recent AI answer, used by `/copy`.
    pub last_ai_answer: &'a mut Option<String>,
}
