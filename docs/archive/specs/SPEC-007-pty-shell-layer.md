# SPEC-007: PTY & Shell Layer — Lifecycle, OSC Parsing, Output Pipeline

- **ID**: SPEC-007
- **Cluster**: Core
- **Status**: Draft
- **Date**: 2026-08-08
- **Source**: reverse-engineered from code (files listed in §8)

## 1. Purpose
Lens owns a real shell subprocess per session through `@lydell/node-pty`. It injects
shell init code (zsh/bash/fish) that reports CWD (OSC 7) and exit codes (OSC 9001)
back to lens, strips ANSI/OSC noise for the TUI, and exposes `data|cwd|exitCode|exit`
events consumed by `useShellEvents`.

## 2. Scope
- **In scope**: `ShellManager` (spawn, per-shell init, write/signal/resize/stop,
  ANSI scrub, OSC 7/9001 interception, exit handling), `PromptParser` (prompt
  detection/stripping), output throttling + spill (useShellEvents, SPEC-008).
- **Out of scope**: command lifecycle & persistence (SPEC-008), multi-shell tab
  orchestration (SPEC-001).
- **Entry points**: app start (per session), `shell.write(cmd+'\r')` on every
  shell execution path.

## 3. Data Model
- `ShellManager extends EventEmitter` (ShellManager.ts:8): emits `data` (cleaned
  text), `cwd` (string), `exitCode` (number), `exit` (code).
- Public flags: `isRunning`, `isBusy` (ShellManager.ts:10-11).
- Init injection per shell:
  - zsh: temp `ZDOTDIR` `.zshrc` sourcing user's rc + `precmd_functions` OSC 9001
    + `chpwd` OSC 7 (ShellManager.ts:27-49)
  - bash: temp `--rcfile` with `PROMPT_COMMAND` (ShellManager.ts:50-68)
  - fish: `-C` init with `fish_postexec` event (ShellManager.ts:69-84).

## 4. Flows

### 4.1 Happy path
1. `shell.start(cwd)` — picks `$SHELL`/`/bin/zsh`, strips `npm_*` env vars, spawns
   PTY `xterm-color` sized to the terminal (ShellManager.ts:13-93).
2. `onData`: normalize `\r\n`→`\n`, drop `\r`; strip CSI (except `m`), OSC, DCS/SOS/
   PM/APC, G0/G1 sets (ShellManager.ts:97-107); emit `data`.
3. Before stripping, intercept OSC 7 (`\x1b]7;<cwd>\x07`) — URL-decode `file://`
   paths — emit `cwd`; OSC 9001 (`\x1b]9001;exitCode=N\x07`) — clear `isBusy`, emit
   `exitCode` (ShellManager.ts:111-137).
4. `onExit` — clear flags, emit `exit`, restore alt-screen, `process.exit(code)`
   (ShellManager.ts:140-147).

### 4.2 Edge cases & error handling
- `write()` sets `isBusy=true` only when the payload contains `\r` (ShellManager.ts:152-154).
- `stop()` kills the PTY and clears `isRunning` (ShellManager.ts:171-176).
- Windows: `powershell.exe` fallback (ShellManager.ts:15) — no init injection.
- Malformed OSC (no BEL/ST terminator): the regex accepts `\x07` or `\x1b\\`
  terminators and stops at a bare ESC (ShellManager.ts:113-115).
- `file://` decode failures fall back to a manual cleanup path
  (ShellManager.ts:119-128).

## 5. Invariants & Business rules
- Exit codes are derived from the shell's own `precmd`/`PROMPT_COMMAND`, not from
  lens-side command tracking — lens learns completion only via OSC 9001.
- All shell output is sanitized before reaching the TUI; raw bytes are only used
  for OSC interception.
- A shell exit terminates lens (process.exit) — no graceful detach.

## 6. UI / UX surface
- Prompt detection: `PromptParser.extractPrompt` — trailing `$ % # > ` or non-output
  lines; `stripPrompt`/`stripPromptFromLines` remove the final prompt line from
  captured output (PromptParser.ts:4-31).

## 7. Acceptance criteria (Given/When/Then)
- **G1**: Given a zsh shell, When it starts, Then `ZDOTDIR` points to a temp dir
  whose `.zshrc` sources the user rc and registers `_lens_precmd`
  (ShellManager.ts:27-49).
- **G2**: Given PTY data containing `\x1b]7;file:///Users/x%20y\x07`, When `onData`
  processes it, Then a `cwd` event fires with `/Users/x y` and the TUI data excludes
  the OSC (ShellManager.ts:114-133).
- **G3**: Given PTY data `... \x1b]9001;exitCode=1\x07`, When processed, Then
  `isBusy` becomes false and an `exitCode=1` event fires (ShellManager.ts:134-137).
- **G4**: Given `shell.write('ls\r')`, When called, Then `isBusy` is true until the
  matching OSC 9001 arrives (ShellManager.ts:150-157,134-137).
- **G5**: Given output ending with `prompt$ `, When `stripPrompt` runs, Then the
  prompt line is removed and the output returned without it (PromptParser.ts:14-22).

## 8. Key implementation map
| Concern | File(s) |
|---|---|
| PTY process + OSC + scrub | `src/pty/ShellManager.ts` |
| prompt parsing | `src/pty/PromptParser.ts` |
| event wiring + flush/spill | `src/hooks/useShellEvents.ts` |

## 9. Open questions / discrepancies
- Exit-code tracking depends on `precmd_functions` in the injected rc
  (ShellManager.ts:41-44): a user rc that resets `precmd_functions` or defines its
  own `precmd` can break OSC 9001 delivery (SPEC-ISSUE-012).
- `isBusy` semantics: only set when the submitted string contains `\r`
  (ShellManager.ts:152-154) — raw `write` without `\r` never marks busy; also
  `sendSignal` writes raw bytes and does not touch `isBusy`.
- Alt-screen restore on PTY exit (ShellManager.ts:144-146) races with cli.ts's own
  restore — double `\x1b[?1049l` is harmless but sloppy.
- OSC 7 for `cwd` fires on every `chpwd` — including inside multi-line output —
  lens treats the last one as authoritative (useShellEvents onCwd).

## 10. Related
- SPEC-001 (lifecycle), SPEC-008 (consumers of data/cwd/exitCode),
  SPEC-105 (target: harness tool executor wraps ShellManager).
  Tests: `src/pty/__tests__/PromptParser.test.ts`.
