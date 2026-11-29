# SPEC-105: Harness Task & Progress State — Deterministic Task Signals

- **ID**: SPEC-105
- **Cluster**: Harness-Integration
- **Status**: Draft
- **Date**: 2026-08-08
- **Source**: design target; upgrades SPEC-009 TaskTracker + SPEC-008 progress display

## 1. Purpose
TaskTracker's heuristics (branch/idle/patterns, SPEC-009) stay for task
segmentation, but the *progress signal inside a task* becomes deterministic:
harness `ProgressState` (STRONG_PROGRESS/PROGRESS/NEUTRAL/STAGNATION/REGRESSION/
LOOP) and the goal predicates drive what the TUI shows and what gets injected
into prompts. The heuristic `isActive` flag is replaced by predicate-based
satisfaction where an orchestrated goal exists.

## 2. Scope
- **In scope**: exposing harness progress in the store (`lastProgress`), progress
  line in the TUI, TaskTracker task boundaries retained but enriched with
  harness state, memory classes (harness MemoryStore) for task-relevant facts.
- **Out of scope**: replacing TaskTracker segmentation heuristics entirely,
  cross-task memory persistence, the goal loop itself (SPEC-102).
- **Entry points**: any harness run (SPEC-102/104/106); direct-shell commands keep
  the heuristic path.

## 3. Data Model
- New store slice: `harnessState: { lastProgress?: {status, score, components},
  goal?: {satisfiedGoals, missingGoals}, recovery?: {level, reason} }`
  (extend `AppState`, store/index.ts).
- Harness `ProgressState` (harness types.ts): `{status, score, components}`;
  `ProgressStatus` union.
- Harness `MemoryStore` + `retentionScore` (harness memory/memory.ts) map to lens
  memory classes: failed command → `TOOL_RESULT`/`DECISION`, user constraints →
  `CONSTRAINT`, preferences from NL → `PREFERENCE`.
- TaskTracker `TaskContext` stays (SPEC-009 §3) with an added
  `goalProgress?: ProgressStatus`.

## 4. Flows

### 4.1 Happy path
1. A harness run completes a turn → lens reads the outcome state and stores
   `lastProgress` (from `state.progress`) + `satisfiedGoals`/`missingGoals`.
2. TUI renders the progress line after each tool result (SPEC-102 §6).
3. TaskTracker.processCommand (SPEC-009) continues segmenting tasks; when a
   harness goal is active, the task's `isActive` is derived from
   `missingGoals.length > 0` instead of heuristic end patterns.
4. Prompt injection: the /gpt system prompt (SPEC-004) gains a deterministic
   `# progress` block from harness state (status + score + satisfied/missing
   predicates) when a goal is active.
5. Memory: harness `MemoryStore` entries are written for task-relevant facts
   (verified facts from `run_command`); lens `memory_entries` remain the
   failure-recall channel (SPEC-009).

### 4.2 Edge cases & error handling
- No active harness goal → progress block omitted; TaskTracker heuristics are
  the only signal (backward compatible).
- STAGNATION/LOOP status → TUI renders the warning + the recovery reason; the
  user can interrupt (Ctrl+C) or let RECOVER switch strategy.
- REGRESSION → banner explaining verified state was lost (facts removed).
- `retentionScore` gates which memory entries enter context (thresholds:
  >0.80 always, 0.50-0.80 if budget, <0.20 omit — harness doc §7).

## 5. Invariants & Business rules
- Progress status is computed by the harness, never by the model or the UI.
- Task boundaries (segmentation) may be heuristic; progress inside a goal is
  always deterministic.
- The heuristic `isActive` must not contradict an active goal: goal presence wins.
- Memory retention follows harness scoring; lens failure-recall is untouched.

## 6. UI / UX surface
- Progress line: `[Progress] <STATUS> (score <n>)` with a compact component
  breakdown on request (`/progress` or expandable entry).
- Goal line: `[Goal] satisfied p1 · missing p2` (live).
- Recovery line: `[Recovery] <reason>` with level badge (`level 2`).

## 7. Acceptance criteria (Given/When/Then)
- **G1**: Given a harness run that just satisfied predicate `p1`, When the store
  updates, Then `harnessState.goal.satisfiedGoals` contains `p1` and the TUI goal
  line reflects it (SPEC-105 store contract).
- **G2**: Given an active goal with `missingGoals.length > 0`, When TaskTracker
  would otherwise mark the task inactive via an end pattern, Then the task stays
  active (goal presence wins, §5).
- **G3**: Given `progress.status === 'STAGNATION'`, When the turn completes, Then
  the TUI renders a stagnation warning with the recovery reason (SPEC-105 §4.2).
- **G4**: Given no active goal, When the /gpt prompt is built, Then no `# progress`
  block is injected and TaskTracker heuristics behave exactly as SPEC-009
  (backward compatibility).
- **G5**: Given a memory entry with `retentionScore < 0.20`, When the context is
  compiled, Then the entry is omitted (harness retention thresholds).

## 8. Key implementation map
| Concern | File(s) |
|---|---|
| store extension | `lens/src/store/` (new harness slice) |
| progress rendering | `lens/src/harness/outcome-view.ts` + history entry renderer |
| task/goal interplay | `lens/src/modules/TaskTracker.ts` (add goalProgress) |
| prompt injection | `lens/src/handlers/gptHandler.ts` (system prompt builder) |
| memory classes | `lens/src/harness/` → `harness/src/memory/memory.ts` |

## 9. Open questions / discrepancies
- TaskTracker runs per command completion (useShellEvents.ts:283) with `exitCode`
  only; feeding it harness state requires the harness outcome to flow into the
  same hook — wiring point is clear but touches the hot path (perf note).
- `retentionScore` uses `createdAt`/`lastAccessedAt` — lens has no access-time
  tracking for memory entries today (only hit_count); either map
  `lastAccessedAt ← bumpMemoryHit` time or accept a degraded recency signal
  (open question).
- Whether heuristic task END patterns (git commit/push…) should be ignored
  entirely during an active goal is a UX decision: today they mark
  `isActive:false` even mid-goal (SPEC-009 §4.2).

## 10. Related
- SPEC-009 (baseline heuristics), SPEC-102 (progress source), SPEC-101
  (architecture), SPEC-106 (progress in background runs).
