# Repository Context

> Keep this file short (under 100 lines). Link detailed rules from `.flow.toml` `[context.rules]`.

## Architecture

Lens is native Rust (edition 2021), an inline terminal wrapper and AI shell
assistant (no fullscreen TUI): acyclic `main.rs → repl.rs → commands.rs →
orchestration.rs → feature modules` (`orchestration::tests` guard; R5 pure moves
keep facades + `pub use` re-exports, preserving all public paths and the S2 DAG).
CLI: `ask [--daemon|--goal]`, `goal [--resume <id>]`, `goals [id]`,
`daemon [--stop]`, `history [query] [-n]`, `config`, `setup`, `version`,
`doctor [--json]`, `exec <cmd>`; no subcommand starts the interactive REPL.

Module map:
- `src/ai.rs` — Unified OpenAI-compatible SSE (`stream_chat`, `list_models[_with_timeout]`),
  `SseLineDecoder` (1 MiB line/16 MiB answer), `SseFrameParser` + redacted errors, `StreamBudget`
  (120s idle/600s total) + `CancellationToken`, `MODELS_TIMEOUT_DEFAULT`/`LENS_MODELS_TIMEOUT_SECS`,
  `parse_openai_sse_data`, `resolve_endpoint`/`resolve_api_key` (custom endpoints need `LENS_API_KEY`).
- `src/commands.rs` + `src/commands/{context,config,doctor,dispatch,tests}` —
  `AppContext`, `handle_slash`, doctor report; 0 `repl::` imports.
- `src/repl.rs` + `src/repl/{input,session,tests}` — `dispatch_line`, `run_repl`,
  alias/env/pipe helpers.
- `src/tools.rs` + `src/tools/{workspace,process,context,git,ssh,dispatch,dispatch_inner,tests}` —
  workspace-confined tools: `normalize_tool_name`, `resolve_within_workspace`
  (canonical re-verification), `execute_tool`, `redact_tool_output`, SSH,
  `build_cwd_context`, bounded `rg`/git with `--`, `run_with_timeout_split`,
  `process_group(0)` + SIGKILL on timeout.
- `src/goal.rs` — budgeted `/goal` (8 turns, `GOAL_TOTAL_TIMEOUT`, `CancellationToken`,
  per-turn 4 KiB `goal_grounding`, `bound_transcript` 24K chars/64 KiB/10 turns,
  redacted progress, `policy::enforce_policy`, fail-closed Harriet `eval_turn("stop")`,
  `flock`-locked `goals.json` (`create_new`, `load_goal_records_checked`, nonce IDs,
  canonical `resume_goal` cwd confirmation)).
- `src/daemon.rs` — single-live Unix-socket daemon (`~/.lens/lens-rust.sock`): bounded
  JSON RPC (`Ping`/`Ask`/`Goal`/`GoalNonInteractive`, 64 KiB/1 MiB caps, 16 connections,
  `REQUEST_DEADLINE`, disconnect cancellation) via `resolve_daemon_cwd`, `Arc<ConfigCache>`,
  `DaemonResponse::redacted()`, `PING_PROBE_TIMEOUT`, `lens-rust.meta` `DaemonMeta` (PID,
  `/proc` start time, socket inode), `/proc`-only `pid_is_lens`, verified shutdown/`stop_daemon`.
- `src/orchestration.rs` — lower-layer AI/action streaming, `<action>` dispatch and
  policy-gated execution; no `repl`/`commands` deps, re-exported by `src/repl.rs`.
- `src/sapiens.rs` (opt-in HTTP memory), `src/harriet.rs` (CLI policy bridge), `src/db.rs`
  (SQLite + FTS5), `src/safety.rs` (SafetyChecker, redaction, y/n), `src/fastpath.rs`,
  `src/action.rs`, `src/policy.rs` (`ApprovalMode`, `enforce_policy`), `config`, `shell`,
  `tasks`, `markdown`, `ui`, `theme`, `colorize`, `helper`, `setup`.

## Shared Helpers (Reuse First)

