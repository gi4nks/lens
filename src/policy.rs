//! Single mandatory policy gate for Lens execution paths.
//!
//! Every shell command, background task, workspace write, and goal tool call
//! must pass through [`enforce_policy`] before it can run: Harriet is evaluated
//! first, then the local [`SafetyChecker`], and finally an interactive
//! confirmation when required. If Harriet is unavailable, the gate fails closed
//! (local `SafetyChecker` plus mandatory interactive confirmation, or an
//! outright denial in [`ApprovalMode::NonInteractiveStrict`]).

use crate::harriet::{eval_tool_with_binary, HarrietDecision};
use crate::safety::{
    confirm_choice_raw, confirm_stdin, redact_secrets, ConfirmChoice, SafetyChecker,
};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalMode {
    /// Full interactive TTY/REPL approval (`confirm_stdin` / `confirm_choice_raw`).
    Interactive,
    /// Daemon / non-interactive strict profile: Harriet and `SafetyChecker`
    /// must both be available and clean; no stdin prompts are attempted.
    NonInteractiveStrict,
}

#[derive(Clone)]
pub struct PolicyRequest<'a> {
    pub tool: &'a str,
    pub command: Option<&'a str>,
    pub path: Option<&'a str>,
    pub cwd: &'a Path,
    pub safety: &'a SafetyChecker,
    pub approval_mode: ApprovalMode,
    /// Override the final confirmation prompt (redacted before printing);
    /// Harriet and `SafetyChecker` block prompts keep their own `[y/N]` text.
    pub confirm_prompt: Option<String>,
    /// Use `confirm_choice_raw` (`[y/N/a]`) instead of `confirm_stdin` (`[y/N]`).
    pub choice_confirm: bool,
    /// Exact-match user auto-approval; only honoured when nothing was flagged.
    pub auto_approved: bool,
    /// Optional explicit Harriet binary override for deterministic tests.
    pub harriet_binary: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyDecision {
    Allow,
    Approved { always: bool },
    Deny(String),
}

/// Emit a single-line, secret-redacted policy audit record to stderr.
pub fn audit_log(event: &str, detail: &str) {
    let clean = redact_secrets(&detail.replace(['\r', '\n'], " "));
    eprintln!("[policy-audit] {} {}", event, clean.trim());
}

/// The single mandatory policy gate: Harriet -> `SafetyChecker` -> confirmation.
pub fn enforce_policy(req: &PolicyRequest<'_>) -> PolicyDecision {
    let command_text = req.command.or(req.path).unwrap_or("");
    let strict = req.approval_mode == ApprovalMode::NonInteractiveStrict;
    let mut flagged = false;

    match eval_tool_with_binary(
        req.harriet_binary.as_deref(),
        req.tool,
        req.command,
        req.path,
        req.cwd,
    ) {
        HarrietDecision::Pass | HarrietDecision::Context(_) => {}
        HarrietDecision::Block(reason) => {
            flagged = true;
            audit_log(
                "policy-block",
                &format!("harriet tool={} reason={}", req.tool, reason),
            );
            if strict
                || confirm_block(&format!("[harriet] {} — Run anyway?", reason))
                    == ConfirmChoice::No
            {
                return PolicyDecision::Deny(format!("Blocked by Harriet policy: {}", reason));
            }
        }
        HarrietDecision::Unavailable(reason) => {
            flagged = true;
            audit_log(
                "harriet-unavailable",
                &format!("tool={} reason={}", req.tool, reason),
            );
            if strict {
                return PolicyDecision::Deny(format!("Harriet policy unavailable: {}", reason));
            }
            // Fail-closed local fallback: the SafetyChecker gate and mandatory
            // interactive confirmation below still apply.
            audit_log(
                "policy-fallback",
                "local SafetyChecker + interactive confirmation",
            );
        }
    }

    if let Some(hit) = req.safety.check(command_text) {
        flagged = true;
        audit_log(
            "policy-block",
            &format!("safety tool={} reason={}", req.tool, hit.reason),
        );
        if strict {
            return PolicyDecision::Deny(format!("Blocked by safety check: {}", hit.reason));
        }
        let prompt = format!("[safety] {} — Run anyway?", hit.reason);
        if confirm_block(&prompt) == ConfirmChoice::No {
            return PolicyDecision::Deny(format!("Blocked by safety check: {}", hit.reason));
        }
    }

    if strict {
        return PolicyDecision::Allow;
    }
    if !flagged && req.auto_approved {
        return PolicyDecision::Allow;
    }
    let prompt = redact_secrets(
        &req.confirm_prompt
            .clone()
            .unwrap_or_else(|| format!("[lens] Run `{}`?", command_text)),
    );
    match confirm(req, &prompt) {
        ConfirmChoice::Yes => PolicyDecision::Approved { always: false },
        ConfirmChoice::Always => PolicyDecision::Approved { always: !flagged },
        ConfirmChoice::No => PolicyDecision::Deny("Declined by user.".into()),
    }
}

