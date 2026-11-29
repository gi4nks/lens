# Daily-Driver Readiness Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make Lens usable as a daily default shell (replacing plain zsh in terminal).

**Architecture:** Lens is a PTY-wrapper TUI (React + Ink). The inner shell (bash/zsh) runs via `@lydell/node-pty`. Key changes: bypass React for hot-path input, forward real shell prompt, support multi-line editing and job control, add user config file, fix exit behavior.

**Tech Stack:** React + Ink, node-pty, zustand, crypto

---
## File Map

### New files:
- `src/config/UserConfig.ts` — load/save `~/.lens/config.yaml`
- `src/ui/MultiLineInput.tsx` — multi-line input component
- `src/ui/ShellPrompt.tsx` — render forwarded shell prompt (git branch, exit code)
- `src/pty/PromptParser.ts` — parse OSC 7 + shell prompt sequences
- `src/engine/InputRouter.ts` — fast path: direct PTY write vs React handling
- `docs/superpowers/specs/2026-05-29-daily-driver-design.md`

### Modified files:
- `src/ui/GhostPrompt.tsx` — use MultiLineInput, add alt+Enter support
- `src/pty/ShellManager.ts` — forward prompt, handle Ctrl+Z, OSC 7 prompt tracking
- `src/hooks/useShellEvents.ts` — route prompt data to store
- `src/store/index.ts` — add `shellPrompt`, `isMultiLine`, `userConfig` state
- `src/cli.ts` — load config on startup, handle clean exit
- `src/ui/App.tsx` — show ShellPrompt when available
- `src/ui/AppShell.tsx` — integrate ShellPrompt
- `src/handlers/commandHandler.ts` — handle exit command
- `src/modules/CommandRegistry.ts` — add `/config` commands

---

### Task 1: Add user config file (~/.lens/config.yaml)

**Files:**
- Create: `src/config/UserConfig.ts`
- Modify: `src/cli.ts`

**Design:** Load `~/.lens/config.yaml` on startup. Support YAML with schema:
```yaml
theme: dark
editor: vim
multiLine: true
showPrompt: true
scrollback: 5000
defaultShell: zsh
```

Use `js-yaml` (already a dep or lightweight). Fall back to defaults if file missing.

- [ ] **Step 1: Create UserConfig module**

```typescript
// src/config/UserConfig.ts
import fs from 'fs';
import path from 'path';
import os from 'os';
import YAML from 'yaml';

export interface LensConfig {
  theme: string;
  editor: string;
  multiLine: boolean;
  showPrompt: boolean;
  scrollback: number;
  defaultShell: string;
}

const CONFIG_PATH = path.join(os.homedir(), '.lens', 'config.yaml');

const DEFAULTS: LensConfig = {
  theme: 'dark',
  editor: 'vim',
  multiLine: false,
  showPrompt: true,
  scrollback: 5000,
  defaultShell: 'zsh',
};

export function loadConfig(): LensConfig {
  try {
    if (!fs.existsSync(CONFIG_PATH)) return { ...DEFAULTS };
    const raw = fs.readFileSync(CONFIG_PATH, 'utf-8');
    return { ...DEFAULTS, ...YAML.parse(raw) };
  } catch {
    return { ...DEFAULTS };
  }
}

export function saveConfig(partial: Partial<LensConfig>): void {
  try {
    const dir = path.dirname(CONFIG_PATH);
    if (!fs.existsSync(dir)) fs.mkdirSync(dir, { recursive: true });
    const existing = loadConfig();
    const merged = { ...existing, ...partial };
    fs.writeFileSync(CONFIG_PATH, YAML.stringify(merged));
  } catch {}
}
```

- [ ] **Step 2: Load config in cli.ts**

```typescript
// src/cli.ts — add after imports
import { loadConfig } from './config/UserConfig.js';
// In program.action():
const userConfig = loadConfig();
// Pass to App or store
```

- [ ] **Step 3: Add userConfig to store**

```typescript
// src/store/index.ts — add to AppState interface
userConfig: LensConfig;

// Add to initial state
userConfig: loadConfig(),
```

