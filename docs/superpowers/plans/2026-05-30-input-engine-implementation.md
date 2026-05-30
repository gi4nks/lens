# InputEngine Refactoring — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Refactor GhostPrompt (408-line god component) into InputEngine (pure state machine) + Keymap + 3 pure UI components, eliminating the fast-path hack.

**Architecture:** A pure TypeScript `InputEngine` class processes key events synchronously, produces immutable `InputState` snapshots + `InputAction[]` for side effects. React connects via `useSyncExternalStore`. Keymap resolves key events to named actions. GhostPrompt becomes a ~30-line orchestrator.

**Tech Stack:** React/Ink, Zustand (unchanged), TypeScript, Vitest

**Design doc:** `docs/superpowers/specs/2026-05-30-input-engine-refactoring-design.md`

---

## File Map

```
Create:
  src/engine/InputState.ts         — InputState + InkKeyEvent types
  src/engine/actions.ts            — InputAction union + ActionName type
  src/engine/Keymap.ts             — Keymap class with defaults + user overrides
  src/engine/InputEngine.ts        — Pure state machine
  src/hooks/useInputEngine.ts      — React hook via useSyncExternalStore
  src/ui/PromptLine.tsx            — Pure: prompt indicator + input + ghost
  src/ui/FixBar.tsx                — Pure: [F] Fix: suggestion
  src/ui/HintBar.tsx               — Pure: hint chips with colors
  src/engine/__tests__/Keymap.test.ts
  src/engine/__tests__/InputEngine.test.ts

Modify:
  src/config/UserConfig.ts         — Add keybindings field to LensConfig
  src/ui/MultiLineInput.tsx        — Use cursorCol properly (remove _ prefix)
  src/ui/GhostPrompt.tsx           — Reduce to orchestrator
  src/ui/AppShell.tsx              — Pass engine + onAction
  src/ui/App.tsx                   — Create engine, wire ContextParser, handle actions

Test changes: All 38 existing tests must pass unchanged.
```

---

### Task 1: Types (InputState, InputAction, InkKeyEvent)

**Files:**
- Create: `src/engine/InputState.ts`
- Create: `src/engine/actions.ts`

- [ ] **Step 1: Create InputState.ts**

```ts
// src/engine/InputState.ts
export type InputMode = 'shell' | 'ai' | 'slash';

export interface InkKeyEvent {
  char: string | undefined;
  ctrl: boolean;
  meta: boolean;
  shift: boolean;
  return: boolean;
  escape: boolean;
  backspace: boolean;
  delete: boolean;
  tab: boolean;
  upArrow: boolean;
  downArrow: boolean;
  leftArrow: boolean;
  rightArrow: boolean;
  pageUp: boolean;
  pageDown: boolean;
}

export interface InputState {
  input: string;
  mode: InputMode;
  ghostText: string;
  hints: string[];
  selectedHintIndex: number;
  historyIndex: number;
  isShellBusy: boolean;
  pendingFix: string | null;
  pendingPlan: Array<{ cmd: string; explanation: string }> | null;
}
```

- [ ] **Step 2: Create actions.ts**

```ts
// src/engine/actions.ts
export type InputAction =
  | { type: 'submit'; text: string }
  | { type: 'signal'; signal: string }
  | { type: 'exit' }
  | { type: 'navigate'; view: string }
  | { type: 'copy-output' }
  | { type: 'scroll'; amount: number };

export type ActionName =
  | 'shell-interrupt'
  | 'shell-exit'
  | 'job-suspend'
  | 'history-search'
  | 'newline'
  | 'submit'
  | 'backspace'
  | 'delete'
  | 'tab-complete'
  | 'history-up'
  | 'history-down'
  | 'accept-ghost'
  | 'scroll-up'
  | 'scroll-down'
  | 'copy-output'
  | 'fix-apply'
  | 'char-input';
```

- [ ] **Step 3: Commit**

```bash
git add -f src/engine/InputState.ts src/engine/actions.ts
git commit -m "feat: add InputState, InputAction, and InkKeyEvent types"
```

---

### Task 2: Keymap class

**Files:**
- Create: `src/engine/Keymap.ts`
- Create: `src/engine/__tests__/Keymap.test.ts`

- [ ] **Step 1: Write the failing test**

```ts
// src/engine/__tests__/Keymap.test.ts
import { describe, it, expect } from 'vitest';
import { Keymap } from '../Keymap.js';
import type { InkKeyEvent } from '../InputState.js';

function ev(partial: Partial<InkKeyEvent> & { char?: string }): InkKeyEvent {
  return {
    char: undefined, ctrl: false, meta: false, shift: false,
    return: false, escape: false, backspace: false, delete: false,
    tab: false, upArrow: false, downArrow: false, leftArrow: false,
    rightArrow: false, pageUp: false, pageDown: false,
    ...partial,
  };
}

describe('Keymap', () => {
  it('resolves Ctrl+C to shell-interrupt', () => {
    const km = new Keymap({});
    expect(km.resolve(ev({ ctrl: true, char: 'c' }))).toBe('shell-interrupt');
  });

  it('resolves Ctrl+D to shell-exit', () => {
    const km = new Keymap({});
    expect(km.resolve(ev({ ctrl: true, char: 'd' }))).toBe('shell-exit');
  });

  it('resolves Enter to submit', () => {
    const km = new Keymap({});
    expect(km.resolve(ev({ return: true }))).toBe('submit');
  });

  it('resolves Tab to tab-complete', () => {
    const km = new Keymap({});
    expect(km.resolve(ev({ tab: true }))).toBe('tab-complete');
  });

  it('resolves raw character to char-input', () => {
    const km = new Keymap({});
    expect(km.resolve(ev({ char: 'g' }))).toBe('char-input');
  });

  it('returns undefined for unmapped keys', () => {
    const km = new Keymap({});
    expect(km.resolve(ev({ escape: true }))).toBeUndefined();
  });

  it('allows user override of newline to Ctrl+Enter', () => {
    const km = new Keymap({ newline: 'Ctrl+Enter' });
    expect(km.resolve(ev({ ctrl: true, return: true }))).toBe('newline');
  });
});
```

