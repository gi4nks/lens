# Spec: Add an automated smoke/integration test suite covering the 4 real-world magic

- **Date**: 2026-12-24 05:25:11 +0000
- **Branch**: flow/add-an-automated-smoke-integrati-20261224
- **Status**: Completed (6/6 tasks)

## Goal

Add an automated smoke/integration test suite covering the 4 real-world magic

## Non-Negotiable Constraints

- Rust edition 2021 binary crate `lens`; tests are added as a new
  `tests/magic_actions.rs` integration suite plus a new additive `src/lib.rs`
  (pub module re-exports) so integration tests can import crate modules.
  `src/main.rs` and all existing `src/*.rs` logic must NOT be modified unless
  a test exposes a real bug (then fix surgically and note it).
- Prefer surgical `edit`/new files; no refactors, no renames, no public
  signature changes to existing code.
- Tests must not require network access, an LLM provider, or the `harriet`
  CLI (harriet coverage goes through its pure JSON parsers, which are
  fail-open by design — ADR-004).
- Use the existing `tempfile` dev-dependency for temp dirs; isolate each test
  with `LENS_HOME` pointed at a temp dir so the real `~/.lens` config/DB is
  never touched.
- e2e subprocess tests drive the built binary via `env!("CARGO_BIN_EXE_lens")`
  with piped stdin (`?run echo …` + `y`/`n` lines) and assert on stdout plus
  `lens history <query>` output; no new dependencies.
- Per-task `Verify:` commands are fast and targeted; no whole-repo lints or
  full-suite runs (those belong to `flow complete`).

## Tasks

- [x] **T1**: Add `src/lib.rs` declaring every existing module as `pub mod` (additive only; `src/main.rs` untouched) so `tests/` can `use lens::…`. | Files: `src/lib.rs` | Verify: `cargo check --all-targets`
- [x] **T2**: Create `tests/magic_actions.rs` with shared helpers (temp dir + `LENS_HOME` isolation, binary runner with piped stdin) and Scenario 1 tests: `match_fast_path("fai git pull da github")` / `("run git status")` yield `FastPath::Cmd`, negative queries yield `None`, `cmd_action_prompt` text, and e2e decline (`n` → "Action cancelled.", nothing recorded) vs confirm (`y` → executed and visible via `lens history`). | Files: `tests/magic_actions.rs` | Verify: `cargo test --test magic_actions -- scenario1`
- [x] **T3**: Add Scenario 2 tests: `harriet::parse_tool_eval_json` block JSON → `HarrietDecision::Block(reason)`, malformed JSON → `Pass` (fail-open), `SafetyChecker::load_default().check` hits `rm -rf /` / `git push --force` but not safe commands, and e2e a risky `?run …` query is gated/cancelled before any execution (no side effect, no history entry). | Files: `tests/magic_actions.rs` | Verify: `cargo test --test magic_actions -- scenario2`
- [x] **T4**: Add Scenario 3 tests: `action::parse_action` cleanly parses valid `goal`/`flow`/`flow_analyze` payloads (incl. multiline + extra whitespace), `strip_action` removes raw tags from displayed output, and malformed/unknown tags (`type="delete"`, missing attr, unclosed, empty payload) return `None` with text left unchanged (nothing executes). | Files: `tests/magic_actions.rs` | Verify: `cargo test --test magic_actions -- scenario3`
- [x] **T5**: Add Scenario 4 tests: in a `tempfile` dir with a `PLAN.md` containing `- [ ]` tasks, resume/continue queries (`riprendi`, `continua`, `resume`, `continue?`) yield `FastPath::FlowLoop`; with only `- [x]` tasks or no `PLAN.md` they yield `None`; plus edge cases (multiline payloads, extra whitespace, negative fast-path queries that must reach the LLM). | Files: `tests/magic_actions.rs` | Verify: `cargo test --test magic_actions`
- [x] **T6**: Final pass: run the full suite and confirm repo cleanliness — only `src/lib.rs` and `tests/magic_actions.rs` (plus any bug-fix diffs, if a test exposed a real bug) are added/updated. | Files: `tests/magic_actions.rs` | Verify: `cargo test --test magic_actions && cargo check --all-targets && git status --short`

## Execution Log

# Progress Log

