# Lens (Rust edition) — Architecture Review

Date: 2026-12-16 · Scope: full-repo review consolidating tasks T1–T8
Method: targeted static analysis (`rg`, line counts, focused reads). Detailed
per-area audits live in [`audit-safety-chain.md`](audit-safety-chain.md) (T3)
and [`audit-dependencies.md`](audit-dependencies.md) (T8).

---

## 1. Module Map

Single crate, ~7,000 LOC across 20 modules, no sub-crates. Entry is
`src/main.rs` (250L) which dispatches 11 clap subcommands (`ask`, `goal`,
`goals`, `daemon`, `config`, `setup`, `version`, `doctor`, `history`, `exec`,
default REPL) and wires tokio runtime, config load, and safety setup once at
startup.

| Layer | Modules (LOC) | Role |
|-------|---------------|------|
| Entry/dispatch | `main.rs` (250) | clap subcommands, tokio bootstrap |
| Interactive | `repl.rs` (641), `commands.rs` (1061), `helper.rs` (403), `ui.rs` (466), `theme.rs` (372), `colorize.rs` (213), `markdown.rs` (109) | rustyline REPL, slash dispatch, completion, rendering |
| AI | `ai.rs` (145), `sapiens.rs` (306) | SSE streaming client, model listing, memory integration |
| Execution/safety | `safety.rs` (221), `harriet.rs` (246), `tools.rs` (816), `shell.rs` (183), `tasks.rs` (182) | regex safety gate, Harriet CLI bridge, typed tools, subprocess/bg tasks |
| State | `db.rs` (345), `goal.rs` (385), `config.rs` (244), `setup.rs` (249) | SQLite/FTS5 history, goal loop + `goals.json`, `~/.lens/config.json` |
| IPC | `daemon.rs` (208) | Unix-socket RPC (Ping/Ask/Goal), PID file lifecycle |

Dependency direction is broadly healthy: UI/REPL → AI/tools → db/config. The
main inversions are in `commands.rs` (dispatch + handlers + rendering mixed)
and `repl.rs` (orchestration + AI streaming glue).

---

## 2. Top Risks (ranked)

### R1 — Safety chain is a fail-open UX gate, not a security boundary (High)
Full detail in `docs/audit-safety-chain.md`. Summary:
- **Silent rule drop**: malformed builtin/custom regexes are skipped with
  `if let Ok(...)` in `safety.rs::load` — no warning, the gate weakens silently.
- **`redact_secrets` coverage gaps**: misses AWS secret keys (40-char unprefixed),
  bare JWTs, `user:pass@host` URLs, private-key bodies; unmatched secrets are
  stored verbatim in history.
- **Harriet bridge fail-open**: `harriet.rs` treats CLI absence/errors as
  `Pass`; `is_trivial_readonly_command` allowlist is syntactic (first token),
  so anything outside it relies on downstream gates.
- Blocklist is evadable by design (flag reordering, `xargs rm`, `bash -c`).
  Documented, but the boundary must never be sold as security.

### R2 — God modules: `commands.rs` (1061L) and `tools.rs` (816L) (High)
- `commands.rs` mixes clap-adjacent slash dispatch, per-command handlers, and
  presentation; it is the largest coupling hub (called from `main.rs` and
  `repl.rs`, calls into nearly every other module). Split boundary:
  `commands/dispatch.rs` (routing), `commands/handlers/*.rs` (one group per
  config/AI/history/task family).
- `tools.rs` holds workspace confinement (`resolve_within_workspace`), git
  helpers, SSH parsing, timeout execution, and the 450L `execute_tool` match.
  Split boundary: `tools/{fs,git,ssh,exec}.rs` + shared `workspace.rs`.
- `repl.rs` (641L) is a secondary hotspot: stream orchestration belongs with
  `ai.rs`/a new `stream.rs`.

### R3 — Error handling is stringly-typed and swallow-heavy (Medium)
- No `thiserror`/`anyhow`: errors are `Result<_, String>` everywhere; no source
  chains, no context. Tolerable for a single-crate CLI, but it makes the
  daemon/REPL error paths hard to test precisely.
- Pervasive `unwrap_or_default` / `let _ =` on I/O: `goals.json` save failures
  are silently ignored (`goal.rs:55`), `unwrap_or_default()` on HTTP bodies
  (`ai.rs:75,132`) conflates empty and failed responses, client-build errors
  fall back to unbounded defaults.
