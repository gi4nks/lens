# Spec: Populate `CONTEXT.md` concisely (Architecture, Shared Helpers, Domain Invariants, English, <100 lines) based on the current Rust codebase, and create concise numbered English ADRs in `docs/adr/` (starting at 002, format: Status, Date, Context, Decision, Consequences, Scope / Files) covering the key architectural decisions of lens. The obsolete TypeScript-ESM ADR 001 must be superseded (it describes the pre-2026-11-29 Node.js/TS edition that no longer exists). Final gate: `flow` context check plus `make lint && make test` (run by `flow complete`, no separate verification task).

- **Date**: 2026-12-20 12:09:39 +0000
- **Branch**: flow/inspect-the-lens-rust-codebase-c-20261220
- **Status**: Completed (3/3 tasks)

## Goal

Populate `CONTEXT.md` concisely (Architecture, Shared Helpers, Domain Invariants, English, <100 lines) based on the current Rust codebase, and create concise numbered English ADRs in `docs/adr/` (starting at 002, format: Status, Date, Context, Decision, Consequences, Scope / Files) covering the key architectural decisions of lens. The obsolete TypeScript-ESM ADR 001 must be superseded (it describes the pre-2026-11-29 Node.js/TS edition that no longer exists). Final gate: `flow` context check plus `make lint && make test` (run by `flow complete`, no separate verification task).

## Non-Negotiable Constraints

- Do NOT modify any application code or configuration files (only `CONTEXT.md`, `PLAN.md`, `docs/adr/**`).
- Docs and ADRs in English; `CONTEXT.md` strictly under 100 lines.
- ADRs must reflect reality from code/git history — never invent behavior (repo rule: see `AGENTS.md` "never invent behavior").
- Supersede ADR 001 with a `status: superseded` marker + pointer to the Rust-replacement ADR rather than silently dropping history.
- Prefer surgical `edit` over rewriting unrelated files; use `write` only for new files.
- Micro-task discipline: max 1–3 files per task; verify commands must be fast and targeted.
- Do not create or edit `PROGRESS.md` (flow initializes it automatically).

## Tasks

- [x] **T1**: Rewrite `CONTEXT.md` in English (<100 lines) from inspected sources (`Cargo.toml`, `src/main.rs`, `src/repl.rs`, `src/commands.rs`, `src/ai.rs`, `src/db.rs`, `src/safety.rs`, `src/harriet.rs`, `src/daemon.rs`, `README.md`, `docs/ARCHITECTURE.md`): Architecture (inline REPL entry → slash dispatch → modules: ai/tools/goal/daemon/sapiens/harriet/db), Shared Helpers (`SafetyChecker::check`+`redact_secrets`+`confirm_stdin` in `src/safety.rs`, `LensHelper`/`SLASH_COMMANDS` in `src/helper.rs`, `LensConfig` in `src/config.rs`, db helpers in `src/db.rs`), Domain Invariants (workspace-confined tools; policy-gated `run_command`; secrets redacted before persistence; fail-open Harriet bridge; history via SQLite FTS5). | Files: CONTEXT.md | Verify: `test $(wc -l < CONTEXT.md) -le 100`
- [x] **T2**: Retire ADR 001 (TypeScript ESM — obsolete since the 2026-11-29 Rust replacement): rename/rewrite it as a superseded stub pointing to ADR 002, and create `docs/adr/002-native-rust-inline-terminal.md` (Status, Date, Context, Decision, Consequences, Scope / Files: root `Cargo.toml`, `src/*.rs`, `Makefile`) documenting the replacement of the Node.js/Ink TUI with a native Rust inline (no alternate-screen) edition: rustyline + reqwest SSE + rusqlite bundled. | Files: docs/adr/001-usare-typescript-esm-con-estensioni-js-negli-import.md, docs/adr/002-native-rust-inline-terminal.md | Verify: `ls docs/adr/ && grep -l superseded docs/adr/001-*.md`
- [x] **T3**: Create `docs/adr/003-sqlite-fts5-history.md` (rusqlite bundled, WAL, FTS5 smart history store with redaction-before-persist; Scope: `src/db.rs`, `src/history` logic in `src/commands.rs`, `Makefile` test target) and `docs/adr/004-external-harriet-policy-bridge.md` (deterministic policy gating delegated to the external `harriet` CLI with fail-open behavior and built-in `SafetyChecker` fallback; Scope: `src/harriet.rs`, `src/safety.rs`, `src/tools.rs`). Each follows the Status/Date/Context/Decision/Consequences/Scope-Files format, in English. | Files: docs/adr/003-sqlite-fts5-history.md, docs/adr/004-external-harriet-policy-bridge.md | Verify: `grep -c "## Decision" docs/adr/003-*.md docs/adr/004-*.md`