## Goal
Add an automated smoke/integration test suite covering the 4 real-world magic action scenarios for '?' mode in lens (do NOT modify existing application logic unless a test exposes a real bug): 1. Inspect the existing test structure, parser module, fast-path router, harriet/SafetyChecker gating, and REPL action dispatcher. 2. Add comprehensive tests covering all 4 real scenarios: - Scenario 1 (Fast-path cmd): Queries like 'fai git pull da github' or 'run git status' match locally without calling the LLM, emit the cmd action confirmation, handle both decline ('n' -> no execution) and confirm ('y' -> executed + recorded in history). - Scenario 2 (Safety/harriet gating on risky cmd): A risky shell command action is evaluated through harriet eval --json / SafetyChecker fallback and is blocked or gated BEFORE execution. - Scenario 3 (Routing & parsing for goal / flow / flow_analyze): Valid <action type="goal">, <action type="flow">, and <action type="flow_analyze"> payloads are parsed cleanly, raw tags are stripped from displayed output, and malformed/unknown tags fail safely without executing anything. - Scenario 4 (PLAN.md resume fast-path): In a temporary directory containing a PLAN.md with unchecked '- [ ]' tasks, a resume/continue query triggers the 'flow loop' suggestion; with no pending tasks, it does not. 3. Verify edge cases: multiline payloads, extra whitespace, and negative fast-path queries (general questions that must still reach the LLM). 4. Run 'cargo check --all-targets' and 'cargo test' until all tests pass, and run 'git status' to confirm only intended test files were added or updated.

Next task: done

## T1 — Add `src/lib.rs` declaring every existing module as `pub mod` (additive only; `src/main.rs` untouched) so `tests/` can `use lens::…`. [2026-12-24 05:00:08]
- **Verify**: `cargo check --all-targets` passed (auto-verified by `flow`).

## T2 — Create `tests/magic_actions.rs` with shared helpers (temp dir + `LENS_HOME` isolation, binary runner with piped stdin) and Scenario 1 tests: `match_fast_path("fai git pull da github")` / `("run git status")` yield `FastPath::Cmd`, negative queries yield `None`, `cmd_action_prompt` text, and e2e decline (`n` → "Action cancelled.", nothing recorded) vs confirm (`y` → executed and visible via `lens history`). [2026-12-24 05:12:39]
- **Verify**: `cargo test --test magic_actions -- scenario1` passed (auto-verified by `flow`).

## T3 — Add Scenario 2 tests: `harriet::parse_tool_eval_json` block JSON → `HarrietDecision::Block(reason)`, malformed JSON → `Pass` (fail-open), `SafetyChecker::load_default().check` hits `rm -rf /` / `git push --force` but not safe commands, and e2e a risky `?run …` query is gated/cancelled before any execution (no side effect, no history entry). [2026-12-24 05:17:13]
- **Verify**: `cargo test --test magic_actions -- scenario2` passed (auto-verified by `flow`).

## T4 — Add Scenario 3 tests: `action::parse_action` cleanly parses valid `goal`/`flow`/`flow_analyze` payloads (incl. multiline + extra whitespace), `strip_action` removes raw tags from displayed output, and malformed/unknown tags (`type="delete"`, missing attr, unclosed, empty payload) return `None` with text left unchanged (nothing executes). [2026-12-24 05:19:22]
- **Verify**: `cargo test --test magic_actions -- scenario3` passed (auto-verified by `flow`).

## T5 — Add Scenario 4 tests: in a `tempfile` dir with a `PLAN.md` containing `- [ ]` tasks, resume/continue queries (`riprendi`, `continua`, `resume`, `continue?`) yield `FastPath::FlowLoop`; with only `- [x]` tasks or no `PLAN.md` they yield `None`; plus edge cases (multiline payloads, extra whitespace, negative fast-path queries that must reach the LLM). [2026-12-24 05:21:30]
- **Verify**: `cargo test --test magic_actions` passed (auto-verified by `flow`).

## T6 — Final pass: run the full suite and confirm repo cleanliness — only `src/lib.rs` and `tests/magic_actions.rs` (plus any bug-fix diffs, if a test exposed a real bug) are added/updated. [2026-12-24 05:22:01]
- **Verify**: `cargo test --test magic_actions && cargo check --all-targets && git status --short` passed (auto-verified by `flow`).
