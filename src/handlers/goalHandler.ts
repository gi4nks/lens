import { createProvider, resolveProviderEndpoint } from '../ai/Provider.js';
import { createGoalOrchestrator } from '../harness/index.js';
import { renderOutcome } from '../harness/outcome-view.js';
import { useAppStore } from '../store/index.js';
import type { HistoryEntry } from '../store/index.js';

type AddHistory = (entry: Omit<HistoryEntry, 'id' | 'timestamp'>) => void;

/**
 * /goal handler (SPEC-102): compiles the user's natural-language goal into a
 * harness GoalSpec (first LLM turn), then runs the deterministic loop —
 * run_command tool calls validated, executed, verified by predicates, with
 * REPAIR/RECOVER/escalation — until DONE, ESCALATED or ABORTED.
 *
 * SPEC-105: surfaces harness progress/state into the store (harness slice) and
 * renders per-turn progress lines via the onTurn callback.
 */
export async function handleGoal(query: string, addHistory: AddHistory): Promise<void> {
  const store = useAppStore.getState();
  const cwd = store.sessions.find(s => s.id === store.activeSessionId)?.cwd || process.cwd();
  store.setIsThinking(true);
  store.setHarnessState({ activeGoal: true });
  addHistory({ type: 'system', content: `[Goal] 🎯 ${query}` });

  try {
    const provider = createProvider(store.provider, {
      model: store.model,
      apiKey: store.apiKeys[store.provider] || store.apiKeys[store.provider.toLowerCase()],
      endpoint: resolveProviderEndpoint(store.provider, store),
    });
    const orchestrator = createGoalOrchestrator({
      provider,
      onTurn: (progress) => {
        addHistory({ type: 'system', content: `[Progress] ${progress.status} (score ${progress.score.toFixed(2)})` });
      },
    });
    const outcome = await orchestrator.runTurn({ goal: query, cwd });

    // SPEC-105: store the final harness state for UI + prompt injection.
    store.setHarnessState({
      activeGoal: false,
      lastProgress: { status: outcome.state.progress.status, score: outcome.state.progress.score },
      satisfiedGoals: outcome.state.satisfiedGoals,
      missingGoals: outcome.state.missingGoals,
      recoveryLevel: outcome.state.recovery.level,
    });

    renderOutcome(outcome, addHistory);

    if (outcome.status === 'DONE') {
      const last = outcome.state.lastAction;
      if (last) {
        addHistory({ type: 'system', content: `[Goal] last action: ${last.tool} (exit ${JSON.stringify(outcome.state.facts['run_command.exit_code']?.value ?? 'n/a')})` });
      }
      const failures = outcome.state.failures;
      if (failures.length > 0) {
        addHistory({ type: 'system', content: `[Goal] failures along the way: ${failures.map(f => `${f.type}@${f.tool ?? '?'}`).join(', ')}` });
      }
    }
  } catch (err: unknown) {
    store.setHarnessState({ activeGoal: false });
    addHistory({ type: 'system', content: `[Error] ${err instanceof Error ? err.message : String(err)}` });
  }

  store.setIsThinking(false);
  useAppStore.setState({ input: '' });
}
