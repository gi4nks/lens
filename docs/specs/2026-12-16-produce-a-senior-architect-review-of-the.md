# Spec: Produce a senior-architect review of the Rust `lens` codebase (~7.2k LOC, single binary, inline terminal wrapper + AI assistant): module cohesion/coupling map, safety & policy chain correctness, error-handling and fail-open/fail-closed posture, god-module risks (`commands.rs` 1061L, `tools.rs` 816L, `repl.rs` 641L), dependency/test-coverage assessment, and prioritized refactor recommendations. Final deliverable: `docs/ARCHITECTURE-REVIEW.md` (analysis only — no application code changes).

- **Date**: 2026-12-16
- **Branch**: flow/analizza-lens-come-se-fossi-un-s-20261216
- **Status**: Completed (9/9 tasks)

## Goal

Produce a senior-architect review of the Rust `lens` codebase (~7.2k LOC, single binary, inline terminal wrapper + AI assistant): module cohesion/coupling map, safety & policy chain correctness, error-handling and fail-open/fail-closed posture, god-module risks (`commands.rs` 1061L, `tools.rs` 816L, `repl.rs` 641L), dependency/test-coverage assessment, and prioritized refactor recommendations. Final deliverable: `docs/ARCHITECTURE-REVIEW.md` (analysis only — no application code changes).

## Non-Negotiable Constraints

- **Analysis-only**: do NOT modify application code or config files (`src/*.rs`, `Cargo.toml`, `Makefile`) in any task; only `docs/` outputs and `PLAN.md` are writable.
- Read only strictly necessary files per task; use targeted `grep`/`rg` and line-range reads, never full-directory scans.
- Prefer surgical `edit` over full-file rewrites for any future change; respect project scope (1 micro-task = 1 clean session).
- Specs under `docs/archive/specs/` are historical baseline; do not treat archived Node.js-era specs as current behavior.
- Keep context lean: if a session's context grows, record findings in the review doc incrementally and stop.
- Fast targeted verification only per task; full `cargo test` / `cargo clippy` reserved for the final task.

## Tasks

- [x] **T1**: Map CLI surface and entry points — analyze `src/main.rs` subcommand dispatch, `Docs` claim vs. code drift (`docs/ARCHITECTURE.md` vs actual modules), and where runtime setup (tokio, config, safety) happens | Files: `src/main.rs`, `docs/ARCHITECTURE.md` | Verify: `rg -c "Commands::" src/main.rs`
- [x] **T2**: Analyze AI streaming layer — `ai.rs` SSE client (timeouts, cancellation, provider abstraction), `markdown.rs` renderer, and prompt/system-context assembly in `repl::run_ai_stream` | Files: `src/ai.rs`, `src/markdown.rs`, `src/repl.rs` | Verify: `cargo test --quiet ai::`
- [x] **T3**: Audit the safety/policy chain — `safety.rs` regex rules + `redact_secrets`, `harriet.rs` fail-open bridge, and how `tools.rs` gates `run_command`/`fs.apply_patch`; flag fail-open vs fail-closed risks | Files: `src/safety.rs`, `src/harriet.rs`, `src/tools.rs` | Verify: `cargo test --quiet safety::`
- [x] **T4**: Assess goal-loop design — `goal.rs` budget/stagnation logic, JSON action parsing robustness, `goals.json` persistence and resume semantics | Files: `src/goal.rs` | Verify: `cargo test --quiet goal::`
- [x] **T5**: Assess persistence layer — `db.rs` SQLite/FTS5 schema, WAL, pruning, ID lookup, and secret redaction before write; check for injection/path issues in `config.rs` home-dir handling | Files: `src/db.rs`, `src/config.rs` | Verify: `cargo test --quiet db::`
- [x] **T6**: Analyze concurrency & process boundaries — `daemon.rs` Unix-socket RPC (Ping/Ask/Goal, PID handling), `tasks.rs` background capture bounds, `shell.rs` subprocess execution and `cd` resolution | Files: `src/daemon.rs`, `src/tasks.rs`, `src/shell.rs` | Verify: `cargo test --quiet daemon::`
- [x] **T7**: Evaluate god-module hotspots — split assessment of `commands.rs` (1061L) dispatch/handlers and `helper.rs` (403L) completion/backends; quantify coupling via `rg` cross-module call counts; propose split boundaries (no code changes) | Files: `src/commands.rs`, `src/helper.rs` | Verify: `rg -c "pub fn" src/commands.rs`
- [x] **T8**: Dependency & toolchain review — `Cargo.toml` feature flags (rustls, bundled sqlite, no async trait deps), `Makefile` targets, `scripts/verify-docs.py`, CI workflow; note missing `thiserror`/`tracing`/secrets-crate tradeoffs | Files: `Cargo.toml`, `Makefile`, `.gitea/workflows/release.yml` | Verify: `cargo tree --depth 1 | wc -l`
- [x] **T9**: Write the review — consolidate T1–T8 findings into `docs/ARCHITECTURE-REVIEW.md`: module map, top risks ranked (safety fail-open, god modules, error handling), test-coverage gaps, prioritized recommendations; then run full suite as final gate | Files: `docs/ARCHITECTURE-REVIEW.md` | Verify: `cargo test --quiet && cargo clippy --all-targets --quiet -- -D warnings`

