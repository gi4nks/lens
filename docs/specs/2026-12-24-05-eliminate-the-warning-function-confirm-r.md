# Spec: Eliminate the `warning: function confirm_raw is never used` (dead_code) at

- **Date**: 2026-12-24 06:52:00 +0000
- **Branch**: flow/add-persistent-exact-match-auto-20261224
- **Status**: Completed (1/1 tasks)

## Goal

Eliminate the `warning: function confirm_raw is never used` (dead_code) at

## Non-Negotiable Constraints

- Surgical edits only: touch only `src/safety.rs`; do not refactor
  `confirm_stdin`, `confirm_choice_raw`, `parse_confirm_choice`, or any other
  module.
- Remove the dead function outright; do NOT suppress the warning with
  `#[allow(dead_code)]` or by restructuring module visibility.
- Preserve domain invariants: `confirm_stdin` y/n gate and redaction
  behavior remain untouched (CONTEXT.md invariants 2–3).
- Update the `confirm_choice_raw` doc comment, which currently says
  "Like [`confirm_raw`], but ..." — rewrite it so it no longer references
  the removed function (no broken intra-doc links).
- Do not change any public signature or return value of remaining functions.

## Tasks

- [x] **T1**: Delete the unused `pub fn confirm_raw` (and its doc comment) from `src/safety.rs`, and rewrite the `confirm_choice_raw` doc comment to drop the stale `[`confirm_raw`]` reference (describe it as reading a line from stdin and returning a `ConfirmChoice`, prompt printed verbatim). | Files: `src/safety.rs` | Verify: `! cargo check --all-targets 2>&1 | grep -q confirm_raw && cargo test --lib safety`

## Execution Log

# Progress Log

## Goal
Add persistent exact-match auto-approval for safe '?' suggested commands in lens: ...

Next task: done

## T1 — Add `#[serde(default)] pub auto_approve_cmds: BTreeSet<String>` and exact-match helpers (`is_auto_approved`, `add_auto_approved`, `remove_auto_approved`) to `LensConfig` (rejecting empty/whitespace-only entries); add unit tests for defaults, backward-compatible deserialization, save/reload round-trip, and exact-match-only semantics (no prefix/substring/wildcard matches). [2026-12-24 06:07:53]
- **Verify**: `cargo test config::tests` passed (auto-verified by `flow`).

## T2 — Add `ConfirmChoice` (`Yes`, `No`, `Always`), pure `parse_confirm_choice(input: &str) -> ConfirmChoice`, and `confirm_choice_raw(prompt: &str) -> ConfirmChoice` while keeping `confirm_stdin` and `confirm_raw` unchanged; add unit tests covering `y`/`yes`, `a`/`always`, `n`/`no`, empty, whitespace, and unrecognized input (case-insensitive). [2026-12-24 06:09:38]
- **Verify**: `cargo test safety::tests` passed (auto-verified by `flow`).

## T4 — Add `/allow [list | add <cmd> | rm <cmd> | clear]` slash command (refusing unsafe commands on `add` via `SafetyChecker`, persisting changes via `save_config_to`), register `"/allow"` in `SLASH_COMMANDS`, document it in `print_help`, and add unit tests covering list/add/rm/clear and safety rejection in `commands::tests`. [2026-12-24 06:39:42]
- **Verify**: `cargo test commands::tests` passed (auto-verified by `flow`).

## T1 — Delete the unused `pub fn confirm_raw` (and its doc comment) from `src/safety.rs`, and rewrite the `confirm_choice_raw` doc comment to drop the stale `[`confirm_raw`]` reference (describe it as reading a line from stdin and returning a `ConfirmChoice`, prompt printed verbatim). [2026-12-24 06:49:47]
- **Verify**: `! cargo check --all-targets 2>&1 | grep -q confirm_raw && cargo test --lib safety` passed (auto-verified by `flow`).
