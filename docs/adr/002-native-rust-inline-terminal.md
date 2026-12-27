# ADR 002: Native Rust Inline Terminal Edition

- **Status**: accepted
- **Date**: 2026-12-20

## Context
The legacy lens was a Node.js/TypeScript TUI built on Ink with an alternate-screen renderer, better-sqlite3, and a tsup build pipeline. This brought heavy dependencies, native-module ABI issues, and a fullscreen UX that did not fit the goal of a lightweight inline wrapper around the user's shell. On 2026-11-29 the implementation was replaced at the repository root with a native Rust edition.

## Decision
Lens is a native Rust (edition 2021) inline terminal wrapper — no fullscreen TUI, no alternate screen. It wraps the user's shell inline while adding streaming multi-provider AI, budgeted `/goal` execution, Harriet policy gating, Sapiens memory integration, and SQLite FTS5 command history. Key stack choices:

- **REPL & completion**: `rustyline` (inline prompt, syntax highlighting, history hints, slash completion).
- **Async & HTTP/SSE**: `tokio` + `reqwest` for streaming SSE across OpenAI-compatible providers (presets: ollama, omlx, opencode, openai, gemini, openrouter).
- **Database**: `rusqlite` with bundled SQLite and FTS5 (WAL mode) for history.
- **CLI**: `clap` (derive).
- **Policy bridge**: external `harriet` CLI (`harriet eval --json`, `harriet doctor`) plus a built-in `SafetyChecker`.
- **Slash state carrier**: `commands::AppContext<'a>` groups the shared resources and mutable REPL session state passed to `handle_slash`, replacing the 12-argument state vector without changing behavior.
- **Acyclic layering (R1b/S2 closed)**: `src/orchestration.rs` is the lower-layer AI/action orchestration boundary (`run_ai_stream`, `handle_gpt`, `<action>` prompts and policy-gated execution) with no `repl`/`commands` imports. Both `src/repl.rs` and `src/commands.rs` consume it, so the dependency flow is `main → repl → commands → orchestration → feature modules`; `orchestration::tests` enforces the boundary and DAG with `include_str!` graph checks.
- **Physical submodule layout (R5/S3 closed)**: the three largest modules were split by pure moves into cohesive submodules behind `src/commands.rs`, `src/repl.rs`, and `src/tools.rs` facades, with `pub use` re-exports preserving every existing crate-internal and public path. `src/commands/` keeps 0 `crate::repl` imports and `src/orchestration.rs` stays lower-layer; `tests/module_split.rs` checks submodule presence, line bounds, public paths, and the layering guard.

## Consequences
- Positive: single self-contained binary, ~48ms cold start, no Node runtime or native-module ABI concerns, direct inheritance of the user's TTY/shell environment.
- Positive: the inline model keeps shell output in the natural terminal scrollback instead of a Lens-managed viewport.
- Negative: features previously implemented in TypeScript (Ink components, Zustand stores) had to be re-implemented in Rust; the old ESM/`.js`-extension convention (ADR 001) no longer applies.
- Trade-off: SSE streaming, session persistence, and crash recovery logic are hand-rolled in Rust rather than relying on the AI SDK ecosystem.

## Scope / Files
- `Cargo.toml` (root) — Rust crate manifest, edition 2021, dependency set.
- `src/*.rs` — facades/modules: `main.rs`, `repl.rs`, `commands.rs` (`AppContext` state carrier and `handle_slash`), `orchestration.rs` (lower-layer AI/action boundary), `helper.rs`, `ai.rs`, `goal.rs`, `tools.rs`, `harriet.rs`, `safety.rs`, `policy.rs`, `sapiens.rs`, `db.rs`, `tasks.rs`, `daemon.rs`, `config.rs`, `shell.rs`, `markdown.rs`, `colorize.rs`, `theme.rs`, `ui.rs`, `setup.rs`.
- `src/commands/{context,config,doctor,dispatch,tests}.rs` — slash state, config shortcuts, doctor report, dispatch, tests.
- `src/repl/{input,session,tests}.rs` — input/alias/pipe helpers, `run_repl`, tests.
- `src/tools/{workspace,process,context,git,ssh,dispatch,dispatch_inner,tests}.rs` — confined workspace/process/context/git/ssh helpers, policy-gated dispatch, tests.
- `Makefile` — build/test/install targets (`make build`, `make test`, `make install`).
