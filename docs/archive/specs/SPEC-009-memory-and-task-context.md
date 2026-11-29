# SPEC-009: Memory & Task Context — Error Recall, Heuristic Task Tracking, Proactive Suggestions

- **ID**: SPEC-009
- **Cluster**: Core
- **Status**: Draft
- **Date**: 2026-08-08
- **Source**: reverse-engineered from code (files listed in §8)

## 1. Purpose
Three cross-command context mechanisms: (1) the **memory plugin** recalls past
failures (`memory_entries`) and surfaces the previously saved fix; (2) the
**TaskTracker** infers the current working task heuristically and injects it into
AI prompts; (3) the **proactive suggestions** engine proposes the natural next
command after common patterns (git add → commit, npm test → build, …).

## 2. Scope
- **In scope**: `memory-plugin.ts` (onOutput save + recall), `LensDB.memory_entries`
  (schema, saveMemory, findMemoryMatch, bumpMemoryHit), `TaskTracker` (task
  segmentation heuristics, `getTaskContextString`), `PROACTIVE_SUGGESTIONS` +
  `getProactiveSuggestion`, proactive-suggestions plugin (onSuggest).
- **Out of scope**: semantic/embedding memory search (SPEC-ISSUE-008), persistent
  task store (task context is in-memory only), harness memory classes (SPEC-105).
- **Entry points**: every command completion (onOutput), every `/gpt` prompt
  (task context injection), suggestions bar.

## 3. Data Model
- `memory_entries` (LensDB.ts:63-75): `{id, command, error_output(≤2000), fix_command,
  category('ERROR'), cwd, timestamp, hit_count}`.
- `ProactiveSuggestion = { trigger: RegExp; successOnly?: boolean; suggest; description }`
  (LensDB.ts:27-32); 16 rules hard-coded (LensDB.ts:251-269).
- `TaskContext = { label, gitBranch, commands[], startTime, isActive }`
  (TaskTracker.ts:15-22); singleton `taskTracker` (TaskTracker.ts:164).
- Heuristic constants: `IDLE_THRESHOLD_MS=5min` (TaskTracker.ts:23),
  `TASK_END_PATTERNS` 11 regexes, `NEW_TASK_PATTERNS` 3 regexes (TaskTracker.ts:55-73).

## 4. Flows

### 4.1 Happy path
1. **Memory save**: failed command (`exitCode !== 0`) → `lensDB.saveMemory({command,
   error_output, cwd})` (memory-plugin.ts:10-17). The AI-fix flow ALSO saves
   `fix_command` (useShellEvents.ts:331-336).
2. **Memory recall**: `findMemoryMatch(command, output)` — first-2-tokens LIKE scan
   of the 5 most-hit candidates, then keyword-overlap scoring (threshold 0.15,
   <3 keywords → most frequent) (LensDB.ts:206-237). On hit with a fix:
   `[Memory] You already had this error. The fix was: …` + `bumpMemoryHit`
   (memory-plugin.ts:19-26).
3. **Task segmentation**: `taskTracker.processCommand(cmd, cwd, exitCode)` after every
   command (useShellEvents.ts:283) — new task on idle>5min / project change /
   NEW_TASK_PATTERNS / first command; end on TASK_END_PATTERNS (TaskTracker.ts:82-129).
4. **Prompt injection**: `getTaskContextString()` → `taskBlock` appended to /gpt
   prompts (gptHandler.ts:26-27).
5. **Proactive suggestions**: `getProactiveSuggestion(command, exitCode)` first
   matching rule; `successOnly` rules skip failed commands (LensDB.ts:272-280);
   plugin returns the suggestion; up to 2 plugin suggestions rendered
   (useShellEvents.ts:352-358).

### 4.2 Edge cases & error handling
- `findMemoryMatch` with <3 error keywords returns the most frequent candidate
  without scoring (LensDB.ts:218).
- No candidates → null; score ≤ 0.15 → null (LensDB.ts:236).
- `getProjectName` walks up ≤5 levels for package.json/go.mod/…/.git
  (TaskTracker.ts:38-52); `getGitBranch` is best-effort `git rev-parse`
  (TaskTracker.ts:25-36).
- Task end patterns (git commit/push, build, deploy…) CLOSE the current task by
  STARTING a new one (TaskTracker.ts:104-113) — the old task is replaced, not
  marked inactive. With `goalActive` (SPEC-105) the task continues instead.

## 5. Invariants & Business rules
- Memory entries are only created for FAILED commands (exitCode !== 0).
- `error_output` is capped at 2000 chars; `fix_command` optional.
- Task context is in-memory only — lost on restart (no persistence).
- Suggestions never auto-execute; they are informational.

## 6. UI / UX surface
- Memory recall: system history entry starting with `[Memory]`.
- Suggestions: `[Plugin] <description>: <cmd>` system entries (max 2)
  (useShellEvents.ts:354-357).
- Task context is invisible to the user except via AI prompt behavior.

## 7. Acceptance criteria (Given/When/Then)
- **G1**: Given a failed `npm install` with output containing `ECONNREFUSED`, When
  `findMemoryMatch` runs against a stored entry with the same first-2 tokens and
  overlapping keywords, Then it returns the entry and the plugin shows the
  `[Memory]` recall (LensDB.ts:206-237; memory-plugin.ts:19-26).
- **G2**: Given `git add .` succeeding, When `getProactiveSuggestion` runs, Then it
  returns `{suggest:'git commit'}` (LensDB.ts:252).
- **G3**: Given a `successOnly` rule and a failing command, When the suggestion scan
  runs, Then the rule is skipped (LensDB.ts:273-277).
- **G4**: Given idle time > 5 min and a new command, When `processCommand` runs,
  Then a new task starts with the command in `commands[]` (TaskTracker.ts:95-113).
- **G5**: Given `git commit` runs inside an active task WITHOUT an active goal,
  When `processCommand` runs, Then a NEW task starts (the previous one closes);
  with `goalActive=true` the current task continues instead (TaskTracker.ts:104-113; SPEC-105).

## 8. Key implementation map
| Concern | File(s) |
|---|---|
| memory table + scoring | `src/db/LensDB.ts` (63-75, 189-242) |
| memory plugin | `src/plugins/built-in/memory-plugin.ts` |
| task heuristics | `src/modules/TaskTracker.ts` |
| proactive rules | `src/db/LensDB.ts` (251-280), `src/plugins/built-in/proactive-suggestions-plugin.ts` |

## 9. Open questions / discrepancies
- Memory recall uses token-overlap on the first 2 tokens only
  (LensDB.ts:207-212) — `git checkout fix/foo` vs `git checkout fix/bar` collide;
  fix suggestions are attached to the raw command text, not parameterized.
- `fix_command` is saved by the AI-fix flow (useShellEvents.ts:331-336) but the
  memory plugin only RECALLS it — nothing periodically refreshes stale fixes; a bad
  fix stays in memory forever (hit_count grows).
- TaskTracker heuristics are purely regex/time-based: a long `npm test` that fails
  does not extend the task; branch switches without `git switch` (e.g. `git stash`)
  are invisible. SPEC-105 replaces the progress signal with harness predicates.
- Task context string truncates recent commands to 5 and total to 10
  (TaskTracker.ts:137-145) — undocumented cap.
- Proactive suggestions cover git/npm/docker/terraform only; no user-defined rules.

## 10. Related
- SPEC-008 (feeds failures + fixes), SPEC-004 (task context injection), SPEC-011
  (plugin hooks), SPEC-105 (target: harness MemoryStore + progress-driven tasks).
  Tests: none for memory/task/proactive logic.
