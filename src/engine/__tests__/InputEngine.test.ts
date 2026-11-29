import { describe, it, expect, beforeEach } from 'vitest';
import { InputEngine } from '../InputEngine.js';
import { syncStagedPromptInput } from '../stagedInput.js';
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

  it('moves the cursor and inserts characters in the middle of input', () => {
    engine.setInput('gti');
    engine.handleKeyEvent(ev({ leftArrow: true }));
    engine.handleKeyEvent(ev({ leftArrow: true }));
    engine.handleKeyEvent(ev({ char: 'i' }));
    expect(engine.getSnapshot().input).toBe('giti');
    expect(engine.getSnapshot().cursor).toBe(2);
  });

  it('Delete removes the character under the cursor', () => {
    engine.setInput('gti');
    engine.handleKeyEvent(ev({ ctrl: true, char: 'a' }));
    engine.handleKeyEvent(ev({ rightArrow: true }));
    engine.handleKeyEvent(ev({ delete: true }));
    expect(engine.getSnapshot().input).toBe('gi');
    expect(engine.getSnapshot().cursor).toBe(1);
  });

  it('moves over Unicode code points without splitting surrogate pairs', () => {
    engine.setInput('a😀b');
    engine.handleKeyEvent(ev({ ctrl: true, char: 'a' }));
    engine.handleKeyEvent(ev({ rightArrow: true }));
    engine.handleKeyEvent(ev({ rightArrow: true }));
    engine.handleKeyEvent(ev({ backspace: true }));
    expect(engine.getSnapshot().input).toBe('ab');
  });

  it('jumps word-by-word with Alt+Left/Right and Meta+B/F', () => {
    engine.setInput('git checkout src/ui/App.tsx');
    engine.handleKeyEvent(ev({ meta: true, leftArrow: true }));
    expect(engine.getSnapshot().cursor).toBe(24); // before 'tsx'
    engine.handleKeyEvent(ev({ meta: true, char: 'b' }));
    expect(engine.getSnapshot().cursor).toBe(20); // before 'App'
    engine.handleKeyEvent(ev({ ctrl: true, leftArrow: true }));
    expect(engine.getSnapshot().cursor).toBe(17); // before 'ui'
    engine.handleKeyEvent(ev({ meta: true, rightArrow: true }));
    expect(engine.getSnapshot().cursor).toBe(19); // after 'ui'
    engine.handleKeyEvent(ev({ meta: true, char: 'f' }));
    expect(engine.getSnapshot().cursor).toBe(23); // after 'App'
  });

  it('deletes backward by word or path segment on Ctrl+W and Meta+Backspace', () => {
    engine.setInput('cd src/engine/InputEngine.ts   ');
    engine.handleKeyEvent(ev({ ctrl: true, char: 'w' }));
    expect(engine.getSnapshot().input).toBe('cd src/engine/');
    engine.handleKeyEvent(ev({ ctrl: true, char: 'w' }));
    expect(engine.getSnapshot().input).toBe('cd src/');
    engine.handleKeyEvent(ev({ meta: true, backspace: true }));
    expect(engine.getSnapshot().input).toBe('cd ');
  });

  it('deletes forward by word on Meta+D', () => {
    engine.setInput('git status --short');
    engine.handleKeyEvent(ev({ ctrl: true, char: 'a' }));
    engine.handleKeyEvent(ev({ meta: true, char: 'd' }));
    expect(engine.getSnapshot().input).toBe(' status --short');
    expect(engine.getSnapshot().cursor).toBe(0);
  });

  it('kills backward to start of line on Ctrl+U and forward to end of line on Ctrl+K', () => {
    engine.setInput('echo first\necho second third');
    engine.handleKeyEvent(ev({ leftArrow: true }));
    engine.handleKeyEvent(ev({ leftArrow: true }));
    engine.handleKeyEvent(ev({ leftArrow: true }));
    engine.handleKeyEvent(ev({ leftArrow: true }));
    engine.handleKeyEvent(ev({ leftArrow: true })); // cursor before 'third'
    engine.handleKeyEvent(ev({ ctrl: true, char: 'k' }));
    expect(engine.getSnapshot().input).toBe('echo first\necho second ');
    engine.handleKeyEvent(ev({ ctrl: true, char: 'u' }));
    expect(engine.getSnapshot().input).toBe('echo first\n');
    expect(engine.getSnapshot().cursor).toBe(11);
  });

  it('moves vertically within a multiline command before browsing history', () => {
    engine.setInput('first line\nsecond');
    engine.handleKeyEvent(ev({ upArrow: true }));
    expect(engine.getSnapshot().cursor).toBe(6);
    engine.handleKeyEvent(ev({ downArrow: true }));
    expect(engine.getSnapshot().cursor).toBe(17);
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

  it('inserts pasted multiline text without submitting it', () => {
    engine.handleKeyEvent(ev({ char: 'echo first\necho second' }));
    expect(engine.getSnapshot().input).toBe('echo first\necho second');
    expect(engine.getSnapshot().cursor).toBe(Array.from('echo first\necho second').length);
  });

  it('Ctrl+R navigates to history', () => {
    const actions = engine.handleKeyEvent(ev({ ctrl: true, char: 'r' }));
    expect(actions).toEqual([{ type: 'navigate', view: 'history' }]);
  });

  it('Ctrl+Shift+C copies output without being treated as Ctrl+C', () => {
    expect(engine.handleKeyEvent(ev({ ctrl: true, shift: true, char: 'c' })))
      .toEqual([{ type: 'copy-output' }]);
  });

  it('emits tab actions on Ctrl+T, Alt+W, Alt+[/], and Alt+1..9', () => {
    expect(engine.handleKeyEvent(ev({ ctrl: true, char: 't' })))
      .toEqual([{ type: 'tab', action: 'new' }]);
    expect(engine.handleKeyEvent(ev({ meta: true, char: 'w' })))
      .toEqual([{ type: 'tab', action: 'close' }]);
    expect(engine.handleKeyEvent(ev({ meta: true, char: ']' })))
      .toEqual([{ type: 'tab', action: 'next' }]);
    expect(engine.handleKeyEvent(ev({ meta: true, char: '[' })))
      .toEqual([{ type: 'tab', action: 'prev' }]);
    expect(engine.handleKeyEvent(ev({ meta: true, char: '2' })))
      .toEqual([{ type: 'tab', action: 'switch', index: 2 }]);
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

  it('types uppercase F when there is no applicable fix', () => {
    engine.handleKeyEvent(ev({ char: 'F' }));
    expect(engine.getSnapshot().input).toBe('F');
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

  it('imports a command selected from history/output/suggestions into the prompt editor', () => {
    expect(syncStagedPromptInput(engine, 'history', 'git status')).toBe(false);
    expect(syncStagedPromptInput(engine, 'shell', 'git status')).toBe(true);
    expect(engine.getSnapshot()).toMatchObject({ input: 'git status', cursor: 10 });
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

    engine.setHints(['git', 'grep', 'ls']); // emulate an async refresh after completing a hint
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

  it('does not apply hints produced for a stale input prefix', () => {
    engine.setInput('ls ');
    engine.setHints(['/help'], '');
    engine.handleKeyEvent(ev({ tab: true }));
    expect(engine.getSnapshot().input).toBe('ls ');
    expect(engine.getSnapshot().selectedHintIndex).toBe(-1);
  });

  it('accepts a current hint and keeps cycling its original candidates', () => {
    engine.setInput('gi');
    engine.setHints(['git', 'gitea'], 'gi');
    engine.handleKeyEvent(ev({ tab: true }));
    expect(engine.getSnapshot().input).toBe('git');
    engine.handleKeyEvent(ev({ tab: true }));
    expect(engine.getSnapshot().input).toBe('gitea');
  });

  it('replaces the same token while cycling path completion candidates', () => {
    engine.setInput('ls ');
    engine.setHints(['bin/', 'docs/'], 'ls ');
    engine.handleKeyEvent(ev({ tab: true }));
    expect(engine.getSnapshot().input).toBe('ls bin/');
    engine.handleKeyEvent(ev({ tab: true }));
    expect(engine.getSnapshot().input).toBe('ls docs/');
    engine.handleKeyEvent(ev({ tab: true }));
    expect(engine.getSnapshot().input).toBe('ls bin/');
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
