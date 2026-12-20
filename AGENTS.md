# Lens — AI Agent Guidelines

## Project Identity
Native Rust inline terminal wrapper and AI assistant (no fullscreen TUI / no alternate screen). Wraps the user's shell (`zsh`/`sh`) inline while adding streaming multi-provider AI, budgeted `/goal` execution, Harriet deterministic policy gating, Sapiens memory integration, and SQLite FTS5 smart command history.

**Status:** Active (Native Rust v0.1.0, replacing the legacy Node.js/Ink TUI).

## Tech Stack
- **Language:** Rust (Edition 2021)
- **REPL & Completion:** `rustyline` (inline prompt, syntax highlighting, history hints, slash completion)
- **Async & HTTP/SSE:** `tokio` + `reqwest` (streaming SSE for OpenAI-compatible, Anthropic, Gemini, Ollama, oMLX, OpenCode)
- **Database:** `rusqlite` (bundled SQLite + FTS5)
- **CLI:** `clap` (derive)
- **Policy Bridge:** External `harriet` CLI (`harriet eval --json`, `harriet doctor`) + built-in `SafetyChecker`

## Architecture (`src/`)

```
src/main.rs      — CLI entry point (REPL, ask, goal, goals, daemon, history, config, exec)
src/repl.rs      — Interactive inline REPL, slash dispatch, history/stats/rerun/export, banner
src/helper.rs    — rustyline Completer, Hinter, Highlighter
src/ai.rs        — Multi-provider SSE streaming & model discovery
src/goal.rs      — Budgeted /goal loop, JSON action parser, ~/.lens/goals.json persistence
src/tools.rs     — Workspace-confined tools (fs.*, git.*, project.inspect, test.run, ssh.*, run_command)
src/harriet.rs   — Deterministic Harriet CLI bridge (eval_tool, eval_turn, doctor; fail-open)
src/safety.rs    — Built-in regex SafetyChecker, confirm_stdin, secret redaction (redact_secrets)
src/sapiens.rs   — Optional Sapiens HTTP client (health, search, documents, remember, proposals, confirm/reject)
src/db.rs        — SQLite + FTS5 history store, filtered queries, get_by_id, stats, prune
src/tasks.rs     — Background shell TaskManager (/bg, /tasks, /output)
src/daemon.rs    — Unix socket daemon (~/.lens/lens-rust.sock, PID stop, Ask & Goal RPC)
src/config.rs    — ~/.lens/config.json loader/saver (LensConfig)
src/shell.rs     — Shell execution & cd resolution
src/markdown.rs  — Streaming ANSI Markdown renderer
```

## Key Design Decisions

- **Hybrid input detection:** `ContextParser.isShellCommand()` async + LRU cache
- **Output throttling:** 50ms flush timer, spill to disk after 500 lines
- **Session persistence:** `session.json` saved after every command, restored on crash
- **Plugin system:** 4 hook points (onCommand, onOutput, onSuggest, onSystemPrompt). Registration order matters (alias before safety).
- **InputEngine:** Pure state machine replacing old imperative GhostPrompt. Subscribe via `useSyncExternalStore`.

## Route Map (slash commands)

| Command | Handler |
|---------|---------|
| `/settings` | Interactive 5-tab Settings TUI (`1:AI`, `2:Terminal`, `3:Plugins`, `4:Prompts`, `5:Tools`) |
| `/gpt <query>` | AI query + 14-tool Agent Runtime (`src/agent/AgentRuntime.ts`) |
| `/goal <desc>` | Harriet GoalSpec loop + `run_command` + read-only workspace tools |
| `/goals [id]` | Inspect persisted goal runs and checkpoints |
| `/fix` | AI analysis + budgeted Harriet repair of last failed command |
| `/history [query]` | Fuzzy/semantic search over DB (`clear` / `clear confirm` to wipe) |
| `/output [query]` | Interactive command output browser TUI |
| `/bg <cmd>` | Background task spawn |
| `/tasks` | Background tasks & recent goals TUI |
| `/alias` | Alias manager TUI |
| `/model [name]` / `/models` | Switch AI model or list server models |
| `/provider [name]` | Switch AI provider (`Ollama`, `OMLX`, `OpenCode`, `Gemini`, `Anthropic`, `OpenAI`) |
| `/ollama` / `/omlx` / `/opencode` | Set provider endpoint URL |
| `/apikey <p> <k>` | Set provider API key |
| `/theme [name]` | Switch theme (`dark`, `sunset`, `ocean`, `forest`, `mono`) |
| `/config [show\|set\|ui]` | View/edit config or open `/settings` |
| `/plugin list\|enable\|disable\|load\|unload` | Plugin management |
| `/tab new\|switch\|close` | Multi-session management (`Ctrl+T`, `Alt+1..9`, `Alt+[/]`, `Alt+W`) |
| `/export [file]` | Export active session history to Markdown |

## Key Business Logic

- **Safety checker:** 9 built-in regex rules + custom rules from `~/.lens_safety.json`
- **Memory:** Failed commands saved to SQLite; text-matched on subsequent failures
- **Proactive suggestions:** 17 rules (git add→commit, npm test→build, etc.)
- **Crash recovery:** PID check on startup; stale if >1h
- **Cold start:** ~48ms (deferred history I/O, sync builtin commands)
- **Background tasks:** Disk-logged output, native notifications (>30s tasks)

## Built-in Plugins (disablable via `/plugin disable <name>`)

