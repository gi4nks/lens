    use super::*;
    use serde_json::json;
    use tempfile::tempdir;

    #[cfg(unix)]
    fn ssh_env_fixture(
        config: &str,
        script: &str,
    ) -> (tempfile::TempDir, tempfile::TempDir, PathBuf) {
        use std::os::unix::fs::PermissionsExt;

        let home = tempdir().unwrap();
        let bin = tempdir().unwrap();
        fs::create_dir_all(home.path().join(".ssh")).unwrap();
        fs::write(home.path().join(".ssh/config"), config).unwrap();
        let ssh = bin.path().join("ssh");
        fs::write(&ssh, script).unwrap();
        fs::set_permissions(&ssh, fs::Permissions::from_mode(0o755)).unwrap();
        let scoped_path = PathBuf::from(format!(
            "{}:{}",
            bin.path().display(),
            std::env::var("PATH").unwrap_or_default()
        ));
        (home, bin, scoped_path)
    }

    fn confirm(answers: &[&str]) {
        crate::policy::set_test_confirmations(answers);
    }

    fn clear_confirmations() {
        crate::policy::clear_test_confirmations();
    }

    #[test]
    fn blocks_path_traversal_outside_workspace() {
        let tmp = tempdir().unwrap();
        let safety = SafetyChecker::load(None);
        let out = execute_tool(
            "fs.read_file",
            &json!({"path": "../etc/passwd"}),
            tmp.path(),
            "/bin/sh",
            &safety,
        );
        assert!(!out.ok);
    }

    #[test]
    fn reads_and_lists_workspace_files() {
        let tmp = tempdir().unwrap();
        fs::write(tmp.path().join("hello.txt"), "world").unwrap();
        let safety = SafetyChecker::load(None);

        let list = execute_tool("fs.list_dir", &json!({}), tmp.path(), "/bin/sh", &safety);
        assert!(list.ok);
        assert!(list.output.contains("hello.txt"));

        let read = execute_tool(
            "fs.read_file",
            &json!({"path": "hello.txt"}),
            tmp.path(),
            "/bin/sh",
            &safety,
        );
        assert!(read.ok);
        assert_eq!(read.output, "world");

        let many = execute_tool(
            "fs.read_many",
            &json!({"paths": ["hello.txt", ".."]}),
            tmp.path(),
            "/bin/sh",
            &safety,
        );
        assert!(many.ok);
        assert!(many.output.contains("world"));
        assert!(many.output.contains("escapes workspace"));
    }

    #[test]
    fn extracts_mentioned_workspace_files_case_insensitively() {
        let tmp = tempdir().unwrap();
        fs::write(tmp.path().join("Makefile"), "build:\n\tcargo build\n").unwrap();
        let ctx = extract_mentioned_files_context(tmp.path(), "analizza il makefile per favore");
        assert!(ctx.contains("Makefile"));
        assert!(ctx.contains("cargo build"));
    }

    #[test]
    fn parses_ssh_host_aliases_skipping_wildcards() {
        let cfg = "# comment\nHost prod-box dev-box\n  User alice\nHost *\n  IdentitiesOnly yes\n";
        assert_eq!(parse_ssh_hosts_from(cfg), vec!["prod-box", "dev-box"]);
    }

    #[cfg(unix)]
    #[test]
    fn ssh_inspect_host_rejects_unknown_host_before_policy_or_spawn() {
        let marker = tempdir().unwrap();
        let invoked = marker.path().join("ssh-invoked");
        let (home, _bin, scoped_path) = ssh_env_fixture(
            "Host prod-box\n",
            &format!("#!/bin/sh\ntouch {}\necho uptime\n", invoked.display()),
        );
        let tmp = tempdir().unwrap();
        let safety = SafetyChecker::load(None);

        clear_confirmations();
        confirm(&["y"]);
        let out = execute_tool_with_approval_inner(
            "ssh.inspect_host",
            &json!({"host": "rogue-host", "check": "uptime"}),
            tmp.path(),
            "/bin/sh",
            &safety,
            ApprovalMode::Interactive,
            SSH_TOOL_TIMEOUT_SECS,
            Some(home.path()),
            Some(&scoped_path),
        );
        assert!(crate::policy::test_confirm::last_prompt().is_none());
        clear_confirmations();
        assert!(!out.ok);
        assert!(
            out.output.contains("Unknown SSH host alias"),
            "{}",
            out.output
        );
        assert!(!invoked.exists(), "ssh must not spawn for an unknown host");
    }

    #[cfg(unix)]
    #[test]
    fn ssh_inspect_host_rejects_unknown_check_before_policy_or_spawn() {
        let marker = tempdir().unwrap();
        let invoked = marker.path().join("ssh-invoked");
        let (home, _bin, scoped_path) = ssh_env_fixture(
            "Host prod-box\n",
            &format!("#!/bin/sh\ntouch {}\necho uptime\n", invoked.display()),
        );
        let tmp = tempdir().unwrap();
        let safety = SafetyChecker::load(None);

        clear_confirmations();
        confirm(&["y"]);
        let out = execute_tool_with_approval_inner(
            "ssh.inspect_host",
            &json!({"host": "prod-box", "check": "whoami"}),
            tmp.path(),
            "/bin/sh",
            &safety,
            ApprovalMode::Interactive,
            SSH_TOOL_TIMEOUT_SECS,
            Some(home.path()),
            Some(&scoped_path),
        );
        assert!(crate::policy::test_confirm::last_prompt().is_none());
        clear_confirmations();
        assert!(!out.ok);
        assert!(out.output.contains("Unknown SSH check"), "{}", out.output);
        assert!(!invoked.exists(), "ssh must not spawn for an unknown check");
    }

    #[cfg(unix)]
    #[test]
    fn ssh_inspect_host_redacts_output_and_keeps_policy_gate() {
        let state = tempdir().unwrap();
        let args_file = state.path().join("ssh-args");
        let (home, _bin, scoped_path) = ssh_env_fixture(
            "Host prod-box\n",
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > {}\necho ssh-benign-marker\necho Bearer mySecretToken12345\necho password=hunter2secret\n",
                args_file.display()
            ),
        );
        let tmp = tempdir().unwrap();
        let safety = SafetyChecker::load(None);

        clear_confirmations();
        confirm(&["y"]);
        let out = execute_tool_with_approval_inner(
            "ssh.inspect_host",
            &json!({"host": "prod-box", "check": "df"}),
            tmp.path(),
            "/bin/sh",
            &safety,
            ApprovalMode::Interactive,
            SSH_TOOL_TIMEOUT_SECS,
            Some(home.path()),
            Some(&scoped_path),
        );
        let prompt = crate::policy::test_confirm::last_prompt();
        clear_confirmations();
        assert!(out.ok, "ssh.inspect_host failed: {}", out.output);
        assert!(out.output.contains("ssh-benign-marker"));
        assert!(out.output.contains("[REDACTED]"));
        assert!(!out.output.contains("mySecretToken12345"));
        assert!(!out.output.contains("hunter2secret"));
        assert!(prompt
            .as_deref()
            .unwrap_or("")
            .contains("[ssh] Run `df -h` on `prod-box`?"));
        let args = fs::read_to_string(&args_file).unwrap();
        assert!(args.contains("StrictHostKeyChecking=yes"));
        assert!(args.contains("ClearAllForwardings=yes"));
        assert!(args.contains("prod-box\ndf -h"));
    }

    #[cfg(unix)]
    #[test]
    fn ssh_inspect_host_enforces_whole_command_timeout() {
        let (home, _bin, scoped_path) =
            ssh_env_fixture("Host prod-box\n", "#!/bin/sh\n/bin/sleep 30\n");
        let tmp = tempdir().unwrap();
        let safety = SafetyChecker::load(None);

        clear_confirmations();
        confirm(&["y"]);
        let out = execute_tool_with_approval_inner(
            "ssh.inspect_host",
            &json!({"host": "prod-box", "check": "uptime"}),
            tmp.path(),
            "/bin/sh",
            &safety,
            ApprovalMode::Interactive,
            1,
            Some(home.path()),
            Some(&scoped_path),
        );
        clear_confirmations();
        assert!(!out.ok);
        assert!(out.output.contains("timed out"), "{}", out.output);
    }

    #[test]
    fn enforces_command_timeout() {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", "sleep 5"]);
        let err = run_with_timeout(c, 1).unwrap_err();
        assert!(err.contains("timed out"));
    }

    #[cfg(unix)]
    #[test]
    fn resolves_creation_targets_and_rejects_symlink_components() {
        use std::os::unix::fs::symlink;

        let tmp = tempdir().unwrap();
        let outside = tempdir().unwrap();
        fs::write(outside.path().join("secret.txt"), "outside content").unwrap();
        symlink(outside.path(), tmp.path().join("escape")).unwrap();
        symlink(
            outside.path().join("secret.txt"),
            tmp.path().join("leaf.txt"),
        )
        .unwrap();
        symlink(
            outside.path().join("missing"),
            tmp.path().join("dangling"),
        )
        .unwrap();
        symlink(
            outside.path().join("secret.txt"),
            tmp.path().join("AGENTS.md"),
        )
        .unwrap();
        symlink(
            outside.path().join("secret.txt"),
            tmp.path().join("Cargo.toml"),
        )
        .unwrap();

        let root = tmp.path().canonicalize().unwrap();
        assert_eq!(
            resolve_within_workspace(tmp.path(), "v1..v2.txt").unwrap(),
            root.join("v1..v2.txt")
        );
        assert_eq!(
            resolve_within_workspace(tmp.path(), "sub/deep/new.txt").unwrap(),
            root.join("sub/deep/new.txt")
        );
        for bad in ["escape/new.txt", "leaf.txt", "dangling/new.txt", "../out.txt"] {
            assert!(
                resolve_within_workspace(tmp.path(), bad).is_err(),
                "{} must be rejected",
                bad
            );
        }

        let safety = SafetyChecker::load(None);
        for bad in ["escape/new.txt", "leaf.txt", "dangling/new.txt"] {
            let out = execute_tool(
                "fs.write_file",
                &json!({"path": bad, "content": "overwrite"}),
                tmp.path(),
                "/bin/sh",
                &safety,
            );
            assert!(!out.ok, "write to {} must be rejected", bad);
            assert!(!fs::read_to_string(outside.path().join("secret.txt"))
                .unwrap()
                .contains("overwrite"));
        }

        let ctx = build_cwd_context_with_docs(tmp.path(), true);
        assert!(!ctx.contains("outside content"));
        let mentioned = extract_mentioned_files_context(tmp.path(), "leaf.txt");
        assert!(!mentioned.contains("outside content"));
        let inspected = execute_tool("project.inspect", &json!({}), tmp.path(), "/bin/sh", &safety);
        assert!(!inspected.output.contains("outside content"));
    }

    #[test]
    fn grep_treats_leading_dash_pattern_as_literal() {
        let tmp = tempdir().unwrap();
        fs::write(
            tmp.path().join("sample.txt"),
            "flag: -n\noption: --version\n",
        )
        .unwrap();
        let safety = SafetyChecker::load(None);
        for pattern in ["-n", "--version"] {
            let out = execute_tool(
                "fs.grep",
                &json!({"pattern": pattern}),
                tmp.path(),
                "/bin/sh",
                &safety,
            );
            assert!(out.ok, "grep for {:?} failed: {}", pattern, out.output);
            assert!(
                out.output.contains(pattern),
                "expected literal {:?} in output: {}",
                pattern,
                out.output
            );
            assert!(
                !out.output.to_lowercase().contains("ripgrep"),
                "pattern {:?} was interpreted as an option: {}",
                pattern,
                out.output
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn write_file_rejects_symlinked_parent_and_accepts_dotted_name() {
        use std::os::unix::fs::symlink;

        let tmp = tempdir().unwrap();
        let outside = tempdir().unwrap();
        let outside_file = outside.path().join("secret.txt");
        fs::write(&outside_file, "original").unwrap();
        fs::create_dir_all(tmp.path().join("sub")).unwrap();
        symlink(outside.path(), tmp.path().join("escape")).unwrap();
        symlink(outside.path(), tmp.path().join("sub/parent")).unwrap();
        symlink(&outside_file, tmp.path().join("leaf.txt")).unwrap();

        let safety = SafetyChecker::load(None);
        for bad in ["escape/new.txt", "sub/parent/new.txt", "leaf.txt"] {
            let out = execute_tool(
                "fs.write_file",
                &json!({"path": bad, "content": "overwrite"}),
                tmp.path(),
                "/bin/sh",
                &safety,
            );
            assert!(!out.ok, "write to {} must be rejected", bad);
            assert_eq!(fs::read_to_string(&outside_file).unwrap(), "original");
            assert!(!outside.path().join("new.txt").exists());
        }

        let root = tmp.path().canonicalize().unwrap();
        assert_eq!(
            resolve_within_workspace(tmp.path(), "v1..v2.txt").unwrap(),
            root.join("v1..v2.txt")
        );
        confirm(&["y"]);
        let benign = execute_tool(
            "fs.write_file",
            &json!({"path": "v1..v2.txt", "content": "ok"}),
            tmp.path(),
            "/bin/sh",
            &safety,
        );
        clear_confirmations();
        assert!(
            !benign.output.contains("Symlink component")
                && !benign.output.contains("escapes workspace"),
            "benign dotted filename must resolve inside workspace: {}",
            benign.output
        );
        assert!(!outside.path().join("v1..v2.txt").exists());
    }

    #[test]
    fn strict_approval_mode_denies_all_state_changing_tools() {
        let ssh_home = tempdir().unwrap();
        fs::create_dir_all(ssh_home.path().join(".ssh")).unwrap();
        fs::write(ssh_home.path().join(".ssh/config"), "Host prod-box\n").unwrap();
        let tmp = tempdir().unwrap();
        fs::write(tmp.path().join("note.txt"), "before").unwrap();
        fs::write(tmp.path().join("Cargo.toml"), "[package]\n").unwrap();
        let safety = SafetyChecker::load(None);
        let cases = [
            (
                "run_command",
                json!({"command": "echo strict"}),
            ),
            (
                "fs.apply_patch",
                json!({"path": "note.txt", "search": "before", "replace": "after"}),
            ),
            (
                "fs.write_file",
                json!({"path": "new.txt", "content": "strict"}),
            ),
            ("test.run", json!({})),
            ("ssh.inspect_host", json!({"host": "prod-box"})),
        ];
        for (tool, args) in cases {
            confirm(&["y", "y"]);
            let out = execute_tool_with_approval_inner(
                tool,
                &args,
                tmp.path(),
                "/bin/sh",
                &safety,
                ApprovalMode::NonInteractiveStrict,
                SSH_TOOL_TIMEOUT_SECS,
                Some(ssh_home.path()),
                None,
            );
            clear_confirmations();
            assert!(!out.ok, "{} must be denied in strict mode", tool);
            assert!(
                !fs::read_to_string(tmp.path().join("note.txt"))
                    .unwrap()
                    .contains("after")
            );
            assert!(!tmp.path().join("new.txt").exists());
        }
    }

    #[test]
    fn interactive_tools_require_policy_confirmation() {
        let tmp = tempdir().unwrap();
        fs::write(tmp.path().join("note.txt"), "before").unwrap();
        let safety = SafetyChecker::load(None);

        confirm(&["n"]);
        let declined = execute_tool_with_approval(
            "fs.apply_patch",
            &json!({"path": "note.txt", "search": "before", "replace": "after"}),
            tmp.path(),
            "/bin/sh",
            &safety,
            ApprovalMode::Interactive,
        );
        clear_confirmations();
        assert!(!declined.ok);
        assert_eq!(fs::read_to_string(tmp.path().join("note.txt")).unwrap(), "before");

        confirm(&["y"]);
        let patched = execute_tool_with_approval(
            "fs.apply_patch",
            &json!({"path": "note.txt", "search": "before", "replace": "after"}),
            tmp.path(),
            "/bin/sh",
            &safety,
            ApprovalMode::Interactive,
        );
        clear_confirmations();
        assert!(patched.ok, "patch failed: {}", patched.output);
        assert_eq!(fs::read_to_string(tmp.path().join("note.txt")).unwrap(), "after");

        confirm(&["y"]);
        let ran = execute_tool_with_approval(
            "run_command",
            &json!({"command": "echo approved"}),
            tmp.path(),
            "/bin/sh",
            &safety,
            ApprovalMode::Interactive,
        );
        clear_confirmations();
        assert!(ran.ok, "run_command failed: {}", ran.output);
        assert!(ran.output.contains("approved"));
    }

    #[test]
    fn redacts_known_secret_patterns_in_tool_outputs() {
        let tmp = tempdir().unwrap();
        let safety = SafetyChecker::load(None);
        let secrets = [
            "sk-liveSecretValue1234567890",
            "Bearer mySecretToken12345",
            "password=hunter2secret",
            "https://alice:s3cr3t@example.com/api",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abc123def456",
        ];
        let fixture = format!("benign marker\n{}\n", secrets.join("\n"));
        fs::write(tmp.path().join("secrets.txt"), &fixture).unwrap();

        for secret in secrets {
            let out = execute_tool(
                "fs.read_file",
                &json!({"path": "secrets.txt"}),
                tmp.path(),
                "/bin/sh",
                &safety,
            );
            assert!(out.ok, "read failed: {}", out.output);
            assert!(out.output.contains("benign marker"));
            assert!(out.output.contains("[REDACTED]"));
            assert!(
                !out.output.contains(secret),
                "fs.read_file leaked {:?}: {}",
                secret,
                out.output
            );
        }

        let grep = execute_tool(
            "fs.grep",
            &json!({"pattern": "Bearer|password=hunter2secret|sk-liveSecretValue1234567890"}),
            tmp.path(),
            "/bin/sh",
            &safety,
        );
        assert!(grep.ok, "grep failed: {}", grep.output);
        assert!(grep.output.contains("[REDACTED]"));
        for secret in secrets {
            assert!(
                !grep.output.contains(secret),
                "fs.grep leaked {:?}: {}",
                secret,
                grep.output
            );
        }

        let cmd = format!("printf '%s\\n' '{}'", secrets.join(" "));
        confirm(&["y"]);
        let ran = execute_tool(
            "run_command",
            &json!({"command": cmd}),
            tmp.path(),
            "/bin/sh",
            &safety,
        );
        let prompt = crate::policy::test_confirm::last_prompt();
        clear_confirmations();
        assert!(ran.ok, "run_command failed: {}", ran.output);
        for secret in secrets {
            assert!(
                !ran.output.contains(secret),
                "run_command output leaked {:?}: {}",
                secret,
                ran.output
            );
            assert!(
                !prompt.as_deref().unwrap_or("").contains(secret),
                "confirmation prompt leaked {:?}: {:?}",
                secret,
                prompt
            );
        }
        assert!(prompt.as_deref().unwrap_or("").contains("[REDACTED]"));
    }

    #[test]
    fn redact_tool_output_bounds_and_redacts_errors() {
        let secret = "ghp_abcdefghijklmnopqrstuvwxyz0123456789ABCD";
        let long_error = format!("error: Bearer {}\n", secret).repeat(2000);
        let out = redact_tool_output(ToolOutput {
            ok: false,
            output: long_error,
        });
        assert!(!out.ok);
        assert!(!out.output.contains(secret));
        assert!(!out.output.contains("mySecretToken12345"));
        assert!(out.output.contains("[REDACTED]"));
        assert!(out.output.contains("[truncated]"));
        assert!(out.output.len() <= MAX_READ_BYTES + 32);

        let safety = SafetyChecker::load(None);
        let cmd = format!("echo Bearer {} && echo password=hunter2secret", secret);
        let prompt = tool_policy_request(
            "Bash",
            Some(&cmd),
            None,
            std::path::Path::new("."),
            &safety,
            ApprovalMode::Interactive,
            "[goal] Run `echo Bearer mySecretToken12345`?".into(),
        );
        let prompt = prompt.confirm_prompt.unwrap();
        assert!(prompt.contains("[REDACTED]"));
        assert!(!prompt.contains(secret));
        assert!(!prompt.contains("mySecretToken12345"));
    }

    #[test]
    fn drains_large_stdout_and_stderr_without_deadlock() {
        let script = r#"dd if=/dev/zero bs=1024 count=128 2>/dev/null | tr '\0' O & p1=$!;
dd if=/dev/zero bs=1024 count=128 2>/dev/null | tr '\0' E >&2 & p2=$!;
wait "$p1" && wait "$p2""#;
        let mut c = Command::new("/bin/sh");
        c.arg("-c").arg(script);
        let (ok, stdout, stderr) =
            run_with_timeout_split(c, 10).expect(">64 KiB on both pipes must drain");
        assert!(ok, "child writing >64 KiB per pipe must complete");
        // `drain_stream` keeps memory bounded by discarding excess bytes while
        // still draining each pipe to EOF.
        assert_eq!(stdout.len(), MAX_STREAM_BYTES);
        assert_eq!(stderr.len(), MAX_STREAM_BYTES);
        assert!(stdout.starts_with('O') && stdout.bytes().all(|b| b == b'O'));
        assert!(stderr.starts_with('E') && stderr.bytes().all(|b| b == b'E'));
    }

    #[test]
    fn run_command_bounds_large_output() {
        let tmp = tempdir().unwrap();
        let safety = SafetyChecker::load(None);
        confirm(&["y", "y"]);
        let out = execute_tool(
            "run_command",
            &json!({"command": r#"dd if=/dev/zero bs=1024 count=128 2>/dev/null | tr '\0' O"#}),
            tmp.path(),
            "/bin/sh",
            &safety,
        );
        clear_confirmations();
        assert!(out.ok, "run_command failed: {}", out.output);
        assert!(out.output.contains("[truncated]"));
        assert!(out.output.len() <= MAX_READ_BYTES + 32);
    }

    #[cfg(unix)]
    fn process_has_marker(pid: u32, marker: &str) -> bool {
        if unsafe { libc::kill(pid as libc::pid_t, 0) } != 0 {
            return false;
        }
        fs::read_to_string(format!("/proc/{}/cmdline", pid))
            .map(|cmdline| cmdline.contains(marker))
            .unwrap_or(false)
    }

    #[cfg(unix)]
    #[test]
    fn timeout_kills_grandchildren_in_process_group() {
        let tmp = tempdir().unwrap();
        let marker = "lens-pg-kill-marker-98765";
        let pid_file = tmp.path().join("grandchild.pid");
        let cmdline_file = tmp.path().join("grandchild.cmdline");
        let script = format!(
            r#"/bin/sh -c 'sleep 30; : {}' & p=$!; echo $p > {}; tr '\0' ' ' < /proc/$p/cmdline > {}; wait $p"#,
            marker,
            pid_file.display(),
            cmdline_file.display()
        );
        let mut c = Command::new("/bin/sh");
        c.arg("-c").arg(&script).current_dir(tmp.path());
        let err = run_with_timeout_split(c, 1).expect_err("timeout must fire");
        assert!(err.contains("timed out"), "unexpected error: {}", err);

        let recorded_cmdline = fs::read_to_string(&cmdline_file).unwrap_or_default();
        assert!(
            recorded_cmdline.contains(marker),
            "expected marker in grandchild cmdline, got: {:?}",
            recorded_cmdline
        );
        let pid: u32 = fs::read_to_string(&pid_file)
            .expect("grandchild pid file")
            .trim()
            .parse()
            .expect("numeric grandchild pid");
        for _ in 0..40 {
            if !process_has_marker(pid, marker) {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!(
            "grandchild pid {} with marker {:?} survived process-group kill",
            pid, marker
        );
    }
