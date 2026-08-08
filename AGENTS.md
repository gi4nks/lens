# Lens Shell — AI Agent Guidelines

## Project Identity
AI-powered terminal assistant and shell wrapper. TUI built with React + Ink. Wraps the user's shell (zsh) via PTY for hybrid shell/NL workflow. Local-first with Ollama, supports Gemini/Anthropic/OpenAI.

**Status:** Active development. v1.2.1 → v2.0.0 (plugin architecture).

## Tech Stack
- **Runtime:** Node.js 20+, ESM
- **UI:** React 19 + Ink 7 (terminal React renderer) via `@gi4nks/ink`
- **AI:** `@gi4nks/wise` (unified provider: Ollama, Gemini, Anthropic, OpenAI)
- **DB:** SQLite via `better-sqlite3` with FTS5 full-text search
- **State:** Zustand 5
- **PTY:** `@lydell/node-pty` for shell subprocess management
- **Build:** tsup (ESM bundle)
- **CI/CD:** semantic-release + GitHub Actions

## Architecture

```
src/cli.ts → renders <App> via Ink
src/ui/App.tsx — root component, InputEngine lifecycle, session recovery
src/ui/AppShell.tsx — layout: Header, Body, Footer, GhostPrompt
src/ui/GhostPrompt.tsx — input orchestrator (35 lines), delegates to InputEngine

src/engine/InputEngine.ts — pure state machine for input handling
src/engine/Keymap.ts — configurable keybindings

src/pty/ShellManager.ts — PTY lifecycle, ANSI scrubbing, OSC 7/9001 parsing
src/hooks/useShellEvents.ts — PTY event wiring, output throttling, spill

src/plugins/PluginSystem.ts — LensPlugin interface + PluginRegistry
src/plugins/built-in/ — alias, safety, memory, project-analyzer, proactive-suggestions
src/plugins/examples/ — hello, git-status reference implementations

src/handlers/commandHandler.ts — submit dispatch: slash cmds, AI, shell exec
src/store/index.ts — Zustand store (sessions, history, config, AI state)
src/db/LensDB.ts — SQLite persistence, FTS5, memory entries, proactive suggestions
src/recovery/SessionRecovery.ts — crash recovery, session persistence
src/daemon/DaemonServer.ts — Unix socket daemon for IPC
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
| `/gpt <query>` | AI query + orchestration |
| `/fix` | AI analysis of last failed command |
| `/history [query]` | Fuzzy/semantic search over DB |
| `/bg <cmd>` | Background task spawn |
| `/tasks` | Background tasks TUI |
| `/alias` | Alias manager TUI |
| `/model <name>` | Switch AI model |
| `/provider <name>` | Switch AI provider |
| `/theme <name>` | Switch theme |
| `/config` | View/edit config |
| `/plugin list\|load\|unload` | Plugin management |
| `/tab new\|switch\|close` | Multi-session management |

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
| 2026-08-08 | SPEC-101+102 implemented: `harness` `file:` dep (harness package.json main/types), `src/harness/{adapter,shell-tool,outcome-view,index}.ts`, `/goal` command (goal loop: GoalSpec compile → run_command via child_process → predicate-verified DONE / structured ESCALATED), gptHandler plans route to `/goal` (frozen-plan flow deprecated) — 7 goal-loop tests |
| 2026-08-08 | SPEC-103 implemented (policy gate): harness `ToolMetadata.policyCheck` + POLICY_VIOLATION intent + budgeted REPAIR (fix: disallowed consumed no budget → infinite REPAIR), lens `src/harness/policy.ts` (SafetyChecker rules), run_command gated — closes the AI-proposed-command safety bypass |
| 2026-08-08 | SPEC-104 implemented: `/fix` rewired onto a budgeted harness REPAIR loop (policy-gated, fix persisted to memory_entries.fix_command) — closes the unbudgeted per-failure LLM calls |
| 2026-08-08 | SPEC-105+106 implemented: harness `onTurn` progress callback, harness store slice + progress lines in /goal, TaskTracker goal-aware (goal presence wins over end patterns — note: end patterns START a new task, corrected in SPEC-009), `# harness progress` prompt injection, daemon `goal` protocol + GoalRunner + `lens ask --goal` |
| 2026-08-08 | LIVE validation vs parmenide oMLX (chiave da homo/.env.local → $GLB_OMLX_API_KEY): fix AI SDK v7 system→`instructions` (WiseProvider, openai-compatible rifiutava i system message), wall-time default 120s→600s (latenza 24B ~110s/turno), harness: goal+progress proiettati in buildContext (senza, il modello riproponeva goal_spec all'infinito), goal_spec ridondante = no-op → NO_ACTION, daemon loadConfig legge apiKeys — goal reale DONE (echo hello-lens, predicati verificati) in-process e via `lens ask --goal` |
