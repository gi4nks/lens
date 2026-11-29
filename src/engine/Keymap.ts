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
  ['Left', 'cursor-left'],
  ['Meta+Left', 'cursor-word-left'],
  ['Ctrl+Left', 'cursor-word-left'],
  ['Meta+B', 'cursor-word-left'],
  ['Meta+Right', 'cursor-word-right'],
  ['Ctrl+Right', 'cursor-word-right'],
  ['Meta+F', 'cursor-word-right'],
  ['Ctrl+A', 'cursor-start'],
  ['Ctrl+E', 'cursor-end'],
  ['Ctrl+W', 'delete-word-backward'],
  ['Meta+Backspace', 'delete-word-backward'],
  ['Meta+D', 'delete-word-forward'],
  ['Ctrl+U', 'kill-line-backward'],
  ['Ctrl+K', 'kill-line-forward'],
  ['Ctrl+T', 'tab-new'],
  ['Meta+W', 'tab-close'],
  ['Meta+]', 'tab-next'],
  ['Meta+[', 'tab-prev'],
  ['Meta+1', 'tab-switch-1'],
  ['Meta+2', 'tab-switch-2'],
  ['Meta+3', 'tab-switch-3'],
  ['Meta+4', 'tab-switch-4'],
  ['Meta+5', 'tab-switch-5'],
  ['Meta+6', 'tab-switch-6'],
  ['Meta+7', 'tab-switch-7'],
  ['Meta+8', 'tab-switch-8'],
  ['Meta+9', 'tab-switch-9'],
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
  if (e.shift && (e.ctrl || e.meta || !e.char)) p.push('Shift');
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
