import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import type { AIProvider, Message, StreamRequestOptions } from '../../ai/types.js';
import { createGoalExecutionService } from '../GoalExecutionService.js';

const temporaryDirectories: string[] = [];

function scriptedProvider(responses: string[]): AIProvider {
  return {
    async *streamChat(_messages: Message[], _options?: StreamRequestOptions) {
      yield responses.shift() ?? '{"type":"reply","text":"no scripted response"}';
    },
    async embed() { return []; },
    async listModels() { return []; },
  };
}

afterEach(() => {
  for (const directory of temporaryDirectories.splice(0)) {
    fs.rmSync(directory, { recursive: true, force: true });
  }
});

describe('GoalExecutionService', () => {
  it('uses the request cwd for project policy and tool execution, retaining tool results', async () => {
    const cwd = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-goal-service-'));
    temporaryDirectories.push(cwd);
    fs.writeFileSync(path.join(cwd, '.harriet.yaml'), `- id: block-policy-probe
  when: { tool: Bash, arg_match: "lens-policy-block-probe" }
  then: { action: gate_deny, reason: "synthetic policy test" }
`);

    const provider = scriptedProvider([
      JSON.stringify({
        type: 'goal_spec',
        spec: { predicates: [{ id: 'command-succeeded', weight: 1, op: 'fact_equals', fact: 'run_command.exit_code', value: 0 }] },
      }),
      JSON.stringify({ type: 'tool_call', tool: 'run_command', args: { cmd: 'echo lens-policy-block-probe' } }),
      JSON.stringify({ type: 'tool_call', tool: 'run_command', args: { cmd: 'node -p "process.cwd()"' } }),
    ]);

    const execution = createGoalExecutionService({ provider, cwd });
    const result = await execution.runGoal('Run one safe command and verify it succeeds.');

    expect(result.status).toBe('DONE');
    if (result.status === 'DONE') {
      expect(result.state.facts['run_command.exit_code']?.value).toBe(0);
      expect(String(result.state.facts['run_command.output']?.value)).toContain(path.basename(cwd));
      expect(result.state.lastAction?.arguments.cmd).toBe('node -p "process.cwd()"');
    }
  });

  it('uses the shared read-only file tool from a Harriet goal with verified file evidence', async () => {
    const cwd = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-goal-file-read-'));
    temporaryDirectories.push(cwd);
    fs.writeFileSync(path.join(cwd, 'ROADMAP.md'), '# Local roadmap\nRead from the workspace.\n');
    const provider = scriptedProvider([
      JSON.stringify({ type: 'goal_spec', spec: { predicates: [{ id: 'roadmap-read', weight: 1, op: 'fact_exists', fact: 'fs.read_file.data' }] } }),
      JSON.stringify({ type: 'tool_call', tool: 'fs.read_file', args: { path: 'ROADMAP.md' } }),
    ]);
    const execution = createGoalExecutionService({ provider, cwd });
    const result = await execution.runGoal('Read ROADMAP.md and summarize its content.');
    expect(result.status).toBe('DONE');
    expect(result.state.facts['fs.read_file.data']?.value).toMatchObject({ path: 'ROADMAP.md', content: '1: # Local roadmap\n2: Read from the workspace.\n3: ' });
    expect(result.state.lastAction?.tool).toBe('fs.read_file');
  });

  it('applies the same project policy to /fix repairs before command execution', async () => {
    const cwd = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-fix-policy-'));
    temporaryDirectories.push(cwd);
    const marker = path.join(cwd, 'must-not-exist');
    fs.writeFileSync(path.join(cwd, '.harriet.yaml'), `- id: block-fix-probe
  when: { tool: Bash, arg_match: "lens-fix-policy-probe" }
  then: { action: gate_deny, reason: "synthetic fix policy test" }
`);

    const provider = scriptedProvider([
      JSON.stringify({ type: 'goal_spec', spec: { predicates: [{ id: 'command-succeeded', weight: 1, op: 'fact_equals', fact: 'run_command.exit_code', value: 0 }] } }),
      JSON.stringify({ type: 'tool_call', tool: 'run_command', args: { cmd: `printf bad > '${marker}' # lens-fix-policy-probe` } }),
      JSON.stringify({ type: 'tool_call', tool: 'run_command', args: { cmd: 'printf safe-fix' } }),
    ]);
    const execution = createGoalExecutionService({ provider, cwd });

    const result = await execution.repairCommand('npm test', 'synthetic failure');

    expect(result.status).toBe('DONE');
    expect(fs.existsSync(marker)).toBe(false);
    if (result.status === 'DONE') expect(result.state.lastAction?.arguments.cmd).toBe('printf safe-fix');
  });
});
