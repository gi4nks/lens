# Lens (Rust edition) — Architecture Dependency Report

## Scope & Method

Scope: all **23 `src/*.rs` modules** (9,083 LOC, `wc -l src/*.rs`), covering the
single Rust crate declared in `src/lib.rs` (21 feature modules plus `lib.rs`
and `main.rs`).

Method: static inventory of directed inter-module edges from `crate::` imports
and inline-path calls (e.g. `crate::action::parse_action`, `super::...` resolved
to their owning module) across every file in `src/`. Re-exports and `#[cfg(test)]`
imports are excluded from production edge counts; each ordered pair
`A -> B` is counted once. The inventory yields **67 directed inter-module
edges**. Layer names and responsibilities follow [`CONTEXT.md`](../CONTEXT.md)
and [`docs/ARCHITECTURE.md`](ARCHITECTURE.md); the module-level LOC and risk
context follow [`docs/ARCHITECTURE-REVIEW.md`](ARCHITECTURE-REVIEW.md).

### Layer Classification

| Layer | Modules | Role (grounded in `CONTEXT.md` / `docs/ARCHITECTURE.md`) |
|---|---|---|
| Entry / Dispatch | `main.rs`, `lib.rs` | `clap` CLI entrypoint and tokio bootstrap; `lib.rs` declares all 21 feature modules with no logic edges |
| Interactive / Presentation | `repl.rs`, `commands.rs`, `helper.rs`, `ui.rs`, `theme.rs`, `colorize.rs`, `markdown.rs`, `action.rs` | Inline REPL loop, slash-command dispatch, `rustyline` completer/hinter/highlighter, prompt/help/config rendering, themes, ANSI markdown rendering, and `<action>` tag parsing |
| Input Routing | `fastpath.rs` | Deterministic pre-LLM `?` fast-path matcher for imperative shell commands and `flow loop` resumption |
| AI & Memory | `ai.rs`, `sapiens.rs` | Unified OpenAI-compatible SSE streaming client / model discovery; optional Sapiens HTTP memory client and canonical-facts prompt injection |
| Execution & Safety | `safety.rs`, `harriet.rs`, `tools.rs`, `shell.rs`, `tasks.rs` | Regex `SafetyChecker` + secret redaction, external Harriet policy bridge, workspace-confined typed tools, subprocess shell execution, background task manager |
| State & Configuration | `config.rs`, `db.rs`, `goal.rs`, `setup.rs` | `~/.lens/config.json` loader/saver, SQLite + FTS5 history, budgeted goal loop and `goals.json` persistence, interactive setup wizard |
| IPC | `daemon.rs` | Unix-socket daemon (`~/.lens/lens-rust.sock`) handling `Ping`, `Ask`, and `Goal` RPCs |

## Module Dependency Map

### Complete Adjacency List

Each line lists the modules imported or called directly by the source module,
with the out-degree in parentheses. All 67 edges are listed exactly once.

- `main.rs -> commands, config, daemon, db, goal, repl, safety, setup, shell, tools, ui (11)`
- `repl.rs -> action, ai, commands, config, db, fastpath, goal, harriet, helper, markdown, safety, sapiens, shell, tasks, theme, tools, ui (17)`
- `commands.rs -> ai, config, daemon, db, goal, harriet, repl, safety, sapiens, setup, shell, tasks, theme, ui (14)`
- `daemon.rs -> ai, config, goal, safety, tools (5)`
- `goal.rs -> ai, config, harriet, safety, tools (5)`
- `helper.rs -> safety, theme, tools (3)`
- `setup.rs -> ai, config (2)`
- `ui.rs -> config, theme (2)`
- `shell.rs -> colorize, theme (2)`
- `tools.rs -> harriet, safety (2)`
- `ai.rs -> config (1)`
- `sapiens.rs -> config (1)`
- `colorize.rs -> theme (1)`
- `markdown.rs -> theme (1)`
- `action.rs, config.rs, db.rs, fastpath.rs, harriet.rs, safety.rs, tasks.rs, theme.rs -> (none)`
- `lib.rs -> declares all 21 feature modules, no logic edges`

Total: 67 directed inter-module edges across 23 `src/*.rs` modules.
