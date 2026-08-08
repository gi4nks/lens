import { createProvider, resolveProviderEndpoint } from '../ai/Provider.js';
import { createGoalOrchestrator } from '../harness/index.js';
import type { ProgressState } from 'harness';

export interface DaemonProviderConfig {
  provider: string;
  model: string;
  apiKey: string;
  ollamaUrl: string;
  omlxUrl: string;
  opencodeUrl: string;
}

export interface GoalRunResult {
  status: 'DONE' | 'ESCALATED' | 'ABORTED';
  reason?: string;
  intentReason?: string;
  satisfiedGoals: string[];
}

export interface GoalEvents {
  onProgress?: (p: { executionId: string; status: ProgressState['status']; score: number }) => void;
}

/**
 * SPEC-106: runs a harness goal inside the daemon. Streams per-turn progress
 * via the harness onTurn callback; returns the terminal outcome.
 * v1: escalations terminate the run (intent delivered, no interactive resume —
 * the USER_RESPONSE pause is a documented follow-up).
 */
export async function runGoal(
  query: string,
  config: DaemonProviderConfig,
  events: GoalEvents = {},
): Promise<GoalRunResult> {
  const provider = createProvider(config.provider, {
    model: config.model,
    apiKey: config.apiKey,
    endpoint: resolveProviderEndpoint(config.provider, config),
  });

  const orchestrator = createGoalOrchestrator({
    provider,
    onTurn: (progress) => {
      events.onProgress?.({ executionId: 'daemon-goal', status: progress.status, score: progress.score });
    },
  });

  const outcome = await orchestrator.runTurn({ goal: query, cwd: process.cwd() });

  if (outcome.status === 'DONE') {
    return { status: 'DONE', satisfiedGoals: outcome.state.satisfiedGoals };
  }
  if (outcome.status === 'ESCALATED') {
    return {
      status: 'ESCALATED',
      reason: outcome.intent.purpose,
      intentReason: outcome.intent.reason,
      satisfiedGoals: outcome.state.satisfiedGoals,
    };
  }
  return { status: 'ABORTED', reason: outcome.reason, satisfiedGoals: outcome.state.satisfiedGoals };
}
