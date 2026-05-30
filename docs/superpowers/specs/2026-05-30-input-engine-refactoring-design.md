# InputEngine Refactoring — Design Spec

**Date**: 2026-05-30
**Status**: Approved
**Scope**: GhostPrompt.tsx, new InputEngine, new Keymap, 3 UI sub-components

---

## Problem

GhostPrompt.tsx is a 408-line god component that handles:
- Shell/AI/slash mode classification
- Fast input path (useRef + 30ms debounce workaround for Ink re-renders)
- All key event handling (Ctrl+C, Ctrl+D, Ctrl+Z, Ctrl+R, Alt+Enter, Tab, arrows, etc.)
- Ghost text, hints, tab completion
- History navigation
- Fix suggestion display
- Multi-line input
- Clipboard copy
- Scroll shortcuts

All state lives in Zustand (30+ fields), and the fast path fights the framework by bypassing React render cycles. Keybindings are hardcoded. Adding features requires touching this single file.

## Goals

1. **Maintainability** — Split god component into focused, independently testable units
2. **Performance** — Fast input by architecture (not workaround); eliminate useRef + scheduleSync hack
3. **Extensibility** — Configurable keybindings; easy to add new input modes/actions

## Approach: InputEngine (External State Machine)

Extract all input logic into a pure TypeScript class (`InputEngine`) that knows nothing about React. React connects via `useSyncExternalStore`. Keybindings are resolved by a `Keymap` object loaded from user config.

---

## Architecture

### New Files

```
src/engine/InputEngine.ts    — Pure state machine: receives key events, produces state snapshots + actions
src/engine/Keymap.ts         — Configurable keybinding resolver (defaults + user overrides from config.yaml)
src/engine/InputState.ts     — Immutable snapshot type for the input state
src/engine/actions.ts        — InputAction union type (submit, signal, exit, navigate, copy-output)
src/hooks/useInputEngine.ts  — React hook wrapping InputEngine via useSyncExternalStore
src/ui/PromptLine.tsx        — Pure component: prompt indicator + input + ghost text
src/ui/FixBar.tsx            — Pure component: [F] Fix: suggestion bar
src/ui/HintBar.tsx           — Pure component: file/command hint row with colors
```

### Modified Files

```
src/ui/GhostPrompt.tsx        — Reduced to ~30-line orchestrator (useInput + engine.handleKeyEvent)
src/ui/App.tsx                — Creates InputEngine instance, passes engine + onAction to AppShell
src/ui/AppShell.tsx           — Passes engine prop through to GhostPrompt
src/config/UserConfig.ts      — Add keybindings field to LensConfig type
```

### Deleted Code (net reduction)

- `localInputRef`, `syncTimerRef`, `scheduleSync`, `flushSync` — all fast-path hacks
- `isFastPathRef` and the entire fast/slow path branching
- All inline key handling logic in GhostPrompt (moved to InputEngine)

---

## Section 1: InputEngine

```ts
class InputEngine {
  private state: InputState;
  private keymap: Keymap;
  private listeners: Set<() => void>;
  private contextParser: typeof ContextParser;
  private historySource: () => string[];

  constructor(config: LensConfig, historySource: () => string[]) { ... }

  // Synchronous — always fast, no React in the path
  handleKeyEvent(key: KeyEvent): InputAction[];

  // useSyncExternalStore interface
  subscribe(listener: () => void): () => void;
  getSnapshot(): InputState;
}
```

Key properties:
- **Synchronous**: `handleKeyEvent` computes new state and returns actions. Zero async in the hot path.
- **Shallow comparison**: `getSnapshot()` returns the same object reference if nothing changed — React skips re-render via `useSyncExternalStore`.
- **Side-effect free**: The engine never calls `process.exit`, never writes to Zustand, never touches PTY. It returns `InputAction[]` for the caller to execute.
- **History source as function**: The engine reads history from the store when needed, but doesn't import Zustand.

### InputState

```ts
interface InputState {
  input: string;
  mode: 'shell' | 'ai' | 'slash';
  ghostText: string;
  hints: string[];
  selectedHintIndex: number;
  historyIndex: number;
  isShellBusy: boolean;
  pendingFix: string | null;
  pendingPlan: OrchestrationItem[] | null;
}
```

### InputAction

```ts
type InputAction =
  | { type: 'submit'; text: string }
  | { type: 'signal'; signal: string }
  | { type: 'write'; text: string }
  | { type: 'navigate'; view: string }
  | { type: 'copy-output' }
  | { type: 'exit' };
```

---

## Section 2: React Hook + UI Components

### useInputEngine

```ts
function useInputEngine(engine: InputEngine) {
  const state = useSyncExternalStore(
    engine.subscribe.bind(engine),
    engine.getSnapshot.bind(engine)
  );
  return { state, engine };
}
```

This replaces the entire fast-path mechanism. Because `getSnapshot` returns the same reference when state hasn't changed, React only re-renders when input actually changes. No `useRef` + `setTimeout` hacks needed.

