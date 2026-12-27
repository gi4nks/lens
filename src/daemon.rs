use crate::ai::{stream_chat, CancellationToken, STREAM_TOTAL_TIMEOUT};
use crate::config::{lens_home_dir, LensConfig};
use crate::goal::{run_goal_async_with_approval, save_goal_record, GOAL_TOTAL_TIMEOUT};
use crate::policy::{audit_log, ApprovalMode};
use crate::safety::{redact_secrets, SafetyChecker};
use crate::tools::build_cwd_context;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::unix::OwnedReadHalf;
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{mpsc, watch, Semaphore};

const READ_CHUNK_BYTES: usize = 4096;
const MAX_REQUEST_LINE_BYTES: usize = 64 * 1024;
const MAX_RESPONSE_LINE_BYTES: usize = 1024 * 1024;
const MAX_INBOUND_LINES: usize = 8;
const MAX_CONCURRENT_CONNECTIONS: usize = 16;
/// Bounded connect/write/read budget for `lens doctor` daemon probes.
pub const PING_PROBE_TIMEOUT: Duration = Duration::from_millis(500);
const CLIENT_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const CLIENT_WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const CLIENT_READ_TIMEOUT: Duration = Duration::from_secs(660);
/// Outer bound for one daemon request, with margin above the goal budget.
const REQUEST_DEADLINE: Duration = Duration::from_secs(GOAL_TOTAL_TIMEOUT.as_secs() + 60);
/// Polling bounds while waiting for a stopped daemon to exit and close its listener (F-46).
const STOP_EXIT_POLL_INTERVAL: Duration = Duration::from_millis(25);
const STOP_EXIT_TIMEOUT: Duration = Duration::from_secs(5);
const STOP_PING_TIMEOUT: Duration = Duration::from_millis(200);

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum DaemonRequest {
    Ping,
    Ask {
        prompt: String,
        cwd: Option<String>,
    },
    /// Interactive goal request; rejected immediately because a daemon has no
    /// stdin for policy confirmation. Use `GoalNonInteractive` instead.
    Goal {
        objective: String,
        cwd: Option<String>,
    },
    /// Opt-in strict non-interactive goal profile: Harriet and `SafetyChecker`
    /// must both be available and clean; no stdin confirmation is attempted.
    GoalNonInteractive {
        objective: String,
        cwd: Option<String>,
    },
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DaemonResponse {
    pub ok: bool,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub answer: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

/// Redact credentials from every string field before a response crosses the
/// Unix socket or reaches caller stdout. `ok` is a structured status flag.
impl DaemonResponse {
    pub fn redacted(self) -> Self {
        Self {
            ok: self.ok,
            version: self.version.as_deref().map(redact_secrets),
            answer: self.answer.as_deref().map(redact_secrets),
            error: self.error.as_deref().map(redact_secrets),
        }
    }
}

fn error_response(error: String) -> DaemonResponse {
    DaemonResponse {
        ok: false,
        version: None,
        answer: None,
        error: Some(error),
    }
    .redacted()
}

/// Resolve a client-supplied `cwd` relative to the daemon's approved workspace
/// root (the canonicalized launch cwd). Rejects absolute paths, `..` traversal,
/// symlink components, non-directory components, and any canonical target
/// outside the approved root.
///
/// TOCTOU limitation: like `tools::resolve_within_workspace`, these checks
/// narrow but do not eliminate symlink-swap races between validation and use
/// because std FS APIs here do not expose `openat(O_NOFOLLOW)`.
fn resolve_daemon_cwd(root: &Path, requested: Option<&str>) -> Result<PathBuf, String> {
    let root_canon = root
        .canonicalize()
        .map_err(|e| format!("Invalid daemon workspace root: {}", e))?;
    let Some(req) = requested.filter(|s| !s.trim().is_empty()) else {
        return Ok(root_canon);
    };
    let rel = Path::new(req);
    if rel.is_absolute() {
        return Err(format!(
            "Daemon cwd must be relative to approved workspace: {}",
            req
        ));
    }

    let mut cursor = root_canon.clone();
    for comp in rel.components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(part) => {
                cursor.push(part);
                match fs::symlink_metadata(&cursor) {
                    Ok(meta) if meta.file_type().is_symlink() => {
                        return Err(format!(
                            "Symlink component not allowed in daemon cwd: {}",
                            req
                        ));
                    }
                    Ok(meta) if !meta.is_dir() => {
                        return Err(format!("Daemon cwd component is not a directory: {}", req));
                    }
                    Ok(_) => {
                        let canon = cursor
                            .canonicalize()
                            .map_err(|e| format!("Invalid daemon cwd ({}): {}", req, e))?;
                        if !canon.starts_with(&root_canon) {
                            return Err(format!("Daemon cwd escapes approved workspace: {}", req));
                        }
                        cursor = canon;
                    }
                    Err(e) => return Err(format!("Invalid daemon cwd ({}): {}", req, e)),
                }
            }
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("Daemon cwd escapes approved workspace: {}", req));
            }
        }
    }
    Ok(cursor)
}

fn line_too_large_error() -> String {
    format!(
        "Daemon request line exceeds {} bytes",
        MAX_REQUEST_LINE_BYTES
    )
}

/// Bounded chunked line reader for inbound requests. Sends structured errors
/// for oversized or invalid-UTF-8 lines and signals cancellation on EOF/read
/// error so in-flight requests never outlive the client connection.
async fn read_inbound_lines(
    mut reader: OwnedReadHalf,
    tx: mpsc::Sender<Result<String, String>>,
    cancel_tx: watch::Sender<bool>,
) {
    let mut chunk = [0u8; READ_CHUNK_BYTES];
    let mut line = Vec::new();
    let mut oversized = false;
    loop {
        match reader.read(&mut chunk).await {
            Ok(0) => {
                if oversized {
                    let _ = tx.send(Err(line_too_large_error())).await;
                }
                let _ = cancel_tx.send(true);
                break;
            }
            Ok(n) => {
                for &b in &chunk[..n] {
                    if b == b'\n' {
                        let msg = if oversized {
                            Err(line_too_large_error())
                        } else {
                            match String::from_utf8(std::mem::take(&mut line)) {
                                Ok(s) => Ok(s.trim_end_matches('\r').to_string()),
                                Err(_) => Err("Invalid UTF-8 in daemon request".to_string()),
                            }
                        };
                        line.clear();
                        oversized = false;
                        if tx.send(msg).await.is_err() {
                            let _ = cancel_tx.send(true);
                            return;
                        }
                    } else if oversized {
                        continue;
                    } else if line.len() < MAX_REQUEST_LINE_BYTES {
                        line.push(b);
                    } else {
                        oversized = true;
                        line.clear();
                    }
                }
            }
            Err(e) => {
                eprintln!("[lens-daemon] Read error: {}", e);
                let _ = cancel_tx.send(true);
                break;
            }
        }
    }
}

async fn write_response<W: AsyncWrite + Unpin>(writer: &mut W, resp: &DaemonResponse) -> bool {
    let mut payload = serde_json::to_string(resp)
        .unwrap_or_else(|_| r#"{"ok":false,"error":"serialization error"}"#.to_string());
    payload.push('\n');
    writer.write_all(payload.as_bytes()).await.is_ok()
}

/// File signature used to detect config changes without re-reading on every
/// request line (mtime plus length covers same-mtime rewrites).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ConfigFileStamp {
    modified: Option<SystemTime>,
    len: u64,
}

/// Loads `<home>/config.json` once and re-reads it only when its mtime or
/// length changes; missing or unparseable files use the daemon's startup
/// `LensConfig` instead of silently resetting to defaults. Interior mutability
/// lets one `Arc<ConfigCache>` be shared across concurrent client handlers.
struct ConfigCache {
    inner: Mutex<ConfigCacheInner>,
}

struct ConfigCacheInner {
    home: PathBuf,
    fallback: LensConfig,
    stamp: Option<ConfigFileStamp>,
    cached: Option<LensConfig>,
}

impl ConfigCache {
    fn new(home: PathBuf, fallback: LensConfig) -> Self {
        Self {
            inner: Mutex::new(ConfigCacheInner {
                home,
                fallback,
                stamp: None,
                cached: None,
            }),
        }
    }

    fn get(&self) -> LensConfig {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let path = inner.home.join("config.json");
        let stamp = fs::metadata(&path).ok().map(|meta| ConfigFileStamp {
            modified: meta.modified().ok(),
            len: meta.len(),
        });
        if stamp == inner.stamp {
            if let Some(cfg) = &inner.cached {
                return cfg.clone();
            }
        }
        let cfg = match fs::read_to_string(&path) {
            Ok(raw) => {
                serde_json::from_str::<LensConfig>(&raw).unwrap_or_else(|_| inner.fallback.clone())
            }
            Err(_) => inner.fallback.clone(),
        };
        inner.stamp = stamp;
        inner.cached = Some(cfg.clone());
        cfg
    }
}

async fn handle_client(stream: UnixStream, cfg_cache: Arc<ConfigCache>, workspace_root: PathBuf) {
    handle_client_with_deadline(stream, cfg_cache, workspace_root, REQUEST_DEADLINE).await;
}

