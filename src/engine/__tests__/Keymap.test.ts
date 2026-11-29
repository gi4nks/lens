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

  it('maps terminal editing keys to cursor movement', () => {
    const km = new Keymap({});
    expect(km.resolve(ev({ leftArrow: true }))).toBe('cursor-left');
    expect(km.resolve(ev({ meta: true, leftArrow: true }))).toBe('cursor-word-left');
    expect(km.resolve(ev({ ctrl: true, leftArrow: true }))).toBe('cursor-word-left');
    expect(km.resolve(ev({ meta: true, char: 'b' }))).toBe('cursor-word-left');
    expect(km.resolve(ev({ meta: true, rightArrow: true }))).toBe('cursor-word-right');
    expect(km.resolve(ev({ ctrl: true, rightArrow: true }))).toBe('cursor-word-right');
    expect(km.resolve(ev({ meta: true, char: 'f' }))).toBe('cursor-word-right');
    expect(km.resolve(ev({ ctrl: true, char: 'a' }))).toBe('cursor-start');
    expect(km.resolve(ev({ ctrl: true, char: 'e' }))).toBe('cursor-end');
  });

  it('maps readline word and line deletion shortcuts', () => {
    const km = new Keymap({});
    expect(km.resolve(ev({ ctrl: true, char: 'w' }))).toBe('delete-word-backward');
    expect(km.resolve(ev({ meta: true, backspace: true }))).toBe('delete-word-backward');
    expect(km.resolve(ev({ meta: true, char: 'd' }))).toBe('delete-word-forward');
    expect(km.resolve(ev({ ctrl: true, char: 'u' }))).toBe('kill-line-backward');
    expect(km.resolve(ev({ ctrl: true, char: 'k' }))).toBe('kill-line-forward');
  });

  it('maps tab management keyboard shortcuts', () => {
    const km = new Keymap({});
    expect(km.resolve(ev({ ctrl: true, char: 't' }))).toBe('tab-new');
    expect(km.resolve(ev({ meta: true, char: 'w' }))).toBe('tab-close');
    expect(km.resolve(ev({ meta: true, char: ']' }))).toBe('tab-next');
    expect(km.resolve(ev({ meta: true, char: '[' }))).toBe('tab-prev');
    expect(km.resolve(ev({ meta: true, char: '1' }))).toBe('tab-switch-1');
    expect(km.resolve(ev({ meta: true, char: '3' }))).toBe('tab-switch-3');
  });

  it('keeps Shift in Ctrl+Shift character shortcuts', () => {
    const km = new Keymap({});
    expect(km.resolve(ev({ ctrl: true, shift: true, char: 'c' }))).toBe('copy-output');
    expect(km.resolve(ev({ ctrl: true, char: 'c' }))).toBe('shell-interrupt');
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
