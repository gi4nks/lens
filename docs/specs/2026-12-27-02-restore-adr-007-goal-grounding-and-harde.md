# Spec: Restore ADR-007 goal grounding and harden goal persistence, policy verification, and budgets in `src/goal.rs`, closing F-14–F-22 from `docs/ROBUSTNESS-REVIEW.md` on top of v4.2.0 while preserving `CONTEXT.md` invariants 1, 3, and 6. Final `make lint && make test`, archive, bump, push, and `make install` remain with `flow complete`.

- **Date**: 2026-12-27 04:22:25 +0000
- **Branch**: flow/p1-2-restore-adr-007-goal-ground-20261227
- **Status**: Completed (5/5 tasks)

## Goal

Restore ADR-007 goal grounding and harden goal persistence, policy verification, and budgets in `src/goal.rs`, closing F-14–F-22 from `docs/ROBUSTNESS-REVIEW.md` on top of v4.2.0 while preserving `CONTEXT.md` invariants 1, 3, and 6. Final `make lint && make test`, archive, bump, push, and `make install` remain with `flow complete`.

## Non-Negotiable Constraints

- Do not change public function signatures (`run_goal`, `run_goal_async_with_approval`, `resume_goal`, `load_goal_records`, `save_goal_record`, `GoalRecord`) so daemon, CLI, and REPL call sites stay intact; use private helpers to inject test doubles.
- Keep invariant 3 (redact secrets at every boundary) and invariant 6 (grounded answers): all model replies, parse errors, streaming previews, transcript text, and persisted `GoalRecord` string fields must be redacted and bounded.
- Keep invariant 1 (workspace confinement): resumed cwd must canonicalize inside the approved workspace root and require explicit `[y/N]` user confirmation.
- Keep P0 fail-open/fail-closed Harriet behavior: local `SafetyChecker` still applies when Harriet is unavailable, and any `done` summary that Harriet does not pass is rejected (fail closed).
- Prefer surgical `edit` changes; keep code minimal and clippy-clean (`cargo clippy --all-targets -- -D warnings`). No whole-repo lint/full-suite commands in per-task `Verify:`.
- Deterministic tests use `tempfile::TempDir`, local mock SSE/HTTP servers, and mock Harriet shell scripts; no live provider or remote host calls.

## Tasks

