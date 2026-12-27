use super::dispatch::gate_registered_tool;
use super::git::run_git;
use super::process::{run_with_timeout, run_with_timeout_split};
use super::ssh::{list_ssh_hosts, list_ssh_hosts_in, parse_ssh_hosts_from};
use super::workspace::{
    checked_within_workspace, redact_tool_output, resolve_within_workspace, truncate_str,
};
use super::{ToolOutput, GREP_TIMEOUT_SECS, MAX_CMD_OUTPUT_BYTES, MAX_DIR_ENTRIES, MAX_READ_BYTES};
use crate::policy::ApprovalMode;
use crate::registry::normalize_tool_name;
use crate::safety::{redact_secrets, SafetyChecker};
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::Command;

// Internal test seams (SSH timeout, home config, fake binary) need more than 7 args.
#[allow(clippy::too_many_arguments)]
pub(super) fn execute_tool_with_approval_inner(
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
                        let entries =
                            fs::read_dir(&dir).map_err(|e| format!("Read dir error: {}", e))?;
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
                        .and_then(|p| {
                            fs::read_to_string(&p).map_err(|e| format!("Read error: {}", e))
                        }) {
                        Ok(content) => chunks.push(format!(
                            "=== {} ===\n{}",
                            rel,
                            truncate_str(&content, 4096)
                        )),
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
                if let Some(denied) = gate_registered_tool(
                    "fs.apply_patch",
                    None,
                    Some(path),
                    cwd,
                    safety,
                    approval_mode,
                    format!("[patch] Apply change to `{}`?", path),
                ) {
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
                if let Some(denied) = gate_registered_tool(
                    "fs.write_file",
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
                ) {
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
                        output:
                            "No supported test manifest (Cargo.toml, package.json, go.mod) found."
                                .into(),
                    };
                };
                let display_cmd = cmd_parts.join(" ");
                if let Some(denied) = gate_registered_tool(
                    "test.run",
                    Some(&display_cmd),
                    None,
                    cwd,
                    safety,
                    approval_mode,
                    format!("[test] Run `{}`?", display_cmd),
                ) {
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
                if let Some(denied) = gate_registered_tool(
                    "ssh.inspect_host",
                    Some(remote_cmd),
                    None,
                    cwd,
                    safety,
                    approval_mode,
                    format!("[ssh] Run `{}` on `{}`?", remote_cmd, host),
                ) {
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
                if let Some(denied) = gate_registered_tool(
                    "run_command",
                    Some(cmd),
                    None,
                    cwd,
                    safety,
                    approval_mode,
                    format!("[goal] Run `{}`?", cmd),
                ) {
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