### GhostPrompt (refactored — ~30 lines)

```tsx
export const GhostPrompt = ({ engine, onAction }) => {
  const { state } = useInputEngine(engine);

  useInput((char, key) => {
    const actions = engine.handleKeyEvent({ char, ...key });
    actions.forEach(onAction);
  });

  return (
    <Box flexDirection="column">
      <FixBar fix={state.pendingFix} input={state.input} theme={theme} />
      <PromptLine input={state.input} mode={state.mode}
                  ghost={state.ghostText} busy={state.isShellBusy}
                  pendingPlan={state.pendingPlan} theme={theme} />
      <HintBar hints={state.hints} selected={state.selectedHintIndex} theme={theme} />
    </Box>
  );
};
```

### Pure Components

- **PromptLine**: Renders `❯`/`✦ AI` indicator, input text, ghost text. When `input.includes('\n')`, delegates to `<MultiLineInput>`.
- **FixBar**: Shows `[F] Fix: <suggestion>` when `pendingFix` is set and input is empty.
- **HintBar**: Renders hint chips with file-color styling, `+N more` when overflowing.

None of these components import from Zustand. They receive all data via props.

---

## Section 3: Configurable Keymap

### Keymap class

```ts
interface KeyBinding {
  key: string;        // e.g. "Ctrl+C", "Alt+Enter", "Tab"
  action: ActionName;
}

class Keymap {
  private bindings: Map<string, ActionName>;

  constructor(userOverrides: Record<string, string>) {
    this.bindings = new Map(DEFAULT_KEYMAP);
    for (const [action, key] of Object.entries(userOverrides)) {
      this.bindings.set(normalizeKey(key), action as ActionName);
    }
  }

  resolve(key: KeyEvent): ActionName | undefined { ... }
}
```

### Default Keymap

| Action | Default Key |
|---|---|
| `shell-interrupt` | Ctrl+C |
| `shell-exit` | Ctrl+D |
| `job-suspend` | Ctrl+Z |
| `history-search` | Ctrl+R |
| `newline` | Alt+Enter |
| `submit` | Enter |
| `backspace` | Backspace |
| `delete` | Delete |
| `tab-complete` | Tab |
| `history-up` | Up |
| `history-down` | Down |
| `accept-ghost` | Right |
| `scroll-up` | Shift+Up / PageUp |
| `scroll-down` | Shift+Down / PageDown |
| `copy-output` | Ctrl+Shift+C |
| `fix-apply` | F |

### User Override (config.yaml)

```yaml
keybindings:
  newline: "Ctrl+Enter"
  history-search: "Ctrl+S"
```

The engine delegates key resolution to Keymap. If a key is not mapped, it's treated as free character input (appended to the buffer).

---

## Section 4: Side Effects & Multi-line

### Action Handler (in App.tsx)

```ts
function handleActions(actions: InputAction[]) {
  for (const action of actions) {
    switch (action.type) {
      case 'submit':    handleSubmit(action.text); break;
      case 'signal':    handleSignal(action.signal); break;
      case 'exit':      gracefulExit(); break;
      case 'navigate':  store.setState({ view: action.view }); break;
      case 'copy-output': copyLastOutput(); break;
    }
  }
}
```

### Graceful Exit

Replace `process.exit(0)` with a proper shutdown sequence:
1. Call `useApp().exit()` from Ink to unmount React tree
2. Close PTY file descriptors
3. `process.exit(0)` only after cleanup

### Multi-line

The engine tracks `input` as a string with `\n` for newlines. `PromptLine` renders `<MultiLineInput>` when `input.includes('\n')`. `cursorCol` is derived deterministically from `state.input` — no more dead props.

---

## Section 5: What We Don't Change

- **Zustand store** — stays as-is. The engine reads from it (via getter functions) but never writes. All writes go through `InputAction` handlers.
- **ContextParser** — unchanged. The engine calls `isShellCommand()` async; the result updates the mode in the next tick.
- **AppShell** — only change is passing `engine` prop through to GhostPrompt.
- **OutputRenderer, ShellPrompt, MultiLineInput** — only props change (from engine snapshot instead of direct Zustand), internal logic unchanged.
- **UX** — zero visible change for the user.

---

## Testing Plan

- **InputEngine**: Pure unit tests (no React). Test key events → state transitions + actions.
- **Keymap**: Unit tests for resolve, user overrides, normalization.
- **Existing 38 tests**: Must continue passing unchanged.
- **New integration**: Test that `handleKeyEvent` for each default keybinding produces the correct action.

## Expected Outcome

- GhostPrompt: 408 → ~30 lines (orchestrator)
- New code: ~200 lines InputEngine + ~80 lines Keymap + ~30 lines InputState/actions + 3 small components
- Net: similar total lines, but each file has a single clear purpose
- Fast path hack eliminated — `useSyncExternalStore` + shallow comparison replaces `useRef` + `setTimeout`
- All keybindings user-configurable
- All input logic testable without rendering React