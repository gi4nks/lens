import { beforeEach, describe, expect, it, vi } from 'vitest';

const { streamTextMock } = vi.hoisted(() => ({ streamTextMock: vi.fn() }));
vi.mock('ai', async importOriginal => ({ ...(await importOriginal<typeof import('ai')>()), streamText: streamTextMock }));
vi.mock('@gi4nks/wise', async importOriginal => ({ ...(await importOriginal<typeof import('@gi4nks/wise')>()), createAIModel: () => 'model' }));

import { WiseAIProvider } from '../WiseProvider.js';

async function* parts() {
  yield { type: 'text-delta', text: 'Roadmap ' };
  yield { type: 'tool-call', toolCallId: 'read-1', toolName: 'fs__read_file', input: { path: 'ROADMAP.md' } };
  yield { type: 'tool-result', toolCallId: 'read-1', toolName: 'fs__read_file', output: { title: 'real file contents' } };
  yield { type: 'tool-error', toolName: 'fs__search_text', error: new Error('blocked') };
  yield { type: 'text-delta', text: 'summary' };
}

describe('WiseAIProvider structured turns', () => {
  beforeEach(() => { streamTextMock.mockReset(); streamTextMock.mockReturnValue({ fullStream: parts() }); });

  it('maps provider stream parts to text, structured tool call and result events', async () => {
    const provider = new WiseAIProvider('ollama', { model: 'qwen3.5:9b-mlx' });
    const events = [];
    const checkpoints: Array<{ messages: unknown[]; instructions: string }> = [];
    for await (const event of provider.streamWithTools([{ role: 'system', content: 'Use filesystem tools.' }, { role: 'user', content: 'read ROADMAP.md' }], {}, {
      onStepMessages: checkpoint => checkpoints.push(checkpoint),
    })) events.push(event);
    expect(events).toEqual([
      { type: 'text', text: 'Roadmap ' },
      { type: 'tool-call', name: 'fs__read_file', input: { path: 'ROADMAP.md' }, toolCallId: 'read-1' },
      { type: 'tool-result', name: 'fs__read_file', output: { title: 'real file contents' }, toolCallId: 'read-1' },
      { type: 'tool-error', name: 'fs__search_text', error: 'Error: blocked' },
      { type: 'text', text: 'summary' },
    ]);
    expect(streamTextMock).toHaveBeenCalledWith(expect.objectContaining({
      tools: {}, stopWhen: expect.anything(), instructions: 'Use filesystem tools.', maxOutputTokens: 1064, prepareStep: expect.any(Function),
    }));
    const prepareStep = streamTextMock.mock.calls[0]?.[0].prepareStep as (input: { messages: unknown[]; instructions: string }) => Promise<{ messages: unknown[] }>;
    const messages = [{ role: 'user', content: 'read this file' }];
    await prepareStep({ messages, instructions: 'Use filesystem tools.' });
    expect(checkpoints).toEqual([{ messages, instructions: 'Use filesystem tools.' }]);
  });

  it('surfaces tool stream failures with provider identity', async () => {
    streamTextMock.mockReturnValueOnce({ fullStream: (async function* () { yield { type: 'error', error: new Error('bad request') }; })() });
    const provider = new WiseAIProvider('omlx', { model: 'test-model', endpoint: 'http://parmenide:8000/v1' });
    await expect(async () => {
      for await (const event of provider.streamWithTools([{ role: 'user', content: 'read file' }], {})) expect(event).toBeDefined();
    }).rejects.toThrow(/omlx test-model @ http:\/\/parmenide:8000\/v1.*bad request/);
  });
});
