import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, expect, it, vi } from 'vitest';
import type { AIProvider, Message } from '../../ai/types.js';
import { runGoal } from '../GoalRunner.js';
import { GoalRunStore } from '../GoalRunStore.js';

const providerState = vi.hoisted(() => ({ provider: null as AIProvider | null }));
vi.mock('../../ai/Provider.js', () => ({
  createProvider: () => providerState.provider,
  resolveProviderEndpoint: () => 'http://synthetic.test',
}));

describe('daemon goal cancellation', () => {
  it('returns an aborted terminal result for a pre-cancelled run', async () => {
    const controller = new AbortController();
    controller.abort();

    const result = await runGoal(
      'synthetic goal',
      { provider: 'Ollama', model: 'test-model', apiKey: '', ollamaUrl: 'http://127.0.0.1:8000', omlxUrl: '', opencodeUrl: '' },
      {},
      process.cwd(),
      controller.signal,
      'synthetic-run-id',
    );

    expect(result).toEqual({
      executionId: 'synthetic-run-id',
      status: 'ABORTED',
      reason: 'cancelled by client disconnect',
      satisfiedGoals: [],
    });
  });
});

describe('daemon file tool integration', () => {
  it('runs the same typed read tool and persists verifiable evidence in daemon goal events', async () => {
    const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-daemon-read-'));
    fs.writeFileSync(path.join(directory, 'ROADMAP.md'), '# Daemon roadmap\nShared catalog.\n');
    const responses = [
      JSON.stringify({ type: 'goal_spec', spec: { predicates: [{ id: 'read-evidence', weight: 1, op: 'fact_exists', fact: 'fs.read_file.data' }] } }),
      JSON.stringify({ type: 'tool_call', tool: 'fs.read_file', args: { path: 'ROADMAP.md' } }),
    ];
    providerState.provider = {
      async *streamChat(_messages: Message[]) { yield responses.shift() ?? ''; },
      async embed() { return []; }, async listModels() { return []; },
    };
    const config = { provider: 'Ollama', model: 'test-model', apiKey: '', ollamaUrl: '', omlxUrl: '', opencodeUrl: '' };
    const result = await runGoal('Read ROADMAP.md.', config, {}, directory, undefined, 'daemon-read-tool-id');
    expect(result.status).toBe('DONE');
    expect(result.lastTool).toBe('fs.read_file');
    expect(result.events?.some(event => event.type === 'TOOL_SUCCEEDED')).toBe(true);
    fs.rmSync(directory, { recursive: true, force: true });
  });
});

describe('daemon goal resume', () => {
  it('continues the same checkpoint and does not replay an already completed command', async () => {
    const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-goal-resume-'));
    const marker = path.join(directory, 'commands.txt');
    const responses = [
      JSON.stringify({ type: 'goal_spec', spec: { predicates: [
        { id: 'command-succeeded', weight: 1, op: 'fact_equals', fact: 'run_command.exit_code', value: 0 },
      ] } }),
      JSON.stringify({ type: 'tool_call', tool: 'run_command', args: { cmd: `printf 'first\\n' >> '${marker}'; exit 1` } }),
      JSON.stringify({ type: 'reply', text: 'Waiting for confirmation.' }),
      JSON.stringify({ type: 'reply', text: 'Still waiting.' }),
      JSON.stringify({ type: 'tool_call', tool: 'run_command', args: { cmd: `printf 'second\\n' >> '${marker}'; exit 0` } }),
    ];
    const provider: AIProvider = {
      async *streamChat(_messages: Message[]) { yield responses.shift() ?? ''; },
      async embed() { return []; },
      async listModels() { return []; },
    };
    providerState.provider = provider;
    const config = { provider: 'Ollama', model: 'test-model', apiKey: '', ollamaUrl: '', omlxUrl: '', opencodeUrl: '' };
    const first = await runGoal('finish the synthetic task', config, {}, directory, undefined, 'resume-test-id');

    expect(first.status).toBe('ESCALATED');
    expect(first.checkpoint?.executionId).toBe('resume-test-id');
    expect(fs.readFileSync(marker, 'utf8')).toBe('first\n');

    const store = new GoalRunStore(path.join(directory, 'goals'));
    store.create({
      executionId: first.executionId,
      owner: 'daemon',
      pid: process.pid,
      query: 'finish the synthetic task',
      cwd: directory,
      status: 'waiting-for-user',
      checkpoint: first.checkpoint,
    });
    const checkpoint = new GoalRunStore(path.join(directory, 'goals')).get(first.executionId)?.checkpoint;
    expect(checkpoint).toEqual(first.checkpoint);
    expect(checkpoint).toBeDefined();
    if (!checkpoint) throw new Error('checkpoint was not persisted');
    const resumed = await runGoal('finish the synthetic task', config, {}, directory, undefined, 'resume-test-id', {
      checkpoint,
      response: 'Please retry the failed step.',
      additionalTurns: 2,
    });

    expect(resumed).toMatchObject({ status: 'DONE' });
    expect(resumed.executionId).toBe(first.executionId);
    expect(resumed.lastOutput).toBe('');
    const eventTypes = resumed.events?.map(e => e.type) ?? [];
    expect(eventTypes).toContain('USER_MESSAGE');
    expect(eventTypes).toContain('GOAL_SPEC_COMPILED');
    expect(eventTypes).toContain('USER_RESPONSE');
    const eventIds = resumed.events?.map(e => e.id) ?? [];
    expect(eventIds).toEqual([...eventIds].sort((a, b) => a - b));
    expect(new Set(eventIds).size).toBe(eventIds.length);
    expect(fs.readFileSync(marker, 'utf8')).toBe('first\nsecond\n');
    fs.rmSync(directory, { recursive: true, force: true });
  });

  it('captures policyTraces and lastOutput when a blocked command is repaired', async () => {
    const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-goal-policy-trace-'));
    const responses = [
      JSON.stringify({ type: 'goal_spec', spec: { predicates: [
        { id: 'command-succeeded', weight: 1, op: 'fact_equals', fact: 'run_command.exit_code', value: 0 },
      ] } }),
      JSON.stringify({ type: 'tool_call', tool: 'run_command', args: { cmd: 'rm -rf /tmp/forbidden' } }),
      JSON.stringify({ type: 'tool_call', tool: 'run_command', args: { cmd: 'printf "safe-ok"' } }),
    ];
    providerState.provider = {
      async *streamChat(_messages: Message[]) { yield responses.shift() ?? ''; },
      async embed() { return []; },
      async listModels() { return []; },
    };
    const config = { provider: 'Ollama', model: 'test-model', apiKey: '', ollamaUrl: '', omlxUrl: '', opencodeUrl: '' };
    const result = await runGoal('verify policy trace', config, {}, directory, undefined, 'policy-trace-id');

    expect(result.status).toBe('DONE');
    expect(result.lastOutput).toBe('safe-ok');
    expect(result.policyTraces?.length).toBeGreaterThanOrEqual(1);
    expect(result.policyTraces?.[0]?.phase).toBe('POLICY_VIOLATION');
    fs.rmSync(directory, { recursive: true, force: true });
  });
});
