import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ShellManager } from '../../pty/ShellManager.js';
import { handleSubmit } from '../commandHandler.js';
import { pluginRegistry } from '../../plugins/PluginSystem.js';
import { safetyPlugin } from '../../plugins/built-in/safety-plugin.js';
import { useAppStore } from '../../store/index.js';
import { requestAgentApproval } from '../../agent/ApprovalGate.js';

describe('direct shell safety path', () => {
  let registeredSafety = false;

  beforeEach(() => {
    registeredSafety = !pluginRegistry.getPlugin('safety');
    if (registeredSafety) pluginRegistry.register(safetyPlugin);
    useAppStore.setState({
      activeSessionId: 'safety-test',
      sessions: [{ id: 'safety-test', name: 'zsh', cwd: '/tmp', history: [], isShellBusy: false, shellPrompt: '' }],
      pendingSafetyCheck: null,
    });
  });

  afterEach(() => {
    if (registeredSafety) pluginRegistry.unregister('safety');
  });

  it('shows a confirmation and does not send a dangerous command to the PTY', async () => {
    const write = vi.fn();
    const shell = { write } as unknown as ShellManager;
    await handleSubmit('rm -rf /tmp/lens-policy-probe', {
      shellsRef: { current: new Map([['safety-test', shell]]) },
      lastShellCmdRef: { current: null },
    });

    expect(write).not.toHaveBeenCalled();
    expect(useAppStore.getState().pendingSafetyCheck?.command).toBe('rm -rf /tmp/lens-policy-probe');
    expect(useAppStore.getState().sessions[0]?.history.at(-1)?.content).toContain('Execute anyway? (y/n)');
  });

  it('routes y/n to the pending patch approval without submitting a shell command', async () => {
    const write = vi.fn();
    const shell = { write } as unknown as ShellManager;
    const approval = requestAgentApproval('safety-test', {
      toolId: 'fs.apply_patch', summary: 'Apply patch to README.md', preview: '- old\n+ new',
    });
    await handleSubmit('y', {
      shellsRef: { current: new Map([['safety-test', shell]]) },
      lastShellCmdRef: { current: null },
    });
    await expect(approval).resolves.toBe(true);
    expect(write).not.toHaveBeenCalled();
    expect(useAppStore.getState().sessions[0]?.history.at(-1)?.content).toContain('Approved');
  });
});
