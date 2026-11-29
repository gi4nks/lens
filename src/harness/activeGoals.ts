import { goalRunStore } from '../daemon/GoalRunStore.js';

const activeGoals = new Map<string, { controller: AbortController; executionId: string }>();

export function registerActiveGoal(sessionId: string, controller: AbortController, executionId: string): (() => void) | null {
  const existing = activeGoals.get(sessionId);
  if (existing && !existing.controller.signal.aborted) return null;
  activeGoals.set(sessionId, { controller, executionId });
  return () => {
    if (activeGoals.get(sessionId)?.controller === controller) activeGoals.delete(sessionId);
  };
}

export function cancelActiveGoal(
  sessionId: string,
  persistCancellation: (executionId: string, reason: string) => void = (executionId, reason) => {
    const record = goalRunStore.get(executionId);
    if (record && (record.status === 'queued' || record.status === 'running')) {
      goalRunStore.update(executionId, { status: 'cancelled', reason, checkpoint: undefined });
    }
  },
): boolean {
  const active = activeGoals.get(sessionId);
  if (!active || active.controller.signal.aborted) return false;
  const reason = 'Cancelled by user';
  // Cancellation must reach the provider/process tree even if the metadata
  // store is unavailable. The run's finalizer will make one more attempt to
  // persist its terminal state.
  active.controller.abort(new Error(reason));
  try { persistCancellation(active.executionId, reason); } catch { /* persistence is best effort on this synchronous path */ }
  return true;
}

export function cancelAllActiveGoals(): void {
  for (const sessionId of activeGoals.keys()) cancelActiveGoal(sessionId);
}
