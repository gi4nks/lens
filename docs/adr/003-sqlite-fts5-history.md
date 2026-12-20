# ADR 003: SQLite FTS5 History Store with Redaction-Before-Persist

- **Status**: accepted
- **Date**: 2026-12-20

## Context
Lens is a personal terminal wrapper, so command history is a first-class feature: fuzzy/prefix search over past commands (`/history`), failed-command memory, rerun (`/last`, `/rerun` / `!<id>`), statistics, and pruning. The data is local-only and must never require a server or native-module ABI headaches (the legacy TypeScript edition suffered better-sqlite3 ABI rebuilds). Raw commands may contain credentials, so persisting them verbatim would leak secrets into a plain-text database file.

## Decision
Command history is stored in a single local SQLite database (`~/.lens/lens.db`) opened via `rusqlite` with the **bundled** SQLite feature (no system SQLite, no CGO), using:

- **WAL mode** (`PRAGMA journal_mode = WAL`, `busy_timeout = 3000`) so the interactive REPL and the background daemon can read/write concurrently.
- A `history` table (id, command, cwd, exit_code, duration_ms, created_at) plus an **FTS5 external-content virtual table** `history_fts` kept in sync by `AFTER INSERT`/`AFTER DELETE` triggers. Search rewrites the query into per-token prefix matches (`"token"*`) and joins back to `history`.
- **Redaction before persist**: commands pass through `redact_secrets` in `src/safety.rs` (contextual masking of credential assignments/options/headers/URLs, private-key blocks) *before* being written to the DB, so secret values never reach disk while benign commands stay searchable.
- Derived features built on the store: filtered queries (`HistoryFilter`: query, failed-only, cwd, since), `get_by_id`, `stats` (success rate, top commands, alias suggestions for long/frequent commands), and `prune` bounded by `history_max` config.

Tests run via the `Makefile` `test` target (`cargo test`), which exercises the temp-dir FTS5 record/search/filter/stats/prune fixtures in `src/db.rs`.

## Consequences
- Positive: zero external services, one file to back up or delete, fast prefix search via FTS5, concurrent daemon access via WAL.
- Positive: redaction-before-persist means a stolen `lens.db` cannot yield credentials; search quality on benign commands is unaffected.
- Negative: secrets are masked rather than encrypted — masked values cannot be rerun verbatim, by design.
- Trade-off: bundled SQLite increases binary size slightly but removes ABI/linking fragility.

## Scope / Files
- `src/db.rs` — `LensDb` open/schema (WAL, FTS5, triggers), `record_command`, `search`, `recent`, `last_failed`, filtered queries, `get_by_id`, `stats`, `prune`, `clear`, and unit tests.
- `src/commands.rs` — history logic: `/history` dispatch (query, `clear`, filters), `/last`/`/rerun`, `/stats`, id badges.
- `src/safety.rs` — `redact_secrets` applied before persistence.
- `Makefile` — `test` target (`cargo test`) covering the FTS5 history store.
