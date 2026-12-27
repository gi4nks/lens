//! Deterministic structural guard for the S3/R5 module split.
//!
//! Pins the new submodule layout, bounds module sizes so the split cannot
//! regress into god modules, verifies the public compatibility paths, and
//! enforces the S2 layering boundary (`commands` must not import `repl`).

/// `(relative path, embedded source, maximum line count)`.
/// `include_str!` also guarantees compile-time presence of every file.
const SPLIT_FILES: &[(&str, &str, usize)] = &[
    ("src/commands.rs", include_str!("../src/commands.rs"), 80),
    (
        "src/commands/config.rs",
        include_str!("../src/commands/config.rs"),
        60,
    ),
    (
        "src/commands/context.rs",
        include_str!("../src/commands/context.rs"),
        140,
    ),
    (
        "src/commands/dispatch.rs",
        include_str!("../src/commands/dispatch.rs"),
        1000,
    ),
    (
        "src/commands/doctor.rs",
        include_str!("../src/commands/doctor.rs"),
        250,
    ),
    (
        "src/commands/tests.rs",
        include_str!("../src/commands/tests.rs"),
        520,
    ),
    ("src/repl.rs", include_str!("../src/repl.rs"), 400),
    (
        "src/repl/input.rs",
        include_str!("../src/repl/input.rs"),
        140,
    ),
    (
        "src/repl/session.rs",
        include_str!("../src/repl/session.rs"),
        150,
    ),
    (
        "src/repl/tests.rs",
        include_str!("../src/repl/tests.rs"),
        80,
    ),
    ("src/tools.rs", include_str!("../src/tools.rs"), 100),
    (
        "src/tools/context.rs",
        include_str!("../src/tools/context.rs"),
        150,
    ),
    (
        "src/tools/dispatch.rs",
        include_str!("../src/tools/dispatch.rs"),
        110,
    ),
    (
        "src/tools/dispatch_inner.rs",
        include_str!("../src/tools/dispatch_inner.rs"),
        560,
    ),
    ("src/tools/git.rs", include_str!("../src/tools/git.rs"), 90),
    (
        "src/tools/process.rs",
        include_str!("../src/tools/process.rs"),
        160,
    ),
    ("src/tools/ssh.rs", include_str!("../src/tools/ssh.rs"), 80),
    (
        "src/tools/tests.rs",
        include_str!("../src/tools/tests.rs"),
        730,
    ),
    (
        "src/tools/workspace.rs",
        include_str!("../src/tools/workspace.rs"),
        120,
    ),
];

fn production_source(src: &str) -> &str {
    src.split("#[cfg(test)]").next().unwrap_or(src)
}

#[test]
fn split_modules_are_present_within_line_bounds() {
    for &(path, src, max_lines) in SPLIT_FILES {
        let lines = src.lines().count();
        assert!(
            lines > 0,
            "{path} must exist and be non-empty (guarded by include_str!)"
        );
        assert!(
            lines <= max_lines,
            "{path} has {lines} lines, exceeding the {max_lines}-line bound"
        );
    }
}

#[test]
fn all_commands_files_are_covered_by_the_structural_manifest() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/commands");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .expect("src/commands directory must exist")
        .map(|entry| {
            let entry = entry.expect("readable directory entry");
            let name = entry.file_name().to_string_lossy().into_owned();
            assert!(
                name.ends_with(".rs"),
                "unexpected file in src/commands: {name}"
            );
            format!("src/commands/{name}")
        })
        .collect();
    on_disk.sort();
    let mut manifest: Vec<String> = SPLIT_FILES
        .iter()
        .filter(|(path, _, _)| path.starts_with("src/commands/"))
        .map(|(path, _, _)| (*path).to_string())
        .collect();
    manifest.sort();
    assert_eq!(
        on_disk, manifest,
        "manifest must cover every src/commands/*.rs file"
    );
}

#[test]
fn commands_have_zero_repl_imports() {
    for &(path, src, _) in SPLIT_FILES
        .iter()
        .filter(|(path, _, _)| *path == "src/commands.rs" || path.starts_with("src/commands/"))
    {
        for (idx, line) in production_source(src).lines().enumerate() {
            let trimmed = line.trim();
            assert!(
                !trimmed.contains("repl::") && !trimmed.contains("crate::repl"),
                "{path}:{} must not import repl: {trimmed}",
                idx + 1
            );
        }
    }
}

#[test]
fn public_compatibility_paths_are_preserved() {
    // Resolving these paths at compile time guarantees the facade re-exports
    // survive the pure-move split for all crate-internal and public callers.
    let _ = (
        lens::commands::handle_slash,
        lens::commands::run_lens_doctor,
        lens::repl::run_repl,
        lens::repl::expand_alias,
        lens::repl::split_ai_pipe,
        lens::repl::handle_env_builtin,
        lens::repl::is_likely_shell_command,
        lens::repl::cmd_action_prompt,
        lens::tools::execute_tool,
        lens::tools::execute_tool_with_approval,
        lens::tools::normalize_tool_name,
        lens::tools::build_cwd_context,
        lens::tools::parse_ssh_hosts_from,
    );
    let _: Option<(
        lens::commands::AppContext<'static>,
        lens::commands::SlashOutcome,
        lens::commands::DoctorCheck,
        lens::commands::DoctorReport,
        lens::tools::ToolOutput,
    )> = None;
}
