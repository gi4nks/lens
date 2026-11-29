import { spawn, type ChildProcess } from 'child_process';
import type { ToolMetadata } from './engine/index.js';
import { createPolicyCheck, type PolicyCheckOptions } from './policy.js';

function terminateProcessTree(child: ChildProcess): void {
  if (process.platform !== 'win32' && child.pid) {
    try {
      process.kill(-child.pid, 'SIGTERM');
      return;
    } catch {}
  }
  child.kill('SIGTERM');
}

function killProcessTree(child: ChildProcess): void {
  if (process.platform !== 'win32' && child.pid) {
    try {
      process.kill(-child.pid, 'SIGKILL');
      return;
    } catch {}
  }
  child.kill('SIGKILL');
}

function execCommand(cmd: string, options: { cwd?: string; timeout: number; maxBuffer: number; signal?: AbortSignal }): Promise<{ stdout: string; stderr: string }> {
  return new Promise((resolve, reject) => {
    let aborted = false;
    let timedOut = false;
    let overflowed = false;
    let stdout = '';
    let stderr = '';
    let forceKillTimer: ReturnType<typeof setTimeout> | undefined;
    let timeoutTimer: ReturnType<typeof setTimeout>;
    let child: ChildProcess;
    const abort = () => {
      if (aborted) return;
      aborted = true;
      terminateProcessTree(child);
      forceKillTimer = setTimeout(() => killProcessTree(child), 1000);
      forceKillTimer.unref?.();
    };
    child = spawn(cmd, {
      cwd: options.cwd,
      detached: process.platform !== 'win32',
      shell: true,
    });
    child.stdout?.setEncoding('utf8');
    child.stderr?.setEncoding('utf8');
    const collect = (target: 'stdout' | 'stderr') => (chunk: string | Buffer) => {
      if (target === 'stdout') stdout += chunk.toString();
      else stderr += chunk.toString();
      if (!overflowed && Buffer.byteLength(stdout) + Buffer.byteLength(stderr) > options.maxBuffer) {
        overflowed = true;
        terminateProcessTree(child);
        forceKillTimer = setTimeout(() => killProcessTree(child), 1000);
        forceKillTimer.unref?.();
      }
    };
    child.stdout?.on('data', collect('stdout'));
    child.stderr?.on('data', collect('stderr'));
    child.once('error', error => {
      clearTimeout(timeoutTimer);
      options.signal?.removeEventListener('abort', abort);
      reject(error);
    });
    child.once('close', (code) => {
      clearTimeout(timeoutTimer);
      if (!aborted && !timedOut && !overflowed) clearTimeout(forceKillTimer);
      options.signal?.removeEventListener('abort', abort);
      if (aborted) {
        reject(Object.assign(new Error('run_command: aborted'), { code: 'ABORT_ERR' }));
      } else if (timedOut) {
        reject(Object.assign(new Error(`run_command: timeout after ${options.timeout}ms`), { killed: true }));
      } else if (overflowed) {
        reject(Object.assign(new Error('run_command: output exceeded maxBuffer'), { code: 'ERR_CHILD_PROCESS_STDIO_MAXBUFFER', stdout, stderr }));
      } else if (code !== 0) {
        reject(Object.assign(new Error(`run_command: process exited with code ${code ?? 1}`), { code: code ?? 1, stdout, stderr }));
      } else {
        resolve({ stdout, stderr });
      }
    });

    timeoutTimer = setTimeout(() => {
      timedOut = true;
      terminateProcessTree(child);
      forceKillTimer = setTimeout(() => killProcessTree(child), 1000);
      forceKillTimer.unref?.();
    }, options.timeout);
    timeoutTimer.unref?.();

    options.signal?.addEventListener('abort', abort, { once: true });
    if (options.signal?.aborted) abort();
  });
}

export interface RunCommandArgs {
  cmd: string;
  timeoutMs?: number;
}

export interface RunCommandResult {
  exit_code: number;
  output: string;
}

/**
 * run_command executor — deterministic shell execution for the harness loop.
 * Uses child_process (captured stdout/stderr + exit code) rather than the
 * interactive PTY; the PTY path remains for direct shell input (SPEC-007).
 * Timeouts THROW (harness treats them as TRANSIENT_ERROR and may retry);
 * non-zero exits are results (the goal predicates decide success).
 */
export async function runCommandExecutor(
  args: Record<string, unknown>,
  executionCwd?: string,
  signal?: AbortSignal,
): Promise<Record<string, unknown>> {
  const { cmd, timeoutMs } = args as unknown as RunCommandArgs;
  if (typeof cmd !== 'string' || cmd.trim() === '') {
    throw new Error('run_command: missing required "cmd"');
  }
  const timeout = typeof timeoutMs === 'number' && timeoutMs > 0 ? timeoutMs : 30_000;

  try {
    const { stdout, stderr } = await execCommand(cmd, {
      // The request's working directory is fixed by Lens. Never let a model
      // proposal redirect execution to an arbitrary directory.
      cwd: executionCwd,
      timeout,
      maxBuffer: 10 * 1024 * 1024,
      signal,
    });
    return { exit_code: 0, output: (stdout + (stderr ? `\n${stderr}` : '')).trim() };
  } catch (err) {
    const e = err as { code?: number | string; killed?: boolean; stdout?: string; stderr?: string };
    if (signal?.aborted || e.code === 'ABORT_ERR') throw new Error('run_command: aborted');
    if (e.killed) throw new Error(`run_command: timeout after ${timeout}ms`);
    const exitCode = typeof e.code === 'number' ? e.code : 1;
    return {
      exit_code: exitCode,
      output: `${e.stdout ?? ''}\n${e.stderr ?? String(err)}`.trim(),
    };
  }
}

export function runCommandMetadata(policyOptions: PolicyCheckOptions = {}): ToolMetadata {
  return {
    name: 'run_command',
    inputSchema: {
      type: 'object',
      required: ['cmd'],
      properties: {
        cmd: { type: 'string' },
        timeoutMs: { type: 'number' },
      },
      additionalProperties: false,
    },
    outputSchema: {
      type: 'object',
      required: ['exit_code', 'output'],
      properties: {
        exit_code: { type: 'integer' },
        output: { type: 'string' },
      },
      additionalProperties: false,
    },
    produces: ['run_command.exit_code', 'run_command.output'],
    enables: [],
    idempotent: false,
    policyTags: ['write'],
    // SPEC-103: dangerous commands (SafetyChecker rules) are blocked before
    // execution — closes the AI-proposed-command bypass of SPEC-006.
    policyCheck: createPolicyCheck(policyOptions),
  };
}
