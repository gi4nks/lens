use std::fs;
use std::path::Path;

pub fn list_ssh_hosts() -> Vec<String> {
    let Ok(home) = std::env::var("HOME") else {
        return Vec::new();
    };
    list_ssh_hosts_in(Path::new(&home))
}

/// Same as [`list_ssh_hosts`], with an explicit home directory for scoped tests.
pub(super) fn list_ssh_hosts_in(home: &Path) -> Vec<String> {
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
