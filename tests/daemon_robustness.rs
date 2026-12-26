//! End-to-end check that a second `lens daemon` process detects a live daemon
//! and exits non-zero without hijacking its socket or PID file.

use lens::daemon::{send_request, DaemonRequest};
use std::fs;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tempfile::tempdir;

#[test]
fn second_lens_daemon_exits_without_hijacking_live_socket() {
    let root = tempdir().unwrap();
    let home = root.path().join("home");
    let work = root.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    let sock = home.join("lens-rust.sock");
    let pid_path = home.join("lens-rust.pid");

    let log_path = root.path().join("first-daemon.log");
    let log = fs::File::create(&log_path).unwrap();
    let mut first = Command::new(env!("CARGO_BIN_EXE_lens"))
        .arg("daemon")
        .current_dir(&work)
        .env("LENS_HOME", &home)
        .stdout(Stdio::null())
        .stderr(Stdio::from(log))
        .spawn()
        .expect("spawn first lens daemon");

    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if sock.exists() && pid_path.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let first_pid = fs::read_to_string(&pid_path)
        .expect("first daemon wrote pid file")
        .trim()
        .to_string();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    assert!(
        rt.block_on(send_request(&sock, &DaemonRequest::Ping))
            .unwrap()
            .ok,
        "first daemon must be live before starting a second one"
    );

    let second = Command::new(env!("CARGO_BIN_EXE_lens"))
        .arg("daemon")
        .current_dir(&work)
        .env("LENS_HOME", &home)
        .output()
        .expect("run second lens daemon");
    assert!(
        !second.status.success(),
        "second daemon must exit non-zero; stderr: {}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert!(
        String::from_utf8_lossy(&second.stderr).contains("already"),
        "expected live-daemon diagnostic, got: {}",
        String::from_utf8_lossy(&second.stderr)
    );

    assert_eq!(fs::read_to_string(&pid_path).unwrap().trim(), first_pid);
    let ping = rt.block_on(send_request(&sock, &DaemonRequest::Ping)).unwrap();
    assert!(ping.ok, "original daemon must still respond");
    assert_eq!(ping.version.as_deref(), Some(env!("CARGO_PKG_VERSION")));

    let second_stderr = String::from_utf8_lossy(&second.stderr);
    assert!(
        !second_stderr.contains("Listening on"),
        "second daemon must not bind a second listener"
    );

    let _ = first.kill();
    let _ = first.wait();
}