| Plugin | Hook | Purpose |
|--------|------|---------|
| `alias` | onCommand | Expands user-defined aliases |
| `safety` | onCommand | Blocks dangerous commands with confirmation |
| `memory` | onOutput | Saves errors, recalls past fixes |
| `project-analyzer` | onSystemPrompt | Injects project type/structure/symbols into AI context |
| `proactive-suggestions` | onSuggest | Suggests next command (git add→commit, etc.) |

## Commands
- `npm run dev` — tsx src/cli.ts
- `npm run build` — tsup
- `npm test` — vitest run
- `npm run lint` — ESLint
- `npm run format` — Prettier

## Conventions
- ESM throughout (`import`/`export`, `.js` extensions in imports)
- TypeScript strict, Zod for config validation
- Plugin registration in `useShellEvents.ts` bootstrap effect
- State via Zustand getState() in non-React code (handlers, plugins)
- Dynamic imports for non-critical paths (defer cold start)

## Non-Goals
- Tmux integration (pane detection)
- VS Code extension
- Multi-user or cloud sync
- Full-featured shell replacement (wraps zsh, doesn't replace it)

## Spec-Driven Development (2026-08-08)
- Feature specifications live in `docs/specs/` — `SPEC-INDEX.md` (registry +
  cluster map), `SPEC-ISSUES.md` (cross-cutting discrepancies), `_TEMPLATE.md`.
- **SPEC-001…012** = baseline, reverse-engineered from code (lens as it is
  today; regression targets). **SPEC-101…107** = harness integration target
  ("The model may propose. The harness decides.").
- Rules: specs in English; ≥3 GWT per spec; `path:line` evidence; discrepancies
  recorded in §9 and SPEC-ISSUES.md — never invent behavior.
- When implementing a feature: find its spec, port the GWT criteria to vitest,
  mark the registry status; update SPEC-ISSUES entries as they get fixed.

## Change Log

| Data | Cosa |
|------|------|
| 2026-08-08 | Baseline repo repair: better-sqlite3 ABI rebuild, `ai` v6→v7 (ModelMessage, `@ai-sdk/openai-compatible` bundled), fixed pre-existing type errors (CommandRegistry store path, TaskTracker lastProject, ShellManager node-pty types, App shell.stop, cli.ts props, configCommand/ContextParser test types) → 97/97 tests + clean tsc |
| 2026-08-08 | SPEC-107 implemented: OMLX + OpenCode providers (createProvider routing, `resolveProviderEndpoint`, wiseConfig omlx/opencode, `/omlx` `/opencode` `/apikey` commands, daemon config) — 12 provider tests |
| 2026-08-08 | SPEC-101+102 implemented: `harriet` `file:` dep (Harriet package.json main/types), `src/harness/{adapter,shell-tool,outcome-view,index}.ts`, `/goal` command (goal loop: GoalSpec compile → run_command via child_process → predicate-verified DONE / structured ESCALATED), gptHandler plans route to `/goal` (frozen-plan flow deprecated) — 7 goal-loop tests |
| 2026-08-08 | SPEC-103 implemented (policy gate): harness `ToolMetadata.policyCheck` + POLICY_VIOLATION intent + budgeted REPAIR (fix: disallowed consumed no budget → infinite REPAIR), lens `src/harness/policy.ts` (SafetyChecker rules), run_command gated — closes the AI-proposed-command safety bypass |
| 2026-08-08 | SPEC-104 implemented: `/fix` rewired onto a budgeted harness REPAIR loop (policy-gated, fix persisted to memory_entries.fix_command) — closes the unbudgeted per-failure LLM calls |
| 2026-08-08 | SPEC-105+106 implemented: harness `onTurn` progress callback, harness store slice + progress lines in /goal, TaskTracker goal-aware (goal presence wins over end patterns — note: end patterns START a new task, corrected in SPEC-009), `# harness progress` prompt injection, daemon `goal` protocol + GoalRunner + `lens ask --goal` |
| 2026-08-08 | LIVE validation vs parmenide oMLX (chiave da homo/.env.local → $GLB_OMLX_API_KEY): fix AI SDK v7 system→`instructions` (WiseProvider, openai-compatible rifiutava i system message), wall-time default 120s→600s (latenza 24B ~110s/turno), harness: goal+progress proiettati in buildContext (senza, il modello riproponeva goal_spec all'infinito), goal_spec ridondante = no-op → NO_ACTION, daemon loadConfig legge apiKeys — goal reale DONE (echo hello-lens, predicati verificati) in-process e via `lens ask --goal` |

| 2026-11-07 | Changed the Parmenide oMLX default to port 8000 and normalized older saved endpoint ports; updated provider endpoint expectations | TypeScript, Wise, Vitest | `src/ai/Provider.ts`, `src/ai/__tests__/provider.test.ts`, `src/store/slices/configSlice.ts`, `src/daemon/DaemonServer.ts` |
| 2026-11-09 | Routed Lens policy loading through Harriet's layered global/project loader, passed the client cwd to daemon goals, bounded Ollama prompts and output for the two installed tags, and normalized saved Parmenide endpoint ports | TypeScript, Ollama, Harriet, Vitest | `src/{ai,daemon,harness,handlers,store}`, `README.md`, `scripts/verify-docs.py` |
| 2026-11-09 | Hardened zsh startup and PTY OSC parsing; added prompt cursor editing, path-safe completions, staged-history input sync, and removed shell interpretation from command detection | TypeScript, zsh, node-pty, Vitest | `src/{pty,engine,ui,modules}` |
| 2026-11-09 | Routed PTY output and busy/cwd state by owning session, allowed tab controls during commands, fixed stale/cumulative completions from the subscribed prompt, and stopped child shell exits from terminating Lens | TypeScript, Ink, Zustand, node-pty, Vitest | `src/hooks/useShellEvents.ts`, `src/engine`, `src/ui/{App,GhostPrompt}.tsx`, `src/store`, `src/handlers/commandHandler.ts`, `src/pty/ShellManager.ts` |
| 2026-11-09 | Added testable multiline paste handling and recent shell output selection for clipboard copy | TypeScript, Ink, Vitest | `src/engine/InputEngine.ts`, `src/ui/{App,outputClipboard.ts}`, `src/modules/clipboard.ts` |
| 2026-11-09 | Resolved session recovery paths at runtime and verified persisted session/command history and the 1000-entry cap in a temporary home | TypeScript, Node.js, Vitest | `src/recovery/SessionRecovery.ts`, `src/recovery/__tests__/SessionRecovery.test.ts` |
| 2026-11-09 | Fixed long-output spill to include the initial in-memory lines; verified 750-line recovery and Ctrl+Shift+C routing with an isolated clipboard sink | TypeScript, Vitest | `src/pty/OutputSpill.ts`, `src/pty/__tests__/OutputSpill.test.ts`, `src/hooks/useShellEvents.ts`, `src/ui/__tests__/outputClipboard.test.ts`, `README.md`, `docs/roadmap-personal-terminal.md` |
| 2026-11-10 | Added goal cancellation propagation from TUI and daemon to provider streams and shell process groups; serialize daemon goal runs and report lifecycle IDs | TypeScript, AI SDK, node:child_process, Vitest | `src/{ai,daemon,harness,handlers}`, `docs/specs/SPEC-102-harness-goal-executor.md`, `docs/specs/SPEC-106-daemon-orchestrator.md` |
| 2026-11-10 | Persisted goal lifecycle records atomically with owner/PID recovery checks and added `/goals` plus `lens goals [id]` inspection | TypeScript, Node.js, Vitest | `src/daemon/GoalRunStore.ts`, `src/daemon/DaemonServer.ts`, `src/handlers/goalHandler.ts`, `src/commands/index.ts`, `src/cli.ts`, `README.md`, `docs/specs/SPEC-106-daemon-orchestrator.md` |
| 2026-11-10 | Cancel owned goal runs when the user closes a TUI tab/exits or the daemon shuts down; persist cancellation before process teardown | TypeScript, AbortController, Vitest | `src/harness/activeGoals.ts`, `src/hooks/useShellEvents.ts`, `src/ui/App.tsx`, `src/daemon/{DaemonServer,goalSocket}.ts`, `src/cli.ts` |
| 2026-11-10 | Keep goal cancellation effective when synchronous lifecycle persistence fails; finalization can retry the terminal record | TypeScript, AbortController, Vitest | `src/harness/activeGoals.ts`, `src/harness/__tests__/goal-cancellation.test.ts`, `docs/roadmap-personal-terminal.md` |
| 2026-11-10 | Add serializable Harriet execution checkpoints and resume escalated goals under the same ID from daemon CLI or TUI without replaying completed tools | TypeScript, Harriet, Vitest | `../harriet/src/orchestrator.ts`, `src/{harness,daemon,handlers,commands,cli.ts}`, `README.md`, `docs/specs/SPEC-106-daemon-orchestrator.md` |
| 2026-11-10 | Added readline/zsh editing shortcuts (`Ctrl+W`, `Ctrl+U`, `Ctrl+K`, `Alt+←/→`), Header tab bar with busy status and tab hotkeys (`Ctrl+T`, `Alt+1..9`), fixed all 12 `Theme` TypeScript errors, and completed Phase 3 (`EventLog`/`TraceEvent` checkpoint reconstruction, `lastOutput`/`policyTraces` in `GoalRunStore`, `/tasks` goal rows, child timeout termination tests) | TypeScript, Ink, Harriet, Vitest | `../harriet/src/{orchestrator,state/event-log,observability/trace}.ts`, `src/{engine,ui,store,daemon,handlers,commands,cli.ts,harness}`, `README.md`, `docs/roadmap-personal-terminal.md`, `docs/specs/SPEC-106-daemon-orchestrator.md` |
| 2026-11-10 | Surfaced `streamText` `onError` failures in `WiseAIProvider`, routed natural-language questions to conversational AI mode with query echo and prose fallback in `gptHandler`, and budgeted viewport history by visual lines in `AppShell` | TypeScript, AI SDK, Ink, Vitest | `src/ai/{WiseProvider.ts,__tests__/provider.test.ts}`, `src/handlers/{gptHandler.ts,__tests__/gptHandler.test.ts}`, `src/ui/AppShell.tsx` |
| 2026-11-10 | Added `/settings` command and rebuilt `ConfigView` into a unified interactive Lens Settings screen with provider/model/endpoint/API-key/theme/UI toggles and live AI connection testing | TypeScript, Ink, Zustand, Vitest | `src/ui/{ConfigView,AppShell}.tsx`, `src/commands/{index,__tests__/configCommand.test}.ts`, `src/store/slices/configSlice.ts`, `src/modules/ContextParser.ts` |
| 2026-11-11 | Re-audited externally changed Lens provider, prompt budgeting, terminal input, session, goal persistence, and settings flows; verified tests, typecheck, build, and documentation status | TypeScript, Ollama, Harriet, Ink, Vitest | `src/{ai,daemon,engine,handlers,pty,recovery,store,ui}`, `docs/roadmap-personal-terminal.md` |
| 2026-11-11 | Replaced broad history redaction with contextual value masking for credential assignments/options/headers/URLs and private-key blocks; preserved benign command history and added persistence regressions | TypeScript, Node.js, Vitest | `src/history/HistoryManager.ts`, `src/history/__tests__/HistoryManager.test.ts`, `docs/specs/SPEC-{010-persistence-recovery,ISSUES}.md`, `docs/roadmap-personal-terminal.md` |
| 2026-11-11 | Completed Phase 4: contextual secret redaction across history stores, explicit history clearing, semantic-vs-FTS evidence, debounced atomic session snapshots, isolated plugin hooks, and policy-path regression checks | TypeScript, SQLite, Harriet, Vitest | `src/{history,db,recovery,plugins,handlers,harness,modules}`, `README.md`, `docs/specs/*`, `docs/roadmap-personal-terminal.md` |
| 2026-11-12 | Added typed filesystem tools, live-verified Ollama auth/tool calls, shared Harriet/daemon reads, and TUI patch/test tools guarded by exact previews and approval; fixed registry schema typing | TypeScript, AI SDK 7, Wise 2.2, Zod, Harriet, Vitest | `src/agent/*`, `src/ai/*`, `src/harness/*`, `src/daemon/*`, `src/handlers/*`, `README.md`, `docs/agent-runtime-roadmap.md`, `docs/specs/SPEC-108-agent-runtime-typed-tools.md`, `../commons/wise/src/core/providers/ollama.ts` |
| 2026-11-12 | Upgraded `/settings` (`ConfigView.tsx`) to a two-column bordered layout with category jump tabs, live AI inspector (latency/token budget/server models), live theme color swatches & terminal preview, built-in plugin toggles, and hid the shell scrollbar on overlay views | TypeScript, Ink, Zustand, Vitest | `src/ui/{ConfigView,AppShell}.tsx`, `AGENTS.md` |
| 2026-11-12 | Added a centralized, hot-editable System Prompts registry (`src/ai/systemPrompts.ts`, persisted in `~/.lens/prompts.json`) and a `[4] System Prompts` tab in `/settings` with full prompt viewer, inline editing, `$EDITOR` integration (`e`), and default reset (`d`) | TypeScript, Ink, Node.js, Vitest | `src/ai/{systemPrompts.ts,__tests__/systemPrompts.test.ts}`, `src/handlers/gptHandler.ts`, `src/harness/{adapter,index}.ts`, `src/daemon/DaemonServer.ts`, `src/ui/ConfigView.tsx` |
| 2026-11-12 | Added per-step Ollama context fitting, workspace tool allowlists, in-memory daemon ask resume, and patch→test sequencing; verified y/n approval through the real GhostPrompt/handler path on a PTY and live `fs.read_file` with both configured Ollama tags | TypeScript, AI SDK 7, Zod, Node.js, Ink, PTY, Vitest | `src/ai/{contextBudget.ts,WiseProvider.ts}`, `src/agent/{AgentRuntime.ts,filesystemTools.ts,__tests__/approvalPty.test.ts}`, `src/daemon/{DaemonServer.ts,AskClient.ts,__tests__/DaemonAsk.test.ts}`, `src/cli.ts`, `README.md`, `docs/{agent-runtime-roadmap.md,specs/SPEC-108-agent-runtime-typed-tools.md}` |
| 2026-11-12 | Added deterministic reporting when a tool-only model turn has no final prose; PTY-tested AgentRuntime→registry→approval→patch and live-verified Qwen read→approved patch on a synthetic workspace | TypeScript, AI SDK 7, Ollama, Ink, PTY, Vitest | `src/agent/{AgentRuntime.ts,__tests__/*Pty*}`, `src/agent/__tests__/AgentRuntime.test.ts`, `README.md`, `docs/{agent-runtime-roadmap.md,specs/SPEC-108-agent-runtime-typed-tools.md}` |
| 2026-11-12 | Added built-in `git.status` and `git.diff` read-only tools with fixed arguments, bounded execution/output, disabled external diff hooks, credential redaction, and live Qwen verification on a synthetic repository | TypeScript, Node.js, Git, Zod, Ollama, Vitest | `src/agent/filesystemTools.ts`, `src/agent/__tests__/filesystemTools.test.ts`, `README.md`, `docs/{agent-runtime-roadmap.md,specs/SPEC-108-agent-runtime-typed-tools.md}` |
| 2026-11-12 | Reconciled SPEC-108 and daemon issue status with implemented allowlists, test tools, ask lifecycle persistence/resume, and clarified that prompt customization cannot grant runtime capabilities; made the linked SPEC-108 document includable | Markdown, Agent-Protocol | `.gitignore`, `docs/specs/{SPEC-INDEX.md,SPEC-ISSUES.md,SPEC-108-agent-runtime-typed-tools.md}` |
| 2026-11-12 | Verified the full CLI/TUI live-model approval path with Qwen: real tool call, exact preview, unchanged fixture before consent, and patch applied only after `y` plus Enter | TypeScript, Ollama, Ink, PTY | `src/cli.ts`, `src/handlers/{commandHandler,gptHandler}.ts`, `src/agent/{AgentRuntime,ApprovalGate,filesystemTools}.ts`, `docs/{agent-runtime-roadmap.md,specs/SPEC-108-agent-runtime-typed-tools.md}` |
| 2026-11-12 | Rechecked installed `lens` version/help and confirmed the global executable resolves to this checkout's `dist/cli.js` with matching SHA-256 | Node.js, npm | `dist/cli.js`, `docs/phase5-adoption-log.md` |
| 2026-11-12 | Live-verified the installed `lens` binary against the configured Tailscale IP: `/gpt` invoked `fs.read_file` and returned a synthetic marker using Qwen | Node.js, Ollama, Ink, PTY | `/Users/gianluca/.local/bin/lens`, `docs/{agent-runtime-roadmap.md,phase5-adoption-log.md,specs/SPEC-108-agent-runtime-typed-tools.md}` |
| 2026-11-12 | Live-verified the `omlx` OpenAI-compatible adapter against the active Ollama `/v1` endpoint using the configured key; labeled it interoperability evidence, not oMLX server certification | Wise, Ollama, TypeScript | `src/ai/WiseProvider.ts`, `docs/{agent-runtime-roadmap.md,specs/SPEC-108-agent-runtime-typed-tools.md}` |
| 2026-11-12 | Stress-tested Qwen live with 62 synthetic messages; confirmed the budgeted request keeps the latest user instruction and reads the expected fixture marker at about 4,500 estimated input tokens | TypeScript, Ollama, AI SDK | `src/ai/{contextBudget.ts,WiseProvider.ts}`, `src/agent/AgentRuntime.ts`, `docs/{agent-runtime-roadmap.md,phase5-adoption-log.md,specs/SPEC-108-agent-runtime-typed-tools.md}` |
| 2026-11-12 | Live-verified a five-call serial Qwen tool loop over synthetic files; all five exact file markers reached the final answer | TypeScript, Ollama, AI SDK | `src/agent/{AgentRuntime.ts,filesystemTools.ts}`, `docs/{agent-runtime-roadmap.md,phase5-adoption-log.md,specs/SPEC-108-agent-runtime-typed-tools.md}` |
| 2026-11-12 | Added SPEC-109 project inspection, bounded multi-file reads, safe test discovery, and bounded/redacted Git log/show tools to the existing typed runtime | TypeScript, Zod, Git, Vitest | `src/agent/{filesystemTools.ts,projectTools.ts,__tests__/workspaceIntelligence.test.ts,__tests__/AgentRuntime.test.ts}`, `README.md`, `docs/{agent-runtime-roadmap.md,specs/SPEC-109-workspace-intelligence.md,SPEC-INDEX.md}` |
| 2026-11-12 | Added explicit SSH alias discovery and TUI-only, approval-gated fixed remote health checks with target revalidation | TypeScript, OpenSSH, Zod, Vitest | `src/agent/{sshTools.ts,ToolRegistry.ts,AgentRuntime.ts,__tests__/sshTools.test.ts}`, `README.md`, `docs/{agent-runtime-roadmap.md,specs/SPEC-110-ssh-inspection-tools.md,SPEC-INDEX.md}` |
| 2026-11-12 | Unified the new Agent Runtime with the TUI: deduplicated `ProjectAnalyzer` injection in `gptHandler`, added tool result summaries for all 14 SPEC-108/109/110 tools, added live approval status banner & syntax-colored diff previews in `HistoryMessage`/`Footer`/`AppShell`, added tab `[5:Tools]` in `/settings` (`ConfigView.tsx`) with `.lens/agent-tools.json` allowlist persistence, and updated `goal_executor` default prompt | TypeScript, Ink, Zustand, Vitest | `src/handlers/{gptHandler.ts,__tests__/gptHandler.test.ts}`, `src/agent/{AgentRuntime.ts,ApprovalGate.ts,filesystemTools.ts,__tests__/filesystemTools.test.ts}`, `src/ui/{ConfigView.tsx,HistoryMessage.tsx,Footer.tsx,AppShell.tsx}`, `src/store/slices/uiSlice.ts`, `src/ai/systemPrompts.ts`, `src/plugins/built-in/project-analyzer-plugin.ts` |
| 2026-11-13 | Streamlined `Header` and `Footer` (removed static version/runtime badges from `Header`, made `Environment` cwd-aware, moved Lens/Node/OS/workspace runtime diagnostics to `/settings` `[2:Terminal]`, added dynamic multi-tab `Alt+[/]` hints and `Provider · Model` / active goal status in `Footer`), and capped agent ambient context + tool-result payloads in `contextBudget` | TypeScript, Ink, Vitest | `src/ui/{Header.tsx,Footer.tsx,ConfigView.tsx,__tests__/Header.test.ts}`, `src/modules/Environment.ts`, `src/ai/{contextBudget.ts,__tests__/contextBudget.test.ts}`, `src/handlers/{gptHandler.ts,__tests__/gptHandler.test.ts}` |

## 11. Implementation Status (Last Updated: 2026-12-20)

- **2026-12-20:** Populated `CONTEXT.md`, updated `.flow.toml` for Rust (`make lint && make test`, `make install`), and added numbered English ADRs in `docs/adr/` covering lens's core architecture.

### Recently Completed

- **2026-12-17:** Added SSE parsing unit tests in `src/ai.rs` (gap #5 from `docs/ARCHITECTURE-REVIEW.md`): edge-case coverage for `parse_openai_sse_data` — malformed/truncated JSON, empty/whitespace payloads, empty `choices`, `delta` without `content`, and null/empty/non-string `content` — all asserting `None`/expected values with no panic; production logic unchanged. Verified with `cargo test ai::tests` and `cargo clippy --all-targets -- -D warnings`.

- **2026-12-17:** Added `lens doctor --json`: structured serde JSON report (keys `config`, `db`, `llm`, `harriet`, `sapiens`, `daemon`) emitted when the flag is set, with the human-readable text output unchanged by default; unit tests verify JSON serialization and default backward compatibility. Also added the `scripts/verify-docs.py --staged` documentation-consistency hook (requires the status section to describe `lens doctor --json`).

- **2026-12-17:** Added dispatch unit tests for `src/commands.rs` (gap #2 from `docs/ARCHITECTURE-REVIEW.md`): a `#[cfg(test)] mod tests` with temp-home/temp-SQLite fixtures covers slash-command dispatch routing (`/help`, `/version`, `/config` show, empty `/history`), graceful handling of unknown/empty/whitespace commands (no panic), and argument parsing (multi-space collapsing, `/config set` validation, `/history` flags and `--since` duration parsing).

- **2026-12-17:** Hardened the Rust daemon (`src/daemon.rs`): before sending SIGTERM on `--stop`, the recorded PID is verified as alive and belonging to a lens process (`kill(pid, 0)` + process-name check) to avoid PID-reuse kills; stale socket/PID files are safely removed at startup when the recorded PID is dead or not a lens process. Added unit tests covering PID identity/liveness (own PID, PID 1, dead PID), stale-file cleanup, and a Unix-socket RPC round-trip. Verified with `cargo test daemon::` and `cargo clippy --all-targets -- -D warnings`.

- **2026-12-17:** Completed senior architecture review (`docs/ARCHITECTURE-REVIEW.md`), safety-chain audit (`docs/audit-safety-chain.md`), and dependency/toolchain audit (`docs/audit-dependencies.md`).

- **2026-12-03:** Integrated Sapiens deterministic canonical facts (`/sapiens facts|fact-set|fact-del` and automatic verbatim system-prompt injection in `handle_gpt`), verified with `35/35` unit tests passing and `cargo clippy -- -D warnings`.

- Built the native Rust inline terminal edition in `lens/rust/` (no TUI / alternate screen): `rustyline` prompt, inherited-TTY shell execution, `rusqlite` WAL + FTS5 history, native SSE streaming client (`Ollama`, `oMLX`, `OpenCode`, `OpenAI`, `Anthropic`, `Gemini`), `SafetyChecker` with `y/n` stdin confirmation, workspace-scoped tools (`fs.*`, `git.status`, `run_command`), budgeted `/goal` loop, Unix-socket `lens daemon` + `lens ask --daemon`, and `/sapiens` REST client.
- Cleaned up the 3 unused-import lint warnings in `src/harness/engine/{context,dsl}/compiler.ts`, aligned `package.json` `repository.url` to `http://platone:3000/gianluca/lens.git`, and verified `tsc --noEmit` (0 errors), `npm run lint` (0 errors, 0 warnings), `npm test` (57/57 files, 330/330 tests), and `npm run build` (`Runtime startup verified: Lens 2.0.0`).

- Fixed installed CLI startup after Harriet removed its embedded goal-engine exports: restored the MIT engine snapshot `c52d9ef` under `src/harness/engine`, retained current Harriet guardrail policy integration, and added a built-CLI startup check to `npm run build`. Verified: 330/330 tests, typecheck, build startup smoke check, and installed CLI TUI startup in a real PTY with an isolated temporary home. Lint has zero errors and three unused-import warnings in the recovered snapshot.

- Added optional Sapiens shared memory (SPEC-111): default-off private config, environment token, scoped bounded REST reads, document citations, manual/assisted modes with provider consent, Settings category 6, and explicit TUI proposal/confirm/reject approvals with stale-preview checks. Synthetic connector/runtime/approval tests pass; live service certification is pending. The Harriet export incompatibility was resolved on 2026-11-23; typecheck and goal/daemon tests now pass.

- Added foreground SSH terminal handoff: SSH commands receive typed keys and control sequences through the active PTY; raw ANSI output bypasses Lens history/render filtering, and the Lens prompt returns when the shell emits its exit marker. Verified with synthetic PTY lifecycle tests; no live remote login was attempted.

- Streamlined `Header` and `Footer` and moved static version/runtime diagnostics into `/settings` (`2:Terminal`): `Header` now renders `lens in <cwd>`, session tabs, and `cwd`-aware Git branch/status (`Environment.getGitInfo(cwd)`); `Footer` adapts its left-hand key hints when 2+ tabs are open (`Alt+[/] switch tab`) and displays `Provider · Model` plus active goal status (`🎯 goal active`) on the right; `/settings → 2:Terminal` displays a `System & Runtime Versions` card (`Lens v2.0.0`, `Node / OS`, `Shell`, and detected workspace runtimes).

- Integrated the SPEC-108/109/110 Agent Runtime into the TUI and Settings: removed duplicate `ProjectAnalyzer` prompt injection in `gptHandler`, added rich one-line summaries for all 14 built-in agent tools (`fs.*`, `git.*`, `project.inspect`, `test.*`, `ssh.*`), added reactive pending-approval state (`pendingAgentApproval`) with a prompt-level `y/n` banner, Footer indicator (`⚠ Awaiting approval (y/n)`), and colored unified-diff rendering in `HistoryMessage`, added tab `5:Tools` in `/settings` (`ConfigView.tsx`) to inspect and toggle workspace tool allowlists (`.lens/agent-tools.json`), and updated the default `goal_executor` system prompt to reference the full read-only workspace toolset.
- Added a centralized System Prompts registry (`src/ai/systemPrompts.ts`) persisted in `~/.lens/prompts.json` and exposed in `/settings` under tab `[4] System Prompts`, allowing live inspection, inline editing (`Enter`), external `$EDITOR` editing (`e`), and factory-default reset (`d`) for `assistant_chat`, `nlp_translator`, `goal_executor`, `daemon_ask`, and additive `custom_instructions` without recompiling Lens.
- Upgraded `/settings` (`ConfigView.tsx`) to a two-column bordered TUI with category navigation (`[1] AI & Models`, `[2] UI & Terminal`, `[3] Plugins & Safety`, `[4] System Prompts`), unsaved-changes badge, contextual right-hand inspector (AI endpoint/context budget/latency/server model list, live theme color swatches and mini terminal preview, built-in plugin hook inspector, and full system prompt reader/editor), interactive built-in plugin toggles (`alias`, `safety`, `memory`, `project-analyzer`, `proactive-suggestions`), `defaultShell` selector, and hidden shell scrollbar when non-shell views are active.
- Added a bounded conversational agent runtime behind natural-language `/gpt` requests. A namespaced/versioned Zod registry exposes filesystem read/list/search tools; identical validated calls reuse their result. Harriet `/goal` and daemon goal/ask share read tools, and daemon ask lifecycle/tool summaries persist privately without raw file content. In the TUI, `fs.apply_patch` and manifest-checked `test.run` show the exact action and require separate `y`/`n` approval; patch writes recheck hashes and test output is bounded/redacted. Wise forwards configured Ollama keys to model listing and inference; live `fs.read_file` calls succeeded against the currently reachable endpoint without an Ollama key configured with `qwen3.5:9b-mlx` and `gemma4:12b-mlx`. A native PTY test drives `y`/`n` through `GhostPrompt` and `handleSubmit`; registry tests cover patch application and patch→test.
- Tool-only provider turns now return a deterministic summary from validated results/errors if no final text arrives. A live Qwen run read and patched a temporary fixture after checking the exact preview and unchanged pre-approval bytes; the complete CLI/TUI approval path is also live-verified with an isolated synthetic workspace.
- Added `git.status` and `git.diff` to the built-in workspace registry as fixed-argument, read-only tools; `git.diff` disables external diff/textconv and redacts credential values. Synthetic Git repository tests cover status, diff, non-repository errors, and the output cap.
- Added SPEC-109 workspace intelligence tools: `project.inspect` reads only fixed root manifests and exposes safe metadata, `fs.read_many` reads up to four bounded workspace files, `git.log`/`git.show` provide fixed-argument bounded history, and `test.discover` identifies supported runners without executing project scripts. Runtime and synthetic workspace tests cover discovery, redaction, limits, partial failures, and registry integration.
- Added SPEC-110 SSH tools: `ssh.list_hosts` reports explicit safe aliases and `ssh.inspect_host` offers three fixed remote checks only in the interactive TUI, with exact per-call approval, strict host-key checks, disabled forwarding, bounded redacted output, and target revalidation after approval. Tests use synthetic SSH config and a fake SSH executable; no remote host was contacted.
- Added `/settings` (and `/config ui`, plus `/provider` and `/theme` with no args) opening a unified interactive Settings TUI (`ConfigView.tsx`) covering AI Provider (`Ollama`, `OMLX`, `OpenCode`, `Gemini`, `Anthropic`, `OpenAI`), Model, Endpoint URL presets/editing, API Key, live AI connection & model list fetching (`t`), UI Theme, Secondary Shell Prompt toggle, Multi-line toggle, History Max, Scrollback, and Default Editor.
- Completed Phase 4 criteria 1–6 on 2026-11-11: 229 tests across 42 files, typecheck, build, lint, and documentation verification pass.
- Added a measured answer for largest-file questions: Lens normalizes Italian apostrophes, runs one fixed, platform-native read-only command in the active CWD after SafetyChecker and Harriet policy approval, then displays command, output, and result. Markdown examples no longer become orchestration plans; structured `orchestration_plan` JSON remains required.
- Tightened HistoryManager redaction to preserve command text while masking contextual credential values in user input, executed commands, and model responses; regression tests ensure `ssh-keygen` and `keyword` remain searchable.
- Fixed silent AI call failures in `WiseAIProvider.streamChat` (which previously swallowed `streamText` `onError` connection errors and yielded an empty stream), updated `handleGpt` to echo `✦ <query>` and route natural-language questions (`isQuestionQuery`) directly to conversational streaming mode (with prose fallback for auto-translation), and updated `AppShell` to budget wrapped history by terminal display width so long output retains space for the prompt.
- Kept the shell prompt visible after long output by counting ANSI-stripped terminal display cells (including wide characters and tabs) when selecting recent history; full Lens history remains intact.
- Styled AI questions like shell command echoes (timestamp inline, bold theme-primary `✦` text on the normal background); AI answers and shell outputs share a subtle gray result band. Command-specific renderers remain unchanged.
- Completed Phase 3 of `docs/roadmap-personal-terminal.md`: Harriet checkpoints now persist and restore `EventLog` and `TraceEvent` timelines across resume; `GoalRunStore` records `lastOutput`, `events`, and `policyTraces` (inspectable via `lens goals [id]` and `/goals [id]`); `/tasks` renders recent goal runs with progress bars; `handleAsk` honours socket/daemon cancellation; and child-process timeout tree termination is verified.
- Added readline/zsh word and line editing keybindings (`Ctrl+W`, `Alt+Backspace`, `Alt+D`, `Ctrl+U`, `Ctrl+K`, `Alt+←/→`, `Alt+B/F`) and a visual Tab Bar in `Header` with busy indicators (`⏳`), `cwd` synchronization, and hotkeys (`Ctrl+T`, `Alt+1..9`, `Alt+[/]`, `Alt+W`).
- Resolved all 12 pre-existing `Theme` TypeScript errors in `src/ui/themes.ts` so `npx tsc --noEmit` passes with zero errors across the entire repository.
- Integrated Harriet tool rules into Lens `/goal`, `/fix`, and daemon command validation while preserving the direct-shell SafetyChecker flow.
- Unified `/goal`, `/fix`, and daemon `lens ask --goal` on `GoalExecutionService`, carrying the client working directory into fixed command execution and project policy lookup.
- Reworked zsh startup shims to chain user startup files and install exit/cwd hooks after `.zshrc`; added PTY chunk-safe OSC parsing. Synthetic and actual-user-config probes verified cwd, nonzero exit and Ctrl+C.
- Added cursor-aware prompt editing and completion, and wired selected commands from history/output/suggestions into the active prompt editor.
- Kept PTY listeners alive across tab changes and isolated command/output buffers and spill files per session; inactive-session events now update only their owning session. A live PTY probe switched away from and back to a running `sleep 120`, with the original tab still busy and its history intact.
- Allowed `/tab` control commands while a shell is busy so users can switch away from long-running commands; ordinary slash commands remain disabled during execution. Automated routing coverage passes; interactive copy/paste/history/completion checks remain tracked in `docs/roadmap-personal-terminal.md`.
- Shell PTY exit callbacks no longer call `process.exit` or restore Lens's alternate screen; the event updates only its owning session. A live close-tab test confirmed another busy shell continued and Lens stayed open.
- Moved prompt hint/mode updates into the InputEngine subscriber; stale suggestions are rejected and Tab candidate cycling reapplies each candidate to the original token. Clipboard output selects the latest 20 shell entries; multiline paste stays in the prompt until submitted.
- Session recovery tests use a temporary home directory and verify restored session data, command history, truncation limits and clean-state deletion.
- Long-output spill now writes the complete command output once the 500-line in-memory cap is exceeded; a 750-line temp-file test verified the first and last lines. The `Ctrl+Shift+C` routing test uses an injected clipboard sink and leaves the real clipboard untouched.
- Goal cancellation now flows from TUI Ctrl+C or daemon socket disconnect to provider streaming and the shell process group; the daemon returns `busy` while another goal is active. Escalated goals persist execution checkpoints and can resume from the daemon CLI or TUI with the same ID; interrupted active runs remain fail-closed and are never replayed.
- TUI goal cancellation aborts the provider/process before attempting synchronous lifecycle persistence; a store write error cannot prevent cancellation, and the run finalizer still attempts to save its terminal state.
- Goal lifecycle records persist atomically under `~/.lens/goals/` with owner/PID checks; `/goals` and `lens goals [id]` inspect status, progress, exit code and satisfied goals. Escalated checkpoints restore verified facts, predicates, budgets and recovery context; full event-log replay and live transport verification remain open.
- Replaced shell-interpolated `which` detection with `execFile` argument passing to prevent metacharacter execution.
- Moved shell-mode and completion-hint synchronization into `GhostPrompt`, which observes every InputEngine change; added prefix-scoped hint validation and stable-base cycling for filesystem suggestions.

### Current Architecture Snapshot

- Codex project instructions and implementation status are maintained in this `AGENTS.md` file.
- Agent-Protocol validates this file as the sole configured project document.
- TUI and daemon goal requests share one service that creates a fresh Harness orchestrator per run; command execution is pinned to the request cwd and the model cannot override it.
- Natural-language chat uses `AgentRuntime` plus a typed tool catalog; Harriet goal runs and daemon jobs share workspace read tools and their existing `run_command` policy path. Daemon conversational runs persist lifecycle/tool summaries separately from goal records.

### Known Active Areas

- AI-proposed command policy and goal execution.
- Agent runtime: `docs/agent-runtime-roadmap.md` and SPEC-108; live tool calls are verified for two Ollama models, including a complete Qwen CLI/TUI read→preview→separate y/Enter approval→patch flow and a ten-request sequential Qwen soak with 10/10 synthetic file markers verified. Per-step Ollama context fitting preserves tool-call/result groups; `.lens/agent-tools.json` allowlists built-in filesystem/Git tools; daemon `ask` completion, disconnect cancellation, and in-memory resume pass real Unix-socket tests; patch→test and nonzero test results are covered. Live checks for other providers and adoption over longer work sessions remain open. The hostname `parmenide:8000/v1/models` returns 403 while the same IPv4 with the numeric `Host` header returns 200, identifying a virtual-host/proxy rule; the service is Ollama 0.40.15, not a live oMLX check. Loading executable project/plugin handlers remains intentionally unsupported. Ask checkpoints do not survive daemon shutdown.
- Personal-terminal roadmap: `docs/roadmap-personal-terminal.md`; Phases 1–4 are complete, Phase 5 (real-world personal adoption trial) is active. Resume at its first incomplete acceptance criterion and preserve all later roadmap phases.

### Known Gaps / TODOs

- Phase 4 findings SPEC-ISSUE-008/010/011/013 are closed or confirmed stale. Phase 5 still needs a real-world adoption trial.
- **2026-11-29 (Rust Replacement & Documentation):** Replaced the legacy Node.js/TypeScript TUI with the native Rust inline terminal implementation at repository root (`Cargo.toml`, `src/*.rs`, `Makefile`), removing `src/*.ts`, `package.json`, and `node_modules/`. Added multi-provider SSE streaming (`omlx`, `ollama`, `opencode`, `openai`, `anthropic`, `gemini`), budgeted `/goal` loop with workspace/SSH/test tools and `goals.json` persistence, Unix-socket daemon (`--stop`, `ask --daemon --goal`), background task manager (`/bg`, `/tasks`, `/output`), Ambros-style smart history (`redact_secrets`, `/history` filters, `/last`, `/rerun` / `!<id>`, `/stats`, `history_max` pruning, `[#id · ms]` badges), Harriet CLI policy bridge (`/harriet`), Sapiens memory workflow (`/sapiens`), optional `/nl` auto-routing, categorized `/help` & `/config`, and updated `README.md` plus `docs/` (`README.md`, `ARCHITECTURE.md`, `COMMANDS.md`, `CONFIGURATION.md`). Verified with `cargo test` (27/27 passing), `make build`, `make install`, and end-to-end CLI/REPL/Harriet/Sapiens checks.
