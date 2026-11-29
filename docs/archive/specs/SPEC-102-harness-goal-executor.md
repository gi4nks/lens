# SPEC-102: Harness Goal Executor — From Frozen Plans to Verified Goals

- **ID**: SPEC-102
- **Cluster**: Harness-Integration
- **Status**: Implemented in Lens and Harriet; durable pause/resume is available through SPEC-106 (full event-log replay remains outside the implementation)
- **Date**: 2026-08-08
- **Source**: design target; replaces SPEC-005 flow; builds on SPEC-101

## 1. Purpose
Replace the frozen `orchestration_plan` flow (SPEC-005) with a harness-driven goal
loop: the first LLM turn compiles the user's NL request into a `GoalSpec`
(deterministic predicates), then the loop executes commands via `run_command` until
the **predicates** are satisfied — not until the plan array is exhausted. Failures
trigger harness REPAIR/RECOVER instead of silently continuing or aborting.

## 2. Scope
- **In scope**: `/gpt` multi-step requests and NL auto-translation goals route into
  `Orchestrator.runTurn`; `pendingOrchestrationPlan` replaced by harness state;
  REPAIR feedback loop (stderr → next prompt), RECOVER strategy switching, loop
  breaker (sameFailureLimit), budget enforcement, DONE verification.
- Escalation checkpoints and human-response continuation with preserved facts,
  predicates, budgets, recovery context, and execution ID.
- **Out of scope**: safety policy wiring (SPEC-103), /fix (SPEC-104), task progress
  UI (SPEC-105), background execution (SPEC-106).
- **Entry points**: `/gpt "fix the failing test"`, NL lines classified as goals.

## 3. Data Model
- Reuse harness types (SPEC-101 §3): `Orchestrator`, `RunOutcome`, `GoalSpec`,
  `UserRequestIntent`.
- GoalSpec example produced by the LLM for "make the tests pass":
```json
{ "predicates": [
  { "id": "p1", "weight": 1, "op": "fact_verified", "fact": "run_command.output" }
] }
```
- Per-run budgets: `EMPTY_BUDGET` overridden to `{modelTurnsRemaining: 10,
  toolCallsRemaining: 20, repairAttemptsRemaining: 2, recoveryAttemptsRemaining: 1,
  maxWallTimeMs: 120_000, sameFailureLimit: 3}` (tunable via `/config` later).
- Fact keys from `run_command` (SPEC-101 §4.4): `run_command.output`.

## 4. Flows

### 4.1 Happy path
1. `handleGpt` (SPEC-004) detects a multi-step/executable request → builds an
   `Orchestrator` (SPEC-101 deps) and calls `runTurn({intent: query, cwd})`.
2. Turn 1: LLM proposes `goal_spec` (prompt: "describe 'done' as DSL predicates").
   Harness compiles it; invalid specs get REPAIR feedback (structured
   `{path,message,expected,actual}`) instead of failing the whole request.
3. Loop: LLM proposes `tool_call run_command {cmd}`; harness validates args
   (schema), executes via PTY, validates output (`exitCode`, `output`), records
   facts, evaluates progress `P_t`.
4. On success predicate match → `DONE` with `state.facts`; lens renders the goal
   banner (SPEC-101 §4.5) and the exit codes/output of each executed command.
5. History: every decision is appended to the harness `EventLog`; lens renders a
   condensed version into the TUI history.

### 4.2 Failure & recovery paths
- **Command fails (exit≠0)** → `run_command` returns `{exitCode:1, output:stderr}`;
  progress drops (error penalty/regression) → harness decides:
  - REPAIR (repair budget left): next prompt includes structured feedback with the
    failed command + stderr excerpt; LLM proposes a corrected command.
  - RECOVER (stagnation/repeated failure): strategy-change directive; the same
    command is not re-proposed (loop breaker via same-failure signatures).
- **Repeated identical failure** → sameFailureLimit → ESCALATE (LOOP) → lens shows
  the escalation banner with `intent.reason='LOOP'`.
- **Budget exhausted** → ESCALATE (`BUDGET_EXHAUSTED`) with the remaining state;
  user response resumes from a persisted checkpoint with a bounded additional
  budget.
- **LLM produces garbage / `reply`** → harness no-op streak → ESCALATE
  (`NO_ACTION`) after `sameFailureLimit` consecutive non-actionable proposals.

## 5. Invariants & Business rules
- "Done" is ALWAYS predicate-verified by the harness — the LLM cannot declare
  success (harness invariant).
