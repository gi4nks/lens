# SPEC-010: Persistence & Recovery — LensDB, History JSONL, Session Restore

- **ID**: SPEC-010
- **Cluster**: Persistence
- **Status**: Draft
- **Date**: 2026-08-08
- **Source**: reverse-engineered from code (files listed in §8)

## 1. Purpose
Lens persists three kinds of state: (1) `~/.lens/history.db` (better-sqlite3, WAL,
commands + FTS5 + memory_entries), (2) `~/.lens_history.jsonl` (append-only AI/NLP/
shell records with secret redaction), (3) `~/.lens/session.json` (TUI session
snapshot for crash recovery). HistoryManager also bootstraps from the native shell
history (zsh/fish/bash) on first run.

## 2. Scope
- **In scope**: `LensDB` (schema, append+FTs sync, cleanup cap 10k, search/searchFts,
  recent/withEmbeddings/byId/lastOutput, memory entries), `HistoryManager` (append
  with redaction, readLastN tail-read, loadCommandHistory, bootstrapFromShell +
  per-shell parsers), `SessionRecovery` (save/load/checkCrashRecovery/clear).
- **Out of scope**: AI conversation history beyond the retained/sanitized session
  transcript, harness EventLog and goal lifecycle records (SPEC-101+).
- **Entry points**: every command completion (SPEC-008), /gpt & /fix (SPEC-004/008),
  `/history` search, app start (crash check), clean exit.

## 3. Data Model
- `commands` (LensDB.ts:51-61): `{id, command, output, exit_code, cwd, timestamp,
  embedding BLOB}` + `commands_fts` virtual table (command, output; unicode61,
  content-backed) (LensDB.ts:78-85).
- `memory_entries` (LensDB.ts:63-75): see SPEC-009.
- `HistoryRecord` (HistoryManager.ts:8-15): `{timestamp, userInput, mode:
  'shell'|'ai'|'nlp', modelResponse?, executedCommand?, exitCode?}`.
- `SessionState` (SessionRecovery.ts:17-23): `{pid, sessions[], activeSessionId,
  commandHistory[], timestamp}`; `MAX_HISTORY=1000` per session slice
  (SessionRecovery.ts:8).
- Redaction: context-aware secret assignment/option/header/URL and private-key
  patterns replace secret values before persistence; leading-space commands keep
  the zsh hidden-history behavior (`HistoryManager.ts`).

## 4. Flows

### 4.1 Happy path
1. **DB init**: mkdir + open WAL + create tables/indexes/FTS + ALTER for legacy
   `embedding` column (LensDB.ts:42-92).
2. **Append**: insert row + mirror into FTS via `last_insert_rowid()`; cleanup when
   count > 10_000 (delete oldest 1000, both tables) (LensDB.ts:94-120).
3. **History append**: redact secret values in user input, executed commands,
   model responses, SQLite command/output and error memories, session transcript,
   and the provider embedding input; omit leading-space commands; JSONL append.
   (HistoryManager.ts:36-44).
4. **Tail read**: `readLastN(n)` reads `n*1024` bytes from the END of the file and
   parses backwards, skipping a partial first line (HistoryManager.ts:47-80).
5. **Bootstrap**: on first run, parse `.zsh_history` (`: ts:duration;cmd`) /
   fish (`- cmd:`) / `.bash_history`, take last 200, skip sensitive, append
   (HistoryManager.ts:104-135,140-169).
6. **Session save**: coalesce rapid command/session updates for 250 ms, then
   atomically rename a mode-0600 snapshot of up to 1000 entries per session
   (SessionRecovery.ts; useShellEvents.ts).
7. **Crash recovery**: `checkCrashRecovery()` — stale if >1h; alive-PID check via
   `process.kill(pid,0)`, <30s fresh timestamp ⇒ still running; else restore
   (SessionRecovery.ts:80-100).

### 4.2 Edge cases & error handling
- FTS query failure → LIKE fallback (LensDB.ts:158-161); query sanitized to
  `[\w\s-]` (LensDB.ts:145).