## Execution Log

# Progress Log

## Goal
analizza lens come se fossi un senior architect

Next task: T1

## T1 — Map CLI surface and entry points — analyze `src/main.rs` subcommand dispatch, `Docs` claim vs. code drift (`docs/ARCHITECTURE.md` vs actual modules), and where runtime setup (tokio, config, safety) happens [2026-12-16 19:27:13]
- **Verify**: `rg -c "Commands::" src/main.rs` passed (auto-verified by `flow`).

## T2 — Analyze AI streaming layer — `ai.rs` SSE client (timeouts, cancellation, provider abstraction), `markdown.rs` renderer, and prompt/system-context assembly in `repl::run_ai_stream` [2026-12-16 20:19:30]
- **Verify**: `cargo test --quiet ai::` passed (auto-verified by `flow`).

## T3 — Audit the safety/policy chain — `safety.rs` regex rules + `redact_secrets`, `harriet.rs` fail-open bridge, and how `tools.rs` gates `run_command`/`fs.apply_patch`; flag fail-open vs fail-closed risks [2026-12-16 20:25:22]
- **Verify**: `cargo test --quiet safety::` passed (auto-verified by `flow`).

## T4 — Assess goal-loop design — `goal.rs` budget/stagnation logic, JSON action parsing robustness, `goals.json` persistence and resume semantics [2026-12-16 20:26:36]
- **Verify**: `cargo test --quiet goal::` passed (auto-verified by `flow`).

## T5 — Assess persistence layer — `db.rs` SQLite/FTS5 schema, WAL, pruning, ID lookup, and secret redaction before write; check for injection/path issues in `config.rs` home-dir handling [2026-12-16 20:27:22]
- **Verify**: `cargo test --quiet db::` passed (auto-verified by `flow`).

## T6 — Analyze concurrency & process boundaries — `daemon.rs` Unix-socket RPC (Ping/Ask/Goal, PID handling), `tasks.rs` background capture bounds, `shell.rs` subprocess execution and `cd` resolution [2026-12-16 20:28:22]
- **Verify**: `cargo test --quiet daemon::` passed (auto-verified by `flow`).

## T7 — Evaluate god-module hotspots — split assessment of `commands.rs` (1061L) dispatch/handlers and `helper.rs` (403L) completion/backends; quantify coupling via `rg` cross-module call counts; propose split boundaries (no code changes) [2026-12-16 20:29:59]
- **Verify**: `rg -c "pub fn" src/commands.rs` passed (auto-verified by `flow`).

## T8 — Dependency & toolchain review — `Cargo.toml` feature flags (rustls, bundled sqlite, no async trait deps), `Makefile` targets, `scripts/verify-docs.py`, CI workflow; note missing `thiserror`/`tracing`/secrets-crate tradeoffs [2026-12-16 20:33:04]
- **Verify**: `cargo tree --depth 1` passed (auto-verified by `flow`).

## T9 — Write the review — consolidate T1–T8 findings into `docs/ARCHITECTURE-REVIEW.md`: module map, top risks ranked (safety fail-open, god modules, error handling), test-coverage gaps, prioritized recommendations; then run full suite as final gate [2026-12-16 20:39:29]
- **Verify**: `cargo test --quiet && cargo clippy --all-targets --quiet -- -D warnings` passed (auto-verified by `flow`).