- [ ] **Step 2: Run test to verify it fails**

Run: `npx vitest run src/engine/__tests__/Keymap.test.ts`
Expected: FAIL — "Cannot find module '../Keymap.js'"

- [ ] **Step 3: Write Keymap implementation**

```ts
// src/engine/Keymap.ts
import type { InkKeyEvent } from './InputState.js';
import type { ActionName } from './actions.js';

const DEFAULT_BINDINGS: [string, ActionName][] = [
  ['Ctrl+C', 'shell-interrupt'],
  ['Ctrl+D', 'shell-exit'],
  ['Ctrl+Z', 'job-suspend'],
  ['Ctrl+R', 'history-search'],
  ['Alt+Enter', 'newline'],
  ['Enter', 'submit'],
  ['Backspace', 'backspace'],
  ['Delete', 'delete'],
  ['Tab', 'tab-complete'],
  ['Up', 'history-up'],
  ['Down', 'history-down'],
  ['Right', 'accept-ghost'],
  ['Shift+Up', 'scroll-up'],
  ['Shift+Down', 'scroll-down'],
  ['PageUp', 'scroll-up'],
  ['PageDown', 'scroll-down'],
  ['Ctrl+Shift+C', 'copy-output'],
  ['F', 'fix-apply'],
];

function eventToSpec(e: InkKeyEvent): string {
  const p: string[] = [];
  if (e.ctrl) p.push('Ctrl');
  if (e.meta) p.push('Meta');
  if (e.shift) p.push('Shift');
  if (e.return) p.push('Enter');
  else if (e.backspace) p.push('Backspace');
  else if (e.delete) p.push('Delete');
  else if (e.tab) p.push('Tab');
  else if (e.upArrow) p.push('Up');
  else if (e.downArrow) p.push('Down');
  else if (e.leftArrow) p.push('Left');
  else if (e.rightArrow) p.push('Right');
  else if (e.pageUp) p.push('PageUp');
  else if (e.pageDown) p.push('PageDown');
  else if (e.escape) p.push('Escape');
  else if (e.char) p.push(e.char.toUpperCase());
  else return '';
  return p.join('+');
}

export class Keymap {
  private bindings = new Map<string, ActionName>();

  constructor(userOverrides: Record<string, string>) {
    for (const [spec, action] of DEFAULT_BINDINGS) {
      this.bindings.set(spec, action);
    }
    for (const [action, spec] of Object.entries(userOverrides)) {
      this.bindings.set(spec, action as ActionName);
    }
  }

  resolve(event: InkKeyEvent): ActionName | undefined {
    const spec = eventToSpec(event);
    if (!spec) return undefined;
    const direct = this.bindings.get(spec);
    if (direct) return direct;
    if (event.char && spec === event.char.toUpperCase()) return 'char-input';
    return undefined;
  }
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `npx vitest run src/engine/__tests__/Keymap.test.ts`
Expected: PASS (7 tests)

- [ ] **Step 5: Commit**

```bash
git add -f src/engine/Keymap.ts src/engine/__tests__/Keymap.test.ts
git commit -m "feat: add Keymap with configurable keybindings"
```

---

### Task 3: InputEngine class

**Files:**
- Create: `src/engine/InputEngine.ts`
- Create: `src/engine/__tests__/InputEngine.test.ts`

- [ ] **Step 1: Write the failing test**

```ts
// src/engine/__tests__/InputEngine.test.ts
import { describe, it, expect, beforeEach } from 'vitest';
import { InputEngine } from '../InputEngine.js';
import type { InkKeyEvent } from '../InputState.js';

function ev(p: Partial<InkKeyEvent> & { char?: string }): InkKeyEvent {
  return {
    char: undefined, ctrl: false, meta: false, shift: false,
    return: false, escape: false, backspace: false, delete: false,
    tab: false, upArrow: false, downArrow: false, leftArrow: false,
    rightArrow: false, pageUp: false, pageDown: false,
    ...p,
  };
}

