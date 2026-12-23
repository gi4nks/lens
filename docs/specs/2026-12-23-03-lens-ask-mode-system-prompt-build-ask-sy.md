# Spec: Lens' ask-mode system prompt (`build_ask_system_prompt` in `src/repl.rs`) already instructs the

- **Date**: 2026-12-23 22:45:16 +0000
- **Branch**: flow/implement-structured-action-tag-20261223
- **Status**: Completed (5/5 tasks)

## Goal

Lens' ask-mode system prompt (`build_ask_system_prompt` in `src/repl.rs`) already instructs the

## Non-Negotiable Constraints

- Rust edition 2021; no new crates unless strictly unavoidable.
- Reuse existing helpers only: `safety::SafetyChecker::check`, `safety::confirm_stdin`,
  `safety::redact_secrets`, `harriet::eval_tool` (fail-open per ADR-004),
  `goal::run_goal`, `tasks::TaskManager::spawn`, `shell::execute_shell_with_env_and_theme`,
  `db::LensDb::record_command`. No new execution paths.
- Domain invariants preserved: commands are policy-gated (Harriet + SafetyChecker) with y/n
  confirmation; secrets redacted before SQLite persistence; workspace confinement unchanged.
- Confirmation prompts default to **N** (empty input / EOF = cancel).
- Parser must be pure (no I/O) and tolerate: no tag, multiple tags (take first), unknown/invalid
  types (ignore), whitespace, multiline payloads, unclosed tags.
- Surgical edits only: prefer `edit`-style targeted changes over rewrites; touch at most 1–3
  files per task. Do not edit `PROGRESS.md` (managed by `flow`). Do not add `#[deprecated]`
  shims or repo-wide strict lints in per-task Verify commands.

## Tasks

- [x] **T1**: Add new module `src/action.rs` with `pub enum ActionKind { Cmd, Goal, Flow, FlowAnalyze }` (from `type` attr string), `pub struct Action { kind, payload }`, `pub fn parse_action(text: &str) -> Option<Action>` (finds first well-formed `<action type="...">payload</action>`, trims payload, rejects empty payload and unknown types), and `pub fn strip_action(text: &str) -> String` (removes the raw tag, leaving surrounding text); register `mod action;` in `src/main.rs`; include unit tests: valid tags for all 4 types, missing tag, extra whitespace, multiline payload, invalid/unknown type, unclosed tag, multiple tags (first wins). | Files: `src/action.rs`, `src/main.rs` | Verify: `cargo test action:: && cargo check`
- [x] **T2**: Wire the parser into the REPL streaming path in `src/repl.rs`: in `run_ai_stream`, hold back streamed output that could be the start of an `<action` tag (buffer-and-flush heuristic) so the raw tag is never printed, and after streaming completes parse the full response with `action::parse_action`, returning the parsed `Option<Action>` from `handle_gpt` (adjust `handle_gpt`/`dispatch_line` call sites in `src/repl.rs` accordingly; keep `/gpt` slash path in `src/commands.rs` compiling via a thin wrapper if needed). | Files: `src/repl.rs`, `src/commands.rs` | Verify: `cargo check && cargo test repl`
- [x] **T3**: Implement `cmd` action handling in `src/repl.rs`: when `handle_gpt` extracted a `Cmd` action, run `harriet::eval_tool("Bash", ...)` (if `cfg.harriet_enabled`, fail-open) then `SafetyChecker::check` gating with existing confirm-cancel semantics, then prompt `[lens] Run \`<cmd>\`? [y/N]: ` via `confirm_stdin`; on confirm execute with `execute_shell_with_env_and_theme` (or `capture_shell_with_env`), record the redacted command in SQLite via `db.record_command` + `db.prune`, update `last_exit`; add unit tests for any new pure helper (e.g. prompt formatting). | Files: `src/repl.rs` | Verify: `cargo test repl && cargo check`
- [x] **T4**: Implement `goal` action handling in `src/repl.rs`: prompt `[lens] Start /goal? [y/N]: `; on confirm call `goal::run_goal(rt, cfg, payload, cwd, safety)` (mirroring the `/goal` handler in `src/commands.rs`); on decline print a dimmed cancellation note. | Files: `src/repl.rs` | Verify: `cargo test repl && cargo check`
- [x] **T5**: Implement `flow` and `flow_analyze` action handling in `src/repl.rs`: prompt `[lens] Start flow in background (/bg)? [y/N]: ` / `[lens] Run flow analyze? [y/N]: `; on confirm launch `tasks.spawn(&format!("flow \"{}\"", payload), cwd, &cfg.default_shell)` (and `flow analyze "<payload>"` for `flow_analyze`) with the same safety-check + cancel pattern as `/bg` in `src/commands.rs`, printing the started task id. | Files: `src/repl.rs` | Verify: `cargo test && cargo check`