async fn handle_client_with_deadline(
    stream: UnixStream,
    cfg_cache: Arc<ConfigCache>,
    workspace_root: PathBuf,
    request_deadline: Duration,
) {
    let (reader, mut writer) = stream.into_split();
    let (cancel_tx, conn_cancel) = CancellationToken::pair();
    let (line_tx, mut line_rx) = mpsc::channel::<Result<String, String>>(MAX_INBOUND_LINES);
    let reader_task = tokio::spawn(read_inbound_lines(reader, line_tx, cancel_tx.clone()));

    while let Some(item) = line_rx.recv().await {
        let line = match item {
            Ok(line) => line,
            Err(err) => {
                let _ = write_response(&mut writer, &error_response(err)).await;
                let _ = cancel_tx.send(true);
                break;
            }
        };
        let cfg = cfg_cache.get();
        let deadline = tokio::time::Instant::now() + request_deadline;
        let (req_tx, req_cancel) = CancellationToken::pair();
        let cancel_watch = {
            let conn = conn_cancel.clone();
            tokio::spawn(async move {
                tokio::select! {
                    _ = conn.cancelled() => {}
                    _ = tokio::time::sleep_until(deadline) => {}
                }
                let _ = req_tx.send(true);
            })
        };
        let resp = match serde_json::from_str::<DaemonRequest>(&line) {
            Ok(DaemonRequest::Ping) => DaemonResponse {
                ok: true,
                version: Some(env!("CARGO_PKG_VERSION").to_string()),
                answer: None,
                error: None,
            },
            Ok(DaemonRequest::Ask { prompt, cwd }) => {
                match resolve_daemon_cwd(&workspace_root, cwd.as_deref()) {
                    Ok(target_cwd) => {
                        let sys = crate::orchestration::build_assistant_system_prompt(
                            crate::orchestration::AssistantPromptRole::DaemonAsk,
                            std::env::consts::OS,
                            &build_cwd_context(&target_cwd),
                            "",
                            "",
                        );
                        match stream_chat(
                            &cfg,
                            &sys,
                            &prompt,
                            |_| {},
                            req_cancel.clone(),
                            STREAM_TOTAL_TIMEOUT,
                        )
                        .await
                        {
                            Ok(ans) => DaemonResponse {
                                ok: true,
                                version: None,
                                answer: Some(ans),
                                error: None,
                            },
                            Err(e) => error_response(e),
                        }
                    }
                    Err(e) => error_response(e),
                }
            }
            Ok(DaemonRequest::Goal { cwd, .. }) => {
                // Keep structured cwd validation first, then reject before any
                // AI or policy call: interactive confirmation over a daemon with
                // no stdin would fail closed on EOF after partial execution.
                match resolve_daemon_cwd(&workspace_root, cwd.as_deref()) {
                    Ok(_) => {
                        audit_log(
                            "daemon-goal-rejected",
                            "interactive Goal unsupported on daemon socket",
                        );
                        error_response(
                            "Interactive daemon goals are disabled: no stdin is available for policy approval. Opt in with `lens ask --daemon --goal --non-interactive-policy` (strict Harriet + SafetyChecker profile)."
                                .to_string(),
                        )
                    }
                    Err(e) => error_response(e),
                }
            }
            Ok(DaemonRequest::GoalNonInteractive { objective, cwd }) => {
                match resolve_daemon_cwd(&workspace_root, cwd.as_deref()) {
                    Ok(target_cwd) => {
                        let safety = SafetyChecker::load_default();
                        let rec = run_goal_async_with_approval(
                            &cfg,
                            &objective,
                            &target_cwd,
                            &safety,
                            ApprovalMode::NonInteractiveStrict,
                            Some(req_cancel.clone()),
                        )
                        .await;
                        save_goal_record(&lens_home_dir(), &rec);
                        let ok = rec.status == "completed";
                        DaemonResponse {
                            ok,
                            version: None,
                            answer: Some(rec.summary.clone()),
                            error: if ok { None } else { Some(rec.summary) },
                        }
                    }
                    Err(e) => error_response(e),
                }
            }
            Err(e) => error_response(format!("Invalid request: {}", e)),
        };
        cancel_watch.abort();
        if conn_cancel.is_cancelled() {
            break;
        }
        let resp = if tokio::time::Instant::now() >= deadline {
            error_response(format!(
                "Daemon request deadline ({}s) exceeded",
                request_deadline.as_secs()
            ))
        } else {
            resp
        };
        if !write_response(&mut writer, &resp.redacted()).await {
            let _ = cancel_tx.send(true);
            break;
        }
    }
    let _ = cancel_tx.send(true);
    reader_task.abort();
}

/// Remove stale daemon state before binding: if the recorded PID is dead or
/// no longer the lens daemon bound to this socket (PID/socket reuse), delete
/// the socket, PID, and meta files. Returns the stale PID when cleanup
/// happened; a live lens daemon with matching metadata is left untouched.
/// Existing bind semantics are unchanged afterwards.
pub fn cleanup_stale_daemon_files(sock_path: &Path) -> Option<u32> {
    let pid_path = sock_path.with_extension("pid");
    let pid = fs::read_to_string(&pid_path)
        .ok()?
        .trim()
        .parse::<u32>()
        .ok()?;
    #[cfg(unix)]
    let bound_to_socket = match read_daemon_meta(sock_path) {
        Some(meta) => daemon_meta_matches_observed(sock_path, pid, &meta),
        // Legacy PID-only state: preserve the pre-meta non-hijacking behavior.
        None => true,
    };
    #[cfg(not(unix))]
    let bound_to_socket = true;
    if bound_to_socket && pid_is_lens(pid) {
        return None;
    }
    let _ = fs::remove_file(&pid_path);
    #[cfg(unix)]
    let _ = fs::remove_file(daemon_meta_path(sock_path));
    let _ = fs::remove_file(sock_path);
    Some(pid)
}

/// Abort startup if a live daemon is already present: either the PID file
/// names a live lens process whose metadata matches this socket's inode and
/// start time, or an existing socket answers a Ping probe.
/// Neither socket nor PID files are touched on this path.
async fn detect_live_daemon(sock_path: &Path) -> Result<(), String> {
    let pid_path = sock_path.with_extension("pid");
    if let Ok(raw) = fs::read_to_string(&pid_path) {
        if let Ok(pid) = raw.trim().parse::<u32>() {
            #[cfg(unix)]
            let bound_to_socket = match read_daemon_meta(sock_path) {
                Some(meta) => daemon_meta_matches_observed(sock_path, pid, &meta),
                // No metadata: rely on the Ping probe below to detect a live listener.
                None => false,
            };
            #[cfg(not(unix))]
            let bound_to_socket = true;
            if bound_to_socket && pid_is_lens(pid) {
                return Err(format!("Lens daemon already running (pid {}).", pid));
            }
        }
    }
    if sock_path.exists()
        && matches!(
            send_request_with_timeout(sock_path, &DaemonRequest::Ping, PING_PROBE_TIMEOUT).await,
            Ok(DaemonResponse { ok: true, .. })
        )
    {
        return Err(format!(
            "Lens daemon already responding on {}.",
            sock_path.display()
        ));
    }
    Ok(())
}

pub async fn run_daemon(sock_path: &Path, cfg: LensConfig) -> Result<(), String> {
    let workspace_root = std::env::current_dir()
        .and_then(|cwd| cwd.canonicalize())
        .map_err(|e| format!("Failed to resolve daemon workspace root: {}", e))?;
    if let Some(parent) = sock_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create socket dir: {}", e))?;
    }
    detect_live_daemon(sock_path).await?;
    if let Some(stale_pid) = cleanup_stale_daemon_files(sock_path) {
        eprintln!(
            "[lens-daemon] Cleaned up stale daemon state (pid {} not running or not lens).",
            stale_pid
        );
    }
    if sock_path.exists() {
        let _ = fs::remove_file(sock_path);
    }
    use tokio::signal::unix::{signal, SignalKind};
    let mut sigterm = signal(SignalKind::terminate())
        .map_err(|e| format!("Failed to install SIGTERM handler: {}", e))?;
    let mut sigint = signal(SignalKind::interrupt())
        .map_err(|e| format!("Failed to install SIGINT handler: {}", e))?;
    let listener = UnixListener::bind(sock_path)
        .map_err(|e| format!("Failed to bind {}: {}", sock_path.display(), e))?;
    #[cfg(unix)]
    {
        let pid = std::process::id();
        let start_time = read_proc_stat(pid).map(|s| s.start_time).unwrap_or(0);
        let socket_ino = socket_inode(sock_path).unwrap_or(0);
        let meta = DaemonMeta {
            pid,
            start_time,
            socket_ino,
        };
        if let Err(e) = write_daemon_meta(sock_path, &meta) {
            drop(listener);
            let _ = fs::remove_file(sock_path);
            return Err(e);
        }
    }
    let pid_path = sock_path.with_extension("pid");
    if let Err(e) = fs::write(&pid_path, std::process::id().to_string()) {
        drop(listener);
        #[cfg(unix)]
        let _ = fs::remove_file(daemon_meta_path(sock_path));
        let _ = fs::remove_file(sock_path);
        return Err(format!(
            "Failed to write daemon PID file {}: {}",
            pid_path.display(),
            e
        ));
    }
    eprintln!("[lens-daemon] Listening on {}", sock_path.display());
    let semaphore = Arc::new(Semaphore::new(MAX_CONCURRENT_CONNECTIONS));
    let cfg_cache = Arc::new(ConfigCache::new(lens_home_dir(), cfg));

    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => match semaphore.clone().try_acquire_owned() {
                    Ok(permit) => {
                        let cache_clone = Arc::clone(&cfg_cache);
                        let root_clone = workspace_root.clone();
                        tokio::spawn(async move {
                            let _permit = permit;
                            handle_client(stream, cache_clone, root_clone).await;
                        });
                    }
                    Err(_) => {
                        tokio::spawn(async move {
                            let mut stream = stream;
                            let resp = error_response(
                                "Daemon connection limit reached; try again later".to_string(),
                            );
                            let _ = write_response(&mut stream, &resp).await;
                        });
                    }
                },
                Err(e) => {
                    eprintln!("[lens-daemon] Accept error: {}", e);
                }
            },
            _ = sigterm.recv() => break,
            _ = sigint.recv() => break,
        }
    }
    #[cfg(unix)]
    if !unlink_owned_daemon_files(sock_path) {
        eprintln!("[lens-daemon] Socket state not owned by this process; leaving files intact.");
    }
    Ok(())
}

pub async fn send_request(sock_path: &Path, req: &DaemonRequest) -> Result<DaemonResponse, String> {
    send_request_with_timeout(sock_path, req, CLIENT_READ_TIMEOUT).await
}

/// Send one line-delimited JSON RPC with an explicit response read timeout.
pub async fn send_request_with_timeout(
    sock_path: &Path,
    req: &DaemonRequest,
    read_timeout: Duration,
) -> Result<DaemonResponse, String> {
    let mut stream = tokio::time::timeout(CLIENT_CONNECT_TIMEOUT, UnixStream::connect(sock_path))
        .await
        .map_err(|_| format!("Connect timeout to {}", sock_path.display()))?
        .map_err(|e| format!("Failed to connect to {}: {}", sock_path.display(), e))?;
    let mut payload = serde_json::to_string(req).map_err(|e| e.to_string())?;
    payload.push('\n');
    tokio::time::timeout(CLIENT_WRITE_TIMEOUT, stream.write_all(payload.as_bytes()))
        .await
        .map_err(|_| "Daemon write timeout".to_string())?
        .map_err(|e| format!("Write error: {}", e))?;

    let resp_line = read_response_line(&mut stream, read_timeout).await?;
    serde_json::from_str::<DaemonResponse>(resp_line.trim())
        .map(DaemonResponse::redacted)
        .map_err(|e| format!("Invalid daemon response: {}", e))
}

