# SPEC-106: Daemon-Hosted Orchestrator — Stateful Background Goals

- **ID**: SPEC-106
- **Cluster**: Harness-Integration
- **Status**: Implemented (2026-11-10: persisted lifecycle records, goal IDs, cancellation, serialized execution checkpoints with EventLog/TraceEvent reconstruction, `lastOutput`/`policyTraces` persistence, `/tasks` goal rows, and same-ID resume for daemon/TUI goals)
- **Date**: 2026-08-08
- **Source**: design target; extends SPEC-012 daemon via SPEC-101

## 1. Purpose
The daemon (SPEC-012) is stateless and text-only: `lens ask` cannot run
multi-step goals. This spec hosts a harness `Orchestrator` inside the daemon so
background goals (`lens ask --goal "run the deploy and verify health"`, `/bg` with a
goal) execute with full state, budgets, recovery and escalation — and the TUI can
subscribe to progress while the daemon works.

## 2. Scope
- **In scope**: daemon-side orchestrator lifecycle (per-query run, persistent
  across socket queries via executionId), wire protocol extension
  (`{type:'goal', query}`, `{type:'progress', …}`, `{type:'escalation', intent}`),
  `/bg` goal mode, progress subscription from the TUI, escalation delivery.
- **Out of scope**: parallel goal execution (one active goal per daemon), shell
  tooling inside the daemon beyond `run_command` (daemon runs commands in a
  dedicated shell session), web UI.
- **Entry points**: `lens ask --goal "…"`, `/bg <goal description>`.

## 3. Data Model
- Protocol additions (DaemonServer.ts:25-39 today):
  - request `{type:'goal', query, cwd?, budgets?}` — starts an orchestrator run pinned to the client's working directory.
  - response `{type:'progress', executionId, status, score, satisfiedGoals,
    missingGoals}` — emitted per turn.
  - response `{type:'escalation', executionId, intent}` — terminal or blocking
    escalation.
  - response `{type:'done', executionId, state}` / `{type:'aborted', reason}`.
- Daemon-side persistence: per-run lifecycle records in
  `~/.lens/goals/<executionId>.json` with mode 0600; atomic replacement records
  status, cwd, goal text, progress, reason, exit code, and satisfied predicates.
  Escalation checkpoints serialize facts, goal specification, constraints,
  satisfied predicates, failures, progress, recovery, budgets, recent repair
  context, and no-op count. Goal predicate functions are recompiled on resume.
  Full harness EventLog/trace replay is not implemented.
- `/bg` tasks gain an optional `goal` field (BackgroundTask store type).

## 4. Flows

### 4.1 Happy path
1. `lens ask --goal "deploy e verifica che il servizio risponda"` sends the
   client's cwd; the daemon starts the shared `GoalExecutionService` there.
2. Daemon streams `progress` events per turn; the TUI (if open) shows the goal
   line + progress (SPEC-105 renderer) without blocking the user.
3. Escalation (e.g. `CONFIRMATION` or `BUDGET_EXHAUSTED`): daemon emits the
   terminal result and persists `waiting-for-user`, intent, and a checkpoint.
4. `lens ask --resume <executionId> 'y'` sends
   `{type:'user_response', executionId, response, additionalTurns?}`; TUI users
   can use `/goal --resume <id> <response>`. Lens restores facts and predicates,
   records the answer as USER_RESPONSE, adds a bounded model/tool budget (five
   turns by default, maximum twenty), and continues under the same execution ID
   without rerunning completed tool actions.
5. `done` → daemon persists the final state; the TUI shows the goal banner;
   notifications reuse the >30s background-task path (SPEC-012 §4).

### 4.2 Edge cases & error handling
- Daemon restart mid-goal: queued/running daemon-owned records whose recorded
  PID is no longer alive become `failed` with a reason; Lens does not repeat any
  command. TUI-owned runs are not changed by daemon startup. Completed,
  cancelled, failed, and waiting-for-user records remain inspectable.
- Escalation with no client connected: daemon persists the pending intent and
  checkpoint; the user can inspect and resume it later.
- Concurrent `lens ask --goal` during an active goal → rejected with an
  `{type:'busy', executionId}` response (single active goal invariant; no queue).
