use super::dispatch_inner::execute_tool_with_approval_inner;
use super::{ToolOutput, SSH_TOOL_TIMEOUT_SECS};
use crate::policy::{enforce_policy, ApprovalMode, PolicyDecision, PolicyRequest};
use crate::registry::{find_tool, tool_prompt_listing, TOOLS};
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
    // Canonical tool names resolve their Harriet kind from the registry;
    // callers passing an explicit kind (e.g. "Bash") keep that kind verbatim.
    let kind = find_tool(tool).map(|d| d.harriet_kind).unwrap_or(tool);
    PolicyRequest {
        tool: kind,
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
    match enforce_policy(req) {
        PolicyDecision::Deny(reason) => Some(ToolOutput {
            ok: false,
            output: reason,
        }),
        _ => None,
    }
}

/// Evaluate the mandatory policy gate for a canonical tool descriptor.
pub(super) fn gate_registered_tool(
    tool: &str,
    command: Option<&str>,
    path: Option<&str>,
    cwd: &Path,
    safety: &SafetyChecker,
    approval_mode: ApprovalMode,
    confirm_prompt: String,
) -> Option<ToolOutput> {
    let descriptor = find_tool(tool)?;
    if !descriptor.requires_confirmation {
        return None;
    }
    gate_tool(&tool_policy_request(
        tool,
        command,
        path,
        cwd,
        safety,
        approval_mode,
        confirm_prompt,
    ))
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
    debug_assert!(
        TOOLS.iter().all(|d| {
            find_tool(d.name) == Some(d) && d.aliases.iter().all(|a| find_tool(a) == Some(d))
        }) && tool_prompt_listing().lines().count() == TOOLS.len()
    );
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
