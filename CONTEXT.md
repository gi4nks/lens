# Repository Context

> Keep this file short (under 100 lines). Link detailed rules from `.flow.toml` `[context.rules]`.

## Architecture

Lens is a native Rust (edition 2021) inline terminal wrapper and AI shell
assistant — no fullscreen TUI. Entry flow:

`src/main.rs` (clap CLI: `ask`, `goal`, `goals`, `daemon`, REPL) →
`src/repl.rs` (rustyline inline REPL; slash dispatch) →
`src/commands.rs` (slash-command handlers: `/help`, `/history`, `/config`,
`/goal`, `/sapiens`, `/harriet`, etc.) → feature modules.

Module map:
- `src/ai.rs` — multi-provider SSE streaming client (Ollama, oMLX, OpenCode,
  OpenAI, Anthropic, Gemini); `stream_chat` used by `/gpt` and `lens ask`.
- `src/tools.rs` — workspace-context helpers (`build_cwd_context`,
  mentioned-file extraction, git prompt status).
- `src/goal.rs` — budgeted `/goal` loop with workspace tools and
  `~/.lens/goals.json` persistence (`run_goal`, `resume_goal`).
- `src/daemon.rs` — Unix-socket daemon (`~/.lens/lens-rust.sock`):
  ask/goal RPC, `--stop` with PID-reuse checks.
- `src/sapiens.rs` — optional Sapiens HTTP client (facts, search,
  remember); canonical facts injected into AI system prompts.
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
- `helper::LensHelper` — rustyline Completer/Hinter (history, files,
  Makefile targets, `SLASH_COMMANDS` completion).
- `config::LensConfig` (+ `lens_home_dir`, `load_config_from`,
  `save_config_to`, `resolve_endpoint`, `resolve_api_key`) — single config
  object loaded from `~/.lens/config.json`.
- `db::LensDb` — `record_command`, `search`, `query_history`, `get_by_id`,
  `last_failed`, `stats`, `prune`.
- `shell::{execute_shell, capture_shell_with_env, resolve_cd}` — the only
  sanctioned shell-execution paths.

## Domain Invariants

1. Tools and file/git inspection are workspace-confined: paths outside the
   current working directory are never exposed to AI or tools.
2. `run_command` and shell execution are policy-gated: Harriet
   (`eval_tool`) and `SafetyChecker` must both run first, with
   `confirm_stdin` y/n confirmation on any block.
3. Secrets must be redacted (`redact_secrets`) before anything is written to
   the SQLite history store or printed back to the user.
4. The Harriet bridge is fail-open: if the `harriet` CLI is missing or its
   output is unparseable, execution proceeds (local `SafetyChecker` still
   applies).
5. All command history lives in SQLite with FTS5 search; entries are
   recorded post-execution with duration/exit code and pruned by
   `history_max`.
6. AI answers must be grounded: system prompts forbid inventing file or
   personal facts not present in observed context; deeper inspection is
   deferred to the budgeted `/goal` loop.

<!-- Local dev environment only — remove or comment out for repositories outside this environment -->
- To publish an HTML report to PicoT, write `.tmp-report-<topic>.html` in the repo root and run `picot-upload .tmp-report-<topic>.html <topic>` (verifies SHA-256 and deletes the local file).
