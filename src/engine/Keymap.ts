import type { InkKeyEvent } from './InputState.js';
import type { ActionName } from './actions.js';

const DEFAULT_BINDINGS: [string, ActionName][] = [
  ['Ctrl+C', 'shell-interrupt'],
  ['Ctrl+D', 'shell-exit'],
  ['Ctrl+Z', 'job-suspend'],
  ['Ctrl+R', 'history-search'],
  ['Meta+Enter', 'newline'],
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
  if (!e.char && e.shift) p.push('Shift');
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
    for (const action of Object.keys(userOverrides)) {
      for (const [spec, a] of this.bindings) {
        if (a === action) this.bindings.delete(spec);
      }
    }
    for (const [action, spec] of Object.entries(userOverrides)) {
      this.bindings.set(spec, action as ActionName);
    }
  }

  resolve(event: InkKeyEvent): ActionName | undefined {
    const spec = eventToSpec(event);
    if (!spec) return undefined;
    const direct = this.bindings.get(spec);
    if (direct) {
      if (event.char && spec.length === 1 && spec === spec.toUpperCase()
          && event.char !== spec) {
        return 'char-input';
      }
      return direct;
    }
    if (event.char && spec === event.char.toUpperCase()) return 'char-input';
    return undefined;
  }
}