describe('InputEngine', () => {
  let engine: InputEngine;

  beforeEach(() => {
    engine = new InputEngine({ historySource: () => [] });
  });

  it('starts with empty input and shell mode', () => {
    const s = engine.getSnapshot();
    expect(s.input).toBe('');
    expect(s.mode).toBe('shell');
  });

  it('appends chars on char-input', () => {
    engine.handleKeyEvent(ev({ char: 'g' }));
    engine.handleKeyEvent(ev({ char: 'i' }));
    engine.handleKeyEvent(ev({ char: 't' }));
    expect(engine.getSnapshot().input).toBe('git');
  });

  it('backspace removes last char', () => {
    engine.handleKeyEvent(ev({ char: 'a' }));
    engine.handleKeyEvent(ev({ char: 'b' }));
    engine.handleKeyEvent(ev({ backspace: true }));
    expect(engine.getSnapshot().input).toBe('a');
  });

  it('submits on Enter and clears input', () => {
    engine.handleKeyEvent(ev({ char: 'l' }));
    engine.handleKeyEvent(ev({ char: 's' }));
    const actions = engine.handleKeyEvent(ev({ return: true }));
    expect(actions).toEqual([{ type: 'submit', text: 'ls' }]);
    expect(engine.getSnapshot().input).toBe('');
  });

  it('does not submit empty input', () => {
    const actions = engine.handleKeyEvent(ev({ return: true }));
    expect(actions).toEqual([]);
  });

  it('Ctrl+C produces signal and clears input', () => {
    engine.handleKeyEvent(ev({ char: 'x' }));
    const actions = engine.handleKeyEvent(ev({ ctrl: true, char: 'c' }));
    expect(actions).toEqual([{ type: 'signal', signal: '\x03' }]);
    expect(engine.getSnapshot().input).toBe('');
  });

  it('Ctrl+Z produces job-suspend signal', () => {
    const actions = engine.handleKeyEvent(ev({ ctrl: true, char: 'z' }));
    expect(actions).toEqual([{ type: 'signal', signal: '\x1a' }]);
  });

  it('Ctrl+D produces exit', () => {
    const actions = engine.handleKeyEvent(ev({ ctrl: true, char: 'd' }));
    expect(actions).toEqual([{ type: 'exit' }]);
  });

  it('Alt+Enter adds newline', () => {
    engine.handleKeyEvent(ev({ meta: true, return: true }));
    expect(engine.getSnapshot().input).toBe('\n');
  });

  it('Ctrl+R navigates to history', () => {
    const actions = engine.handleKeyEvent(ev({ ctrl: true, char: 'r' }));
    expect(actions).toEqual([{ type: 'navigate', view: 'history' }]);
  });

  it('cycles history on up/down', () => {
    engine = new InputEngine({ historySource: () => ['ls -la', 'git status'] });
    engine.handleKeyEvent(ev({ upArrow: true }));
    expect(engine.getSnapshot().input).toBe('git status');
    engine.handleKeyEvent(ev({ upArrow: true }));
    expect(engine.getSnapshot().input).toBe('ls -la');
    engine.handleKeyEvent(ev({ downArrow: true }));
    expect(engine.getSnapshot().input).toBe('git status');
  });

  it('returns to empty at end of history', () => {
    engine = new InputEngine({ historySource: () => ['ls'] });
    engine.handleKeyEvent(ev({ upArrow: true }));
    expect(engine.getSnapshot().input).toBe('ls');
    engine.handleKeyEvent(ev({ downArrow: true }));
    expect(engine.getSnapshot().input).toBe('');
  });

  it('F applies pending fix and submits', () => {
    engine.setPendingFix('git commit -m "fix"');
    engine.handleKeyEvent(ev({ char: 'f' }));
    // F key with no shift is 'f' char-input — should not trigger fix
    expect(engine.getSnapshot().pendingFix).toBe('git commit -m "fix"');
  });

  it('F key (shift+F) applies fix', () => {
    engine.setPendingFix('git commit -m "fix"');
    const actions = engine.handleKeyEvent(ev({ char: 'F' }));
    expect(actions).toEqual([{ type: 'submit', text: 'git commit -m "fix"' }]);
    expect(engine.getSnapshot().pendingFix).toBeNull();
  });

  it('notifies subscribers on state change', () => {
    let calls = 0;
    const unsub = engine.subscribe(() => { calls++; });
    engine.handleKeyEvent(ev({ char: 'x' }));
    expect(calls).toBe(1);
    unsub();
    engine.handleKeyEvent(ev({ char: 'y' }));
    expect(calls).toBe(1);
  });

  it('returns same snapshot ref when nothing changed', () => {
    const s1 = engine.getSnapshot();
    const s2 = engine.getSnapshot();
    expect(s1).toBe(s2);
  });

  it('setMode triggers notification', () => {
    let calls = 0;
    engine.subscribe(() => { calls++; });
    engine.setMode('ai');
    expect(engine.getSnapshot().mode).toBe('ai');
    expect(calls).toBe(1);
  });
});
```

- [ ] **Step 2: Run test to verify it fails**

Run: `npx vitest run src/engine/__tests__/InputEngine.test.ts`
Expected: FAIL — "Cannot find module '../InputEngine.js'"

- [ ] **Step 3: Write InputEngine implementation**

```ts
// src/engine/InputEngine.ts
import type { InputState, InkKeyEvent } from './InputState.js';
import type { InputAction } from './actions.js';
import { Keymap } from './Keymap.js';

interface EngineOptions {
  historySource: () => string[];
  keybindings?: Record<string, string>;
}

function sameState(a: InputState, b: InputState): boolean {
  return a.input === b.input && a.mode === b.mode
    && a.ghostText === b.ghostText && a.hints === b.hints
    && a.selectedHintIndex === b.selectedHintIndex
    && a.historyIndex === b.historyIndex
    && a.isShellBusy === b.isShellBusy
    && a.pendingFix === b.pendingFix
    && a.pendingPlan === b.pendingPlan;
}

function emptyState(mode: InputState['mode'] = 'shell'): InputState {
  return {
    input: '', mode, ghostText: '', hints: [], selectedHintIndex: -1,
    historyIndex: 0, isShellBusy: false, pendingFix: null, pendingPlan: null,
  };
}

export class InputEngine {
  private state: InputState;
  private prev: InputState;
  private keymap: Keymap;
  private historySource: () => string[];
  private listeners = new Set<() => void>();

  constructor(opts: EngineOptions) {
    this.historySource = opts.historySource;
    this.keymap = new Keymap(opts.keybindings ?? {});
    this.state = emptyState();
    this.prev = this.state;
  }

