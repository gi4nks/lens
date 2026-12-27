use crate::config::LensConfig;
use std::collections::HashMap;

pub fn expand_alias(line: &str, cfg: &LensConfig) -> String {
    let mut parts = line.splitn(2, char::is_whitespace);
    let head = parts.next().unwrap_or("");
    let tail = parts.next().unwrap_or("");
    if let Some(target) = cfg.aliases.get(head) {
        if tail.is_empty() {
            target.clone()
        } else {
            format!("{} {}", target, tail)
        }
    } else {
        line.to_string()
    }
}

pub fn split_ai_pipe(line: &str) -> Option<(&str, &str)> {
    let (left, right) = line.split_once("| ?")?;
    let cmd = left.trim();
    let q = right.trim();
    if cmd.is_empty() || q.is_empty() {
        return None;
    }
    Some((cmd, q))
}

pub fn handle_env_builtin(line: &str, env_vars: &mut HashMap<String, String>) -> Option<i32> {
    if line == "export" {
        let mut keys: Vec<_> = env_vars.keys().collect();
        keys.sort();
        for k in keys {
            println!("export {}={}", k, env_vars[k]);
        }
        return Some(0);
    }
    if let Some(rest) = line.strip_prefix("export ").map(str::trim) {
        if let Some((k, v)) = rest.split_once('=') {
            let key = k.trim();
            let val = v.trim().trim_matches('"').trim_matches('\'');
            if !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                env_vars.insert(key.to_string(), val.to_string());
                return Some(0);
            }
        }
    }
    if let Some(rest) = line.strip_prefix("unset ").map(str::trim) {
        for key in rest.split_whitespace() {
            env_vars.remove(key);
        }
        return Some(0);
    }
    None
}

const SHELL_BUILTINS: &[&str] = &[
    "alias", "bg", "break", "builtin", "cd", "command", "continue", "echo", "eval", "exec",
    "export", "false", "fg", "hash", "jobs", "kill", "local", "printf", "pwd", "read", "return",
    "set", "shift", "source", "test", "true", "type", "ulimit", "umask", "unalias", "unset",
    "wait", "[", "[[",
];

fn command_in_path(cmd: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| dir.join(cmd).is_file())
}

pub fn is_likely_shell_command(line: &str, cfg: &LensConfig) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.contains('|')
        || trimmed.contains("&&")
        || trimmed.contains("||")
        || trimmed.contains(';')
        || trimmed.contains('>')
        || trimmed.contains('<')
    {
        return true;
    }

    let first = trimmed.split_whitespace().next().unwrap_or("");
    if cfg.aliases.contains_key(first) || SHELL_BUILTINS.contains(&first) {
        return true;
    }
    if first.starts_with("./")
        || first.starts_with("../")
        || first.starts_with('/')
        || first.starts_with('~')
    {
        return true;
    }
    if let Some((var, _)) = first.split_once('=') {
        if !var.is_empty() && var.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return true;
        }
    }
    command_in_path(first)
}
