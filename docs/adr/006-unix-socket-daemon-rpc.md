# ADR-006: Unix-socket daemon with line-delimited JSON RPC

## Status
Accepted

## Date
2026-12-23

## Context
Lens needs a persistent background process so other processes (and Lens CLI
invocations with `--daemon`/`--goal`) can ask questions or run goals without
paying startup/config-load costs each time. A TCP listener would expose the
LLM-backed endpoints on the network; a Unix domain socket keeps the surface
local to the user account and needs no port management.

## Decision
`lens daemon` runs a tokio `UnixListener` on `~/.lens/lens-rust.sock`
(`src/daemon.rs::run_daemon`), writing its PID to a sibling `lens-rust.pid`
file. The protocol is line-delimited JSON: each connection may send multiple
requests, one JSON object per line, and receives one `DaemonResponse`
(`ok`, `version`, `answer`, `error`) per line.

- `DaemonRequest` is a tagged enum (`op` field, snake_case): `Ping` (returns
  the crate version), `Ask { prompt, cwd }` (single-shot `stream_chat` call
  with a cwd-context system prompt), `Goal { objective, cwd }` (rejected with
  a structured error because the daemon has no stdin for interactive `[y/N]`
  approval — `confirm_stdin` is strictly y/N and never accepts `always`), and
  `GoalNonInteractive { objective, cwd }` (opt-in via
  `lens ask --daemon --goal --non-interactive-policy`; runs
  `run_goal_async_with_approval` under `ApprovalMode::NonInteractiveStrict` —
  Harriet + `SafetyChecker` required, no stdin — with the connection
  cancellation token and saves the goal record).
- `run_daemon` captures and canonicalizes its launch cwd as the approved
  workspace root and passes it into `handle_client`. `resolve_daemon_cwd`
  validates each client-supplied `cwd` against that root (relative paths are
  joined, canonicalized, and checked with `starts_with(root_canon)`; absolute
  paths outside the root, `..` escapes, and symlink escapes are rejected)
  before `build_cwd_context` (`Ask`) or `run_goal_async_with_approval`
  (`GoalNonInteractive`), returning a structured error response on rejection.
- Only one live daemon may own the socket: `detect_live_daemon` aborts startup
  when the PID file names a live lens process whose persisted metadata matches
  this socket, or when the existing socket answers a bounded `Ping` probe,
  without touching socket, PID, or meta files. Stale files are cleaned up only
  after that check; on startup `run_daemon` writes sibling `lens-rust.meta`
  containing `DaemonMeta { pid, start_time, socket_ino }` (from
  `/proc/self/stat` start time and the bound socket inode) before the PID file,
  and unbinds/removes the fresh socket if either write fails.
- `daemon_meta_matches` binds the PID, `/proc/<pid>/stat` start time, and Unix
  socket inode; zero fields never match. `detect_live_daemon`,
  `cleanup_stale_daemon_files`, `unlink_owned_daemon_files`, and `stop_daemon`
  all verify this binding so a recycled PID or replaced socket cannot be
  mistaken for the running daemon.
- Liveness is EPERM-safe: `kill_probe` returns raw `errno` and
  `pid_alive_from_probe` treats `0` and `EPERM` (foreign UID) as alive,
  `ESRCH` as dead, and other errors fail closed as alive. Identity is
  `/proc`-only (`read_proc_stat`, `proc_identity_is_lens`, `pid_is_lens`):
  exact `comm` and `/proc/<pid>/exe` basename in `lens`/`lens-rust` (no broad
  `lens-*` prefix), live state, non-zero start time, and matching real UID
  between `/proc/<pid>/status` and the exe link owner; unverifiable identity
  is rejected rather than signalled.
- `run_daemon` installs `SIGTERM`/`SIGINT` handlers with
  `tokio::signal::unix` in `select!` alongside `listener.accept()` so signals
  break the accept loop cleanly. On shutdown it calls
  `unlink_owned_daemon_files`, unlinking socket, PID, and meta files only when
  the metadata still matches this process's PID, start time, and socket inode.
- RPC is bounded at every layer: chunked inbound reads cap request lines at
  64 KiB and response lines at 1 MiB (no unbounded `BufReader::lines()`),
  `MAX_INBOUND_LINES` bounds queued lines, a 16-permit semaphore caps
  concurrent connections (excess clients get a structured limit error), each
  request has a `REQUEST_DEADLINE` (`GOAL_TOTAL_TIMEOUT + 60s`) that cancels
  its `CancellationToken`, and client disconnect/EOF or writer failure cancels
  the active request. Requests past the deadline receive a structured
  `"Daemon request deadline ({}s) exceeded"` error.
- Clients use `send_request` → `send_request_with_timeout`, which applies
  connect (5s), write (5s), and read (660s by default) timeouts when connecting,
  writing one request line, and reading one response line. EOF or
  connection-reset without a reply yields an actionable stale-socket diagnostic
  naming `lens daemon` and the socket/PID/meta files to remove instead of a
  bare EOF error. The CLI routes `--daemon`/`--goal` through it; both
  `doctor`/`status` ping paths use `send_request_with_timeout` with
  `PING_PROBE_TIMEOUT` (500ms) for bounded connect/write/read probes.
- `run_daemon` shares one `Arc<ConfigCache>` across all client handlers instead
  of reloading `~/.lens/config.json` from the daemon's `HOME` per request line
  (F-45). The cache loads config once on first use and re-reads only when the
  file's mtime or length changes; a missing or unparseable file falls back to
  the daemon's startup `LensConfig` rather than silently resetting to defaults.
