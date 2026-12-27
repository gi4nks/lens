use crate::policy::{enforce_policy, ApprovalMode, PolicyDecision, PolicyRequest};
use crate::safety::{redact_secrets, SafetyChecker};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use tokio::io::AsyncReadExt;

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

/// Resolves `rel` inside `root`, rejecting symlink components and dangling links.
/// For creation targets that do not yet exist, the deepest existing ancestor is
/// canonicalized and verified against `root_canon` before the missing components
/// are appended.
///
/// TOCTOU limitation: calls to this helper (including `checked_within_workspace`)
/// narrow but do not eliminate symlink-swap races. Because Rust's std FS API does
/// not expose directory-descriptor-relative `openat(O_NOFOLLOW)` operations here,
/// a component swapped between the check and the subsequent read/write can still
/// redirect the target.
fn resolve_within_workspace(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let root_canon = root
        .canonicalize()
        .map_err(|e| format!("Invalid workspace root: {}", e))?;
    let target = if Path::new(rel).is_absolute() {
        PathBuf::from(rel)
    } else {
        root_canon.join(rel)
    };

    let mut cursor = target.as_path();
    let mut missing = Vec::new();
    loop {
        match fs::symlink_metadata(cursor) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(format!("Symlink component not allowed: {}", rel));
            }
            Ok(_) => {
                let canon = cursor
                    .canonicalize()
                    .map_err(|e| format!("Path error ({}): {}", rel, e))?;
                if !canon.starts_with(&root_canon) {
                    return Err(format!("Path escapes workspace: {}", rel));
                }
                let mut resolved = canon;
                for part in missing.iter().rev() {
                    resolved.push(part);
                }
                return Ok(resolved);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let Some(name) = cursor.file_name() else {
                    return Err(format!("Path error ({}): {}", rel, e));
                };
                missing.push(name.to_os_string());
                cursor = match cursor.parent() {
                    Some(parent) => parent,
                    None => return Err(format!("Path error ({}): {}", rel, e)),
                };
            }
            Err(e) => return Err(format!("Path error ({}): {}", rel, e)),
        }
    }
}

/// Re-validates a resolved path immediately before a read/write syscall.
/// See `resolve_within_workspace` for the TOCTOU/openat limitation.
fn checked_within_workspace(root: &Path, path: &Path) -> Result<PathBuf, String> {
    resolve_within_workspace(root, &path.to_string_lossy())
}

fn truncate_str(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while !s.is_char_boundary(end) && end > 0 {
        end -= 1;
    }
    format!("{}\n... [truncated]", &s[..end])
}

/// Single choke point for every `ToolOutput`: redact known secret patterns,
/// then enforce a uniform byte ceiling on success and error results alike.
fn redact_tool_output(mut out: ToolOutput) -> ToolOutput {
    out.output = truncate_str(&redact_secrets(&out.output), MAX_READ_BYTES);
    out
}

pub fn current_git_branch(cwd: &Path) -> Option<String> {
    let mut c = Command::new("git");
    c.args(["rev-parse", "--abbrev-ref", "HEAD"]).current_dir(cwd);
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

pub fn build_cwd_context(cwd: &Path) -> String {
    build_cwd_context_with_docs(cwd, true)
}

pub fn build_cwd_context_with_docs(cwd: &Path, include_docs: bool) -> String {
    let mut entries = Vec::new();
    if let Ok(rd) = fs::read_dir(cwd) {
        for entry in rd.flatten().take(40) {
            let name = entry.file_name().to_string_lossy().to_string();
            let suffix = if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                "/"
            } else {
                ""
            };
            entries.push(format!("{}{}", name, suffix));
        }
    }
    entries.sort();
    let list = if entries.is_empty() {
        "(empty directory)".to_string()
    } else {
        entries.join(", ")
    };
    let mut ctx = format!("CWD `{}` entries: {}", cwd.display(), list);

    if let Some(branch) = current_git_branch(cwd) {
        ctx.push_str(&format!("\nGit branch: {}", branch));
    }

    if include_docs {
        for doc_name in ["AGENTS.md", "README.md"] {
            let doc_path = resolve_within_workspace(cwd, doc_name)
                .and_then(|p| checked_within_workspace(cwd, &p));
            if let Ok(doc_path) = doc_path {
                if let Ok(raw) = fs::read_to_string(&doc_path) {
                    let excerpt: String = raw.lines().take(15).collect::<Vec<_>>().join("\n");
                    if !excerpt.trim().is_empty() {
                        ctx.push_str(&format!(
                            "\nProject `{}` excerpt:\n{}",
                            doc_name,
                            truncate_str(excerpt.trim(), 1024)
                        ));
                        break;
                    }
                }
            }
        }
    }

    ctx
}

pub fn extract_mentioned_files_context(cwd: &Path, query: &str) -> String {
    let mut attached = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let dir_entries: Vec<String> = fs::read_dir(cwd)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();

    for raw_tok in query.split_whitespace() {
        if attached.len() >= 2 {
            break;
        }
        let tok = raw_tok.trim_matches(|c: char| {
            !c.is_ascii_alphanumeric() && c != '.' && c != '_' && c != '-' && c != '/'
        });
        if tok.len() < 3 {
            continue;
        }
        let candidate_name = if let Some(exact_name) = dir_entries
            .iter()
            .find(|name| name.eq_ignore_ascii_case(tok))
        {
            resolve_within_workspace(cwd, exact_name)
                .ok()
                .map(|p| (exact_name.clone(), p))
        } else if let Ok(p) = resolve_within_workspace(cwd, tok) {
            if p.is_file() {
                Some((tok.to_string(), p))
            } else {
                None
            }
        } else {
            None
        };

        if let Some((label, path)) = candidate_name {
            if seen.insert(label.clone()) {
                if let Ok(path) = checked_within_workspace(cwd, &path) {
                    if let Ok(content) = fs::read_to_string(&path) {
                        attached.push(format!(
                            "--- File `{}` ---\n{}",
                            label,
                            truncate_str(&content, 4096)
                        ));
                    }
                }
            }
        }
    }

    attached.join("\n\n")
}

