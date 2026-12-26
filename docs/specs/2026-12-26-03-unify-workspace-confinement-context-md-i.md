# Spec: Unify workspace confinement (CONTEXT.md invariant 1) across Lens tools, context helpers, and daemon RPC — closing F-28, F-29, F-30, F-31, F-42 and L4 — with surgical, stack-consistent Rust changes and deterministic regression tests, without the R1/R5/R6 structural refactor.

- **Date**: 2026-12-26 21:09:46 +0000
- **Branch**: flow/p0-1-unify-workspace-confinement-20261226
- **Status**: Completed (4/4 tasks)

## Goal

Unify workspace confinement (CONTEXT.md invariant 1) across Lens tools, context helpers, and daemon RPC — closing F-28, F-29, F-30, F-31, F-42 and L4 — with surgical, stack-consistent Rust changes and deterministic regression tests, without the R1/R5/R6 structural refactor.

## Non-Negotiable Constraints

- Rust edition 2021, native inline terminal; no fullscreen TUI, no new dependencies, no structural R1/R5/R6 refactor.
- All filesystem/confinement reads and writes must use the canonical `resolve_within_workspace` helper in `src/tools.rs`, including non-existent creation targets; symlinks resolving outside the root must fail closed.
- Preserve existing public CLI/API shapes and behavior (including `DaemonRequest` wire format); use targeted `edit` calls rather than whole-file rewrites.
- Do not relax existing tests or whole-repo behavior; `make lint && make test` must pass.
- Re-verify canonical paths at use time where feasible (TOCTOU / F-28); document the residual openat/O_NOFOLLOW and non-existent-path limitation in code comments.
- Keep daemon `Ask`/`Goal` inside the daemon's approved workspace root (canonicalized launch cwd or a subdirectory thereof).

## Tasks

