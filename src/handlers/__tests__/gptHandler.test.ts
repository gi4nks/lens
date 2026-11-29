import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { handleGpt, isAgentRequest, isQuestionQuery, summarizeWorkspaceToolResult } from '../gptHandler.js';
import { useAppStore } from '../../store/index.js';
import * as ProviderModule from '../../ai/Provider.js';
import { pluginRegistry } from '../../plugins/PluginSystem.js';
import { projectAnalyzerPlugin } from '../../plugins/built-in/project-analyzer-plugin.js';
import type { AIProvider, AgentProviderEvent } from '../../ai/types.js';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';

describe('gptHandler', () => {
  let testWorkspace = '';
  beforeEach(() => {
    const state = useAppStore.getState();
    useAppStore.setState({
      sessions: state.sessions.map(s => ({ ...s, history: [] })),
      view: 'shell',
      suggestions: [],
      isThinking: false,
      conversationHistory: [],
    });
    vi.restoreAllMocks();
  });

  afterEach(async () => { if (testWorkspace) await rm(testWorkspace, { recursive: true, force: true }); testWorkspace = ''; });

  it('recognizes natural-language questions in Italian and English', () => {
    expect(isQuestionQuery('che file ci sono in questa cartella?')).toBe(true);
    expect(isQuestionQuery("quanto e' grande il file Makefile")).toBe(true);
    expect(isQuestionQuery('what files are in this directory')).toBe(true);
    expect(isQuestionQuery('spiega questo errore')).toBe(true);
    expect(isQuestionQuery('trova tutti i file grandi')).toBe(false);
    expect(isAgentRequest('trova dove viene configurato il provider')).toBe(true);
    expect(isAgentRequest('leggi docs/ROADMAP.md')).toBe(true);
    expect(isAgentRequest('ls -la')).toBe(false);
  });

  it('answers a local largest-file question from one policy-checked inspection', async () => {
    const localInspection = vi.fn().mockResolvedValue({
      command: "find . -type f -exec stat -f '%z %N' {} + | sort -nr | head -n 1",
      executed: true,
      status: 'success',
      output: '2097152 ./assets/large image.png',
      filePath: './assets/large image.png',
      sizeBytes: 2097152,
    });
    const createProvider = vi.spyOn(ProviderModule, 'createProvider');

    await handleGpt(
      "dimmi quel e' il file piu' grande in questa cartella",
      "dimmi quel e' il file piu' grande in questa cartella",
      localInspection,
    );

    expect(localInspection).toHaveBeenCalledWith("dimmi quel e' il file piu' grande in questa cartella", expect.any(String));
    expect(createProvider).not.toHaveBeenCalled();
    const session = useAppStore.getState().sessions[0];
    expect(session.history.some(h => h.type === 'system' && h.content.includes('find . -type f'))).toBe(true);
    expect(session.history.some(h => h.type === 'shell' && h.content === '2097152 ./assets/large image.png')).toBe(true);
    expect(session.history.some(h => h.type === 'ai' && h.content.includes('./assets/large image.png') && h.content.includes('2.0 MiB'))).toBe(true);
    expect(useAppStore.getState().isThinking).toBe(false);
  });

  it('shows a blocked local inspection without executing it or calling the model', async () => {
    const localInspection = vi.fn().mockResolvedValue({
      command: 'fixed read-only command',
      executed: false,
      status: 'error',
      message: 'Blocked by Lens safety policy: project rule',
    });
    const createProvider = vi.spyOn(ProviderModule, 'createProvider');

    await handleGpt('which is the largest file in this folder', 'which is the largest file in this folder', localInspection);

    expect(createProvider).not.toHaveBeenCalled();
    const session = useAppStore.getState().sessions[0];
    expect(session.history.some(h => h.type === 'system' && h.content.includes('blocked before execution'))).toBe(true);
    expect(session.history.some(h => h.type === 'shell')).toBe(false);
  });

  it('does not turn explanatory markdown code blocks into orchestration plans', async () => {
    const mockProvider: AIProvider = {
      async *streamChat() {
        yield 'Per trovare il file usa questo comando:\n```bash\nfind . -type f\n```';
      },
      async listModels() { return []; },
      async embed() { return []; },
    };
    vi.spyOn(ProviderModule, 'createProvider').mockReturnValue(mockProvider);

    await handleGpt('spiega come trovare un file', 'spiega come trovare un file', async () => null);

    const session = useAppStore.getState().sessions[0];
    expect(session.history.some(h => h.type === 'ai' && h.content.includes('```bash'))).toBe(true);
    expect(session.history.some(h => h.type === 'system' && h.content.includes('[Orchestration]'))).toBe(false);
  });

  it('streams answers directly into history for natural-language questions', async () => {
    const mockProvider: AIProvider = {
      async *streamChat() {
        yield 'Il file Makefile ';
        yield 'è grande 363B.';
      },
      async listModels() {
        return [];
      },
      async embed() {
        return [];
      },
    };
    vi.spyOn(ProviderModule, 'createProvider').mockReturnValue(mockProvider);

    await handleGpt('che file ci sono in questa cartella?', 'che file ci sono in questa cartella?');

    const session = useAppStore.getState().sessions[0];
    expect(session.history.some(h => h.type === 'system' && h.content === '✦ che file ci sono in questa cartella?')).toBe(true);
    expect(session.history.some(h => h.type === 'ai' && h.content === 'Il file Makefile è grande 363B.')).toBe(true);
  });

  it('routes a local-file question through the registered read tool and displays its evidence', async () => {
    const mockProvider: AIProvider = {
      async *streamChat() { yield 'unused'; },
      async *streamWithTools(_messages, tools) {
        const readFile = tools['fs__read_file'] as unknown as { execute(input: unknown, options: unknown): Promise<unknown> };
        const output = await readFile.execute({ path: 'ROADMAP.md' }, {});
        yield { type: 'tool-call', name: 'fs__read_file', input: { path: 'ROADMAP.md' } };
        yield { type: 'tool-result', name: 'fs__read_file', output };
        yield { type: 'text', text: 'ROADMAP.md describes Lens goals (ROADMAP.md:1-2).' };
      },
      async listModels() { return []; }, async embed() { return []; },
    };
    vi.spyOn(ProviderModule, 'createProvider').mockReturnValue(mockProvider);
    testWorkspace = await mkdtemp(path.join(os.tmpdir(), 'lens-gpt-test-'));
    useAppStore.setState(state => ({ sessions: state.sessions.map((session, index) => index === 0 ? { ...session, cwd: testWorkspace } : session) }));
    await writeFile(path.join(testWorkspace, 'ROADMAP.md'), '# Lens goals\nNext steps.\n');

    await handleGpt('cosa contiene il file ROADMAP.md?', 'cosa contiene il file ROADMAP.md?', async () => null);

    const session = useAppStore.getState().sessions[0]!;
    expect(session.history.some(h => h.type === 'system' && h.content.includes('fs.read_file'))).toBe(true);
    expect(session.history.some(h => h.type === 'system' && h.content.includes('↳ fs.read_file · ROADMAP.md:1-3'))).toBe(true);
    expect(session.history.some(h => h.type === 'ai' && h.content.includes('Lens goals'))).toBe(true);
  });

  it('shows concise Git status and diff summaries in the agent history', async () => {
    testWorkspace = await mkdtemp(path.join(os.tmpdir(), 'lens-gpt-git-test-'));
    useAppStore.setState(state => ({ sessions: state.sessions.map(session => ({ ...session, cwd: testWorkspace })) }));
    const mockProvider: AIProvider = {
      async *streamChat() { yield ''; },
      async *streamWithTools(): AsyncGenerator<AgentProviderEvent> {
        yield { type: 'tool-result', name: 'git__status', output: { toolId: 'git.status', version: 1, data: { exitCode: 0, output: '## main\n M README.md\n?? notes.txt\n', truncated: false } } };
        yield { type: 'tool-result', name: 'git__diff', output: { toolId: 'git.diff', version: 1, data: { exitCode: 0, output: 'diff --git a/README.md b/README.md\n--- a/README.md\n+++ b/README.md\n@@ -1 +1 @@\n-old\n+new\n', truncated: false } } };
        yield { type: 'text', text: 'README.md is modified and notes.txt is untracked.' };
      },
      async listModels() { return []; }, async embed() { return []; },
    };
    vi.spyOn(ProviderModule, 'createProvider').mockReturnValue(mockProvider);

    await handleGpt('show Git status and diff', '/gpt show Git status and diff', async () => null);

    const history = useAppStore.getState().sessions[0]!.history;
    expect(history.some(item => item.type === 'system' && item.content === '↳ git.status · main; 2 changed path(s)'), JSON.stringify(history.map(item => item.content))).toBe(true);
    expect(history.some(item => item.type === 'system' && item.content === '↳ git.diff · 1 file(s), +1/-1 line(s)'), JSON.stringify(history.map(item => item.content))).toBe(true);
  });

  it('formats concise summaries for SPEC-109 and SPEC-110 workspace and SSH tools', () => {
    expect(
      summarizeWorkspaceToolResult('fs__read_many', {
        files: [
          { path: 'README.md', ok: true },
          { path: 'package.json', ok: true },
        ],
        truncated: false,
      })
    ).toBe('2/2 file(s) (README.md, package.json)');

    expect(
      summarizeWorkspaceToolResult('project__inspect', {
        projectName: 'lens',
        projectTypes: ['node', 'typescript'],
        scripts: ['build', 'test', 'lint'],
      })
    ).toBe('lens (node/typescript · 3 script(s))');

    expect(
      summarizeWorkspaceToolResult('test__discover', {
        candidates: [{ command: 'npm test', source: 'package.json#scripts.test' }],
        otherScripts: ['build', 'lint'],
      })
    ).toBe('npm test (+2 script(s))');

    expect(
      summarizeWorkspaceToolResult('git__log', {
        exitCode: 0,
        output: 'abc1234\t2026-11-12\tfeat: add tools\ndef5678\t2026-11-11\tfix: settings\n',
        truncated: false,
      })
    ).toBe('2 commit(s)');

    expect(
      summarizeWorkspaceToolResult('ssh__list_hosts', {
        hosts: [{ alias: 'parmenide', user: 'gianluca', port: 22 }],
      })
    ).toBe('1 host(s): parmenide');

    expect(
      summarizeWorkspaceToolResult('ssh__inspect_host', {
        host: 'parmenide',
        inspection: 'system',
        exitCode: 0,
        output: 'parmenide\nDarwin arm64\n',
        truncated: false,
        timedOut: false,
        cancelled: false,
      })
    ).toBe('parmenide (system) · ok (exit 0)');
  });

  it('fits qwen3.5:9b-mlx requests within the 3800-token agent budget even when project-analyzer and shell history are active', async () => {
    const hadPlugin = Boolean(pluginRegistry.getPlugin(projectAnalyzerPlugin.name));
    if (!hadPlugin) pluginRegistry.register(projectAnalyzerPlugin);
    try {
      useAppStore.setState(state => ({
        provider: 'Ollama',
        model: 'qwen3.5:9b-mlx',
        sessions: state.sessions.map((s, idx) =>
          idx === 0
            ? {
                ...s,
                cwd: process.cwd(),
                history: Array.from({ length: 10 }, (_, i) => ({
                  id: `h-${i}`,
                  type: 'shell' as const,
                  command: `ls -la dir-${i}`,
                  content: 'line '.repeat(200),
                  timestamp: Date.now(),
                })),
              }
            : s,
        ),
      }));

      const mockProvider: AIProvider = {
        async *streamChat() { yield ''; },
        async *streamWithTools(messages, tools): AsyncGenerator<AgentProviderEvent> {
          const systemText = messages
            .filter(m => m.role === 'system')
            .map(m => (typeof m.content === 'string' ? m.content : JSON.stringify(m.content)))
            .join('\n\n');
          const readFile = tools['fs__read_file'] as unknown as { execute(input: unknown, options: unknown): Promise<unknown> };
          const pkgOut = await readFile.execute({ path: 'package.json' }, {});
          const tsOut = await readFile.execute({ path: 'tsconfig.json' }, {});
          yield { type: 'tool-call', name: 'fs__read_file', input: { path: 'package.json' } };
          yield { type: 'tool-call', name: 'fs__read_file', input: { path: 'tsconfig.json' } };
          yield { type: 'tool-result', name: 'fs__read_file', output: pkgOut };
          yield { type: 'tool-result', name: 'fs__read_file', output: tsOut };

          const { estimateInputTokens, fitModelMessagesToBudget } = await import('../../ai/contextBudget.js');
          const stepMessages = [
            ...messages.filter(m => m.role !== 'system'),
            {
              role: 'assistant',
              content: [
                { type: 'tool-call', toolCallId: 'c1', toolName: 'fs__read_file', input: { path: 'package.json' } },
                { type: 'tool-call', toolCallId: 'c2', toolName: 'fs__read_file', input: { path: 'tsconfig.json' } },
              ],
            },
            {
              role: 'tool',
              content: [
                { type: 'tool-result', toolCallId: 'c1', toolName: 'fs__read_file', output: pkgOut },
                { type: 'tool-result', toolCallId: 'c2', toolName: 'fs__read_file', output: tsOut },
              ],
            },
          ];
          const reserve = 700 + estimateInputTokens([{ role: 'system', content: systemText }]);
          fitModelMessagesToBudget(stepMessages, 'qwen3.5:9b-mlx', reserve);

          yield { type: 'text', text: 'Confronto completato tra package.json e tsconfig.json.' };
        },
        async listModels() { return []; },
        async embed() { return []; },
      };
      vi.spyOn(ProviderModule, 'createProvider').mockReturnValue(mockProvider);

      await handleGpt(
        'ispeziona questo progetto e confronta package.json con tsconfig.json',
        'ispeziona questo progetto e confronta package.json con tsconfig.json',
        async () => null,
      );

      const history = useAppStore.getState().sessions[0]!.history;
      expect(history.some(h => h.type === 'system' && h.content.includes('exceed the 3800-token input budget'))).toBe(false);
      expect(history.some(h => h.type === 'ai' && h.content.includes('Confronto completato'))).toBe(true);
    } finally {
      if (!hadPlugin) pluginRegistry.unregister(projectAnalyzerPlugin.name);
    }
  });

  it('falls back to rendering prose in history when auto-translation returns plain text', async () => {
    const mockProvider: AIProvider = {
      async *streamChat() {
        yield 'Puoi usare find . -size +10M';
      },
      async listModels() {
        return [];
      },
      async embed() {
        return [];
      },
    };
    vi.spyOn(ProviderModule, 'createProvider').mockReturnValue(mockProvider);

    await handleGpt('trova file grandi', 'trova file grandi');

    const session = useAppStore.getState().sessions[0];
    expect(session.history.some(h => h.type === 'ai' && h.content === 'Puoi usare find . -size +10M')).toBe(true);
  });

  it('records a visible error entry when the AI provider throws', async () => {
    const mockProvider: AIProvider = {
      async *streamChat() {
        throw new Error('AI request failed (ollama @ http://127.0.0.1:8000): connect ECONNREFUSED 127.0.0.1:8000');
      },
      async listModels() {
        return [];
      },
      async embed() {
        return [];
      },
    };
    vi.spyOn(ProviderModule, 'createProvider').mockReturnValue(mockProvider);

    await handleGpt('che file ci sono?', 'che file ci sono?');

    const session = useAppStore.getState().sessions[0];
    expect(session.history.some(h => h.type === 'system' && h.content.includes('connect ECONNREFUSED 127.0.0.1:8000'))).toBe(true);
  });
});