- Redaction is applied at append time; readLastN trusts stored records.
- Session save/load failures are silent (best-effort) (SessionRecovery.ts:58-60,71-73).
- Bootstrap runs only when the JSONL does not exist (HistoryManager.ts:105).
- `/history clear confirm` removes Lens command/output, AI, error-memory, and
  session histories after an explicit confirmation; native shell history and
  goal lifecycle records are separate.

## 5. Invariants & Business rules
- History rows are immutable after insert except memory hit_count; `/history
  clear confirm` explicitly deletes command/output records, error memories, the
  JSONL, and visible/recovered session history.
- Secret values in assignments, named options, authorization/API-key headers,
  credential-bearing URLs, and PEM private-key blocks are redacted before disk.
  Commands beginning with a space remain omitted under the zsh convention.
- Session state is best-effort: recovery failures never block startup.

## 6. UI / UX surface
- `/history [query]` — fuzzy/semantic search over the DB (AGENTS.md route map).
- Crash restore dialog on startup when `checkCrashRecovery()` returns a state.

## 7. Acceptance criteria (Given/When/Then)
- **G1**: Given a `HistoryRecord` with `userInput:'export API_KEY=123'`, When
  `append` runs, Then the stored record retains the command but replaces the
  secret value with `[REDACTED]`; benign `ssh-keygen` and `keyword` commands
  remain searchable.
- **G2**: Given a JSONL with >20 records, When `readLastN(5)` runs, Then exactly 5
  complete records are returned in order without a partial first line
  (HistoryManager.ts:47-80).
- **G3**: Given a `commands` table at 10_001 rows, When `append` runs, Then the
  count returns to ≤ 10_000 and FTS rows are deleted for the removed ids
  (LensDB.ts:109-120).
- **G4**: Given a saved session with a dead PID and timestamp 5 min old, When
  `checkCrashRecovery` runs, Then it returns the state with `isStale:false`
  (SessionRecovery.ts:85-99).
- **G5**: Given a saved session with a LIVE PID and timestamp 10 s old, When
  `checkCrashRecovery` runs, Then it returns null (still running)
  (SessionRecovery.ts:91-94).

## 8. Key implementation map
| Concern | File(s) |
|---|---|
| SQLite + FTS + memory | `src/db/LensDB.ts` |
| JSONL + redaction + bootstrap | `src/history/HistoryManager.ts` |
| session snapshot + crash | `src/recovery/SessionRecovery.ts` |
| persistence triggers | `src/hooks/useShellEvents.ts` |

## 9. Open questions / discrepancies
- `saveSessionState` still serializes the bounded snapshot synchronously when a
  debounced write fires. Snapshot writes are coalesced for 250 ms and atomically
  renamed; this removes duplicate writes during rapid updates but does not make
  serialization incremental (SPEC-ISSUE-011 is closed for the current acceptance
  criterion, with incremental storage still a possible future optimization).
- ~~Redaction regex flags `ssh-keygen`/`keyword`-style commands as sensitive
  (SPEC-ISSUE-010).~~ ✅ Fixed 2026-11-11: contextual secret patterns redact
  values while preserving benign command text; tests cover all Lens history
  stores, API credentials, authorization headers, responses and hidden input.
- ~~Embedding BLOBs are stored but no query uses `withEmbeddings()`~~
  (SPEC-ISSUE-008) — closed 2026-11-11 after confirming `/history` ranks them;
  synthetic tests show a semantic hit where FTS has no lexical match.
- The DB auto-clean deletes oldest by insertion order (id), not by recency of use;
  frequently used old commands vanish while rare new ones stay.
- `lastOutput(command)` matches the exact command string — parameter drift
  (different flags) misses the match.

## 10. Related
- SPEC-008 (write triggers), SPEC-009 (memory rows), SPEC-001 (session model),
  SPEC-106 (target: EventLog as authoritative audit replaces session heuristics).
  Tests: HistoryManager now has focused redaction/persistence tests in
  `src/history/__tests__/HistoryManager.test.ts`; LensDB still has no direct tests.
