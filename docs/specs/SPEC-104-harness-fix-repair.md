# SPEC-104: Harness REPAIR — Structured /fix & Failure Loop-Breaking

- **ID**: SPEC-104
- **Cluster**: Harness-Integration
- **Status**: Implemented — 2026-08-08
- **Date**: 2026-08-08
- **Source**: design target; upgrades SPEC-008 fix flow via SPEC-101

## 1. Purpose
Today `/fix` asks the LLM to explain a failed command from free text, and every
failed command triggers an LLM fix call with no budget or loop protection
(SPEC-008 §9). With harness, failures become typed `FailureRecord`s with
signatures; `/fix` becomes a REPAIR turn with structured validation feedback, and
the same-failure loop breaker prevents repeating the identical broken command.

## 2. Scope
- **In scope**: `handleFix` rewired to a harness REPAIR session seeded from the
  last failure (HistoryManager + LensDB, SPEC-010), typed failure records,
  `sameFailureLimit` enforcement in the fix loop, structured feedback in the
  prompt, fix persistence back into `memory_entries.fix_command` (SPEC-009).
- **Out of scope**: goal-level orchestration (SPEC-102), background fix runs
  (SPEC-106), semantic failure clustering.
- **Entry points**: `/fix`, the automatic post-failure fix flow
  (useShellEvents.ts:310-338).

## 3. Data Model
- Harness `FailureRecord`: `{id, type: TRANSIENT_ERROR|INVALID_ARGUMENT|SEMANTIC|…,
  tool, signature, reason, timestamp}` (harness types.ts).
- `failureSignature = hash({type, tool, normalizedFields})`
  (harness progress/signatures.ts).
- Source of truth for the last failure: `HistoryManager.readLastN(20)` →
  first non-zero exitCode record (fixHandler.ts:7-8) + `lensDB.lastOutput(command)`
  for the output (SPEC-010).
- Fix persistence: existing `memory_entries` (`fix_command`) stays the recall
  channel (SPEC-009).

## 4. Flows

### 4.1 Happy path
1. `/fix` → resolve last failed command + output (existing read, fixHandler.ts:7-15).
2. Build a **one-shot harness session**: seed the failed command as a failure
   record, start an orchestrator with `run_command` + the LLM adapter
   (SPEC-101), and run REPAIR turns:
   - Turn 1 prompt: `mode: REPAIR`, `failure: {type, signature, reason}`,
     `directives: fix the failed call, do not repeat the invalid argument`,
     plus the stderr excerpt (harness buildRecoveryContext).
   - LLM proposes a corrected `run_command`; harness validates, executes, checks
     the exit code; success → DONE (exit 0 fact) and the fix is saved to
     `memory_entries.fix_command`.
3. Render the fixed command as the `aiFixSuggestion` so `F` still applies it
   (Keymap.ts:22), and surface the failure signature in the history line
   (`[Fix] npm install → ECONNREFUSED (TRANSIENT_ERROR, sig #a1b2)`).

### 4.2 Edge cases & error handling
- Same fix proposed twice → harness same-failure signature match → RECOVER with
  "forbid repeating the failed strategy" directive (no silent retry loop).
- `sameFailureLimit` reached → ESCALATE `LOOP`; lens shows "same failure repeated
  N times — trying a different approach or ask the user" instead of burning tokens.
- No failed command → existing message `[Fix] No failed command found in recent
  history` (fixHandler.ts:10-12) stays.
- The automatic post-failure flow (useShellEvents.ts:310-338) routes through the
  same REPAIR machinery instead of the ad-hoc `FIX_COMMAND:` regex
  (SPEC-ISSUE-004 resolved).
- Provider errors → existing `[Error]` handling; failure record still persisted.

## 5. Invariants & Business rules
- A failure record is created for every non-zero exit in orchestrated flows; the
  direct-shell path derives it from HistoryManager (no double bookkeeping).
- Fix attempts are budgeted: `repairAttemptsRemaining` (default 2) per fix
  session — no unbounded LLM calls per failure (SPEC-008 §9 gap closed).
- The same command signature cannot be retried beyond `sameFailureLimit` without
  a strategy change.
- Successful fixes are persisted to `memory_entries` so future failures recall
  them (SPEC-009 unchanged).

## 6. UI / UX surface
- `/fix` output: `[Fix] analyzing failure …` → structured REPAIR banner →
  proposed command rendered as the pending fix (F key).
- Failure chips in history: `[sig #<short>] <type>`.
- Loop-breaker banner when escalation fires.

## 7. Acceptance criteria (Given/When/Then)
- **G1**: Given a last failed command `npm install` with exit 1 and output
  `ECONNREFUSED`, When `/fix` runs, Then the REPAIR prompt contains the failure
  type/signature and the stderr excerpt, and the run executes at most
  `repairAttemptsRemaining` corrected commands (budget).
- **G2**: Given the LLM proposes the exact same failing command twice, When the
  fix loop runs, Then the second proposal matches the same-failure signature and
  the harness switches strategy instead of re-executing (loop breaker).
- **G3**: Given `sameFailureLimit=3` and 3 identical failed proposals, When the
  loop runs, Then it escalates with `intent.reason === 'LOOP'` and no further
  tool call executes.
- **G4**: Given a successful fix (exit 0), When the loop completes, Then
  `memory_entries` gains a row with `fix_command` for the original failing
  command (recall channel updated).
- **G5**: Given no failed command in the last 20 history records, When `/fix`
  runs, Then the existing "no failed command" message is shown and no LLM call
  happens (fixHandler.ts:10-12).

## 8. Key implementation map
| Concern | File(s) |
|---|---|
| fix handler rewrite | `lens/src/handlers/fixHandler.ts` |
| failure source | `lens/src/history/HistoryManager.ts` (readLastN), `lens/src/db/LensDB.ts` (lastOutput) |
| REPAIR session | `lens/src/harness/` (SPEC-101 deps), `harness/src/recovery/controller.ts`, `harness/src/recovery/directives.ts` |
| loop breaker | `harness/src/progress/progress-engine.ts` (LOOP), `harness/src/recovery/budgets.ts` (sameFailure) |
| fix persistence | `lens/src/db/LensDB.ts` (saveMemory), `lens/src/plugins/built-in/memory-plugin.ts` |
| auto-fix on failure | `lens/src/hooks/useShellEvents.ts` (310-338 replaced) |

## 9. Open questions / discrepancies
- The direct-shell auto-fix (useShellEvents.ts:317-323) currently fires an LLM
  call with NO budget on EVERY failure — SPEC-104 replaces it, but the trigger
  condition ("only when not already inside a harness flow") must be defined to
  avoid double fix loops.
- Failure typing for shell commands is coarse today: exit≠0 is recorded, but the
  type (TRANSIENT vs SEMANTIC vs INVALID_ARGUMENT) must be inferred from output
  patterns (timeout/503 → TRANSIENT; "command not found" → INVALID_ARGUMENT;
  else SEMANTIC). Classification rules belong in the lens policy plugin
  (SPEC-103 §8) — open question on the exact pattern set.
- Memory recall (SPEC-009) can short-circuit REPAIR: if `findMemoryMatch` finds a
  stored fix, lens should propose it FIRST and only call the LLM on failure of
  that fix (cost saving) — design decision pending.

## 10. Related
- SPEC-008 (baseline auto-fix), SPEC-009 (memory recall), SPEC-102 (shared
  REPAIR machinery), SPEC-103 (policy plugin), SPEC-101 (adapter).