- 51 `#[test]` functions total; 3 `unwrap`/`expect` sites in the top-3 modules
  are all inside tests — production code is panic-light, which is good, but
  silence-on-failure is the cost.

### R4 — Daemon lifecycle is file-based and racy (Medium)
`daemon.rs` writes a PID file, signals via `kill -TERM`, and deletes the PID
file without verifying the PID is still lens (PID reuse could signal an
unrelated process). No lock/`flock` on the socket path beyond bind failure.
Acceptable for a personal tool; document or harden if multi-user exposure grows.

### R5 — AI streaming layer has fixed timeouts and silent degradation (Medium)
`ai.rs` uses a 120s total request timeout and 15s for model listing; long
streams from slow local models (e.g. 24B at ~110s/turno) can hit the ceiling.
No cancellation token plumbing beyond stream drop; SSE parse errors degrade to
empty strings. A per-chunk idle timeout would be more robust than a total budget.

### R6 — Persistence hardening is good but partial (Low)
`db.rs` sets `busy_timeout=3000` and prunes correctly (tested); WAL mode is on.
`config.rs` home-dir handling is path-joined under `~/.lens`, no traversal risk
found. Remaining gap: `goals.json` is plain JSON with no atomic write
(write-then-rename) — a crash mid-save can truncate goal history.

---

## 3. Test-Coverage Gaps

Tests per module (`#[test]` count): `tools` 5, `harriet`/`repl`/`safety`/`sapiens` 3 each, `ai`/`config`/`db`/`goal`/`helper`/`markdown`/`shell`/`tasks`/`theme`/`setup`/`colorize` 1–2 each, **`commands` 0, `daemon` 0, `ui` 0, `main` 0**.

Gaps worth closing first:
1. **`daemon.rs`** — RPC round-trip, PID file staleness, stale-socket cleanup (the module with real concurrency semantics has zero tests).
2. **`commands.rs` dispatch table** — a smoke test asserting every slash command routes and unknown commands error.
3. **`safety.rs` negative cases** — the 3 existing tests don't cover the documented bypass vectors or malformed-rule loading (ties to R1).
4. **`goal.rs` JSON parsing** — fenced/unfenced parsing is tested; budget-exhaustion and stagnation transitions are not.
5. **`ai.rs` SSE parsing** — one test for `parse_openai_sse_data`; add malformed/partial chunk cases.

---

## 4. Prioritized Recommendations

| # | Action | Effort | Risk reduced |
|---|--------|--------|--------------|
| 1 | Warn (stderr) when any safety rule fails to compile; fail loudly on a fully-malformed `~/.lens_safety.json` | S | R1 |
| 2 | Extend `redact_secrets` for AWS secret keys, bare JWTs, URL credentials, PEM blocks | S | R1 |
| 3 | Split `commands.rs` into dispatch + handler groups; no behavior change, pure moves | M | R2 |
| 4 | Split `tools.rs` into `tools/{fs,git,ssh,exec}.rs`; keep `execute_tool` as thin router | M | R2 |
| 5 | Atomic write for `goals.json` (temp + rename) | S | R6 |
| 6 | Daemon: verify PID liveness+identity before `SIGTERM`; consider `flock` on socket | S | R4 |
| 7 | Replace ai.rs total timeout with per-chunk idle timeout; surface HTTP errors instead of `unwrap_or_default` | M | R5 |
| 8 | Add daemon RPC + commands-dispatch test harness | M | Coverage |
| 9 | Introduce `thiserror` only if/when error enums grow beyond ~5 types (per `audit-dependencies.md`, status quo defensible now) | L | R3 |

Dependency/toolchain posture (T8) is sound: `reqwest` with rustls and no
default features, `rusqlite` bundled with FTS5, minimal tokio features, no
async-trait provider deps. `scripts/verify-docs.py` and the Gitea release
workflow cover build/packaging; no changes recommended there.

---

## 5. Bottom Line

The architecture is a well-factored single-crate REPL with correct TLS/SQLite
hardening and a clean module dependency direction. Its two real weaknesses are
**(a)** a safety chain that is honest about being a blocklist but under-warns
when it degrades (R1) and **(b)** two god modules (`commands.rs`, `tools.rs`)
that will slow every future feature (R2). Items 1–5 above are small-to-medium
and close most of the ranked risk without architectural churn.
