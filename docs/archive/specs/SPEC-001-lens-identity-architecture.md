# SPEC-001: Lens Shell — Identity & Runtime Architecture

- **ID**: SPEC-001
- **Cluster**: Core
- **Status**: Draft
- **Date**: 2026-08-08
- **Source**: reverse-engineered from code (files listed in §8)

## 1. Purpose
Lens is an AI-powered terminal assistant and shell **wrapper**: a React+Ink TUI that
wraps the user's real shell (zsh default) through a PTY, provides a hybrid
shell/NL input pipeline, and augments it with AI providers, safety checks, memory,
plugins, background tasks and a daemon for out-of-TUI queries.

## 2. Scope
- **In scope**: CLI entry (`bin: ./dist/cli.js`), TUI bootstrap (Ink render, alt-screen
  lifecycle, ErrorBoundary, `--benchmark`), session model (multi-session tabs), store
  architecture (4 Zustand slices), daemon + `ask` subcommands, exit semantics.
- **Out of scope**: shell features themselves (lens wraps zsh, does not reimplement it),
  tmux integration, VS Code extension, cloud sync, multi-user.
- **Entry points**: `lens` (TUI), `lens daemon [--stop]`, `lens ask <query>`, `lens --benchmark`, `exit` in the TUI prompt.

## 3. Data Model
- `ShellSession` (store): `{ id, name, cwd, shellPrompt, history: HistoryEntry[] }`
  (store/types.ts, slices/sessionSlice.ts).
- `AppState = SessionSlice & ConfigSlice & UISlice & HistorySlice` (store/index.ts:9).
- Persisted side files: `~/.lens/session.json` (session restore, SPEC-010),
  `~/.lens_history.jsonl` (HistoryManager, SPEC-010), `~/.lens/history.db` (LensDB, SPEC-010),
  `~/.lens.json` (daemon provider config, SPEC-012), `~/.lens/config.yaml` (UserConfig, SPEC-002),
  `~/.lens/plugins/` (SPEC-011).

## 4. Flows

### 4.1 Happy path
1. `lens` → `cli.ts` renders `<ErrorBoundary><App/></ErrorBoundary>` with Ink
   (cli.ts:73-88); alt-screen `\x1b[?1049h` entered before render (cli.ts:69).
2. `App` bootstraps: `registerBuiltinCommands()`, alias list, TaskManager wiring,
   built-in plugin registration, deferred history bootstrap (useShellEvents.ts:41-73).
3. One `ShellManager` per session is spawned (zsh via `$SHELL`); sessions are created
   in the store; the active shell's events are wired (useShellEvents.ts:89-104).
4. On clean exit (`exit` command → `\x04` → `process.exit(0)` after 500ms,
   commandHandler.ts:35-39) or Ctrl+D (`shell-exit` action, Keymap.ts:6),
   alt-screen is restored `\x1b[?1049l` (cli.ts:91-94) and `clearSessionState()` runs.
5. On crash, `checkCrashRecovery()` restores the previous session on next start
   (SPEC-010).

### 4.2 Edge cases & error handling
- `exit` in the prompt writes EOF to the PTY and force-exits after 500ms
  (commandHandler.ts:35-39) — does not go through the normal restore path if the
  shell exits first (ShellManager `onExit` restores alt-screen and exits,
  ShellManager.ts:140-147).
- PTY exit: `onExit` restores alt-screen and `process.exit(exitCode)` — lens process
  lifetime is coupled to the shell process (ShellManager.ts:145-146).
- Unknown CLI subcommand: commander `allowUnknownOption()` (cli.ts:63) — unknown
  flags are ignored.
- Render errors: caught by `ErrorBoundary` (cli.ts:74).

## 5. Invariants & Business rules
- Lens wraps the real shell via PTY; the shell process is authoritative for
  execution, lens only writes commands and reads output.
- Process lifetime is coupled to the shell: shell exit ⇒ lens exit
  (ShellManager.ts:145-146).
- Cold start is optimized: history I/O is deferred (`setTimeout(..., 0)`,
  useShellEvents.ts:66-72); `--benchmark` measures import/render/total ms
  (cli.ts:77-85).

## 6. UI / UX surface
- Ink 7 render tree: `App` → `AppShell` (Header/Body/Footer/GhostPrompt) per AGENTS.md;
  `ErrorBoundary` wraps everything.
- Multi-session tabs (`/tab new|switch|close` per AGENTS.md route map).

## 7. Acceptance criteria (Given/When/Then)
- **G1**: Given a fresh terminal, When `lens` is launched, Then the alt-screen is
  entered, the TUI renders, a zsh PTY is spawned and the welcome message is shown
  once (`.welcome_shown` guard, useShellEvents.ts:47-57).
- **G2**: Given a running TUI, When the user types `exit` and presses Enter, Then
  `\x04` is written to the PTY and the process exits (commandHandler.ts:35-39).
- **G3**: Given `lens --benchmark`, When the app renders, Then a JSON line
  `{importMs, renderMs, totalMs}` is written to stderr and the process exits
  (cli.ts:77-85).
- **G4**: Given a previously crashed session (stale PID, fresh timestamp), When
  `checkCrashRecovery()` runs, Then the saved sessions are restored and the crash
  banner is shown (SPEC-010 flow).

## 8. Key implementation map
| Concern | File(s) |
|---|---|
| CLI entry / commander / bench | `src/cli.ts` |
| TUI root + error boundary | `src/ui/App.tsx`, `src/ui/ErrorBoundary.tsx` |
| store composition | `src/store/index.ts`, `src/store/slices/*.ts` |
| shell lifecycle per session | `src/hooks/useShellEvents.ts` (89-104) |
| submit dispatch | `src/handlers/commandHandler.ts` |
| PTY process | `src/pty/ShellManager.ts` |

## 9. Open questions / discrepancies
- `--benchmark` writes JSON to stderr while Ink renders to stderr too (cli.ts:76) —
  output interleaves; the benchmark JSON is consumed by external tooling only.
- `exit` path (commandHandler.ts:35-39) bypasses `clearSessionState()`; the next
  launch sees the stale state via `checkCrashRecovery()` and may show a spurious
  "crash recovered" dialog (PID check mitigates: fresh PID + <30s is treated as
  running, SessionRecovery.ts:88-94).
- Commander version string says `1.0.0` while package.json is `2.0.0` (cli.ts:17).

## 10. Related
- SPEC-002 (input pipeline), SPEC-007 (PTY layer), SPEC-010 (persistence/recovery),
  SPEC-012 (daemon subcommands). Tests: none dedicated; covered by E2E manual runs.