- [x] **T1**: Ground every goal turn with `build_cwd_context` + `extract_mentioned_files_context`, bound the cumulative transcript by characters/turns with `bound_transcript`, forward redacted bounded `on_chunk` streaming progress, explicitly treat `MAX_GOAL_STEPS = 8` as a model-turn cap, and ensure parse-error text echoed to stderr/transcript is redacted (F-14, F-16, F-17, F-22). | Files: `src/goal.rs`, `src/tools.rs`, `src/harriet.rs` | Verify: `cargo test --lib goal::tests`
- [x] **T2**: Remove `harriet_stop_checked` and the `step < MAX_GOAL_STEPS` skip so `eval_turn("stop", ...)` runs on every `done` summary; thread an optional private Harriet binary override for deterministic tests; keep fail-closed rejection on `Block`/`Context`/`Unavailable` and update the daemon policy test expectation that previously relied on the one-shot skip (F-15). | Files: `src/goal.rs`, `src/harriet.rs`, `tests/daemon_policy.rs` | Verify: `cargo test --lib goal::tests && cargo test --test daemon_policy`
- [x] **T3**: Harden `~/.lens/goals.json`: exclusive `flock` via a lock file, unique temp names with `create_new` + atomic rename, `load_goal_records_checked` with explicit corrupt-JSON reporting and refusal to overwrite, and monotonic/random suffix in generated `goal-{secs}-{pid}-...` IDs; add TempDir tests for concurrent saves, corrupt JSON, and unique IDs, keeping `sanitize_goal_record` redaction of all `GoalRecord` fields (F-18, F-19, F-21). | Files: `src/goal.rs` | Verify: `cargo test --lib goal::tests`
- [x] **T4**: Require explicit user confirmation and canonical workspace validation of any resumed `cwd` (reject missing, symlink-escaped, or out-of-workspace roots instead of silently falling back), inject grounding context on resume via the shared helpers, expose a private confirmation-injectable resume entry point, and add deterministic resume-cwd rejection tests (F-20). | Files: `src/goal.rs`, `src/commands.rs`, `src/main.rs` | Verify: `cargo test --lib goal::tests`
- [x] **T5**: Context sync: update `CONTEXT.md` (replace-don't-append, under 100 lines) and update ADR-007 to document actual per-turn grounding, every-`done` Harriet stop checks, transcript/stream budgets, 8-model-turn cap semantics, locked goals.json persistence, and confirmed resume cwd — no new ADR because ADR-007 covers these decisions. | Files: `CONTEXT.md`, `docs/adr/007-workspace-confined-tools-and-goal-loop.md` | Verify: `flow context check`

## Execution Log

# Progress Log

## Goal
P1 #2 — Restore ADR-007 goal grounding and harden goal persistence/budget in Lens (/srv/data/Projects/github/gi4nks/lens), closing F-14–F-22 from `docs/ROBUSTNESS-REVIEW.md` on top of v4.1.0 (P0 cancellation + redaction already landed). Scope: `src/goal.rs`, `src/harriet.rs` (if needed for `eval_turn("stop")`), and deterministic tests. Preserve `CONTEXT.md` invariants 3 and 6. 1. Call the existing `build_cwd_context` and `extract_mentioned_files_context` helpers in `execute_goal_loop` / `resume_goal` (and pass bounded context to each model turn), ending the ADR-007 deviation where they were never used (F-22, invariant 6). 2. Run Harriet `eval_turn("stop", ...)` on **every** `done` summary (remove the one-shot `harriet_stop_checked` flag and the `step < MAX_GOAL_STEPS` skip), keeping fail-closed policy behavior from P0 (F-15). 3. Budget the cumulative transcript size (bounded characters/turns) and forward `on_chunk` streaming progress to the user (F-17); separate the 8-step turn budget from progress-bearing actions or document clearly that 8 is a turn cap (F-14). 4. Harden `~/.lens/goals.json`: use a file lock plus unique temp names (not `goals.json.tmp.<pid>`), report corrupt JSON explicitly instead of silently returning `Vec::new()` and overwriting it, add a monotonic/random suffix to `goal-{secs}-{pid}` IDs to prevent collisions, and require explicit user confirmation of any resumed `cwd` with workspace validation (F-19, F-20, F-21). 5. Ensure `redact_secrets` is applied to parse-error text echoed to stderr/transcript (F-16) and to all `GoalRecord` fields (P0 should already cover this — verify and keep). 6. Add deterministic Rust tests (TempDir goals.json, concurrent saves, corrupt JSON, long transcript, mock Harriet stop on final step, resume cwd rejection). 7. Verify `make lint && make test`. `flow complete` will archive the spec, bump, push and `make install`.

Next task: done

## T1 — Ground every goal turn with `build_cwd_context` + `extract_mentioned_files_context`, bound the cumulative transcript by characters/turns with `bound_transcript`, forward redacted bounded `on_chunk` streaming progress, explicitly treat `MAX_GOAL_STEPS = 8` as a model-turn cap, and ensure parse-error text echoed to stderr/transcript is redacted (F-14, F-16, F-17, F-22). [2026-12-27 04:11:20]
- **Verify**: `cargo test --lib goal::tests` passed (auto-verified by `flow`).

## T2 — Remove `harriet_stop_checked` and the `step < MAX_GOAL_STEPS` skip so `eval_turn("stop", ...)` runs on every `done` summary; thread an optional private Harriet binary override for deterministic tests; keep fail-closed rejection on `Block`/`Context`/`Unavailable` and update the daemon policy test expectation that previously relied on the one-shot skip (F-15). [2026-12-27 04:14:17]
- **Verify**: `cargo test --lib goal::tests && cargo test --test daemon_policy` passed (auto-verified by `flow`).

## T3 — Harden `~/.lens/goals.json`: exclusive `flock` via a lock file, unique temp names with `create_new` + atomic rename, `load_goal_records_checked` with explicit corrupt-JSON reporting and refusal to overwrite, and monotonic/random suffix in generated `goal-{secs}-{pid}-...` IDs; add TempDir tests for concurrent saves, corrupt JSON, and unique IDs, keeping `sanitize_goal_record` redaction of all `GoalRecord` fields (F-18, F-19, F-21). [2026-12-27 04:15:48]
- **Verify**: `cargo test --lib goal::tests` passed (auto-verified by `flow`).

## T4 — Require explicit user confirmation and canonical workspace validation of any resumed `cwd` (reject missing, symlink-escaped, or out-of-workspace roots instead of silently falling back), inject grounding context on resume via the shared helpers, expose a private confirmation-injectable resume entry point, and add deterministic resume-cwd rejection tests (F-20). [2026-12-27 04:18:38]
- **Verify**: `cargo test --lib goal::tests` passed (auto-verified by `flow`).

## T5 — Context sync: update `CONTEXT.md` (replace-don't-append, under 100 lines) and update ADR-007 to document actual per-turn grounding, every-`done` Harriet stop checks, transcript/stream budgets, 8-model-turn cap semantics, locked goals.json persistence, and confirmed resume cwd — no new ADR because ADR-007 covers these decisions. [2026-12-27 04:22:02]
- **Verify**: `flow context check` passed (auto-verified by `flow`).
