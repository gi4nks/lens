import { pluginRegistry } from '../plugins/PluginSystem.js';
import { commandRegistry } from '../modules/CommandRegistry.js';
import { ShellManager } from '../pty/ShellManager.js';
import { useAppStore } from '../store/index.js';
import { handleGpt, shouldRouteToAI } from './gptHandler.js';
import { cancelActiveGoal } from '../harness/activeGoals.js';
import { cancelAgentApproval, hasPendingAgentApproval, resolveAgentApproval } from '../agent/ApprovalGate.js';

export interface CommandHandlerDeps {
  shellsRef: React.MutableRefObject<Map<string, ShellManager>>;
  lastShellCmdRef: React.MutableRefObject<string | null>;
}

export function handleSignal(
  signal: string,
  shellsRef: React.MutableRefObject<Map<string, ShellManager>>,
  activeSessionId: string
) {
  if (cancelActiveGoal(activeSessionId)) {
    useAppStore.getState().addHistory({ type: 'system', content: '[Goal] Cancellation requested' });
    return;
  }
  if (hasPendingAgentApproval(activeSessionId)) cancelAgentApproval(activeSessionId);
  const shell = shellsRef.current.get(activeSessionId);
  if (shell) shell.sendSignal(signal);
}

export async function handleSubmit(
  cmd: string,
  deps: CommandHandlerDeps
): Promise<void> {
  const { shellsRef, lastShellCmdRef } = deps;
  const store = useAppStore.getState();
  const activeSession = store.sessions.find(s => s.id === store.activeSessionId) || store.sessions[0];

  if (hasPendingAgentApproval(store.activeSessionId)) {
    const answer = cmd.trim().toLowerCase();
    if (answer === 'y' || answer === 'n') resolveAgentApproval(store.activeSessionId, answer === 'y');
    else store.addHistory({ type: 'system', content: '[Approval] Reply y to apply the displayed patch or n to decline it.' });
    useAppStore.setState({ input: '' });
    return;
  }

  const normalizedCommand = cmd.trim();
  const isTabControl = /^\/tab(?:\s|$)/.test(normalizedCommand);
  if (!normalizedCommand || (activeSession.isShellBusy && !isTabControl)) return;
  const shell = shellsRef.current.get(store.activeSessionId);
  if (!shell) return;

  // ── Exit ───────────────────────────────────────────────────────────────────
  if (cmd.trim() === 'exit') {
    shell.write('\x04');
    setTimeout(() => process.exit(0), 500);
    return;
  }

  // ── Pending orchestration plan confirmation ────────────────────────────────
  if (store.pendingOrchestrationPlan) {
    const answer = cmd.trim().toLowerCase();
    if (answer === 'y') {
      const plan = [...store.pendingOrchestrationPlan];
      store.setPendingOrchestrationPlan(null);
      store.addHistory({ type: 'system', content: `[Orchestration] Starting ${plan.length} commands...` });

      for (const item of plan) {
        store.addHistory({ type: 'system', content: `  ❯ ${item.cmd}` });
        lastShellCmdRef.current = item.cmd;
        if (shell) {
          shell.write(item.cmd + '\r');
          await new Promise((r) => setTimeout(r, 1000));
        }
      }
      useAppStore.setState({ input: '' });
    } else if (answer === 'n') {
      store.addHistory({ type: 'system', content: '[Orchestration] Plan cancelled' });
      store.setPendingOrchestrationPlan(null);
      useAppStore.setState({ input: '' });
    }
    return;
  }

  // ── Pending safety check confirmation ──────────────────────────────────────
  if (store.pendingSafetyCheck) {
    const answer = cmd.trim().toLowerCase();
    if (answer === 'y') {
      lastShellCmdRef.current = store.pendingSafetyCheck.command;
      store.addCommandHistory(store.pendingSafetyCheck.command);
      store.addHistory({ type: 'system', content: `❯ ${store.pendingSafetyCheck.command}` });
      if (shell) {
        shell.write(store.pendingSafetyCheck.command + '\r');
      }
      store.setPendingSafetyCheck(null);
      useAppStore.setState({ input: '' });
    } else if (answer === 'n') {
      store.addHistory({ type: 'system', content: '[Safety] Command cancelled' });
      store.setPendingSafetyCheck(null);
      useAppStore.setState({ input: '' });
    }
    return;
  }

  // ── Slash Commands (all handled by registry) ───────────────────────────────
  if (cmd.startsWith('/')) {
    const parts = cmd.trim().split(/\s+/);
    const commandName = parts[0];
    const args = parts.slice(1);

    const slashCmd = commandRegistry.getCommand(commandName);
    if (slashCmd) {
      await slashCmd.execute({ args, raw: cmd, addHistory: store.addHistory });
      return;
    }

    store.addHistory({ type: 'system', content: `[Error] Unknown command: ${commandName}. Type /help for available commands.` });
    useAppStore.setState({ input: '' });
    return;
  }

  // ── AI / NLP gate ──────────────────────────────────────────────────────────
  if (await shouldRouteToAI(cmd)) {
    await handleGpt(cmd, cmd);
    return;
  }

  // ── Shell execution with plugin hooks ──────────────────────────────────────
  let expandedCmd = cmd;
  const pluginResult = pluginRegistry.dispatchCommand(cmd);
  if (pluginResult === null) {
    const pending = useAppStore.getState().pendingSafetyCheck;
    if (pending) {
      store.addHistory({
        type: 'system',
        content: `⚠️  Dangerous command: ${pending.reason}\nExecute anyway? (y/n)`,
      });
    } else {
      store.addHistory({ type: 'system', content: '[Plugin] Command blocked' });
    }
    useAppStore.setState({ input: '' });
    return;
  }
  if (pluginResult !== undefined) {
    expandedCmd = pluginResult;
  }

  lastShellCmdRef.current = expandedCmd;
  store.addCommandHistory(cmd);
  store.addHistory({ type: 'system', content: `❯ ${expandedCmd}` });
  if (shell) {
    shell.write(expandedCmd + '\r');
  }
}