## Execution Log

# Progress Log

## Goal
Implement structured <action> tag parsing and one-key confirmation UX for '?' mode in lens: 1. Inspect the existing SSE completion handler, SafetyChecker / harriet eval --json integration, and REPL command execution path. 2. Add a small, unit-tested parser that extracts <action type="cmd|goal|flow|flow_analyze">payload</action> from the assistant response and strips the raw tag from the printed markdown output. 3. When an action is extracted in the interactive REPL: - For type="cmd": evaluate it through the existing harriet / SafetyChecker gating, then prompt '[lens] Run `<cmd>`? [y/N]: '. On confirm, execute it as a normal shell command and record it in SQLite history. - For type="goal": prompt '[lens] Start /goal? [y/N]: ' and invoke the existing /goal loop on confirm. - For type="flow": prompt '[lens] Start flow in background (/bg)? [y/N]: ' and launch 'flow "<payload>"' via the existing /bg task runner. - For type="flow_analyze": prompt '[lens] Run flow analyze? [y/N]: ' and launch 'flow analyze "<payload>"'. 4. Add unit tests for the parser (valid tags, missing tags, whitespace, multiline payloads, invalid types). 5. Run cargo check and cargo test until green.

Next task: done

## T1 — Add new module `src/action.rs` with `pub enum ActionKind { Cmd, Goal, Flow, FlowAnalyze }` (from `type` attr string), `pub struct Action { kind, payload }`, `pub fn parse_action(text: &str) -> Option<Action>` (finds first well-formed `<action type="...">payload</action>`, trims payload, rejects empty payload and unknown types), and `pub fn strip_action(text: &str) -> String` (removes the raw tag, leaving surrounding text); register `mod action;` in `src/main.rs`; include unit tests: valid tags for all 4 types, missing tag, extra whitespace, multiline payload, invalid/unknown type, unclosed tag, multiple tags (first wins). [2026-12-23 22:16:35]
- **Verify**: `cargo test action:: && cargo check` passed (auto-verified by `flow`).

## T2 — Wire the parser into the REPL streaming path in `src/repl.rs`: in `run_ai_stream`, hold back streamed output that could be the start of an `<action` tag (buffer-and-flush heuristic) so the raw tag is never printed, and after streaming completes parse the full response with `action::parse_action`, returning the parsed `Option<Action>` from `handle_gpt` (adjust `handle_gpt`/`dispatch_line` call sites in `src/repl.rs` accordingly; keep `/gpt` slash path in `src/commands.rs` compiling via a thin wrapper if needed). [2026-12-23 22:26:19]
- **Verify**: `cargo check && cargo test repl` passed (auto-verified by `flow`).

## T3 — Implement `cmd` action handling in `src/repl.rs`: when `handle_gpt` extracted a `Cmd` action, run `harriet::eval_tool("Bash", ...)` (if `cfg.harriet_enabled`, fail-open) then `SafetyChecker::check` gating with existing confirm-cancel semantics, then prompt `[lens] Run \`<cmd>\`? [y/N]: ` via `confirm_stdin`; on confirm execute with `execute_shell_with_env_and_theme` (or `capture_shell_with_env`), record the redacted command in SQLite via `db.record_command` + `db.prune`, update `last_exit`; add unit tests for any new pure helper (e.g. prompt formatting). [2026-12-23 22:32:50]
- **Verify**: `cargo test repl && cargo check` passed (auto-verified by `flow`).

## T4 — Implement `goal` action handling in `src/repl.rs`: prompt `[lens] Start /goal? [y/N]: `; on confirm call `goal::run_goal(rt, cfg, payload, cwd, safety)` (mirroring the `/goal` handler in `src/commands.rs`); on decline print a dimmed cancellation note. [2026-12-23 22:38:26]
- **Verify**: `cargo test repl && cargo check` passed (auto-verified by `flow`).

## T5 — Implement `flow` and `flow_analyze` action handling in `src/repl.rs`: prompt `[lens] Start flow in background (/bg)? [y/N]: ` / `[lens] Run flow analyze? [y/N]: `; on confirm launch `tasks.spawn(&format!("flow \"{}\"", payload), cwd, &cfg.default_shell)` (and `flow analyze "<payload>"` for `flow_analyze`) with the same safety-check + cancel pattern as `/bg` in `src/commands.rs`, printing the started task id. [2026-12-23 22:43:24]
- **Verify**: `cargo test && cargo check` passed (auto-verified by `flow`).
