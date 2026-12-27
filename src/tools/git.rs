use super::process::{run_with_timeout, run_with_timeout_split};
use super::workspace::truncate_str;
use super::{ToolOutput, GIT_PROMPT_TIMEOUT_SECS, GIT_TOOL_TIMEOUT_SECS, MAX_CMD_OUTPUT_BYTES};
use std::path::Path;
use std::process::Command;

pub fn current_git_branch(cwd: &Path) -> Option<String> {
    let mut c = Command::new("git");
    c.args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(cwd);
    let (ok, stdout, _) = run_with_timeout_split(c, GIT_PROMPT_TIMEOUT_SECS).ok()?;
    if !ok {
        return None;
    }
    let branch = stdout.trim().to_string();
    if branch.is_empty() {
        None
    } else {
        Some(branch)
    }
}

pub fn git_prompt_status(cwd: &Path) -> Option<String> {
    let branch = current_git_branch(cwd)?;
    let mut c = Command::new("git");
    c.args(["status", "--porcelain"]).current_dir(cwd);
    let dirty = run_with_timeout_split(c, GIT_PROMPT_TIMEOUT_SECS)
        .map(|(ok, stdout, _)| ok && !stdout.is_empty())
        .unwrap_or(false);
    if dirty {
        Some(format!("{}*", branch))
    } else {
        Some(branch)
    }
}

pub(super) fn run_git(cwd: &Path, args: &[&str], empty_msg: &str) -> ToolOutput {
    let mut c = Command::new("git");
    c.args(args).current_dir(cwd);
    match run_with_timeout(c, GIT_TOOL_TIMEOUT_SECS) {
        Ok((ok, combined)) => {
            let trimmed = combined.trim();
            let output = if trimmed.is_empty() && ok {
                empty_msg.to_string()
            } else {
                truncate_str(trimmed, MAX_CMD_OUTPUT_BYTES)
            };
            ToolOutput { ok, output }
        }
        Err(e) => ToolOutput {
            ok: false,
            output: format!("git error: {}", e),
        },
    }
}