- [x] **T1**: Harden `src/tools.rs`: extend `resolve_within_workspace` to canonicalize the deepest existing ancestor for non-existent creation targets while failing closed on symlinked/dangling components and checking `starts_with(root_canon)`; add a use-time canonical re-check helper and apply it before every `cwd.join(...)` / resolved read or write (`build_cwd_context_with_docs`, `extract_mentioned_files_context`, `project.inspect`, `fs.read_file`, `fs.list_dir`, `fs.read_many`, `fs.apply_patch`, `fs.write_file`), documenting the TOCTOU/openat limitation. Route `fs.write_file` through `resolve_within_workspace`, remove the `contains("..")`/`is_absolute()` check, and show the resolved destination in the confirmation prompt. Insert `--` before `pattern` in `fs.grep` and bound `fs.grep`, `run_git`, `current_git_branch`, and `git_prompt_status` with `run_with_timeout`. | Files: `src/tools.rs` | Verify: `cargo test tools:: && cargo check --tests`
- [x] **T2**: Add daemon approved-workspace validation in `src/daemon.rs`: capture and canonicalize the daemon's launch cwd in `run_daemon`, pass that root into `handle_client`, and add `resolve_daemon_cwd` (canonicalize requested `cwd` relative to the approved root, reject absolute/`..`/symlink escapes) before `build_cwd_context` (`Ask`) and `run_goal_async` (`Goal`), returning a structured error response on rejection. Canonicalize the workspace cwd at the grounding call sites in `src/repl.rs` and `src/main.rs`. | Files: `src/daemon.rs`, `src/repl.rs`, `src/main.rs` | Verify: `cargo test daemon:: && cargo check --tests`
- [x] **T3**: Add deterministic TempDir regression tests with symlinks escaping the workspace: `fs.write_file` rejection of symlinked parents/leaves (no out-of-root writes) and acceptance of benign `v1..v2.txt` path resolution; `fs.grep` pattern starting with `-` treated as a literal pattern; context helper, mentioned-file, and `project.inspect` symlink rejection; daemon `cwd` validation for in-root, `..`, absolute-outside, symlink-escape, and `Ask`/`Goal` RPC rejection. Then gate with `make lint && make test`. | Files: `src/tools.rs`, `src/daemon.rs` | Verify: `cargo test tools:: && cargo test daemon:: && make lint && make test`
- [x] **T4**: Context sync (invariant/boundary change): update `CONTEXT.md` (replace-don't-append, under 100 lines) to record the canonical creation-path confinement, use-time re-verification, bounded `rg`/git helpers, and daemon approved workspace root; update `docs/adr/007-workspace-confined-tools-and-goal-loop.md` and `docs/adr/006-unix-socket-daemon-rpc.md` with those decisions and the TOCTOU limitation. | Files: `CONTEXT.md`, `docs/adr/006-unix-socket-daemon-rpc.md`, `docs/adr/007-workspace-confined-tools-and-goal-loop.md` | Verify: `flow context check`

## Execution Log

# Progress Log

## Goal
P0 #1 — Unify workspace confinement (invariant 1) in Lens (/srv/data/Projects/github/gi4nks/lens), closing F-28, F-29, F-30, F-31, F-42 and L4 from `docs/ROBUSTNESS-REVIEW.md`, `docs/audit-safety-policy-chain.md` and `docs/ARCHITECTURE-DEPENDENCY-REPORT.md`. Keep changes surgical and stack-consistent (Rust, `make lint && make test` gate); do NOT do the structural R1/R5/R6 refactor now. 1. `src/tools.rs`: route `fs.write_file` (:525-551) through the canonicalized `resolve_within_workspace` helper (:20-36), removing the ad-hoc `contains("..")`/`is_absolute()` check; show the resolved destination in the confirmation prompt. Canonicalize and re-check every `cwd.join(...)` context/helper read (`src/tools.rs:92-102,132-146,157-159,379-390`, `src/repl.rs:213-214`, `src/main.rs:154-155`, `src/daemon.rs:61`) so symlinked `AGENTS.md`/`README.md`/mentioned files cannot escape the root. Insert `--` before the untrusted `pattern` in `fs.grep` (:267-291) to block `rg` option injection, add a bounded timeout, and time-limit git helpers (:348-377). 2. `src/daemon.rs`: validate client-supplied `cwd` (:15-22,50,58-62,72,74-77) against the daemon's approved workspace root and canonicalize before use (reject arbitrary paths); keep `Ask` and `Goal` requests inside that boundary. 3. Re-verify canonical path at use time where feasible (TOCTOU symlink swap mitigation, F-28) or document the non-existent-path limitation in code comments. 4. Add deterministic Rust tests (TempDir with symlink escaping the workspace) covering: `fs.write_file` rejection of symlinked parents/leaves and benign `v1..v2.txt` acceptance, `fs.grep` pattern starting with `-`, context helper symlink rejection, daemon `cwd` validation. 5. Verify `make lint && make test`. `flow complete` will archive the spec, bump, push and `make install`.

Next task: done

## T1 — Harden `src/tools.rs`: extend `resolve_within_workspace` to canonicalize the deepest existing ancestor for non-existent creation targets while failing closed on symlinked/dangling components and checking `starts_with(root_canon)`; add a use-time canonical re-check helper and apply it before every `cwd.join(...)` / resolved read or write (`build_cwd_context_with_docs`, `extract_mentioned_files_context`, `project.inspect`, `fs.read_file`, `fs.list_dir`, `fs.read_many`, `fs.apply_patch`, `fs.write_file`), documenting the TOCTOU/openat limitation. Route `fs.write_file` through `resolve_within_workspace`, remove the `contains("..")`/`is_absolute()` check, and show the resolved destination in the confirmation prompt. Insert `--` before `pattern` in `fs.grep` and bound `fs.grep`, `run_git`, `current_git_branch`, and `git_prompt_status` with `run_with_timeout`. [2026-12-26 21:05:20]
- **Verify**: `cargo test tools:: && cargo check --tests` passed (auto-verified by `flow`).

## T2 — Add daemon approved-workspace validation in `src/daemon.rs`: capture and canonicalize the daemon's launch cwd in `run_daemon`, pass that root into `handle_client`, and add `resolve_daemon_cwd` (canonicalize requested `cwd` relative to the approved root, reject absolute/`..`/symlink escapes) before `build_cwd_context` (`Ask`) and `run_goal_async` (`Goal`), returning a structured error response on rejection. Canonicalize the workspace cwd at the grounding call sites in `src/repl.rs` and `src/main.rs`. [2026-12-26 21:06:45]
- **Verify**: `cargo test daemon:: && cargo check --tests` passed (auto-verified by `flow`).

## T3 — Add deterministic TempDir regression tests with symlinks escaping the workspace: `fs.write_file` rejection of symlinked parents/leaves (no out-of-root writes) and acceptance of benign `v1..v2.txt` path resolution; `fs.grep` pattern starting with `-` treated as a literal pattern; context helper, mentioned-file, and `project.inspect` symlink rejection; daemon `cwd` validation for in-root, `..`, absolute-outside, symlink-escape, and `Ask`/`Goal` RPC rejection. Then gate with `make lint && make test`. [2026-12-26 21:08:43]
- **Verify**: `cargo test tools:: && cargo test daemon:: && make lint && make test` passed (auto-verified by `flow`).

## T4 — Context sync (invariant/boundary change): update `CONTEXT.md` (replace-don't-append, under 100 lines) to record the canonical creation-path confinement, use-time re-verification, bounded `rg`/git helpers, and daemon approved workspace root; update `docs/adr/007-workspace-confined-tools-and-goal-loop.md` and `docs/adr/006-unix-socket-daemon-rpc.md` with those decisions and the TOCTOU limitation. [2026-12-26 21:09:43]
- **Verify**: `flow context check` passed (auto-verified by `flow`).
