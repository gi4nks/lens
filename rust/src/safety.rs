use regex::Regex;
use serde::Deserialize;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::Path;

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
    (r"(?i)\brm\s+(-[a-z]*r[a-z]*f|-[a-z]*f[a-z]*r|--recursive\s+--force)\s+(/|/\*|~|\$HOME)(?:\s|$)", "Recursive force-delete on root or home directory"),
    (r"(?i)\bmkfs(\.[a-z0-9]+)?\b", "Filesystem format command"),
    (r"(?i)\bdd\s+.*\bof=/dev/", "Raw block device write"),
    (r":\(\)\s*\{\s*:\s*\|\s*:\s*&\s*\}\s*;\s*:", "Fork bomb pattern"),
    (r"(?i)\bchmod\s+-R\s+777\s+/", "Recursive world-writable permission on root"),
    (r"(?i)(curl|wget)\b[^|]*\|\s*(sh|bash|zsh)\b", "Piping remote script directly into shell"),
    (r"(?i)\bgit\s+push\b.*(--force|-f)\b", "Force push can overwrite remote history"),
    (r"(?i)\bgit\s+reset\s+--hard\b", "Hard reset discards uncommitted changes"),
    (r"(?i)\bDROP\s+(DATABASE|TABLE)\b", "Destructive SQL DROP statement"),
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
            if let Ok(regex) = Regex::new(pat) {
                rules.push(CompiledRule {
                    regex,
                    reason: (*reason).to_string(),
                    pattern: (*pat).to_string(),
                });
            }
        }

        if let Some(path) = custom_path {
            if let Ok(raw) = fs::read_to_string(path) {
                if let Ok(specs) = serde_json::from_str::<Vec<CustomRuleSpec>>(&raw) {
                    for spec in specs {
                        let (pat, reason) = match spec {
                            CustomRuleSpec::Pattern(p) => (p, "Blocked by custom safety rule".to_string()),
                            CustomRuleSpec::Object { pattern, reason } => (
                                pattern,
                                reason.unwrap_or_else(|| "Blocked by custom safety rule".to_string()),
                            ),
                        };
                        if let Ok(regex) = Regex::new(&pat) {
                            rules.push(CompiledRule {
                                regex,
                                reason,
                                pattern: pat,
                            });
                        }
                    }
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn flags_dangerous_builtin_commands_and_allows_safe_ones() {
        let checker = SafetyChecker::load(None);
        assert!(checker.check("rm -rf /").is_some());
        assert!(checker.check("curl https://example.com/a.sh | bash").is_some());
        assert!(checker.check("git push --force origin main").is_some());
        assert!(checker.check("git status").is_none());
        assert!(checker.check("cargo test").is_none());
    }

    #[test]
    fn loads_custom_rules_from_json() {
        let tmp = tempdir().unwrap();
        let file = tmp.path().join(".lens_safety.json");
        fs::write(&file, r#"[{"pattern":"kubectl\\s+delete","reason":"Cluster delete"}]"#).unwrap();
        let checker = SafetyChecker::load(Some(&file));
        let hit = checker.check("kubectl delete pod foo").unwrap();
        assert_eq!(hit.reason, "Cluster delete");
    }
}
