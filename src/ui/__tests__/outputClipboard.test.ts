import { describe, expect, it, vi } from 'vitest';
import { copyRecentShellOutput, recentShellOutput } from '../outputClipboard.js';
import { Keymap } from '../../engine/Keymap.js';

function keyEvent(overrides: Record<string, unknown> = {}) {
  return {
    char: 'c', ctrl: true, shift: true, meta: false,
    return: false, escape: false, backspace: false, delete: false,
    tab: false, upArrow: false, downArrow: false, leftArrow: false,
    rightArrow: false, pageUp: false, pageDown: false,
    ...overrides,
  } as const;
}

describe('recentShellOutput', () => {
  it('copies only the newest shell output lines and excludes system messages', () => {
    const entries = [
      { type: 'shell' as const, content: 'old output' },
      ...Array.from({ length: 20 }, (_, i) => ({ type: 'shell' as const, content: `line ${i + 1}` })),
      { type: 'system' as const, content: '[Plugin] suggestion' },
    ];

    expect(recentShellOutput(entries)).toBe(Array.from({ length: 20 }, (_, i) => `line ${i + 1}`).join('\n'));
  });

  it('returns empty output when the session has no shell lines', () => {
    expect(recentShellOutput([{ type: 'system', content: 'no output' }])).toBe('');
  });

  it('passes the selected shell output to the clipboard adapter', () => {
    const copy = vi.fn(() => true);
    const history = [
      { type: 'shell' as const, content: 'output' },
      { type: 'system' as const, content: 'notice' },
    ];

    expect(copyRecentShellOutput(history, copy)).toBe(true);
    expect(copy).toHaveBeenCalledWith('output');
  });

  it('routes Ctrl+Shift+C through the clipboard adapter without touching the system clipboard', () => {
    const keymap = new Keymap({});
    const copy = vi.fn(() => true);
    const history = [
      { type: 'shell' as const, content: 'synthetic command output' },
      { type: 'system' as const, content: 'not copied' },
    ];

    expect(keymap.resolve(keyEvent())).toBe('copy-output');
    expect(copyRecentShellOutput(history, copy)).toBe(true);
    expect(copy).toHaveBeenCalledWith('synthetic command output');
  });
});
