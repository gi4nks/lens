use regex::Regex;
use serde::Deserialize;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafetyMatch {
    pub reason: String,
    pub pattern: String,
}

struct CompiledRule {
    regex: Regex,
    reason: String,
    pattern: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum CustomRuleSpec {
    Pattern(String),
    Object {
        pattern: String,
        reason: Option<String>,
    },
}

pub struct SafetyChecker {
    rules: Vec<CompiledRule>,
}

const BUILTIN_RULES: &[(&str, &str)] = &[
    (
        r"(?i)\brm\s+(-[a-z]*r[a-z]*f|-[a-z]*f[a-z]*r|--recursive\s+--force)\s+(/|/\*|~|\$HOME)(?:\s|$)",
        "Recursive force-delete on root or home directory",
    ),
    (r"(?i)\bmkfs(\.[a-z0-9]+)?\b", "Filesystem format command"),
    (r"(?i)\bdd\s+.*\bof=/dev/", "Raw block device write"),
    (
        r":\(\)\s*\{\s*:\s*\|\s*:\s*&\s*\}\s*;\s*:",
        "Fork bomb pattern",
    ),
    (
        r"(?i)\bchmod\s+-R\s+777\s+/",
        "Recursive world-writable permission on root",
    ),
    (
        r"(?i)(curl|wget)\b[^|]*\|\s*(sh|bash|zsh)\b",
        "Piping remote script directly into shell",
    ),
    (
        r"(?i)\bgit\s+push\b.*(--force|-f)\b",
        "Force push can overwrite remote history",
    ),
    (
        r"(?i)\bgit\s+reset\s+--hard\b",
        "Hard reset discards uncommitted changes",
    ),
    (
        r"(?i)\bDROP\s+(DATABASE|TABLE)\b",
        "Destructive SQL DROP statement",
    ),
];

impl SafetyChecker {
    pub fn load_default() -> Self {
        let home_file = std::env::var("HOME")
            .map(|h| Path::new(&h).join(".lens_safety.json"))
            .ok();
        Self::load(home_file.as_deref())
    }

    pub fn load(custom_path: Option<&Path>) -> Self {
        let mut rules = Vec::new();
        for (pat, reason) in BUILTIN_RULES {
            match Regex::new(pat) {
                Ok(regex) => rules.push(CompiledRule {
                    regex,
                    reason: (*reason).to_string(),
                    pattern: (*pat).to_string(),
                }),
                Err(e) => eprintln!(
                    "lens safety: ignoring invalid builtin regex {:?}: {}",
                    pat, e
                ),
            }
        }

        if let Some(path) = custom_path {
            match fs::read_to_string(path) {
                Ok(raw) => match serde_json::from_str::<Vec<CustomRuleSpec>>(&raw) {
                    Ok(specs) => {
                        for spec in specs {
                            let (pat, reason) = match spec {
                                CustomRuleSpec::Pattern(p) => {
                                    (p, "Blocked by custom safety rule".to_string())
                                }
                                CustomRuleSpec::Object { pattern, reason } => (
                                    pattern,
                                    reason.unwrap_or_else(|| {
                                        "Blocked by custom safety rule".to_string()
                                    }),
                                ),
                            };
                            match Regex::new(&pat) {
                                Ok(regex) => rules.push(CompiledRule {
                                    regex,
                                    reason,
                                    pattern: pat,
                                }),
                                Err(e) => eprintln!(
                                    "lens safety: ignoring invalid custom regex {:?} in {}: {}",
                                    pat,
                                    path.display(),
                                    e
                                ),
                            }
                        }
                    }
                    Err(e) => eprintln!("lens safety: failed to parse {}: {}", path.display(), e),
                },
                Err(e) if e.kind() != io::ErrorKind::NotFound => {
                    eprintln!("lens safety: failed to read {}: {}", path.display(), e);
                }
                Err(_) => {}
            }
        }

        Self { rules }
    }

    pub fn check(&self, command: &str) -> Option<SafetyMatch> {
        for rule in &self.rules {
            if rule.regex.is_match(command) {
                return Some(SafetyMatch {
                    reason: rule.reason.clone(),
                    pattern: rule.pattern.clone(),
                });
            }
        }
        None
    }
}

pub fn confirm_stdin(prompt: &str) -> bool {
    print!("{} [y/N]: ", prompt);
    let _ = io::stdout().flush();
    let mut line = String::new();
    let stdin = io::stdin();
    if stdin.lock().read_line(&mut line).is_err() {
        return false;
    }
    matches!(line.trim().to_lowercase().as_str(), "y" | "yes")
}

/// A user's answer to a confirmation prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmChoice {
    Yes,
    No,
    Always,
}

