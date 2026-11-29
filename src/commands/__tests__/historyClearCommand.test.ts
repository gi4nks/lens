import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { CommandContext } from '../../modules/CommandRegistry.js';

vi.mock('../../db/LensDB.js', () => ({ lensDB: { clearHistory: vi.fn() } }));
vi.mock('../../history/HistoryManager.js', () => ({ historyManager: { clear: vi.fn() } }));
vi.mock('../../recovery/SessionRecovery.js', () => ({
  clearSessionState: vi.fn(),
  flushPendingSessionSave: vi.fn(),
  saveSessionState: vi.fn(),
}));

describe('/history clear', () => {
  beforeEach(() => vi.resetModules());

  it('requires the explicit confirm argument before deleting Lens history', async () => {
    const { registerBuiltinCommands } = await import('../index.js');
    const { commandRegistry } = await import('../../modules/CommandRegistry.js');
    const { lensDB } = await import('../../db/LensDB.js');
    const { historyManager } = await import('../../history/HistoryManager.js');
    const { saveSessionState, flushPendingSessionSave } = await import('../../recovery/SessionRecovery.js');
    const { useAppStore } = await import('../../store/index.js');
    const addHistory = vi.fn() as unknown as CommandContext['addHistory'];
    registerBuiltinCommands();
    const command = commandRegistry.getCommand('/history')!;

    command.execute({ args: ['clear'], raw: '/history clear', addHistory });
    expect(lensDB.clearHistory).not.toHaveBeenCalled();
    expect(historyManager.clear).not.toHaveBeenCalled();
    expect(addHistory).toHaveBeenCalledWith(expect.objectContaining({ content: expect.stringContaining('/history clear confirm') }));

    useAppStore.setState({
      activeSessionId: 's1',
      commandHistory: ['secret command'],
      sessions: [{ id: 's1', name: 'zsh', cwd: '/tmp', history: [{ id: 'entry', type: 'shell', content: 'old output', timestamp: 1 }], isShellBusy: false, shellPrompt: '' }],
    });
    await command.execute({ args: ['clear', 'confirm'], raw: '/history clear confirm', addHistory });

    expect(lensDB.clearHistory).toHaveBeenCalledOnce();
    expect(historyManager.clear).toHaveBeenCalledOnce();
    expect(flushPendingSessionSave).toHaveBeenCalledOnce();
    expect(saveSessionState).toHaveBeenCalledWith(useAppStore.getState().sessions, 's1', []);
    expect(useAppStore.getState().commandHistory).toEqual([]);
    expect(useAppStore.getState().sessions[0]?.history).toEqual([]);
  });
});
