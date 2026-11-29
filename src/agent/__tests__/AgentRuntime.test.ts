import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import type { AIProvider, AgentProviderEvent, Message } from '../../ai/types.js';
import { runAgentTurn } from '../AgentRuntime.js';

describe('agent runtime', () => {
  let cwd = '';
  afterEach(async () => { if (cwd) await rm(cwd, { recursive: true, force: true }); cwd = ''; });

  it('lets the provider read ROADMAP.md through a registered tool, then answers from returned data', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-agent-e2e-'));
    await writeFile(path.join(cwd, 'ROADMAP.md'), '# Actual roadmap\nThe local runtime reads files.\n');
    let contentSeen = '';
    const provider = {
      async *streamChat() { yield ''; },
      async *streamWithTools(messages: Message[], tools: Record<string, unknown>): AsyncGenerator<AgentProviderEvent> {
        expect(messages.at(-1)?.content).toContain('cosa contiene il file ROADMAP.md');
        const read = tools['fs__read_file'] as { execute(input: unknown): Promise<unknown> };
        const output = await read.execute({ path: 'ROADMAP.md' }) as { data: { content: string; path: string } };
        contentSeen = output.data.content;
        yield { type: 'tool-call', name: 'fs__read_file', input: { path: 'ROADMAP.md' } };
        yield { type: 'tool-result', name: 'fs__read_file', output };
        yield { type: 'text', text: `Il file ${output.data.path} dice: ${output.data.content}` };
      },
      async embed() { return []; }, async listModels() { return []; },
    } as unknown as AIProvider;
    const events: AgentProviderEvent[] = [];
    const answer = await runAgentTurn({ provider, cwd, messages: [{ role: 'user', content: 'cosa contiene il file ROADMAP.md?' }], onEvent: event => events.push(event) });
    expect(contentSeen).toContain('The local runtime reads files');
    expect(answer).toContain('The local runtime reads files');
    expect(events.map(event => event.type)).toEqual(['tool-call', 'tool-result', 'text']);
  });

  it('reads two requested workspace files and can compare their actual contents', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-agent-compare-'));
    await writeFile(path.join(cwd, 'ROADMAP.md'), '# Future\nKeep the tool catalog typed.\n');
    await writeFile(path.join(cwd, 'README.md'), '# Current\nThe catalog is being implemented.\n');
    const provider = {
      async *streamChat() { yield ''; },
      async *streamWithTools(_messages: Message[], tools: Record<string, unknown>): AsyncGenerator<AgentProviderEvent> {
        const read = tools['fs__read_file'] as { execute(input: unknown): Promise<{ data: { path: string; content: string } }> };
        const roadmap = await read.execute({ path: 'ROADMAP.md' });
        const readme = await read.execute({ path: 'README.md' });
        yield { type: 'tool-result', name: 'fs__read_file', output: roadmap };
        yield { type: 'tool-result', name: 'fs__read_file', output: readme };
        yield { type: 'text', text: `Roadmap: ${roadmap.data.content}\nREADME: ${readme.data.content}` };
      },
      async embed() { return []; }, async listModels() { return []; },
    } as unknown as AIProvider;
    const answer = await runAgentTurn({ provider, cwd, messages: [{ role: 'user', content: 'Compare ROADMAP.md and README.md.' }] });
    expect(answer).toContain('Keep the tool catalog typed.');
    expect(answer).toContain('The catalog is being implemented.');
  });

  it('exposes project discovery and batched reads through the same agent runtime', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-agent-project-inspect-'));
    await writeFile(path.join(cwd, 'package.json'), JSON.stringify({ name: 'synthetic-project', scripts: { test: 'private command body' } }));
    await writeFile(path.join(cwd, 'README.md'), '# Synthetic project\n');
    let discovered: unknown;
    let testDiscovery: unknown;
    let read: unknown;
    const provider = {
      async *streamChat() { yield ''; },
      async *streamWithTools(_messages: Message[], tools: Record<string, unknown>): AsyncGenerator<AgentProviderEvent> {
        const inspect = tools['project__inspect'] as { execute(input: unknown): Promise<unknown> };
        const discover = tools['test__discover'] as { execute(input: unknown): Promise<unknown> };
        const readMany = tools['fs__read_many'] as { execute(input: unknown): Promise<unknown> };
        discovered = await inspect.execute({});
        testDiscovery = await discover.execute({});
        read = await readMany.execute({ files: [{ path: 'README.md' }, { path: 'package.json' }] });
        yield { type: 'tool-result', name: 'project__inspect', output: discovered as never };
        yield { type: 'tool-result', name: 'test__discover', output: testDiscovery as never };
        yield { type: 'tool-result', name: 'fs__read_many', output: read as never };
        yield { type: 'text', text: 'Inspected the project, found its test command, and read the README.' };
      },
      async embed() { return []; }, async listModels() { return []; },
    } as unknown as AIProvider;

    const answer = await runAgentTurn({ provider, cwd, messages: [{ role: 'user', content: 'Inspect this project and read the README.' }] });

    expect(discovered).toMatchObject({ data: { projectName: 'synthetic-project', scripts: ['test'] } });
    expect(JSON.stringify(discovered)).not.toContain('private command body');
    expect(testDiscovery).toMatchObject({ data: { candidates: [{ command: 'npm test', source: 'package.json#scripts.test' }] } });
    expect(read).toMatchObject({ data: { files: expect.arrayContaining([expect.objectContaining({ ok: true, path: 'README.md' })]) } });
    expect(answer).toContain('found its test command');
  });

  it('exposes remote SSH inspection only when an interactive approval path is supplied', async () => {
    const exposed: boolean[] = [];
    const provider = {
      async *streamChat() { yield ''; },
      async *streamWithTools(_messages: Message[], tools: Record<string, unknown>): AsyncGenerator<AgentProviderEvent> {
        exposed.push(Object.hasOwn(tools, 'ssh__inspect_host'));
        yield { type: 'text', text: 'Ready.' };
      },
      async embed() { return []; }, async listModels() { return []; },
    } as unknown as AIProvider;
    await runAgentTurn({ provider, cwd: process.cwd(), messages: [{ role: 'user', content: 'What SSH hosts are configured?' }] });
    await runAgentTurn({ provider, cwd: process.cwd(), requestApproval: async () => false, messages: [{ role: 'user', content: 'Check SSH connectivity to a host.' }] });
    expect(exposed).toEqual([false, true]);
  });

  it('fails clearly when the provider has no structured tool-call support', async () => {
    const provider = { async *streamChat() { yield ''; }, async embed() { return []; }, async listModels() { return []; } } as unknown as AIProvider;
    await expect(runAgentTurn({ provider, cwd: process.cwd(), messages: [] })).rejects.toThrow(/does not support structured tool calls/);
  });

  it('reports verified tool outcomes when the provider ends without final text', async () => {
    const provider = {
      async *streamChat() { yield ''; },
      async *streamWithTools(): AsyncGenerator<AgentProviderEvent> {
        yield { type: 'tool-call', name: 'fs__apply_patch', input: { path: 'synthetic.txt' } };
        yield { type: 'tool-result', name: 'fs__apply_patch', output: { toolId: 'fs.apply_patch', version: 1, data: { path: 'synthetic.txt', sha256: 'a'.repeat(64), changed: true } } };
        yield { type: 'tool-error', name: 'test__run', error: 'npm test exited with code 1' };
      },
      async embed() { return []; }, async listModels() { return []; },
    } as unknown as AIProvider;

    const answer = await runAgentTurn({
      provider, cwd: process.cwd(),
      messages: [{ role: 'user', content: 'Patch the file and report the result.' }],
      requestApproval: async () => true,
    });

    expect(answer).toContain('The model returned no final text. Verified tool outcomes:');
    expect(answer).toContain('Applied patch to synthetic.txt.');
    expect(answer).toContain('test.run failed: npm test exited with code 1');
  });

  it('does not claim a patch was applied when the tool reports no change', async () => {
    const provider = {
      async *streamChat() { yield ''; },
      async *streamWithTools(): AsyncGenerator<AgentProviderEvent> {
        yield { type: 'tool-result', name: 'fs__apply_patch', output: { toolId: 'fs.apply_patch', version: 1, data: { path: 'synthetic.txt', sha256: 'b'.repeat(64), changed: false } } };
      },
      async embed() { return []; }, async listModels() { return []; },
    } as unknown as AIProvider;

    const answer = await runAgentTurn({
      provider, cwd: process.cwd(), messages: [{ role: 'user', content: 'Check this patch.' }], requestApproval: async () => true,
    });
    expect(answer).toContain('No changes needed in synthetic.txt.');
    expect(answer).not.toContain('Applied patch');
  });

  it('reports when a structured tool call produced no result or error event', async () => {
    const provider = {
      async *streamChat() { yield ''; },
      async *streamWithTools(): AsyncGenerator<AgentProviderEvent> {
        yield { type: 'tool-call', name: 'fs__read_file', input: { path: 'ROADMAP.md' } };
      },
      async embed() { return []; }, async listModels() { return []; },
    } as unknown as AIProvider;
    const answer = await runAgentTurn({ provider, cwd: process.cwd(), messages: [{ role: 'user', content: 'Read ROADMAP.md.' }] });
    expect(answer).toContain('No tool result was received.');
  });
});
