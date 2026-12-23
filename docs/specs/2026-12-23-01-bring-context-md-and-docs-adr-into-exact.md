# Spec: Bring `CONTEXT.md` and `docs/adr/` into exact sync with the current Rust codebase: a concise (<100 lines, <2000 tokens) CONTEXT.md covering architecture, modules, shared helpers, invariants, and an ADR index; ADRs updated/created/superseded accurately; `flow context check` passing with zero application-code changes.

- **Date**: 2026-12-23 19:38:03 +0000
- **Branch**: flow/synchronize-the-repository-conte-20261223
- **Status**: Completed (6/6 tasks)

## Goal

Bring `CONTEXT.md` and `docs/adr/` into exact sync with the current Rust codebase: a concise (<100 lines, <2000 tokens) CONTEXT.md covering architecture, modules, shared helpers, invariants, and an ADR index; ADRs updated/created/superseded accurately; `flow context check` passing with zero application-code changes.

## Non-Negotiable Constraints

- Do NOT modify application code, tests, or build/config files (`src/**`, `Cargo.toml`, `Makefile`, etc.) — only `CONTEXT.md` and `docs/adr/*.md`.
- Replace-don't-append for CONTEXT.md; keep it under 100 lines and 2000 tokens (`.flow.toml` `[context]` budgets).
- New ADRs use the next sequential number and standard sections: Status, Date, Context, Decision, Consequences, Scope/Files.
- Superseded ADRs are clearly marked "Superseded by ADR-XXXX"; no placeholder/empty ADRs left behind.
- Prefer surgical `edit` over full-file rewrites; write ADRs in English (`.flow.toml` `[context.rules]`).
- No `#[deprecated]` shims, no whole-repo lint commands in Verify (leave `make lint`/full suite to `flow complete`).

## Tasks

