import { afterEach, describe, expect, it, vi } from 'vitest';
import { handleSubmit } from '../commandHandler.js';
import { registerBuiltinCommands } from '../../commands/index.js';
import { useAppStore } from '../../store/index.js';
import type { ShellManager } from '../../pty/ShellManager.js';
import { handleSignal } from '../commandHandler.js';
import { registerActiveGoal } from '../../harness/activeGoals.js';

describe('tab controls while a shell command is running', () => {
  afterEach(() => {
    useAppStore.setState({
      sessions: [{ id: 'default', name: 'zsh', cwd: process.cwd(), history: [], isShellBusy: false, shellPrompt: '' }],
      activeSessionId: 'default',
      cwd: process.cwd(),
      commandHistory: [],
      historyIndex: 0,
    });
  });

  it('allows switching away from a busy session without sending the control command to its shell', async () => {
    registerBuiltinCommands();
    const firstId = useAppStore.getState().activeSessionId;
    const busyId = useAppStore.getState().addSession('/tmp/lens-busy-tab');
    useAppStore.getState().setSessionShellBusy(busyId, true);
    const write = vi.fn();
    const shellsRef = { current: new Map([[busyId, { write } as unknown as ShellManager]]) };

    await handleSubmit('/tab switch 1', {
      shellsRef,
      lastShellCmdRef: { current: null },
    });

    expect(useAppStore.getState().activeSessionId).toBe(firstId);
    expect(write).not.toHaveBeenCalled();
  });

  it('continues to ignore ordinary slash commands while the shell is busy', async () => {
    registerBuiltinCommands();
    const busyId = useAppStore.getState().addSession('/tmp/lens-busy-tab');
    useAppStore.getState().setSessionShellBusy(busyId, true);
    const write = vi.fn();
    const shellsRef = { current: new Map([[busyId, { write } as unknown as ShellManager]]) };

    await handleSubmit('/help', {
      shellsRef,
      lastShellCmdRef: { current: null },
    });

    expect(useAppStore.getState().sessions.find(s => s.id === busyId)?.history).toHaveLength(0);
    expect(write).not.toHaveBeenCalled();
  });

  it('routes Ctrl+C to the active goal before signaling the shell PTY', () => {
    const sessionId = useAppStore.getState().activeSessionId;
    const controller = new AbortController();
    const unregister = registerActiveGoal(sessionId, controller, 'synthetic-goal');
    expect(unregister).toBeTypeOf('function');
    const sendSignal = vi.fn();

    handleSignal('\x03', { current: new Map([[sessionId, { sendSignal } as unknown as ShellManager]]) }, sessionId);

    expect(controller.signal.aborted).toBe(true);
    expect(sendSignal).not.toHaveBeenCalled();
    unregister?.();
  });
});