  subscribe(l: () => void): () => void {
    this.listeners.add(l);
    return () => { this.listeners.delete(l); };
  }

  getSnapshot(): InputState { return this.state; }

  private emit() {
    if (!sameState(this.state, this.prev)) {
      this.prev = this.state;
      for (const l of this.listeners) l();
    }
  }

  handleKeyEvent(event: InkKeyEvent): InputAction[] {
    const action = this.keymap.resolve(event);
    if (!action) return [];

    switch (action) {
      case 'char-input': {
        this.state = { ...this.state, input: this.state.input + (event.char ?? '') };
        this.emit();
        return [];
      }
      case 'submit': {
        const text = this.state.input.trim();
        if (!text) return [];
        this.state = { ...this.state, input: '' };
        this.emit();
        return [{ type: 'submit', text }];
      }
      case 'backspace':
      case 'delete': {
        this.state = { ...this.state, input: this.state.input.slice(0, -1) };
        this.emit();
        return [];
      }
      case 'shell-interrupt': {
        this.state = { ...this.state, input: '' };
        this.emit();
        return [{ type: 'signal', signal: '\x03' }];
      }
      case 'shell-exit': {
        return [{ type: 'exit' }];
      }
      case 'job-suspend': {
        return [{ type: 'signal', signal: '\x1a' }];
      }
      case 'history-search': {
        return [{ type: 'navigate', view: 'history' }];
      }
      case 'newline': {
        this.state = { ...this.state, input: this.state.input + '\n' };
        this.emit();
        return [];
      }
      case 'history-up': {
        const h = this.historySource();
        const idx = Math.max(0, this.state.historyIndex - 1);
        this.state = { ...this.state, input: h[idx] ?? '', historyIndex: idx };
        this.emit();
        return [];
      }
      case 'history-down': {
        const h = this.historySource();
        const max = h.length;
        const idx = Math.min(max, this.state.historyIndex + 1);
        this.state = { ...this.state, input: h[idx] ?? '', historyIndex: idx };
        this.emit();
        return [];
      }
      case 'accept-ghost': {
        if (this.state.ghostText) {
          this.state = {
            ...this.state,
            input: this.state.input + this.state.ghostText,
            ghostText: '',
          };
          this.emit();
        }
        return [];
      }
      case 'scroll-up': return [{ type: 'scroll', amount: 10 }];
      case 'scroll-down': return [{ type: 'scroll', amount: -10 }];
      case 'copy-output': return [{ type: 'copy-output' }];
      case 'fix-apply': {
        if (this.state.pendingFix && this.state.input === '') {
          const text = this.state.pendingFix;
          this.state = { ...this.state, input: '', pendingFix: null };
          this.emit();
          return [{ type: 'submit', text }];
        }
        return [];
      }
      case 'tab-complete': return [];
      default: return [];
    }
  }

  // ── External setters (called by App.tsx when ContextParser resolves) ──

  setMode(mode: InputState['mode']) {
    this.state = { ...this.state, mode };
    this.emit();
  }

  setShellBusy(busy: boolean) {
    this.state = { ...this.state, isShellBusy: busy };
    this.emit();
  }

  setPendingFix(fix: string | null) {
    this.state = { ...this.state, pendingFix: fix };
    this.emit();
  }

  setPendingPlan(plan: InputState['pendingPlan']) {
    this.state = { ...this.state, pendingPlan: plan };
    this.emit();
  }

  setHints(hints: string[]) {
    this.state = { ...this.state, hints, selectedHintIndex: -1 };
    this.emit();
  }

  setGhostText(text: string) {
    this.state = { ...this.state, ghostText: text };
    this.emit();
  }

