import fs from 'fs';
import os from 'os';
import path from 'path';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { clearSessionState, loadSessionState, saveSessionState, scheduleSessionStateSave } from '../SessionRecovery.js';

describe('session persistence', () => {
  let tempHome: string | undefined;

  afterEach(() => {
    vi.restoreAllMocks();
    vi.useRealTimers();
    if (tempHome) fs.rmSync(tempHome, { recursive: true, force: true });
    tempHome = undefined;
  });

  it('restores per-session history and command history without touching the real home', () => {
    tempHome = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-session-recovery-'));
    vi.spyOn(os, 'homedir').mockReturnValue(tempHome);
    const history = Array.from({ length: 1001 }, (_, index) => ({
      id: `entry-${index}`,
      type: 'shell' as const,
      content: `output ${index}`,
      timestamp: index,
    }));

    saveSessionState([{
      id: 'session-a',
      name: 'zsh',
      cwd: '/tmp/project',
      history,
    }], 'session-a', ['pwd', 'git status']);

    const restored = loadSessionState();
    expect(restored?.activeSessionId).toBe('session-a');
    expect(restored?.commandHistory).toEqual(['pwd', 'git status']);
    expect(restored?.sessions[0]).toMatchObject({ id: 'session-a', cwd: '/tmp/project' });
    expect(restored?.sessions[0]?.history).toHaveLength(1000);
    expect(restored?.sessions[0]?.history.at(-1)?.content).toBe('output 1000');

    clearSessionState();
    expect(loadSessionState()).toBeNull();
  });

  it('redacts credential values from every session snapshot field before writing disk', () => {
    tempHome = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-session-secrets-'));
    vi.spyOn(os, 'homedir').mockReturnValue(tempHome);

    saveSessionState([{
      id: 'session-a',
      name: 'zsh',
      cwd: '/tmp/project',
      history: [{
        id: 'entry-secret',
        type: 'shell',
        content: 'export API_KEY=output-secret',
        command: 'curl --token command-secret https://example.test',
        timestamp: 1,
      }],
    }], 'session-a', ['export API_KEY=history-secret', 'ssh-keygen -t ed25519']);

    const file = fs.readFileSync(path.join(tempHome, '.lens', 'session.json'), 'utf8');
    const restored = loadSessionState();
    expect(file).not.toContain('output-secret');
    expect(file).not.toContain('command-secret');
    expect(file).not.toContain('history-secret');
    expect(restored?.sessions[0]?.history[0]).toMatchObject({
      content: 'export API_KEY=[REDACTED]',
      command: 'curl --token [REDACTED] https://example.test',
    });
    expect(restored?.commandHistory).toEqual(['export API_KEY=[REDACTED]', 'ssh-keygen -t ed25519']);
  });

  it('debounces rapid snapshots and atomically persists the latest recoverable state', () => {
    tempHome = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-session-debounce-'));
    vi.spyOn(os, 'homedir').mockReturnValue(tempHome);
    vi.useFakeTimers();

    scheduleSessionStateSave([], 'first', ['first']);
    scheduleSessionStateSave([], 'latest', ['latest']);
    const file = path.join(tempHome, '.lens', 'session.json');
    expect(fs.existsSync(file)).toBe(false);

    vi.advanceTimersByTime(250);

    expect(loadSessionState()?.activeSessionId).toBe('latest');
    expect(loadSessionState()?.commandHistory).toEqual(['latest']);
    expect(fs.statSync(file).mode & 0o777).toBe(0o600);
    expect(fs.statSync(path.dirname(file)).mode & 0o777).toBe(0o700);
    expect(fs.readdirSync(path.dirname(file))).toEqual(['session.json']);
  });
});