/// Block overrides always use a plain `[y/N]` prompt; `a`/`always` is only
/// accepted at the final command confirmation, never at a policy block.
fn confirm_block(prompt: &str) -> ConfirmChoice {
    let prompt = redact_secrets(prompt);
    #[cfg(test)]
    test_confirm::record_prompt(&prompt);
    #[cfg(test)]
    if let Some(answer) = test_confirm::take_answer() {
        return if crate::safety::parse_confirm_yes_no(&answer) {
            ConfirmChoice::Yes
        } else {
            ConfirmChoice::No
        };
    }
    if confirm_stdin(&prompt) {
        ConfirmChoice::Yes
    } else {
        ConfirmChoice::No
    }
}

fn confirm(req: &PolicyRequest<'_>, prompt: &str) -> ConfirmChoice {
    let prompt = redact_secrets(prompt);
    #[cfg(test)]
    test_confirm::record_prompt(&prompt);
    #[cfg(test)]
    if let Some(answer) = test_confirm::take_answer() {
        return if req.choice_confirm {
            crate::safety::parse_confirm_choice(&answer)
        } else if crate::safety::parse_confirm_yes_no(&answer) {
            ConfirmChoice::Yes
        } else {
            ConfirmChoice::No
        };
    }
    if req.choice_confirm {
        confirm_choice_raw(&prompt)
    } else if confirm_stdin(&prompt) {
        ConfirmChoice::Yes
    } else {
        ConfirmChoice::No
    }
}

/// Thread-local confirmation answers for deterministic unit tests in other modules.
#[cfg(test)]
pub mod test_confirm {
    use std::cell::RefCell;

    thread_local! {
        static ANSWERS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
        static LAST_PROMPT: RefCell<Option<String>> = const { RefCell::new(None) };
    }

    pub fn set(answers: &[&str]) {
        ANSWERS.with(|a| {
            *a.borrow_mut() = answers.iter().map(|s| (*s).to_string()).collect();
        });
    }

    pub fn clear() {
        ANSWERS.with(|a| a.borrow_mut().clear());
        LAST_PROMPT.with(|p| *p.borrow_mut() = None);
    }

    pub(crate) fn record_prompt(prompt: &str) {
        LAST_PROMPT.with(|p| *p.borrow_mut() = Some(prompt.to_string()));
    }

    pub fn last_prompt() -> Option<String> {
        LAST_PROMPT.with(|p| p.borrow().clone())
    }

    pub(crate) fn take_answer() -> Option<String> {
        ANSWERS.with(|a| {
            let mut answers = a.borrow_mut();
            if answers.is_empty() {
                None
            } else {
                Some(answers.remove(0))
            }
        })
    }
}

#[cfg(test)]
pub fn set_test_confirmations(answers: &[&str]) {
    test_confirm::set(answers);
}

