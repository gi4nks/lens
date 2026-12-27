use super::*;

#[test]
fn expands_configured_aliases() {
    let mut cfg = LensConfig::default();
    cfg.aliases.insert("gs".into(), "git status".into());
    assert_eq!(expand_alias("gs", &cfg), "git status");
    assert_eq!(expand_alias("gs -s", &cfg), "git status -s");
    assert_eq!(expand_alias("ls -la", &cfg), "ls -la");
}

#[test]
fn classifies_shell_commands_vs_natural_language() {
    let mut cfg = LensConfig::default();
    cfg.aliases.insert("gs".into(), "git status".into());
    assert!(is_likely_shell_command("ls -la", &cfg));
    assert!(is_likely_shell_command("gs", &cfg));
    assert!(is_likely_shell_command("./lens", &cfg));
    assert!(is_likely_shell_command("FOO=bar env", &cfg));
    assert!(is_likely_shell_command("echo hi | wc -l", &cfg));
    assert!(!is_likely_shell_command(
        "cosa contiene questa cartella?",
        &cfg
    ));
    assert!(!is_likely_shell_command(
        "explain why the build failed",
        &cfg
    ));
}

#[test]
fn splits_ai_pipe_and_persists_export_unset() {
    assert_eq!(
        split_ai_pipe("git diff | ? write commit msg"),
        Some(("git diff", "write commit msg"))
    );
    assert_eq!(split_ai_pipe("echo hi | grep hi"), None);

    let mut env = HashMap::new();
    assert_eq!(handle_env_builtin("export FOO=\"bar\"", &mut env), Some(0));
    assert_eq!(env.get("FOO").map(String::as_str), Some("bar"));
    assert_eq!(handle_env_builtin("unset FOO", &mut env), Some(0));
    assert!(!env.contains_key("FOO"));
}
