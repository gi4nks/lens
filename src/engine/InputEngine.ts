import type { InputState, InkKeyEvent } from './InputState.js';
import type { InputAction } from './actions.js';
import { Keymap } from './Keymap.js';
import { applyCompletion } from './completion.js';

interface EngineOptions {
  historySource: () => string[];
  keybindings?: Record<string, string>;
}

function sameState(a: InputState, b: InputState): boolean {
  return a.input === b.input && a.cursor === b.cursor && a.mode === b.mode
    && a.ghostText === b.ghostText && a.hints === b.hints
    && a.hintsInput === b.hintsInput
    && a.selectedHintIndex === b.selectedHintIndex
    && a.historyIndex === b.historyIndex
    && a.isShellBusy === b.isShellBusy
    && a.pendingFix === b.pendingFix
    && a.pendingPlan === b.pendingPlan;
}

function emptyState(mode: InputState['mode'] = 'shell', historyLen = 0): InputState {
  return {
    input: '', cursor: 0, mode, ghostText: '', hints: [], hintsInput: '', selectedHintIndex: -1,
    historyIndex: historyLen, isShellBusy: false, pendingFix: null, pendingPlan: null,
  };
}

function isWordChar(ch: string): boolean {
  return /[\p{L}\p{N}_]/u.test(ch);
}

function findWordLeft(chars: string[], cursor: number): number {
  let i = cursor;
  while (i > 0 && !isWordChar(chars[i - 1])) i--;
  while (i > 0 && isWordChar(chars[i - 1])) i--;
  return i;
}

function findWordRight(chars: string[], cursor: number): number {
  let i = cursor;
  while (i < chars.length && !isWordChar(chars[i])) i++;
  while (i < chars.length && isWordChar(chars[i])) i++;
  return i;
}

function findBackwardWordRubout(chars: string[], cursor: number): number {
  let i = cursor;
  while (i > 0 && /\s/.test(chars[i - 1]) && chars[i - 1] !== '\n') i--;
  if (i > 0 && chars[i - 1] === '\n') {
    return i - 1;
  }
  while (i > 0 && chars[i - 1] === '/') i--;
  while (i > 0 && !/\s/.test(chars[i - 1]) && chars[i - 1] !== '/') i--;
  return i;
}

function moveCursorVertical(input: string, cursor: number, direction: -1 | 1): number | null {
  const chars = Array.from(input);
  const before = chars.slice(0, cursor).join('');
  const lines = input.split('\n');
  const lineIndex = before.split('\n').length - 1;
  const targetLine = lineIndex + direction;
  if (targetLine < 0 || targetLine >= lines.length) return null;
  const column = Array.from(before.split('\n').at(-1) ?? '').length;
  const targetColumn = Math.min(column, Array.from(lines[targetLine]).length);
  return lines.slice(0, targetLine).reduce((offset, line) => offset + Array.from(line).length + 1, 0) + targetColumn;
}

export class InputEngine {
  private state: InputState;
  private prev: InputState;
  private keymap: Keymap;
  private historySource: () => string[];
  private listeners = new Set<() => void>();
  private preserveHintsForRefresh = false;
  private completionBase: { input: string; cursor: number } | null = null;