- Every executed command passes `run_command` inputSchema validation first
  (no unvalidated shell writes from the harness path).
- The LLM never decrements budgets, marks goals satisfied, or rewrites facts.
- The old y/n plan confirmation is replaced by: (a) goal spec acceptance banner +
  (b) per-command execution visible in the TUI — user can interrupt with Ctrl+C
  (sends signal through the active PTY, commandHandler.ts:13-20).
- Wall-clock and cost budgets apply per orchestrated run.
- Resuming an escalation rehydrates the current execution state and does not
  replay completed tool actions; interrupted active runs remain fail-closed.

## 6. UI / UX surface
- `[Goal] compiled: 2 predicates` system entry at flow start.
- Per-command entries `❯ <cmd>` (reuse existing rendering) + exit code chips.
- Progress line: `[Progress] STRONG_PROGRESS (score 0.8)` after each tool result.
- Recovery line: `[Recovery] strategy change: <reason>`.
- Escalation banner with intent details (SPEC-101 §4.5).

## 7. Acceptance criteria (Given/When/Then)
- **G1**: Given `/gpt "crea un progetto vite"` and a compiled GoalSpec, When the
  loop runs, Then commands execute via `run_command` and the run returns DONE only
  when the predicates evaluate true (never on plan exhaustion).
- **G2**: Given a failing first command (exit≠0) with repair budget, When the loop
  continues, Then the next LLM turn's context contains the structured validation
  feedback with the stderr excerpt (harness REPAIR path).
- **G3**: Given the same failing command proposed `sameFailureLimit` times, When
  the loop runs, Then it escalates with `intent.reason === 'LOOP'` and the command
  is not executed a further time (harness loop breaker).
- **G4**: Given an LLM that only returns `reply`, When the loop runs, Then after
  `sameFailureLimit` turns it escalates with `NO_ACTION` and the turn budget is
  NOT the reason (harness no-op detection).
- **G5**: Given an invalid GoalSpec (unbound fact), When turn 1 compiles it, Then
  the harness returns structured REPAIR feedback and the run does not abort
  (harness compiler REPAIR path).
- **G6**: Given `modelTurnsRemaining:3` and a goal needing 5 turns, When the loop
  runs, Then it escalates with `BUDGET_EXHAUSTED` carrying the current state
  (budget enforcement).
- **G7**: Given an escalated run with a completed tool action, When it is resumed
  from a JSON-serialized checkpoint with a human response, Then it continues with
  the same execution ID, retains the verified tool facts, and does not execute
  the completed tool again.

## 8. Key implementation map
| Concern | File(s) |
|---|---|
| orchestrated /gpt routing | `lens/src/handlers/gptHandler.ts` (replaces 82-93) |
| orchestrator instance + deps | `lens/src/harness/` (SPEC-101) |
| run_command tool | `lens/src/harness/shell-tool.ts` |
| goal prompt (NL → GoalSpec) | `lens/src/harness/adapter.ts` (PROPOSAL_INSTRUCTIONS) |
| old plan flow removal | `lens/src/engine/OrchestrationEngine.ts`, `commandHandler.ts` (42-64) |
| outcome rendering | `lens/src/harness/outcome-view.ts` |
| harness loop/checkpoint | `harriet/src/orchestrator.ts` (runTurn, ExecutionCheckpoint) |

## 9. Open questions / discrepancies
- **Extra LLM turn**: the goal_spec turn costs one additional model call per
  orchestrated flow. Mitigation options: (a) accept it (goal once per task);
  (b) add a bundled `{type:'goal_spec', tool_call}` proposal shape to harness —
  requires a small harness extension, tracked as a follow-up.
- Predicate expressiveness today: `run_command.output` is a single fact key
  (whole output string). `fact_equals` on output substrings requires a
  harness `contains`-style operator or a lens-side fact extraction tool
  (e.g. `grep_output`) — open question, do not invent an operator in harness
  without a spec amendment.
- Interrupt semantics: Ctrl+C during an interactive harness goal cancels the
  goal's AbortSignal rather than signaling the shell PTY. The same signal must
  abort provider streaming and terminate an active child process. Non-goal shell
  commands continue to receive `\x03` through the existing PTY signal path.
- Commands with side effects (idempotent:false) are retried by harness only when
  the tool declares `retryPolicy`; lens must NOT set retryPolicy on `run_command`
  by default (avoid double side effects).

## 10. Related
- SPEC-005 (replaced), SPEC-101 (architecture), SPEC-104 (shared REPAIR
  machinery), SPEC-106 (same loop in the daemon).
