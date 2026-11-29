import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, expect, it } from 'vitest';
import type { AIProvider, Message, StreamRequestOptions } from '../../ai/types.js';
import { createLlmAdapter } from '../adapter.js';
import { cancelActiveGoal, cancelAllActiveGoals, registerActiveGoal } from '../activeGoals.js';
import { runCommandExecutor } from '../shell-tool.js';

describe('goal cancellation propagation', () => {
  it('forwards and combines the run and harness deadline signals for provider requests', async () => {
    const runController = new AbortController();
    const deadlineController = new AbortController();
    let requestOptions: StreamRequestOptions | undefined;
    const provider: AIProvider = {
      async *streamChat(_messages: Message[], options?: StreamRequestOptions) {
        requestOptions = options;
        yield '{"type":"reply","text":"ok"}';
      },
      async embed() { return []; },
      async listModels() { return []; },
    };
    const adapter = createLlmAdapter(provider, '', runController.signal);

    await adapter.plan('test', { signal: deadlineController.signal });
    expect(requestOptions?.signal).toBeDefined();
    expect(requestOptions?.signal?.aborted).toBe(false);

    runController.abort();
    expect(requestOptions?.signal?.aborted).toBe(true);
    await expect(adapter.plan('test', { signal: deadlineController.signal })).rejects.toThrow('Goal cancelled');
  });

  it('terminates an active shell tool process when the run signal aborts', async () => {
    const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-goal-cancel-'));
    const pidPath = path.join(directory, 'pid');
    const controller = new AbortController();
    const command = `node -e 'require("fs").writeFileSync("${pidPath}", String(process.pid)); setInterval(() => {}, 1000)'`;
    const run = runCommandExecutor({ cmd: command }, directory, controller.signal);
    const rejection = expect(run).rejects.toThrow('run_command: aborted');

    const deadline = Date.now() + 2000;
    while (!fs.existsSync(pidPath) && Date.now() < deadline) await new Promise(resolve => setTimeout(resolve, 10));
    expect(fs.existsSync(pidPath)).toBe(true);
    const childPid = Number(fs.readFileSync(pidPath, 'utf8'));
    controller.abort();
    await rejection;

    const exitDeadline = Date.now() + 1500;
    let alive = true;
    while (alive && Date.now() < exitDeadline) {
      try { process.kill(childPid, 0); } catch { alive = false; }
      if (alive) await new Promise(resolve => setTimeout(resolve, 20));
    }
    expect(alive).toBe(false);
    fs.rmSync(directory, { recursive: true, force: true });
  });

  it('cancels only the registered active session goal and unregisters it safely', () => {
    const first = new AbortController();
    const second = new AbortController();
    const unregisterFirst = registerActiveGoal('session-1', first, 'run-1');
    expect(registerActiveGoal('session-1', second, 'run-2')).toBeNull();

    expect(cancelActiveGoal('session-1')).toBe(true);
    expect(first.signal.aborted).toBe(true);
    unregisterFirst?.();
    expect(cancelActiveGoal('session-1')).toBe(false);
  });

  it('still aborts the goal when persisting the cancellation record fails', () => {
    const controller = new AbortController();
    const unregister = registerActiveGoal('session-store-failure', controller, 'run-store-failure');

    expect(() => cancelActiveGoal('session-store-failure', () => { throw new Error('disk unavailable'); })).not.toThrow();
    expect(controller.signal.aborted).toBe(true);

    unregister?.();
  });

  it('cancels all session goals before the TUI exits', () => {
    const first = new AbortController();
    const second = new AbortController();
    const unregisterFirst = registerActiveGoal('exit-session-1', first, 'run-exit-1');
    const unregisterSecond = registerActiveGoal('exit-session-2', second, 'run-exit-2');

    cancelAllActiveGoals();

    expect(first.signal.aborted).toBe(true);
    expect(second.signal.aborted).toBe(true);
    unregisterFirst?.();
    unregisterSecond?.();
  });

  it('terminates a timed-out child process tree and rejects with timeout error', async () => {
    const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-goal-timeout-'));
    const pidPath = path.join(directory, 'pid');
    const command = `sh -c 'echo $$ > "${pidPath}"; sleep 10'`;
    await expect(runCommandExecutor({ cmd: command, timeoutMs: 120 }, directory)).rejects.toThrow(/timeout after 120ms/);

    expect(fs.existsSync(pidPath)).toBe(true);
    const childPid = Number(fs.readFileSync(pidPath, 'utf8'));
    const exitDeadline = Date.now() + 1500;
    let alive = true;
    while (alive && Date.now() < exitDeadline) {
      try { process.kill(childPid, 0); } catch { alive = false; }
      if (alive) await new Promise(resolve => setTimeout(resolve, 20));
    }
    expect(alive).toBe(false);
    fs.rmSync(directory, { recursive: true, force: true });
  });
});