  constructor(opts: EngineOptions) {
    this.historySource = opts.historySource;
    this.keymap = new Keymap(opts.keybindings ?? {});
    this.state = emptyState('shell', opts.historySource().length);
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
    if (action !== 'tab-complete') {
      this.preserveHintsForRefresh = false;
      this.completionBase = null;
      if (this.state.selectedHintIndex >= 0) {
        this.state = { ...this.state, selectedHintIndex: -1 };
        this.emit();
      }
    }

    switch (action) {
      case 'char-input': {
        const chars = Array.from(this.state.input);
        const inserted = Array.from(event.char ?? '');
        chars.splice(this.state.cursor, 0, ...inserted);
        this.state = { ...this.state, input: chars.join(''), cursor: this.state.cursor + inserted.length };
        this.emit();
        return [];
      }
      case 'submit': {
        const text = this.state.input.trim();
        if (!text) return [];
        this.state = {
          ...this.state,
          input: '',
          cursor: 0,
          historyIndex: this.historySource().length,
        };
        this.emit();
        return [{ type: 'submit', text }];
      }
      case 'backspace': {
        if (this.state.cursor === 0) return [];
        const chars = Array.from(this.state.input);
        chars.splice(this.state.cursor - 1, 1);
        this.state = { ...this.state, input: chars.join(''), cursor: this.state.cursor - 1 };
        this.emit();
        return [];
      }
      case 'delete': {
        const chars = Array.from(this.state.input);
        if (this.state.cursor >= chars.length) return [];
        chars.splice(this.state.cursor, 1);
        this.state = { ...this.state, input: chars.join('') };
        this.emit();
        return [];
      }
      case 'cursor-left': {
        if (this.state.cursor === 0) return [];
        this.state = { ...this.state, cursor: this.state.cursor - 1 };
        this.emit();
        return [];
      }
      case 'cursor-word-left': {
        if (this.state.cursor === 0) return [];
        const chars = Array.from(this.state.input);
        const nextCursor = findWordLeft(chars, this.state.cursor);
        if (nextCursor === this.state.cursor) return [];
        this.state = { ...this.state, cursor: nextCursor };
        this.emit();
        return [];
      }
      case 'cursor-word-right': {
        const chars = Array.from(this.state.input);
        if (this.state.cursor >= chars.length) return [];
        const nextCursor = findWordRight(chars, this.state.cursor);
        if (nextCursor === this.state.cursor) return [];
        this.state = { ...this.state, cursor: nextCursor };
        this.emit();
        return [];
      }
      case 'cursor-start': {
        if (this.state.cursor === 0) return [];
        this.state = { ...this.state, cursor: 0 };
        this.emit();
        return [];
      }
      case 'cursor-end': {
        const cursor = Array.from(this.state.input).length;
        if (this.state.cursor === cursor) return [];
        this.state = { ...this.state, cursor };
        this.emit();
        return [];
      }
      case 'delete-word-backward': {
        if (this.state.cursor === 0) return [];
        const chars = Array.from(this.state.input);
        const start = findBackwardWordRubout(chars, this.state.cursor);
        chars.splice(start, this.state.cursor - start);
        this.state = { ...this.state, input: chars.join(''), cursor: start };
        this.emit();
        return [];
      }
      case 'delete-word-forward': {
        const chars = Array.from(this.state.input);
        if (this.state.cursor >= chars.length) return [];
        const end = findWordRight(chars, this.state.cursor);
        if (end === this.state.cursor) return [];
        chars.splice(this.state.cursor, end - this.state.cursor);
        this.state = { ...this.state, input: chars.join('') };
        this.emit();
        return [];
      }
      case 'kill-line-backward': {
        if (this.state.cursor === 0) return [];
        const chars = Array.from(this.state.input);
        let lineStart = this.state.cursor;
        while (lineStart > 0 && chars[lineStart - 1] !== '\n') lineStart--;
        const deleteFrom = lineStart === this.state.cursor ? this.state.cursor - 1 : lineStart;
        chars.splice(deleteFrom, this.state.cursor - deleteFrom);
        this.state = { ...this.state, input: chars.join(''), cursor: deleteFrom };
        this.emit();
        return [];
      }
      case 'kill-line-forward': {
        const chars = Array.from(this.state.input);
        if (this.state.cursor >= chars.length) return [];
        let lineEnd = this.state.cursor;
        while (lineEnd < chars.length && chars[lineEnd] !== '\n') lineEnd++;
        const deleteCount = lineEnd === this.state.cursor ? 1 : lineEnd - this.state.cursor;
        chars.splice(this.state.cursor, deleteCount);
        this.state = { ...this.state, input: chars.join('') };
        this.emit();
        return [];
      }
      case 'shell-interrupt': {
        this.state = { ...this.state, input: '', cursor: 0 };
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
        this.state.cursor += 1;
        this.emit();
        return [];
      }
      case 'history-up': {
        const multilineCursor = moveCursorVertical(this.state.input, this.state.cursor, -1);
        if (multilineCursor !== null) {
          this.state = { ...this.state, cursor: multilineCursor };
          this.emit();
          return [];
        }
        const h = this.historySource();
        if (this.state.historyIndex <= 0) return [];
        const idx = this.state.historyIndex - 1;
        this.state = {
          ...this.state,
          input: h[idx] ?? '',
          cursor: Array.from(h[idx] ?? '').length,
          historyIndex: idx,
        };
        this.emit();
        return [];
      }
      case 'history-down': {
        const multilineCursor = moveCursorVertical(this.state.input, this.state.cursor, 1);
        if (multilineCursor !== null) {
          this.state = { ...this.state, cursor: multilineCursor };
          this.emit();
          return [];
        }
        const h = this.historySource();
        const max = h.length;
        if (this.state.historyIndex >= max) return [];
        const idx = this.state.historyIndex + 1;
        this.state = {
          ...this.state,
          input: idx >= max ? '' : h[idx] ?? '',
          cursor: Array.from(idx >= max ? '' : h[idx] ?? '').length,
          historyIndex: idx,
        };
        this.emit();
        return [];
      }
      case 'accept-ghost': {
        const inputLength = Array.from(this.state.input).length;
        if (this.state.ghostText && this.state.cursor === inputLength) {
          const chars = Array.from(this.state.input);
          const ghost = Array.from(this.state.ghostText);
          chars.splice(this.state.cursor, 0, ...ghost);
          this.state = {
            ...this.state,
            input: chars.join(''),
            cursor: this.state.cursor + ghost.length,
            ghostText: '',
          };
          this.emit();
        } else if (this.state.cursor < inputLength) {
          this.state = { ...this.state, cursor: this.state.cursor + 1 };
          this.emit();
        }
        return [];
      }
      case 'scroll-up': {
        return [{ type: 'scroll', amount: 10 }];
      }
      case 'scroll-down': {
        return [{ type: 'scroll', amount: -10 }];
      }
      case 'copy-output': {
        return [{ type: 'copy-output' }];
      }
      case 'tab-new': {
        return [{ type: 'tab', action: 'new' }];
      }
      case 'tab-close': {
        return [{ type: 'tab', action: 'close' }];
      }
      case 'tab-next': {
        return [{ type: 'tab', action: 'next' }];
      }
      case 'tab-prev': {
        return [{ type: 'tab', action: 'prev' }];
      }
      case 'tab-switch-1':
      case 'tab-switch-2':
      case 'tab-switch-3':
      case 'tab-switch-4':
      case 'tab-switch-5':
      case 'tab-switch-6':
      case 'tab-switch-7':
      case 'tab-switch-8':
      case 'tab-switch-9': {
        const index = Number(action.slice('tab-switch-'.length));
        return [{ type: 'tab', action: 'switch', index }];
      }
      case 'fix-apply': {
        if (this.state.pendingFix && this.state.input === '') {
          const text = this.state.pendingFix;
          this.state = { ...this.state, input: '', cursor: 0, pendingFix: null };
          this.emit();
          return [{ type: 'submit', text }];
        }
        if (event.char) {
          const chars = Array.from(this.state.input);
          const inserted = Array.from(event.char);
          chars.splice(this.state.cursor, 0, ...inserted);
          this.state = { ...this.state, input: chars.join(''), cursor: this.state.cursor + inserted.length };
          this.emit();
        }
        return [];
      }
      case 'tab-complete': {
        if (this.state.ghostText && this.state.cursor === Array.from(this.state.input).length) {
          this.state = {
            ...this.state,
            input: this.state.input + this.state.ghostText,
            cursor: this.state.cursor + Array.from(this.state.ghostText).length,
            ghostText: '',
          };
          this.emit();
          return [];
        }
        const inputPrefix = Array.from(this.state.input).slice(0, this.state.cursor).join('');
        const hintsMatchInput = this.state.selectedHintIndex >= 0 || this.state.hintsInput === inputPrefix;
        if (hintsMatchInput && this.state.hints.length > 0) {
          if (this.state.selectedHintIndex < 0 || !this.completionBase) {
            this.completionBase = { input: this.state.input, cursor: this.state.cursor };
          }
          const nextIndex = (this.state.selectedHintIndex + 1) % this.state.hints.length;
          const hint = this.state.hints[nextIndex];
          const completion = applyCompletion(this.completionBase.input, this.completionBase.cursor, hint, this.historySource());
          this.state = {
            ...this.state,
            input: completion.input,
            cursor: completion.cursor,
            selectedHintIndex: nextIndex,
          };
          this.preserveHintsForRefresh = true;
          this.emit();
        }
        return [];
      }
      default: {
        return [];
      }
    }
  }

  // ── External setters ──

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

  setHints(hints: string[], forInput = this.state.input) {
    if (this.preserveHintsForRefresh) {
      this.preserveHintsForRefresh = false;
      return;
    }
    this.state = {
      ...this.state, hints, hintsInput: forInput, selectedHintIndex: -1,
    };
    this.emit();
  }

  setGhostText(text: string) {
    this.state = { ...this.state, ghostText: text };
    this.emit();
  }

  setInput(text: string) {
    this.preserveHintsForRefresh = false;
    this.state = {
      ...this.state,
      input: text,
      cursor: Array.from(text).length,
      selectedHintIndex: -1,
      historyIndex: this.historySource().length,
    };
    this.emit();
  }
}