- `lens daemon --stop` calls `stop_daemon`, which requires EPERM-safe
  `pid_alive`, `/proc`-only `pid_is_lens`, and matching `DaemonMeta`/socket
  inode before signalling. `signal_terminate` returns raw `errno` and
  `stop_daemon` returns an error on failure (e.g. `EPERM`) without ever
  reporting success or unlinking daemon files. After SIGTERM,
  `wait_for_daemon_exit` polls for process exit (`pid_running`, treating
  zombies as exited, and detecting PID reuse via start time) and listener
  shutdown (`listener_responding_sync`) within `STOP_EXIT_TIMEOUT` (5s);
  socket/PID/meta files are removed only after both are confirmed, and an
  unresponsive daemon produces an error while leaving the files intact.
- On startup, `cleanup_stale_daemon_files` removes the socket, PID, and meta
  files when the recorded PID is dead or fails lens identity/metadata binding,
  so crashes and reboots don't wedge the daemon; a live matching daemon is
  untouched.
- Redaction choke point: `DaemonResponse::redacted()` applies
  `safety::redact_secrets` to `version`, `answer`, and `error` at
  `handle_client`, `error_response`, and `send_request`, so secrets echoed in
  rejection messages or goal summaries (e.g. a secret-bearing `cwd` in `Ask`,
  `Goal`, or `GoalNonInteractive` responses) never cross the socket or reach
  caller stdout. Deterministic tests cover end-to-end redaction of `Ask`
  answer/error and `Goal`/`GoalNonInteractive` error/summary fields.
  `Commands::Config` applies the same helper to its JSON output.

## Consequences
- Daemon RPC is local-only and unauthenticated by design (filesystem
  permissions on `~/.lens` are the trust boundary); client-supplied `cwd`
  cannot widen the workspace beyond the daemon's approved root.
- Canonicalization at request time mitigates symlink escapes; TOCTOU symlink
  swaps on already-resolved paths remain a limitation of path-based checks
  without `openat`/file-descriptor confinement.
- PID-reuse protection means a recycled PID is never signalled; metadata
  mismatch refuses signalling without unlinking daemon-owned state, and an
  unverifiable live non-lens PID removes only the stale PID file and asks the
  user to remove the socket manually. A second `lens daemon` exits non-zero
  instead of hijacking a live socket.
- Graceful SIGTERM/SIGINT shutdown and exit-verified `stop_daemon` unlink only
  files still bound to the daemon's PID, start time, and socket inode; a
  failed SIGTERM or an unresponsive daemon leaves files intact and returns an
  error instead of claiming success.
- Config is read from the daemon process's single `HOME` via `Arc<ConfigCache>`,
  invalidated by mtime/length, with startup config as the fallback for missing
  or malformed files; per-request config reloads were removed.
- Bounded lines, connection limits, deadlines, client timeouts, and disconnect
  cancellation keep a misbehaving client from wedging the daemon or leaking
  long-lived tasks.
- Response redaction is pattern-based at the socket boundary; request fields
  are validated but not rewritten. Daemon `GoalNonInteractive` records saved to
  `~/.lens/goals.json` inherit the ADR-007 risk that pre-existing goal files
  may contain unredacted values until the next `save_goal_record` pass.
- One request per line keeps the protocol trivially testable (see the tokio
  socket tests in `src/daemon.rs`).

## Scope/Files
- `src/daemon.rs` (`DaemonRequest`, `DaemonResponse`, `DaemonResponse::redacted`,
  `ConfigCache`, `DaemonMeta`, `daemon_meta_matches`, `read_daemon_meta`,
  `write_daemon_meta`, `socket_inode`, `daemon_meta_path`,
  `daemon_meta_matches_observed`, `unlink_owned_daemon_files`, `ProcStat`,
  `parse_proc_stat`, `parse_proc_status_uid`, `read_proc_stat`,
  `proc_identity_is_lens`, `kill_probe`, `pid_alive_from_probe`, `pid_alive`,
  `pid_running`, `pid_is_lens`, `signal_terminate`,
  `listener_responding_sync`, `wait_for_daemon_exit`, `stop_daemon_with_checks`,
  `run_daemon`, `detect_live_daemon`, `handle_client`,
  `handle_client_with_deadline`, `read_inbound_lines`, `read_response_line`,
  `stale_socket_response_error`, `error_response`, `resolve_daemon_cwd`,
  `send_request`, `send_request_with_timeout`, `stop_daemon`,
  `cleanup_stale_daemon_files`, `cleanup_stopped_daemon_files`;
  `MAX_REQUEST_LINE_BYTES`, `MAX_RESPONSE_LINE_BYTES`,
  `MAX_CONCURRENT_CONNECTIONS`, `REQUEST_DEADLINE`, `PING_PROBE_TIMEOUT`,
  `STOP_EXIT_TIMEOUT`)
- `tests/daemon_robustness.rs` (second daemon process detects a live daemon and
  exits non-zero without hijacking the socket)
- `tests/daemon_policy.rs` (end-to-end response redaction and strict policy tests)
- `src/main.rs` (`Commands::Daemon { stop }`, `Commands::Config` output
  redaction, `--daemon`/`--goal`/`--non-interactive-policy` routing)
- `src/commands.rs` (`doctor`/`status` bounded daemon ping checks)
- `src/safety.rs` (`redact_secrets`, `confirm_stdin` y/N without `always`)