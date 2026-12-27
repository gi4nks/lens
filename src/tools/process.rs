use super::MAX_STREAM_BYTES;
use std::process::{Command, Stdio};
use std::time::Duration;
use tokio::io::AsyncReadExt;

/// Drains a child stream until EOF while keeping memory bounded. Excess bytes
/// are discarded (not left in the pipe) so a chatty child never blocks.
async fn drain_stream<R: tokio::io::AsyncRead + Unpin>(
    stream: Option<R>,
) -> Result<String, String> {
    let Some(mut stream) = stream else {
        return Ok(String::new());
    };
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match stream.read(&mut chunk).await {
            Ok(0) => return Ok(String::from_utf8_lossy(&buf).into_owned()),
            Ok(n) => {
                if buf.len() < MAX_STREAM_BYTES {
                    let take = n.min(MAX_STREAM_BYTES - buf.len());
                    buf.extend_from_slice(&chunk[..take]);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("Read error: {}", e)),
        }
    }
}

/// Signal the child's dedicated process group so grandchildren spawned by
/// `run_command` cannot survive a timeout.
#[cfg(unix)]
fn kill_process_group(pid: Option<u32>) {
    if let Some(pid) = pid {
        // SAFETY: the child was spawned with `process_group(0)`, so its pid is
        // the leader of a dedicated process group; a negative pid targets it.
        unsafe {
            libc::kill(-(pid as libc::pid_t), libc::SIGKILL);
        }
    }
}

#[cfg(not(unix))]
fn kill_process_group(_pid: Option<u32>) {}

/// Runs `cmd` under a wall-clock deadline, draining stdout and stderr
/// concurrently so neither pipe can fill and deadlock the child.
async fn run_command_async(
    cmd: Command,
    timeout_secs: u64,
) -> Result<(bool, String, String), String> {
    let mut tokio_cmd = tokio::process::Command::from(cmd);
    tokio_cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    tokio_cmd.process_group(0);
    let mut child = tokio_cmd
        .spawn()
        .map_err(|e| format!("Spawn error: {}", e))?;
    let pid = child.id();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);

    let completion = tokio::select! {
        result = async {
            tokio::join!(child.wait(), drain_stream(stdout), drain_stream(stderr))
        } => result,
        _ = tokio::time::sleep_until(deadline) => {
            kill_process_group(pid);
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(format!("Command timed out after {}s", timeout_secs));
        }
    };

    let (status, out, err) = completion;
    let status = status.map_err(|e| format!("Wait error: {}", e))?;
    Ok((status.success(), out?, err?))
}

pub(super) fn run_with_timeout_split(
    cmd: Command,
    timeout_secs: u64,
) -> Result<(bool, String, String), String> {
    match tokio::runtime::Handle::try_current() {
        Ok(handle) if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
            // Inside the multi-threaded async goal executor: hand the blocking
            // wait off without stalling one of its worker threads.
            tokio::task::block_in_place(|| handle.block_on(run_command_async(cmd, timeout_secs)))
        }
        Ok(_) => {
            // A current-thread runtime cannot use `block_in_place`; run the
            // async wait on a dedicated thread with a fresh current-thread runtime.
            std::thread::scope(|scope| {
                scope
                    .spawn(|| {
                        tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build()
                            .map_err(|e| format!("Runtime error: {}", e))?
                            .block_on(run_command_async(cmd, timeout_secs))
                    })
                    .join()
                    .unwrap_or_else(|_| Err("Subprocess runtime panicked".into()))
            })
        }
        Err(_) => tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("Runtime error: {}", e))?
            .block_on(run_command_async(cmd, timeout_secs)),
    }
}

/// Runs `cmd` synchronously under a wall-clock deadline with process-group kill
/// on timeout, returning `(success, combined_stdout_and_stderr)`.
pub(crate) fn run_with_timeout(cmd: Command, timeout_secs: u64) -> Result<(bool, String), String> {
    let (ok, out, err) = run_with_timeout_split(cmd, timeout_secs)?;
    Ok((ok, format!("{}{}", out, err)))
}
