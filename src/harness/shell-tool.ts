import { exec } from 'child_process';
import { promisify } from 'util';
import type { ToolMetadata } from 'harness';
import { createPolicyCheck } from './policy.js';

const execAsync = promisify(exec);

export interface RunCommandArgs {
  cmd: string;
  cwd?: string;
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
export async function runCommandExecutor(args: Record<string, unknown>): Promise<Record<string, unknown>> {
  const { cmd, cwd, timeoutMs } = args as unknown as RunCommandArgs;
  if (typeof cmd !== 'string' || cmd.trim() === '') {
    throw new Error('run_command: missing required "cmd"');
  }
  const timeout = typeof timeoutMs === 'number' && timeoutMs > 0 ? timeoutMs : 30_000;

  try {
    const { stdout, stderr } = await execAsync(cmd, {
      cwd: typeof cwd === 'string' && cwd ? cwd : undefined,
      timeout,
      maxBuffer: 10 * 1024 * 1024,
    });
    return { exit_code: 0, output: (stdout + (stderr ? `\n${stderr}` : '')).trim() };
  } catch (err) {
    const e = err as { code?: number | string; killed?: boolean; stdout?: string; stderr?: string };
    if (e.killed) throw new Error(`run_command: timeout after ${timeout}ms`);
    const exitCode = typeof e.code === 'number' ? e.code : 1;
    return {
      exit_code: exitCode,
      output: `${e.stdout ?? ''}\n${e.stderr ?? String(err)}`.trim(),
    };
  }
}

export function runCommandMetadata(): ToolMetadata {
  return {
    name: 'run_command',
    inputSchema: {
      type: 'object',
      required: ['cmd'],
      properties: {
        cmd: { type: 'string' },
        cwd: { type: 'string' },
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
    policyCheck: createPolicyCheck(),
  };
}
