import { afterEach, describe, expect, it } from 'vitest';
import { useAppStore } from '../../index.js';

describe('per-session event routing', () => {
  afterEach(() => {
    useAppStore.setState({
      sessions: [{ id: 'default', name: 'zsh', cwd: process.cwd(), history: [], isShellBusy: false, shellPrompt: '' }],
      activeSessionId: 'default',
      cwd: process.cwd(),
      commandHistory: [],
      historyIndex: 0,
    });
  });

  it('keeps output, cwd and busy state on the originating inactive session', () => {
    const firstId = useAppStore.getState().activeSessionId;
    const secondId = useAppStore.getState().addSession('/tmp/second');
    useAppStore.getState().setActiveSession(firstId);

    useAppStore.getState().addHistoryToSession(secondId, {
      type: 'shell', content: 'completed while inactive', command: 'sleep 1',
    });
    useAppStore.getState().setSessionCwd(secondId, '/tmp/second/child');
    useAppStore.getState().setSessionShellBusy(secondId, false);

    const state = useAppStore.getState();
    expect(state.activeSessionId).toBe(firstId);
    expect(state.cwd).toBe(process.cwd());
    expect(state.sessions.find(s => s.id === firstId)?.history).toHaveLength(0);
    expect(state.sessions.find(s => s.id === secondId)?.history[0]?.content).toBe('completed while inactive');
    expect(state.sessions.find(s => s.id === secondId)?.cwd).toBe('/tmp/second/child');
  });

  it('flushes buffered output to its session rather than the currently active one', () => {
    const firstId = useAppStore.getState().activeSessionId;
    const secondId = useAppStore.getState().addSession('/tmp/second');
    useAppStore.getState().addHistoryBatchToSession(secondId, [
      { type: 'shell', content: 'line 1', command: 'long-task' },
      { type: 'shell', content: 'line 2', command: 'long-task' },
    ]);

    expect(useAppStore.getState().sessions.find(s => s.id === firstId)?.history).toHaveLength(0);
    expect(useAppStore.getState().sessions.find(s => s.id === secondId)?.history.map(h => h.content)).toEqual(['line 1', 'line 2']);
  });
});
