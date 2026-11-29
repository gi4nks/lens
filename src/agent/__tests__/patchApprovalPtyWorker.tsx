import React from 'react';
import { render } from 'ink';
import { GhostPrompt } from '../../ui/GhostPrompt.js';
import { InputEngine } from '../../engine/InputEngine.js';
import { handleSubmit } from '../../handlers/commandHandler.js';
import type { CommandHandlerDeps } from '../../handlers/commandHandler.js';
import { requestAgentApproval } from '../ApprovalGate.js';
import { runAgentTurn } from '../AgentRuntime.js';
import { useAppStore } from '../../store/index.js';
import type { AIProvider, AgentProviderEvent } from '../../ai/types.js';
import type { ModelMessage, ToolSet } from 'ai';

const sessionId = 'patch-approval-pty-session';
useAppStore.setState({
  activeSessionId: sessionId,
  cwd: process.cwd(),
  sessions: [{ id: sessionId, name: 'zsh', cwd: process.cwd(), history: [], isShellBusy: false, shellPrompt: '' }],
});

const shell = { write(value: string) { process.stdout.write(`__SHELL_WRITE__${value}__\n`); }, sendSignal() {} };
const dependencies = {
  shellsRef: { current: new Map([[sessionId, shell]]) },
  lastShellCmdRef: { current: null },
} as unknown as CommandHandlerDeps;
const engine = new InputEngine({ historySource: () => [] });

const provider = {
  async *streamChat() { yield ''; },
  async *streamWithTools(_messages: ModelMessage[], tools: ToolSet): AsyncGenerator<AgentProviderEvent> {
    const read = tools['fs__read_file'] as { execute(input: unknown, options: unknown): Promise<{ data: { path: string; sha256: string } }> };
    const readInput = { path: 'synthetic.txt' };
    const file = await read.execute(readInput, {});
    yield { type: 'tool-call', name: 'fs__read_file', input: readInput };
    yield { type: 'tool-result', name: 'fs__read_file', output: file };

    const patchInput = {
      path: 'synthetic.txt',
      expectedHash: file.data.sha256,
      patch: '--- synthetic.txt\n+++ synthetic.txt\n@@ -1 +1 @@\n-status=before\n+status=after\n',
    };
    yield { type: 'tool-call', name: 'fs__apply_patch', input: patchInput };
    const patch = tools['fs__apply_patch'] as { execute(input: unknown, options: unknown): Promise<unknown> };
    const result = await patch.execute(patchInput, {});
    yield { type: 'tool-result', name: 'fs__apply_patch', output: result };
    yield { type: 'text', text: 'Synthetic patch applied.' };
  },
  async embed() { return []; },
  async listModels() { return []; },
} as unknown as AIProvider;

const app = render(
  <GhostPrompt
    engine={engine}
    onAction={actions => {
      for (const action of actions) if (action.type === 'submit') void handleSubmit(action.text, dependencies);
    }}
  />,
);

const unsubscribe = useAppStore.subscribe(state => {
  const history = state.sessions.find(session => session.id === sessionId)?.history ?? [];
  const preview = history.find(item => item.type === 'system' && item.content.startsWith('[Approval]'))?.content;
  if (preview) process.stdout.write(`__APPROVAL_PREVIEW__${preview.replaceAll('\n', '|')}__\n`);
});

void runAgentTurn({
  provider,
  cwd: process.cwd(),
  messages: [{ role: 'user', content: 'Change status=before to status=after in synthetic.txt.' }],
  requestApproval: request => requestAgentApproval(sessionId, request),
}).then(async answer => {
  const content = await import('node:fs/promises').then(({ readFile }) => readFile('synthetic.txt', 'utf8'));
  process.stdout.write(`__RUN_DONE__${JSON.stringify({ answer, content })}__\n`);
  unsubscribe();
  app.unmount();
  setTimeout(() => process.exit(0), 20);
}).catch(error => {
  process.stdout.write(`__RUN_ERROR__${error instanceof Error ? error.message : String(error)}__\n`);
  unsubscribe();
  app.unmount();
  setTimeout(() => process.exit(1), 20);
});

setTimeout(() => process.stdout.write('__READY__\n'), 150);