- `commands::AppContext<'a>` / `handle_slash` — sole mutable REPL state carrier.
- `policy::enforce_policy` (mandatory Harriet → `SafetyChecker` → confirmation),
  `safety::{SafetyChecker::check, redact_secrets, confirm_stdin}` (masking, y/n).
- `tools::{normalize_tool_name, resolve_within_workspace, execute_tool}` — sanctioned
  dispatch; canonical re-verification blocks TOCTOU symlink swaps (openat pins live paths).
- `helper::LensHelper` (Completer/Hinter: history, files, Makefile, `SLASH_COMMANDS`),
  `config::LensConfig` (`~/.lens/config.json`, `lens_home_dir`, `load/save_config_*`, `resolve_endpoint`, `resolve_api_key`).
- `db::LensDb` (`record_command`, `search`, `query_history`, `stats`, `prune`),
  `shell::{execute_shell, capture_shell_with_env, resolve_cd}`, opt-in
  `sapiens::{resolve_sapiens_url, resolve_sapiens_token, format_canonical_facts_prompt}`.

## Domain Invariants

1. Tools and file/git inspection are workspace-confined: paths outside the
   cwd are never exposed to AI or tools; symlinks and daemon cwd values are
   canonicalized against the approved root.
2. `run_command` and shell execution pass one mandatory gate,
   `policy::enforce_policy`: Harriet `eval_tool` → `SafetyChecker` → interactive
   `confirm_stdin` y/n (opt-in daemon `GoalNonInteractive` uses
   `ApprovalMode::NonInteractiveStrict`: both checks, no stdin).
3. Secrets are redacted (`redact_secrets`) at every boundary: `db::record_command`
   history (`command`/`cwd`), `sanitize_goal_record`, `redact_tool_output`,
   transcripts, confirmation prompts, `DaemonResponse::redacted()`, and
   `Commands::Config` JSON output.
4. Harriet tool gating is fail-open (local `SafetyChecker` applies), but
   `eval_turn("stop", ...)` is fail-closed (`Block`/`Context`/`Unavailable` reject `done`).
5. SQLite + FTS5 history; entries record duration/exit code and prune by `history_max`.
6. AI answers are grounded in workspace context: every goal turn injects
   bounded `build_cwd_context` + `extract_mentioned_files_context`; system
   prompts forbid inventing file or personal facts not in context.
7. At most one daemon per `HOME` owns the socket: socket/PID/`DaemonMeta` bind to live PID,
   `/proc` start time, and socket inode; `EPERM` means alive, unverified PIDs are never
   signalled, a live daemon aborts a second startup, and signal/`stop_daemon` shutdown
   unlinks only verified daemon-owned files. Config uses one mtime/length-invalidated
   `Arc<ConfigCache>`; every `DaemonResponse` is redacted and requests are bounded/cancellable.

## Active ADRs (docs/adr/) & Deferred Refactors

- **001** — TypeScript ESM `.js` extensions (*superseded by ADR-002*); **002** —
  native Rust inline terminal, provider presets and module scope (incl. R5 layout).
- **003** — SQLite + FTS5 history; **004** — external Harriet policy bridge
  (fail-open; `stop` fail-closed).
- **005** — Unified OpenAI-compatible provider: caps, `StreamBudget` idle+total
  deadline, cancellation, bounded discovery, `LENS_API_KEY` for custom endpoints.
- **006** — Unix-socket daemon RPC: `/proc`+inode identity, graceful shutdown,
  bounded/deadline RPC, `ConfigCache`, strict `GoalNonInteractive`, redacted responses.
- **007** — workspace-confined tools + budgeted goal loop: canonical paths,
  mandatory `policy::enforce_policy`, grounding, `flock`-locked `goals.json`;
  **008** — optional Sapiens memory integration (opt-in, verbatim facts prompt).
- **R1a + R1b + R5 closed; R6 deferred (structural)**: `AppContext` replaced the
  12-argument state vector; `src/orchestration.rs` removed the `repl ↔ commands`
  cycle; R5 split `commands/`, `repl/`, `tools/` via pure moves; single tool/slash/
  prompt catalog remains deferred.