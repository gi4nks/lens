# SPEC-012: Daemon & Background — Unix Socket IPC, /bg Tasks, CLI Subcommands

- **ID**: SPEC-012
- **Cluster**: Infrastructure
- **Status**: Draft
- **Date**: 2026-08-08
- **Source**: reverse-engineered from code (files listed in §8)

## 1. Purpose
Lens exposes an out-of-TUI surface: a **daemon** (`lens daemon`) that listens on a
Unix socket and answers AI queries (`lens ask <query>`), plus **background tasks**
(`/bg <cmd>`, `/tasks`) that run commands outside the PTY with disk-logged output
and native notifications for long tasks.

## 2. Scope
- **In scope**: `DaemonServer` (socket lifecycle, pidfile, newline-delimited JSON
  protocol, `handleAsk` streaming, stop/isDaemonRunning), `AskClient`, CLI wiring
  (`lens daemon [--stop]`, `lens ask`), `bgHandler`, `BackgroundTaskManager`
  (wireTaskManagerToStore), task store + `/tasks` TUI.
- **Out of scope**: authenticated IPC, multi-client queueing (daemon handles
  concurrent sockets but state is per-connection), daemon-side shell execution
  (the daemon only streams LLM text today).
- **Entry points**: `lens daemon`, `lens ask <query>`, `/bg <cmd>`, `/tasks`.

## 3. Data Model
- Socket: `~/.lens/lens.sock`; pidfile `~/.lens/daemon.pid`; daemon config
  `~/.lens.json` `{provider, model, ollamaUrl}` (DaemonServer.ts:6-23).
- Wire protocol (JSONL over the socket): request
  `{type:'ask', query, model?, provider?}` (DaemonServer.ts:25-30); responses
  `{type:'response', content}` per chunk, `{type:'done'}` terminal,
  `{type:'error', content}` (DaemonServer.ts:32-39,110-119).
- Tasks: `BackgroundTask` in store (types.ts); disk-logged output (bgHandler).

## 4. Flows

### 4.1 Happy path
1. `lens daemon` → stale socket cleanup, pidfile write, `net.createServer`
   listening on the socket (DaemonServer.ts:45-91); SIGTERM/SIGINT stop it
   (cli.ts:40-41).
2. `lens ask "…"` → `askDaemon(query)` connects, sends `{type:'ask'}`, prints each
   `response` chunk, exits on `done` (AskClient.ts; cli.ts:47-58).
3. `handleAsk` builds messages `[system, user]`, streams via `createProvider`
   (SPEC-003) with the daemon's own config from `~/.lens.json`, writes chunks +
   `done` (DaemonServer.ts:93-120).
4. `/bg <cmd>` → spawns a background task; output logged to disk; native
   notification for tasks > 30s (bgHandler.ts; AGENTS.md).
5. `/tasks` → TUI list of running/pending/finished tasks with logs.

### 4.2 Edge cases & error handling
- Stale socket: unlinked at start (DaemonServer.ts:49).
- Invalid JSON line → `{type:'error', content:'Invalid JSON'}` (DaemonServer.ts:69-71).
- Provider failure in the daemon → `{type:'error', content:String(err)}`
  (DaemonServer.ts:117-119).
- `lens daemon` when already running → stderr message + exit 1 (cli.ts:34-37).
- `stopDaemon` on stale pidfile → cleanup + false (DaemonServer.ts:125-141).
- `ask` with empty query → usage error + exit 1 (cli.ts:52-55).

## 5. Invariants & Business rules
- One daemon per machine (pidfile + socket presence = running check).
- The daemon is stateless per query: no conversation memory, no session.
- The daemon NEVER executes shell commands (LLM text only).
- Socket traffic is unauthenticated (local Unix socket only).

## 6. UI / UX surface
- CLI: `lens daemon`, `lens daemon --stop`, `lens ask <query>`; TUI: `/bg`, `/tasks`.
- Notifications for long background tasks (AGENTS.md Key Business Logic).

## 7. Acceptance criteria (Given/When/Then)
- **G1**: Given no running daemon, When `lens daemon` starts, Then the socket and
  pidfile exist and a second `lens daemon` exits 1 with an error message
  (DaemonServer.ts:45-52; cli.ts:34-37).
- **G2**: Given a running daemon, When `lens ask "hi"` is invoked, Then each
  streamed chunk is printed and the client exits 0 after `done`
  (DaemonServer.ts:110-116; AskClient.ts).
- **G3**: Given a malformed JSON line on the socket, When the daemon processes it,
  Then it responds `{type:'error', content:'Invalid JSON'}` (DaemonServer.ts:69-71).
- **G4**: Given `lens daemon --stop` with a live pidfile, When run, Then the daemon
  process is SIGTERMed and the pidfile/socket are removed (DaemonServer.ts:125-132).
- **G5**: Given an empty `lens ask` query, When invoked, Then usage is printed and
  the process exits 1 (cli.ts:52-55).

## 8. Key implementation map
| Concern | File(s) |
|---|---|
| daemon server + protocol | `src/daemon/DaemonServer.ts` |
| ask client | `src/daemon/AskClient.ts` |
| CLI wiring | `src/cli.ts` (19-58) |
| background tasks | `src/handlers/bgHandler.ts`, `src/tasks/BackgroundTaskManager.ts` |
| task store wiring | `src/hooks/useShellEvents.ts` (44) |

## 9. Open questions / discrepancies
- `handleAsk` ignores per-request `model`/`provider` fallback semantics partially:
  it uses `msg.provider || config.provider` (DaemonServer.ts:96-97) but the socket
  protocol's `model?`/`provider?` are accepted — however AskClient may not pass them
  through (verify AskClient.ts).
- The daemon has no state: `lens ask` follow-ups cannot reference prior queries —
  no `parentExecutionId`, no conversation.
- Daemon and TUI may run different provider configs (`~/.lens.json` vs store) —
  the TUI's `/model` switch does not affect the daemon (SPEC-ISSUE-009).
- No timeout/cancellation for a hanging `handleAsk` stream — a stuck provider call
  blocks the socket handler (the stream is awaited inline, DaemonServer.ts:110-116).
- SPEC-106 proposes hosting a harness Orchestrator in the daemon so `lens ask` can
  execute multi-step goals with state, budgets and escalation.

## 10. Related
- SPEC-001 (CLI entry), SPEC-003 (provider reuse), SPEC-106 (target: daemon-hosted
  orchestrator). Tests: `src/handlers/__tests__/ollamaHandler.test.ts` exercises
  provider paths; no daemon tests.
