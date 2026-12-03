use crate::harriet::{eval_tool, HarrietDecision};
use crate::safety::{confirm_stdin, SafetyChecker};
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const MAX_READ_BYTES: usize = 16 * 1024;
const MAX_DIR_ENTRIES: usize = 100;
const MAX_CMD_OUTPUT_BYTES: usize = 8 * 1024;

#[derive(Debug, Clone)]
pub struct ToolOutput {
    pub ok: bool,
    pub output: String,
}

fn resolve_within_workspace(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let root_canon = root
        .canonicalize()
        .map_err(|e| format!("Invalid workspace root: {}", e))?;
    let target = if Path::new(rel).is_absolute() {
        PathBuf::from(rel)
    } else {
        root_canon.join(rel)
    };
    let target_canon = target
        .canonicalize()
        .map_err(|e| format!("Path error ({}): {}", rel, e))?;
    if !target_canon.starts_with(&root_canon) {
        return Err(format!("Path escapes workspace: {}", rel));
    }
    Ok(target_canon)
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

pub fn current_git_branch(cwd: &Path) -> Option<String> {
    let out = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(cwd)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let branch = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if branch.is_empty() {
        None
    } else {
        Some(branch)
    }
}

pub fn git_prompt_status(cwd: &Path) -> Option<String> {
    let branch = current_git_branch(cwd)?;
    let dirty = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(cwd)
        .output()
        .map(|o| o.status.success() && !o.stdout.is_empty())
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
            let doc_path = cwd.join(doc_name);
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
            Some((exact_name.clone(), cwd.join(exact_name)))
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

    attached.join("\n\n")
}

fn run_with_timeout(mut cmd: Command, timeout_secs: u64) -> Result<(bool, String), String> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("Spawn error: {}", e))?;
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);

    let exit_ok = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("Command timed out after {}s", timeout_secs));
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(e) => return Err(format!("Wait error: {}", e)),
        }
    };

    let mut out_buf = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_string(&mut out_buf);
    }
    let mut err_buf = String::new();
    if let Some(mut stderr) = child.stderr.take() {
        let _ = stderr.read_to_string(&mut err_buf);
    }
    let combined = format!("{}{}", out_buf, err_buf);
    Ok((exit_ok, combined))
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
    let ssh_cfg = Path::new(&home).join(".ssh/config");
    let Ok(raw) = fs::read_to_string(ssh_cfg) else {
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
    match Command::new("git").args(args).current_dir(cwd).output() {
        Ok(out) => {
            let combined = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            let trimmed = combined.trim();
            let output = if trimmed.is_empty() && out.status.success() {
                empty_msg.to_string()
            } else {
                truncate_str(trimmed, MAX_CMD_OUTPUT_BYTES)
            };
            ToolOutput {
                ok: out.status.success(),
                output,
            }
        }
        Err(e) => ToolOutput {
            ok: false,
            output: format!("git error: {}", e),
        },
    }
}

