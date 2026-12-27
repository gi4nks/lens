use super::dispatch_inner::execute_tool_with_approval_inner;
use super::{ToolOutput, SSH_TOOL_TIMEOUT_SECS};
use crate::policy::{enforce_policy, ApprovalMode, PolicyDecision, PolicyRequest};
use crate::safety::{redact_secrets, SafetyChecker};
use serde_json::Value;
use std::path::Path;

/// Build the mandatory policy gate request for a tool call.
pub(super) fn tool_policy_request<'a>(
    tool: &'a str,
    command: Option<&'a str>,
    path: Option<&'a str>,
    cwd: &'a Path,
    safety: &'a SafetyChecker,
    approval_mode: ApprovalMode,
    confirm_prompt: String,
) -> PolicyRequest<'a> {
    PolicyRequest {
        tool,
        command,
        path,
        cwd,
        safety,
        approval_mode,
        confirm_prompt: Some(redact_secrets(&confirm_prompt)),
        choice_confirm: false,
        auto_approved: false,
        harriet_binary: None,
    }
}

/// Run the mandatory policy gate; returns `Some(ToolOutput)` when denied.
pub(super) fn gate_tool(req: &PolicyRequest<'_>) -> Option<ToolOutput> {
    if let PolicyDecision::Deny(reason) = enforce_policy(req) {
        Some(ToolOutput {
            ok: false,
            output: reason,
        })
    } else {
        None
    }
}

/// Execute a workspace tool under the given approval mode. Every state-changing
/// branch passes through [`enforce_policy`] before running.
pub fn execute_tool_with_approval(
    tool: &str,
    args: &Value,
    cwd: &Path,
    shell: &str,
    safety: &SafetyChecker,
    approval_mode: ApprovalMode,
) -> ToolOutput {
    execute_tool_with_approval_inner(
        tool,
        args,
        cwd,
        shell,
        safety,
        approval_mode,
        SSH_TOOL_TIMEOUT_SECS,
        None,
        None,
    )
}

/// Thin interactive wrapper over [`execute_tool_with_approval`].
#[allow(dead_code)]
pub fn execute_tool(
    tool: &str,
    args: &Value,
    cwd: &Path,
    shell: &str,
    safety: &SafetyChecker,
) -> ToolOutput {
    execute_tool_with_approval(tool, args, cwd, shell, safety, ApprovalMode::Interactive)
}
