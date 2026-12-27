pub mod context;
pub mod dispatch;
pub mod dispatch_inner;
pub mod git;
pub mod process;
pub mod ssh;
pub mod workspace;

#[cfg(test)]
mod tests;

pub use self::context::{
    build_cwd_context, build_cwd_context_with_docs, extract_mentioned_files_context,
};
#[allow(unused_imports)]
pub use self::dispatch::{execute_tool, execute_tool_with_approval};
#[allow(unused_imports)]
pub use self::git::{current_git_branch, git_prompt_status};
pub(crate) use self::process::run_with_timeout;
#[allow(unused_imports)]
pub use self::ssh::{list_ssh_hosts, parse_ssh_hosts_from};

const MAX_READ_BYTES: usize = 16 * 1024;
const MAX_STREAM_BYTES: usize = MAX_READ_BYTES;
const MAX_DIR_ENTRIES: usize = 100;
const MAX_CMD_OUTPUT_BYTES: usize = 8 * 1024;
const GIT_PROMPT_TIMEOUT_SECS: u64 = 5;
const GIT_TOOL_TIMEOUT_SECS: u64 = 15;
const GREP_TIMEOUT_SECS: u64 = 30;
const SSH_TOOL_TIMEOUT_SECS: u64 = 15;

#[derive(Debug, Clone)]
pub struct ToolOutput {
    pub ok: bool,
    pub output: String,
}

pub fn normalize_tool_name(name: &str) -> &str {
    match name.trim() {
        "git" | "git_status" => "git.status",
        "git_diff" => "git.diff",
        "git_log" => "git.log",
        "ls" | "list_dir" => "fs.list_dir",
        "cat" | "read_file" => "fs.read_file",
        "grep" | "search" => "fs.grep",
        "inspect" | "project_inspect" => "project.inspect",
        "read_many" => "fs.read_many",
        "apply_patch" | "patch" => "fs.apply_patch",
        "write_file" => "fs.write_file",
        "test" | "test_run" => "test.run",
        "ssh_list" => "ssh.list_hosts",
        "ssh_inspect" => "ssh.inspect_host",
        "shell" | "exec" => "run_command",
        other => other,
    }
}

#[cfg(test)]
use self::dispatch::tool_policy_request;
#[cfg(test)]
use self::dispatch_inner::execute_tool_with_approval_inner;
#[cfg(test)]
use self::process::run_with_timeout_split;
#[cfg(test)]
use self::workspace::{redact_tool_output, resolve_within_workspace};
#[cfg(test)]
use crate::policy::ApprovalMode;
#[cfg(test)]
use crate::safety::SafetyChecker;
#[cfg(test)]
use std::fs;
#[cfg(test)]
use std::path::PathBuf;
#[cfg(test)]
use std::process::Command;
#[cfg(test)]
use std::time::Duration;
