# Spec: Fix two UX bugs in lens v1.7.1 '?' fast-path / action confirmation:

- **Date**: 2026-12-24 05:54:59 +0000
- **Branch**: flow/fix-two-bugs-in-lens-v1-7-1-fast-20261224
- **Status**: Completed (3/3 tasks)

## Goal

Fix two UX bugs in lens v1.7.1 '?' fast-path / action confirmation:

## Non-Negotiable Constraints

- Rust edition 2021, no new dependencies; keep `fastpath` deterministic and
  purely local (the only external probe allowed is a best-effort `git remote`
  lookup in `cwd`, failing closed to "not a remote").
- Safety invariants preserved: harriet + `SafetyChecker` gating and
  `confirm_stdin` y/n semantics unchanged; only the duplicated prompt suffix
  is removed.
- Surgical `edit`-style changes only; do not refactor unrelated modules.
- Do not change public signatures used by `tests/magic_actions.rs`
  (`match_fast_path`, `cmd_action_prompt`, `FastPath`) beyond the bug fixes.
- No whole-repo lint/full-suite commands in per-task `Verify:`; leave
  `cargo check --all-targets` and full `cargo test` green-up to `flow complete`.

## Tasks

- [x] **T1**: In `src/fastpath.rs`, add known-command extraction (git pull/fetch/status/rebase, cargo check/test, plus generic first-token passthrough) and strip trailing IT/EN prepositional clauses (`da`, `from`, `su`, `on`, …) from the remainder unless the clause token matches a configured git remote (new best-effort `git_remote_exists(name, cwd)` helper running `git remote`); update/add unit tests: `"fai git pull da github"` → `"git pull"`, `"run git status"` → `"git status"`, remote-preservation case with a real temp git repo (`git remote add origin …`), and ensure existing prefix tests (`esegui ls -la`, `check disk usage`, etc.) still pass. | Files: `src/fastpath.rs` | Verify: `cargo test --lib fastpath && cargo check --lib`
- [x] **T2**: Fix the duplicate `[y/N]:` prompt: add a raw-prompt confirm helper in `src/safety.rs` (prints the prompt verbatim, no extra `" [y/N]: "` suffix, same y/yes parsing) and use it in `repl::run_cmd_action` for `cmd_action_prompt(cmd)` (leave `confirm_stdin` and other call sites untouched); keep `cmd_action_prompt` text unchanged and add a repl unit test asserting the rendered confirmation contains exactly one `[y/N]` occurrence. | Files: `src/safety.rs`, `src/repl.rs` | Verify: `cargo test --lib safety && cargo test --lib repl && cargo check --lib`
- [x] **T3**: Update `tests/magic_actions.rs` scenario 1: change the `match_fast_path("fai git pull da github")` expectation from `Cmd("git pull da github")` to `Cmd("git pull")`, add a single-prompt-format assertion (e2e `? run echo …` output contains exactly one `[y/N]` occurrence), and keep decline/confirm e2e scenarios green. | Files: `tests/magic_actions.rs` | Verify: `cargo test --test magic_actions`

## Execution Log

# Progress Log

## Goal
Fix two bugs in lens v1.7.1 '?' fast-path and action confirmation UX: 1. In the pre-LLM fast-path for '?' queries, stop treating the entire remainder after imperative verbs ('fai', 'esegui', 'run') as a literal shell command. Extract known command prefixes (e.g. git pull/fetch/status/rebase, cargo check/test) and strip trailing natural-language prepositional clauses in IT/EN (e.g. 'da github', 'from github', 'su origin') unless they match a real configured git remote. 2. Fix the duplicate '[y/N]:' confirmation prompt shown before executing a suggested cmd action (ensure only one prompt line is rendered). 3. Add unit tests for 'fai git pull da github' -> 'git pull', 'run git status' -> 'git status', valid explicit remote preservation, and single-prompt formatting. 4. Run 'cargo check --all-targets' and 'cargo test' until green.

Next task: done

## T1 — In `src/fastpath.rs`, add known-command extraction (git pull/fetch/status/rebase, cargo check/test, plus generic first-token passthrough) and strip trailing IT/EN prepositional clauses (`da`, `from`, `su`, `on`, …) from the remainder unless the clause token matches a configured git remote (new best-effort `git_remote_exists(name, cwd)` helper running `git remote`); update/add unit tests: `"fai git pull da github"` → `"git pull"`, `"run git status"` → `"git status"`, remote-preservation case with a real temp git repo (`git remote add origin …`), and ensure existing prefix tests (`esegui ls -la`, `check disk usage`, etc.) still pass. [2026-12-24 05:50:03]
- **Verify**: `cargo test --lib fastpath && cargo check --lib` passed (auto-verified by `flow`).

## T2 — Fix the duplicate `[y/N]:` prompt: add a raw-prompt confirm helper in `src/safety.rs` (prints the prompt verbatim, no extra `" [y/N]: "` suffix, same y/yes parsing) and use it in `repl::run_cmd_action` for `cmd_action_prompt(cmd)` (leave `confirm_stdin` and other call sites untouched); keep `cmd_action_prompt` text unchanged and add a repl unit test asserting the rendered confirmation contains exactly one `[y/N]` occurrence. [2026-12-24 05:52:32]
- **Verify**: `cargo test --lib safety && cargo test --lib repl && cargo check --lib` passed (auto-verified by `flow`).

## T3 — Update `tests/magic_actions.rs` scenario 1: change the `match_fast_path("fai git pull da github")` expectation from `Cmd("git pull da github")` to `Cmd("git pull")`, add a single-prompt-format assertion (e2e `? run echo …` output contains exactly one `[y/N]` occurrence), and keep decline/confirm e2e scenarios green. [2026-12-24 05:53:56]
- **Verify**: `cargo test --test magic_actions` passed (auto-verified by `flow`).
