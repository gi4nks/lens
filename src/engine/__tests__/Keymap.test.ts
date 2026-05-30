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

  it('uppercase F triggers fix-apply', () => {
    const km = new Keymap({});
    expect(km.resolve(ev({ char: 'F' }))).toBe('fix-apply');
  });

  it('lowercase f does NOT trigger fix-apply', () => {
    const km = new Keymap({});
    expect(km.resolve(ev({ char: 'f' }))).toBe('char-input');
  });
});
