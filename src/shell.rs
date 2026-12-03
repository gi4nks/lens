use crate::colorize::{colorize_ls_output_with_theme, is_plain_ls_command};
use crate::theme::Theme;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

pub struct ExecResult {
    pub exit_code: i32,
    pub duration_ms: i64,
}

/// Resolves `cd` target directory supporting `~`, `-`, and relative paths.
pub fn resolve_cd(
    target: Option<&str>,
    current_dir: &Path,
    prev_dir: Option<&Path>,
) -> Result<PathBuf, String> {
    let raw = target.unwrap_or("~").trim();
    let candidate = if raw == "-" {
        prev_dir
            .map(|p| p.to_path_buf())
            .ok_or_else(|| "cd: OLDPWD not set".to_string())?
    } else if raw == "~" {
        home_dir()
    } else if let Some(rest) = raw.strip_prefix("~/") {
        home_dir().join(rest)
    } else {
        let p = Path::new(raw);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            current_dir.join(p)
        }
    };

    let canonical = candidate
        .canonicalize()
        .map_err(|e| format!("cd: {}: {}", raw, e))?;
    if !canonical.is_dir() {
        return Err(format!("cd: not a directory: {}", raw));
    }
    Ok(canonical)
}

fn home_dir() -> PathBuf {
    std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/"))
}

/// Executes a shell command with inherited TTY stdio so interactive programs
/// (`vim`, `ssh`, `less`) and native terminal scrollback work seamlessly.
pub fn execute_shell(command: &str, cwd: &Path, shell: &str) -> ExecResult {
    execute_shell_with_env(command, cwd, shell, &HashMap::new())
}

pub fn execute_shell_with_env(
    command: &str,
    cwd: &Path,
    shell: &str,
    env_vars: &HashMap<String, String>,
) -> ExecResult {
    execute_shell_with_env_and_theme(command, cwd, shell, env_vars, &Theme::default())
}

pub fn execute_shell_with_env_and_theme(
    command: &str,
    cwd: &Path,
    shell: &str,
    env_vars: &HashMap<String, String>,
    theme: &Theme,
) -> ExecResult {
    let start = Instant::now();
    if is_plain_ls_command(command) {
        let out = Command::new(shell)
            .arg("-c")
            .arg(command)
            .current_dir(cwd)
            .envs(env_vars)
            .stdin(Stdio::inherit())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .output();
        let duration_ms = start.elapsed().as_millis() as i64;
        return match out {
            Ok(o) => {
                let raw = String::from_utf8_lossy(&o.stdout);
                print!("{}", colorize_ls_output_with_theme(&raw, cwd, theme));
                ExecResult {
                    exit_code: o.status.code().unwrap_or(1),
                    duration_ms,
                }
            }
            Err(e) => {
                eprintln!("lens: failed to spawn {}: {}", shell, e);
                ExecResult {
                    exit_code: 127,
                    duration_ms,
                }
            }
        };
    }

    let status = Command::new(shell)
        .arg("-c")
        .arg(command)
        .current_dir(cwd)
        .env("CLICOLOR", "1")
        .envs(env_vars)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status();

    let duration_ms = start.elapsed().as_millis() as i64;
    let exit_code = match status {
        Ok(s) => s.code().unwrap_or(1),
        Err(e) => {
            eprintln!("lens: failed to spawn {}: {}", shell, e);
            127
        }
    };

    ExecResult {
        exit_code,
        duration_ms,
    }
}

pub fn capture_shell_with_env(
    command: &str,
    cwd: &Path,
    shell: &str,
    env_vars: &HashMap<String, String>,
) -> (i32, String) {
    match Command::new(shell)
        .arg("-c")
        .arg(command)
        .current_dir(cwd)
        .envs(env_vars)
        .output()
    {
        Ok(out) => {
            let combined = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            (out.status.code().unwrap_or(1), combined)
        }
        Err(e) => (127, format!("Failed to execute `{}`: {}", command, e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn resolves_relative_and_previous_cd() {
        let tmp = tempdir().unwrap();
        let sub = tmp.path().join("sub");
        std::fs::create_dir(&sub).unwrap();

        let next = resolve_cd(Some("sub"), tmp.path(), None).unwrap();
        assert_eq!(next, sub.canonicalize().unwrap());

        let back = resolve_cd(Some("-"), &next, Some(tmp.path())).unwrap();
        assert_eq!(back, tmp.path().canonicalize().unwrap());
    }

    #[test]
    fn executes_shell_command_and_captures_exit_code() {
        let tmp = tempdir().unwrap();
        let ok = execute_shell("true", tmp.path(), "/bin/sh");
        assert_eq!(ok.exit_code, 0);

        let fail = execute_shell("exit 42", tmp.path(), "/bin/sh");
        assert_eq!(fail.exit_code, 42);
    }
}