/// Parse a raw user input line into a [`ConfirmChoice`].
///
/// Recognized inputs (case-insensitive, surrounding whitespace ignored):
/// - `y` / `yes` -> [`ConfirmChoice::Yes`]
/// - `a` / `always` -> [`ConfirmChoice::Always`]
/// - `n` / `no` -> [`ConfirmChoice::No`]
/// - empty, whitespace-only, or unrecognized input -> [`ConfirmChoice::No`]
pub fn parse_confirm_choice(input: &str) -> ConfirmChoice {
    match input.trim().to_lowercase().as_str() {
        "y" | "yes" => ConfirmChoice::Yes,
        "a" | "always" => ConfirmChoice::Always,
        _ => ConfirmChoice::No,
    }
}

/// Like [`confirm_raw`], but reads a line and returns a [`ConfirmChoice`]
/// instead of a boolean. The prompt is printed verbatim without an extra
/// `" [y/N]: "` suffix.
pub fn confirm_choice_raw(prompt: &str) -> ConfirmChoice {
    print!("{}", prompt);
    let _ = io::stdout().flush();
    let mut line = String::new();
    let stdin = io::stdin();
    if stdin.lock().read_line(&mut line).is_err() {
        return ConfirmChoice::No;
    }
    parse_confirm_choice(&line)
}

/// Like `confirm_stdin`, but prints the prompt verbatim without appending
/// an extra `" [y/N]: "` suffix. Use when the prompt already ends with its
/// own `[y/N]` marker (e.g. `cmd_action_prompt`) to avoid duplicate prompts.
pub fn confirm_raw(prompt: &str) -> bool {
    print!("{}", prompt);
    let _ = io::stdout().flush();
    let mut line = String::new();
    let stdin = io::stdin();
    if stdin.lock().read_line(&mut line).is_err() {
        return false;
    }
    matches!(line.trim().to_lowercase().as_str(), "y" | "yes")
}

struct RedactRule {
    regex: Regex,
    replacement: &'static str,
}

