# Spec: Fix the GitHub CI `cargo fmt --check` failure by eliminating accumulated rustfmt drift across Rust sources/tests and aligning `.flow.toml`'s `[verify] gate` with `make check` so local flow verification matches CI (`fmt + clippy + test`), with no version bump or tag.

- **Date**: 2026-12-27 10:13:06 +0000
- **Branch**: flow/fix-github-ci-failure-on-lens-sr-20261227
- **Status**: Completed (4/4 tasks)

## Goal

Fix the GitHub CI `cargo fmt --check` failure by eliminating accumulated rustfmt drift across Rust sources/tests and aligning `.flow.toml`'s `[verify] gate` with `make check` so local flow verification matches CI (`fmt + clippy + test`), with no version bump or tag.

## Non-Negotiable Constraints

- Formatting only: no logic, behavior, API, or test assertion changes; do not modify `Cargo.toml` or `Cargo.lock` (`--bump skip`), do not create tags.
- Use surgical `edit` for `.flow.toml`; use `cargo fmt` / `rustfmt --edition 2021` only for whitespace/formatting normalization.
- Target of the `.flow.toml` gate is `make check` as defined in `Makefile` (`fmt lint test`, i.e. `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`).
- Final delivery (after this plan's tasks): `flow complete --bump skip -y` (archive, merge, push to `origin` Gitea, `make install` without version bump or new tag), then explicitly `git push github main` to trigger GitHub CI on the fixed commit.
- Do not create or edit `PROGRESS.md`; do not add a separate verification-only or documentation-sync task (no domain invariant, schema, public API, module boundary, dependency, or ADR change).

## Tasks

- [x] **T1**: Format Rust root module files (group A) with `rustfmt --edition 2021` — whitespace only | Files: `src/action.rs`, `src/ai.rs`, `src/commands.rs`, `src/daemon.rs`, `src/fastpath.rs`, `src/goal.rs`, `src/harriet.rs`, `src/helper.rs`, `src/lib.rs`, `src/orchestration.rs` | Verify: `rustfmt --edition 2021 --check src/action.rs src/ai.rs src/commands.rs src/daemon.rs src/fastpath.rs src/goal.rs src/harriet.rs src/helper.rs src/lib.rs src/orchestration.rs`
- [x] **T2**: Format remaining Rust root module files (group B) with `rustfmt --edition 2021` — whitespace only | Files: `src/policy.rs`, `src/registry.rs`, `src/repl.rs`, `src/safety.rs`, `src/ui.rs` | Verify: `rustfmt --edition 2021 --check src/policy.rs src/registry.rs src/repl.rs src/safety.rs src/ui.rs`
- [x] **T3**: Format nested source and integration test files (group C) with `rustfmt --edition 2021`, then confirm whole-crate formatting is clean and no logic/test changes were introduced | Files: `src/commands/config.rs`, `src/commands/dispatch.rs`, `src/commands/doctor.rs`, `src/commands/tests.rs`, `src/tools/dispatch_inner.rs`, `src/tools/git.rs`, `src/tools/tests.rs`, `tests/daemon_policy.rs`, `tests/daemon_robustness.rs`, `tests/magic_actions.rs` | Verify: `cargo fmt --check && git diff --stat`
- [x] **T4**: Update `.flow.toml` `[verify] gate` from `"make lint && make test"` to `"make check"` and verify full local check plus release build | Files: `.flow.toml` | Verify: `grep -F 'gate = "make check"' .flow.toml && make check && cargo build --release`

## Execution Log

# Progress Log

## Goal
Fix GitHub CI failure on Lens (/srv/data/Projects/github/gi4nks/lens) — formatting drift and missing fmt in the flow verify gate. `--bump skip`: do NOT modify Cargo.toml/Cargo.lock, do NOT create tags. Root cause: `.github/workflows/ci.yml` runs `cargo fmt --check`, but `.flow.toml:7 [verify] gate = "make lint && make test"` omits `cargo fmt --check`, so ~130 rustfmt diffs accumulated across `src/*.rs`, `src/*/*.rs`, `tests/*.rs` during the audit refactorings. Release workflow succeeded because it does not run fmt. 1. Run `cargo fmt` (formatting only — no logic changes) so `cargo fmt --check` passes cleanly. 2. Update `.flow.toml` `[verify] gate` from `"make lint && make test"` to `"make check"` (which runs `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`), aligning local flow verification with GitHub CI. 3. Verify locally with `make check` AND `cargo build --release` (both must pass); confirm `cargo fmt --check` is clean and no behavioral/test changes were introduced. 4. `flow complete --bump skip -y` will archive the spec, merge, push to `origin` (Gitea), `make install` WITHOUT any version bump or new tag. Then explicitly `git push github main` so GitHub CI is triggered on the fixed commit.

Next task: done

## T1 — Format Rust root module files (group A) with `rustfmt --edition 2021` — whitespace only [2026-12-27 10:09:49]
- **Verify**: `rustfmt --edition 2021 --check src/action.rs src/ai.rs src/commands.rs src/daemon.rs src/fastpath.rs src/goal.rs src/harriet.rs src/helper.rs src/lib.rs src/orchestration.rs` passed (auto-verified by `flow`).

## T2 — Format remaining Rust root module files (group B) with `rustfmt --edition 2021` — whitespace only [2026-12-27 10:10:19]
- **Verify**: `rustfmt --edition 2021 --check src/policy.rs src/registry.rs src/repl.rs src/safety.rs src/ui.rs` passed (auto-verified by `flow`).

## T3 — Format nested source and integration test files (group C) with `rustfmt --edition 2021`, then confirm whole-crate formatting is clean and no logic/test changes were introduced [2026-12-27 10:10:49]
- **Verify**: `cargo fmt --check && git diff --stat` passed (auto-verified by `flow`).

## T4 — Update `.flow.toml` `[verify] gate` from `"make lint && make test"` to `"make check"` and verify full local check plus release build [2026-12-27 10:12:51]
- **Verify**: `grep -F 'gate = "make check"' .flow.toml && make check && cargo build --release` passed (auto-verified by `flow`).
