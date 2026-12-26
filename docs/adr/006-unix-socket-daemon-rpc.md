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
  Harriet + `SafetyChecker` required, no stdin — and saves the goal record).
- `run_daemon` captures and canonicalizes its launch cwd as the approved
  workspace root and passes it into `handle_client`. `resolve_daemon_cwd`
  validates each client-supplied `cwd` against that root (relative paths are
  joined, canonicalized, and checked with `starts_with(root_canon)`; absolute
  paths outside the root, `..` escapes, and symlink escapes are rejected)
  before `build_cwd_context` (`Ask`) or `run_goal_async` (`Goal`), returning a
  structured error response on rejection.
- Clients use `send_request`, which connects, writes one request line, and
  reads one response line. The CLI routes `--daemon`/`--goal` through it, and
  `doctor`/`status` ping the socket to report running vs. stale.
- `lens daemon --stop` calls `stop_daemon`, which reads the PID file and only
  sends SIGTERM after both `pid_alive` (signal-0 probe) and `pid_is_lens`
  (process comm check via `/proc/<pid>/comm`, `ps` fallback, matching
  `lens`/`lens-rust`/`lens-*`) confirm the PID is still a lens process —
  guarding against PID reuse killing an unrelated process.
- On startup, `cleanup_stale_daemon_files` removes the socket and PID files
  when the recorded PID is dead or no longer a lens process, so crashes and
  reboots don't wedge the daemon.
- Redaction choke point: `DaemonResponse::redacted()` applies
  `safety::redact_secrets` to `version`, `answer`, and `error` at
  `handle_client`, `error_response`, and `send_request`, so secrets echoed in
  rejection messages (e.g. a secret-bearing `cwd`) never cross the socket or
  reach caller stdout. `Commands::Config` applies the same helper to its JSON
  output.

## Consequences
- Daemon RPC is local-only and unauthenticated by design (filesystem
  permissions on `~/.lens` are the trust boundary); client-supplied `cwd`
  cannot widen the workspace beyond the daemon's approved root.
- Canonicalization at request time mitigates symlink escapes; TOCTOU symlink
  swaps on already-resolved paths remain a limitation of path-based checks
  without `openat`/file-descriptor confinement.
- PID-reuse protection means a recycled PID is never signalled; the stale PID
  file is removed and the user is told to remove the socket manually.
- Response redaction is pattern-based at the socket boundary; request fields
  are validated but not rewritten. Daemon `GoalNonInteractive` records saved to
  `~/.lens/goals.json` inherit the ADR-007 risk that pre-existing goal files
  may contain unredacted values until the next `save_goal_record` pass.
- One request per line keeps the protocol trivially testable (see the tokio
  socket tests in `src/daemon.rs`).

## Scope/Files
- `src/daemon.rs` (`DaemonRequest`, `DaemonResponse`, `DaemonResponse::redacted`,
  `run_daemon`, `handle_client`, `error_response`, `resolve_daemon_cwd`,
  `send_request`, `stop_daemon`, `cleanup_stale_daemon_files`, `pid_alive`,
  `pid_is_lens`)
- `src/main.rs` (`Commands::Daemon { stop }`, `Commands::Config` output
  redaction, `--daemon`/`--goal`/`--non-interactive-policy` routing)
- `src/commands.rs` (`doctor`/`status` daemon ping checks)
- `src/safety.rs` (`redact_secrets`, `confirm_stdin` y/N without `always`)