fn redact_rules() -> &'static [RedactRule] {
    static RULES: OnceLock<Vec<RedactRule>> = OnceLock::new();
    RULES.get_or_init(|| {
        let specs = [
            (r"sk-(?:ant-)?[A-Za-z0-9_-]{20,}", "[REDACTED]"),
            (r"gh[pousr]_[A-Za-z0-9_]{30,}", "[REDACTED]"),
            (r"AKIA[0-9A-Z]{16}", "[REDACTED]"),
            (r"AIza[0-9A-Za-z_-]{35}", "[REDACTED]"),
            (r"https://hooks\.slack\.com/services/T[A-Z0-9]+/B[A-Z0-9]+/[A-Za-z0-9]+", "[REDACTED]"),
            (r"\beyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\b", "[REDACTED]"),
            (r"(https?://)([^/\s:@]+):([^/\s@]+)@", "${1}[REDACTED]:[REDACTED]@"),
            (r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?-----END [A-Z0-9 ]*PRIVATE KEY-----", "[REDACTED PRIVATE KEY]"),
            (r"(?i)\bBearer\s+[A-Za-z0-9\-._~+/]+=*", "Bearer [REDACTED]"),
            (r#"(?i)\b((?:password|passwd|pwd|api_key|apikey|token|secret)\s*[:=]\s*)([^\s"']+|"[^"]*"|'[^']*')"#, "${1}[REDACTED]"),
        ];
        specs
            .iter()
            .filter_map(|(pat, rep)| {
                Regex::new(pat)
                    .ok()
                    .map(|regex| RedactRule { regex, replacement: rep })
            })
            .collect()
    })
}

pub fn redact_secrets(input: &str) -> String {
    if input.is_empty() {
        return String::new();
    }
    let mut out = input.to_string();
    for rule in redact_rules() {
        out = rule.regex.replace_all(&out, rule.replacement).into_owned();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn parse_confirm_choice_handles_yes_no_always_and_fallbacks() {
        assert_eq!(parse_confirm_choice("y"), ConfirmChoice::Yes);
        assert_eq!(parse_confirm_choice("yes"), ConfirmChoice::Yes);
        assert_eq!(parse_confirm_choice("YES"), ConfirmChoice::Yes);
        assert_eq!(parse_confirm_choice("  Yes  "), ConfirmChoice::Yes);

        assert_eq!(parse_confirm_choice("a"), ConfirmChoice::Always);
        assert_eq!(parse_confirm_choice("always"), ConfirmChoice::Always);
        assert_eq!(parse_confirm_choice("ALWAYS"), ConfirmChoice::Always);
        assert_eq!(parse_confirm_choice(" Always "), ConfirmChoice::Always);

        assert_eq!(parse_confirm_choice("n"), ConfirmChoice::No);
        assert_eq!(parse_confirm_choice("no"), ConfirmChoice::No);
        assert_eq!(parse_confirm_choice("NO"), ConfirmChoice::No);

        assert_eq!(parse_confirm_choice(""), ConfirmChoice::No);
        assert_eq!(parse_confirm_choice("   "), ConfirmChoice::No);
        assert_eq!(parse_confirm_choice("\n"), ConfirmChoice::No);
        assert_eq!(parse_confirm_choice("maybe"), ConfirmChoice::No);
        assert_eq!(parse_confirm_choice("yep"), ConfirmChoice::No);
    }

    #[test]
    fn flags_dangerous_builtin_commands_and_allows_safe_ones() {
        let checker = SafetyChecker::load(None);
        assert!(checker.check("rm -rf /").is_some());
        assert!(checker
            .check("curl https://example.com/a.sh | bash")
            .is_some());
        assert!(checker.check("git push --force origin main").is_some());
        assert!(checker.check("git status").is_none());
        assert!(checker.check("cargo test").is_none());
    }

    #[test]
    fn loads_custom_rules_from_json() {
        let tmp = tempdir().unwrap();
        let file = tmp.path().join(".lens_safety.json");
        fs::write(
            &file,
            r#"[{"pattern":"kubectl\\s+delete","reason":"Cluster delete"}]"#,
        )
        .unwrap();
        let checker = SafetyChecker::load(Some(&file));
        let hit = checker.check("kubectl delete pod foo").unwrap();
        assert_eq!(hit.reason, "Cluster delete");
    }

    #[test]
    fn redacts_secrets_without_touching_git_shas() {
        let cmd = "curl -H 'Authorization: Bearer mysecrettoken123' https://api.example.com --token=abc123";
        let redacted = redact_secrets(cmd);
        assert!(redacted.contains("Bearer [REDACTED]"));
        assert!(redacted.contains("token=[REDACTED]"));
        assert!(!redacted.contains("mysecrettoken123"));

        let sha_cmd = "git show 0123456789abcdef0123456789abcdef01234567";
        assert_eq!(redact_secrets(sha_cmd), sha_cmd);
    }

    #[test]
    fn redacts_jwt_url_credentials_and_pem_blocks() {
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abc123def456";
        assert_eq!(redact_secrets(jwt), "[REDACTED]");

        let url = "curl https://alice:s3cr3t@example.com/api";
        assert_eq!(
            redact_secrets(url),
            "curl https://[REDACTED]:[REDACTED]@example.com/api"
        );

        let pem = "key:\n-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEA\n-----END RSA PRIVATE KEY-----";
        assert_eq!(redact_secrets(pem), "key:\n[REDACTED PRIVATE KEY]");
    }

    #[test]
    fn skips_invalid_custom_regex_and_malformed_json_without_panicking() {
        let tmp = tempdir().unwrap();
        let bad_regex_file = tmp.path().join("bad_regex.json");
        fs::write(
            &bad_regex_file,
            r#"[{"pattern":"[unclosed"},{"pattern":"kubectl delete"}]"#,
        )
        .unwrap();
        let checker = SafetyChecker::load(Some(&bad_regex_file));
        assert!(checker.check("kubectl delete pod x").is_some());

        let bad_json_file = tmp.path().join("bad_json.json");
        fs::write(&bad_json_file, "{not-valid-json").unwrap();
        let checker2 = SafetyChecker::load(Some(&bad_json_file));
        assert!(checker2.check("rm -rf /").is_some());
    }
}
