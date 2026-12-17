# Spec: Add a `--json` flag to the `lens doctor` subcommand. When `json=true`, emit a

- **Date**: 2026-12-17 09:43:18 +0000
- **Branch**: flow/feat-aggiungi-il-flag-json-al-so-20261217
- **Status**: Completed (5/5 tasks)

## Goal

Add a `--json` flag to the `lens doctor` subcommand. When `json=true`, emit a

## Non-Negotiable Constraints

- **Do not modify `archive/`**; ESM/edition conventions and Rust toolchain per repo `AGENTS.md` (`lens/AGENTS.md`).
- Textual doctor output (the colored human report in `run_lens_doctor`) must be **unchanged** when `json=false` — refactor by adding a JSON path, not rewriting the text path.
- Prefer **surgical `edit`** operations; never rewrite whole files.
- Reuse existing doctor probe logic (resolve_endpoint/list_models, harriet_doctor, sapiens_health, daemon Ping) — no new diagnostics sources.
- Unit tests must live in the existing `#[cfg(test)] mod tests` in `src/commands.rs`; use temp-home/temp-SQLite fixtures like existing dispatch tests.
- Keep `serde_json` usage (already a dependency; `to_string_pretty` pattern already used in `commands.rs`).
- Never commit `.env` or local DBs; scope each micro-task strictly.
- Fast, targeted verification per task; full lint/suite only in the final task.

## Tasks

- [x] **T1**: In `src/main.rs`, add `#[arg(long)] json: bool` to `Commands::Doctor` and thread it into the doctor call (either `commands::run_lens_doctor` with an extra `json: bool` param or a new `run_lens_doctor_json` helper dispatch) | Files: `src/main.rs` | Verify: `cargo check`
- [x] **T2**: In `src/commands.rs`, implement the structured JSON doctor report (serde structs/enums for `config`, `db`, `llm`, `harriet`, `sapiens`, `daemon`; print only JSON when `json=true`) with the text path untouched | Files: `src/commands.rs` | Verify: `cargo check && cargo test --no-run`
- [x] **T3**: Add unit tests in `src/commands.rs` `mod tests`: JSON report serializes with all six keys and parses back via `serde_json::from_str`, and default (`json=false`) behavior is unchanged | Files: `src/commands.rs` | Verify: `cargo test doctor`
- [x] **T4**: Update `## 11. Implementation Status` in `AGENTS.md` and the equivalent status section in `README.md` (date 2026-12-17; describe `lens doctor --json` and the `scripts/verify-docs.py --staged` hook) | Files: `AGENTS.md`, `README.md` | Verify: `python3 scripts/verify-docs.py --staged`
- [x] **T5**: Final verification gate | Files: — | Verify: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`

## Execution Log

# Progress Log

## Goal
feat: aggiungi il flag --json al sottocomando lens doctor:
    1) In src/main.rs aggiorna Commands::Doctor aggiungendo #[arg(long)] json: bool e
    passalo a commands::run_lens_doctor (o a un helper dedicato in src/commands.rs).
    2) In src/commands.rs implementa l'output JSON strutturato (config, db, llm,
    harriet, sapiens, daemon) quando json=true usando serde_json, mantenendo invariato
    l'output testuale quando json=false.
    3) Aggiungi test unitari in src/commands.rs per verificare la serializzazione JSON
    del report doctor e la retrocompatibilità di default (json=false).
    4) Aggiorna la sezione ## 11. Implementation Status in AGENTS.md e README.md alla
    data odierna (2026-12-17) descrivendo lens doctor --json (richiesto dall'hook
    scripts/verify-docs.py --staged).
    5) Verifica finale con cargo fmt --check && cargo clippy --all-targets -- -D
    warnings && cargo test.

Next task: T1

## T1 — In `src/main.rs`, add `#[arg(long)] json: bool` to `Commands::Doctor` and thread it into the doctor call (either `commands::run_lens_doctor` with an extra `json: bool` param or a new `run_lens_doctor_json` helper dispatch) [2026-12-17 09:27:32]
- **Verify**: `cargo check` passed (auto-verified by `flow`).

## T2 — In `src/commands.rs`, implement the structured JSON doctor report (serde structs/enums for `config`, `db`, `llm`, `harriet`, `sapiens`, `daemon`; print only JSON when `json=true`) with the text path untouched [2026-12-17 09:38:34]
- **Verify**: `cargo check && cargo test --no-run` passed (auto-verified by `flow`).

## T3 — Add unit tests in `src/commands.rs` `mod tests`: JSON report serializes with all six keys and parses back via `serde_json::from_str`, and default (`json=false`) behavior is unchanged [2026-12-17 09:40:58]
- **Verify**: `cargo test doctor` passed (auto-verified by `flow`).

## T4 — Update `## 11. Implementation Status` in `AGENTS.md` and the equivalent status section in `README.md` (date 2026-12-17; describe `lens doctor --json` and the `scripts/verify-docs.py --staged` hook) [2026-12-17 09:42:16]
- **Verify**: `python3 scripts/verify-docs.py --staged` passed (auto-verified by `flow`).

## T5 — Final verification gate [2026-12-17 09:43:18]
- **Verify**: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test` passed (auto-verified by `flow`).
