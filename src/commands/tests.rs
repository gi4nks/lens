    use super::*;
    use crate::config::LensConfig;
    use crate::db::LensDb;
    use crate::safety::SafetyChecker;
    use crate::tasks::TaskManager;
    use tempfile::TempDir;

    struct Fixture {
        dir: TempDir,
        db: LensDb,
        cfg: LensConfig,
        safety: SafetyChecker,
        tasks: TaskManager,
        rt: Runtime,
        session_log: Vec<String>,
        ai_turns: Vec<(String, String)>,
        last_ai_answer: Option<String>,
        env_vars: HashMap<String, String>,
    }

    fn confirm(answers: &[&str]) {
        crate::policy::set_test_confirmations(answers);
    }

    fn clear_confirmations() {
        crate::policy::clear_test_confirmations();
    }

    fn fixture() -> Fixture {
        crate::policy::clear_test_confirmations();
        let dir = TempDir::new().expect("temp dir");
        let db = LensDb::open(&dir.path().join("lens.db")).expect("open db");
        Fixture {
            dir,
            db,
            cfg: LensConfig::default(),
            safety: SafetyChecker::load_default(),
            tasks: TaskManager::default(),
            rt: Runtime::new().expect("tokio runtime"),
            session_log: Vec::new(),
            ai_turns: Vec::new(),
            last_ai_answer: None,
            env_vars: HashMap::new(),
        }
    }

    fn run(fx: &mut Fixture, line: &str) -> SlashOutcome {
        let mut ctx = AppContext {
            cwd: fx.dir.path(),
            home: fx.dir.path(),
            db: &fx.db,
            cfg: &mut fx.cfg,
            rt: &fx.rt,
            safety: &fx.safety,
            tasks: &mut fx.tasks,
            env_vars: &fx.env_vars,
            session_log: &mut fx.session_log,
            ai_turns: &mut fx.ai_turns,
            last_ai_answer: &mut fx.last_ai_answer,
        };
        handle_slash(&mut ctx, line)
    }

    fn run_with_confirmations(fx: &mut Fixture, line: &str, answers: &[&str]) -> SlashOutcome {
        confirm(answers);
        let outcome = run(fx, line);
        clear_confirmations();
        outcome
    }

    #[test]
    fn dispatch_routes_help_version_config_and_empty_history() {
        let mut fx = fixture();
        // /help
        let out = run(&mut fx, "/help");
        assert!(!out.quit);
        // /version
        let out = run(&mut fx, "/version");
        assert!(!out.quit);
        // /config (show)
        let out = run(&mut fx, "/config");
        assert!(!out.quit);
        assert_eq!(out.exit_code, None);
        // /history with an empty DB
        let out = run(&mut fx, "/history");
        assert!(!out.quit);
        assert_eq!(out.exit_code, None);
    }

    #[test]
    fn doctor_json_report_serializes_expected_structure() {
        let mut fx = fixture();
        fx.cfg.harriet_enabled = false;
        let report = build_doctor_report(&fx.cfg, fx.dir.path(), fx.dir.path(), &fx.rt);
        let value = serde_json::to_value(&report).expect("serialize report");
        // All six sections are present in the JSON payload.
        for section in ["config", "db", "llm", "harriet", "sapiens", "daemon"] {
            assert!(value.get(section).is_some(), "missing section {}", section);
        }
        // With a temp home: config missing, empty DB, harriet disabled, sapiens
        // unconfigured, daemon stopped.
        assert_eq!(value["config"], serde_json::json!("missing"));
        assert_eq!(
            value["db"],
            serde_json::json!({"db_ok": {"entries": 0, "success_rate": 0.0}})
        );
        assert_eq!(value["sapiens"], serde_json::json!("unconfigured"));
        assert_eq!(value["daemon"], serde_json::json!("stopped"));
        assert_eq!(value["harriet"], serde_json::json!("disabled"));
        // Default-config LLM endpoint is unreachable in tests: serialized with endpoint+error.
        assert!(value["llm"].get("unreachable").is_some());
    }

    #[test]
    fn doctor_json_report_parses_back_via_from_str() {
        let mut fx = fixture();
        fx.cfg.harriet_enabled = false;
        let report = build_doctor_report(&fx.cfg, fx.dir.path(), fx.dir.path(), &fx.rt);
        let text = serde_json::to_string(&report).expect("serialize report to string");
        // Round-trip: the emitted JSON carries all six keys and parses back
        // into an identical DoctorReport via serde_json::from_str.
        let parsed: DoctorReport = serde_json::from_str(&text).expect("parse report back");
        assert_eq!(parsed, report);
        let value: serde_json::Value = serde_json::from_str(&text).expect("parse to value");
        let keys = value.as_object().expect("report is a JSON object");
        for section in ["config", "db", "llm", "harriet", "sapiens", "daemon"] {
            assert!(keys.contains_key(section), "missing section {}", section);
        }
        assert_eq!(keys.len(), 6, "expected exactly six sections");
    }

    #[test]
    fn doctor_json_report_serializes_db_ok_shape() {
        let check = DoctorCheck::DbOk {
            entries: 7,
            success_rate: 71.4,
        };
        let value = serde_json::to_value(&check).expect("serialize");
        assert_eq!(
            value,
            serde_json::json!({"db_ok": {"entries": 7, "success_rate": 71.4}})
        );
    }

    #[test]
    fn doctor_default_path_is_backward_compatible() {
        // json=false keeps the legacy text path (must not panic or emit JSON).
        let mut fx = fixture();
        fx.cfg.harriet_enabled = false;
        run_lens_doctor(&fx.cfg, fx.dir.path(), fx.dir.path(), &fx.rt, false);
    }

    #[cfg(unix)]
    #[test]
    fn doctor_ping_paths_use_bounded_probe_timeout() {
        use tokio::io::AsyncReadExt;
        use tokio::net::UnixListener;

        let mut fx = fixture();
        fx.cfg.harriet_enabled = false;
        let sock = fx.dir.path().join("lens-rust.sock");
        fx.rt.block_on(async {
            let listener = UnixListener::bind(&sock).unwrap();
            tokio::spawn(async move {
                while let Ok((mut stream, _)) = listener.accept().await {
                    tokio::spawn(async move {
                        let mut buf = [0u8; 1024];
                        let _ = stream.read(&mut buf).await;
                        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                    });
                }
            });
        });

        let started = std::time::Instant::now();
        let report = build_doctor_report(&fx.cfg, fx.dir.path(), fx.dir.path(), &fx.rt);
        assert_eq!(report.daemon, DoctorCheck::StaleSocket);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "doctor JSON ping exceeded bounded probe budget: {:?}",
            started.elapsed()
        );

        let started = std::time::Instant::now();
        run_lens_doctor(&fx.cfg, fx.dir.path(), fx.dir.path(), &fx.rt, false);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "doctor text ping exceeded bounded probe budget: {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn unknown_command_is_graceful() {
        let mut fx = fixture();
        let out = run(&mut fx, "/definitely-not-a-command");
        assert!(!out.quit);
        assert_eq!(out.exit_code, None);
        assert_eq!(out.edited_line, None);
        // An empty line and a whitespace-only line must not panic either.
        let out = run(&mut fx, "");
        assert!(!out.quit);
        let out = run(&mut fx, "   \t  ");
        assert!(!out.quit);
    }

    #[test]
    fn allow_command_manages_auto_approve_list() {
        let mut fx = fixture();
        // List when empty.
        run(&mut fx, "/allow");
        run(&mut fx, "/allow list");
        // Add a safe command through the mandatory gate; it persists to the config file.
        let out = run_with_confirmations(&mut fx, "/allow add git status", &["y"; 8]);
        assert!(!out.quit);
        assert!(fx.cfg.is_auto_approved("git status"));
        // Multi-word and single-word entries.
        run_with_confirmations(&mut fx, "/allow add ls -la", &["y"; 8]);
        assert!(fx.cfg.is_auto_approved("ls -la"));
        // Reload from disk to prove persistence via save_config_to.
        let reloaded =
            crate::config::load_config_from(fx.dir.path());
        assert!(reloaded.is_auto_approved("git status"));
        assert!(reloaded.is_auto_approved("ls -la"));
        // Remove an entry.
        run(&mut fx, "/allow rm git status");
        assert!(!fx.cfg.is_auto_approved("git status"));
        assert!(fx.cfg.is_auto_approved("ls -la"));
        // Removing a missing entry is graceful.
        run(&mut fx, "/allow rm nonexistent cmd");
        // Clear wipes the rest.
        run(&mut fx, "/allow clear");
        assert!(fx.cfg.auto_approve_cmds.is_empty());
        let reloaded =
            crate::config::load_config_from(fx.dir.path());
        assert!(reloaded.auto_approve_cmds.is_empty());
        // Unknown subcommand and usage are graceful.
        run(&mut fx, "/allow bogus");
        run(&mut fx, "/allow add");
    }

    #[test]
    fn allow_add_refuses_unsafe_commands() {
        let mut fx = fixture();
        let unsafe_cmd = "rm -rf /";
        // SafetyChecker must flag it, and /allow add must refuse to persist it.
        assert!(fx.safety.check(unsafe_cmd).is_some(), "fixture expects safety rule");
        let out = run_with_confirmations(
            &mut fx,
            &format!("/allow add {}", unsafe_cmd),
            &["n"; 8],
        );
        assert!(!out.quit);
        assert!(!fx.cfg.is_auto_approved(unsafe_cmd));
        let reloaded =
            crate::config::load_config_from(fx.dir.path());
        assert!(!reloaded.is_auto_approved(unsafe_cmd));
    }

    #[test]
    fn argument_parsing_handles_spaces_and_flags() {
        let mut fx = fixture();
        // Multi-space arguments are collapsed by split_whitespace.
        let out = run(&mut fx, "/config    set    llm_model    test-model");
        assert!(!out.quit);
        assert_eq!(fx.cfg.model, "test-model");
        // Unknown key inside `set` is rejected gracefully (config unchanged).
        run(&mut fx, "/config set bogus_key value");
        assert_eq!(fx.cfg.model, "test-model");
        // /history tolerates flags, junk terms, and missing flag values.
        let out = run(&mut fx, "/history   --failed   foo   bar   --since");
        assert!(!out.quit);
        // Duration parsing used by --since.
        assert_eq!(parse_duration_secs("10"), Some(10));
        assert_eq!(parse_duration_secs("2h"), Some(7_200));
        assert_eq!(parse_duration_secs("1d"), Some(86_400));
        assert_eq!(parse_duration_secs("bogus"), None);
    }

    /// Minimal local SSE endpoint that captures the JSON request body.
    fn mock_ai_server() -> (
        String,
        std::sync::mpsc::Receiver<String>,
        std::thread::JoinHandle<()>,
    ) {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock AI server");
        let addr = listener.local_addr().expect("local addr");
        let (tx, rx) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                loop {
                    match stream.read(&mut tmp) {
                        Ok(0) => break,
                        Ok(n) => {
                            buf.extend_from_slice(&tmp[..n]);
                            let Some(head_end) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                            else {
                                continue;
                            };
                            let headers = String::from_utf8_lossy(&buf[..head_end]).to_string();
                            let len = headers
                                .lines()
                                .find_map(|line| {
                                    let (key, value) = line.split_once(':')?;
                                    key.eq_ignore_ascii_case("content-length")
                                        .then(|| value.trim().parse::<usize>().ok())
                                        .flatten()
                                })
                                .unwrap_or(0);
                            if buf.len() >= head_end + 4 + len {
                                let body = String::from_utf8_lossy(
                                    &buf[head_end + 4..head_end + 4 + len],
                                )
                                .to_string();
                                let _ = tx.send(body);
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                let response = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: [DONE]\r\n\r\n";
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        (format!("http://{}", addr), rx, handle)
    }

    #[test]
    fn fix_gate_redacts_captured_output_before_ai_prompt() {
        let mut fx = fixture();
        let secret = "sk-abcdefghijklmnopqrstuvwx";
        let marker = fx.dir.path().join("fix-marker");
        // Split the secret literal so the recorded command itself cannot leak it.
        let cmd = format!(
            "printf 'sk-%s' 'abcdefghijklmnopqrstuvwx'; printf ok > {}; exit 1",
            marker.display()
        );
        let cwd = fx.dir.path().display().to_string();
        fx.db.record_command(&cmd, &cwd, 1, 1).expect("record failure");

        fx.cfg.endpoint = Some("http://127.0.0.1:1/v1".into());
        let _ = run_with_confirmations(&mut fx, "/fix", &["n"; 8]);
        assert!(
            !marker.exists(),
            "declined /fix must not re-run the failed command"
        );

        let (endpoint, rx, server) = mock_ai_server();
        fx.cfg.endpoint = Some(endpoint);
        let _ = run_with_confirmations(&mut fx, "/fix", &["y"; 8]);
        assert!(marker.exists(), "approved /fix re-ran the command");
        let body = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("AI request body");
        assert!(
            !body.contains(secret),
            "captured secret leaked into AI prompt: {}",
            body
        );
        assert!(
            body.contains("[REDACTED]"),
            "expected redacted captured output in AI prompt"
        );
        server.join().expect("mock AI server thread");
    }

    #[test]
    fn app_context_state_mutations_and_clear_preserves_session_log() {
        let mut fx = fixture();
        fx.session_log.push("echo session-line".to_string());
        fx.ai_turns
            .push(("question".to_string(), "answer".to_string()));
        fx.last_ai_answer = Some("last answer".to_string());

        let out = run(&mut fx, "/config set llm_model ctx-model");
        assert!(!out.quit);
        assert_eq!(fx.cfg.model, "ctx-model");

        let out = run(&mut fx, "/theme nord");
        assert!(!out.quit);
        assert_eq!(fx.cfg.theme, "nord");

        let out = run(&mut fx, "/clear");
        assert!(!out.quit);
        assert!(fx.ai_turns.is_empty(), "/clear must clear ai_turns");
        assert_eq!(
            fx.session_log,
            vec!["echo session-line".to_string()],
            "/clear must preserve session_log"
        );
        assert_eq!(fx.last_ai_answer.as_deref(), Some("last answer"));
    }

    #[test]
    fn app_context_allow_add_honors_confirmation_answers() {
        let mut fx = fixture();
        let declined = run_with_confirmations(&mut fx, "/allow add git status", &["n"; 8]);
        assert!(!declined.quit);
        assert!(!fx.cfg.is_auto_approved("git status"));

        let approved = run_with_confirmations(&mut fx, "/allow add git status", &["y"; 8]);
        assert!(!approved.quit);
        assert!(fx.cfg.is_auto_approved("git status"));
        let reloaded = crate::config::load_config_from(fx.dir.path());
        assert!(reloaded.is_auto_approved("git status"));
    }

    #[test]
    fn app_context_export_history_quit_and_benign_rerun() {
        let mut fx = fixture();
        fx.session_log
            .push("echo exported-session-line".to_string());
        let export_path = fx.dir.path().join("session-export.md");
        let out = run(&mut fx, &format!("/export {}", export_path.display()));
        assert!(!out.quit);
        let content = fs::read_to_string(&export_path).expect("exported session log");
        assert!(content.contains("# Lens Session Export"));
        assert!(content.contains("echo exported-session-line"));

        let cwd = fx.dir.path().display().to_string();
        let id = fx
            .db
            .record_command("printf lens-rerun-ok", &cwd, 0, 1)
            .expect("record benign command");
        let out = run(&mut fx, "/history");
        assert!(!out.quit);
        assert_eq!(out.exit_code, None);

        let out = run_with_confirmations(&mut fx, &format!("/rerun {}", id), &["y"; 8]);
        assert!(!out.quit);
        assert_eq!(out.exit_code, Some(0), "benign /rerun must succeed");
        assert_eq!(
            fx.db.stats().expect("stats").total,
            2,
            "/rerun must record the executed command"
        );

        let out = run(&mut fx, "/q");
        assert!(out.quit);
    }

    #[test]
    fn context_handler_runs_representative_commands() {
        let mut fx = fixture();
        fx.session_log = vec!["echo hello".to_string()];
        fx.ai_turns = vec![("question".to_string(), "answer".to_string())];
        fx.last_ai_answer = Some("last answer".to_string());

        let out = run(&mut fx, "/config set llm_model test-model");
        assert!(!out.quit);
        assert_eq!(fx.cfg.model, "test-model");
        assert!(fs::read_to_string(fx.dir.path().join("config.json"))
            .unwrap_or_default()
            .contains("test-model"));

        let out = run(&mut fx, "/theme nord");
        assert!(!out.quit);
        assert_eq!(fx.cfg.theme, "nord");

        let out = run(&mut fx, "/clear");
        assert!(!out.quit);
        assert!(fx.ai_turns.is_empty());
        assert_eq!(fx.last_ai_answer.as_deref(), Some("last answer"));
        assert_eq!(fx.session_log, vec!["echo hello".to_string()]);

        let out = run(&mut fx, "/q");
        assert!(out.quit);
    }

    #[test]
    fn registry_dispatch_routes_aliases_and_presets() {
        use crate::registry::{find_slash_command, SlashHandler};
        let mut fx = fixture();
        for alias in ["/", "/help"] {
            assert_eq!(find_slash_command(alias).map(|c| c.handler), Some(SlashHandler::Help));
        }
        assert!(!run(&mut fx, "/").quit);
        assert!(!run(&mut fx, "/settings set llm_model alias-model").quit);
        assert_eq!(fx.cfg.model, "alias-model");
        for alias in ["/use", "/provider"] {
            assert_eq!(find_slash_command(alias).map(|c| c.handler), Some(SlashHandler::Provider));
            assert!(!run(&mut fx, &format!("{} http://127.0.0.1:1234/v1", alias)).quit);
            assert_eq!(fx.cfg.provider, "custom");
            assert_eq!(fx.cfg.endpoint.as_deref(), Some("http://127.0.0.1:1234/v1"));
        }
        for (name, preset) in [("/openrouter", "openrouter"), ("/ollama", "ollama"), ("/omlx", "omlx"), ("/opencode", "opencode")] {
            let cmd = find_slash_command(name).unwrap();
            assert_eq!(cmd.handler, SlashHandler::Preset);
            assert_eq!(cmd.preset, Some(preset));
            assert!(!run(&mut fx, &format!("{} http://127.0.0.1:9999 preset-key", name)).quit);
            assert_eq!(fx.cfg.provider, preset);
            assert_eq!(fx.cfg.endpoint.as_deref(), Some("http://127.0.0.1:9999"));
            assert_eq!(fx.cfg.api_keys.get(preset).map(String::as_str), Some("preset-key"));
        }
        assert_eq!(find_slash_command("/quit").map(|c| c.handler), Some(SlashHandler::Quit));
        assert!(run(&mut fx, "/quit").quit);
    }

    #[test]
    fn unknown_command_keeps_raw_token_in_legacy_message() {
        let mut fx = fixture();
        let before = fx.cfg.clone();
        assert!(!run(&mut fx, "/definitely-not-a-command").quit);
        assert_eq!(fx.cfg, before);
        assert!(include_str!("dispatch.rs").contains("Unknown command `{}`. Type /help for available commands."));
        assert!(crate::registry::find_slash_command("").is_none());
    }
