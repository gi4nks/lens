# Repository Context

> Keep this file short (under 100 lines). Link detailed rules from `.flow.toml` `[context.rules]`.

## Architecture

Lens is a native Rust (edition 2021) inline terminal wrapper and AI shell
assistant — no fullscreen TUI. Entry flow:

`src/main.rs` (clap CLI) → `src/repl.rs` (rustyline inline REPL; slash
dispatch) → `src/commands.rs` (slash-command handlers) → feature modules.

CLI subcommands: `ask [--daemon|--goal] <prompt>`, `goal [--resume <id>]
<objective>`, `goals [id]`, `daemon [--stop]`, `history [query] [-n]`,
`config`, `setup`, `version`, `doctor [--json]`, `exec <cmd>`; no
subcommand starts the interactive REPL.

Module map:
- `src/ai.rs` — unified OpenAI-compatible SSE client: single
  `stream_chat`/`list_models` hitting `{endpoint}/chat/completions`;
  provider presets (ollama, omlx, opencode, openai, gemini, openrouter)
  resolved via `config::resolve_endpoint`/`resolve_api_key`; 120s idle
  timeout; `parse_openai_sse_data`.
- `src/tools.rs` — workspace-confined typed tools: `normalize_tool_name`,
  `resolve_within_workspace` (canonicalizes deepest existing ancestor for
  creation targets, fails closed on symlinks/`..`), use-time canonical
  re-verification, `execute_tool`, SSH host tools, `build_cwd_context`,
  bounded `rg`/git helpers (`--` before patterns, `run_with_timeout`).
- `src/goal.rs` — budgeted `/goal` loop (`run_goal`, `resume_goal`) with
  workspace tools and `~/.lens/goals.json` persistence.
- `src/daemon.rs` — Unix-socket daemon (`~/.lens/lens-rust.sock`):
  line-delimited JSON RPC (`Ping`/`Ask`/`Goal`) confined via
  `resolve_daemon_cwd` to the daemon's launch cwd; `--stop` PID checks.
- `src/sapiens.rs` — optional Sapiens HTTP client (facts, search,
  remember, proposals); canonical facts injected into AI system prompts
  via `format_canonical_facts_prompt`.
- `src/harriet.rs` — deterministic Harriet CLI policy bridge
  (`eval_tool`, `eval_turn`, `run_doctor`).
- `src/db.rs` — SQLite (bundled) + FTS5 command history store.
- `src/safety.rs` — regex SafetyChecker, secret redaction, y/n confirm.
- Supporting: `src/config.rs`, `src/shell.rs` (shell exec, `cd`),
  `src/tasks.rs` (`/bg`), `src/markdown.rs`, `src/ui.rs`, `src/theme.rs`,
  `src/colorize.rs`, `src/helper.rs`, `src/setup.rs`.

## Shared Helpers (Reuse First)

- `safety::SafetyChecker::check(cmd)` → `Option<SafetyMatch>` — regex rule
  hit for a command; `safety::redact_secrets(text)` — mask credentials
  before persistence/printing; `safety::confirm_stdin(prompt)` — y/n gate.
- `tools::{normalize_tool_name, resolve_within_workspace, execute_tool}` —
  sanctioned tool dispatch; use-time re-verification mitigates TOCTOU
  symlink swaps (non-existent paths cannot be `openat`-pinned).
- `helper::LensHelper` — rustyline Completer/Hinter (history, files,
  Makefile targets, `SLASH_COMMANDS` completion).
- `config::LensConfig` (+ `lens_home_dir`, `load_config_from`,
  `save_config_to`, `resolve_endpoint`, `resolve_api_key`) — single config
  object loaded from `~/.lens/config.json`.
- `db::LensDb` — `record_command`, `search`, `query_history`, `get_by_id`,
  `last_failed`, `stats`, `prune`.
- `shell::{execute_shell, capture_shell_with_env, resolve_cd}` — the only
  sanctioned shell-execution paths.
- `sapiens::{resolve_sapiens_url, resolve_sapiens_token,
  format_canonical_facts_prompt}` — opt-in memory integration.

## Domain Invariants

1. Tools and file/git inspection are workspace-confined: paths outside the
   current working directory are never exposed to AI or tools; symlinks and
   daemon client cwd values are canonicalized against the approved root.
2. `run_command` and shell execution are policy-gated: Harriet
   (`eval_tool`) and `SafetyChecker` must both run first, with
   `confirm_stdin` y/n confirmation on any block.
3. Secrets are redacted (`redact_secrets`) at every boundary: SQLite history
   (`command`/`cwd`), all `GoalRecord` fields, tool output/transcripts,
   confirmation prompts, and daemon/config responses.
4. The Harriet bridge is fail-open: if the `harriet` CLI is missing or its
   output is unparseable, execution proceeds (local `SafetyChecker` still
   applies).
5. All command history lives in SQLite with FTS5 search; entries are
   recorded post-execution with duration/exit code and pruned by
   `history_max`.
6. AI answers must be grounded: system prompts forbid inventing file or
   personal facts not present in observed context; deeper inspection is
   deferred to the budgeted `/goal` loop.

## Active ADRs (docs/adr/)

- **001** — TypeScript ESM `.js` import extensions. *Superseded by ADR-002.*
- **002** — Native Rust inline terminal (no fullscreen TUI); provider
  presets and module scope.
- **003** — SQLite + FTS5 command history store.
- **004** — External Harriet policy bridge (fail-open).
- **005** — Unified OpenAI-compatible provider layer (`src/ai.rs`).
- **006** — Unix-socket daemon RPC (`~/.lens/lens-rust.sock`).
- **007** — Workspace-confined typed tools and budgeted goal loop.
- **008** — Optional Sapiens memory integration.

<!-- Local dev environment only — remove or comment out for repositories outside this environment -->
- To publish an HTML report to PicoT, write `.tmp-report-<topic>.html` in the repo root and run `picot-upload .tmp-report-<topic>.html <topic>` (verifies SHA-256 and deletes the local file).