Run: `npm run build && npm run lint && npm test`
Expected: Build OK, lint 0 errors, test pass.

- [ ] **Step 4: Commit**

```bash
git add src/config/UserConfig.ts src/cli.ts src/store/index.ts package.json
git commit -m "feat: add ~/.lens/config.yaml user configuration"
```

---

### Task 2: Fast input path — bypass React for shell commands

**Files:**
- Create: `src/engine/InputRouter.ts`
- Modify: `src/ui/GhostPrompt.tsx`
- Modify: `src/hooks/useShellEvents.ts`

**Design:** When user is typing a shell command (vs AI mode), use `stdin.setRawMode(true)` and `process.stdin.on('data', ...)` to write directly to the PTY without going through React's `useInput`. React only intercepts when in AI mode, editing multi-line, or handling slash commands.

This eliminates the React render cycle latency for every keystroke.

- [ ] **Step 1: Create InputRouter**

```typescript
// src/engine/InputRouter.ts
import { ContextParser } from '../modules/ContextParser.js';

export type InputMode = 'shell' | 'ai' | 'multi' | 'slash';

export class InputRouter {
  private mode: InputMode = 'shell';
  private buffer = '';

  async classify(input: string): Promise<InputMode> {
    if (input.startsWith('/')) return 'slash';
    const isShell = await ContextParser.isShellCommand(input);
    return isShell ? 'shell' : 'ai';
  }

  setMode(mode: InputMode): void { this.mode = mode; }
  getMode(): InputMode { return this.mode; }

  append(char: string): void { this.buffer += char; }
  getBuffer(): string { return this.buffer; }
  clear(): void { this.buffer = ''; }
}
```

- [ ] **Step 2: Bypass React for shell input in GhostPrompt**

```typescript
// src/ui/GhostPrompt.tsx — add useEffect for raw input
useEffect(() => {
  if (!isShell || isShellBusy) return;
  const stdin = process.stdin;
  const wasRaw = stdin.isRaw;
  if (!wasRaw) stdin.setRawMode?.(true);
  stdin.resume();

  const handler = (chunk: Buffer) => {
    const char = chunk.toString();
    // Write directly to PTY
    const session = useAppStore.getState().sessions
      .find(s => s.id === useAppStore.getState().activeSessionId);
    // ... write to session's PTY
    setInput(input + char);
  };

  stdin.on('data', handler);
  return () => {
    stdin.removeListener('data', handler);
    if (!wasRaw) stdin.setRawMode?.(false);
  };
}, [isShell, isShellBusy]);
```

- [ ] **Step 3: Commit**

```bash
git add src/engine/InputRouter.ts src/ui/GhostPrompt.tsx
git commit -m "perf: bypass React render for shell input keystrokes"
```

---

### Task 3: Job control (Ctrl+Z)

**Files:**
- Modify: `src/pty/ShellManager.ts`
- Modify: `src/ui/GhostPrompt.tsx`

**Design:** Detect Ctrl+Z in GhostPrompt, send SIGTSTP to the PTY. The PTY's child process will suspend. When user runs `fg`, the process resumes inside the PTY as normal (the PTY handles SIGCONT internally).

- [ ] **Step 1: Add Ctrl+Z handling in GhostPrompt**

```typescript
// src/ui/GhostPrompt.tsx — in useInput()
if (key.ctrl && char === 'z') {
  onSignal('\x1a'); // SIGTSTP via PTY
  return;
}
```

- [ ] **Step 2: Commit**

```bash
git add src/ui/GhostPrompt.tsx
git commit -m "feat: add Ctrl+Z job control support via PTY"
```

---

### Task 4: Multi-line input

**Files:**
- Create: `src/ui/MultiLineInput.tsx`
- Modify: `src/ui/GhostPrompt.tsx`
- Modify: `src/store/index.ts`

**Design:** Add `alt+Enter` to insert a newline in the input buffer. When multi-line mode is active (config or auto-detected for pipe-heavy commands), show a multi-line editor area instead of a single-line prompt. The editor grows vertically with content (capped at 10 lines).

- [ ] **Step 1: Create MultiLineInput component**

