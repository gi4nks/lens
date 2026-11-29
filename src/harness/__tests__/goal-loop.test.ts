import { describe, it, expect } from 'vitest';
import { Orchestrator, EventLog, EMPTY_BUDGET, type LlmInterface, type LlmProposal } from '../engine/index.js';
import { runCommandExecutor, runCommandMetadata } from '../shell-tool.js';

function scriptedLlm(script: LlmProposal[]): LlmInterface {
  const copy = [...script];
  return {
    plan: async (): Promise<LlmProposal> => copy.shift() ?? { type: 'reply' },
  };
}

describe('run_command shell tool (SPEC-101 §4.4)', () => {
  it('captures exit code and output on success', async () => {
    const ok = await runCommandExecutor({ cmd: 'echo hello' });
    expect(ok.exit_code).toBe(0);
    expect(String(ok.output)).toContain('hello');
  });

  it('captures non-zero exits as results (not throws)', async () => {
    const fail = await runCommandExecutor({ cmd: 'sh -c "echo err >&2; exit 3"' });
    expect(fail.exit_code).toBe(3);
    expect(String(fail.output)).toContain('err');
  });

  it('throws on timeout so the harness treats it as TRANSIENT', async () => {
    await expect(runCommandExecutor({ cmd: 'sleep 5', timeoutMs: 50 })).rejects.toThrow(/timeout/);
  });

  it('rejects missing cmd', async () => {
    await expect(runCommandExecutor({})).rejects.toThrow(/cmd/);
  });

  it('uses the fixed execution cwd even if proposal args try to override it', async () => {
    const result = await runCommandExecutor(
      { cmd: 'node -p "process.cwd()"', cwd: '/tmp' },
      process.cwd(),
    );
    expect(result.exit_code).toBe(0);
    expect(String(result.output)).toBe(process.cwd());
  });

  it('metadata produces run_command facts and is non-idempotent', () => {
    const m = runCommandMetadata();
    expect(m.produces).toContain('run_command.exit_code');
    expect(m.produces).toContain('run_command.output');
    expect(m.idempotent).toBe(false);
    expect(m.policyTags).toContain('write');
    expect(m.inputSchema.properties).not.toHaveProperty('cwd');
  });
});

describe('harness goal loop in lens (SPEC-102)', () => {
  it('goal_spec + tool_call → DONE verified by predicate (not LLM claim)', async () => {
    const o = new Orchestrator({
      llm: scriptedLlm([
        {
          type: 'goal_spec',
          spec: {
            predicates: [
              { id: 'p1', weight: 1, op: 'fact_equals', fact: 'run_command.exit_code', value: 0 },
            ],
          },
        },
        { type: 'tool_call', tool: 'run_command', args: { cmd: 'echo hi' } },
      ]),
      log: new EventLog(),
      tools: new Map([['run_command', runCommandExecutor]]),
      toolMetadata: new Map([['run_command', runCommandMetadata()]]),
      budgets: { ...EMPTY_BUDGET, modelTurnsRemaining: 6 },
    });
    const out = await o.runTurn({ goal: 'test goal' });
    expect(out.status).toBe('DONE');
    if (out.status === 'DONE') {
      expect(out.state.satisfiedGoals).toContain('p1');
      expect(out.state.facts['run_command.exit_code']?.value).toBe(0);
    }
  });

  it('a failing command does NOT satisfy fact_equals 0 and repeated replies escalate NO_ACTION', async () => {
    const o = new Orchestrator({
      llm: scriptedLlm([
        {
          type: 'goal_spec',
          spec: {
            predicates: [
              { id: 'p1', weight: 1, op: 'fact_equals', fact: 'run_command.exit_code', value: 0 },
            ],
          },
        },
        { type: 'tool_call', tool: 'run_command', args: { cmd: 'sh -c "exit 1"' } },
        { type: 'reply' },
        { type: 'reply' },
        { type: 'reply' },
      ]),
      log: new EventLog(),
      tools: new Map([['run_command', runCommandExecutor]]),
      toolMetadata: new Map([['run_command', runCommandMetadata()]]),
      budgets: { ...EMPTY_BUDGET, modelTurnsRemaining: 6, sameFailureLimit: 3 },
    });
    const out = await o.runTurn({ goal: 'must succeed' });
    expect(out.status).toBe('ESCALATED');
    if (out.status === 'ESCALATED') {
      expect(out.intent.reason).toBe('NO_ACTION');
    }
  });

  it('blocks dangerous commands via policyCheck before execution (SPEC-103)', async () => {
    const ran: string[] = [];
    const o = new Orchestrator({
      llm: scriptedLlm([
        {
          type: 'goal_spec',
          spec: {
            predicates: [
              { id: 'p1', weight: 1, op: 'fact_verified', fact: 'run_command.output' },
            ],
          },
        },
        { type: 'tool_call', tool: 'run_command', args: { cmd: 'rm -rf /tmp/x' } },
        { type: 'tool_call', tool: 'run_command', args: { cmd: 'echo safe' } },
      ]),
      log: new EventLog(),
      tools: new Map([[
        'run_command',
        async (args) => { ran.push(String(args.cmd)); return runCommandExecutor(args); },
      ]]),
      toolMetadata: new Map([['run_command', runCommandMetadata()]]),
      budgets: { ...EMPTY_BUDGET, modelTurnsRemaining: 6, repairAttemptsRemaining: 2 },
    });
    const out = await o.runTurn({ goal: 'test' });
    expect(out.status).toBe('DONE');
    // The dangerous proposal was blocked pre-execution; only the safe command ran.
    expect(ran).toEqual(['echo safe']);
  });

  it('escalates POLICY_VIOLATION when the model keeps proposing blocked commands', async () => {
    const ran: string[] = [];
    const o = new Orchestrator({
      llm: scriptedLlm([
        {
          type: 'goal_spec',
          spec: {
            predicates: [
              { id: 'p1', weight: 1, op: 'fact_verified', fact: 'run_command.output' },
            ],
          },
        },
        { type: 'tool_call', tool: 'run_command', args: { cmd: 'rm -rf /tmp/x' } },
        { type: 'tool_call', tool: 'run_command', args: { cmd: 'rm -rf /tmp/x' } },
        { type: 'tool_call', tool: 'run_command', args: { cmd: 'rm -rf /tmp/x' } },
        { type: 'reply' },
        { type: 'reply' },
        { type: 'reply' },
      ]),
      log: new EventLog(),
      tools: new Map([[
        'run_command',
        async (args) => { ran.push(String(args.cmd)); return runCommandExecutor(args); },
      ]]),
      toolMetadata: new Map([['run_command', runCommandMetadata()]]),
      budgets: { ...EMPTY_BUDGET, modelTurnsRemaining: 8, repairAttemptsRemaining: 2, sameFailureLimit: 3 },
    });
    const out = await o.runTurn({ goal: 'test' });
    expect(out.status).toBe('ESCALATED');
    expect(ran).toHaveLength(0);
    if (out.status === 'ESCALATED') {
      expect(out.intent.reason).toBe('POLICY_VIOLATION');
    }
  });
});
