# SPEC-008: Command Lifecycle — Output Capture, Errors & Post-Exec Hooks

- **ID**: SPEC-008
- **Cluster**: Core
- **Status**: Draft
- **Date**: 2026-08-08
- **Source**: reverse-engineered from code (files listed in §8)

## 1. Purpose
Every shell command goes through a deterministic post-exec lifecycle driven by the
OSC 9001 exit code: flush buffered output (throttled 50ms, spilled to disk after 500
lines), persist history + DB, extract error lines, optionally ask the LLM for a fix,
run plugin `onOutput`/`onSuggest` hooks, update TaskTracker and save session state.

## 2. Scope
- **In scope**: `useShellEvents` data pipeline (throttle, prompt stripping, spill),
  `onExitCode` handler (persist, error extraction, AI fix suggestion, plugin
  dispatch, task tracker, session save), echo-line suppression, output capture caps.
- **Out of scope**: the AI fix suggestion's provider mechanics (SPEC-003), memory
  plugin internals (SPEC-009), SessionRecovery (SPEC-010).
- **Entry points**: `shell.write(cmd+'\r')` from any shell execution path; events
  from ShellManager (SPEC-007).

## 3. Data Model
- Flush policy constants (useShellEvents.ts:26-28): `FLUSH_INTERVAL_MS=50`,
  `MAX_HISTORY_LINES=500`, spill dir `~/.lens/spill/<sessionId>/<ts>.log`.
- `historyManager.append({userInput, mode:'shell', executedCommand, exitCode})`
  (useShellEvents.ts:268; SPEC-010).
- `lensDB.append({command, output(-4000), exit_code, cwd, timestamp, embedding})`
  (useShellEvents.ts:285-292; SPEC-010).
- Error extraction regex: `error|fail|not found|denied|refused|…` (useShellEvents.ts:296).
- Fix prompt: `FIX_COMMAND: <command>` contract (useShellEvents.ts:311-315,326).
- Plugin context: `{command, exitCode, output(-2000), cwd, history}` (useShellEvents.ts:344-350).

## 4. Flows

### 4.1 Happy path
1. `onData` accumulates lines; first non-empty line matching the submitted command
   (echo) is skipped (useShellEvents.ts:147-157); prompt lines are extracted into
   `session.shellPrompt`; other lines go to `pendingLinesRef` (≤500) and the spill
   stream beyond (useShellEvents.ts:159-193).
2. `setInterval(50ms)` flushes pending lines into the store via `addHistoryBatch`
   (useShellEvents.ts:119-127).
3. `onExitCode(code)`: flush remaining lines, close spill, clear busy, strip prompt
   from buffered output (useShellEvents.ts:216-265).
4. Redact command/output fields, append HistoryManager JSONL, embed the redacted
   command (best-effort), update TaskTracker with the redacted command, then
   append redacted command/output plus embedding to LensDB.
5. `code !== 0`: extract up to 5 error lines → system history entry
   `⚠️ …` (useShellEvents.ts:294-308); AI fix prompt → regex `FIX_COMMAND: …` →
   `setAiFixSuggestion(fixCmd)` + `lensDB.saveMemory({…, fix_command})`
   (useShellEvents.ts:310-338). `code === 0` → `setAiFixSuggestion(null)` (line 339-341).
6. Plugin hooks: `dispatchOutput(ctx)` (memory plugin saves errors), `dispatchSuggest`
   → up to 2 suggestions rendered `[Plugin] desc: cmd` (useShellEvents.ts:343-358).
7. `lastShellCmdRef.current = null`; `saveSessionState(...)` (useShellEvents.ts:360-365).

### 4.2 Edge cases & error handling
- Embedding provider failure → caught, `embeddingBuffer` stays undefined.
- Leading-space commands are omitted from command and JSONL history. Credential
  values are redacted before session, SQLite, JSONL, embedding, and plugin
  history paths.
- AI fix call failure → swallowed by try/catch (useShellEvents.ts:338) — no error UI.
- Output > 4000 chars truncated for DB, > 2000 for fix prompt and plugin ctx
  (useShellEvents.ts:287,313,347).