/// Actionable diagnostic for a daemon socket that closes without replying
/// (stale socket file or crashed daemon).
fn stale_socket_response_error(cause: Option<&std::io::Error>) -> String {
    let detail = cause.map(|e| format!(" ({})", e)).unwrap_or_default();
    format!(
        "Daemon closed the connection without a response{}: stale socket or crashed daemon. \
         Run `lens daemon` to start it, or remove the stale daemon files \
         (~/.lens/lens-rust.sock, ~/.lens/lens-rust.pid, ~/.lens/lens-rust.meta).",
        detail
    )
}

/// Bounded chunked read for one daemon response line; never grows past
/// `MAX_RESPONSE_LINE_BYTES` and fails with a clear timeout error.
async fn read_response_line<R: AsyncRead + Unpin>(
    reader: &mut R,
    read_timeout: Duration,
) -> Result<String, String> {
    let mut chunk = [0u8; READ_CHUNK_BYTES];
    let mut line = Vec::new();
    loop {
        let n = tokio::time::timeout(read_timeout, reader.read(&mut chunk))
            .await
            .map_err(|_| "Daemon read timeout".to_string())?
            .map_err(|e| {
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::BrokenPipe
                ) {
                    stale_socket_response_error(Some(&e))
                } else {
                    format!("Read error: {}", e)
                }
            })?;
        if n == 0 {
            break;
        }
        for &b in &chunk[..n] {
            if b == b'\n' {
                return String::from_utf8(line)
                    .map_err(|e| format!("Invalid daemon response: {}", e));
            }
            if line.len() < MAX_RESPONSE_LINE_BYTES {
                line.push(b);
            } else {
                return Err("Daemon response line too large".to_string());
            }
        }
    }
    if line.is_empty() {
        return Err(stale_socket_response_error(None));
    }
    String::from_utf8(line).map_err(|e| format!("Invalid daemon response: {}", e))
}

/// Exact executable/comm names accepted as a lens daemon. Deliberately no
/// `lens-*` prefix: `/proc/<pid>/comm` is capped at 15 bytes and a prefix
/// matches unrelated executables on recycled PIDs (F-38).
const LENS_PROCESS_NAMES: [&str; 2] = ["lens", "lens-rust"];

/// Process identity fields from `/proc/<pid>/stat` (comm, state, start time)
/// plus the real UID from `/proc/<pid>/status`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcStat {
    pub comm: String,
    pub state: char,
    pub uid: u32,
    pub start_time: u64,
}

/// Persisted binding between the daemon PID, its `/proc/<pid>/stat` start
/// time, and the Unix socket inode (F-39).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaemonMeta {
    pub pid: u32,
    pub start_time: u64,
    pub socket_ino: u64,
}

/// Pure check that persisted `DaemonMeta` matches observed process/socket
/// identity. Zero fields never match (unknown/uninitialized state).
pub fn daemon_meta_matches(
    meta: &DaemonMeta,
    observed_pid: u32,
    observed_start_time: u64,
    observed_socket_ino: u64,
) -> bool {
    meta.pid != 0
        && meta.start_time != 0
        && meta.socket_ino != 0
        && meta.pid == observed_pid
        && meta.start_time == observed_start_time
        && meta.socket_ino == observed_socket_ino
}

#[cfg(unix)]
pub fn daemon_meta_path(sock_path: &Path) -> PathBuf {
    sock_path.with_extension("meta")
}

/// Read persisted daemon metadata next to `sock_path`, if valid JSON.
#[cfg(unix)]
pub fn read_daemon_meta(sock_path: &Path) -> Option<DaemonMeta> {
    serde_json::from_str(&fs::read_to_string(daemon_meta_path(sock_path)).ok()?).ok()
}

/// Persist daemon metadata next to `sock_path`.
#[cfg(unix)]
pub fn write_daemon_meta(sock_path: &Path, meta: &DaemonMeta) -> Result<(), String> {
    let path = daemon_meta_path(sock_path);
    let payload = serde_json::to_string(meta).map_err(|e| e.to_string())?;
    fs::write(&path, payload).map_err(|e| format!("Failed to write {}: {}", path.display(), e))
}

/// Inode number of a Unix socket, used to bind PID metadata to the listener.
#[cfg(unix)]
pub fn socket_inode(path: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(path).ok().map(|m| m.ino())
}

/// Verify `meta` against the observed `/proc/<pid>/stat` start time and the
/// current socket inode. Uses `daemon_meta_matches` so incomplete metadata
/// never grants ownership.
#[cfg(unix)]
fn daemon_meta_matches_observed(sock_path: &Path, pid: u32, meta: &DaemonMeta) -> bool {
    match (read_proc_stat(pid), socket_inode(sock_path)) {
        (Some(stat), Some(ino)) => daemon_meta_matches(meta, pid, stat.start_time, ino),
        _ => false,
    }
}

/// Unlink socket, PID, and meta files only when the persisted metadata still
/// binds them to this process's PID, start time, and socket inode (F-39/F-41).
/// Returns true when ownership was verified and the files were removed.
#[cfg(unix)]
fn unlink_owned_daemon_files(sock_path: &Path) -> bool {
    let owned = read_daemon_meta(sock_path)
        .is_some_and(|meta| daemon_meta_matches_observed(sock_path, std::process::id(), &meta));
    if !owned {
        return false;
    }
    let _ = fs::remove_file(sock_path.with_extension("pid"));
    let _ = fs::remove_file(daemon_meta_path(sock_path));
    let _ = fs::remove_file(sock_path);
    true
}

/// Signal-0 probe returning raw `errno` (`0` on success). Callers use
/// `pid_alive_from_probe` so `EPERM` (live process owned by another UID) is
/// never misclassified as dead (F-37).
pub fn kill_probe(pid: u32) -> i32 {
    if pid == 0 {
        return libc::ESRCH;
    }
    unsafe {
        if libc::kill(pid as libc::pid_t, 0) == 0 {
            0
        } else {
            std::io::Error::last_os_error()
                .raw_os_error()
                .unwrap_or(libc::ESRCH)
        }
    }
}

/// Pure interpretation of `kill_probe`'s errno: `0` and `EPERM` mean alive;
/// `ESRCH` means dead. Other errors fail closed (treated as alive) so live
/// daemon state is never deleted on an unexpected probe failure.
pub fn pid_alive_from_probe(errno: i32) -> bool {
    errno != libc::ESRCH
}

/// Probe whether a process with the given PID still exists, treating `EPERM`
/// (foreign UID) as alive rather than dead.
pub fn pid_alive(pid: u32) -> bool {
    pid_alive_from_probe(kill_probe(pid))
}

/// Parse `/proc/<pid>/stat` contents with the real UID obtained separately
/// from `/proc/<pid>/status` (Linux does not include UID in `stat`).
/// `comm` is the substring between the first `(` and the last `)` so spaces
/// and parentheses are handled; field 22 (`starttime`) is index 19 of the
/// whitespace tokens following `)`.
pub fn parse_proc_stat(raw: &str, uid: u32) -> Option<ProcStat> {
    let open = raw.find('(')?;
    let close = raw.rfind(')')?;
    if close <= open + 1 {
        return None;
    }
    let comm = raw[open + 1..close].to_string();
    let rest = raw[close + 1..].split_whitespace().collect::<Vec<_>>();
    let state = rest.first()?.chars().next()?;
    let start_time = rest.get(19)?.parse::<u64>().ok()?;
    if start_time == 0 {
        return None;
    }
    Some(ProcStat {
        comm,
        state,
        uid,
        start_time,
    })
}

/// Parse the real UID (`Uid:` first field) from `/proc/<pid>/status`.
pub fn parse_proc_status_uid(raw: &str) -> Option<u32> {
    let line = raw.lines().find(|l| l.starts_with("Uid:"))?;
    line.split_whitespace().nth(1)?.parse::<u32>().ok()
}

/// Read `/proc/<pid>/stat` and `/proc/<pid>/status` into `ProcStat`.
/// No `ps` fallback: identity must come from `/proc` or fail closed.
pub fn read_proc_stat(pid: u32) -> Option<ProcStat> {
    let stat_raw = fs::read_to_string(format!("/proc/{}/stat", pid)).ok()?;
    let status_raw = fs::read_to_string(format!("/proc/{}/status", pid)).ok()?;
    let uid = parse_proc_status_uid(&status_raw)?;
    parse_proc_stat(&stat_raw, uid)
}

/// Pure identity predicate over `/proc` evidence: exact comm and executable
/// basename (`lens`/`lens-rust`), live state, non-zero start time, and UID
/// consistency between the process and its `/proc/<pid>/exe` link owner.
/// Rejects the broad `lens-*` prefix, zombies, and unverifiable UIDs.
pub fn proc_identity_is_lens(stat: &ProcStat, exe: Option<&Path>, exe_uid: Option<u32>) -> bool {
    if !LENS_PROCESS_NAMES.contains(&stat.comm.as_str())
        || stat.start_time == 0
        || matches!(stat.state, 'Z' | 'X' | 'x')
    {
        return false;
    }
    let Some(exe) = exe else { return false };
    let name = exe.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if !LENS_PROCESS_NAMES.contains(&name) {
        return false;
    }
    exe_uid == Some(stat.uid)
}

/// Verify a PID is alive *and* belongs to a lens process, guarding against
/// PID reuse terminating an unrelated process. Requires exact `/proc/<pid>/exe`
/// and comm, matching UID, and a valid start time; unverifiable identity is
/// treated as not-lens so we never signal blindly.
pub fn pid_is_lens(pid: u32) -> bool {
    if !pid_alive(pid) {
        return false;
    }
    let Some(stat) = read_proc_stat(pid) else {
        return false;
    };
    let exe_path = format!("/proc/{}/exe", pid);
    let exe = fs::read_link(&exe_path).ok();
    use std::os::unix::fs::MetadataExt;
    let exe_uid = fs::symlink_metadata(&exe_path).ok().map(|m| m.uid());
    proc_identity_is_lens(&stat, exe.as_deref(), exe_uid)
}

