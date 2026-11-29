import { describe, it, expect, beforeEach } from 'vitest';
import { formatTabItems } from '../Header.js';
import { getFooterHints } from '../Footer.js';
import { useAppStore } from '../../store/index.js';

describe('Header tabs & session cwd sync', () => {
  beforeEach(() => {
    useAppStore.setState({
      sessions: [{ id: 's1', name: 'bash', cwd: '/Users/gianluca/Projects/lens', history: [], isShellBusy: false, shellPrompt: '' }],
      activeSessionId: 's1',
      cwd: '/Users/gianluca/Projects/lens',
    });
  });

  it('formats tab labels with index, directory basename, home shortcut, and busy badge', () => {
    const items = formatTabItems(
      [
        { id: 's1', cwd: '/Users/gianluca/Projects/lens', isShellBusy: false },
        { id: 's2', cwd: '/Users/gianluca', isShellBusy: true },
      ],
      's1',
      '/Users/gianluca'
    );

    expect(items).toEqual([
      { id: 's1', index: 1, label: '1:lens', active: true, busy: false },
      { id: 's2', index: 2, label: '2:~⏳', active: false, busy: true },
    ]);
  });

  it('syncs store cwd when adding, switching, and removing tabs', () => {
    const store = useAppStore.getState();
    const s2 = store.addSession('/tmp/work');
    expect(useAppStore.getState().activeSessionId).toBe(s2);
    expect(useAppStore.getState().cwd).toBe('/tmp/work');

    store.setActiveSession('s1');
    expect(useAppStore.getState().cwd).toBe('/Users/gianluca/Projects/lens');

    store.setActiveSession(s2);
    expect(useAppStore.getState().cwd).toBe('/tmp/work');

    store.removeSession(s2);
    expect(useAppStore.getState().activeSessionId).toBe('s1');
    expect(useAppStore.getState().cwd).toBe('/Users/gianluca/Projects/lens');
  });

  it('switches footer hints dynamically between single-tab, multi-tab, and config views', () => {
    const single = getFooterHints('shell', 1);
    const multi = getFooterHints('shell', 2);
    const config = getFooterHints('config', 2);

    expect(single.some(h => h !== '|' && h.key === 'Alt+[/]')).toBe(false);
    expect(multi.some(h => h !== '|' && h.key === 'Alt+[/]')).toBe(true);
    expect(config.some(h => h !== '|' && h.key === 'Tab/1-5')).toBe(true);
  });
});
