use crate::safety::{confirm_stdin, SafetyChecker};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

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

pub fn build_cwd_context(cwd: &Path) -> String {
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
    format!("CWD `{}` entries: {}", cwd.display(), list)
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
        "shell" | "exec" => "run_command",
        other => other,
    }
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
                return ToolOutput { ok: false, output: "Missing required arg: path".into() };
            };
            match resolve_within_workspace(cwd, path).and_then(|p| {
                fs::read_to_string(&p).map_err(|e| format!("Read error: {}", e))
            }) {
                Ok(content) => ToolOutput { ok: true, output: truncate_str(&content, MAX_READ_BYTES) },
                Err(e) => ToolOutput { ok: false, output: e },
            }
        }
        "fs.list_dir" => {
            let rel = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            match resolve_within_workspace(cwd, rel).and_then(|dir| {
                let entries = fs::read_dir(&dir).map_err(|e| format!("Read dir error: {}", e))?;
                let mut names = Vec::new();
                for entry in entries.flatten().take(MAX_DIR_ENTRIES) {
                    let name = entry.file_name().to_string_lossy().to_string();
                    let suffix = if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) { "/" } else { "" };
                    names.push(format!("{}{}", name, suffix));
                }
                names.sort();
                Ok(names.join("\n"))
            }) {
                Ok(list) => ToolOutput { ok: true, output: list },
                Err(e) => ToolOutput { ok: false, output: e },
            }
        }
        "git.status" => run_git(cwd, &["status", "--short"], "(working tree clean)"),
        "git.diff" => run_git(cwd, &["diff", "--no-ext-diff"], "(no unstaged diff)"),
        "git.log" => run_git(cwd, &["log", "-n", "10", "--oneline"], "(no commits)"),
        "fs.grep" => {
            let Some(pattern) = args.get("pattern").and_then(|v| v.as_str()) else {
                return ToolOutput { ok: false, output: "Missing required arg: pattern".into() };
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
                Err(e) => ToolOutput { ok: false, output: format!("grep error: {}", e) },
            }
        }
        "project.inspect" => {
            let manifests = ["Cargo.toml", "package.json", "go.mod", "Makefile", "README.md"];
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
                ToolOutput { ok: true, output: "(no known root manifests found)".into() }
            } else {
                ToolOutput { ok: true, output: truncate_str(&found.join("\n\n"), MAX_READ_BYTES) }
            }
        }
        "run_command" => {
            let Some(cmd) = args.get("command").and_then(|v| v.as_str()) else {
                return ToolOutput { ok: false, output: "Missing required arg: command".into() };
            };
            if let Some(hit) = safety.check(cmd) {
                let allowed = confirm_stdin(&format!("[safety] {} (`{}`) — Execute?", hit.reason, cmd));
                if !allowed {
                    return ToolOutput { ok: false, output: format!("Blocked by safety check: {}", hit.reason) };
                }
            } else if !confirm_stdin(&format!("[goal] Run `{}`?", cmd)) {
                return ToolOutput { ok: false, output: "Command execution declined by user.".into() };
            }

            match Command::new(shell).arg("-c").arg(cmd).current_dir(cwd).output() {
                Ok(out) => {
                    let combined = format!(
                        "exit={}\n{}{}",
                        out.status.code().unwrap_or(1),
                        String::from_utf8_lossy(&out.stdout),
                        String::from_utf8_lossy(&out.stderr)
                    );
                    let trimmed = combined.trim();
                    let output = if trimmed.is_empty() && out.status.success() {
                        "(working tree clean)".to_string()
                    } else {
                        truncate_str(trimmed, MAX_CMD_OUTPUT_BYTES)
                    };
                    ToolOutput {
                        ok: out.status.success(),
                        output,
                    }
                }
                Err(e) => ToolOutput { ok: false, output: format!("Spawn error: {}", e) },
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
        let out = execute_tool("fs.read_file", &json!({"path": "../etc/passwd"}), tmp.path(), "/bin/sh", &safety);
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

        let read = execute_tool("fs.read_file", &json!({"path": "hello.txt"}), tmp.path(), "/bin/sh", &safety);
        assert!(read.ok);
        assert_eq!(read.output, "world");
    }
}