/// Send SIGTERM, returning the raw `errno` on failure (F-47).
fn signal_terminate(pid: u32) -> Result<(), i32> {
    unsafe {
        if libc::kill(pid as libc::pid_t, libc::SIGTERM) == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error()
                .raw_os_error()
                .unwrap_or(libc::ESRCH))
        }
    }
}

/// Whether the recorded daemon process is still running; a zombie has already
/// exited and only awaits reaping by its parent.
fn pid_running(pid: u32) -> bool {
    match read_proc_stat(pid) {
        Some(stat) if matches!(stat.state, 'Z' | 'X' | 'x') => false,
        _ => pid_alive(pid),
    }
}

/// Synchronous Ping probe used only while waiting for a daemon listener to
/// close; returns false on connect/write/read errors or a non-OK response.
fn listener_responding_sync(sock_path: &Path) -> bool {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    let Ok(mut stream) = UnixStream::connect(sock_path) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(STOP_PING_TIMEOUT));
    let _ = stream.set_write_timeout(Some(STOP_PING_TIMEOUT));
    let Ok(payload) = serde_json::to_string(&DaemonRequest::Ping) else {
        return false;
    };
    if stream
        .write_all(format!("{}\n", payload).as_bytes())
        .is_err()
    {
        return false;
    }
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return false;
    }
    serde_json::from_str::<DaemonResponse>(line.trim())
        .map(|resp| resp.ok)
        .unwrap_or(false)
}

/// Remove socket, PID, and meta state for a daemon that is confirmed stopped.
fn cleanup_stopped_daemon_files(sock_path: &Path) {
    let _ = fs::remove_file(sock_path.with_extension("pid"));
    #[cfg(unix)]
    let _ = fs::remove_file(daemon_meta_path(sock_path));
    let _ = fs::remove_file(sock_path);
}

/// Wait until both the daemon process and its listener have stopped (F-46),
/// never unlinking files while the daemon is still alive or serving.
fn wait_for_daemon_exit<A>(
    sock_path: &Path,
    pid: u32,
    meta: Option<&DaemonMeta>,
    is_running: A,
    timeout: Duration,
) -> Result<(), String>
where
    A: Fn(u32) -> bool,
{
    let process_exited = |pid: u32| -> bool {
        if !is_running(pid) {
            return true;
        }
        // A different start time means the original daemon is gone and the PID
        // has been reused; do not wait for an unrelated process.
        match meta.and_then(|_| read_proc_stat(pid)) {
            Some(stat) => meta.is_some_and(|m| stat.start_time != m.start_time),
            None => false,
        }
    };
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if process_exited(pid) && !listener_responding_sync(sock_path) {
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            return Err(format!(
                "Lens daemon (pid {}) did not exit within {}s; refusing to remove socket/PID/meta files.",
                pid,
                timeout.as_secs()
            ));
        }
        std::thread::sleep(STOP_EXIT_POLL_INTERVAL);
    }
}

/// Core stop protocol with injectable process checks and SIGTERM sender so
/// kill failures and exit waits are deterministically testable (F-46/F-47).
fn stop_daemon_with_checks<I, K, A>(
    sock_path: &Path,
    is_lens_pid: I,
    send_sigterm: K,
    is_running: A,
    exit_timeout: Duration,
) -> Result<String, String>
where
    I: Fn(u32) -> bool,
    K: Fn(u32) -> Result<(), i32>,
    A: Fn(u32) -> bool,
{
    let pid_path = sock_path.with_extension("pid");
    let pid_raw = fs::read_to_string(&pid_path)
        .map_err(|_| "No running lens daemon PID file found.".to_string())?;
    let pid = pid_raw.trim();
    if pid.is_empty() || !pid.chars().all(|c| c.is_ascii_digit()) {
        let _ = fs::remove_file(&pid_path);
        return Err("Invalid daemon PID file.".to_string());
    }
    let pid_u32: u32 = pid
        .parse()
        .map_err(|_| format!("Daemon PID '{}' out of range.", pid))?;

    #[cfg(unix)]
    let meta = read_daemon_meta(sock_path);
    #[cfg(not(unix))]
    let meta: Option<DaemonMeta> = None;

    if !pid_alive(pid_u32) {
        cleanup_stopped_daemon_files(sock_path);
        return Ok(format!(
            "Cleaned up stale daemon state (pid {} no longer running).",
            pid
        ));
    }
    if !is_lens_pid(pid_u32) {
        let _ = fs::remove_file(&pid_path);
        return Err(format!(
            "Daemon PID {} is alive but not a lens process (likely PID reuse); \nrefusing to signal it. Stale PID file {} removed — remove the socket manually if still present.",
            pid,
            sock_path.display()
        ));
    }
    #[cfg(unix)]
    let bound_to_socket = meta
        .as_ref()
        .is_some_and(|m| daemon_meta_matches_observed(sock_path, pid_u32, m));
    #[cfg(not(unix))]
    let bound_to_socket = true;
    if !bound_to_socket {
        return Err(format!(
            "Daemon PID {} failed metadata/socket identity verification for {}; refusing to signal it.",
            pid,
            sock_path.display()
        ));
    }

    if let Err(errno) = send_sigterm(pid_u32) {
        return Err(format!(
            "Failed to send SIGTERM to lens daemon (pid {}): {} (errno {}); daemon files left intact.",
            pid,
            std::io::Error::from_raw_os_error(errno),
            errno
        ));
    }

    wait_for_daemon_exit(sock_path, pid_u32, meta.as_ref(), is_running, exit_timeout)?;
    cleanup_stopped_daemon_files(sock_path);
    Ok(format!("Stopped lens daemon (pid {}).", pid))
}

