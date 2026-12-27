//! End-to-end check that a second `lens daemon` process detects a live daemon
//! and exits non-zero without hijacking its socket or PID file.

use lens::daemon::{
    cleanup_stale_daemon_files, daemon_meta_path, read_daemon_meta, send_request, socket_inode,
    DaemonMeta, DaemonRequest,
};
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
    let ping = rt
        .block_on(send_request(&sock, &DaemonRequest::Ping))
        .unwrap();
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

fn wait_for_daemon_state(home: &std::path::Path) {
    let sock = home.join("lens-rust.sock");
    let pid_path = sock.with_extension("pid");
    let meta_path = daemon_meta_path(&sock);
    let deadline = Instant::now() + Duration::from_secs(10);
    while !(sock.exists() && pid_path.exists() && meta_path.exists()) {
        assert!(
            Instant::now() < deadline,
            "daemon did not create socket/pid/meta files"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn assert_signal_shutdown(sig: libc::c_int) {
    let root = tempdir().unwrap();
    let home = root.path().join("home");
    let work = root.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    let sock = home.join("lens-rust.sock");
    let pid_path = sock.with_extension("pid");
    let meta_path = daemon_meta_path(&sock);

    let mut daemon = Command::new(env!("CARGO_BIN_EXE_lens"))
        .arg("daemon")
        .current_dir(&work)
        .env("LENS_HOME", &home)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn lens daemon");
    wait_for_daemon_state(&home);
    let pid = fs::read_to_string(&pid_path)
        .unwrap()
        .trim()
        .parse::<u32>()
        .unwrap();
    assert_eq!(pid, daemon.id());
    let meta = read_daemon_meta(&sock).expect("daemon metadata");
    assert_eq!(meta.pid, pid);
    assert_eq!(meta.socket_ino, socket_inode(&sock).unwrap());
    assert_ne!(meta.start_time, 0);

    assert_eq!(unsafe { libc::kill(pid as libc::pid_t, sig) }, 0);
    let status = daemon.wait().expect("wait for daemon shutdown");
    assert!(
        status.success(),
        "daemon must exit cleanly on signal {}: {:?}",
        sig,
        status
    );
    assert!(!sock.exists(), "socket must be unlinked");
    assert!(!pid_path.exists(), "pid file must be unlinked");
    assert!(!meta_path.exists(), "meta file must be unlinked");
}

#[test]
fn sigterm_cleans_daemon_state_and_meta() {
    assert_signal_shutdown(libc::SIGTERM);
}

#[test]
fn sigint_cleans_daemon_state_and_meta() {
    assert_signal_shutdown(libc::SIGINT);
}

#[test]
fn inode_mismatched_meta_does_not_hijack_live_daemon() {
    let root = tempdir().unwrap();
    let home = root.path().join("home");
    let work = root.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    let sock = home.join("lens-rust.sock");
    let pid_path = sock.with_extension("pid");
    let meta_path = daemon_meta_path(&sock);

    let mut first = Command::new(env!("CARGO_BIN_EXE_lens"))
        .arg("daemon")
        .current_dir(&work)
        .env("LENS_HOME", &home)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn first lens daemon");
    wait_for_daemon_state(&home);
    let first_pid = fs::read_to_string(&pid_path).unwrap().trim().to_string();
    let original = read_daemon_meta(&sock).expect("first daemon metadata");
    let mismatched = DaemonMeta {
        socket_ino: original.socket_ino + 1,
        ..original.clone()
    };
    fs::write(&meta_path, serde_json::to_string(&mismatched).unwrap()).unwrap();

    let second = Command::new(env!("CARGO_BIN_EXE_lens"))
        .arg("daemon")
        .current_dir(&work)
        .env("LENS_HOME", &home)
        .output()
        .expect("run second lens daemon");
    assert!(
        !second.status.success(),
        "second daemon must not take over a live listener"
    );
    assert_eq!(fs::read_to_string(&pid_path).unwrap().trim(), first_pid);
    assert_eq!(read_daemon_meta(&sock), Some(mismatched));

    let _ = first.kill();
    let _ = first.wait();
}

#[test]
fn mismatched_meta_binding_is_cleaned_without_signaling_live_daemon() {
    let root = tempdir().unwrap();
    let home = root.path().join("home");
    let work = root.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    let sock = home.join("lens-rust.sock");
    let pid_path = sock.with_extension("pid");
    let meta_path = daemon_meta_path(&sock);

    let mut first = Command::new(env!("CARGO_BIN_EXE_lens"))
        .arg("daemon")
        .current_dir(&work)
        .env("LENS_HOME", &home)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn first lens daemon");
    wait_for_daemon_state(&home);
    let first_pid: u32 = fs::read_to_string(&pid_path)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let original = read_daemon_meta(&sock).expect("first daemon metadata");
    fs::write(
        &meta_path,
        serde_json::to_string(&DaemonMeta {
            socket_ino: original.socket_ino + 1,
            ..original
        })
        .unwrap(),
    )
    .unwrap();

    // Mismatched inode invalidates the binding: stale files are removed, but
    // the live lens process is never signaled.
    assert_eq!(cleanup_stale_daemon_files(&sock), Some(first_pid));
    assert!(!sock.exists());
    assert!(!pid_path.exists());
    assert!(!meta_path.exists());
    assert_eq!(unsafe { libc::kill(first_pid as libc::pid_t, 0) }, 0);

    let _ = first.kill();
    let _ = first.wait();
}
