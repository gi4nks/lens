# Repository Context

> Keep this file short (under 100 lines). Link detailed rules from `.flow.toml` `[context.rules]`.

## Architecture

Lens is a native Rust (edition 2021) inline terminal wrapper and AI shell
assistant — no fullscreen TUI. `src/main.rs` (clap CLI) → `src/repl.rs`
(rustyline inline REPL; slash dispatch) → `src/commands.rs` → feature modules.

CLI subcommands: `ask [--daemon|--goal]`, `goal [--resume <id>]`, `goals [id]`,
`daemon [--stop]`, `history [query] [-n]`, `config`, `setup`, `version`,
`doctor [--json]`, `exec <cmd>`; no subcommand starts the interactive REPL.

Module map:
- `src/ai.rs` — OpenAI-compatible SSE client (`stream_chat`, `list_models`,
  `list_models_with_timeout`); `SseLineDecoder` (1 MiB line / 16 MiB answer),
  redacted diagnostics, `StreamBudget` (120s idle, 600s total) +
  `CancellationToken`, `parse_openai_sse_data`, `resolve_endpoint`/`resolve_api_key`.
- `src/tools.rs` — workspace-confined typed tools: `normalize_tool_name`,
  `resolve_within_workspace`, use-time canonical re-verification,
  `execute_tool`, SSH tools, `build_cwd_context`, bounded `rg`/git helpers
  (`--` before patterns; `run_with_timeout_split` with `process_group(0)` +
  `libc::kill(-pid, SIGKILL)` on timeout).
- `src/goal.rs` — budgeted `/goal` loop: 8 model turns (`MAX_GOAL_STEPS`; parse
  errors, rejected `done` checks and stagnation warnings consume a turn),
  `GOAL_TOTAL_TIMEOUT` + `CancellationToken`, per-turn `goal_grounding`
  (`build_cwd_context` + `extract_mentioned_files_context`, 4 KiB each),
  `bound_transcript` (24K chars/64 KiB/10 turns), redacted `on_chunk` progress,
  fail-closed Harriet `eval_turn("stop", ...)` on every `done`, `flock`-locked
  `goals.json` (`create_new` temps, `load_goal_records_checked`), nonce IDs,
  `resume_goal` with canonical in-workspace cwd confirmation.
- `src/daemon.rs` — single-live-instance Unix-socket daemon
  (`~/.lens/lens-rust.sock`): bounded JSON RPC (`Ping`/`Ask`/`Goal`/
  `GoalNonInteractive`; 64 KiB/1 MiB caps, 16 connections, `REQUEST_DEADLINE`,
  disconnect cancellation) confined via `resolve_daemon_cwd`; `Arc<ConfigCache>`
  (mtime/length stamp, startup-config fallback); `DaemonResponse::redacted()`,
  `PING_PROBE_TIMEOUT` doctor probes + stale-socket EOF diagnostic;
  `lens-rust.meta` `DaemonMeta` (PID, `/proc` start time, socket inode) via
  `daemon_meta_matches`; EPERM-safe `kill_probe`/`pid_alive_from_probe`,
  `/proc`-only `pid_is_lens` (exact comm/exe `lens`/`lens-rust`, UID match);
  SIGTERM/SIGINT `select!` shutdown and `stop_daemon` (kill errno propagation,
  process/listener exit poll) unlink daemon-owned files only after verification.
- `src/sapiens.rs` — optional Sapiens HTTP client (`format_canonical_facts_prompt`).
- `src/harriet.rs` — Harriet CLI policy bridge (`eval_tool`, `eval_turn`, `run_doctor`).
- `src/db.rs` — SQLite + FTS5 history; `src/safety.rs` — SafetyChecker, redaction, y/n confirm.
- Supporting: `config`, `shell`, `tasks`, `markdown`, `ui`, `theme`, `colorize`,
  `helper`, `setup`, `policy` modules.

## Shared Helpers (Reuse First)

- `safety::SafetyChecker::check(cmd)` → `Option<SafetyMatch>`;
  `safety::redact_secrets(text)` masks credentials before persistence/printing;
  `safety::confirm_stdin(prompt)` is the y/n gate.
- `tools::{normalize_tool_name, resolve_within_workspace, execute_tool}` —
  sanctioned dispatch; use-time canonical re-verification mitigates TOCTOU
  symlink swaps (non-existent paths cannot be `openat`-pinned).
- `helper::LensHelper` — rustyline Completer/Hinter (history, files,
  Makefile targets, `SLASH_COMMANDS` completion).
- `config::LensConfig` (`lens_home_dir`, `load/save_config_*`, `resolve_endpoint`,
  `resolve_api_key`) — single config in `~/.lens/config.json`.
- `db::LensDb` — `record_command`, `search`, `query_history`, `stats`, `prune`.
- `shell::{execute_shell, capture_shell_with_env, resolve_cd}` — sanctioned shell paths.
- `sapiens::{resolve_sapiens_url, resolve_sapiens_token,
  format_canonical_facts_prompt}` — opt-in memory.

## Domain Invariants

1. Tools and file/git inspection are workspace-confined: paths outside the
   current working directory are never exposed to AI or tools; symlinks and
   daemon client cwd values are canonicalized against the approved root.
2. `run_command` and shell execution are policy-gated: Harriet `eval_tool`
   and `SafetyChecker` both run first, with `confirm_stdin` y/n on any block.
3. Secrets are redacted (`redact_secrets`) at every boundary: SQLite history
   (`command`/`cwd`), all `GoalRecord` fields, tool output/transcripts,
   confirmation prompts, and daemon/config responses.
4. Harriet tool gating is fail-open (local `SafetyChecker` still applies), but
   `eval_turn("stop", ...)` is fail-closed: `Block`/`Context`/`Unavailable`
   reject a goal `done` summary.
5. Command history lives in SQLite with FTS5 search; entries record
   duration/exit code post-execution and prune by `history_max`.
6. AI answers must be grounded in real workspace context: every goal turn
   injects bounded `build_cwd_context` + `extract_mentioned_files_context`;
   system prompts forbid inventing file or personal facts not in context.
7. Daemon socket/PID/meta are bound to the live PID, `/proc` start time, and
   socket inode; `EPERM` means alive, unverified PIDs are never signalled, and
   signal shutdown/`stop_daemon` unlink only daemon-owned files after verified
   exit. Config is cached per HOME; every `DaemonResponse` is redacted.

## Active ADRs (docs/adr/)

- **001** — TypeScript ESM `.js` import extensions. *Superseded by ADR-002.*
- **002** — Native Rust inline terminal; provider presets and module scope.
- **003** — SQLite + FTS5 command history store.
- **004** — External Harriet policy bridge (fail-open).
- **005** — Unified OpenAI-compatible provider layer (`src/ai.rs`).
- **006** — Unix-socket daemon RPC (`~/.lens/lens-rust.sock`).
- **007** — Workspace-confined typed tools and budgeted goal loop.
- **008** — Optional Sapiens memory integration.