/// Drains a child stream until EOF while keeping memory bounded. Excess bytes
/// are discarded (not left in the pipe) so a chatty child never blocks.
async fn drain_stream<R: tokio::io::AsyncRead + Unpin>(
    stream: Option<R>,
) -> Result<String, String> {
    let Some(mut stream) = stream else {
        return Ok(String::new());
    };
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match stream.read(&mut chunk).await {
            Ok(0) => return Ok(String::from_utf8_lossy(&buf).into_owned()),
            Ok(n) => {
                if buf.len() < MAX_STREAM_BYTES {
                    let take = n.min(MAX_STREAM_BYTES - buf.len());
                    buf.extend_from_slice(&chunk[..take]);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("Read error: {}", e)),
        }
    }
}

/// Signal the child's dedicated process group so grandchildren spawned by
/// `run_command` cannot survive a timeout.
#[cfg(unix)]
fn kill_process_group(pid: Option<u32>) {
    if let Some(pid) = pid {
        // SAFETY: the child was spawned with `process_group(0)`, so its pid is
        // the leader of a dedicated process group; a negative pid targets it.
        unsafe {
            libc::kill(-(pid as libc::pid_t), libc::SIGKILL);
        }
    }
}

#[cfg(not(unix))]
fn kill_process_group(_pid: Option<u32>) {}

/// Runs `cmd` under a wall-clock deadline, draining stdout and stderr
/// concurrently so neither pipe can fill and deadlock the child.
async fn run_command_async(
    cmd: Command,
    timeout_secs: u64,
) -> Result<(bool, String, String), String> {
    let mut tokio_cmd = tokio::process::Command::from(cmd);
    tokio_cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    tokio_cmd.process_group(0);
    let mut child = tokio_cmd
        .spawn()
        .map_err(|e| format!("Spawn error: {}", e))?;
    let pid = child.id();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);

    let completion = tokio::select! {
        result = async {
            tokio::join!(child.wait(), drain_stream(stdout), drain_stream(stderr))
        } => result,
        _ = tokio::time::sleep_until(deadline) => {
            kill_process_group(pid);
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(format!("Command timed out after {}s", timeout_secs));
        }
    };

    let (status, out, err) = completion;
    let status = status.map_err(|e| format!("Wait error: {}", e))?;
    Ok((status.success(), out?, err?))
}

fn run_with_timeout_split(
    cmd: Command,
    timeout_secs: u64,
) -> Result<(bool, String, String), String> {
    match tokio::runtime::Handle::try_current() {
        Ok(handle) if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
            // Inside the multi-threaded async goal executor: hand the blocking
            // wait off without stalling one of its worker threads.
            tokio::task::block_in_place(|| handle.block_on(run_command_async(cmd, timeout_secs)))
        }
        Ok(_) => {
            // A current-thread runtime cannot use `block_in_place`; run the
            // async wait on a dedicated thread with a fresh current-thread runtime.
            std::thread::scope(|scope| {
                scope
                    .spawn(|| {
                        tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build()
                            .map_err(|e| format!("Runtime error: {}", e))?
                            .block_on(run_command_async(cmd, timeout_secs))
                    })
                    .join()
                    .unwrap_or_else(|_| Err("Subprocess runtime panicked".into()))
            })
        }
        Err(_) => tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("Runtime error: {}", e))?
            .block_on(run_command_async(cmd, timeout_secs)),
    }
}

/// Runs `cmd` synchronously under a wall-clock deadline with process-group kill
/// on timeout, returning `(success, combined_stdout_and_stderr)`.
pub(crate) fn run_with_timeout(cmd: Command, timeout_secs: u64) -> Result<(bool, String), String> {
    let (ok, out, err) = run_with_timeout_split(cmd, timeout_secs)?;
    Ok((ok, format!("{}{}", out, err)))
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

pub fn list_ssh_hosts() -> Vec<String> {
    let Ok(home) = std::env::var("HOME") else {
        return Vec::new();
    };
    list_ssh_hosts_in(Path::new(&home))
}

/// Same as [`list_ssh_hosts`], with an explicit home directory for scoped tests.
fn list_ssh_hosts_in(home: &Path) -> Vec<String> {
    let Ok(raw) = fs::read_to_string(home.join(".ssh/config")) else {
        return Vec::new();
    };
    parse_ssh_hosts_from(&raw)
}

pub fn parse_ssh_hosts_from(raw: &str) -> Vec<String> {
    let mut hosts = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') || trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        if let Some(key) = parts.next() {
            if key.eq_ignore_ascii_case("Host") {
                for alias in parts {
                    if !alias.contains('*') && !alias.contains('?') && !alias.starts_with('!') {
                        hosts.push(alias.to_string());
                    }
                }
            }
        }
    }
    hosts
}

