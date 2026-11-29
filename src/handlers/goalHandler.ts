import { createProvider, resolveProviderEndpoint } from '../ai/Provider.js';
import { createGoalExecutionService } from '../harness/GoalExecutionService.js';
import { renderOutcome } from '../harness/outcome-view.js';
import { useAppStore } from '../store/index.js';
import type { HistoryEntry } from '../store/index.js';
import { registerActiveGoal } from '../harness/activeGoals.js';
import { randomUUID } from 'node:crypto';
import { goalRunStore } from '../daemon/GoalRunStore.js';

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
export async function handleGoal(
  query: string,
  addHistory: AddHistory,
  resume?: { executionId: string; response: string },
): Promise<void> {
  const store = useAppStore.getState();
  const sessionId = store.activeSessionId;
  const priorRun = resume ? goalRunStore.get(resume.executionId) : null;
  if (resume && (!priorRun || priorRun.owner !== 'tui' || priorRun.status !== 'waiting-for-user' || !priorRun.checkpoint)) {
    addHistory({ type: 'system', content: `[Goal] Cannot resume ${resume.executionId}: no resumable TUI checkpoint is available` });
    return;
  }
  if (resume && resume.response.length > 10_000) {
    addHistory({ type: 'system', content: '[Goal] Resume response must be 10,000 characters or fewer' });
    return;
  }
  const goalQuery = priorRun?.query ?? query;
  const cwd = priorRun?.cwd ?? store.sessions.find(s => s.id === sessionId)?.cwd ?? process.cwd();
  const controller = new AbortController();
  const executionId = priorRun?.executionId ?? randomUUID();
  const unregisterGoal = registerActiveGoal(sessionId, controller, executionId);
  if (!unregisterGoal) {
    addHistory({ type: 'system', content: '[Goal] A goal is already running in this tab' });
    return;
  }
  store.setIsThinking(true);
  store.setHarnessState({ activeGoal: true });
  addHistory({ type: 'system', content: resume
    ? `[Goal] ↻ Resuming ${executionId}: ${resume.response}`
    : `[Goal] 🎯 ${query}` });

  try {
    goalRunStore.recoverInterrupted('tui');
    if (!priorRun) {
      goalRunStore.create({
        executionId, owner: 'tui', pid: process.pid, query: goalQuery, cwd, status: 'queued',
        provider: store.provider, model: store.model,
      });
    }
    const providerName = priorRun?.provider ?? store.provider;
    const modelName = priorRun?.model ?? store.model;
    goalRunStore.update(executionId, { status: 'running', pid: process.pid, checkpoint: undefined });
    const provider = createProvider(providerName, {
      model: modelName,
      apiKey: store.apiKeys[providerName] || store.apiKeys[providerName.toLowerCase()],
      endpoint: resolveProviderEndpoint(providerName, store),
    });
    const execution = createGoalExecutionService({
      provider,
      cwd,
      executionId,
      signal: controller.signal,
      onTurn: (progress) => {
        goalRunStore.update(executionId, { status: 'running', progress: { status: progress.status, score: progress.score } });
        addHistory({ type: 'system', content: `[Progress] ${progress.status} (score ${progress.score.toFixed(2)})` });
      },
    });
    const outcome = await execution.runGoal(goalQuery, priorRun?.checkpoint && resume
      ? { checkpoint: priorRun.checkpoint, response: resume.response }
      : undefined);

    if (controller.signal.aborted) {
      goalRunStore.update(executionId, { status: 'cancelled', reason: 'Cancelled by user', checkpoint: undefined });
      addHistory({ type: 'system', content: '[Goal] Cancelled by user' });
      return;
    }

    const lastOutput = typeof outcome.state.facts['run_command.output']?.value === 'string'
      ? outcome.state.facts['run_command.output'].value as string
      : undefined;
    const policyTraces = outcome.traces
      ? outcome.traces.filter(t => t.phase === 'POLICY_VIOLATION' || t.phase === 'VALIDATION_FAILED' || t.phase === 'GOAL_SPEC_REJECTED')
      : undefined;

    goalRunStore.update(executionId, {
      status: outcome.status === 'DONE' ? 'completed' : outcome.status === 'ESCALATED' ? 'waiting-for-user' : 'failed',
      satisfiedGoals: outcome.state.satisfiedGoals,
      ...(outcome.state.lastAction ? { lastTool: outcome.state.lastAction.tool } : {}),
      ...(typeof outcome.state.facts['run_command.exit_code']?.value === 'number' ? { exitCode: outcome.state.facts['run_command.exit_code'].value as number } : {}),
      ...(lastOutput !== undefined ? { lastOutput } : {}),
      ...(outcome.events?.length ? { events: [...outcome.events] } : {}),
      ...(policyTraces?.length ? { policyTraces } : {}),
      ...(outcome.status === 'ESCALATED' ? { reason: outcome.intent.purpose, intentReason: outcome.intent.reason } : {}),
      ...(outcome.status === 'ABORTED' ? { reason: outcome.reason } : {}),
      checkpoint: outcome.status === 'ESCALATED' ? outcome.checkpoint : undefined,
    });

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
    if (controller.signal.aborted) {
      const current = goalRunStore.get(executionId);
      if (current && (current.status === 'queued' || current.status === 'running')) {
        goalRunStore.update(executionId, { status: 'cancelled', reason: 'Cancelled by user', checkpoint: undefined });
      }
      addHistory({ type: 'system', content: '[Goal] Cancelled by user' });
    } else {
      const current = goalRunStore.get(executionId);
      if (current && (current.status === 'queued' || current.status === 'running')) {
        goalRunStore.update(executionId, { status: 'failed', reason: err instanceof Error ? err.message : String(err) });
      }
      addHistory({ type: 'system', content: `[Error] ${err instanceof Error ? err.message : String(err)}` });
    }
  } finally {
    unregisterGoal();
    store.setHarnessState({ activeGoal: false });
    store.setIsThinking(false);
    useAppStore.setState({ input: '' });
  }
}