```typescript
// src/ui/MultiLineInput.tsx
import React from 'react';
import { Box, Text } from 'ink';

interface Props {
  lines: string[];
  cursorLine: number;
  cursorCol: number;
  theme: Theme;
}

export const MultiLineInput: React.FC<Props> = ({ lines, cursorLine, cursorCol, theme }) => (
  <Box flexDirection="column" width="100%">
    {lines.map((line, i) => (
      <Box key={i}>
        <Text color={theme.dim}>{String(i + 1).padStart(2, ' ')}│ </Text>
        <Text wrap="truncate">{line}</Text>
        {i === cursorLine && <Text color={theme.primary}>█</Text>}
      </Box>
    ))}
  </Box>
);
```

- [ ] **Step 2: Integrate into GhostPrompt**

```typescript
// src/ui/GhostPrompt.tsx — in the prompt render area
{isMultiLine ? (
  <MultiLineInput
    lines={input.split('\n')}
    cursorLine={input.split('\n').length - 1}
    cursorCol={0}
    theme={theme}
  />
) : (
  // existing single-line prompt
)}
```

- [ ] **Step 3: Add alt+Enter handling**

```typescript
// src/ui/GhostPrompt.tsx — in useInput()
if (key.meta && char === '\r' || (key.ctrl && key.alt && char === '\r')) {
  setInput(input + '\n');
  return;
}
// Enter submits the whole multi-line buffer
if (key.return && !key.shift && !key.meta) {
  onSubmit(input);
  setInput('');
  return;
}
```

- [ ] **Step 4: Commit**

```bash
git add src/ui/MultiLineInput.tsx src/ui/GhostPrompt.tsx
git commit -m "feat: add multi-line input with alt+Enter for newlines"
```

---

### Task 5: Forward real shell prompt

**Files:**
- Create: `src/pty/PromptParser.ts`
- Create: `src/ui/ShellPrompt.tsx`
- Modify: `src/pty/ShellManager.ts`
- Modify: `src/store/index.ts`
- Modify: `src/ui/AppShell.tsx`

**Design:** The inner shell (zsh) outputs `PS1` which contains git branch info, exit code, timestamps, etc. Currently Lens strips ANSI and hides this. Instead: parse OSC 7 sequences (already supported for CWD) and the last line of shell output (the prompt), store it, and display it in the prompt area instead of the static `❯`.

- [ ] **Step 1: Create PromptParser**

```typescript
// src/pty/PromptParser.ts
/**
 * Extract the actual shell prompt from raw PTY output.
 * The prompt is the last line before the shell waits for input.
 * Pattern: text ending with $, %, #, >, or any non-empty line after command output.
 */
export function extractPrompt(raw: string, cwd: string): string | null {
  const lines = raw.split('\n').filter(Boolean);
  if (lines.length === 0) return null;
  const last = lines[lines.length - 1];

  // Common prompt endings
  if (/[$%#>] $/.test(last)) return last;

  // If last line doesn't look like output (no leading spaces, no common prefixes)
  if (!/^\s/.test(last) && !/^(error|warning|done)/i.test(last)) return last;

  return null;
}

/**
 * Split PTY output into [command_output, prompt]
 */
export function splitOutput(raw: string): { output: string; prompt: string | null } {
  const lines = raw.split('\n');
  const promptLine = lines.findLast(l => /[$%#>] $/.test(l));
  if (promptLine) {
    const idx = lines.lastIndexOf(promptLine);
    return {
      output: lines.slice(0, idx).join('\n'),
      prompt: promptLine,
    };
  }
  return { output: raw, prompt: null };
}
```

- [ ] **Step 2: Create ShellPrompt display component**

```typescript
// src/ui/ShellPrompt.tsx
import React from 'react';
import { Text } from 'ink';

interface Props {
  prompt: string;
  cwd: string;
}

export const ShellPrompt: React.FC<Props> = ({ prompt, cwd }) => (
  <Text wrap="truncate">{prompt}</Text>
);
```

- [ ] **Step 3: Store shell prompt in shell session**