fn run_git(cwd: &Path, args: &[&str], empty_msg: &str) -> ToolOutput {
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

/// Build the mandatory policy gate request for a tool call.
fn tool_policy_request<'a>(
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
fn gate_tool(req: &PolicyRequest<'_>) -> Option<ToolOutput> {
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

// Internal test seams (SSH timeout, home config, fake binary) need more than 7 args.
#[allow(clippy::too_many_arguments)]
fn execute_tool_with_approval_inner(
    tool: &str,
    args: &Value,
    cwd: &Path,
    shell: &str,
    safety: &SafetyChecker,
    approval_mode: ApprovalMode,
    ssh_timeout_secs: u64,
    ssh_home: Option<&Path>,
    ssh_path: Option<&Path>,
) -> ToolOutput {
    let out = (|| -> ToolOutput {
        match normalize_tool_name(tool) {
        "fs.read_file" => {
            let Some(path) = args.get("path").and_then(|v| v.as_str()) else {
                return ToolOutput {
                    ok: false,
                    output: "Missing required arg: path".into(),
                };
            };
            match resolve_within_workspace(cwd, path)
                .and_then(|p| checked_within_workspace(cwd, &p))
                .and_then(|p| fs::read_to_string(&p).map_err(|e| format!("Read error: {}", e)))
            {
                Ok(content) => ToolOutput {
                    ok: true,
                    output: truncate_str(&content, MAX_READ_BYTES),
                },
                Err(e) => ToolOutput {
                    ok: false,
                    output: e,
                },
            }
        }
        "fs.list_dir" => {
            let rel = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            match resolve_within_workspace(cwd, rel)
                .and_then(|dir| checked_within_workspace(cwd, &dir))
                .and_then(|dir| {
                    let entries = fs::read_dir(&dir).map_err(|e| format!("Read dir error: {}", e))?;
                    let mut names = Vec::new();
                    for entry in entries.flatten().take(MAX_DIR_ENTRIES) {
                        let name = entry.file_name().to_string_lossy().to_string();
                        let suffix = if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                            "/"
                        } else {
                            ""
                        };
                        names.push(format!("{}{}", name, suffix));
                    }
                    names.sort();
                    Ok(names.join("\n"))
                }) {
                Ok(list) => ToolOutput {
                    ok: true,
                    output: list,
                },
                Err(e) => ToolOutput {
                    ok: false,
                    output: e,
                },
            }
        }
        "git.status" => run_git(cwd, &["status", "--short"], "(working tree clean)"),
        "git.diff" => run_git(cwd, &["diff", "--no-ext-diff"], "(no unstaged diff)"),
        "git.log" => run_git(cwd, &["log", "-n", "10", "--oneline"], "(no commits)"),
        "fs.grep" => {
            let Some(pattern) = args.get("pattern").and_then(|v| v.as_str()) else {
                return ToolOutput {
                    ok: false,
                    output: "Missing required arg: pattern".into(),
                };
            };
            let mut c = Command::new("rg");
            c.args(["-n", "--max-count", "40", "--", pattern])
                .current_dir(cwd);
            // `rg` may be absent from a minimal PATH; fall back to POSIX grep
            // with `-e` and `--` so leading-dash patterns cannot become options.
            let result = match run_with_timeout(c, GREP_TIMEOUT_SECS) {
                Err(e) if e.contains("No such file or directory") => {
                    let mut c = Command::new("grep");
                    // `-E` keeps `|`/`+`/`?` alternation semantics aligned with `rg`;
                    // `-e` still prevents leading-dash patterns from becoming options.
                    c.args([
                        "-E",
                        "-r",
                        "-n",
                        "-e",
                        pattern,
                        "--exclude-dir=.git",
                        "--",
                        ".",
                    ])
                    .current_dir(cwd);
                    run_with_timeout(c, GREP_TIMEOUT_SECS)
                }
                other => other,
            };
            match result {
                Ok((ok, combined)) => {
                    let text = combined.trim().to_string();
                    let output = if text.is_empty() {
                        "(no matches)".to_string()
                    } else {
                        truncate_str(&text, MAX_CMD_OUTPUT_BYTES)
                    };
                    ToolOutput {
                        ok: ok || text.is_empty(),
                        output,
                    }
                }
                Err(e) => ToolOutput {
                    ok: false,
                    output: format!("grep error: {}", e),
                },
            }
        }
        "project.inspect" => {
            let manifests = [
                "Cargo.toml",
                "package.json",
                "go.mod",
                "Makefile",
                "README.md",
            ];
            let mut found = Vec::new();
            for m in manifests {
                if let Ok(p) = resolve_within_workspace(cwd, m)
                    .and_then(|p| checked_within_workspace(cwd, &p))
                {
                    let head = fs::read_to_string(&p)
                        .unwrap_or_default()
                        .lines()
                        .take(12)
                        .collect::<Vec<_>>()
                        .join("\n");
                    found.push(format!("=== {} ===\n{}", m, head));
                }
            }
            if found.is_empty() {
                ToolOutput {
                    ok: true,
                    output: "(no known root manifests found)".into(),
                }
            } else {
                ToolOutput {
                    ok: true,
                    output: truncate_str(&found.join("\n\n"), MAX_READ_BYTES),
                }
            }
        }
        "fs.read_many" => {
            let Some(arr) = args.get("paths").and_then(|v| v.as_array()) else {
                return ToolOutput {
                    ok: false,
                    output: "Missing required arg: paths (array)".into(),
                };
            };
            let mut chunks = Vec::new();
            for p_val in arr.iter().take(4) {
                let Some(rel) = p_val.as_str() else { continue };
                match resolve_within_workspace(cwd, rel)
                    .and_then(|p| checked_within_workspace(cwd, &p))
                    .and_then(|p| fs::read_to_string(&p).map_err(|e| format!("Read error: {}", e)))
                {
                    Ok(content) => {
                        chunks.push(format!("=== {} ===\n{}", rel, truncate_str(&content, 4096)))
                    }
                    Err(e) => chunks.push(format!("=== {} (error) ===\n{}", rel, e)),
                }
            }
            ToolOutput {
                ok: true,
                output: truncate_str(&chunks.join("\n\n"), MAX_READ_BYTES),
            }
        }
        "fs.apply_patch" => {
            let Some(path) = args.get("path").and_then(|v| v.as_str()) else {
                return ToolOutput {
                    ok: false,
                    output: "Missing required arg: path".into(),
                };
            };
            let Some(search) = args.get("search").and_then(|v| v.as_str()) else {
                return ToolOutput {
                    ok: false,
                    output: "Missing required arg: search".into(),
                };
            };
            let Some(replace) = args.get("replace").and_then(|v| v.as_str()) else {
                return ToolOutput {
                    ok: false,
                    output: "Missing required arg: replace".into(),
                };
            };
            let resolved = match resolve_within_workspace(cwd, path) {
                Ok(p) => p,
                Err(e) => {
                    return ToolOutput {
                        ok: false,
                        output: e,
                    }
                }
            };
            let current = match checked_within_workspace(cwd, &resolved)
                .map_err(|e| format!("Read error: {}", e))
                .and_then(|p| fs::read_to_string(&p).map_err(|e| format!("Read error: {}", e)))
            {
                Ok(c) => c,
                Err(e) => {
                    return ToolOutput {
                        ok: false,
                        output: e,
                    }
                }
            };
            let count = current.matches(search).count();
            if count != 1 {
                return ToolOutput {
                    ok: false,
                    output: format!(
                        "Expected exactly 1 match for `search` in {}, found {}",
                        path, count
                    ),
                };
            }
            println!(
                "  [patch] {} (-{} chars / +{} chars)",
                path,
                search.len(),
                replace.len()
            );
            if let Some(denied) = gate_tool(&tool_policy_request(
                "Edit",
                None,
                Some(path),
                cwd,
                safety,
                approval_mode,
                format!("[patch] Apply change to `{}`?", path),
            )) {
                return denied;
            }
            let updated = current.replacen(search, replace, 1);
            match checked_within_workspace(cwd, &resolved)
                .map_err(|e| format!("Write error: {}", e))
                .and_then(|p| fs::write(&p, updated).map_err(|e| format!("Write error: {}", e)))
            {
                Ok(_) => ToolOutput {
                    ok: true,
                    output: format!("Patched {}", path),
                },
                Err(e) => ToolOutput {
                    ok: false,
                    output: e,
                },
            }
        }
        "fs.write_file" => {
            let Some(path) = args.get("path").and_then(|v| v.as_str()) else {
                return ToolOutput {
                    ok: false,
                    output: "Missing required arg: path".into(),
                };
            };
            let Some(content) = args.get("content").and_then(|v| v.as_str()) else {
                return ToolOutput {
                    ok: false,
                    output: "Missing required arg: content".into(),
                };
            };
            let target = match resolve_within_workspace(cwd, path) {
                Ok(p) => p,
                Err(e) => {
                    return ToolOutput {
                        ok: false,
                        output: e,
                    }
                }
            };
            let target = match checked_within_workspace(cwd, &target) {
                Ok(p) => p,
                Err(e) => {
                    return ToolOutput {
                        ok: false,
                        output: e,
                    }
                }
            };
            if let Some(denied) = gate_tool(&tool_policy_request(
                "Write",
                None,
                Some(path),
                cwd,
                safety,
                approval_mode,
                format!(
                    "[write] Write {} bytes to `{}`?",
                    content.len(),
                    target.display()
                ),
            )) {
                return denied;
            }
            let target = match checked_within_workspace(cwd, &target) {
                Ok(p) => p,
                Err(e) => {
                    return ToolOutput {
                        ok: false,
                        output: e,
                    }
                }
            };
            if let Some(parent) = target.parent() {
                let _ = fs::create_dir_all(parent);
            }
            match checked_within_workspace(cwd, &target)
                .and_then(|p| fs::write(&p, content).map_err(|e| format!("Write error: {}", e)))
            {
                Ok(_) => ToolOutput {
                    ok: true,
                    output: format!("Wrote {} ({} bytes)", path, content.len()),
                },
                Err(e) => ToolOutput {
                    ok: false,
                    output: e,
                },
            }
        }
        "test.run" => {
            let test_cmd: Option<&[&str]> = if cwd.join("Cargo.toml").exists() {
                Some(&["cargo", "test"])
            } else if cwd.join("package.json").exists() {
                Some(&["npm", "test"])
            } else if cwd.join("go.mod").exists() {
                Some(&["go", "test", "./..."])
            } else {
                None
            };
            let Some(cmd_parts) = test_cmd else {
                return ToolOutput {
                    ok: false,
                    output: "No supported test manifest (Cargo.toml, package.json, go.mod) found."
                        .into(),
                };
            };
            let display_cmd = cmd_parts.join(" ");
            if let Some(denied) = gate_tool(&tool_policy_request(
                "Bash",
                Some(&display_cmd),
                None,
                cwd,
                safety,
                approval_mode,
                format!("[test] Run `{}`?", display_cmd),
            )) {
                return denied;
            }
            let mut c = Command::new(cmd_parts[0]);
            c.args(&cmd_parts[1..]).current_dir(cwd);
            match run_with_timeout(c, 120) {
                Ok((ok, combined)) => ToolOutput {
                    ok,
                    output: truncate_str(combined.trim(), MAX_CMD_OUTPUT_BYTES),
                },
                Err(e) => ToolOutput {
                    ok: false,
                    output: e,
                },
            }
        }
        "ssh.list_hosts" => {
            let Ok(home) = std::env::var("HOME") else {
                return ToolOutput {
                    ok: false,
                    output: "HOME not set".into(),
                };
            };
            let cfg_path = Path::new(&home).join(".ssh").join("config");
            match fs::read_to_string(&cfg_path) {
                Ok(raw) => {
                    let hosts = parse_ssh_hosts_from(&raw);
                    if hosts.is_empty() {
                        ToolOutput {
                            ok: true,
                            output: "(no SSH aliases found)".into(),
                        }
                    } else {
                        ToolOutput {
                            ok: true,
                            output: hosts.join("\n"),
                        }
                    }
                }
                Err(e) => ToolOutput {
                    ok: false,
                    output: format!("Cannot read ~/.ssh/config: {}", e),
                },
            }
        }
        "ssh.inspect_host" => {
            let Some(host) = args.get("host").and_then(|v| v.as_str()) else {
                return ToolOutput {
                    ok: false,
                    output: "Missing required arg: host".into(),
                };
            };
            if host.starts_with('-') || host.chars().any(|c| c.is_whitespace()) {
                return ToolOutput {
                    ok: false,
                    output: "Invalid SSH host alias".into(),
                };
            }
            // Only explicitly configured aliases may be inspected; validate before
            // policy prompts or spawn so arbitrary targets cannot be probed.
            let known_hosts = match ssh_home {
                Some(home) => list_ssh_hosts_in(home),
                None => list_ssh_hosts(),
            };
            if !known_hosts.iter().any(|alias| alias == host) {
                return ToolOutput {
                    ok: false,
                    output: format!("Unknown SSH host alias: {}", host),
                };
            }
            let check = args
                .get("check")
                .and_then(|v| v.as_str())
                .unwrap_or("uptime");
            let remote_cmd = match check {
                "uptime" => "uptime",
                "uname" => "uname -a",
                "df" => "df -h",
                other => {
                    return ToolOutput {
                        ok: false,
                        output: format!("Unknown SSH check: {}", other),
                    };
                }
            };
            if let Some(denied) = gate_tool(&tool_policy_request(
                "Bash",
                Some(remote_cmd),
                None,
                cwd,
                safety,
                approval_mode,
                format!("[ssh] Run `{}` on `{}`?", remote_cmd, host),
            )) {
                return denied;
            }
            let mut c = Command::new("ssh");
            if let Some(path) = ssh_path {
                c.env("PATH", path);
            }
            c.args([
                "-o",
                "BatchMode=yes",
                "-o",
                "StrictHostKeyChecking=yes",
                "-o",
                "ClearAllForwardings=yes",
                "-o",
                "ConnectTimeout=5",
                host,
                remote_cmd,
            ]);
            match run_with_timeout_split(c, ssh_timeout_secs) {
                Ok((ok, stdout, stderr)) => {
                    let combined = format!("{}{}", stdout, stderr);
                    ToolOutput {
                        ok,
                        output: truncate_str(
                            &redact_secrets(combined.trim()),
                            MAX_CMD_OUTPUT_BYTES,
                        ),
                    }
                }
                Err(e) => ToolOutput {
                    ok: false,
                    output: format!("ssh error: {}", e),
                },
            }
        }
        "run_command" => {
            let Some(cmd) = args.get("command").and_then(|v| v.as_str()) else {
                return ToolOutput {
                    ok: false,
                    output: "Missing required arg: command".into(),
                };
            };
            if let Some(denied) = gate_tool(&tool_policy_request(
                "Bash",
                Some(cmd),
                None,
                cwd,
                safety,
                approval_mode,
                format!("[goal] Run `{}`?", cmd),
            )) {
                return denied;
            }

            let mut c = Command::new(shell);
            c.arg("-c").arg(cmd).current_dir(cwd);
            match run_with_timeout(c, 30) {
                Ok((ok, combined)) => {
                    let trimmed = combined.trim();
                    let output = if trimmed.is_empty() && ok {
                        "(working tree clean)".to_string()
                    } else {
                        truncate_str(trimmed, MAX_CMD_OUTPUT_BYTES)
                    };
                    ToolOutput { ok, output }
                }
                Err(e) => ToolOutput {
                    ok: false,
                    output: e,
                },
            }
        }
        other => ToolOutput {
            ok: false,
            output: format!("Unknown tool: {}", other),
        },
        }
    })();
    redact_tool_output(out)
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;
    use tempfile::tempdir;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    /// Restores an environment variable on drop so tests never leak overrides.
    struct EnvOverride {
        var: &'static str,
        previous: Option<String>,
    }

    impl EnvOverride {
        fn set(var: &'static str, value: &str) -> Self {
            let previous = std::env::var(var).ok();
            std::env::set_var(var, value);
            Self { var, previous }
        }
    }

    impl Drop for EnvOverride {
        fn drop(&mut self) {
            match &self.previous {
                Some(value) => std::env::set_var(self.var, value),
                None => std::env::remove_var(self.var),
            }
        }
    }

    #[cfg(unix)]
    fn scoped_path_with_fake_ssh(bin: &Path, script: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;

        let ssh = bin.join("ssh");
        fs::write(&ssh, script).unwrap();
        fs::set_permissions(&ssh, fs::Permissions::from_mode(0o755)).unwrap();
        PathBuf::from(format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        ))
    }

    #[cfg(unix)]
    fn ssh_env_fixture(
        config: &str,
        script: &str,
    ) -> (tempfile::TempDir, tempfile::TempDir, PathBuf) {
        let home = tempdir().unwrap();
        let bin = tempdir().unwrap();
        fs::create_dir_all(home.path().join(".ssh")).unwrap();
        fs::write(home.path().join(".ssh/config"), config).unwrap();
        let scoped_path = scoped_path_with_fake_ssh(bin.path(), script);
        (home, bin, scoped_path)
    }

    fn confirm(answers: &[&str]) {
        crate::policy::set_test_confirmations(answers);
    }

    fn clear_confirmations() {
        crate::policy::clear_test_confirmations();
    }

    #[test]
    fn blocks_path_traversal_outside_workspace() {
        let tmp = tempdir().unwrap();
        let safety = SafetyChecker::load(None);
        let out = execute_tool(
            "fs.read_file",
            &json!({"path": "../etc/passwd"}),
            tmp.path(),
            "/bin/sh",
            &safety,
        );
        assert!(!out.ok);
    }

    #[test]
    fn reads_and_lists_workspace_files() {
        let tmp = tempdir().unwrap();
        fs::write(tmp.path().join("hello.txt"), "world").unwrap();
        let safety = SafetyChecker::load(None);

        let list = execute_tool("fs.list_dir", &json!({}), tmp.path(), "/bin/sh", &safety);
        assert!(list.ok);
        assert!(list.output.contains("hello.txt"));

        let read = execute_tool(
            "fs.read_file",
            &json!({"path": "hello.txt"}),
            tmp.path(),
            "/bin/sh",
            &safety,
        );
        assert!(read.ok);
        assert_eq!(read.output, "world");

        let many = execute_tool(
            "fs.read_many",
            &json!({"paths": ["hello.txt", ".."]}),
            tmp.path(),
            "/bin/sh",
            &safety,
        );
        assert!(many.ok);
        assert!(many.output.contains("world"));
        assert!(many.output.contains("escapes workspace"));
    }

    #[test]
    fn extracts_mentioned_workspace_files_case_insensitively() {
        let tmp = tempdir().unwrap();
        fs::write(tmp.path().join("Makefile"), "build:\n\tcargo build\n").unwrap();
        let ctx = extract_mentioned_files_context(tmp.path(), "analizza il makefile per favore");
        assert!(ctx.contains("Makefile"));
        assert!(ctx.contains("cargo build"));
    }

    #[test]
    fn parses_ssh_host_aliases_skipping_wildcards() {
        let cfg = "# comment\nHost prod-box dev-box\n  User alice\nHost *\n  IdentitiesOnly yes\n";
        assert_eq!(parse_ssh_hosts_from(cfg), vec!["prod-box", "dev-box"]);
    }

    #[cfg(unix)]
    #[test]
    fn ssh_inspect_host_rejects_unknown_host_before_policy_or_spawn() {
        let marker = tempdir().unwrap();
        let invoked = marker.path().join("ssh-invoked");
        let (home, _bin, scoped_path) = ssh_env_fixture(
            "Host prod-box\n",
            &format!("#!/bin/sh\ntouch {}\necho uptime\n", invoked.display()),
        );
        let tmp = tempdir().unwrap();
        let safety = SafetyChecker::load(None);

        clear_confirmations();
        confirm(&["y"]);
        let out = execute_tool_with_approval_inner(
            "ssh.inspect_host",
            &json!({"host": "rogue-host", "check": "uptime"}),
            tmp.path(),
            "/bin/sh",
            &safety,
            ApprovalMode::Interactive,
            SSH_TOOL_TIMEOUT_SECS,
            Some(home.path()),
            Some(&scoped_path),
        );
        assert!(crate::policy::test_confirm::last_prompt().is_none());
        clear_confirmations();
        assert!(!out.ok);
        assert!(out.output.contains("Unknown SSH host alias"), "{}", out.output);
        assert!(!invoked.exists(), "ssh must not spawn for an unknown host");
    }

    #[cfg(unix)]
    #[test]
    fn ssh_inspect_host_rejects_unknown_check_before_policy_or_spawn() {
        let marker = tempdir().unwrap();
        let invoked = marker.path().join("ssh-invoked");
        let (home, _bin, scoped_path) = ssh_env_fixture(
            "Host prod-box\n",
            &format!("#!/bin/sh\ntouch {}\necho uptime\n", invoked.display()),
        );
        let tmp = tempdir().unwrap();
        let safety = SafetyChecker::load(None);

        clear_confirmations();
        confirm(&["y"]);
        let out = execute_tool_with_approval_inner(
            "ssh.inspect_host",
            &json!({"host": "prod-box", "check": "whoami"}),
            tmp.path(),
            "/bin/sh",
            &safety,
            ApprovalMode::Interactive,
            SSH_TOOL_TIMEOUT_SECS,
            Some(home.path()),
            Some(&scoped_path),
        );
        assert!(crate::policy::test_confirm::last_prompt().is_none());
        clear_confirmations();
        assert!(!out.ok);
        assert!(out.output.contains("Unknown SSH check"), "{}", out.output);
        assert!(!invoked.exists(), "ssh must not spawn for an unknown check");
    }

    #[cfg(unix)]
    #[test]
    fn ssh_inspect_host_redacts_output_and_keeps_policy_gate() {
        let state = tempdir().unwrap();
        let args_file = state.path().join("ssh-args");
        let (home, _bin, scoped_path) = ssh_env_fixture(
            "Host prod-box\n",
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > {}\necho ssh-benign-marker\necho Bearer mySecretToken12345\necho password=hunter2secret\n",
                args_file.display()
            ),
        );
        let tmp = tempdir().unwrap();
        let safety = SafetyChecker::load(None);

        clear_confirmations();
        confirm(&["y"]);
        let out = execute_tool_with_approval_inner(
            "ssh.inspect_host",
            &json!({"host": "prod-box", "check": "df"}),
            tmp.path(),
            "/bin/sh",
            &safety,
            ApprovalMode::Interactive,
            SSH_TOOL_TIMEOUT_SECS,
            Some(home.path()),
            Some(&scoped_path),
        );
        let prompt = crate::policy::test_confirm::last_prompt();
        clear_confirmations();
        assert!(out.ok, "ssh.inspect_host failed: {}", out.output);
        assert!(out.output.contains("ssh-benign-marker"));
        assert!(out.output.contains("[REDACTED]"));
        assert!(!out.output.contains("mySecretToken12345"));
        assert!(!out.output.contains("hunter2secret"));
        assert!(prompt
            .as_deref()
            .unwrap_or("")
            .contains("[ssh] Run `df -h` on `prod-box`?"));
        let args = fs::read_to_string(&args_file).unwrap();
        assert!(args.contains("StrictHostKeyChecking=yes"));
        assert!(args.contains("ClearAllForwardings=yes"));
        assert!(args.contains("prod-box\ndf -h"));
    }

    #[cfg(unix)]
    #[test]
    fn ssh_inspect_host_enforces_whole_command_timeout() {
        let (home, _bin, scoped_path) = ssh_env_fixture("Host prod-box\n", "#!/bin/sh\n/bin/sleep 30\n");
        let tmp = tempdir().unwrap();
        let safety = SafetyChecker::load(None);

        clear_confirmations();
        confirm(&["y"]);
        let out = execute_tool_with_approval_inner(
            "ssh.inspect_host",
            &json!({"host": "prod-box", "check": "uptime"}),
            tmp.path(),
            "/bin/sh",
            &safety,
            ApprovalMode::Interactive,
            1,
            Some(home.path()),
            Some(&scoped_path),
        );
        clear_confirmations();
        assert!(!out.ok);
        assert!(out.output.contains("timed out"), "{}", out.output);
    }

    #[test]
    fn enforces_command_timeout() {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", "sleep 5"]);
        let err = run_with_timeout(c, 1).unwrap_err();
        assert!(err.contains("timed out"));
    }

    #[cfg(unix)]
    #[test]
    fn resolves_creation_targets_and_rejects_symlink_components() {
        use std::os::unix::fs::symlink;

        let tmp = tempdir().unwrap();
        let outside = tempdir().unwrap();
        fs::write(outside.path().join("secret.txt"), "outside content").unwrap();
        symlink(outside.path(), tmp.path().join("escape")).unwrap();
        symlink(
            outside.path().join("secret.txt"),
            tmp.path().join("leaf.txt"),
        )
        .unwrap();
        symlink(
            outside.path().join("missing"),
            tmp.path().join("dangling"),
        )
        .unwrap();
        symlink(
            outside.path().join("secret.txt"),
            tmp.path().join("AGENTS.md"),
        )
        .unwrap();
        symlink(
            outside.path().join("secret.txt"),
            tmp.path().join("Cargo.toml"),
        )
        .unwrap();

        let root = tmp.path().canonicalize().unwrap();
        assert_eq!(
            resolve_within_workspace(tmp.path(), "v1..v2.txt").unwrap(),
            root.join("v1..v2.txt")
        );
        assert_eq!(
            resolve_within_workspace(tmp.path(), "sub/deep/new.txt").unwrap(),
            root.join("sub/deep/new.txt")
        );
        for bad in ["escape/new.txt", "leaf.txt", "dangling/new.txt", "../out.txt"] {
            assert!(
                resolve_within_workspace(tmp.path(), bad).is_err(),
                "{} must be rejected",
                bad
            );
        }

        let safety = SafetyChecker::load(None);
        for bad in ["escape/new.txt", "leaf.txt", "dangling/new.txt"] {
            let out = execute_tool(
                "fs.write_file",
                &json!({"path": bad, "content": "overwrite"}),
                tmp.path(),
                "/bin/sh",
                &safety,
            );
            assert!(!out.ok, "write to {} must be rejected", bad);
            assert!(!fs::read_to_string(outside.path().join("secret.txt"))
                .unwrap()
                .contains("overwrite"));
        }

        let ctx = build_cwd_context_with_docs(tmp.path(), true);
        assert!(!ctx.contains("outside content"));
        let mentioned = extract_mentioned_files_context(tmp.path(), "leaf.txt");
        assert!(!mentioned.contains("outside content"));
        let inspected = execute_tool("project.inspect", &json!({}), tmp.path(), "/bin/sh", &safety);
        assert!(!inspected.output.contains("outside content"));
    }

    #[test]
    fn grep_treats_leading_dash_pattern_as_literal() {
        let tmp = tempdir().unwrap();
        fs::write(
            tmp.path().join("sample.txt"),
            "flag: -n\noption: --version\n",
        )
        .unwrap();
        let safety = SafetyChecker::load(None);
        for pattern in ["-n", "--version"] {
            let out = execute_tool(
                "fs.grep",
                &json!({"pattern": pattern}),
                tmp.path(),
                "/bin/sh",
                &safety,
            );
            assert!(out.ok, "grep for {:?} failed: {}", pattern, out.output);
            assert!(
                out.output.contains(pattern),
                "expected literal {:?} in output: {}",
                pattern,
                out.output
            );
            assert!(
                !out.output.to_lowercase().contains("ripgrep"),
                "pattern {:?} was interpreted as an option: {}",
                pattern,
                out.output
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn write_file_rejects_symlinked_parent_and_accepts_dotted_name() {
        use std::os::unix::fs::symlink;

        let tmp = tempdir().unwrap();
        let outside = tempdir().unwrap();
        let outside_file = outside.path().join("secret.txt");
        fs::write(&outside_file, "original").unwrap();
        fs::create_dir_all(tmp.path().join("sub")).unwrap();
        symlink(outside.path(), tmp.path().join("escape")).unwrap();
        symlink(outside.path(), tmp.path().join("sub/parent")).unwrap();
        symlink(&outside_file, tmp.path().join("leaf.txt")).unwrap();

        let safety = SafetyChecker::load(None);
        for bad in ["escape/new.txt", "sub/parent/new.txt", "leaf.txt"] {
            let out = execute_tool(
                "fs.write_file",
                &json!({"path": bad, "content": "overwrite"}),
                tmp.path(),
                "/bin/sh",
                &safety,
            );
            assert!(!out.ok, "write to {} must be rejected", bad);
            assert_eq!(fs::read_to_string(&outside_file).unwrap(), "original");
            assert!(!outside.path().join("new.txt").exists());
        }

        let root = tmp.path().canonicalize().unwrap();
        assert_eq!(
            resolve_within_workspace(tmp.path(), "v1..v2.txt").unwrap(),
            root.join("v1..v2.txt")
        );
        confirm(&["y"]);
        let benign = execute_tool(
            "fs.write_file",
            &json!({"path": "v1..v2.txt", "content": "ok"}),
            tmp.path(),
            "/bin/sh",
            &safety,
        );
        clear_confirmations();
        assert!(
            !benign.output.contains("Symlink component")
                && !benign.output.contains("escapes workspace"),
            "benign dotted filename must resolve inside workspace: {}",
            benign.output
        );
        assert!(!outside.path().join("v1..v2.txt").exists());
    }

    #[test]
    fn strict_approval_mode_denies_all_state_changing_tools() {
        let _env_guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let ssh_home = tempdir().unwrap();
        fs::create_dir_all(ssh_home.path().join(".ssh")).unwrap();
        fs::write(ssh_home.path().join(".ssh/config"), "Host prod-box\n").unwrap();
        let _home = EnvOverride::set("HOME", ssh_home.path().to_str().unwrap());
        let tmp = tempdir().unwrap();
        fs::write(tmp.path().join("note.txt"), "before").unwrap();
        fs::write(tmp.path().join("Cargo.toml"), "[package]\n").unwrap();
        let safety = SafetyChecker::load(None);
        let cases = [
            (
                "run_command",
                json!({"command": "echo strict"}),
            ),
            (
                "fs.apply_patch",
                json!({"path": "note.txt", "search": "before", "replace": "after"}),
            ),
            (
                "fs.write_file",
                json!({"path": "new.txt", "content": "strict"}),
            ),
            ("test.run", json!({})),
            ("ssh.inspect_host", json!({"host": "prod-box"})),
        ];
        for (tool, args) in cases {
            confirm(&["y", "y"]);
            let out = execute_tool_with_approval(
                tool,
                &args,
                tmp.path(),
                "/bin/sh",
                &safety,
                ApprovalMode::NonInteractiveStrict,
            );
            clear_confirmations();
            assert!(!out.ok, "{} must be denied in strict mode", tool);
            assert!(
                !fs::read_to_string(tmp.path().join("note.txt"))
                    .unwrap()
                    .contains("after")
            );
            assert!(!tmp.path().join("new.txt").exists());
        }
    }

    #[test]
    fn interactive_tools_require_policy_confirmation() {
        let tmp = tempdir().unwrap();
        fs::write(tmp.path().join("note.txt"), "before").unwrap();
        let safety = SafetyChecker::load(None);

        confirm(&["n"]);
        let declined = execute_tool_with_approval(
            "fs.apply_patch",
            &json!({"path": "note.txt", "search": "before", "replace": "after"}),
            tmp.path(),
            "/bin/sh",
            &safety,
            ApprovalMode::Interactive,
        );
        clear_confirmations();
        assert!(!declined.ok);
        assert_eq!(fs::read_to_string(tmp.path().join("note.txt")).unwrap(), "before");

        confirm(&["y"]);
        let patched = execute_tool_with_approval(
            "fs.apply_patch",
            &json!({"path": "note.txt", "search": "before", "replace": "after"}),
            tmp.path(),
            "/bin/sh",
            &safety,
            ApprovalMode::Interactive,
        );
        clear_confirmations();
        assert!(patched.ok, "patch failed: {}", patched.output);
        assert_eq!(fs::read_to_string(tmp.path().join("note.txt")).unwrap(), "after");

        confirm(&["y"]);
        let ran = execute_tool_with_approval(
            "run_command",
            &json!({"command": "echo approved"}),
            tmp.path(),
            "/bin/sh",
            &safety,
            ApprovalMode::Interactive,
        );
        clear_confirmations();
        assert!(ran.ok, "run_command failed: {}", ran.output);
        assert!(ran.output.contains("approved"));
    }

    #[test]
    fn redacts_known_secret_patterns_in_tool_outputs() {
        let tmp = tempdir().unwrap();
        let safety = SafetyChecker::load(None);
        let secrets = [
            "sk-liveSecretValue1234567890",
            "Bearer mySecretToken12345",
            "password=hunter2secret",
            "https://alice:s3cr3t@example.com/api",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abc123def456",
        ];
        let fixture = format!("benign marker\n{}\n", secrets.join("\n"));
        fs::write(tmp.path().join("secrets.txt"), &fixture).unwrap();

        for secret in secrets {
            let out = execute_tool(
                "fs.read_file",
                &json!({"path": "secrets.txt"}),
                tmp.path(),
                "/bin/sh",
                &safety,
            );
            assert!(out.ok, "read failed: {}", out.output);
            assert!(out.output.contains("benign marker"));
            assert!(out.output.contains("[REDACTED]"));
            assert!(
                !out.output.contains(secret),
                "fs.read_file leaked {:?}: {}",
                secret,
                out.output
            );
        }

        let grep = execute_tool(
            "fs.grep",
            &json!({"pattern": "Bearer|password=hunter2secret|sk-liveSecretValue1234567890"}),
            tmp.path(),
            "/bin/sh",
            &safety,
        );
        assert!(grep.ok, "grep failed: {}", grep.output);
        assert!(grep.output.contains("[REDACTED]"));
        for secret in secrets {
            assert!(
                !grep.output.contains(secret),
                "fs.grep leaked {:?}: {}",
                secret,
                grep.output
            );
        }

        let cmd = format!("printf '%s\\n' '{}'", secrets.join(" "));
        confirm(&["y"]);
        let ran = execute_tool(
            "run_command",
            &json!({"command": cmd}),
            tmp.path(),
            "/bin/sh",
            &safety,
        );
        let prompt = crate::policy::test_confirm::last_prompt();
        clear_confirmations();
        assert!(ran.ok, "run_command failed: {}", ran.output);
        for secret in secrets {
            assert!(
                !ran.output.contains(secret),
                "run_command output leaked {:?}: {}",
                secret,
                ran.output
            );
            assert!(
                !prompt.as_deref().unwrap_or("").contains(secret),
                "confirmation prompt leaked {:?}: {:?}",
                secret,
                prompt
            );
        }
        assert!(prompt.as_deref().unwrap_or("").contains("[REDACTED]"));
    }

    #[test]
    fn redact_tool_output_bounds_and_redacts_errors() {
        let secret = "ghp_abcdefghijklmnopqrstuvwxyz0123456789ABCD";
        let long_error = format!("error: Bearer {}\n", secret).repeat(2000);
        let out = redact_tool_output(ToolOutput {
            ok: false,
            output: long_error,
        });
        assert!(!out.ok);
        assert!(!out.output.contains(secret));
        assert!(!out.output.contains("mySecretToken12345"));
        assert!(out.output.contains("[REDACTED]"));
        assert!(out.output.contains("[truncated]"));
        assert!(out.output.len() <= MAX_READ_BYTES + 32);

        let safety = SafetyChecker::load(None);
        let cmd = format!("echo Bearer {} && echo password=hunter2secret", secret);
        let prompt = tool_policy_request(
            "Bash",
            Some(&cmd),
            None,
            std::path::Path::new("."),
            &safety,
            ApprovalMode::Interactive,
            "[goal] Run `echo Bearer mySecretToken12345`?".into(),
        );
        let prompt = prompt.confirm_prompt.unwrap();
        assert!(prompt.contains("[REDACTED]"));
        assert!(!prompt.contains(secret));
        assert!(!prompt.contains("mySecretToken12345"));
    }

    #[test]
    fn drains_large_stdout_and_stderr_without_deadlock() {
        let script = r#"dd if=/dev/zero bs=1024 count=128 2>/dev/null | tr '\0' O & p1=$!;
dd if=/dev/zero bs=1024 count=128 2>/dev/null | tr '\0' E >&2 & p2=$!;
wait "$p1" && wait "$p2""#;
        let mut c = Command::new("/bin/sh");
        c.arg("-c").arg(script);
        let (ok, stdout, stderr) =
            run_with_timeout_split(c, 10).expect(">64 KiB on both pipes must drain");
        assert!(ok, "child writing >64 KiB per pipe must complete");
        // `drain_stream` keeps memory bounded by discarding excess bytes while
        // still draining each pipe to EOF.
        assert_eq!(stdout.len(), MAX_STREAM_BYTES);
        assert_eq!(stderr.len(), MAX_STREAM_BYTES);
        assert!(stdout.starts_with('O') && stdout.bytes().all(|b| b == b'O'));
        assert!(stderr.starts_with('E') && stderr.bytes().all(|b| b == b'E'));
    }

    #[test]
    fn run_command_bounds_large_output() {
        let tmp = tempdir().unwrap();
        let safety = SafetyChecker::load(None);
        confirm(&["y", "y"]);
        let out = execute_tool(
            "run_command",
            &json!({"command": r#"dd if=/dev/zero bs=1024 count=128 2>/dev/null | tr '\0' O"#}),
            tmp.path(),
            "/bin/sh",
            &safety,
        );
        clear_confirmations();
        assert!(out.ok, "run_command failed: {}", out.output);
        assert!(out.output.contains("[truncated]"));
        assert!(out.output.len() <= MAX_READ_BYTES + 32);
    }

    #[cfg(unix)]
    fn process_has_marker(pid: u32, marker: &str) -> bool {
        if unsafe { libc::kill(pid as libc::pid_t, 0) } != 0 {
            return false;
        }
        fs::read_to_string(format!("/proc/{}/cmdline", pid))
            .map(|cmdline| cmdline.contains(marker))
            .unwrap_or(false)
    }

    #[cfg(unix)]
    #[test]
    fn timeout_kills_grandchildren_in_process_group() {
        let tmp = tempdir().unwrap();
        let marker = "lens-pg-kill-marker-98765";
        let pid_file = tmp.path().join("grandchild.pid");
        let cmdline_file = tmp.path().join("grandchild.cmdline");
        let script = format!(
            r#"/bin/sh -c 'sleep 30; : {}' & p=$!; echo $p > {}; tr '\0' ' ' < /proc/$p/cmdline > {}; wait $p"#,
            marker,
            pid_file.display(),
            cmdline_file.display()
        );
        let mut c = Command::new("/bin/sh");
        c.arg("-c").arg(&script).current_dir(tmp.path());
        let err = run_with_timeout_split(c, 1).expect_err("timeout must fire");
        assert!(err.contains("timed out"), "unexpected error: {}", err);

        let recorded_cmdline = fs::read_to_string(&cmdline_file).unwrap_or_default();
        assert!(
            recorded_cmdline.contains(marker),
            "expected marker in grandchild cmdline, got: {:?}",
            recorded_cmdline
        );
        let pid: u32 = fs::read_to_string(&pid_file)
            .expect("grandchild pid file")
            .trim()
            .parse()
            .expect("numeric grandchild pid");
        for _ in 0..40 {
            if !process_has_marker(pid, marker) {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!(
            "grandchild pid {} with marker {:?} survived process-group kill",
            pid, marker
        );
    }
}