pub fn execute_tool(
    tool: &str,
    args: &Value,
    cwd: &Path,
    shell: &str,
    safety: &SafetyChecker,
) -> ToolOutput {
    match normalize_tool_name(tool) {
        "fs.read_file" => {
            let Some(path) = args.get("path").and_then(|v| v.as_str()) else {
                return ToolOutput {
                    ok: false,
                    output: "Missing required arg: path".into(),
                };
            };
            match resolve_within_workspace(cwd, path)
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
            match resolve_within_workspace(cwd, rel).and_then(|dir| {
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
            match Command::new("rg")
                .args(["-n", "--max-count", "40", pattern])
                .current_dir(cwd)
                .output()
            {
                Ok(out) => {
                    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    let output = if text.is_empty() {
                        "(no matches)".to_string()
                    } else {
                        truncate_str(&text, MAX_CMD_OUTPUT_BYTES)
                    };
                    ToolOutput { ok: true, output }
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
                let p = cwd.join(m);
                if p.exists() {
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
            if let HarrietDecision::Block(reason) = eval_tool("Edit", None, Some(path), cwd) {
                return ToolOutput {
                    ok: false,
                    output: format!("Blocked by Harriet policy: {}", reason),
                };
            }
            let current = match fs::read_to_string(&resolved) {
                Ok(c) => c,
                Err(e) => {
                    return ToolOutput {
                        ok: false,
                        output: format!("Read error: {}", e),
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
            if !confirm_stdin(&format!("[patch] Apply change to `{}`?", path)) {
                return ToolOutput {
                    ok: false,
                    output: "Patch declined by user.".into(),
                };
            }
            let updated = current.replacen(search, replace, 1);
            match fs::write(&resolved, updated) {
                Ok(_) => ToolOutput {
                    ok: true,
                    output: format!("Patched {}", path),
                },
                Err(e) => ToolOutput {
                    ok: false,
                    output: format!("Write error: {}", e),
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
            if path.contains("..") || Path::new(path).is_absolute() {
                return ToolOutput {
                    ok: false,
                    output: format!("Path escapes workspace: {}", path),
                };
            }
            let target = cwd.join(path);
            if let HarrietDecision::Block(reason) = eval_tool("Write", None, Some(path), cwd) {
                return ToolOutput {
                    ok: false,
                    output: format!("Blocked by Harriet policy: {}", reason),
                };
            }
            if !confirm_stdin(&format!(
                "[write] Write {} bytes to `{}`?",
                content.len(),
                path
            )) {
                return ToolOutput {
                    ok: false,
                    output: "Write declined by user.".into(),
                };
            }
            if let Some(parent) = target.parent() {
                let _ = fs::create_dir_all(parent);
            }
            match fs::write(&target, content) {
                Ok(_) => ToolOutput {
                    ok: true,
                    output: format!("Wrote {} ({} bytes)", path, content.len()),
                },
                Err(e) => ToolOutput {
                    ok: false,
                    output: format!("Write error: {}", e),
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
            if !confirm_stdin(&format!("[test] Run `{}`?", display_cmd)) {
                return ToolOutput {
                    ok: false,
                    output: "Test execution declined by user.".into(),
                };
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
            let check = args
                .get("check")
                .and_then(|v| v.as_str())
                .unwrap_or("uptime");
            let remote_cmd = match check {
                "uname" => "uname -a",
                "df" => "df -h",
                _ => "uptime",
            };
            if !confirm_stdin(&format!("[ssh] Run `{}` on `{}`?", remote_cmd, host)) {
                return ToolOutput {
                    ok: false,
                    output: "SSH inspection declined by user.".into(),
                };
            }
            match Command::new("ssh")
                .args([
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
                ])
                .output()
            {
                Ok(out) => {
                    let combined = format!(
                        "{}{}",
                        String::from_utf8_lossy(&out.stdout),
                        String::from_utf8_lossy(&out.stderr)
                    );
                    ToolOutput {
                        ok: out.status.success(),
                        output: truncate_str(combined.trim(), MAX_CMD_OUTPUT_BYTES),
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
            if let HarrietDecision::Block(reason) = eval_tool("Bash", Some(cmd), None, cwd) {
                return ToolOutput {
                    ok: false,
                    output: format!("Blocked by Harriet policy: {}", reason),
                };
            }
            if let Some(hit) = safety.check(cmd) {
                let allowed =
                    confirm_stdin(&format!("[safety] {} (`{}`) — Execute?", hit.reason, cmd));
                if !allowed {
                    return ToolOutput {
                        ok: false,
                        output: format!("Blocked by safety check: {}", hit.reason),
                    };
                }
            } else if !confirm_stdin(&format!("[goal] Run `{}`?", cmd)) {
                return ToolOutput {
                    ok: false,
                    output: "Command execution declined by user.".into(),
                };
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::tempdir;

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

    #[test]
    fn enforces_command_timeout() {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", "sleep 5"]);
        let err = run_with_timeout(c, 1).unwrap_err();
        assert!(err.contains("timed out"));
    }
}
