# Spec: Harden the daemon lifecycle in `src/daemon.rs` (finding R4 / coverage gap #1 in `docs/ARCHITECTURE-REVIEW.md`):

- **Date**: 2026-12-17 08:31:11 +0000
- **Branch**: flow/migliora-la-resilienza-e-la-cope-20261217
- **Status**: Completed (5/5 tasks)

## Goal

Harden the daemon lifecycle in `src/daemon.rs` (finding R4 / coverage gap #1 in `docs/ARCHITECTURE-REVIEW.md`):

## Non-Negotiable Constraints

- Do NOT touch `archive/`; never delete or reset any local database/state data.
- Use surgical `edit` operations; no full-file rewrites of `daemon.rs` or docs.
- Respect scope: only `src/daemon.rs`, `AGENTS.md`, `README.md` (plus `PLAN.md`).
- No new crate dependencies unless strictly unavoidable (prefer `libc::kill(pid, 0)` / `/proc` or existing deps).
- Rust Edition 2021; keep code panic-light inside tests' targets; match existing error style (`Result<_, String>`).
- Final gate: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`.

## Tasks

- [x] **T1**: Add PID liveness/identity helpers in `src/daemon.rs` (e.g. `pid_alive(pid)`, `pid_is_lens(pid)` via `kill(pid, 0)` + process-name check) and use them in the stop path before `SIGTERM`; report stale state instead of signaling non-lens PIDs. | Files: `src/daemon.rs` | Verify: `cargo test daemon:: --quiet && cargo clippy --all-targets -- -D warnings`
- [x] **T2**: Harden daemon startup: safely remove stale socket/PID files when the recorded PID is dead or not a lens process (bind-time cleanup), keeping current bind semantics. | Files: `src/daemon.rs` | Verify: `cargo test daemon:: --quiet && cargo clippy -q --all-targets -- -D warnings`
- [x] **T3**: Add unit tests in `src/daemon.rs` (`#[cfg(test)] mod tests`): PID identity/liveness checks (own PID is lens-alive, PID 1 edge, dead-PID case), stale socket/PID cleanup, and a Unix-socket RPC round-trip for `Ping` (spawn `handle_client`/listener task, send request, assert version response). | Files: `src/daemon.rs` | Verify: `cargo test daemon::tests --quiet`
- [x] **T4**: Update `## 11. Implementation Status` sections in `AGENTS.md` and `README.md` with today's entry describing the daemon hardening and new tests. | Files: `AGENTS.md`, `README.md` | Verify: `python3 scripts/verify-docs.py --staged`
- [x] **T5**: Full verification gate: formatting, lint, and complete test suite. | Files: — | Verify: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`

## Execution Log

# Progress Log

## Goal
Migliora la resilienza e la copertura test di src/daemon.rs (finding R4 e
    coverage gap #1 in docs/ARCHITECTURE-REVIEW.md):
    1) Prima di inviare SIGTERM nello stop del daemon, verifica che il PID letto dal PID
    file sia ancora vivo e corrisponda a un processo lens (evitando di terminare
    processi non correlati per PID reuse), e rimuovi in sicurezza eventuali socket/PID
    file stantii in avvio.
    2) Aggiungi test unitari in src/daemon.rs per: verifica identita/liveness PID,
    cleanup di socket/PID stale, e round-trip RPC su Unix socket.
    3) Aggiorna la sezione ## 11. Implementation Status in AGENTS.md e README.md alla
    data odierna (richiesto dal pre-commit hook scripts/verify-docs.py --staged).
    Verifica con cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo
    test.

Next task: T1

## T1 — Add PID liveness/identity helpers in `src/daemon.rs` (e.g. `pid_alive(pid)`, `pid_is_lens(pid)` via `kill(pid, 0)` + process-name check) and use them in the stop path before `SIGTERM`; report stale state instead of signaling non-lens PIDs. [2026-12-17 08:23:05]
- **Verify**: `cargo test daemon:: --quiet && cargo clippy --all-targets -- -D warnings` passed (auto-verified by `flow`).

## T2 — Harden daemon startup: safely remove stale socket/PID files when the recorded PID is dead or not a lens process (bind-time cleanup), keeping current bind semantics. [2026-12-17 08:27:07]
- **Verify**: `cargo test daemon:: --quiet && cargo clippy -q --all-targets -- -D warnings` passed (auto-verified by `flow`).

## T3 — Add unit tests in `src/daemon.rs` (`#[cfg(test)] mod tests`): PID identity/liveness checks (own PID is lens-alive, PID 1 edge, dead-PID case), stale socket/PID cleanup, and a Unix-socket RPC round-trip for `Ping` (spawn `handle_client`/listener task, send request, assert version response). [2026-12-17 08:28:30]
- **Verify**: `cargo test daemon::tests --quiet` passed (auto-verified by `flow`).

## T4 — Update `## 11. Implementation Status` sections in `AGENTS.md` and `README.md` with today's entry describing the daemon hardening and new tests. [2026-12-17 08:30:09]
- **Verify**: `python3 scripts/verify-docs.py --staged` passed (auto-verified by `flow`).

## T5 — Full verification gate: formatting, lint, and complete test suite. [2026-12-17 08:31:11]
- **Verify**: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test` passed (auto-verified by `flow`).