#[cfg(test)]
pub fn clear_test_confirmations() {
    test_confirm::clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn script(dir: &std::path::Path, name: &str, body: &str) -> String {
        let path = dir.join(name);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::write(&path, format!("#!/bin/sh\n{}\n", body)).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        #[cfg(not(unix))]
        {
            fs::write(&path, body).unwrap();
        }
        path.display().to_string()
    }

    fn request<'a>(
        cwd: &'a Path,
        safety: &'a SafetyChecker,
        binary: Option<&'a str>,
        mode: ApprovalMode,
    ) -> PolicyRequest<'a> {
        PolicyRequest {
            tool: "Bash",
            command: Some("echo hello"),
            path: None,
            cwd,
            safety,
            approval_mode: mode,
            confirm_prompt: None,
            choice_confirm: false,
            auto_approved: false,
            harriet_binary: binary.map(str::to_string),
        }
    }

    #[test]
    fn strict_mode_allows_only_present_and_clean_harriet() {
        let tmp = tempdir().unwrap();
        let safety = SafetyChecker::load(None);
        let pass_bin = script(
            tmp.path(),
            "pass.sh",
            r#"printf '%s' '{"kind":"tool","decision":"pass","actions":[]}'"#,
        );
        let block_bin = script(
            tmp.path(),
            "block.sh",
            r#"printf '%s' '{"kind":"tool","decision":"block","actions":[{"reason":"denied by mock"}]}'"#,
        );
        let missing = Some("/nonexistent/lens-harriet-mock-binary");

        let mut req = request(
            tmp.path(),
            &safety,
            None,
            ApprovalMode::NonInteractiveStrict,
        );
        assert!(matches!(enforce_policy(&req), PolicyDecision::Deny(_)));

        req.harriet_binary = Some(pass_bin);
        assert_eq!(enforce_policy(&req), PolicyDecision::Allow);

        req.harriet_binary = Some(block_bin);
        assert_eq!(
            enforce_policy(&req),
            PolicyDecision::Deny("Blocked by Harriet policy: denied by mock".into())
        );

        req.harriet_binary = missing.map(str::to_string);
        assert!(matches!(enforce_policy(&req), PolicyDecision::Deny(_)));

        // Strict mode also denies local SafetyChecker hits with a passing Harriet.
        req.harriet_binary = Some(script(
            tmp.path(),
            "pass2.sh",
            r#"printf '%s' '{"kind":"tool","decision":"pass","actions":[]}'"#,
        ));
        req.command = Some("rm -rf /");
        assert!(matches!(enforce_policy(&req), PolicyDecision::Deny(_)));
    }

    #[test]
    fn interactive_fallback_requires_confirmation_and_safety_check() {
        let tmp = tempdir().unwrap();
        let safety = SafetyChecker::load(None);
        let pass_bin = script(
            tmp.path(),
            "pass-fallback.sh",
            r#"printf '%s' '{"kind":"tool","decision":"pass","actions":[]}'"#,
        );
        let mut req = request(
            tmp.path(),
            &safety,
            Some(&pass_bin),
            ApprovalMode::Interactive,
        );
        req.command = Some("rm -rf /");

        set_test_confirmations(&["n"]);
        let denied = enforce_policy(&req);
        clear_test_confirmations();
        assert!(matches!(denied, PolicyDecision::Deny(_)));

        set_test_confirmations(&["y", "y"]);
        let approved = enforce_policy(&req);
        clear_test_confirmations();
        assert_eq!(approved, PolicyDecision::Approved { always: false });

        set_test_confirmations(&["n"]);
        let strict = PolicyRequest {
            approval_mode: ApprovalMode::NonInteractiveStrict,
            ..req
        };
        assert!(matches!(enforce_policy(&strict), PolicyDecision::Deny(_)));
        clear_test_confirmations();
    }

    #[test]
    fn interactive_unavailable_harriet_requires_extra_confirmation() {
        let tmp = tempdir().unwrap();
        let safety = SafetyChecker::load(None);
        let mut req = request(
            tmp.path(),
            &safety,
            Some("/nonexistent/lens-harriet-mock-binary"),
            ApprovalMode::Interactive,
        );
        req.command = Some("rm -rf /");

        // Unavailable Harriet -> local safety prompt + mandatory final confirmation.
        set_test_confirmations(&["y", "n"]);
        assert!(matches!(enforce_policy(&req), PolicyDecision::Deny(_)));
        clear_test_confirmations();

        set_test_confirmations(&["y", "y"]);
        assert_eq!(
            enforce_policy(&req),
            PolicyDecision::Approved { always: false }
        );
        clear_test_confirmations();
    }

    #[test]
    fn auto_approved_is_honoured_only_when_unflagged() {
        let tmp = tempdir().unwrap();
        let safety = SafetyChecker::load(None);
        let mut req = request(tmp.path(), &safety, None, ApprovalMode::Interactive);
        req.auto_approved = true;
        // Harriet unavailable -> flagged, so auto-approval must not skip the prompt.
        set_test_confirmations(&["n"]);
        assert!(matches!(enforce_policy(&req), PolicyDecision::Deny(_)));
        clear_test_confirmations();
    }

    #[test]
    fn confirmation_prompt_is_redacted() {
        let tmp = tempdir().unwrap();
        let safety = SafetyChecker::load(None);
        let pass_bin = script(
            tmp.path(),
            "pass-prompt.sh",
            r#"printf '%s' '{"kind":"tool","decision":"pass","actions":[]}'"#,
        );
        let mut req = request(
            tmp.path(),
            &safety,
            Some(&pass_bin),
            ApprovalMode::Interactive,
        );
        req.confirm_prompt = Some("[goal] Run `echo sk-abcdefghijklmnopqrstuvwxyz`?".into());

        set_test_confirmations(&["y"]);
        assert_eq!(
            enforce_policy(&req),
            PolicyDecision::Approved { always: false }
        );
        let prompt = test_confirm::last_prompt().unwrap_or_default();
        clear_test_confirmations();
        assert!(prompt.contains("[REDACTED]"));
        assert!(!prompt.contains("sk-abcdefghijklmnopqrstuvwxyz"));
    }
}
