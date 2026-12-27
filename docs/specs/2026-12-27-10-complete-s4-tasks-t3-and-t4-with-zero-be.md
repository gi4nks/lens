# Spec: Complete S4 tasks T3 and T4 with zero behavioral change: drive completion/help from `crate::registry` and migrate slash dispatch to `registry::find_slash_command(...).map(|c| c.handler)`, preserving exact suggestions, help text, aliases, arguments, ordering, and error messages on `main@4.4.0` (`--bump skip`; no `Cargo.toml`/`Cargo.lock`/tag changes).

- **Date**: 2026-12-27 09:54:41 +0000
- **Branch**: flow/complete-s4-tasks-t3-and-t4-in-l-20261227
- **Status**: Completed (2/2 tasks)

## Goal

Complete S4 tasks T3 and T4 with zero behavioral change: drive completion/help from `crate::registry` and migrate slash dispatch to `registry::find_slash_command(...).map(|c| c.handler)`, preserving exact suggestions, help text, aliases, arguments, ordering, and error messages on `main@4.4.0` (`--bump skip`; no `Cargo.toml`/`Cargo.lock`/tag changes).

## Non-Negotiable Constraints

- Surgical `edit` only; do not modify application behavior, `Cargo.toml`, `Cargo.lock`, `.flow.toml`, `CONTEXT.md`, or ADRs; do not create tags.
- `src/registry.rs` is the sole leaf catalog: no `crate::commands`/`crate::repl` imports there; keep acyclic `main → repl → commands → orchestration → feature modules`.
- Preserve `helper::SLASH_COMMANDS` compatibility path by re-exporting `crate::registry::SLASH_COMMAND_NAMES` (same `&[&str]` type and 40-entry order), dynamic `cd`/`make`/`git` branch/`ssh` host completion, `print_help` output, `/` and `/help` aliases, preset names, and all usage/error strings.
- One arm per `SlashHandler` variant in dispatch; `0 crate::repl`/`repl::` imports in `src/commands.rs` and `src/commands/*` (enforced by `tests/module_split.rs`).
- Never weaken line bounds in `tests/module_split.rs`; leave `make lint && make test` and global lint/full-suite checks to `flow complete`.

## Tasks

- [x] **T1**: Drive tab-completion and help rendering from `crate::registry`: in `src/helper.rs` remove the duplicated `pub const SLASH_COMMANDS` (re-export `crate::registry::SLASH_COMMAND_NAMES as SLASH_COMMANDS`), remove unused `THEME_NAMES` import and static completion pools from `subcommand_candidates`, delegate static pools to `crate::registry::subcommand_completion` while keeping executable/`cd`/`make`/`git`/`ssh` completion; in `src/ui.rs` rewrite `print_help` to iterate `crate::registry::HELP_CATEGORIES` (preserving `accent`/`branch`/`warn`/`ok` styling and header order) and `crate::registry::help_rows()` via `help_row`, removing the 24 hardcoded rows. Add snapshot tests in `src/helper.rs` and `src/ui.rs` asserting exact pre-refactor completion candidates and rendered help rows/categories/order against `registry` outputs. | Files: `src/helper.rs`, `src/ui.rs`, `src/registry.rs` | Verify: `cargo test --lib helper:: && cargo test --lib ui:: && cargo test --lib registry:: && cargo check --tests`
- [x] **T2**: Migrate slash dispatch in `src/commands/dispatch.rs` to `crate::registry::find_slash_command(parts.first().copied().unwrap_or("")).map(|c| c.handler)` with one exhaustive `SlashHandler` arm, deriving provider preset from the matched `SlashCommand::preset` and unknown-command message from the raw first token; preserve all aliases (`/`, `/q`, `/quit`, `/settings`, `/use`, `/provider`, presets), arguments, and usage/error strings. Add/extend dispatch tests in `src/commands/tests.rs` covering alias and preset routing plus the unchanged unknown-command message, and confirm the layering guard stays green. | Files: `src/commands/dispatch.rs`, `src/commands/tests.rs`, `src/registry.rs`, `src/commands.rs`, `tests/module_split.rs` | Verify: `cargo test --lib commands:: && cargo test --test module_split && cargo check --tests`

## Execution Log

# Progress Log

## Goal
Complete S4 tasks T3 and T4 in Lens (/srv/data/Projects/github/gi4nks/lens) on `main@4.4.0`, where `src/registry.rs` (14 `ToolDescriptor`s, 40 `SlashCommand`s) and T2 tool-consumer migration are already committed. `--bump skip`: do NOT modify Cargo.toml/Cargo.lock or create tags. ZERO behavioral change; `make lint && make test` green. Write a fresh 2-task PLAN.md (mark `- [x]` on disk after each task's Verify): - **T1 (was T3)**: Drive tab-completion and help rendering from `crate::registry` (`SLASH_COMMAND_NAMES`, `help_rows`, `subcommand_completion`): remove the duplicated `pub const SLASH_COMMANDS` at `src/helper.rs:16` (re-export from registry instead) and the duplicated help rows in `src/ui.rs:112-277`. Preserve exact completion suggestions, help strings, categories and ordering. Add tests comparing help/completion snapshots before vs after where feasible. - **T2 (was T4)**: Migrate slash dispatch in `src/commands/dispatch.rs` to `registry::find_slash_command(...).map(|c| c.handler)` with one arm per `SlashHandler` variant, replacing the duplicated hardcoded dispatch table while preserving exact command aliases, arguments and error messages. Keep `0 crate::repl`/`repl::` imports in `src/commands.rs` and `src/commands/*`. Run `make lint && make test` and `flow context check`. `flow complete --bump skip -y` will archive the spec, merge, push to `origin` and `github`, `make install` WITHOUT bump.

Next task: done

## T1 — Drive tab-completion and help rendering from `crate::registry`: in `src/helper.rs` remove the duplicated `pub const SLASH_COMMANDS` (re-export `crate::registry::SLASH_COMMAND_NAMES as SLASH_COMMANDS`), remove unused `THEME_NAMES` import and static completion pools from `subcommand_candidates`, delegate static pools to `crate::registry::subcommand_completion` while keeping executable/`cd`/`make`/`git`/`ssh` completion; in `src/ui.rs` rewrite `print_help` to iterate `crate::registry::HELP_CATEGORIES` (preserving `accent`/`branch`/`warn`/`ok` styling and header order) and `crate::registry::help_rows()` via `help_row`, removing the 24 hardcoded rows. Add snapshot tests in `src/helper.rs` and `src/ui.rs` asserting exact pre-refactor completion candidates and rendered help rows/categories/order against `registry` outputs. [2026-12-27 09:51:08]
- **Verify**: `cargo test --lib helper:: && cargo test --lib ui:: && cargo test --lib registry:: && cargo check --tests` passed (auto-verified by `flow`).

## T2 — Migrate slash dispatch in `src/commands/dispatch.rs` to `crate::registry::find_slash_command(parts.first().copied().unwrap_or("")).map(|c| c.handler)` with one exhaustive `SlashHandler` arm, deriving provider preset from the matched `SlashCommand::preset` and unknown-command message from the raw first token; preserve all aliases (`/`, `/q`, `/quit`, `/settings`, `/use`, `/provider`, presets), arguments, and usage/error strings. Add/extend dispatch tests in `src/commands/tests.rs` covering alias and preset routing plus the unchanged unknown-command message, and confirm the layering guard stays green. [2026-12-27 09:54:23]
- **Verify**: `cargo test --lib commands:: && cargo test --test module_split && cargo check --tests` passed (auto-verified by `flow`).