/// Stop the daemon only after full process identity and socket metadata
/// verification, then wait for exit and listener shutdown before unlinking.
pub fn stop_daemon(sock_path: &Path) -> Result<String, String> {
    stop_daemon_with_checks(
        sock_path,
        pid_is_lens,
        signal_terminate,
        pid_running,
        STOP_EXIT_TIMEOUT,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use tempfile::tempdir;

    #[tokio::test]
    async fn daemon_serves_ping_over_unix_socket() {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens.sock");
        let sock_srv = sock.clone();
        let cfg = LensConfig::default();

        let srv = tokio::spawn(async move {
            let _ = run_daemon(&sock_srv, cfg).await;
        });

        for _ in 0..20 {
            if sock.exists() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }

        let resp = send_request(&sock, &DaemonRequest::Ping).await.unwrap();
        assert!(resp.ok);
        assert_eq!(resp.version.as_deref(), Some(env!("CARGO_PKG_VERSION")));
        srv.abort();
    }

    #[cfg(unix)]
    #[test]
    fn resolve_daemon_cwd_enforces_approved_workspace() {
        use std::os::unix::fs::symlink;

        let root_tmp = tempdir().unwrap();
        let outside = tempdir().unwrap();
        fs::create_dir_all(root_tmp.path().join("sub/deep")).unwrap();
        fs::write(root_tmp.path().join("file.txt"), "benign").unwrap();
        symlink(outside.path(), root_tmp.path().join("escape")).unwrap();
        symlink(
            outside.path().join("missing"),
            root_tmp.path().join("dangling"),
        )
        .unwrap();
        let root = root_tmp.path().canonicalize().unwrap();

        assert_eq!(resolve_daemon_cwd(&root, None).unwrap(), root);
        assert_eq!(resolve_daemon_cwd(&root, Some(".")).unwrap(), root);
        assert_eq!(
            resolve_daemon_cwd(&root, Some("./sub/deep")).unwrap(),
            root.join("sub/deep")
        );

        for bad in [
            Some("../outside"),
            Some("sub/../../outside"),
            Some("escape"),
            Some("escape/sub"),
            Some("dangling"),
            Some("file.txt"),
            Some("sub/missing"),
            Some(outside.path().to_str().unwrap()),
            Some(root.to_str().unwrap()),
        ] {
            assert!(
                resolve_daemon_cwd(&root, bad).is_err(),
                "cwd {:?} must be rejected",
                bad
            );
        }
    }

    #[tokio::test]
    async fn daemon_rejects_ask_and_goal_outside_approved_workspace() {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens.sock");
        let sock_srv = sock.clone();
        let cfg = LensConfig::default();

        let srv = tokio::spawn(async move {
            let _ = run_daemon(&sock_srv, cfg).await;
        });

        for _ in 0..20 {
            if sock.exists() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }

        for req in [
            DaemonRequest::Ask {
                prompt: "hello".into(),
                cwd: Some("../outside".into()),
            },
            DaemonRequest::Goal {
                objective: "echo hello".into(),
                cwd: Some("/etc".into()),
            },
        ] {
            let resp = send_request(&sock, &req).await.unwrap();
            assert!(!resp.ok, "request must be rejected: {:?}", req);
            assert!(
                resp.error
                    .as_deref()
                    .is_some_and(|e| e.contains("approved workspace")),
                "expected structured workspace error, got: {:?}",
                resp
            );
            assert!(resp.answer.is_none());
        }
        srv.abort();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn daemon_rpc_validates_approved_workspace_cwd() {
        use std::os::unix::fs::symlink;

        let root_tmp = tempdir().unwrap();
        let outside = tempdir().unwrap();
        let sock = root_tmp.path().join("lens.sock");
        symlink(outside.path(), root_tmp.path().join("escape")).unwrap();
        fs::create_dir_all(root_tmp.path().join("sub")).unwrap();
        let root = root_tmp.path().canonicalize().unwrap();

        assert_eq!(resolve_daemon_cwd(&root, None).unwrap(), root);
        assert_eq!(
            resolve_daemon_cwd(&root, Some("./sub")).unwrap(),
            root.join("sub")
        );

        let listener = UnixListener::bind(&sock).unwrap();
        let srv_root = root.clone();
        let srv = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let root = srv_root.clone();
                let cfg = LensConfig::default();
                let cache = Arc::new(ConfigCache::new(root.clone(), cfg));
                tokio::spawn(async move { handle_client(stream, cache, root).await });
            }
        });

        assert!(send_request(&sock, &DaemonRequest::Ping).await.unwrap().ok);

        let outside_abs = outside.path().to_str().unwrap().to_string();
        for req in [
            DaemonRequest::Ask {
                prompt: "hello".into(),
                cwd: Some("../outside".into()),
            },
            DaemonRequest::Ask {
                prompt: "hello".into(),
                cwd: Some(outside_abs.clone()),
            },
            DaemonRequest::Ask {
                prompt: "hello".into(),
                cwd: Some("escape".into()),
            },
            DaemonRequest::Goal {
                objective: "echo hello".into(),
                cwd: Some("../outside".into()),
            },
            DaemonRequest::Goal {
                objective: "echo hello".into(),
                cwd: Some(outside_abs),
            },
            DaemonRequest::Goal {
                objective: "echo hello".into(),
                cwd: Some("escape/sub".into()),
            },
            DaemonRequest::GoalNonInteractive {
                objective: "echo hello".into(),
                cwd: Some("../outside".into()),
            },
            DaemonRequest::GoalNonInteractive {
                objective: "echo hello".into(),
                cwd: Some("escape/sub".into()),
            },
        ] {
            let resp = send_request(&sock, &req).await.unwrap();
            assert!(!resp.ok, "request must be rejected: {:?}", req);
            assert!(
                resp.error
                    .as_deref()
                    .is_some_and(|e| e.to_lowercase().contains("daemon cwd")),
                "expected structured daemon cwd error, got: {:?}",
                resp
            );
            assert!(resp.answer.is_none());
        }
        srv.abort();
    }

    #[tokio::test]
    async fn daemon_rejects_interactive_goal_with_structured_error() {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens.sock");
        let root = tmp.path().canonicalize().unwrap();
        let listener = UnixListener::bind(&sock).unwrap();
        let srv = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let root = root.clone();
                let cfg = LensConfig::default();
                let cache = Arc::new(ConfigCache::new(root.clone(), cfg));
                tokio::spawn(async move { handle_client(stream, cache, root).await });
            }
        });

        let resp = send_request(
            &sock,
            &DaemonRequest::Goal {
                objective: "echo hello".into(),
                cwd: None,
            },
        )
        .await
        .unwrap();
        assert!(!resp.ok, "interactive daemon goal must be rejected");
        assert!(resp.answer.is_none());
        assert!(
            resp.error.as_deref().is_some_and(|e| {
                e.contains("no stdin") && e.contains("--non-interactive-policy")
            }),
            "expected structured policy error with opt-in hint, got: {:?}",
            resp
        );
        srv.abort();
    }

    #[test]
    fn response_redaction_masks_secrets_in_all_string_fields() {
        let secrets = [
            "sk-abcdefghijklmnopqrstuvwxyz0123456789",
            "Bearer supersecretbearertoken123",
            "password=hunter2secret",
            "api_key=myapikeysecret123",
        ];
        let response = DaemonResponse {
            ok: true,
            version: Some(format!("lens {}", secrets[0])),
            answer: Some(format!("{} and {}", secrets[1], secrets[2])),
            error: Some(secrets[3].to_string()),
        }
        .redacted();

        assert!(response.ok);
        assert!(response
            .version
            .as_deref()
            .is_some_and(|v| v.contains("[REDACTED]")));
        assert!(response
            .answer
            .as_deref()
            .is_some_and(|a| a.contains("Bearer [REDACTED]")));
        assert!(response
            .error
            .as_deref()
            .is_some_and(|e| e.contains("api_key=[REDACTED]")));
        for field in [
            response.version.as_deref().unwrap_or_default(),
            response.answer.as_deref().unwrap_or_default(),
            response.error.as_deref().unwrap_or_default(),
        ] {
            for secret in secrets {
                assert!(!field.contains(secret), "secret leaked in {:?}", field);
            }
        }

        let err = error_response(format!("cwd rejected: {}", secrets[2]));
        assert!(!err.ok);
        assert!(!err
            .error
            .as_deref()
            .unwrap_or_default()
            .contains("hunter2secret"));
    }

    /// Local SSE server returning one fixed text payload for every request.
    fn spawn_secret_sse_server(text: &str) -> (String, std::thread::JoinHandle<()>) {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let body = format!(
            "data: {}\n\ndata: [DONE]\n\n",
            serde_json::json!({"choices": [{"delta": {"content": text}}]})
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                let mut request = Vec::new();
                loop {
                    let Ok(n) = stream.read(&mut buf) else {
                        return;
                    };
                    assert!(n > 0, "mock SSE client ended before headers");
                    request.extend_from_slice(&buf[..n]);
                    let Some(idx) = request.windows(4).position(|w| w == b"\r\n\r\n") else {
                        continue;
                    };
                    let headers = String::from_utf8_lossy(&request[..idx]);
                    let len = headers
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
                    if request.len() >= idx + 4 + len {
                        break;
                    }
                }
                let _ = stream.write_all(response.as_bytes());
            }
        });
        (format!("http://{}", addr), handle)
    }

    /// Read the raw daemon response line and parse it without client-side
    /// redaction, so assertions prove the handler redacted before writing.
    async fn raw_rpc(sock: &Path, req: &DaemonRequest) -> (String, DaemonResponse) {
        let mut stream = UnixStream::connect(sock).await.unwrap();
        let mut line = serde_json::to_string(req).unwrap();
        line.push('\n');
        stream.write_all(line.as_bytes()).await.unwrap();
        let raw = read_response_line(&mut stream, std::time::Duration::from_secs(10))
            .await
            .expect("raw daemon response line");
        let parsed: DaemonResponse = serde_json::from_str(&raw).unwrap();
        (raw, parsed)
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn response_redaction_masks_ask_answer_and_error_over_socket() {
        let secrets = [
            "sk-abcdefghijklmnopqrstuvwxyz0123456789",
            "Bearer supersecretbearertoken123",
            "api_key=myapikeysecret123",
            "password=hunter2secret",
        ];
        let (endpoint, ai_server) = spawn_secret_sse_server(&format!(
            "Ask answer with {} and {} and {}",
            secrets[0], secrets[1], secrets[2]
        ));
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens.sock");
        let root = tmp.path().canonicalize().unwrap();
        let cfg = LensConfig {
            provider: "omlx".to_string(),
            endpoint: Some(endpoint),
            ..LensConfig::default()
        };
        let cache = Arc::new(ConfigCache::new(tmp.path().to_path_buf(), cfg));
        let listener = UnixListener::bind(&sock).unwrap();
        let srv = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let cache = Arc::clone(&cache);
                let root = root.clone();
                tokio::spawn(async move { handle_client(stream, cache, root).await });
            }
        });

        let (raw, resp) = raw_rpc(
            &sock,
            &DaemonRequest::Ask {
                prompt: "hello".into(),
                cwd: None,
            },
        )
        .await;
        assert!(resp.ok, "Ask must succeed: {:?}", resp);
        assert!(resp
            .answer
            .as_deref()
            .is_some_and(|a| a.contains("[REDACTED]")));
        assert!(resp.error.is_none());
        for secret in secrets {
            assert!(
                !raw.contains(secret),
                "Ask answer leaked {} on the wire: {}",
                secret,
                raw
            );
        }

        let secret_cwd = format!("../outside {} {} {}", secrets[1], secrets[2], secrets[3]);
        let (raw, resp) = raw_rpc(
            &sock,
            &DaemonRequest::Ask {
                prompt: "hello".into(),
                cwd: Some(secret_cwd),
            },
        )
        .await;
        assert!(!resp.ok, "Ask with escaping cwd must fail: {:?}", resp);
        assert!(resp.answer.is_none());
        assert!(resp
            .error
            .as_deref()
            .is_some_and(|e| e.contains("[REDACTED]")));
        for secret in secrets {
            assert!(
                !raw.contains(secret),
                "Ask error leaked {} on the wire: {}",
                secret,
                raw
            );
        }
        srv.abort();
        ai_server.join().unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn response_redaction_masks_goal_error_and_non_interactive_fields() {
        let goal_secret = "Token secret=goaltokensupersecretvalue123";
        let goal_resp = DaemonResponse {
            ok: false,
            version: None,
            answer: Some(format!("Goal summary: {}", goal_secret)),
            error: Some(format!(
                "GoalNonInteractive failed: {} and api_key=goalsecretapikey123",
                goal_secret
            )),
        }
        .redacted();
        assert!(!goal_resp.ok);
        for field in [
            goal_resp.answer.as_deref().unwrap_or_default(),
            goal_resp.error.as_deref().unwrap_or_default(),
        ] {
            assert!(field.contains("[REDACTED]"));
            assert!(!field.contains("goaltokensupersecretvalue123"));
            assert!(!field.contains("goalsecretapikey123"));
        }

        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens.sock");
        let root = tmp.path().canonicalize().unwrap();
        let cache = Arc::new(ConfigCache::new(
            tmp.path().to_path_buf(),
            LensConfig::default(),
        ));
        let listener = UnixListener::bind(&sock).unwrap();
        let srv = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let cache = Arc::clone(&cache);
                let root = root.clone();
                tokio::spawn(async move { handle_client(stream, cache, root).await });
            }
        });

        let secret_cwd = "../outside Bearer goalbearersecret123 password=goalpasswordsecret";
        for req in [
            DaemonRequest::Goal {
                objective: "echo hello".into(),
                cwd: Some(secret_cwd.into()),
            },
            DaemonRequest::GoalNonInteractive {
                objective: "echo hello".into(),
                cwd: Some(secret_cwd.into()),
            },
        ] {
            let (raw, resp) = raw_rpc(&sock, &req).await;
            assert!(!resp.ok, "request must be rejected: {:?}", req);
            assert!(resp.answer.is_none());
            assert!(resp
                .error
                .as_deref()
                .is_some_and(|e| e.contains("[REDACTED]")));
            assert!(
                !raw.contains("goalbearersecret123"),
                "cwd token leaked: {}",
                raw
            );
            assert!(
                !raw.contains("goalpasswordsecret"),
                "cwd password leaked: {}",
                raw
            );
        }
        srv.abort();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn daemon_unix_socket_error_response_redacts_secret_bearing_cwd() {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens.sock");
        let root = tmp.path().canonicalize().unwrap();
        let listener = UnixListener::bind(&sock).unwrap();
        let srv = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let root = root.clone();
                let cfg = LensConfig::default();
                let cache = Arc::new(ConfigCache::new(root.clone(), cfg));
                tokio::spawn(async move { handle_client(stream, cache, root).await });
            }
        });

        let cwd = "../outside api_key=myapikeysecret123 Bearer supersecretbearertoken123 password=hunter2secret";
        let resp = send_request(
            &sock,
            &DaemonRequest::Ask {
                prompt: "hello".into(),
                cwd: Some(cwd.into()),
            },
        )
        .await
        .unwrap();
        assert!(!resp.ok);
        assert!(resp.answer.is_none());
        let err = resp.error.as_deref().unwrap_or_default();
        assert!(
            err.contains("Daemon cwd escapes approved workspace"),
            "expected structured workspace error, got: {}",
            err
        );
        for secret in [
            "myapikeysecret123",
            "supersecretbearertoken123",
            "hunter2secret",
        ] {
            assert!(
                !err.contains(secret),
                "secret leaked in daemon error: {}",
                err
            );
        }
        srv.abort();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn send_request_redacts_untrusted_socket_response() {
        use tokio::io::AsyncReadExt;

        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens.sock");
        let listener = UnixListener::bind(&sock).unwrap();
        let srv = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf).await;
            let raw = r#"{"ok":true,"version":"lens sk-abcdefghijklmnopqrstuvwxyz0123456789","answer":"Bearer supersecretbearertoken123","error":"password=hunter2secret"}"#;
            let _ = stream.write_all(format!("{}\n", raw).as_bytes()).await;
        });

        let resp = send_request(&sock, &DaemonRequest::Ping).await.unwrap();
        srv.await.unwrap();
        assert!(resp.ok);
        for field in [
            resp.version.as_deref().unwrap_or_default(),
            resp.answer.as_deref().unwrap_or_default(),
            resp.error.as_deref().unwrap_or_default(),
        ] {
            for secret in [
                "sk-abcdefghijklmnopqrstuvwxyz0123456789",
                "supersecretbearertoken123",
                "hunter2secret",
            ] {
                assert!(!field.contains(secret), "secret leaked in {:?}", field);
            }
        }
    }

    #[test]
    fn pid_alive_detects_self_and_missing_process() {
        assert!(pid_alive(std::process::id()));
        // A PID above the typical kernel max cannot exist.
        assert!(!pid_alive(4_194_304));
        assert!(!pid_alive(0));
    }

    #[test]
    fn pid_alive_from_probe_distinguishes_eperm_and_esrch() {
        assert_eq!(kill_probe(std::process::id()), 0);
        assert_eq!(kill_probe(0), libc::ESRCH);
        assert!(pid_alive_from_probe(0));
        // EPERM means a live process owned by another UID, never dead (F-37).
        assert!(pid_alive_from_probe(libc::EPERM));
        assert!(!pid_alive_from_probe(libc::ESRCH));
        // Unexpected probe errors fail closed (never treat as dead).
        assert!(pid_alive_from_probe(libc::EIO));
    }

    #[test]
    fn pid_is_lens_rejects_lens_prefix_spoof_and_unverifiable_identity() {
        let good = ProcStat {
            comm: "lens-rust".to_string(),
            state: 'S',
            uid: 1000,
            start_time: 123_456,
        };
        let exe = Path::new("/usr/local/bin/lens-rust");
        assert!(proc_identity_is_lens(&good, Some(exe), Some(1000)));
        assert!(proc_identity_is_lens(
            &ProcStat {
                comm: "lens".to_string(),
                ..good.clone()
            },
            Some(Path::new("/home/user/.local/bin/lens")),
            Some(1000)
        ));

        // Broad `lens-*` prefix spoofs (including 15-byte truncated comm) fail.
        for spoof in ["lens-scanner-wo", "lens-worker", "lens-cli-probe"] {
            let stat = ProcStat {
                comm: spoof.to_string(),
                ..good.clone()
            };
            assert!(
                !proc_identity_is_lens(&stat, Some(Path::new("/usr/bin/lens-worker")), Some(1000)),
                "prefix spoof {} must be rejected",
                spoof
            );
        }
        // Exact comm with an unrelated executable basename fails.
        assert!(!proc_identity_is_lens(
            &good,
            Some(Path::new("/usr/bin/lens-scanner-worker")),
            Some(1000)
        ));
        // Deleted executable, UID mismatch, unknown UID, missing exe, zombie,
        // and zero start time all fail closed.
        assert!(!proc_identity_is_lens(
            &good,
            Some(Path::new("/usr/bin/lens-rust (deleted)")),
            Some(1000)
        ));
        assert!(!proc_identity_is_lens(&good, Some(exe), Some(0)));
        assert!(!proc_identity_is_lens(&good, Some(exe), None));
        assert!(!proc_identity_is_lens(&good, None, Some(1000)));
        assert!(!proc_identity_is_lens(
            &ProcStat {
                state: 'Z',
                ..good.clone()
            },
            Some(exe),
            Some(1000)
        ));
        assert!(!proc_identity_is_lens(
            &ProcStat {
                start_time: 0,
                ..good
            },
            Some(exe),
            Some(1000)
        ));
        // The test binary is not named exactly `lens` or `lens-rust`.
        assert!(!pid_is_lens(std::process::id()));
    }

    #[test]
    fn pid_is_lens_rejects_non_lens_process() {
        let mut child = Command::new("sleep")
            .arg("30")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("failed to spawn sleep");
        let pid = child.id();
        assert!(pid_alive(pid));
        assert!(
            !pid_is_lens(pid),
            "a sleep process must not be treated as lens"
        );
        let _ = child.kill();
        let _ = child.wait();
    }

    #[test]
    fn proc_stat_parses_comm_state_uid_and_starttime() {
        // Synthetic /proc/<pid>/stat with spaces and parentheses inside comm.
        let raw = "4242 (lens (test) worker) S 1 4242 4242 0 -1 4194304 123 0 0 0 0 0 0 0 0 0 0 0 8927 13337764 47 0 0";
        let stat = parse_proc_stat(raw, 1000).expect("valid stat");
        assert_eq!(stat.comm, "lens (test) worker");
        assert_eq!(stat.state, 'S');
        assert_eq!(stat.uid, 1000);
        assert_eq!(stat.start_time, 8927);

        let status = "Name:\tlens\nState:\tS (sleeping)\nUid:\t1000\t1000\t1000\t1000\n";
        assert_eq!(parse_proc_status_uid(status), Some(1000));
        assert_eq!(parse_proc_status_uid("State:\tS\n"), None);
        assert_eq!(parse_proc_status_uid("Uid:\tnope\t1000\n"), None);

        for bad in [
            "4242 lens S 1 2 3",
            "4242 (lens)",
            "4242 (lens) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 notanumber",
            "4242 (lens) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 0",
            "4242 (lens) ",
        ] {
            assert!(
                parse_proc_stat(bad, 1000).is_none(),
                "must reject {:?}",
                bad
            );
        }
    }

    #[test]
    fn proc_stat_reads_current_process_identity() {
        let stat = read_proc_stat(std::process::id()).expect("self proc stat");
        assert!(stat.start_time > 0);
        assert!(!stat.comm.is_empty());
        assert_eq!(stat.uid, unsafe { libc::getuid() });
    }

    #[test]
    fn daemon_meta_matches_requires_exact_pid_start_time_and_socket_ino() {
        let meta = DaemonMeta {
            pid: 4242,
            start_time: 987_654,
            socket_ino: 123_456,
        };
        assert!(daemon_meta_matches(&meta, 4242, 987_654, 123_456));
        assert!(!daemon_meta_matches(&meta, 4243, 987_654, 123_456));
        assert!(!daemon_meta_matches(&meta, 4242, 987_655, 123_456));
        assert!(!daemon_meta_matches(&meta, 4242, 987_654, 123_457));
        for zero in [
            DaemonMeta {
                pid: 0,
                ..meta.clone()
            },
            DaemonMeta {
                start_time: 0,
                ..meta.clone()
            },
            DaemonMeta {
                socket_ino: 0,
                ..meta.clone()
            },
        ] {
            assert!(!daemon_meta_matches(&zero, 4242, 987_654, 123_456));
        }
    }

    #[cfg(unix)]
    #[test]
    fn daemon_meta_json_roundtrip_binds_socket_inode() {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens-rust.sock");
        let other = tmp.path().join("other.sock");
        fs::write(&sock, b"").unwrap();
        fs::write(&other, b"other").unwrap();
        let ino = socket_inode(&sock).expect("socket inode");
        let other_ino = socket_inode(&other).expect("other inode");
        assert_ne!(ino, other_ino);

        let meta = DaemonMeta {
            pid: std::process::id(),
            start_time: 12_345,
            socket_ino: ino,
        };
        let json = serde_json::to_string(&meta).unwrap();
        assert_eq!(serde_json::from_str::<DaemonMeta>(&json).unwrap(), meta);
        write_daemon_meta(&sock, &meta).unwrap();
        let loaded = read_daemon_meta(&sock).expect("persisted daemon meta");
        assert_eq!(loaded, meta);
        assert!(daemon_meta_matches(
            &loaded,
            meta.pid,
            meta.start_time,
            socket_inode(&sock).unwrap()
        ));
        assert!(!daemon_meta_matches(
            &loaded,
            meta.pid,
            meta.start_time,
            other_ino
        ));
    }

    #[test]
    fn stop_daemon_cleans_up_stale_pid_without_signaling() {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens.sock");
        let pid_path = sock.with_extension("pid");

        // Spawn and reap a short-lived process to obtain a likely-dead PID.
        let mut child = Command::new("true").spawn().unwrap();
        let dead_pid = child.id();
        let _ = child.wait();

        fs::write(&pid_path, dead_pid.to_string()).unwrap();
        fs::write(&sock, b"").unwrap();

        let msg = stop_daemon(&sock).unwrap();
        assert!(msg.contains("stale"), "unexpected message: {}", msg);
        assert!(!pid_path.exists());
        assert!(!sock.exists());
    }

    #[test]
    fn cleanup_stale_daemon_files_removes_dead_pid_state() {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens.sock");
        let pid_path = sock.with_extension("pid");

        let mut child = Command::new("true").spawn().unwrap();
        let dead_pid = child.id();
        let _ = child.wait();

        fs::write(&pid_path, dead_pid.to_string()).unwrap();
        fs::write(&sock, b"").unwrap();

        let cleaned = cleanup_stale_daemon_files(&sock);
        assert_eq!(cleaned, Some(dead_pid));
        assert!(!pid_path.exists());
        assert!(!sock.exists());
        // Idempotent: nothing left to clean.
        assert_eq!(cleanup_stale_daemon_files(&sock), None);
    }

    #[test]
    fn cleanup_stale_daemon_files_spares_alive_non_lens_pid_and_ignores_missing_pid_file() {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens.sock");
        let pid_path = sock.with_extension("pid");

        // No PID file at all: nothing to clean, no error.
        assert_eq!(cleanup_stale_daemon_files(&sock), None);

        // Alive non-lens PID (PID reuse): stale, cleaned without signaling.
        let mut child = Command::new("sleep")
            .arg("30")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("failed to spawn sleep");
        let pid = child.id();
        fs::write(&pid_path, pid.to_string()).unwrap();
        fs::write(&sock, b"").unwrap();

        assert_eq!(cleanup_stale_daemon_files(&sock), Some(pid));
        assert!(!pid_path.exists());
        assert!(!sock.exists());
        assert!(pid_alive(pid), "unrelated process must not be touched");
        let _ = child.kill();
        let _ = child.wait();
    }

    #[test]
    fn stop_daemon_refuses_to_signal_alive_non_lens_pid() {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens.sock");
        let pid_path = sock.with_extension("pid");

        let mut child = Command::new("sleep")
            .arg("30")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("failed to spawn sleep");
        let pid = child.id();

        fs::write(&pid_path, pid.to_string()).unwrap();

        let err = stop_daemon(&sock).unwrap_err();
        assert!(
            err.contains("not a lens process"),
            "unexpected error: {}",
            err
        );
        assert!(!pid_path.exists(), "stale pid file should be removed");
        // The unrelated process must still be alive (not signaled).
        assert!(pid_alive(pid));
        let _ = child.kill();
        let _ = child.wait();
    }

    /// Spawn a real Unix socket listener answering Ping, with PID/meta files
    /// bound to this test process. Dropping `shutdown_tx` closes the listener.
    #[cfg(unix)]
    fn spawn_fake_daemon_listener(
        sock: &Path,
    ) -> (
        tokio::sync::oneshot::Sender<()>,
        tokio::task::JoinHandle<()>,
        Arc<std::sync::atomic::AtomicBool>,
        Arc<std::sync::atomic::AtomicBool>,
    ) {
        use std::sync::atomic::{AtomicBool, Ordering};
        let listener = UnixListener::bind(sock).expect("bind fake daemon socket");
        let meta = DaemonMeta {
            pid: std::process::id(),
            start_time: read_proc_stat(std::process::id())
                .expect("self proc stat")
                .start_time,
            socket_ino: socket_inode(sock).expect("socket inode"),
        };
        fs::write(sock.with_extension("pid"), meta.pid.to_string()).unwrap();
        write_daemon_meta(sock, &meta).unwrap();
        let (tx, mut rx) = tokio::sync::oneshot::channel::<()>();
        let files_at_shutdown = Arc::new(AtomicBool::new(false));
        let exited = Arc::new(AtomicBool::new(false));
        let flag_files = files_at_shutdown.clone();
        let flag_exited = exited.clone();
        let sock_owned = sock.to_path_buf();
        let task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut rx => break,
                    accepted = listener.accept() => {
                        let Ok((mut stream, _)) = accepted else { break };
                        let resp = DaemonResponse {
                            ok: true,
                            version: None,
                            answer: None,
                            error: None,
                        };
                        let payload = serde_json::to_string(&resp).unwrap();
                        let _ = stream.write_all(format!("{}\n", payload).as_bytes()).await;
                    }
                }
            }
            flag_files.store(
                sock_owned.exists()
                    && sock_owned.with_extension("pid").exists()
                    && daemon_meta_path(&sock_owned).exists(),
                Ordering::SeqCst,
            );
            tokio::time::sleep(std::time::Duration::from_millis(120)).await;
            flag_exited.store(true, Ordering::SeqCst);
            drop(listener);
        });
        (tx, task, files_at_shutdown, exited)
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn stop_daemon_waits_for_exit_before_unlinking_files() {
        use std::sync::atomic::Ordering;
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens.sock");
        let pid_path = sock.with_extension("pid");
        let meta_path = daemon_meta_path(&sock);
        let (tx, task, files_at_shutdown, exited) = spawn_fake_daemon_listener(&sock);
        let tx = std::sync::Mutex::new(Some(tx));

        let result = tokio::task::spawn_blocking({
            let sock = sock.clone();
            move || {
                stop_daemon_with_checks(
                    &sock,
                    |_| true,
                    move |_| {
                        if let Some(tx) = tx.lock().unwrap().take() {
                            let _ = tx.send(());
                        }
                        Ok(())
                    },
                    move |_| !exited.load(Ordering::SeqCst),
                    std::time::Duration::from_secs(3),
                )
            }
        })
        .await
        .unwrap();

        assert!(result.is_ok(), "unexpected error: {:?}", result);
        assert!(
            files_at_shutdown.load(Ordering::SeqCst),
            "socket/PID/meta must remain present until the listener exits"
        );
        assert!(!sock.exists() && !pid_path.exists() && !meta_path.exists());
        assert!(result.unwrap().contains("Stopped lens daemon"));
        task.await.unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn stop_daemon_propagates_kill_failure() {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens.sock");
        let (tx, task, _files, exited) = spawn_fake_daemon_listener(&sock);

        let err = stop_daemon_with_checks(
            &sock,
            |_| true,
            |_| Err(libc::EPERM),
            move |_| !exited.load(std::sync::atomic::Ordering::SeqCst),
            std::time::Duration::from_millis(200),
        )
        .expect_err("EPERM must be reported as an error");
        assert!(
            err.contains("Failed to send SIGTERM") && err.contains("errno 1"),
            "unexpected error: {}",
            err
        );
        assert!(
            sock.exists()
                && sock.with_extension("pid").exists()
                && daemon_meta_path(&sock).exists()
        );
        assert!(send_request(&sock, &DaemonRequest::Ping).await.unwrap().ok);

        let _ = tx.send(());
        task.await.unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn stop_daemon_errors_when_daemon_remains_alive() {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens.sock");
        let (tx, task, _files, _exited) = spawn_fake_daemon_listener(&sock);

        let err = stop_daemon_with_checks(
            &sock,
            |_| true,
            |_| Ok(()),
            |_| true,
            std::time::Duration::from_millis(250),
        )
        .expect_err("a daemon that never exits must fail the stop");
        assert!(err.contains("did not exit"), "unexpected error: {}", err);
        assert!(
            sock.exists()
                && sock.with_extension("pid").exists()
                && daemon_meta_path(&sock).exists()
        );
        assert!(send_request(&sock, &DaemonRequest::Ping).await.unwrap().ok);

        let _ = tx.send(());
        task.await.unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn stop_daemon_requires_matching_metadata_before_signaling() {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens.sock");
        let listener = UnixListener::bind(&sock).unwrap();
        let meta = DaemonMeta {
            pid: std::process::id(),
            start_time: read_proc_stat(std::process::id()).unwrap().start_time + 1,
            socket_ino: socket_inode(&sock).unwrap(),
        };
        fs::write(sock.with_extension("pid"), meta.pid.to_string()).unwrap();
        write_daemon_meta(&sock, &meta).unwrap();

        let signals = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = signals.clone();
        let err = stop_daemon_with_checks(
            &sock,
            |_| true,
            move |_| {
                counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            },
            |_| false,
            std::time::Duration::from_millis(100),
        )
        .expect_err("mismatched metadata must refuse to signal");
        assert!(err.contains("metadata"), "unexpected error: {}", err);
        assert_eq!(signals.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert!(
            sock.exists()
                && sock.with_extension("pid").exists()
                && daemon_meta_path(&sock).exists()
        );
        drop(listener);
    }

    #[tokio::test]
    async fn second_run_daemon_aborts_without_touching_live_state() {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens.sock");
        let pid_path = sock.with_extension("pid");
        let sock_srv = sock.clone();
        let cfg = LensConfig::default();
        let srv = tokio::spawn(async move { run_daemon(&sock_srv, cfg).await });

        for _ in 0..50 {
            if sock.exists() && pid_path.exists() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let pid_before = fs::read_to_string(&pid_path).expect("live daemon pid file");
        assert!(send_request(&sock, &DaemonRequest::Ping).await.unwrap().ok);

        let err = run_daemon(&sock, LensConfig::default())
            .await
            .expect_err("second daemon must abort when a live daemon exists");
        assert!(err.contains("already"), "unexpected startup error: {}", err);
        assert_eq!(fs::read_to_string(&pid_path).unwrap(), pid_before);
        assert!(sock.exists());
        assert!(send_request(&sock, &DaemonRequest::Ping).await.unwrap().ok);
        srv.abort();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn oversized_request_line_is_rejected_with_structured_error() {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens.sock");
        let root = tmp.path().canonicalize().unwrap();
        let listener = UnixListener::bind(&sock).unwrap();
        let srv = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let root = root.clone();
                let cfg = LensConfig::default();
                let cache = Arc::new(ConfigCache::new(root.clone(), cfg));
                tokio::spawn(async move { handle_client(stream, cache, root).await });
            }
        });

        let mut stream = UnixStream::connect(&sock).await.unwrap();
        let oversized = format!("{}\n", "x".repeat(MAX_REQUEST_LINE_BYTES + 1024));
        stream.write_all(oversized.as_bytes()).await.unwrap();
        let raw = read_response_line(&mut stream, std::time::Duration::from_secs(3))
            .await
            .expect("structured error for oversized request line");
        let resp: DaemonResponse = serde_json::from_str(&raw).unwrap();
        assert!(!resp.ok);
        assert!(
            resp.error
                .as_deref()
                .is_some_and(|e| e.contains("exceeds") && e.contains("bytes")),
            "unexpected error: {:?}",
            resp
        );
        srv.abort();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn connection_concurrency_cap_is_enforced() {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens.sock");
        let sock_srv = sock.clone();
        let cfg = LensConfig::default();
        let srv = tokio::spawn(async move { run_daemon(&sock_srv, cfg).await });

        for _ in 0..50 {
            if sock.exists() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let mut held = Vec::new();
        for _ in 0..MAX_CONCURRENT_CONNECTIONS {
            held.push(UnixStream::connect(&sock).await.unwrap());
        }
        let mut limited = None;
        for _ in 0..100 {
            match send_request_with_timeout(
                &sock,
                &DaemonRequest::Ping,
                std::time::Duration::from_millis(200),
            )
            .await
            {
                Ok(resp)
                    if resp
                        .error
                        .as_deref()
                        .is_some_and(|e| e.contains("connection limit")) =>
                {
                    limited = resp.error;
                    break;
                }
                Ok(resp) if resp.ok => {
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
                other => panic!("unexpected response before cap: {:?}", other),
            }
        }
        assert!(
            limited.is_some(),
            "expected connection limit rejection with {} held connections",
            MAX_CONCURRENT_CONNECTIONS
        );
        drop(held);
        let mut recovered = false;
        for _ in 0..50 {
            if send_request(&sock, &DaemonRequest::Ping).await.unwrap().ok {
                recovered = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert!(recovered, "daemon must serve again after connections close");
        srv.abort();
    }

    #[cfg(unix)]
    #[test]
    fn shutdown_unlinks_owned_files_and_refuses_mismatched_meta() {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens-rust.sock");
        let pid_path = sock.with_extension("pid");
        let meta_path = daemon_meta_path(&sock);
        let pid = std::process::id();
        let start_time = read_proc_stat(pid).expect("self proc stat").start_time;
        fs::write(&sock, b"").unwrap();
        fs::write(&pid_path, pid.to_string()).unwrap();

        // Inode mismatch: never unlink files that do not belong to this process.
        let wrong_ino = DaemonMeta {
            pid,
            start_time,
            socket_ino: socket_inode(&sock).unwrap() + 1,
        };
        write_daemon_meta(&sock, &wrong_ino).unwrap();
        assert!(!unlink_owned_daemon_files(&sock));
        assert!(sock.exists() && pid_path.exists() && meta_path.exists());

        // Start-time mismatch: PID reuse must not grant ownership either.
        let wrong_start = DaemonMeta {
            pid,
            start_time: start_time + 1,
            socket_ino: socket_inode(&sock).unwrap(),
        };
        write_daemon_meta(&sock, &wrong_start).unwrap();
        assert!(!unlink_owned_daemon_files(&sock));
        assert!(sock.exists() && pid_path.exists() && meta_path.exists());

        // Exact match: all three daemon files are unlinked.
        let valid = DaemonMeta {
            pid,
            start_time,
            socket_ino: socket_inode(&sock).unwrap(),
        };
        write_daemon_meta(&sock, &valid).unwrap();
        assert!(unlink_owned_daemon_files(&sock));
        assert!(!sock.exists() && !pid_path.exists() && !meta_path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn cleanup_stale_daemon_files_removes_stale_meta() {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens-rust.sock");
        let mut child = Command::new("true").spawn().unwrap();
        let dead_pid = child.id();
        let _ = child.wait();
        fs::write(&sock, b"").unwrap();
        fs::write(sock.with_extension("pid"), dead_pid.to_string()).unwrap();
        write_daemon_meta(
            &sock,
            &DaemonMeta {
                pid: dead_pid,
                start_time: 12_345,
                socket_ino: socket_inode(&sock).unwrap(),
            },
        )
        .unwrap();

        assert_eq!(cleanup_stale_daemon_files(&sock), Some(dead_pid));
        assert!(!sock.exists());
        assert!(!sock.with_extension("pid").exists());
        assert!(!daemon_meta_path(&sock).exists());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn send_request_with_timeout_bounds_silent_listener() {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens.sock");
        let listener = UnixListener::bind(&sock).unwrap();
        let srv = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf).await;
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        });

        let err = send_request_with_timeout(
            &sock,
            &DaemonRequest::Ping,
            std::time::Duration::from_millis(120),
        )
        .await
        .expect_err("silent listener must time out");
        assert!(err.contains("read timeout"), "unexpected error: {}", err);
        srv.abort();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn send_request_reports_stale_socket_on_eof() {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens.sock");
        let listener = UnixListener::bind(&sock).unwrap();
        let srv = tokio::spawn(async move {
            // Simulate a crashed daemon: consume the request, then close cleanly (EOF).
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf).await;
        });

        let err = send_request(&sock, &DaemonRequest::Ping)
            .await
            .expect_err("EOF without response must fail");
        assert!(err.contains("stale socket"), "unexpected error: {}", err);
        assert!(err.contains("lens daemon"), "unexpected error: {}", err);
        assert!(
            err.contains("lens-rust.sock"),
            "expected stale-file cleanup hint, got: {}",
            err
        );
        srv.await.unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn send_request_with_timeout_ping_probe_bounds_silent_listener() {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("lens.sock");
        let listener = UnixListener::bind(&sock).unwrap();
        let srv = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf).await;
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        });

        let started = std::time::Instant::now();
        let err = send_request_with_timeout(&sock, &DaemonRequest::Ping, PING_PROBE_TIMEOUT)
            .await
            .expect_err("silent listener must time out within the probe budget");
        assert!(err.contains("read timeout"), "unexpected error: {}", err);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "ping probe exceeded bounded timeout: {:?}",
            started.elapsed()
        );
        srv.abort();
    }

    fn config_with_model(model: &str) -> LensConfig {
        LensConfig {
            provider: "omlx".to_string(),
            model: model.to_string(),
            ..LensConfig::default()
        }
    }

    fn write_config_raw(home: &Path, raw: &str) -> SystemTime {
        let path = home.join("config.json");
        fs::write(&path, raw).unwrap();
        fs::metadata(&path).unwrap().modified().unwrap()
    }

    #[cfg(unix)]
    fn set_config_mtime(path: &Path, mtime: SystemTime) {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        let dur = mtime.duration_since(SystemTime::UNIX_EPOCH).unwrap();
        let times = [
            libc::timespec {
                tv_sec: 0,
                tv_nsec: libc::UTIME_OMIT,
            },
            libc::timespec {
                tv_sec: dur.as_secs() as libc::time_t,
                tv_nsec: dur.subsec_nanos() as libc::c_long,
            },
        ];
        let cpath = CString::new(path.as_os_str().as_bytes()).unwrap();
        assert_eq!(
            unsafe { libc::utimensat(libc::AT_FDCWD, cpath.as_ptr(), times.as_ptr(), 0) },
            0
        );
    }

    #[cfg(unix)]
    #[test]
    fn config_cache_loads_once_and_hits_cache() {
        let home = tempdir().unwrap();
        let fallback = LensConfig {
            model: "startup-model".to_string(),
            ..LensConfig::default()
        };
        let raw = serde_json::to_string(&config_with_model("cached-model")).unwrap();
        let path = home.path().join("config.json");
        let mtime = write_config_raw(home.path(), &raw);

        let cache = ConfigCache::new(home.path().to_path_buf(), fallback.clone());
        assert_eq!(cache.get(), config_with_model("cached-model"));

        // Identical mtime and length: cached config is returned without re-reading.
        let corrupt = format!("{{{}", "x".repeat(raw.len() - 1));
        assert_eq!(corrupt.len(), raw.len());
        fs::write(&path, &corrupt).unwrap();
        set_config_mtime(&path, mtime);
        assert_eq!(cache.get(), config_with_model("cached-model"));

        // Fresh mtime: the invalid file is re-read and startup config wins.
        set_config_mtime(&path, mtime + Duration::from_secs(2));
        assert_eq!(cache.get(), fallback);
    }

    #[cfg(unix)]
    #[test]
    fn config_cache_invalidates_on_mtime_and_length_change() {
        let home = tempdir().unwrap();
        let path = home.path().join("config.json");
        let raw_a = serde_json::to_string(&config_with_model("model-a")).unwrap();
        let mtime_a = write_config_raw(home.path(), &raw_a);
        let cache = ConfigCache::new(home.path().to_path_buf(), LensConfig::default());
        assert_eq!(cache.get().model, "model-a");

        // Length change alone (mtime restored) invalidates the cache.
        let raw_b = serde_json::to_string_pretty(&config_with_model("model-b-longer")).unwrap();
        assert_ne!(raw_b.len(), raw_a.len());
        write_config_raw(home.path(), &raw_b);
        set_config_mtime(&path, mtime_a);
        assert_eq!(cache.get().model, "model-b-longer");

        // Mtime change alone (length unchanged) invalidates the cache.
        let raw_c = raw_b.replace("model-b-longer", "model-c-longer");
        assert_eq!(raw_c.len(), raw_b.len());
        let mtime_c = write_config_raw(home.path(), &raw_c);
        set_config_mtime(&path, mtime_c + Duration::from_secs(5));
        assert_eq!(cache.get().model, "model-c-longer");
    }

    #[test]
    fn config_cache_falls_back_to_startup_config() {
        let home = tempdir().unwrap();
        let fallback = LensConfig {
            model: "startup-model".to_string(),
            provider: "opencode".to_string(),
            ..LensConfig::default()
        };
        let cache = ConfigCache::new(home.path().to_path_buf(), fallback.clone());

        // Missing file: startup config is used.
        assert_eq!(cache.get(), fallback);
        assert_eq!(cache.get(), fallback);

        // Invalid JSON: never reset to defaults, keep startup config.
        fs::write(home.path().join("config.json"), "{not-json").unwrap();
        assert_eq!(cache.get(), fallback);

        // Valid file appears with a new signature: loaded config wins.
        let raw = serde_json::to_string(&config_with_model("loaded-model")).unwrap();
        write_config_raw(home.path(), &raw);
        assert_eq!(cache.get().model, "loaded-model");

        // File deletion returns to the startup config.
        fs::remove_file(home.path().join("config.json")).unwrap();
        assert_eq!(cache.get(), fallback);
    }
}
