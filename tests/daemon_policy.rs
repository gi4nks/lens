//! Deterministic policy-gate integration tests for the Unix-socket daemon.
//!
//! Every test runs an isolated `lens daemon` subprocess with its own
//! `LENS_HOME`, `LENS_HARRIET_BIN`, workspace cwd, and a local mock SSE AI
//! server. No real LLM, Harriet CLI, or `~/.lens` state is touched.

use lens::daemon::{send_request, DaemonRequest};
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;
use tempfile::tempdir;

const HARRIET_PASS: &str = r#"printf '%s' '{"kind":"tool","decision":"pass","actions":[]}'"#;
const HARRIET_BLOCK: &str =
    r#"printf '%s' '{"kind":"tool","decision":"block","actions":[{"reason":"mock daemon deny"}]}'"#;
const HARRIET_INVALID: &str = "printf '%s' 'not json'";

/// Minimal OpenAI-compatible SSE server that emits one `run_command` goal
/// action followed by a `done` action, so goal execution reaches the policy
/// gate without contacting any external provider.
struct MockAi {
    addr: String,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl MockAi {
    fn start(tool_command: &str, summary: &str) -> Self {
        Self::start_with_reply(None, tool_command, summary)
    }

    /// Plain-text SSE reply for `Ask` requests (no goal action JSON).
    fn start_text(text: &str) -> Self {
        Self::start_with_reply(Some(text.to_string()), "", "")
    }

    fn start_with_reply(text_reply: Option<String>, tool_command: &str, summary: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock AI");
        listener.set_nonblocking(true).expect("set nonblocking");
        let addr = listener.local_addr().unwrap().to_string();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_srv = Arc::clone(&stop);
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_srv = Arc::clone(&calls);
        let command = tool_command.to_string();
        let done_summary = summary.to_string();
        let thread = std::thread::spawn(move || {
            while !stop_srv.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let call = calls_srv.fetch_add(1, Ordering::SeqCst);
                        let _ = serve_sse(
                            &mut stream,
                            call,
                            &command,
                            &done_summary,
                            text_reply.as_deref(),
                        );
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            addr,
            stop,
            thread: Some(thread),
        }
    }

    fn endpoint(&self) -> String {
        format!("http://{}", self.addr)
    }
}

impl Drop for MockAi {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(&self.addr);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn serve_sse(
    stream: &mut TcpStream,
    call: usize,
    tool_command: &str,
    done_summary: &str,
    text_reply: Option<&str>,
) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut headers = String::new();
    loop {
        if reader.read_line(&mut headers)? == 0
            || headers.ends_with("\r\n\r\n")
            || headers.ends_with("\n\n")
        {
            break;
        }
    }
    let content_length = headers
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;
            if key.eq_ignore_ascii_case("content-length") {
                value.trim().parse::<usize>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0);
    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body)?;
    }

    let content = if let Some(text) = text_reply {
        text.to_string()
    } else if call == 0 {
        json!({
            "action": "tool",
            "tool": "run_command",
            "args": {"command": tool_command},
            "thought": "deterministic policy test"
        })
        .to_string()
    } else {
        json!({"action": "done", "summary": done_summary}).to_string()
    };
    let sse = format!(
        "data: {}\n\ndata: [DONE]\n\n",
        json!({"choices": [{"delta": {"content": content}}]}),
    );
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
        sse.len(),
        sse
    )?;
    stream.flush()
}

struct DaemonHarness {
    _root: tempfile::TempDir,
    home: PathBuf,
    work: PathBuf,
    sock: PathBuf,
    harriet_bin: PathBuf,
    log_path: PathBuf,
    child: Child,
}

impl DaemonHarness {
    fn start(harriet_missing: bool) -> Self {
        let root = tempdir().expect("temp dir");
        let home = root.path().join("home");
        let work = root.path().join("work");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&work).unwrap();
        let harriet_bin = root.path().join("harriet-mock.sh");
        write_harriet(&harriet_bin, HARRIET_PASS);
        let harriet_env = if harriet_missing {
            root.path().join("harriet-does-not-exist.sh")
        } else {
            harriet_bin.clone()
        };
        let sock = home.join("lens-rust.sock");
        let log_path = root.path().join("daemon.log");
        let log = fs::File::create(&log_path).unwrap();
        let child = Command::new(env!("CARGO_BIN_EXE_lens"))
            .arg("daemon")
            .current_dir(&work)
            .env("LENS_HOME", &home)
            .env("LENS_HARRIET_BIN", &harriet_env)
            .stdout(Stdio::null())
            .stderr(Stdio::from(log))
            .spawn()
            .expect("spawn lens daemon");
        let mut ready = false;
        for _ in 0..100 {
            if sock.exists() {
                ready = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            ready,
            "daemon socket not created; log: {}",
            fs::read_to_string(&log_path).unwrap_or_default()
        );
        Self {
            _root: root,
            home,
            work,
            sock,
            harriet_bin,
            log_path,
            child,
        }
    }

