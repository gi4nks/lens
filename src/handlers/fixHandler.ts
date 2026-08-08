import { historyManager } from '../history/HistoryManager.js';
import { createProvider, resolveProviderEndpoint } from '../ai/Provider.js';
import { useAppStore } from '../store/index.js';
import { createGoalOrchestrator } from '../harness/index.js';
import { renderOutcome } from '../harness/outcome-view.js';
import { lensDB } from '../db/LensDB.js';

/**
 * /fix (SPEC-104): rewired onto the harness REPAIR loop.
 *
 * The last failed command + its captured output seed a one-shot harness session;
 * the model proposes a goal (run_command.exit_code == 0) and corrected commands.
 * The harness validates (schema + safety policy), executes, and verifies success
 * with predicates — no more unbudgeted free-text LLM calls per failure, and
 * dangerous "fixes" are blocked by the SPEC-103 policy gate.
 *
 * On DONE the successful command is stored as the fix suggestion (F key) and
 * persisted to memory_entries.fix_command for future recall (SPEC-009).
 */
export async function handleFix(): Promise<void> {
  const store = useAppStore.getState();
  const records = historyManager.readLastN(20);
  const failed = [...records].reverse().find((r) => r.exitCode !== undefined && r.exitCode !== 0);

  if (!failed) {
    store.addHistory({ type: 'system', content: '[Fix] No failed command found in recent history' });
    return;
  }

  const failedCmd = failed.executedCommand || failed.userInput;
  const errorOutput = lensDB.lastOutput(failedCmd) ?? '';

  store.addCommandHistory('/fix');
  store.setIsThinking(true);
  store.addHistory({ type: 'system', content: `[Fix] 🔧 Repairing failed command: ${failedCmd}` });

  try {
    const provider = createProvider(store.provider, {
      model: store.model,
      apiKey: store.apiKeys[store.provider] || store.apiKeys[store.provider.toLowerCase()],
      endpoint: resolveProviderEndpoint(store.provider, store),
    });

    const orchestrator = createGoalOrchestrator({
      provider,
      budgets: {
        modelTurnsRemaining: 5,
        toolCallsRemaining: 8,
        repairAttemptsRemaining: 2,
        recoveryAttemptsRemaining: 1,
      },
    });

    const outcome = await orchestrator.runTurn({
      task: 'fix',
      failed_command: failedCmd,
      failure_output: errorOutput.slice(-2000),
    });

    renderOutcome(outcome, (e) => store.addHistory(e));

    if (outcome.status === 'DONE' && outcome.state.lastAction) {
      const fixCmd = (outcome.state.lastAction.arguments as Record<string, unknown>).cmd as string;
      store.setAiFixSuggestion(fixCmd);
      store.addHistory({ type: 'system', content: `[Fix] ✅ Suggested fix (F to apply): ${fixCmd}` });
      lensDB.saveMemory({
        command: failedCmd,
        error_output: errorOutput.slice(0, 2000),
        fix_command: fixCmd,
        cwd: store.sessions.find(s => s.id === store.activeSessionId)?.cwd ?? process.cwd(),
      });
    } else if (outcome.status === 'ESCALATED') {
      store.addHistory({
        type: 'system',
        content: `[Fix] Could not auto-fix (${outcome.intent.reason}): ${outcome.intent.purpose}`,
      });
    } else if (outcome.status === 'ABORTED') {
      store.addHistory({ type: 'system', content: `[Fix] Aborted: ${outcome.reason}` });
    }
  } catch (err: unknown) {
    store.addHistory({ type: 'system', content: `[Error] ${err instanceof Error ? err.message : String(err)}` });
  }

  store.setIsThinking(false);
}
