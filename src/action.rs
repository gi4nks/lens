//! Structured `<action>` tag parsing for assistant responses.
//!
//! The assistant may embed a machine-readable action inside its reply:
//! `<action type="cmd|goal|flow|flow_analyze">payload</action>`.
//! This module extracts the first well-formed tag and can strip it from
//! the printed markdown output.

/// Kind of action requested by the assistant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionKind {
    /// Run a shell command through safety gating.
    Cmd,
    /// Start a budgeted goal loop.
    Goal,
    /// Launch a flow task in the background.
    Flow,
    /// Run flow analysis on a payload.
    FlowAnalyze,
}

impl ActionKind {
    /// Parse the `type` attribute value of an `<action>` tag.
    pub fn from_type_str(s: &str) -> Option<ActionKind> {
        match s {
            "cmd" => Some(ActionKind::Cmd),
            "goal" => Some(ActionKind::Goal),
            "flow" => Some(ActionKind::Flow),
            "flow_analyze" => Some(ActionKind::FlowAnalyze),
            _ => None,
        }
    }
}

/// A parsed `<action>` tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    /// What kind of action was requested.
    pub kind: ActionKind,
    /// Trimmed payload of the tag.
    pub payload: String,
}

/// Find the first well-formed `<action type="...">payload</action>` in `text`.
///
/// Returns `None` when no tag is present, the type is unknown, or the
/// payload is empty after trimming.
pub fn parse_action(text: &str) -> Option<Action> {
    let start = text.find("<action")?;
    let open_end = text[start..].find('>')? + start + 1;
    let close = text[open_end..].find("</action>")? + open_end;
    let attrs = &text[start..open_end - 1];
    let payload = &text[open_end..close];

    let kind = parse_type_attr(attrs)?;
    let payload = payload.trim();
    if payload.is_empty() {
        return None;
    }
    Some(Action {
        kind,
        payload: payload.to_string(),
    })
}

/// Extract the `type` attribute value from an opening tag string.
fn parse_type_attr(attrs: &str) -> Option<ActionKind> {
    let rest = attrs.strip_prefix("<action").unwrap_or(attrs).trim_start();
    let (name, value) = rest.split_once('=')?;
    if name.trim() != "type" {
        return None;
    }
    let value = value.trim();
    let value = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
        .unwrap_or(value);
    ActionKind::from_type_str(value)
}

/// Remove the first well-formed `<action>` tag from `text`, leaving the
/// surrounding text intact. Text without a parsable tag is returned unchanged.
pub fn strip_action(text: &str) -> String {
    match parse_action(text) {
        Some(_) => {
            let start = text.find("<action").unwrap();
            let open_end = text[start..].find('>').unwrap() + start + 1;
            let close = text[open_end..].find("</action>").unwrap() + open_end + "</action>".len();
            let mut out = String::with_capacity(text.len());
            out.push_str(&text[..start]);
            out.push_str(&text[close..]);
            out
        }
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cmd_tag() {
        let a = parse_action("Sure.\n<action type=\"cmd\">ls -la</action>\nDone.").unwrap();
        assert_eq!(a.kind, ActionKind::Cmd);
        assert_eq!(a.payload, "ls -la");
    }

    #[test]
    fn parses_goal_tag() {
        let a = parse_action("<action type=\"goal\">fix the build</action>").unwrap();
        assert_eq!(a.kind, ActionKind::Goal);
        assert_eq!(a.payload, "fix the build");
    }

    #[test]
    fn parses_flow_tag() {
        let a = parse_action("<action type=\"flow\">run tests</action>").unwrap();
        assert_eq!(a.kind, ActionKind::Flow);
        assert_eq!(a.payload, "run tests");
    }

    #[test]
    fn parses_flow_analyze_tag() {
        let a = parse_action("<action type=\"flow_analyze\">src/main.rs</action>").unwrap();
        assert_eq!(a.kind, ActionKind::FlowAnalyze);
        assert_eq!(a.payload, "src/main.rs");
    }

    #[test]
    fn missing_tag_returns_none() {
        assert!(parse_action("No action here.").is_none());
    }

    #[test]
    fn extra_whitespace_is_trimmed() {
        let a = parse_action("<action type=\"cmd\">   echo hi   </action>").unwrap();
        assert_eq!(a.payload, "echo hi");
    }

    #[test]
    fn multiline_payload_is_trimmed() {
        let a =
            parse_action("<action type=\"cmd\">\n  cargo test\n  cargo check\n</action>").unwrap();
        assert_eq!(a.payload, "cargo test\n  cargo check");
    }

    #[test]
    fn unknown_type_returns_none() {
        assert!(parse_action("<action type=\"delete\">rm -rf /</action>").is_none());
    }

    #[test]
    fn missing_type_attr_returns_none() {
        assert!(parse_action("<action>ls</action>").is_none());
    }

    #[test]
    fn empty_payload_returns_none() {
        assert!(parse_action("<action type=\"cmd\">   </action>").is_none());
    }

    #[test]
    fn unclosed_tag_returns_none() {
        assert!(parse_action("<action type=\"cmd\">ls -la").is_none());
    }

    #[test]
    fn first_tag_wins() {
        let text = "<action type=\"cmd\">first</action> then <action type=\"goal\">second</action>";
        let a = parse_action(text).unwrap();
        assert_eq!(a.kind, ActionKind::Cmd);
        assert_eq!(a.payload, "first");
    }

    #[test]
    fn strip_removes_tag_and_keeps_text() {
        let text = "Before.\n<action type=\"cmd\">ls</action>\nAfter.";
        assert_eq!(strip_action(text), "Before.\n\nAfter.");
    }

    #[test]
    fn strip_leaves_unparsable_text_unchanged() {
        let text = "Just prose, no tags.";
        assert_eq!(strip_action(text), text);
    }

    #[test]
    fn strip_leaves_invalid_type_unchanged() {
        let text = "<action type=\"nope\">x</action>";
        assert_eq!(strip_action(text), text);
    }
}