    fn set_endpoint(&self, endpoint: &str) {
        fs::write(
            self.home.join("config.json"),
            json!({"endpoint": endpoint, "harrietEnabled": true}).to_string(),
        )
        .unwrap();
    }

    fn set_harriet(&self, body: &str) {
        write_harriet(&self.harriet_bin, body);
    }

    fn log(&self) -> String {
        fs::read_to_string(&self.log_path).unwrap_or_default()
    }

    fn latest_goal_record(&self) -> Value {
        let raw = fs::read_to_string(self.home.join("goals.json")).unwrap_or_else(|_| "[]".into());
        let records: Vec<Value> = serde_json::from_str(&raw).unwrap_or_default();
        records.into_iter().next().unwrap_or(Value::Null)
    }

    fn marker_exists(&self, name: &str) -> bool {
        self.work.join(name).exists()
    }
}

impl Drop for DaemonHarness {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn write_harriet(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/sh\n{}\n", body)).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[tokio::test]
async fn daemon_goal_interactive_rejected_without_execution_and_daemon_survives() {
    let daemon = DaemonHarness::start(false);
    let ai = MockAi::start("echo DAEMON_INTERACTIVE_MARKER > marker.txt", "done");
    daemon.set_endpoint(&ai.endpoint());

    let resp = send_request(
        &daemon.sock,
        &DaemonRequest::Goal {
            objective: "echo DAEMON_INTERACTIVE_MARKER > marker.txt".into(),
            cwd: None,
        },
    )
    .await
    .unwrap();
    assert!(
        !resp.ok,
        "interactive daemon goal must be rejected: {:?}",
        resp
    );
    assert!(
        resp.answer.is_none(),
        "no goal answer on rejection: {:?}",
        resp
    );
    assert!(
        resp.error
            .as_deref()
            .is_some_and(|e| { e.contains("no stdin") && e.contains("--non-interactive-policy") }),
        "expected explicit policy error with opt-in hint, got: {:?}",
        resp
    );
    assert!(
        daemon.log().contains("[policy-audit] daemon-goal-rejected"),
        "rejection must be audit logged: {}",
        daemon.log()
    );
    assert!(
        !daemon.marker_exists("marker.txt"),
        "interactive goal must never reach execution"
    );

    let ping = send_request(&daemon.sock, &DaemonRequest::Ping)
        .await
        .unwrap();
    assert!(ping.ok, "daemon must remain healthy after rejection");
}

#[tokio::test]
async fn daemon_goal_non_interactive_strict_enforces_pass_block_and_invalid_harriet() {
    let daemon = DaemonHarness::start(false);

    // Pass: strict profile allows the clean command through both gates.
    let ai_pass = MockAi::start("echo PASS > strict_marker.txt", "daemon pass complete");
    daemon.set_endpoint(&ai_pass.endpoint());
    let resp = send_request(
        &daemon.sock,
        &DaemonRequest::GoalNonInteractive {
            objective: "write strict marker".into(),
            cwd: None,
        },
    )
    .await
    .unwrap();
    assert!(resp.ok, "passing strict goal must succeed: {:?}", resp);
    assert_eq!(resp.answer.as_deref(), Some("daemon pass complete"));
    assert!(daemon.marker_exists("strict_marker.txt"));
    assert!(
        !daemon.log().contains("[policy-audit]"),
        "clean pass must not emit policy denial audit lines: {}",
        daemon.log()
    );
    fs::remove_file(daemon.work.join("strict_marker.txt")).unwrap();

    // Block: Harriet denial stops run_command and is audit logged.
    daemon.set_harriet(HARRIET_BLOCK);
    let ai_block = MockAi::start("echo BLOCK > strict_marker.txt", "daemon block complete");
    daemon.set_endpoint(&ai_block.endpoint());
    let _resp = send_request(
        &daemon.sock,
        &DaemonRequest::GoalNonInteractive {
            objective: "write blocked marker".into(),
            cwd: None,
        },
    )
    .await
    .unwrap();
    assert!(
        !daemon.marker_exists("strict_marker.txt"),
        "blocked tool call must not execute"
    );
    assert!(
        daemon.log().contains("[policy-audit] policy-block"),
        "block must be audit logged: {}",
        daemon.log()
    );
    assert!(
        daemon.log().contains("mock daemon deny"),
        "block reason must be redacted-logged: {}",
        daemon.log()
    );
    assert!(
        daemon.latest_goal_record()["transcript"]
            .as_str()
            .unwrap_or_default()
            .contains("Blocked by Harriet policy: mock daemon deny"),
        "goal transcript must record the policy denial: {:?}",
        daemon.latest_goal_record()
    );

    // Invalid JSON: fail closed with the unavailable + fallback audit trail.
    daemon.set_harriet(HARRIET_INVALID);
    let ai_invalid = MockAi::start(
        "echo INVALID > strict_marker.txt",
        "daemon invalid complete",
    );
    daemon.set_endpoint(&ai_invalid.endpoint());
    let resp = send_request(
        &daemon.sock,
        &DaemonRequest::GoalNonInteractive {
            objective: "write invalid-harriet marker".into(),
            cwd: None,
        },
    )
    .await
    .unwrap();
    assert!(
        !daemon.marker_exists("strict_marker.txt"),
        "invalid Harriet JSON must deny execution"
    );
    assert!(
        daemon.log().contains("[policy-audit] harriet-unavailable"),
        "invalid Harriet must be audit logged: {}",
        daemon.log()
    );
    assert!(
        daemon.latest_goal_record()["transcript"]
            .as_str()
            .unwrap_or_default()
            .contains("Harriet policy unavailable"),
        "goal transcript must record the fail-closed denial: {:?}",
        daemon.latest_goal_record()
    );
    assert!(
        !resp.ok,
        "fail-closed stop check must prevent completion with invalid Harriet: {:?}",
        resp
    );
    assert!(
        resp.error
            .as_deref()
            .is_some_and(|e| e.contains("model-turn cap")),
        "goal loop must report its terminal budget record: {:?}",
        resp
    );
    assert!(
        daemon.latest_goal_record()["transcript"]
            .as_str()
            .unwrap_or_default()
            .contains("System (Harriet verification):"),
        "stop verification must evaluate every done summary: {:?}",
        daemon.latest_goal_record()
    );
}

#[tokio::test]
async fn daemon_goal_non_interactive_strict_denies_when_harriet_binary_missing() {
    let daemon = DaemonHarness::start(true);
    let ai = MockAi::start(
        "echo MISSING > missing_marker.txt",
        "daemon missing complete",
    );
    daemon.set_endpoint(&ai.endpoint());

    let resp = send_request(
        &daemon.sock,
        &DaemonRequest::GoalNonInteractive {
            objective: "write missing-harriet marker".into(),
            cwd: None,
        },
    )
    .await
    .unwrap();
    assert!(
        !daemon.marker_exists("missing_marker.txt"),
        "missing Harriet must fail closed in strict mode: {:?}",
        resp
    );
    assert!(
        daemon.log().contains("[policy-audit] harriet-unavailable"),
        "missing binary must be audit logged: {}",
        daemon.log()
    );
    assert!(
        daemon.latest_goal_record()["transcript"]
            .as_str()
            .unwrap_or_default()
            .contains("Harriet policy unavailable"),
        "goal transcript must record the unavailable policy: {:?}",
        daemon.latest_goal_record()
    );
}

#[tokio::test]
async fn daemon_goal_non_interactive_strict_enforces_safety_checker_with_passing_harriet() {
    let daemon = DaemonHarness::start(false);
    let ai = MockAi::start(
        "echo SAFETY > safety_marker.txt && git push --force origin main",
        "daemon safety complete",
    );
    daemon.set_endpoint(&ai.endpoint());

    let resp = send_request(
        &daemon.sock,
        &DaemonRequest::GoalNonInteractive {
            objective: "write safety marker".into(),
            cwd: None,
        },
    )
    .await
    .unwrap();
    assert!(
        !daemon.marker_exists("safety_marker.txt"),
        "SafetyChecker must deny before any part of the command runs: {:?}",
        resp
    );
    assert!(
        daemon.log().contains("[policy-audit] policy-block"),
        "safety block must be audit logged: {}",
        daemon.log()
    );
    assert!(
        daemon.log().contains("safety tool=Bash"),
        "audit record must identify the local safety gate: {}",
        daemon.log()
    );
    assert!(
        daemon.latest_goal_record()["transcript"]
            .as_str()
            .unwrap_or_default()
            .contains("Blocked by safety check"),
        "goal transcript must record the SafetyChecker denial: {:?}",
        daemon.latest_goal_record()
    );
}

/// Read one raw response line from the daemon socket without `send_request`'s
/// client-side redaction, so assertions verify the server redacted on write.
async fn raw_rpc_line(sock: &Path, req: &DaemonRequest) -> (String, Value) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let mut stream = tokio::net::UnixStream::connect(sock).await.unwrap();
    let mut line = serde_json::to_string(req).unwrap();
    line.push('\n');
    stream.write_all(line.as_bytes()).await.unwrap();
    let mut buf = [0u8; 4096];
    let mut raw = Vec::new();
    loop {
        let n = tokio::time::timeout(Duration::from_secs(20), stream.read(&mut buf))
            .await
            .expect("raw daemon response timeout")
            .expect("raw daemon response read");
        assert!(n > 0, "daemon closed connection without a response");
        raw.extend_from_slice(&buf[..n]);
        if raw.contains(&b'\n') {
            break;
        }
    }
    let raw = String::from_utf8(raw).unwrap();
    let parsed: Value = serde_json::from_str(raw.trim()).unwrap();
    (raw, parsed)
}

#[tokio::test]
async fn daemon_redacts_ask_goal_and_non_interactive_fields_on_the_wire() {
    let daemon = DaemonHarness::start(false);
    let secrets = [
        "sk-abcdefghijklmnopqrstuvwxyz0123456789",
        "Bearer supersecretbearertoken123",
        "api_key=myapikeysecret123",
        "password=hunter2secret",
    ];
    let secret_summary = format!(
        "summary with {} {} {} {}",
        secrets[0], secrets[1], secrets[2], secrets[3]
    );
    let ask_ai = MockAi::start_text(&secret_summary);
    daemon.set_endpoint(&ask_ai.endpoint());

    // Ask success: provider answer with credentials must be redacted server-side.
    let (raw, resp) = raw_rpc_line(
        &daemon.sock,
        &DaemonRequest::Ask {
            prompt: "hello".into(),
            cwd: None,
        },
    )
    .await;
    assert_eq!(resp["ok"], true, "Ask must succeed: {}", raw);
    assert!(
        resp["answer"]
            .as_str()
            .unwrap_or_default()
            .contains("[REDACTED]"),
        "Ask answer must be redacted: {}",
        raw
    );
    for secret in secrets {
        assert!(
            !raw.contains(secret),
            "Ask answer leaked {} on the wire",
            secret
        );
    }
    drop(ask_ai);

    let ai = MockAi::start("echo OK > redaction_marker.txt", &secret_summary);
    daemon.set_endpoint(&ai.endpoint());

    // Ask / Goal / GoalNonInteractive cwd errors: secret-bearing cwd rejected and redacted.
    let secret_cwd = format!(
        "../outside {} {} {} {}",
        secrets[0], secrets[1], secrets[2], secrets[3]
    );
    for req in [
        DaemonRequest::Ask {
            prompt: "hello".into(),
            cwd: Some(secret_cwd.clone()),
        },
        DaemonRequest::Goal {
            objective: "echo hello".into(),
            cwd: Some(secret_cwd.clone()),
        },
        DaemonRequest::GoalNonInteractive {
            objective: "echo hello".into(),
            cwd: Some(secret_cwd),
        },
    ] {
        let (raw, resp) = raw_rpc_line(&daemon.sock, &req).await;
        assert_eq!(resp["ok"], false, "request must fail: {}", raw);
        assert!(resp["answer"].is_null(), "no answer on error: {}", raw);
        assert!(
            resp["error"]
                .as_str()
                .unwrap_or_default()
                .contains("[REDACTED]"),
            "error field must be redacted: {}",
            raw
        );
        for secret in secrets {
            assert!(
                !raw.contains(secret),
                "error response leaked {} on the wire: {}",
                secret,
                raw
            );
        }
    }

    // GoalNonInteractive completed summary: both `answer` and the raw wire line are redacted.
    let (raw, resp) = raw_rpc_line(
        &daemon.sock,
        &DaemonRequest::GoalNonInteractive {
            objective: "write redaction marker".into(),
            cwd: None,
        },
    )
    .await;
    assert_eq!(resp["ok"], true, "strict goal must succeed: {}", raw);
    assert!(
        resp["answer"]
            .as_str()
            .unwrap_or_default()
            .contains("[REDACTED]"),
        "goal summary answer must be redacted: {}",
        raw
    );
    for secret in secrets {
        assert!(
            !raw.contains(secret),
            "goal summary leaked {} on the wire: {}",
            secret,
            raw
        );
    }
    assert!(daemon.marker_exists("redaction_marker.txt"));

    // GoalNonInteractive error path (blocked Harriet) must not leak provider text either.
    daemon.set_harriet(HARRIET_BLOCK);
    let (raw, resp) = raw_rpc_line(
        &daemon.sock,
        &DaemonRequest::GoalNonInteractive {
            objective: "write blocked marker".into(),
            cwd: None,
        },
    )
    .await;
    assert_eq!(resp["ok"], false, "blocked goal must fail: {}", raw);
    assert!(
        resp["error"].is_string(),
        "structured goal error must be present: {}",
        raw
    );
    for secret in secrets {
        assert!(
            !raw.contains(secret),
            "goal error leaked {} on the wire: {}",
            secret,
            raw
        );
    }
}
