import { describe, expect, it } from 'vitest';
import { estimateInputTokens, fitMessagesToBudget, fitModelMessagesToBudget, fitPromptToBudget, ollamaModelBudget } from '../contextBudget.js';

describe('Ollama context budgets', () => {
  it('uses the configured input and output budgets for the original model tags', () => {
    expect(ollamaModelBudget('qwen3.5:9b-mlx')).toEqual({
      contextTokens: 8192,
      inputTokens: 7000,
      maxOutputTokens: 1064,
    });
    expect(ollamaModelBudget('gemma4:12b-mlx')).toEqual({
      contextTokens: 12288,
      inputTokens: 10500,
      maxOutputTokens: 1660,
    });
  });

  it('compacts only the request copy, keeping instructions and the latest request intact', () => {
    const instructions = 'Keep responses concise and preserve the user\'s current request.';
    const request = 'Use the final flag --preserve-this-request exactly.';
    const history = Array.from({ length: 24 }, (_, index) => [
      { role: 'user' as const, content: `Earlier decision ${index}: keep the database path and preserve existing files. ${'context '.repeat(100)}` },
      { role: 'assistant' as const, content: `Confirmed constraint ${index}: do not delete user data. ${'detail '.repeat(100)}` },
    ]).flat();

    const fitted = fitPromptToBudget({
      model: 'qwen3.5:9b-mlx',
      instructions,
      context: `Current CWD: /synthetic/project\nRecent output:\n${'line '.repeat(8000)}`,
      history,
      request,
    });

    expect(fitted.compacted).toBe(true);
    expect(fitted.estimatedInputTokens).toBeLessThanOrEqual(7000);
    expect(estimateInputTokens(fitted.messages)).toBe(fitted.estimatedInputTokens);
    expect(fitted.messages[0]).toEqual({ role: 'system', content: instructions });
    expect(fitted.messages.at(-1)).toEqual({ role: 'user', content: request });
    expect(fitted.messages.some((message) => message.content.includes('Earlier conversation summary'))).toBe(true);
    expect(fitted.messages.some((message) => message.content.includes('--preserve-this-request'))).toBe(true);
  });

  it('asks the user to shorten a request that exceeds the budget by itself', () => {
    expect(() => fitPromptToBudget({
      model: 'qwen3.5:9b-mlx',
      instructions: 'instructions',
      context: '',
      history: [],
      request: 'x'.repeat(15000),
    })).toThrow(/shorten or split the request/);
  });

  it('enforces the budget at the provider boundary while retaining system instructions and the latest user turn', () => {
    const instructions = 'Tool schema and safety instructions stay intact.';
    const request = 'Run the selected command and report its result.';
    const messages = [
      { role: 'system' as const, content: instructions },
      ...Array.from({ length: 30 }, (_, index) => [
        { role: 'user' as const, content: `Question ${index}. ${'old context '.repeat(80)}` },
        { role: 'assistant' as const, content: `Answer ${index}. ${'result detail '.repeat(80)}` },
      ]).flat(),
      { role: 'user' as const, content: request },
    ];

    const fitted = fitMessagesToBudget(messages, 'gemma4:12b-mlx');
    expect(fitted.compacted).toBe(true);
    expect(fitted.estimatedInputTokens).toBeLessThanOrEqual(10500);
    expect(fitted.messages[0]).toEqual({ role: 'system', content: instructions });
    expect(fitted.messages.at(-1)).toEqual({ role: 'user', content: request });
  });

  it('reserves input space for tools and their outputs when fitting a conversational agent turn', () => {
    const messages = [
      { role: 'system' as const, content: `Tool schemas ${'schema '.repeat(150)}` },
      ...Array.from({ length: 20 }, (_, i) => [
        { role: 'user' as const, content: `Earlier question ${i} ${'old context '.repeat(80)}` },
        { role: 'assistant' as const, content: `Earlier answer ${i} ${'old result '.repeat(80)}` },
      ]).flat(),
      { role: 'user' as const, content: 'What does ROADMAP.md say?' },
    ];
    const fitted = fitMessagesToBudget(messages, 'qwen3.5:9b-mlx', 2500);
    expect(fitted.estimatedInputTokens).toBeLessThanOrEqual(4500);
    expect(fitted.messages[0]?.content).toContain('Tool schemas');
    expect(fitted.messages.at(-1)?.content).toBe('What does ROADMAP.md say?');
  });

  it('compacts SDK tool history by complete turns and retains the current request and its call/result pair', () => {
    const history = [
      { role: 'user', content: [{ type: 'text', text: `Old request ${'old '.repeat(5000)}` }] },
      { role: 'assistant', content: [{ type: 'text', text: `Old response ${'old '.repeat(5000)}` }] },
      { role: 'user', content: [{ type: 'text', text: 'Read the two files and compare them.' }] },
      { role: 'assistant', content: [{ type: 'tool-call', toolCallId: 'call-1', toolName: 'fs__read_file', input: { path: 'README.md' } }] },
      { role: 'tool', content: [{ type: 'tool-result', toolCallId: 'call-1', toolName: 'fs__read_file', output: { content: 'synthetic evidence' } }] },
    ];
    const fitted = fitModelMessagesToBudget(history, 'qwen3.5:9b-mlx', 700);

    expect(fitted.compacted).toBe(true);
    expect(fitted.estimatedInputTokens).toBeLessThanOrEqual(6300);
    expect(fitted.messages.at(-3)?.role).toBe('user');
    expect(fitted.messages.at(-2)?.role).toBe('assistant');
    expect(fitted.messages.at(-1)?.role).toBe('tool');
    expect(JSON.stringify(fitted.messages)).toContain('Read the two files and compare them.');
    expect(JSON.stringify(fitted.messages)).toContain('call-1');
    expect(JSON.stringify(fitted.messages).length).toBeLessThan(2500);
  });

  it('compacts oversized tool results in the latest turn instead of failing the step budget', () => {
    const stepHistory = [
      { role: 'user', content: [{ type: 'text', text: 'ispeziona questo progetto e confronta package.json con tsconfig.json' }] },
      {
        role: 'assistant',
        content: [
          { type: 'tool-call', toolCallId: 'call-1', toolName: 'fs__read_file', input: { path: 'package.json' } },
          { type: 'tool-call', toolCallId: 'call-2', toolName: 'fs__read_file', input: { path: 'tsconfig.json' } },
        ],
      },
      {
        role: 'tool',
        content: [
          {
            type: 'tool-result',
            toolCallId: 'call-1',
            toolName: 'fs__read_file',
            output: { toolId: 'fs.read_file', version: 1, data: { path: 'package.json', content: 'dep-line\n'.repeat(1200) } },
          },
          {
            type: 'tool-result',
            toolCallId: 'call-2',
            toolName: 'fs__read_file',
            output: { toolId: 'fs.read_file', version: 1, data: { path: 'tsconfig.json', content: 'compiler-line\n'.repeat(600) } },
          },
        ],
      },
    ];

    const fitted = fitModelMessagesToBudget(stepHistory, 'qwen3.5:9b-mlx', 2100);
    expect(fitted.compacted).toBe(true);
    expect(fitted.estimatedInputTokens).toBeLessThanOrEqual(4900);
    expect(JSON.stringify(fitted.messages)).toContain('package.json');
    expect(JSON.stringify(fitted.messages)).toContain('tsconfig.json');
    expect(JSON.stringify(fitted.messages)).toContain('[tool output truncated to fit model context]');
  });
});