## Execution Log

# Progress Log

## Goal
Inspect the lens Rust codebase (Cargo.toml, src/, tests/, Makefile, README.md, and recent git history) to populate CONTEXT.md concisely (Architecture, Shared Helpers, Domain Invariants — under 100 lines, in English) and create concise numbered English ADRs in docs/adr/ (starting from 002, using Status, Date, Context, Decision, Consequences, Scope / Files) covering the key architectural decisions of lens. Keep each step small (max 2-3 files per step), remove or supersede the obsolete TypeScript ESM ADR 001 if inaccurate, and verify with flow context check and make lint && make test.

Next task: done

## T1 — Rewrite `CONTEXT.md` in English (<100 lines) from inspected sources (`Cargo.toml`, `src/main.rs`, `src/repl.rs`, `src/commands.rs`, `src/ai.rs`, `src/db.rs`, `src/safety.rs`, `src/harriet.rs`, `src/daemon.rs`, `README.md`, `docs/ARCHITECTURE.md`): Architecture (inline REPL entry → slash dispatch → modules: ai/tools/goal/daemon/sapiens/harriet/db), Shared Helpers (`SafetyChecker::check`+`redact_secrets`+`confirm_stdin` in `src/safety.rs`, `LensHelper`/`SLASH_COMMANDS` in `src/helper.rs`, `LensConfig` in `src/config.rs`, db helpers in `src/db.rs`), Domain Invariants (workspace-confined tools; policy-gated `run_command`; secrets redacted before persistence; fail-open Harriet bridge; history via SQLite FTS5). [2026-12-20 12:03:41]
- **Verify**: `test $(wc -l < CONTEXT.md) -le 100` passed (auto-verified by `flow`).

## T2 — Retire ADR 001 (TypeScript ESM — obsolete since the 2026-11-29 Rust replacement): rename/rewrite it as a superseded stub pointing to ADR 002, and create `docs/adr/002-native-rust-inline-terminal.md` (Status, Date, Context, Decision, Consequences, Scope / Files: root `Cargo.toml`, `src/*.rs`, `Makefile`) documenting the replacement of the Node.js/Ink TUI with a native Rust inline (no alternate-screen) edition: rustyline + reqwest SSE + rusqlite bundled. [2026-12-20 12:06:03]
- **Verify**: `ls docs/adr/ && grep -l superseded docs/adr/001-*.md` passed (auto-verified by `flow`).

## T3 — Create `docs/adr/003-sqlite-fts5-history.md` (rusqlite bundled, WAL, FTS5 smart history store with redaction-before-persist; Scope: `src/db.rs`, `src/history` logic in `src/commands.rs`, `Makefile` test target) and `docs/adr/004-external-harriet-policy-bridge.md` (deterministic policy gating delegated to the external `harriet` CLI with fail-open behavior and built-in `SafetyChecker` fallback; Scope: `src/harriet.rs`, `src/safety.rs`, `src/tools.rs`). Each follows the Status/Date/Context/Decision/Consequences/Scope-Files format, in English. [2026-12-20 12:09:32]
- **Verify**: `grep -c "## Decision" docs/adr/003-*.md docs/adr/004-*.md` passed (auto-verified by `flow`).
