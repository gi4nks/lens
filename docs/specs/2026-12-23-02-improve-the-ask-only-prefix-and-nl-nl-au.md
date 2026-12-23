# Spec: Improve the ask-only (`?` prefix and `/nl` nl_auto) suggestion behavior in the Lens REPL:

- **Date**: 2026-12-23 22:03:16 +0000
- **Branch**: flow/improve-the-ask-only-magic-actio-20261223
- **Status**: Completed (2/2 tasks)

## Goal

Improve the ask-only (`?` prefix and `/nl` nl_auto) suggestion behavior in the Lens REPL:

## Non-Negotiable Constraints

- Rust edition 2021 binary crate (Lens); no new dependencies.
- Surgical `edit`-style changes only: touch `src/repl.rs` exclusively; do NOT refactor
  `handle_gpt`'s signature, streaming/rendering, DB recording, or the daemon/CLI `ask`
  prompts (`src/daemon.rs`, `src/main.rs`) — out of scope.
- Keep existing domain invariants: workspace confinement, safety gating, secret redaction
  are untouched; this change is prompt-text + tests only.
- The new prompt builder must be a pure function (no I/O) so it is unit-testable.
- Do not mark anything `#[deprecated]`; no whole-repo lint/full-suite commands in per-task
  `Verify:` (leave `lint`/full build to `flow complete`).
- Existing tests in `src/repl.rs` `mod tests` must keep passing unchanged.

## Tasks

- [x] **T1**: Extract the ask-mode system prompt from `handle_gpt` into a new pure `pub fn build_ask_system_prompt(os, cwd_ctx, file_ctx, sapiens_facts) -> String` in `src/repl.rs` and rewrite its content: keep the existing grounding rules, add the strict prohibition on defensive explanations about missing piped output or tool-execution limits, require at most ONE short sentence followed by exactly ONE structured tag (`cmd` / `goal` / `flow` / `flow_analyze` with the exact semantics above), and add few-shot examples for Italian and English imperative queries (e.g. `fai git pull da github` → `<action type="cmd">git pull</action>`, `run the tests` → `<action type="flow">run the test suite and fix failures</action>`). `handle_gpt` must call the new function with identical arguments as before. | Files: `src/repl.rs` | Verify: `cargo check && cargo test repl::tests`
- [x] **T2**: Add unit tests in the existing `mod tests` of `src/repl.rs` covering prompt generation and tag-format expectations: assert the generated prompt contains each of the four exact tag specifications (`<action type="cmd">`, `<action type="goal">`, `<action type="flow">`, `<action type="flow_analyze">`), the no-defensive-explanations rule, the one-sentence/one-tag rule, and the Italian + English few-shot examples; add a format check that every `<action ...>` example in the prompt uses one of the four allowed `type` values and is properly closed. | Files: `src/repl.rs` | Verify: `cargo test repl::tests`

## Execution Log

# Progress Log

## Goal
Improve the ask-only (?) magic action suggestions in lens: 1. Locate the system prompt builder and SSE response handler for '?' (ask) and '/nl' modes. 2. Update the ask-only system prompt to strictly forbid defensive explanations about missing piped output or tool execution limits. Require at most ONE short sentence followed by exactly one structured tag: - <action type="cmd">single shell command</action> for deterministic shell commands (e.g. git pull, cargo check, ls). - <action type="goal">task description</action> for short single-file inspections or fixes via lens /goal. - <action type="flow">goal description</action> for multi-step, branch-isolated, test-gated coding tasks via flow. - <action type="flow_analyze">analysis topic</action> for read-only architectural or repo analysis via flow analyze. 3. Add a few-shot example in the prompt covering Italian and English imperative queries (e.g. 'fai git pull da github' -> <action type="cmd">git pull</action>). 4. Add unit tests covering prompt generation and tag format expectations. 5. Run cargo check and cargo test until green.

Next task: done

## T1 — Extract the ask-mode system prompt from `handle_gpt` into a new pure `pub fn build_ask_system_prompt(os, cwd_ctx, file_ctx, sapiens_facts) -> String` in `src/repl.rs` and rewrite its content: keep the existing grounding rules, add the strict prohibition on defensive explanations about missing piped output or tool-execution limits, require at most ONE short sentence followed by exactly ONE structured tag (`cmd` / `goal` / `flow` / `flow_analyze` with the exact semantics above), and add few-shot examples for Italian and English imperative queries (e.g. `fai git pull da github` → `<action type="cmd">git pull</action>`, `run the tests` → `<action type="flow">run the test suite and fix failures</action>`). `handle_gpt` must call the new function with identical arguments as before. [2026-12-23 22:01:38]
- **Verify**: `cargo check && cargo test repl::tests` passed (auto-verified by `flow`).

## T2 — Add unit tests in the existing `mod tests` of `src/repl.rs` covering prompt generation and tag-format expectations: assert the generated prompt contains each of the four exact tag specifications (`<action type="cmd">`, `<action type="goal">`, `<action type="flow">`, `<action type="flow_analyze">`), the no-defensive-explanations rule, the one-sentence/one-tag rule, and the Italian + English few-shot examples; add a format check that every `<action ...>` example in the prompt uses one of the four allowed `type` values and is properly closed. [2026-12-23 22:03:15]
- **Verify**: `cargo test repl::tests` passed (auto-verified by `flow`).
