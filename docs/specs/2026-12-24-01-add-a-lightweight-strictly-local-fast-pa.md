# Spec: Add a lightweight, strictly local fast-path router in front of the LLM call for

- **Date**: 2026-12-24 04:37:05 +0000
- **Branch**: flow/add-a-lightweight-pre-llm-fast-p-20261224
- **Status**: Completed (3/3 tasks)

## Goal

Add a lightweight, strictly local fast-path router in front of the LLM call for

## Non-Negotiable Constraints

- Rust edition 2021 crate; no new dependencies — std + existing crates only.
- The matcher must be a **pure function** (no I/O beyond a single `PLAN.md`
  existence/content check, no runtime access) so it is fast and unit-testable.
- Reuse existing sanctioned paths only: `run_cmd_action`/`maybe_run_cmd_action`
  for cmd confirmation (harriet + safety + `confirm_stdin`), and
  `spawn_bg_action`/`flow_action_prompt` for the `flow loop` suggestion.
  Do not bypass harriet/safety gating or the y/n confirmation.
- Fast paths are opt-in bypasses of the LLM only: any unmatched query must
  fall through to `handle_gpt` unchanged; never block or error.
- Keep the prefix/keyword lists small, explicit, and conservative (no fuzzy
  matching); negative cases (questions, unknown verbs, missing PLAN.md,
  PLAN.md with no unchecked tasks) must reach the LLM.
- Use surgical `edit`-style changes; do not refactor `dispatch_line`,
  `handle_gpt`, or `action.rs` beyond the minimal integration point.
- Do not modify `PROGRESS.md`; leave lint/full-suite checks to `flow complete`.

## Tasks

- [x] **T1**: Create `src/fastpath.rs` with the pure fast-path matcher and unit tests: `pub enum FastPath { Cmd(String), FlowLoop }` and `pub fn match_fast_path(query: &str, cwd: &Path) -> Option<FastPath>` — (a) Cmd path: lowercase/trim the query, strip a trailing `?`, match an explicit IT/EN imperative prefix list (`fai`, `esegui`, `lancia`, `controlla`, `esegui il comando`, `run`, `execute`, `check`, `start`, …) followed by the remaining shell command, returning `Cmd(payload)`; (b) FlowLoop path: match resume/continue keywords (`riprendi`, `continua`, `resume`, `continue`) and, only when `cwd/PLAN.md` exists and contains a `- [ ]` line, return `FlowLoop`; anything else returns `None`. Register `mod fastpath;` in `src/main.rs`. Tests: positive matches for each prefix/keyword, negative matches (plain questions, unknown verbs, `PLAN.md` absent, `PLAN.md` with only `- [x]`, resume keyword without PLAN.md) all returning `None`. | Files: `src/fastpath.rs`, `src/main.rs` | Verify: `cargo test fastpath && cargo check`
- [x] **T2**: Integrate the Cmd fast path into the `?` branch of `dispatch_line` in `src/repl.rs`: before calling `handle_gpt`, call `fastpath::match_fast_path`; on `FastPath::Cmd(cmd)` build a `crate::action::Action { kind: ActionKind::Cmd, payload: cmd }` and route it through the existing `maybe_run_cmd_action` (harriet + safety + confirmation), printing the query echo consistent with `handle_gpt`; on `None` (or non-Cmd) fall through to the current `handle_gpt` path unchanged. | Files: `src/repl.rs` | Verify: `cargo check && cargo test repl`
- [x] **T3**: Integrate the FlowLoop fast path in the same `?` branch of `src/repl.rs`: on `FastPath::FlowLoop`, suggest `flow loop` through the existing confirmation prompt (reuse `spawn_bg_action` with `flow_action_prompt()`-style prompt and command `flow loop`), then return without calling the LLM; unmatched queries still fall through to `handle_gpt`. Add/adjust a small REPL-level test if one exists for dispatch, otherwise rely on T1 unit tests. | Files: `src/repl.rs` | Verify: `cargo check && cargo test`

## Execution Log

# Progress Log

## Goal
Add a lightweight pre-LLM fast-path router for '?' mode in lens: 1. Inspect where '?' queries are dispatched to the LLM client in the REPL. 2. Before sending an HTTP request to the LLM, check for two deterministic fast paths: - Simple imperative shell commands in IT/EN matching explicit safe prefixes (e.g. 'fai git pull', 'lancia cargo test', 'controlla git status', 'run git status'): immediately trigger the existing <action type="cmd"> confirmation prompt without calling the LLM. - If a 'PLAN.md' with unchecked tasks ('- [ ]') exists in the current directory and the query asks to resume or continue: immediately suggest 'flow loop' via the confirmation prompt. 3. Keep the check strictly local, fast, and easy to bypass (if unmatched, proceed normally to the LLM). 4. Add unit tests for the fast-path matcher (positive matches, negative matches that must still reach the LLM). 5. Run cargo check and cargo test until green.

Next task: done

## T1 — Create `src/fastpath.rs` with the pure fast-path matcher and unit tests: `pub enum FastPath { Cmd(String), FlowLoop }` and `pub fn match_fast_path(query: &str, cwd: &Path) -> Option<FastPath>` — (a) Cmd path: lowercase/trim the query, strip a trailing `?`, match an explicit IT/EN imperative prefix list (`fai`, `esegui`, `lancia`, `controlla`, `esegui il comando`, `run`, `execute`, `check`, `start`, …) followed by the remaining shell command, returning `Cmd(payload)`; (b) FlowLoop path: match resume/continue keywords (`riprendi`, `continua`, `resume`, `continue`) and, only when `cwd/PLAN.md` exists and contains a `- [ ]` line, return `FlowLoop`; anything else returns `None`. Register `mod fastpath;` in `src/main.rs`. Tests: positive matches for each prefix/keyword, negative matches (plain questions, unknown verbs, `PLAN.md` absent, `PLAN.md` with only `- [x]`, resume keyword without PLAN.md) all returning `None`. [2026-12-24 04:29:15]
- **Verify**: `cargo test fastpath && cargo check` passed (auto-verified by `flow`).

## T2 — Integrate the Cmd fast path into the `?` branch of `dispatch_line` in `src/repl.rs`: before calling `handle_gpt`, call `fastpath::match_fast_path`; on `FastPath::Cmd(cmd)` build a `crate::action::Action { kind: ActionKind::Cmd, payload: cmd }` and route it through the existing `maybe_run_cmd_action` (harriet + safety + confirmation), printing the query echo consistent with `handle_gpt`; on `None` (or non-Cmd) fall through to the current `handle_gpt` path unchanged. [2026-12-24 04:32:07]
- **Verify**: `cargo check && cargo test repl` passed (auto-verified by `flow`).

## T3 — Integrate the FlowLoop fast path in the same `?` branch of `src/repl.rs`: on `FastPath::FlowLoop`, suggest `flow loop` through the existing confirmation prompt (reuse `spawn_bg_action` with `flow_action_prompt()`-style prompt and command `flow loop`), then return without calling the LLM; unmatched queries still fall through to `handle_gpt`. Add/adjust a small REPL-level test if one exists for dispatch, otherwise rely on T1 unit tests. [2026-12-24 04:36:19]
- **Verify**: `cargo check && cargo test` passed (auto-verified by `flow`).
