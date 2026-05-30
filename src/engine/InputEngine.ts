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

function emptyState(mode: InputState['mode'] = 'shell', historyLen = 0): InputState {
  return {
    input: '', mode, ghostText: '', hints: [], selectedHintIndex: -1,
    historyIndex: historyLen, isShellBusy: false, pendingFix: null, pendingPlan: null,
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

    switch (action) {
      case 'char-input': {
        this.state = { ...this.state, input: this.state.input + (event.char ?? '') };
        this.emit();
        return [];
      }
      case 'submit': {
        const text = this.state.input.trim();
        if (!text) return [];
        this.state = {
          ...this.state,
          input: '',
          historyIndex: this.historySource().length,
        };
        this.emit();
        return [{ type: 'submit', text }];
      }
      case 'backspace': {
        this.state = { ...this.state, input: this.state.input.slice(0, -1) };
        this.emit();
        return [];
      }
      case 'delete': {
        return []; // no-op without cursor position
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
        if (this.state.historyIndex <= 0) return [];
        const idx = this.state.historyIndex - 1;
        this.state = {
          ...this.state,
          input: h[idx] ?? '',
          historyIndex: idx,
        };
        this.emit();
        return [];
      }
      case 'history-down': {
        const h = this.historySource();
        const max = h.length;
        if (this.state.historyIndex >= max) return [];
        const idx = this.state.historyIndex + 1;
        this.state = {
          ...this.state,
          input: idx >= max ? '' : h[idx] ?? '',
          historyIndex: idx,
        };
        this.emit();
        return [];
      }
      case 'history-down': {
        const h = this.historySource();
        const max = h.length;
        const idx = this.state.historyIndex >= max - 1
          ? max
          : this.state.historyIndex + 1;
        this.state = {
          ...this.state,
          input: idx >= max ? '' : h[idx] ?? '',
          historyIndex: idx,
        };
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
      case 'scroll-up': {
        return [{ type: 'scroll', amount: 10 }];
      }
      case 'scroll-down': {
        return [{ type: 'scroll', amount: -10 }];
      }
      case 'copy-output': {
        return [{ type: 'copy-output' }];
      }
      case 'fix-apply': {
        if (this.state.pendingFix && this.state.input === '') {
          const text = this.state.pendingFix;
          this.state = { ...this.state, input: '', pendingFix: null };
          this.emit();
          return [{ type: 'submit', text }];
        }
        return [];
      }
      case 'tab-complete': {
        if (this.state.ghostText) {
          this.state = {
            ...this.state,
            input: this.state.input + this.state.ghostText,
            ghostText: '',
          };
          this.emit();
          return [];
        }
        if (this.state.hints.length > 0) {
          const nextIndex = (this.state.selectedHintIndex + 1) % this.state.hints.length;
          const hint = this.state.hints[nextIndex];
          const tokens = this.state.input.split(' ');
          tokens[tokens.length - 1] = hint;
          this.state = {
            ...this.state,
            input: tokens.join(' '),
            selectedHintIndex: nextIndex,
          };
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

  setHints(hints: string[]) {
    this.state = {
      ...this.state, hints, selectedHintIndex: -1,
    };
    this.emit();
  }

  setGhostText(text: string) {
    this.state = { ...this.state, ghostText: text };
    this.emit();
  }

  setInput(text: string) {
    this.state = {
      ...this.state,
      input: text,
      historyIndex: this.historySource().length,
    };
    this.emit();
  }
}
