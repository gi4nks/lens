# Spec: Make all `harriet` CLI invocations in lens match the installed harriet CLI's

- **Date**: 2026-12-24 05:37:59 +0000
- **Branch**: flow/fix-the-harriet-cli-integration-20261224
- **Status**: Completed (3/3 tasks)

## Goal

Make all `harriet` CLI invocations in lens match the installed harriet CLI's

## Non-Negotiable Constraints

- All harriet spawning lives in `src/harriet.rs` only; do not change the
  public API of `eval_tool`, `eval_turn`, `run_doctor`, or
  `HarrietDecision` (callers in `repl.rs`, `tools.rs`, `goal.rs`,
  `commands.rs` stay untouched).
- Keep the Harriet bridge fail-open (ADR-004): missing binary, spawn error,
  non-zero exit, or unparseable output must yield `HarrietDecision::Pass` so
  the local `SafetyChecker` still applies.
- Preserve the trivial-readonly skip in `eval_tool` and the existing JSON
  parsing (`parse_tool_eval_json`, `parse_turn_eval_json`) unchanged.
- Prefer surgical `edit`s to `src/harriet.rs`; do not reformat or refactor
  unrelated code.
- Do not add whole-repo lints (`clippy -- -D warnings`, `make check`) to
  per-task Verify; leave those to `flow complete`.
- Do not create or edit `PROGRESS.md`.

## Tasks

- [x] **T1**: Determine the installed harriet CLI contract — run `harriet --help`, `harriet eval --help`, and `harriet doctor --help` and note the exact supported flags and JSON output shape (confirm `--cwd` is unsupported and whether `--tool/--cmd/--path/--event/--prompt/--json` are valid); if the binary is absent, note that and rely on removing `--cwd` per the reported error. | Files: (none — investigation only) | Verify: `harriet --help 2>&1 | head -40; harriet eval --help 2>&1 | head -40; harriet doctor --help 2>&1 | head -30`
- [x] **T2**: In `src/harriet.rs`, remove the `--cwd` argument from `eval_tool`, `eval_turn`, and `run_doctor`; pass working-directory context via `Command::current_dir(cwd)` instead; extract argument construction into small pure helpers (e.g. `harriet_eval_tool_args`, `harriet_eval_turn_args`) used by the spawn sites so the exact argv is testable without spawning the binary. | Files: `src/harriet.rs` | Verify: `cargo check --all-targets && cargo test --lib harriet`
- [x] **T3**: Add unit tests in `src/harriet.rs` asserting the exact argv produced by the argument helpers (no `--cwd`, correct `--tool/--cmd/--path/ --event/--prompt/--json` ordering) and the graceful fallback: `parse_tool_eval_json`/`parse_turn_eval_json` return `Pass` on unexpected output, and doctor/eval paths remain fail-open; then build and confirm `lens doctor` reports harriet OK. | Files: `src/harriet.rs` | Verify: `cargo test --lib harriet && cargo build && ./target/debug/lens doctor`

## Execution Log

# Progress Log

## Goal
Fix the harriet CLI integration mismatch in lens (unexpected argument '--cwd' found): 1. Run 'harriet --help' and 'harriet eval --help' (or inspect the harriet CLI invocation code in lens) to determine the exact supported flags and JSON contract of the installed harriet version. 2. Locate every place in lens where 'harriet' is invoked (e.g. 'harriet eval --json', 'harriet doctor', SafetyChecker fallback) and remove or replace the unsupported '--cwd' flag so invocations match the current harriet CLI (use process current_dir() if working directory context is needed). 3. Update or add unit tests verifying the exact argument list passed to harriet and verifying graceful fallback to SafetyChecker if harriet fails or returns unexpected output. 4. Run 'cargo check --all-targets', 'cargo test', and verify with 'lens doctor' (or the built binary) that harriet reports OK instead of 'unexpected argument --cwd'.

Next task: done

## T1 — Determine the installed harriet CLI contract — run `harriet --help`, `harriet eval --help`, and `harriet doctor --help` and note the exact supported flags and JSON output shape (confirm `--cwd` is unsupported and whether `--tool/--cmd/--path/--event/--prompt/--json` are valid); if the binary is absent, note that and rely on removing `--cwd` per the reported error. [2026-12-24 05:31:49]
- **Verify**: `harriet --help 2>&1 | head -40; harriet eval --help 2>&1 | head -40; harriet doctor --help 2>&1 | head -30` passed (auto-verified by `flow`).

## T2 — In `src/harriet.rs`, remove the `--cwd` argument from `eval_tool`, `eval_turn`, and `run_doctor`; pass working-directory context via `Command::current_dir(cwd)` instead; extract argument construction into small pure helpers (e.g. `harriet_eval_tool_args`, `harriet_eval_turn_args`) used by the spawn sites so the exact argv is testable without spawning the binary. [2026-12-24 05:34:57]
- **Verify**: `cargo check --all-targets && cargo test --lib harriet` passed (auto-verified by `flow`).

## T3 — Add unit tests in `src/harriet.rs` asserting the exact argv produced by the argument helpers (no `--cwd`, correct `--tool/--cmd/--path/ --event/--prompt/--json` ordering) and the graceful fallback: `parse_tool_eval_json`/`parse_turn_eval_json` return `Pass` on unexpected output, and doctor/eval paths remain fail-open; then build and confirm `lens doctor` reports harriet OK. [2026-12-24 05:37:10]
- **Verify**: `cargo test --lib harriet && cargo build && ./target/debug/lens doctor` passed (auto-verified by `flow`).