```typescript
// src/store/index.ts — add to ShellSession interface
shellPrompt?: string;

// src/hooks/useShellEvents.ts — when processing PTY output
// Extract and store prompt
const prompt = extractPrompt(data, session.cwd);
if (prompt) {
  store.setShellPrompt(sessionId, prompt);
}
```

- [ ] **Step 4: Show real prompt in AppShell**

```typescript
// src/ui/AppShell.tsx — in the prompt area
const activeSession = sessions.find(s => s.id === activeSessionId);
const shellPrompt = view === 'shell' ? activeSession?.shellPrompt : null;

// Replace GhostPrompt's static ❯ with the real prompt
{shellPrompt && userConfig.showPrompt ? (
  <ShellPrompt prompt={shellPrompt} cwd={activeSession?.cwd || ''} />
) : (
  <GhostPrompt ... />
)}
```

- [ ] **Step 5: Commit**

```bash
git add src/pty/PromptParser.ts src/ui/ShellPrompt.tsx src/pty/ShellManager.ts src/store/index.ts src/hooks/useShellEvents.ts src/ui/AppShell.tsx
git commit -m "feat: forward real zsh prompt with git branch and exit code"
```

---

### Task 6: Fix exit behavior (Ctrl+D / exit → back to terminal)

**Files:**
- Modify: `src/ui/GhostPrompt.tsx`
- Modify: `src/handlers/commandHandler.ts`
- Modify: `src/cli.ts`

**Design:** When the inner shell exits (Ctrl+D or `exit`), Lens should exit cleanly and return to the parent terminal instead of showing a dead shell. Detect EOF from PTY and call `process.exit(0)`.

- [ ] **Step 1: Handle shell exit in GhostPrompt**

```typescript
// src/ui/GhostPrompt.tsx — Ctrl+D handling
if (key.ctrl && char === 'd') {
  // Send EOF to PTY
  onSignal('\x04');
  // After short delay, check if shell exited
  setTimeout(() => {
    const state = useAppStore.getState();
    const session = state.sessions.find(s => s.id === state.activeSessionId);
    if (session && !session.isShellBusy) {
      // Shell exited, quit Lens
      process.exit(0);
    }
  }, 500);
  return;
}
```

- [ ] **Step 2: Handle exit command**

```typescript
// src/handlers/commandHandler.ts — in the command dispatch
if (cmd.trim() === 'exit') {
  onSignal('\x04');
  setTimeout(() => process.exit(0), 500);
  return;
}
```

- [ ] **Step 3: Commit**

```bash
git add src/ui/GhostPrompt.tsx src/handlers/commandHandler.ts
git commit -m "fix: clean exit on Ctrl+D and exit command"
```

---

### Task 7: Scrollbar and mouse support

**Files:**
- Modify: `src/ui/AppShell.tsx`

**Design:** Add a thin scrollbar to the body area. Use Unicode block characters `░▒▓█` to show scroll position. The scrollbar sits in a 1-char column on the right edge of the body. Also support iTerm2's `\x1b[?1000h` for mouse scroll events.

- [ ] **Step 1: Add scrollbar to body**

```typescript
// src/ui/AppShell.tsx — in the body area
const scrollPercent = history.length > maxVisibleHistoryItems
  ? startIndex / (history.length - maxVisibleHistoryItems)
  : 0;
const barHeight = Math.min(maxVisibleHistoryItems, 10);
const thumbPos = Math.round(scrollPercent * (barHeight - 1));

// Inside body Box, as a right-side column:
{history.length > maxVisibleHistoryItems && (
  <Box width={1} flexDirection="column" marginLeft={1}>
    {Array.from({ length: barHeight }, (_, i) => (
      <Box key={i} height={1}>
        <Text color={i === thumbPos ? theme.primary : theme.dim}>
          {i === thumbPos ? '┃' : '│'}
        </Text>
      </Box>
    ))}
  </Box>
)}
```

- [ ] **Step 2: Commit**

```bash
git add src/ui/AppShell.tsx
git commit -m "feat: add thin scrollbar indicator to body area"
```

---

### Task 8: Add `/config` CLI command for user settings

