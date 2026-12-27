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

/// Redact secrets from a confirmation prompt before it is printed.
///
/// Both interactive confirmation helpers print the result of this pure helper
/// so credential values embedded in commands, paths, or policy reasons never
/// reach the terminal or logs.
pub fn redact_confirm_prompt(prompt: &str) -> String {
    redact_secrets(prompt)
}

/// Parse a raw answer to a plain `[y/N]` confirmation.
///
/// Only `y`/`yes` (case-insensitive, surrounding whitespace ignored) is
/// accepted. `a`/`always` is deliberately rejected here: permanent approval is
/// reserved for [`confirm_choice_raw`] (used only under `choice_confirm`),
/// where [`parse_confirm_choice`] maps it to [`ConfirmChoice::Always`] after an
/// explicit `[y/N/a]` prompt.
pub fn parse_confirm_yes_no(input: &str) -> bool {
    matches!(input.trim().to_lowercase().as_str(), "y" | "yes")
}

/// Ask a plain `[y/N]` confirmation, printing a secret-redacted prompt.
///
/// `a`/`always` is rejected; use [`confirm_choice_raw`] when `choice_confirm`
/// explicitly opts into `[y/N/a]` approval.
pub fn confirm_stdin(prompt: &str) -> bool {
    print!("{} [y/N]: ", redact_confirm_prompt(prompt));
    let _ = io::stdout().flush();
    let mut line = String::new();
    let stdin = io::stdin();
    if stdin.lock().read_line(&mut line).is_err() {
        return false;
    }
    parse_confirm_yes_no(&line)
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
/// - `a` / `always` -> [`ConfirmChoice::Always`] (only via `confirm_choice_raw`
///   under `choice_confirm`, never for plain `[y/N]` prompts)
/// - `n` / `no` -> [`ConfirmChoice::No`]
/// - empty, whitespace-only, or unrecognized input -> [`ConfirmChoice::No`]
pub fn parse_confirm_choice(input: &str) -> ConfirmChoice {
    match input.trim().to_lowercase().as_str() {
        "y" | "yes" => ConfirmChoice::Yes,
        "a" | "always" => ConfirmChoice::Always,
        _ => ConfirmChoice::No,
    }
}

/// Read a line from stdin and return a [`ConfirmChoice`], printing a
/// secret-redacted prompt without an extra `" [y/N]: "` suffix.
///
/// This is the only confirmation path that accepts `a`/`always`; callers must
/// opt in via `choice_confirm` and advertise `[y/N/a]` in the prompt.
pub fn confirm_choice_raw(prompt: &str) -> ConfirmChoice {
    print!("{}", redact_confirm_prompt(prompt));
    let _ = io::stdout().flush();
    let mut line = String::new();
    let stdin = io::stdin();
    if stdin.lock().read_line(&mut line).is_err() {
        return ConfirmChoice::No;
    }
    parse_confirm_choice(&line)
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
    fn redact_confirm_prompt_masks_secrets_in_prompts() {
        let prompt = "[lens] Run `curl -H 'Authorization: Bearer supersecrettoken123' https://example.com --token=abc123`?";
        let redacted = redact_confirm_prompt(prompt);
        assert!(redacted.contains("Bearer [REDACTED]"));
        assert!(redacted.contains("token=[REDACTED]"));
        assert!(!redacted.contains("supersecrettoken123"));
        assert!(!redacted.contains("abc123"));
        assert!(redacted.contains("[lens] Run `curl"));

        let api_key_prompt = "[harriet] Run with api_key=sk-abcdefghijklmnopqrstuvwxyz [y/N/a]?";
        let redacted_key = redact_confirm_prompt(api_key_prompt);
        assert!(redacted_key.contains("api_key=[REDACTED]"));
        assert!(!redacted_key.contains("sk-abcdefghijklmnopqrstuvwxyz"));
        assert!(redacted_key.contains("[y/N/a]?"));

        assert_eq!(
            redact_confirm_prompt("[lens] Run `echo hello`?"),
            "[lens] Run `echo hello`?"
        );
    }

    #[test]
    fn parse_confirm_yes_no_rejects_always_reserved_for_choice_confirm() {
        assert!(parse_confirm_yes_no("y"));
        assert!(parse_confirm_yes_no("YES"));
        assert!(parse_confirm_yes_no("  Yes  "));

        assert!(!parse_confirm_yes_no("a"));
        assert!(!parse_confirm_yes_no("always"));
        assert!(!parse_confirm_yes_no("ALWAYS"));
        assert!(!parse_confirm_yes_no("  Always  "));
        assert!(!parse_confirm_yes_no("n"));
        assert!(!parse_confirm_yes_no(""));
        assert!(!parse_confirm_yes_no("maybe"));

        // `always` remains valid only for the explicit `[y/N/a]` path.
        assert_eq!(parse_confirm_choice("a"), ConfirmChoice::Always);
        assert_eq!(parse_confirm_choice("always"), ConfirmChoice::Always);
    }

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