- Wall-time/cost budgets apply from `EMPTY_BUDGET` overrides in the goal request.

## 5. Invariants & Business rules
- One active goal per daemon process (serial execution; queue otherwise).
- The daemon never executes commands outside `run_command` policy validation
  (SPEC-103 gate applies inside the daemon too).
- Goal lifecycle records are private per-user files and can be inspected with
  `/goals` and `lens goals [executionId]`.
- The run store preserves current tool facts, including the latest command
  output, but not the complete harness event/trace history.
- Blocking escalations pause the loop; they never auto-resolve.

## 6. UI / UX surface
- `/tasks` gains goal rows with live status + progress bar.
- TUI subscribes to daemon progress via a lightweight socket listener when a goal
  is running (`lens` TUI ↔ daemon IPC, reusing AskClient-style JSONL).
- `lens ask --resume <id> <answer>` CLI for headless confirmation.

## 7. Acceptance criteria (Given/When/Then)
- **G1**: Given `lens ask "deploy e verifica"`, When the daemon processes it, Then
  a goal run starts, `progress` events stream per turn, and a `done` event
  terminates with the final state (protocol §3).
- **G2**: Given a goal run that hits an escalation, When it ends, Then Lens
  persists `waiting-for-user`, the reason, and a serializable checkpoint; when
  the user responds, Lens restores state under the same ID and continues without
  replaying completed tool actions.
- **G3**: Given a daemon restart mid-goal, When the daemon starts again, Then a
  queued/running run is marked failed and is not executed again (no duplicate
  command side effects).
- **G4**: Given a second `lens ask --goal` while a goal is active, When it arrives,
  Then the daemon responds `{type:'busy', executionId}` and does not queue it.
- **G5**: Given `modelTurnsRemaining:3` and a longer goal, When the run exceeds
  it, Then the daemon emits a `BUDGET_EXHAUSTED` escalation carrying the state
  (budget enforcement in daemon).
- **G6**: Given an active goal, When its TUI user sends Ctrl+C or the daemon
  client disconnects, Then the active model request is aborted, an active
  `run_command` child is terminated, no later tool call is started, and the run
  ends as `ABORTED` with an explicit cancellation reason.
- **G7**: Given a goal run, When its state changes or Lens restarts, Then its
  lifecycle and progress remain inspectable by ID without rerunning the goal.

## 8. Key implementation map
| Concern | File(s) |
|---|---|
| daemon orchestrator host | `lens/src/daemon/DaemonServer.ts` (handleGoal), `lens/src/daemon/GoalRunner.ts`, `lens/src/harness/GoalExecutionService.ts` |
| protocol types | `lens/src/daemon/protocol.ts` (new) |
| checkpoint/resume | `lens/src/daemon/{GoalRunStore,DaemonServer,GoalRunner}.ts`, `harriet/src/orchestrator.ts` |
| task store integration | `lens/src/tasks/BackgroundTaskManager.ts` |
| TUI subscription | `lens/src/hooks/useDaemonProgress.ts` (new) |
| CLI/TUI resume | `lens/src/cli.ts` (`ask --resume`), `lens/src/daemon/AskClient.ts`, `lens/src/handlers/goalHandler.ts` |

## 9. Open questions / discrepancies
- Daemon runs commands in its own PTY session — the TUI's PTY (SPEC-007) and the
  daemon's must not share a shell; a dedicated `ShellManager` instance per goal
  run is required (resource question: concurrent long commands).
- `lens ask --resume` uses a single request/response socket session; full
  EventLog replay and long-lived waiting sockets remain out of scope for this
  implementation slice.
- Checkpoint validation rejects unsupported versions and recompiles predicates
  from the stored GoalSpec; checkpoint schema migration remains open.
- Security: the daemon socket is unauthenticated (SPEC-012 §5); goal execution
  inherits that trust model — acceptable for a single-user machine, documented.
- Cancellation must cover both the current model request and the child process;
  aborting only the socket or TUI wait is insufficient. This path is implemented
  with synthetic tests; live provider/socket verification remains open.

## 10. Related
- SPEC-012 (baseline daemon), SPEC-101/102/103/105 (goal loop, policy, progress),
  SPEC-104 (fix in daemon not required — REPAIR is internal to the loop).
