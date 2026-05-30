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

  it('F key (uppercase) applies fix', () => {
    engine.setPendingFix('git commit -m "fix"');
    const actions = engine.handleKeyEvent(ev({ char: 'F' }));
    expect(actions).toEqual([{ type: 'submit', text: 'git commit -m "fix"' }]);
    expect(engine.getSnapshot().pendingFix).toBeNull();
  });

  it('does not apply fix when input is non-empty', () => {
    engine.setPendingFix('git commit -m "fix"');
    engine.handleKeyEvent(ev({ char: 'x' }));
    expect(engine.getSnapshot().pendingFix).toBe('git commit -m "fix"');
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

  it('setHints updates hints and resets selection', () => {
    engine.setHints(['foo', 'bar']);
    expect(engine.getSnapshot().hints).toEqual(['foo', 'bar']);
    expect(engine.getSnapshot().selectedHintIndex).toBe(-1);
  });

  it('setShellBusy updates state', () => {
    engine.setShellBusy(true);
    expect(engine.getSnapshot().isShellBusy).toBe(true);
  });

  it('tab cycles through hints', () => {
    engine.setHints(['git', 'grep', 'ls']);
    const actions = engine.handleKeyEvent(ev({ tab: true }));
    expect(actions).toEqual([]);
    expect(engine.getSnapshot().selectedHintIndex).toBe(0);
    expect(engine.getSnapshot().input).toBe('git');

    engine.handleKeyEvent(ev({ tab: true }));
    expect(engine.getSnapshot().selectedHintIndex).toBe(1);
    expect(engine.getSnapshot().input).toBe('grep');

    engine.handleKeyEvent(ev({ tab: true }));
    expect(engine.getSnapshot().selectedHintIndex).toBe(2);
    expect(engine.getSnapshot().input).toBe('ls');

    engine.handleKeyEvent(ev({ tab: true }));
    expect(engine.getSnapshot().selectedHintIndex).toBe(0);
    expect(engine.getSnapshot().input).toBe('git');
  });

  it('tab with text replaces last token', () => {
    engine.handleKeyEvent(ev({ char: 'c' }));
    engine.handleKeyEvent(ev({ char: 'd' }));
    engine.handleKeyEvent(ev({ char: ' ' }));
    engine.setHints(['src/', 'dist/']);
    engine.handleKeyEvent(ev({ tab: true }));
    expect(engine.getSnapshot().input).toBe('cd src/');
  });

  it('tab accepts ghost text when no hints', () => {
    engine.setHints([]);
    engine.setGhostText(' -la');
    engine.handleKeyEvent(ev({ tab: true }));
    expect(engine.getSnapshot().input).toBe(' -la');
    expect(engine.getSnapshot().ghostText).toBe('');
  });

  it('right arrow accepts ghost text', () => {
    engine.setGhostText('world');
    engine.handleKeyEvent(ev({ rightArrow: true }));
    expect(engine.getSnapshot().input).toBe('world');
    expect(engine.getSnapshot().ghostText).toBe('');
  });
});