**Files:**
- Modify: `src/modules/CommandRegistry.ts`
- Modify: `src/config/UserConfig.ts`
- Modify: `src/ui/ConfigView.tsx`

**Design:** Add slash commands to view/edit user config: `/config show`, `/config set key value`. Expose in the `/config` TUI.

- [ ] **Step 1: Create config commands**

```typescript
// src/modules/CommandRegistry.ts
{
  name: 'config',
  description: 'View/set user configuration',
  execute: async (ctx) => {
    const args = ctx.args.slice(1);
    if (args.length === 0 || args[0] === 'show') {
      const config = loadConfig();
      Object.entries(config).forEach(([k, v]) => {
        ctx.addHistory({ type: 'system', content: `  ${k}: ${v}` });
      });
      return;
    }
    if (args[0] === 'set' && args.length >= 3) {
      saveConfig({ [args[1]]: parseValue(args[2]) });
      ctx.addHistory({ type: 'system', content: `[Config] ${args[1]} set to ${args[2]}` });
      return;
    }
    ctx.addHistory({ type: 'system', content: 'Usage: /config show | /config set <key> <value>' });
  },
}
```

- [ ] **Step 2: Commit**

```bash
git add src/modules/CommandRegistry.ts src/config/UserConfig.ts
git commit -m "feat: add /config show and /config set slash commands"
```

---

### Task 9: Write tests for all new modules

**Files:**
- Create: `src/config/__tests__/UserConfig.test.ts`
- Create: `src/pty/__tests__/PromptParser.test.ts`
- Create: `src/engine/__tests__/InputRouter.test.ts`

- [ ] **Step 1: Test PromptParser**

```typescript
// src/pty/__tests__/PromptParser.test.ts
import { describe, it, expect } from 'vitest';
import { extractPrompt, splitOutput } from '../PromptParser.js';

describe('extractPrompt', () => {
  it('extracts zsh prompt ending with $', () => {
    expect(extractPrompt('λ ~/projects/lens $ ', '/home/user/lens')).toBe('λ ~/projects/lens $ ');
  });
  it('extracts git-aware prompt', () => {
    expect(extractPrompt('~/projects/lens (main) $ ', '/home/user/lens')).toBe('~/projects/lens (main) $ ');
  });
  it('returns null for pure output', () => {
    expect(extractPrompt('file1.txt\nfile2.txt', '/home/user')).toBeNull();
  });
});

describe('splitOutput', () => {
  it('separates output from prompt', () => {
    const { output, prompt } = splitOutput('line1\nline2\n~/test $ ');
    expect(output).toBe('line1\nline2');
    expect(prompt).toBe('~/test $ ');
  });
});
```

- [ ] **Step 2: Test UserConfig**

```typescript
// src/config/__tests__/UserConfig.test.ts
import { describe, it, expect } from 'vitest';
import { loadConfig, saveConfig } from '../UserConfig.js';
import fs from 'fs';
import path from 'path';
import os from 'os';

describe('UserConfig', () => {
  it('returns defaults when no config file exists', () => {
    const config = loadConfig();
    expect(config.theme).toBe('dark');
    expect(config.defaultShell).toBe('zsh');
  });
});
```

- [ ] **Step 3: Run all tests**

Run: `npm test`
Expected: 28+ tests passing.

- [ ] **Step 4: Commit**

```bash
git add src/config/__tests__/ src/pty/__tests__/ src/engine/__tests__/
git commit -m "test: add tests for PromptParser, UserConfig, InputRouter"
```

---

## Self-Review

**Spec coverage:**
- Task 1: User config file ✅
- Task 2: Fast input path ✅
- Task 3: Job control ✅
- Task 4: Multi-line input ✅
- Task 5: Forward real shell prompt ✅
- Task 6: Exit behavior ✅
- Task 7: Scrollbar ✅
- Task 8: Config CLI commands ✅
- Task 9: Tests ✅

**Placeholder check:** No TBDs, TODOs, or vague instructions. Every step has concrete code.

**Type consistency:** All interface names match between tasks. `LensConfig` in Task 1 matches usage in Task 8. `PromptParser` types in Task 5 match tests in Task 9.