- [x] **T1**: Update ADR-002 (`002-native-rust-inline-terminal.md`) so provider list matches code (OpenAI-compatible presets only: ollama, omlx, opencode, openai, gemini, openrouter — drop native Anthropic claim) and Scope/Files module list includes `colorize.rs`, `theme.rs`, `ui.rs`, `setup.rs`; keep Status/Date sections intact | Files: `docs/adr/002-native-rust-inline-terminal.md` | Verify: `flow context check`
- [x] **T2**: Create ADR-005 documenting the unified OpenAI-compatible provider layer: single `stream_chat`/`list_models` SSE client in `src/ai.rs` hitting `{endpoint}/chat/completions`, provider presets resolved via `config::default_endpoint`/`resolve_endpoint`/`resolve_api_key`, 120s idle-timeout streaming, `parse_openai_sse_data`; sections Status, Date, Context, Decision, Consequences, Scope/Files | Files: `docs/adr/005-unified-openai-compatible-provider-layer.md` | Verify: `test -f docs/adr/005-unified-openai-compatible-provider-layer.md && flow context check`
- [x] **T3**: Create ADR-006 documenting the Unix-socket daemon: `~/.lens/lens-rust.sock`, line-delimited JSON RPC (`DaemonRequest::Ping/Ask/Goal`), `--stop` with PID-alive + `pid_is_lens` comm checks to guard PID reuse, `cleanup_stale_daemon_files`; sections Status, Date, Context, Decision, Consequences, Scope/Files | Files: `docs/adr/006-unix-socket-daemon-rpc.md` | Verify: `test -f docs/adr/006-unix-socket-daemon-rpc.md && flow context check`
- [x] **T4**: Create ADR-007 documenting the workspace-confined typed tool layer and budgeted goal loop: `tools::normalize_tool_name` alias mapping, `resolve_within_workspace` path confinement, `execute_tool` dispatch, Harriet/SafetyChecker gating of `run_command`; goal loop `run_goal`/`resume_goal` with `~/.lens/goals.json` persistence and grounded system prompts; sections Status, Date, Context, Decision, Consequences, Scope/Files | Files: `docs/adr/007-workspace-confined-tools-and-goal-loop.md` | Verify: `test -f docs/adr/007-workspace-confined-tools-and-goal-loop.md && flow context check`
- [x] **T5**: Create ADR-008 documenting the optional Sapiens memory integration: opt-in HTTP client (`sapiens_url`/`sapiens_token` config), canonical facts injected into AI system prompts via `format_canonical_facts_prompt`, proposal/decision flow; sections Status, Date, Context, Decision, Consequences, Scope/Files | Files: `docs/adr/008-optional-sapiens-memory-integration.md` | Verify: `test -f docs/adr/008-optional-sapiens-memory-integration.md && flow context check`
- [x] **T6**: Rewrite `CONTEXT.md` (replace-don't-append, <100 lines, <2000 tokens): fix CLI subcommand list (`ask --daemon/--goal`, `goal --resume`, `goals`, `daemon --stop`, `history`, `config`, `setup`, `version`, `doctor --json`, `exec`, REPL default); correct `ai.rs` description to unified OpenAI-compatible SSE client with provider presets; add typed tools (`normalize_tool_name`, `resolve_within_workspace`, SSH host tools) and `sapiens` helpers to module map/helpers; keep verified invariants (workspace confinement, dual Harriet+SafetyChecker gating, redaction-before-persist, fail-open bridge, FTS5 history, grounded AI); add "Active ADRs" index listing 002–008 with one-line summaries and noting 001 as superseded; then run `flow context check` and confirm no app code touched | Files: `CONTEXT.md` | Verify: `wc -l CONTEXT.md && wc -w CONTEXT.md && flow context check && git status --short`

## Execution Log

# Progress Log

## Goal
Synchronize the repository context layer strictly from the current codebase (do NOT modify application code, tests, or build/config files): 1. Inspect the repository layout, manifests, README, existing CONTEXT.md, and all files under docs/adr/. 2. Update CONTEXT.md using replace-don't-append so it stays concise (<100 lines, <2000 tokens) and accurately reflects: current architecture, key modules/entry points, shared helpers (reuse first), domain/safety invariants, and an index of all active ADRs. 3. Audit every ADR in docs/adr/: - Create missing ADRs for major real architectural decisions already implemented in the codebase (using the next sequential number and standard sections: Status, Date, Context, Decision, Consequences, Scope/Files). - Update outdated ADRs so paths, APIs, and details match the actual code. - Mark superseded ADRs clearly as 'Superseded by ADR-XXXX' (or remove empty/placeholder ADRs that do not represent real decisions). 4. Run 'flow context check' (and verify no application code was touched with git status) until all context budgets and checks pass.

Next task: done

## T1 — Update ADR-002 (`002-native-rust-inline-terminal.md`) so provider list matches code (OpenAI-compatible presets only: ollama, omlx, opencode, openai, gemini, openrouter — drop native Anthropic claim) and Scope/Files module list includes `colorize.rs`, `theme.rs`, `ui.rs`, `setup.rs`; keep Status/Date sections intact [2026-12-23 19:23:41]
- **Verify**: `flow context check` passed (auto-verified by `flow`).

## T2 — Create ADR-005 documenting the unified OpenAI-compatible provider layer: single `stream_chat`/`list_models` SSE client in `src/ai.rs` hitting `{endpoint}/chat/completions`, provider presets resolved via `config::default_endpoint`/`resolve_endpoint`/`resolve_api_key`, 120s idle-timeout streaming, `parse_openai_sse_data`; sections Status, Date, Context, Decision, Consequences, Scope/Files [2026-12-23 19:24:55]
- **Verify**: `test -f docs/adr/005-unified-openai-compatible-provider-layer.md && flow context check` passed (auto-verified by `flow`).

## T3 — Create ADR-006 documenting the Unix-socket daemon: `~/.lens/lens-rust.sock`, line-delimited JSON RPC (`DaemonRequest::Ping/Ask/Goal`), `--stop` with PID-alive + `pid_is_lens` comm checks to guard PID reuse, `cleanup_stale_daemon_files`; sections Status, Date, Context, Decision, Consequences, Scope/Files [2026-12-23 19:28:35]
- **Verify**: `test -f docs/adr/006-unix-socket-daemon-rpc.md && flow context check` passed (auto-verified by `flow`).

## T4 — Create ADR-007 documenting the workspace-confined typed tool layer and budgeted goal loop: `tools::normalize_tool_name` alias mapping, `resolve_within_workspace` path confinement, `execute_tool` dispatch, Harriet/SafetyChecker gating of `run_command`; goal loop `run_goal`/`resume_goal` with `~/.lens/goals.json` persistence and grounded system prompts; sections Status, Date, Context, Decision, Consequences, Scope/Files [2026-12-23 19:31:52]
- **Verify**: `test -f docs/adr/007-workspace-confined-tools-and-goal-loop.md && flow context check` passed (auto-verified by `flow`).

## T5 — Create ADR-008 documenting the optional Sapiens memory integration: opt-in HTTP client (`sapiens_url`/`sapiens_token` config), canonical facts injected into AI system prompts via `format_canonical_facts_prompt`, proposal/decision flow; sections Status, Date, Context, Decision, Consequences, Scope/Files [2026-12-23 19:34:48]
- **Verify**: `test -f docs/adr/008-optional-sapiens-memory-integration.md && flow context check` passed (auto-verified by `flow`).

## T6 — Rewrite `CONTEXT.md` (replace-don't-append, <100 lines, <2000 tokens): fix CLI subcommand list (`ask --daemon/--goal`, `goal --resume`, `goals`, `daemon --stop`, `history`, `config`, `setup`, `version`, `doctor --json`, `exec`, REPL default); correct `ai.rs` description to unified OpenAI-compatible SSE client with provider presets; add typed tools (`normalize_tool_name`, `resolve_within_workspace`, SSH host tools) and `sapiens` helpers to module map/helpers; keep verified invariants (workspace confinement, dual Harriet+SafetyChecker gating, redaction-before-persist, fail-open bridge, FTS5 history, grounded AI); add "Active ADRs" index listing 002–008 with one-line summaries and noting 001 as superseded; then run `flow context check` and confirm no app code touched [2026-12-23 19:37:53]
- **Verify**: `wc -l CONTEXT.md && wc -w CONTEXT.md && flow context check && git status --short` passed (auto-verified by `flow`).
