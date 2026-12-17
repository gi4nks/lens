# Spec: Add unit tests for `parse_openai_sse_data` in the existing `#[cfg(test)] mod tests` of `src/ai.rs` covering edge cases (malformed/truncated JSON, empty/whitespace-only string, empty `choices` array, `delta` without `content`, `content` empty/null) with no production logic changes, then update the `## 11. Implementation Status` sections in `AGENTS.md` and `README.md` (dated 2026-12-17) as required by the `scripts/verify-docs.py --staged` hook, and finish with fmt/clippy/test verification.

- **Date**: 2026-12-17 10:30:49 +0000
- **Branch**: flow/fix-test-chiudi-il-coverage-gap-20261217
- **Status**: Completed (3/3 tasks)

## Goal

Add unit tests for `parse_openai_sse_data` in the existing `#[cfg(test)] mod tests` of `src/ai.rs` covering edge cases (malformed/truncated JSON, empty/whitespace-only string, empty `choices` array, `delta` without `content`, `content` empty/null) with no production logic changes, then update the `## 11. Implementation Status` sections in `AGENTS.md` and `README.md` (dated 2026-12-17) as required by the `scripts/verify-docs.py --staged` hook, and finish with fmt/clippy/test verification.

## Non-Negotiable Constraints

- Do NOT modify production logic in `src/ai.rs` — tests only, inside the existing `#[cfg(test)] mod tests`.
- Do NOT modify any other application code or configuration files.
- ESM/edition constraints: Rust edition 2021; use `cargo` toolchain already in the repo.
- Prefer surgical `edit` operations; do not rewrite whole files.
- Docs updates must describe the new SSE tests and mention compatibility with `scripts/verify-docs.py --staged`; keep entries appended/updated in place, per repo HISTORY/AGENTS conventions.
- Final gate must pass: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`.

## Tasks

- [x] **T1**: Add unit tests for `parse_openai_sse_data` edge cases (malformed/truncated JSON, empty/whitespace string, empty `choices`, `delta` missing `content`, `content` empty/null — assert `None`/expected values, no panic) inside `mod tests` of `src/ai.rs`. | Files: `src/ai.rs` | Verify: `cargo test ai::tests --quiet && cargo clippy --all-targets -- -D warnings`
- [x] **T2**: Update `## 11. Implementation Status` in `AGENTS.md` and `README.md` with a 2026-12-17 entry describing the new SSE parsing tests in `src/ai.rs` (required by the verify-docs staged hook). | Files: `AGENTS.md`, `README.md` | Verify: `python3 scripts/verify-docs.py --staged`
- [x] **T3**: Full verification gate. | Files: — | Verify: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`

## Execution Log

# Progress Log

## Goal
fix/test: chiudi il coverage gap #5 su src/ai.rs
    (docs/ARCHITECTURE-REVIEW.md):
    1) Nel modulo #[cfg(test)] mod tests di src/ai.rs aggiungi test unitari per
    parse_openai_sse_data che coprano: JSON malformato o troncato, stringa vuota / solo
    spazi, array choices vuoto, delta senza campo content, e chunk con content vuoto o
    nullo (nessun panic, ritorno atteso). Non modificare la logica di produzione.
    2) Aggiorna la sezione ## 11. Implementation Status in AGENTS.md e README.md alla
    data odierna (2026-12-17) descrivendo i nuovi test SSE in src/ai.rs (richiesto
    dall'hook scripts/verify-docs.py --staged).
    3) Verifica finale con cargo fmt --check && cargo clippy --all-targets -- -D
    warnings && cargo test.

Next task: T1

## T1 — Add unit tests for `parse_openai_sse_data` edge cases (malformed/truncated JSON, empty/whitespace string, empty `choices`, `delta` missing `content`, `content` empty/null — assert `None`/expected values, no panic) inside `mod tests` of `src/ai.rs`. [2026-12-17 10:28:23]
- **Verify**: `cargo test ai::tests --quiet && cargo clippy --all-targets -- -D warnings` passed (auto-verified by `flow`).

## T2 — Update `## 11. Implementation Status` in `AGENTS.md` and `README.md` with a 2026-12-17 entry describing the new SSE parsing tests in `src/ai.rs` (required by the verify-docs staged hook). [2026-12-17 10:30:02]
- **Verify**: `python3 scripts/verify-docs.py --staged` passed (auto-verified by `flow`).

## T3 — Full verification gate. [2026-12-17 10:30:48]
- **Verify**: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test` passed (auto-verified by `flow`).
