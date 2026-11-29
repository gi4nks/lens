import { EventEmitter } from 'node:events';
import net from 'node:net';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { AgentProviderEvent, Message } from '../../ai/types.js';
import type { ModelMessage } from 'ai';
import { AgentRunStore } from '../AgentRunStore.js';
import { handleAsk, startDaemon } from '../DaemonServer.js';

const { mockProvider } = vi.hoisted(() => ({ mockProvider: { streamWithTools: vi.fn() } }));
vi.mock('../../ai/Provider.js', () => ({
  createProvider: () => mockProvider,
  resolveProviderEndpoint: () => undefined,
}));

class FakeSocket extends EventEmitter {
  destroyed = false;
  written: string[] = [];
  write(value: string) { this.written.push(value); return true; }
}

let directory = '';
afterEach(async () => {
  mockProvider.streamWithTools.mockReset();
  if (directory) await fs.rm(directory, { recursive: true, force: true });
  directory = '';
});

describe('daemon conversational ask', () => {
  it('persists lifecycle and safe tool summaries while returning the real local answer', async () => {
    directory = await fs.mkdtemp(path.join(os.tmpdir(), 'lens-daemon-agent-'));
    await fs.writeFile(path.join(directory, 'ROADMAP.md'), '# Synthetic title\nPrivate body content\n');
    const store = new AgentRunStore(path.join(directory, 'runs'));
    mockProvider.streamWithTools.mockImplementation(async function* (messages: Message[], tools: Record<string, unknown>): AsyncGenerator<AgentProviderEvent> {
      expect(messages.at(-1)?.content).toContain('What is in ROADMAP.md?');
      const read = tools['fs__read_file'] as { execute(input: unknown): Promise<unknown> };
      const result = await read.execute({ path: 'ROADMAP.md' });
      yield { type: 'tool-call', name: 'fs__read_file', input: { path: 'ROADMAP.md' } };
      yield { type: 'tool-result', name: 'fs__read_file', output: result };
      yield { type: 'text', text: 'The heading is Synthetic title.' };
    });
    const socket = new FakeSocket();

    await handleAsk({ type: 'ask', query: 'What is in ROADMAP.md?', cwd: directory }, socket as never, store);

    const run = store.list()[0];
    expect(run?.status).toBe('completed');
    expect(run?.events.map(event => event.type)).toEqual(['tool-call', 'tool-result']);
    expect(JSON.stringify(run?.events)).toContain('ROADMAP.md');
    expect(JSON.stringify(run?.events)).not.toContain('Private body content');
    expect(socket.written.join('')).toContain('The heading is Synthetic title.');
    expect(socket.written.join('')).toContain(run?.executionId);
  });

  it('serves a real Unix-socket ask, executes a workspace read tool, and persists the terminal state', async () => {
    directory = await fs.mkdtemp(path.join(os.tmpdir(), 'lens-daemon-agent-socket-'));
    await fs.writeFile(path.join(directory, 'ROADMAP.md'), '# Socket fixture\n');
    const socketPath = path.join(directory, 'lens.sock');
    const store = new AgentRunStore(path.join(directory, 'runs'));
    await fs.writeFile(path.join(directory, 'config.json'), JSON.stringify({ provider: 'Ollama', model: 'synthetic-model', ollamaUrl: 'http://127.0.0.1:8000' }));
    mockProvider.streamWithTools.mockImplementation(async function* (_messages: Message[], tools: Record<string, unknown>): AsyncGenerator<AgentProviderEvent> {
      const read = tools['fs__read_file'] as { execute(input: unknown): Promise<unknown> };
      const output = await read.execute({ path: 'ROADMAP.md' });
      yield { type: 'tool-call', name: 'fs__read_file', input: { path: 'ROADMAP.md' } };
      yield { type: 'tool-result', name: 'fs__read_file', output };
      yield { type: 'text', text: 'The heading is Socket fixture.' };
    });
    const stop = startDaemon({
      socketPath,
      pidPath: path.join(directory, 'daemon.pid'),
      configPath: path.join(directory, 'config.json'),
      agentStore: store,
      goalStore: { recoverInterrupted: () => 0 } as never,
    });

    try {
      const received: Record<string, unknown>[] = [];
      const client = net.createConnection(socketPath);
      let buffer = '';
      const done = new Promise<void>((resolve, reject) => {
        const timer = setTimeout(() => reject(new Error('Timed out waiting for daemon ask')), 5000);
        client.once('connect', () => client.write(`${JSON.stringify({ type: 'ask', query: 'Read ROADMAP.md', cwd: directory })}\n`));
        client.on('data', chunk => {
          const lines = (buffer + chunk.toString()).split('\n');
          buffer = lines.pop() ?? '';
          for (const line of lines) {
            try {
              const event = JSON.parse(line) as Record<string, unknown>;
              received.push(event);
              if (event.type === 'done') { clearTimeout(timer); resolve(); }
            } catch { /* wait for a complete line */ }
          }
        });
        client.once('error', error => { clearTimeout(timer); reject(error); });
        client.once('close', () => { clearTimeout(timer); resolve(); });
      });
      await done;
      client.end();
      expect(received.some(event => event.type === 'tool-event')).toBe(true);
      expect(received.some(event => event.type === 'response' && event.content === 'The heading is Socket fixture.')).toBe(true);
      const run = store.list()[0];
      expect(run?.status).toBe('completed');
      expect(run?.events.map(event => event.type)).toEqual(['tool-call', 'tool-result']);
    } finally {
      stop();
    }
  });

  it('cancels an in-flight agent run when its real Unix-socket client disconnects', async () => {
    directory = await fs.mkdtemp(path.join(os.tmpdir(), 'lens-daemon-agent-cancel-'));
    const socketPath = path.join(directory, 'lens.sock');
    const store = new AgentRunStore(path.join(directory, 'runs'));
    await fs.writeFile(path.join(directory, 'config.json'), JSON.stringify({ provider: 'Ollama', model: 'synthetic-model' }));
    let markStarted!: () => void;
    const started = new Promise<void>(resolve => { markStarted = resolve; });
    let signal: AbortSignal | undefined;
    mockProvider.streamWithTools.mockImplementation(async function* (_messages: Message[], _tools: Record<string, unknown>, options: { signal?: AbortSignal }): AsyncGenerator<AgentProviderEvent> {
      signal = options.signal;
      markStarted();
      await new Promise<void>(resolve => signal?.addEventListener('abort', () => resolve(), { once: true }));
    });
    const stop = startDaemon({
      socketPath,
      pidPath: path.join(directory, 'daemon.pid'),
      configPath: path.join(directory, 'config.json'),
      agentStore: store,
      goalStore: { recoverInterrupted: () => 0 } as never,
    });
    const client = net.createConnection(socketPath);
    try {
      client.once('connect', () => client.write(`${JSON.stringify({ type: 'ask', query: 'wait for cancellation', cwd: directory })}\n`));
      await started;
      client.destroy();
      const deadline = Date.now() + 3000;
      while (store.list()[0]?.status === 'running' && Date.now() < deadline) {
        await new Promise(resolve => setTimeout(resolve, 10));
      }
      expect(signal?.aborted).toBe(true);
      expect(store.list()[0]?.status).toBe('cancelled');
    } finally {
      client.destroy();
      stop();
    }
  });

  it('resumes from a completed tool result held in daemon memory without executing that tool again', async () => {
    directory = await fs.mkdtemp(path.join(os.tmpdir(), 'lens-daemon-agent-resume-'));
    await fs.writeFile(path.join(directory, 'ROADMAP.md'), '# Resume fixture\nPrivate resume evidence\n');
    const socketPath = path.join(directory, 'lens.sock');
    const store = new AgentRunStore(path.join(directory, 'runs'));
    await fs.writeFile(path.join(directory, 'config.json'), JSON.stringify({ provider: 'Ollama', model: 'synthetic-model' }));
    let markStarted!: () => void;
    const started = new Promise<void>(resolve => { markStarted = resolve; });
    let reads = 0;
    mockProvider.streamWithTools.mockImplementationOnce(async function* (messages: Message[], tools: Record<string, unknown>, options: { signal?: AbortSignal; onStepMessages?: (value: { messages: ModelMessage[]; instructions: string }) => void }): AsyncGenerator<AgentProviderEvent> {
      const read = tools['fs__read_file'] as { execute(input: unknown): Promise<unknown> };
      const output = await read.execute({ path: 'ROADMAP.md' });
      reads++;
      const checkpointMessages = [
        { role: 'user', content: 'Read ROADMAP.md' },
        { role: 'assistant', content: [{ type: 'tool-call', toolCallId: 'call-resume-1', toolName: 'fs__read_file', input: { path: 'ROADMAP.md' } }] },
        { role: 'tool', content: [{ type: 'tool-result', toolCallId: 'call-resume-1', toolName: 'fs__read_file', output }] },
      ] as ModelMessage[];
      options.onStepMessages?.({ messages: checkpointMessages, instructions: 'Use the workspace tools and answer accurately.' });
      yield { type: 'tool-call', name: 'fs__read_file', input: { path: 'ROADMAP.md' }, toolCallId: 'call-resume-1' };
      yield { type: 'tool-result', name: 'fs__read_file', output, toolCallId: 'call-resume-1' };
      markStarted();
      await new Promise<void>(resolve => options.signal?.addEventListener('abort', () => resolve(), { once: true }));
    });
    mockProvider.streamWithTools.mockImplementationOnce(async function* (messages: ModelMessage[]): AsyncGenerator<AgentProviderEvent> {
      expect(messages.at(-2)?.role).toBe('tool');
      expect(JSON.stringify(messages)).toContain('Private resume evidence');
      expect(messages.at(-1)).toMatchObject({ role: 'user', content: 'Summarize the heading.' });
      yield { type: 'text', text: 'The heading is Resume fixture.' };
    });
    const stop = startDaemon({
      socketPath,
      pidPath: path.join(directory, 'daemon.pid'),
      configPath: path.join(directory, 'config.json'),
      agentStore: store,
      goalStore: { recoverInterrupted: () => 0 } as never,
    });
    const openClient = (request: Record<string, unknown>) => {
      const client = net.createConnection(socketPath);
      const received: Record<string, unknown>[] = [];
      let buffer = '';
      const done = new Promise<void>((resolve, reject) => {
        const timer = setTimeout(() => reject(new Error('Timed out waiting for daemon resume')), 5000);
        client.once('connect', () => client.write(`${JSON.stringify(request)}\n`));
        client.on('data', chunk => {
          const lines = (buffer + chunk.toString()).split('\n');
          buffer = lines.pop() ?? '';
          for (const line of lines) {
            try {
              const event = JSON.parse(line) as Record<string, unknown>;
              received.push(event);
              if (event.type === 'done') { clearTimeout(timer); resolve(); }
            } catch { /* wait for a complete line */ }
          }
        });
        client.once('error', error => { clearTimeout(timer); reject(error); });
        client.once('close', () => { clearTimeout(timer); resolve(); });
      });
      return { client, received, done };
    };

    try {
      const first = openClient({ type: 'ask', query: 'Read ROADMAP.md', cwd: directory });
      await started;
      const executionId = store.list()[0]?.executionId;
      expect(executionId).toBeTruthy();
      first.client.destroy();
      const cancelDeadline = Date.now() + 3000;
      while (store.get(executionId!)?.status === 'running' && Date.now() < cancelDeadline) await new Promise(resolve => setTimeout(resolve, 10));
      expect(store.get(executionId!)?.status).toBe('cancelled');

      const resumed = openClient({ type: 'agent_resume', executionId, response: 'Summarize the heading.' });
      await resumed.done;
      resumed.client.end();
      expect(resumed.received.some(event => event.type === 'response' && event.content === 'The heading is Resume fixture.')).toBe(true);
      expect(store.get(executionId!)?.status).toBe('completed');
      expect(reads).toBe(1);
      expect(JSON.stringify(store.get(executionId))).not.toContain('Private resume evidence');
    } finally {
      stop();
    }
  });
});