- Echo suppression only applies to the FIRST line and only for the exact trimmed
  command (useShellEvents.ts:149-157).
- Stale session output ignored (`activeSessionId !== store.activeSessionId` guard,
  useShellEvents.ts:136).

## 5. Invariants & Business rules
- Every completed shell command is persisted to HistoryManager (JSONL) and LensDB
  (SQLite) with its exit code, after contextual credential redaction.
- Failed commands trigger: error summary + AI fix attempt + memory plugin + session
  save. No step is skipped on failure.
- Output capture is capped (500 in-TUI lines, spill beyond) — the TUI never holds
  unbounded output.
- The AI fix suggestion is always ONE command extracted via `FIX_COMMAND:` regex.

## 6. UI / UX surface
- Error banner: `⚠️ <errorLines joined by |>` (max 5 lines) (useShellEvents.ts:303-308).
- Fix suggestion: `setAiFixSuggestion` drives the pending-fix UI; `F` key applies it
  (`fix-apply` action, Keymap.ts:22, InputEngine.ts:148-156).
- Spill notice: `[Output truncated — showing last 500 lines. Full log: <path>]`
  (useShellEvents.ts:182-185).

## 7. Acceptance criteria (Given/When/Then)
- **G1**: Given a command that prints 600 lines, When it completes, Then only 500
  lines appear in the TUI history and the rest goes to a spill file with a truncation
  notice (useShellEvents.ts:174-193).
- **G2**: Given a failing command with output containing `npm ERR!`, When
  `onExitCode(1)` runs, Then an error-summary system entry contains the extracted
  line (useShellEvents.ts:294-308).
- **G3**: Given a failing command and an LLM response `FIX_COMMAND: npm install`,
  When the fix flow runs, Then `aiFixSuggestion === 'npm install'` and a memory
  entry with `fix_command` is saved (useShellEvents.ts:326-337).
- **G4**: Given a successful command, When `onExitCode(0)` runs, Then
  `aiFixSuggestion` is null and the memory plugin skips saving (useShellEvents.ts:339-341, SPEC-009).
- **G5**: Given a command whose output ends with the shell prompt, When the output
  is captured, Then the prompt line is stripped before persistence (useShellEvents.ts:257-265).

## 8. Key implementation map
| Concern | File(s) |
|---|---|
| data pipeline + flush + spill | `src/hooks/useShellEvents.ts` (119-208) |
| exit-code lifecycle | `src/hooks/useShellEvents.ts` (216-366) |
| prompt stripping | `src/pty/PromptParser.ts` |
| persistence | `src/history/HistoryManager.ts`, `src/db/LensDB.ts` |

## 9. Open questions / discrepancies
- Embeddings are computed for EVERY command synchronously before DB append
  (useShellEvents.ts:273-280) — a slow `embed()` delays the whole post-exec
  pipeline; the result is stored but never queried (SPEC-ISSUE-008).
- The AI fix flow runs an LLM call on EVERY failed command with NO budget/throttle
  (useShellEvents.ts:317-323) — a repeated failing command (e.g. retry loop) burns
  tokens per failure; there is no same-failure loop detection
  (SPEC-ISSUE-004-adjacent).
- `FIX_COMMAND:` extraction (useShellEvents.ts:326) is single-regex — a model that
  wraps the command in backticks or adds prose breaks the contract silently
  (SPEC-ISSUE-004).
- Echo suppression compares the cleaned line to `cmd` exactly
  (useShellEvents.ts:151-156) — commands with globs/quoting are rarely suppressed,
  so the echoed command often appears twice in history.
- `historyManager.append` for shell mode stores `executedCommand` = the original
  line even when plugins rewrote it (`expandedCmd` is what's written,
  commandHandler.ts:129-134) — history records the pre-plugin command.

## 10. Related
- SPEC-003 (embed/fix providers), SPEC-007 (event source), SPEC-009 (memory plugin
  consumes output), SPEC-010 (persistence), SPEC-104 (target: /fix via harness
  REPAIR), SPEC-105 (target: TaskTracker fed by harness progress).
  Tests: none direct; plugin handler tests cover parts of the dispatch chain.
