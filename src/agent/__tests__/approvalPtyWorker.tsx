import React from 'react';
import { render } from 'ink';
import { GhostPrompt } from '../../ui/GhostPrompt.js';
import { InputEngine } from '../../engine/InputEngine.js';
import { handleSubmit } from '../../handlers/commandHandler.js';
import type { CommandHandlerDeps } from '../../handlers/commandHandler.js';
import { requestAgentApproval } from '../ApprovalGate.js';
import { useAppStore } from '../../store/index.js';

const sessionId = 'approval-pty-session';
useAppStore.setState({
  activeSessionId: sessionId,
  cwd: process.cwd(),
  sessions: [{ id: sessionId, name: 'zsh', cwd: process.cwd(), history: [], isShellBusy: false, shellPrompt: '' }],
});

const shell = {
  write(value: string) { process.stdout.write(`__SHELL_WRITE__${value}__\n`); },
  sendSignal() {},
};
const dependencies = {
  shellsRef: { current: new Map([[sessionId, shell]]) },
  lastShellCmdRef: { current: null },
} as unknown as CommandHandlerDeps;
const engine = new InputEngine({ historySource: () => [] });
const approval = requestAgentApproval(sessionId, {
  toolId: 'fs.apply_patch',
  summary: 'Apply patch to synthetic.txt',
  preview: '--- a/synthetic.txt\n+++ b/synthetic.txt\n-old\n+new',
});
const preview = useAppStore.getState().sessions[0]?.history.at(-1)?.content ?? '';

const app = render(
  <GhostPrompt
    engine={engine}
    onAction={actions => {
      for (const action of actions) {
        if (action.type === 'submit') void handleSubmit(action.text, dependencies);
      }
    }}
  />,
);
process.stdout.write(`__PREVIEW__${preview.replaceAll('\n', '|')}__\n`);
setTimeout(() => process.stdout.write('__READY__\n'), 100);

void approval.then(approved => {
  process.stdout.write(`__APPROVAL_RESULT__${approved ? 'approved' : 'declined'}__\n`);
  app.unmount();
  setTimeout(() => process.exit(0), 20);
});
