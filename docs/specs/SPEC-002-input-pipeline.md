# SPEC-002: Input Pipeline — Hybrid Detection, State Machine & Keymap

- **ID**: SPEC-002
- **Cluster**: Core
- **Status**: Draft
- **Date**: 2026-08-08
- **Source**: reverse-engineered from code (files listed in §8)

## 1. Purpose
Lens must decide, for every submitted line, whether it is a shell command (execute
via PTY), a slash command (internal), or natural language (route to the AI). A pure
state machine (`InputEngine`) owns keystroke handling and exposes a snapshot for
React via `useSyncExternalStore`; a configurable `Keymap` maps keys to actions.

## 2. Scope
- **In scope**: `ContextParser` (hints/autocomplete + `isShellCommand` heuristic with
  LRU cache), `InputEngine` (pure reducer + subscribe/getSnapshot), `Keymap`
  (defaults + user overrides), `InputState`, `actions.ts` action types, submit dispatch
  gate in `commandHandler.handleSubmit`.
- **Out of scope**: AI routing internals (SPEC-004), slash command registry (SPEC-011/012),
  ghost-text generation source.
- **Entry points**: every keystroke in the prompt; `shouldRouteToAI(cmd)`
  (gptHandler.ts:100-104) at submit time.

## 3. Data Model
- `InputState` (engine/InputState.ts): `{ input, mode: 'shell'|'ai', ghostText, hints,
  selectedHintIndex, historyIndex, isShellBusy, pendingFix, pendingPlan }`.
- `InkKeyEvent` — normalized Ink key object.
- `ActionName` union (engine/actions.ts:26): `submit | signal | exit | navigate |
  scroll | copy-output | char-input | …`.
- User keymap overrides: `LensConfig.keybindings` (config/UserConfig.ts:13).

## 4. Flows

### 4.1 Happy path
1. Keystroke → `InputEngine.handleKeyEvent(event)` (InputEngine.ts:55) → `Keymap.resolve`
   (Keymap.ts:63-76) → action.
2. `char-input`/`backspace`/`newline` mutate `input`; `emit()` notifies subscribers
   only when state actually changed (`sameState` guard, InputEngine.ts:10-18,48-53).
3. `Enter` → `submit` action → engine returns `[{type:'submit', text}]` and clears
   input (InputEngine.ts:65-75).
4. `commandHandler.handleSubmit` (commandHandler.ts:22) runs the dispatch chain:
   pending plan y/n → pending safety y/n → slash command → `shouldRouteToAI` →
   shell execution with plugin hooks (commandHandler.ts:34-135).
5. `shouldRouteToAI`: `/gpt …` → true; other `/…` → false; else
   `!await ContextParser.isShellCommand(cmd)` (gptHandler.ts:100-104).

### 4.2 Edge cases & error handling
- `isShellCommand` (ContextParser.ts:114-153): empty → shell; `/`-prefixed → shell;
  builtin list hit → shell (cached); `./x`/`/x` → shell; otherwise `which <firstWord>`
  via `execAsync` with cache (ContextParser.ts:142-152). Network-free, but spawns a
  process per uncached first word.
- `tab-complete` cycles hints; `accept-ghost` appends ghost text (InputEngine.ts:128-137,157-180).
- Busy guard: `handleSubmit` no-ops when `activeSession.isShellBusy` (commandHandler.ts:30).
- History navigation bounded by `historyIndex` range (InputEngine.ts:103-127).

## 5. Invariants & Business rules
- InputEngine is a **pure state machine**: no side effects; all effects happen in
  handlers after actions are returned (AGENTS.md Key Design Decisions).
- `emit()` fires only on real state change (perf rule).
- Slash commands always route to the registry; NL never executes as shell.

## 6. UI / UX surface
- Hints bar: `ContextParser.getHints(input, cwd, commandHistory)` — slash commands,
  first-token history+builtins, file/folder completion (max 5, dirs first, hidden
  files skipped unless requested) (ContextParser.ts:30-111).
- Ghost text: accepted with Tab or Right arrow (Keymap.ts:13,15).

## 7. Acceptance criteria (Given/When/Then)
- **G1**: Given the input `git status`, When `isShellCommand` runs, Then it returns
  `true` from the builtin list without spawning `which` (ContextParser.ts:128-136).
- **G2**: Given an unknown first word `mycmd`, When `isShellCommand` runs twice,
  Then the second call returns from the LRU cache (ContextParser.ts:123-126).
- **G3**: Given `pendingOrchestrationPlan` set and input `y`, When Enter is submitted,
  Then the plan executes; `n` cancels; any other input is ignored
  (commandHandler.ts:42-64).
- **G4**: Given a busy shell (`isShellBusy`), When a line is submitted, Then it is
  dropped (commandHandler.ts:30).
- **G5**: Given `Ctrl+R`, When pressed, Then the engine returns `[{type:'navigate',
  view:'history'}]` (Keymap.ts:6, InputEngine.ts:95-97).

## 8. Key implementation map
| Concern | File(s) |
|---|---|
| hybrid detection + hints | `src/modules/ContextParser.ts` |
| state machine | `src/engine/InputEngine.ts` |
| key mapping | `src/engine/Keymap.ts`, `src/engine/actions.ts` |
| submit dispatch chain | `src/handlers/commandHandler.ts` |
| routing gate | `src/handlers/gptHandler.ts` (shouldRouteToAI) |
| config for keybindings | `src/config/UserConfig.ts` |

## 9. Open questions / discrepancies
- `which` spawn per uncached token (ContextParser.ts:142) — a subprocess per submit
  for novel commands; acceptable for correctness, but the LRU cache is unbounded
  (no eviction) — potential slow growth in a long session.
- `history-up` when `historyIndex` is at 0 (already oldest) silently no-ops
  (InputEngine.ts:103-105) — no wrap-around, by design.
- `delete` action is a no-op "without cursor position" (InputEngine.ts:81-83) — the
  engine has no cursor model; Delete is effectively dead until multi-cursor editing.
- `LensConfig.keybindings` maps **action→spec** (Keymap.ts:58-60) while the comment
  in UserConfig suggests spec→action; the override direction is action-first
  (verified in Keymap constructor).

## 10. Related
- SPEC-004 (AI routing), SPEC-005 (plan confirmation consumed here), SPEC-006 (safety
  confirmation consumed here), SPEC-011 (slash registry). Tests:
  `src/engine/__tests__/InputEngine.test.ts`, `Keymap.test.ts`,
  `src/modules/__tests__/ContextParser.test.ts`.