  setInput(text: string) {
    this.state = { ...this.state, input: text, historyIndex: this.historySource().length };
    this.emit();
  }
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `npx vitest run src/engine/__tests__/InputEngine.test.ts`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add -f src/engine/InputEngine.ts src/engine/__tests__/InputEngine.test.ts
git commit -m "feat: add InputEngine pure state machine"
```

---

### Task 4: useInputEngine hook

**Files:**
- Create: `src/hooks/useInputEngine.ts`

- [ ] **Step 1: Write the hook**

```ts
// src/hooks/useInputEngine.ts
import { useSyncExternalStore } from 'react';
import type { InputEngine } from '../engine/InputEngine.js';
import type { InputAction } from '../engine/actions.js';

export function useInputEngine(engine: InputEngine): {
  state: ReturnType<InputEngine['getSnapshot']>;
  actions: (acts: InputAction[]) => void;
} {
  const state = useSyncExternalStore(
    (cb) => engine.subscribe(cb),
    () => engine.getSnapshot(),
    () => engine.getSnapshot(),
  );

  return { state, actions: (acts: InputAction[]) => {} };
}
```

Wait — the actions handler shouldn't be in the hook. Let me reconsider.

The hook should just return the state. The actions should be handled at the App/AppShell level. GhostPrompt receives the engine and an `onAction` callback.

Let me simplify:

```ts
// src/hooks/useInputEngine.ts
import { useSyncExternalStore } from 'react';
import type { InputEngine } from '../engine/InputEngine.js';

export function useInputEngine(engine: InputEngine) {
  const state = useSyncExternalStore(
    (cb) => engine.subscribe(cb),
    () => engine.getSnapshot(),
    () => engine.getSnapshot(),
  );
  return state;
}
```

This is cleaner. The hook just subscribes and returns the latest state snapshot. GhostPrompt passes it down to sub-components.

- [ ] **Step 2: Commit**

```bash
git add -f src/hooks/useInputEngine.ts
git commit -m "feat: add useInputEngine hook using useSyncExternalStore"
```

---

### Task 5: Pure UI components (FixBar, HintBar, PromptLine)

**Files:**
- Create: `src/ui/FixBar.tsx`
- Create: `src/ui/HintBar.tsx`
- Create: `src/ui/PromptLine.tsx`

- [ ] **Step 1: Create FixBar**

```tsx
// src/ui/FixBar.tsx
import React from 'react';
import { Box, Text } from 'ink';
import type { Theme } from './themes.js';

export const FixBar = ({ fix, input, theme }: {
  fix: string | null;
  input: string;
  theme: Theme;
}) => {
  if (!fix || input !== '') return null;
  return (
    <Box width="100%" height={1} paddingLeft={1}>
      <Text>
        <Text color={theme.primary} bold>[F] Fix: </Text>
        <Text color={theme.dim} italic>{fix}</Text>
      </Text>
    </Box>
  );
};
```

- [ ] **Step 2: Create HintBar**

```tsx
// src/ui/HintBar.tsx
import React from 'react';
import { Box, Text } from 'ink';
import { getFileColor } from './fileColors.js';
import type { Theme } from './themes.js';

export const HintBar = ({ hints, selected, theme }: {
  hints: string[];
  selected: number;
  theme: Theme;
}) => {
  const visibleHints: string[] = [];
  let w = 3;
  const termWidth = process.stdout.columns || 80;
  for (let i = 0; i < hints.length; i++) {
    const hw = hints[i].length + 2;
    if (w + hw > termWidth - 1) break;
    visibleHints.push(hints[i]);
    w += hw;
  }
  const truncated = hints.length > visibleHints.length;

  return (
    <Box width="100%" height={1} paddingLeft={1}>
      <Text>
        {visibleHints.map((hint, i) => {
          const active = selected >= 0 && i === selected;
          const isDir = hint.endsWith('/');
          const color = getFileColor(hint, theme);
          return (
            <Text key={i} color={active ? theme.bg : color}
              bold={active || isDir}
              backgroundColor={active ? theme.primary : undefined}>
              {hint}{' '}
            </Text>
          );
        })}
      </Text>
      {truncated && (
        <Text color={theme.dim}>{'  '}+{hints.length - visibleHints.length} more</Text>
      )}
    </Box>
  );
};
```

- [ ] **Step 3: Create PromptLine**

```tsx
// src/ui/PromptLine.tsx
import React from 'react';
import { Box, Text } from 'ink';
import { MultiLineInput } from './MultiLineInput.js';
import type { InputMode } from '../engine/InputState.js';
import type { Theme } from './themes.js';

export const PromptLine = ({ input, mode, ghost, busy, pendingPlan, theme }: {
  input: string;
  mode: InputMode;
  ghost: string;
  busy: boolean;
  pendingPlan: Array<{ cmd: string; explanation: string }> | null;
  theme: Theme;
}) => {
  const lines = input.split('\n');
  const cursorLine = lines.length - 1;
  const cursorCol = lines[cursorLine]?.length ?? 0;

  if (input.includes('\n')) {
    return (
      <Box width="100%" paddingLeft={1}>
        <MultiLineInput lines={lines} cursorLine={cursorLine} cursorCol={cursorCol} theme={theme} />
      </Box>
    );
  }

  return (
    <Box width="100%" height={1} paddingLeft={1}>
      <Text>
        <Text color={mode === 'shell' ? theme.secondary : theme.primary} bold>
          {busy ? '⏳ ' : `${mode === 'shell' ? '❯' : '✦'} `}
        </Text>
        {mode !== 'shell' && (
          <Text backgroundColor={theme.primary} color={theme.bg}> AI </Text>
        )}
        <Text>{busy ? '' : ` ${input}`}</Text>
        <Text color={theme.dim}>
          {busy
            ? ' Shell is busy... (Ctrl+C to abort)'
            : (pendingPlan ? ' Execute plan? (y/n)' : ` ${ghost}`)
          }
        </Text>
      </Text>
    </Box>
  );
};
```

- [ ] **Step 4: Commit**

```bash
git add -f src/ui/FixBar.tsx src/ui/HintBar.tsx src/ui/PromptLine.tsx
git commit -m "feat: add pure UI components FixBar, HintBar, PromptLine"
```

---

### Task 6: Refactor GhostPrompt to orchestrator

**Files:**
- Modify: `src/ui/GhostPrompt.tsx`

- [ ] **Step 1: Rewrite GhostPrompt**

```tsx
// src/ui/GhostPrompt.tsx
import React from 'react';
import { Box, useInput } from 'ink';
import { useInputEngine } from '../hooks/useInputEngine.js';
import { FixBar } from './FixBar.js';
import { PromptLine } from './PromptLine.js';
import { HintBar } from './HintBar.js';
import { THEMES } from './themes.js';
import { useAppStore } from '../store/index.js';
import type { InputEngine } from '../engine/InputEngine.js';
import type { InputAction } from '../engine/actions.js';

export const GhostPrompt = ({ engine, onAction }: {
  engine: InputEngine;
  onAction: (actions: InputAction[]) => void;
}) => {
  const state = useInputEngine(engine);
  const currentThemeName = useAppStore((s) => s.theme);
  const theme = THEMES[currentThemeName] || THEMES.dark;

  useInput((char, key) => {
    const actions = engine.handleKeyEvent({ char, ...key });
    if (actions.length > 0) onAction(actions);
  });

  return (
    <Box flexDirection="column" width="100%"
      height={state.input.includes('\n') ? state.input.split('\n').length + 2 : 3}>
      <FixBar fix={state.pendingFix} input={state.input} theme={theme} />
      <PromptLine input={state.input} mode={state.mode}
        ghost={state.ghostText} busy={state.isShellBusy}
        pendingPlan={state.pendingPlan} theme={theme} />
      <HintBar hints={state.hints} selected={state.selectedHintIndex} theme={theme} />
    </Box>
  );
};
```

- [ ] **Step 2: Commit**

```bash
git add src/ui/GhostPrompt.tsx
git commit -m "refactor: reduce GhostPrompt to thin orchestrator around InputEngine"
```

---

### Task 7: Wire InputEngine into App + AppShell

**Files:**
- Modify: `src/ui/App.tsx`
- Modify: `src/ui/AppShell.tsx`

- [ ] **Step 1: Update App.tsx**

```tsx
// src/ui/App.tsx
import React, { useEffect, useState, useRef } from 'react';
import { useAppStore } from '../store/index.js';
import { useShellEvents } from '../hooks/useShellEvents.js';
import { handleSubmit as cmdHandler, handleSignal as sigHandler, type CommandHandlerDeps } from '../handlers/commandHandler.js';
import { AppShell } from './AppShell.js';
import { THEMES } from './themes.js';
import { loadSessionState } from '../recovery/SessionRecovery.js';
import { InputEngine } from '../engine/InputEngine.js';
import { loadConfig } from '../config/UserConfig.js';
import type { InputAction } from '../engine/actions.js';

export const App = ({ benchmark: _benchmark }: { benchmark?: boolean } = {}) => {
  const [termHeight, setTermHeight] = useState(process.stdout.rows || 24);

  const activeSessionId = useAppStore((s) => s.activeSessionId);
  const sessions = useAppStore((s) => s.sessions);
  const activeSession = sessions.find(s => s.id === activeSessionId) || sessions[0];
  const view = useAppStore((s) => s.view);
  const scrollOffset = useAppStore((s) => s.scrollOffset);
  const currentThemeName = useAppStore((s) => s.theme);
  const theme = THEMES[currentThemeName] || THEMES.dark;

  const { shellsRef, lastShellCmdRef } = useShellEvents(termHeight, setTermHeight);
  const commandDeps: CommandHandlerDeps = { shellsRef, lastShellCmdRef };

  const handleSubmit = async (cmd: string) => cmdHandler(cmd, commandDeps);
  const handleSignal = (signal: string) => sigHandler(signal, shellsRef, activeSessionId);

  // ── InputEngine ──
  const userConfig = loadConfig();
  const engineRef = useRef<InputEngine | null>(null);
  if (!engineRef.current) {
    engineRef.current = new InputEngine({
      historySource: () => useAppStore.getState().commandHistory,
      keybindings: userConfig.keybindings,
    });
  }
  const engine = engineRef.current;

  const handleInputAction = (actions: InputAction[]) => {
    for (const act of actions) {
      switch (act.type) {
        case 'submit':
          useAppStore.getState().addCommandHistory(act.text);
          useAppStore.getState().resetScroll();
          handleSubmit(act.text);
          break;
        case 'signal':
          handleSignal(act.signal);
          break;
        case 'exit':
          process.exit(0);
          break;
        case 'navigate':
          useAppStore.setState({ view: act.view as any });
          break;
        case 'copy-output': {
          const state = useAppStore.getState();
          const session = state.sessions.find(s => s.id === state.activeSessionId);
          if (session) {
            const text = session.history.filter(h => h.type === 'shell').slice(-20)
              .map(h => h.content).join('\n');
            if (text.trim()) {
              import('../modules/clipboard.js').then(({ copyToClipboard }) => {
                if (copyToClipboard(text)) {
                  useAppStore.getState().addHistory({
                    type: 'system', content: '[Clipboard] Copied last output',
                  });
                }
              });
            }
          }
          break;
        }
        case 'scroll':
          if (act.amount > 0) useAppStore.getState().scrollUp(act.amount);
          else useAppStore.getState().scrollDown(Math.abs(act.amount));
          break;
      }
    }
  };

  // ── Sync ContextParser mode when input changes ──
  useEffect(() => {
    const state = engine.getSnapshot();
    if (state.input) {
      import('../modules/ContextParser.js').then(({ ContextParser }) => {
        ContextParser.isShellCommand(state.input).then((isShell) => {
          engine.setMode(isShell ? 'shell' : 'ai');
        });
      });
    } else {
      engine.setMode('shell');
    }
  }, [engine.getSnapshot().input]);

  // ── Sync shell busy state ──
  useEffect(() => {
    const unsub = useAppStore.subscribe(
      (s) => s.sessions.find(se => se.id === s.activeSessionId)?.isShellBusy,
      (busy) => engine.setShellBusy(busy ?? false),
    );
    return unsub;
  }, [engine]);

  // ── Restore sessions from disk ──
  useEffect(() => {
    const savedState = loadSessionState();
    if (!savedState) return;
    const store = useAppStore.getState();
    const existingIds = new Set(store.sessions.map(s => s.id));
    const idMapping: Record<string, string> = {};
    const oneHour = 3600_000;
    const isStale = Date.now() - savedState.timestamp > oneHour;
    for (const saved of savedState.sessions) {
      if (existingIds.has(saved.id)) {
        idMapping[saved.id] = saved.id;
        const curSessions = useAppStore.getState().sessions;
        useAppStore.setState({
          sessions: curSessions.map(s => s.id === saved.id
            ? { ...s, history: isStale ? [] : (saved.history || []) } : s),
        });
        continue;
      }
      const newId = store.addSession(saved.cwd);
      idMapping[saved.id] = newId;
      const curSessions = useAppStore.getState().sessions;
      useAppStore.setState({
        sessions: curSessions.map(s => s.id === newId
          ? { ...s, name: saved.name, history: isStale ? [] : (saved.history || []) } : s),
      });
    }
    const restoredActiveId = idMapping[savedState.activeSessionId];
    if (restoredActiveId) store.setActiveSession(restoredActiveId);
    const totalHistory = savedState.sessions.reduce((n, s) => n + (s.history?.length || 0), 0);
    store.addHistory({
      type: 'system',
      content: isStale
        ? `[Session] Ripristinate ${savedState.sessions.length} sessioni (history >1h non disponibile)`
        : `[Session] Ripristinate ${savedState.sessions.length} sessioni, ${totalHistory} comandi in cronologia.`,
    });
  }, []);

  return (
    <AppShell
      theme={theme}
      termHeight={termHeight}
      sessions={sessions}
      activeSessionId={activeSessionId}
      view={view}
      history={activeSession.history}
      scrollOffset={scrollOffset}
      engine={engine}
      onInputAction={handleInputAction}
    />
  );
};
```

- [ ] **Step 2: Update AppShell.tsx interface**

Replace `handleSubmit`, `handleSignal`, `handleWrite` props with `engine` + `onInputAction`:

```tsx
// src/ui/AppShell.tsx — changes only
// Delete old props: handleSubmit, handleSignal, handleWrite
// Add: engine: InputEngine; onInputAction: (actions: InputAction[]) => void
// 
// In JSX, replace:
//   <GhostPrompt onSubmit={handleSubmit} onSignal={handleSignal} onWrite={handleWrite} />
// with:
//   <GhostPrompt engine={engine} onAction={onInputAction} />
```

The full file:

```tsx
// src/ui/AppShell.tsx
import React from 'react';
import { Box, Text } from 'ink';
import { Header } from './Header.js';
import { Footer } from './Footer.js';
import { GhostPrompt } from './GhostPrompt.js';
import { ShellPrompt } from './ShellPrompt.js';
import { ConfigView } from './ConfigView.js';
import { HistoryView } from './HistoryView.js';
import { SuggestionsView } from './SuggestionsView.js';
import { OutputView } from './OutputView.js';
import { TasksView } from './TasksView.js';
import { TaskOutputView } from './TaskOutputView.js';
import { AliasView } from './AliasView.js';
import { OutputRenderer, groupHistoryForRender } from './OutputRenderer.js';
import { useAppStore } from '../store/index.js';
import type { HistoryEntry, ShellSession } from '../store/index.js';
import type { Theme } from './themes.js';
import type { InputEngine } from '../engine/InputEngine.js';
import type { InputAction } from '../engine/actions.js';

function formatTime(ts: number): string {
  const d = new Date(ts);
  return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}:${String(d.getSeconds()).padStart(2, '0')}`;
}

interface AppShellProps {
  theme: Theme;
  termHeight: number;
  sessions: ShellSession[];
  activeSessionId: string;
  view: string;
  history: HistoryEntry[];
  scrollOffset: number;
  engine: InputEngine;
  onInputAction: (actions: InputAction[]) => void;
}

export const AppShell = ({
  theme, termHeight, sessions, activeSessionId, view,
  history, scrollOffset, engine, onInputAction,
}: AppShellProps) => {
  const userConfig = useAppStore((s) => s.userConfig);
  const activeSession = sessions.find(s => s.id === activeSessionId);
  const shellPrompt = activeSession?.shellPrompt;
  const maxVisibleHistoryItems = Math.max(10, termHeight - 12);
  const startIndex = Math.max(0, history.length - maxVisibleHistoryItems - scrollOffset);
  const visibleHistory = history.slice(startIndex, startIndex + maxVisibleHistoryItems);
  const itemsAbove = startIndex;
  const itemsBelow = history.length - startIndex - visibleHistory.length;
  const scrollPercent = history.length > maxVisibleHistoryItems
    ? startIndex / (history.length - maxVisibleHistoryItems) : 0;
  const barHeight = Math.min(maxVisibleHistoryItems, 8);
  const thumbPos = Math.round(scrollPercent * (barHeight - 1));

  return (
    <Box flexDirection="column" height={termHeight} width="100%">
      <Box backgroundColor={theme.bg} paddingX={1} paddingY={1}>
        <Header />
      </Box>
      <Box flexGrow={1} flexDirection="row" overflowY="hidden">
        <Box flexGrow={1} flexDirection="column" paddingX={1}>
          {view === 'config' ? <ConfigView /> :
           view === 'history' ? <HistoryView /> :
           view === 'suggestions' ? <SuggestionsView /> :
           view === 'output' ? <OutputView /> :
           view === 'tasks' ? <TasksView /> :
           view === 'task-output' ? <TaskOutputView /> :
           view === 'aliases' ? <AliasView /> : (
            <>
              {itemsAbove > 0 && (
                <Box><Text color={theme.dim}>↑ {itemsAbove} more</Text></Box>
              )}
              {groupHistoryForRender(visibleHistory).map((group, index) => (
                <Box key={index} width="100%" marginBottom={index < visibleHistory.length - 1 ? 1 : 0}>
                  <Box flexDirection="column" width="100%">
                    {group.timestamp && (
                      <Text color={theme.dim}>{formatTime(group.timestamp)}</Text>
                    )}
                    {group.type === 'shell' ? (
                      <OutputRenderer group={group} theme={theme} />
                    ) : (
                      <Text wrap="wrap" color={group.type === 'ai' ? theme.info : theme.warning}>
                        {group.lines[0]}
                      </Text>
                    )}
                  </Box>
                </Box>
              ))}
              {itemsBelow > 0 && (
                <Box><Text color={theme.dim}>↓ {itemsBelow} more</Text></Box>
              )}
            </>
          )}
        </Box>
        {history.length > maxVisibleHistoryItems && (
          <Box width={1} flexDirection="column" justifyContent="space-between">
            {Array.from({ length: barHeight }, (_, i) => (
              <Box key={i} height={1}>
                <Text color={i === thumbPos ? theme.primary : theme.dim}>
                  {i === thumbPos ? '┃' : '│'}
                </Text>
              </Box>
            ))}
          </Box>
        )}
      </Box>
      {view !== 'history' && view !== 'suggestions' && view !== 'output' && view !== 'tasks' && view !== 'task-output' && view !== 'aliases' && (
        <Box backgroundColor={theme.bg} width="100%" flexDirection="column">
          {view === 'config' ? (
            <Box paddingY={1} paddingX={1} width="100%">
              <Text dimColor>   Configuration Mode Active...</Text>
            </Box>
          ) : (
            <>
              {userConfig?.showPrompt && shellPrompt ? (
                <Box paddingLeft={1}>
                  <ShellPrompt prompt={shellPrompt} />
                </Box>
              ) : null}
              <GhostPrompt engine={engine} onAction={onInputAction} />
            </>
          )}
        </Box>
      )}
      <Box backgroundColor={theme.bg} paddingX={1}>
        <Footer position={scrollOffset > 0 ? `${scrollOffset}/${history.length}` : undefined} />
      </Box>
    </Box>
  );
};
```

- [ ] **Step 3: Commit**

```bash
git add src/ui/App.tsx src/ui/AppShell.tsx
git commit -m "refactor: wire InputEngine into App and AppShell, replace handleSubmit/handleSignal/handleWrite props"
```

---

### Task 8: Update UserConfig with keybindings

**Files:**
- Modify: `src/config/UserConfig.ts`

- [ ] **Step 1: Add keybindings to LensConfig**

```ts
// src/config/UserConfig.ts — changes only
export interface LensConfig {
  theme: string;
  editor: string;
  multiLine: boolean;
  showPrompt: boolean;
  scrollback: number;
  defaultShell: string;
  keybindings: Record<string, string>;
}

const DEFAULTS: Readonly<LensConfig> = {
  theme: 'dark',
  editor: 'vim',
  multiLine: false,
  showPrompt: true,
  scrollback: 5000,
  defaultShell: 'zsh',
  keybindings: {},
};

function validateConfig(raw: Record<string, unknown>): Partial<LensConfig> {
  const valid: Partial<LensConfig> = {};
  if (typeof raw.theme === 'string') valid.theme = raw.theme;
  if (typeof raw.editor === 'string') valid.editor = raw.editor;
  if (typeof raw.multiLine === 'boolean') valid.multiLine = raw.multiLine;
  if (typeof raw.showPrompt === 'boolean') valid.showPrompt = raw.showPrompt;
  if (typeof raw.scrollback === 'number') valid.scrollback = raw.scrollback;
  if (typeof raw.defaultShell === 'string') valid.defaultShell = raw.defaultShell;
  if (raw.keybindings && typeof raw.keybindings === 'object') {
    valid.keybindings = raw.keybindings as Record<string, string>;
  }
  return valid;
}
```

- [ ] **Step 2: Commit**

```bash
git add src/config/UserConfig.ts
git commit -m "feat: add keybindings field to LensConfig"
```

---

### Task 9: Fix MultiLineInput cursorCol

**Files:**
- Modify: `src/ui/MultiLineInput.tsx`

- [ ] **Step 1: Remove `_` prefix from cursorCol parameter**

In MultiLineInput.tsx, change `_cursorCol` to `cursorCol`. The prop is used because PromptLine now passes it properly.

```tsx
// Old:
export const MultiLineInput: React.FC<Props> = ({ lines, cursorLine, _cursorCol, theme }) => (
// New:
export const MultiLineInput: React.FC<Props> = ({ lines, cursorLine, cursorCol, theme }) => (
```

- [ ] **Step 2: Commit**

```bash
git add src/ui/MultiLineInput.tsx
git commit -m "fix: use cursorCol prop properly in MultiLineInput"
```

---

### Task 10: Final verification

- [ ] **Step 1: Delete old InputRouter (replaced by InputEngine)**

The old `src/engine/InputRouter.ts` is obsolete — InputEngine handles routing via the keymap. Delete it.

```bash
rm src/engine/InputRouter.ts src/engine/__tests__/InputRouter.test.ts
```

- [ ] **Step 2: Build**

Run: `npm run build`
Expected: Build success

- [ ] **Step 3: Lint**

Run: `npm run lint`
Expected: 0 errors, 0 warnings

- [ ] **Step 4: Run all tests**

Run: `npm test`
Expected: All tests pass (36+ tests — we added ~20 new tests, deleted 1 old test file)

- [ ] **Step 5: Commit final cleanup**

```bash
git rm src/engine/InputRouter.ts src/engine/__tests__/InputRouter.test.ts
git commit -m "chore: remove obsolete InputRouter (replaced by InputEngine)"
```
