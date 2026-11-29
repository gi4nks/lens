import { randomUUID } from 'crypto';
import { createProvider, resolveProviderEndpoint } from '../ai/Provider.js';
import { createGoalExecutionService } from '../harness/GoalExecutionService.js';
import type { ExecutionCheckpoint, HarnessEvent, ProgressState, ResumeExecution, TraceEvent } from '../harness/engine/index.js';

export interface DaemonProviderConfig {
  provider: string;
  model: string;
  apiKey: string;
  ollamaUrl: string;
  omlxUrl: string;
  opencodeUrl: string;
}

export interface GoalRunResult {
  executionId: string;
  status: 'DONE' | 'ESCALATED' | 'ABORTED';
  reason?: string;
  intentReason?: string;
  satisfiedGoals: string[];
  lastTool?: string;
  exitCode?: number;
  lastOutput?: string;
  events?: HarnessEvent[];
  policyTraces?: TraceEvent[];
  checkpoint?: ExecutionCheckpoint;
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
  cwd = process.cwd(),
  signal?: AbortSignal,
  executionId: string = randomUUID(),
  resume?: ResumeExecution,
): Promise<GoalRunResult> {
  const provider = createProvider(config.provider, {
    model: config.model,
    apiKey: config.apiKey,
    endpoint: resolveProviderEndpoint(config.provider, config),
  });

  const execution = createGoalExecutionService({
    provider,
    cwd,
    signal,
    executionId,
    onTurn: (progress) => {
      events.onProgress?.({ executionId, status: progress.status, score: progress.score });
    },
  });

  let outcome;
  try {
    outcome = await execution.runGoal(query, resume);
  } catch (error) {
    if (signal?.aborted) {
      return { executionId, status: 'ABORTED', reason: 'cancelled by client disconnect', satisfiedGoals: [] };
    }
    throw error;
  }

  if (signal?.aborted) {
    return { executionId, status: 'ABORTED', reason: 'cancelled by client disconnect', satisfiedGoals: outcome.state.satisfiedGoals };
  }

  const lastOutput = typeof outcome.state.facts['run_command.output']?.value === 'string'
    ? outcome.state.facts['run_command.output'].value as string
    : undefined;
  const exitCode = typeof outcome.state.facts['run_command.exit_code']?.value === 'number'
    ? outcome.state.facts['run_command.exit_code'].value as number
    : undefined;
  const eventsList = outcome.events ? [...outcome.events] : undefined;
  const policyTraces = outcome.traces
    ? outcome.traces.filter(t => t.phase === 'POLICY_VIOLATION' || t.phase === 'VALIDATION_FAILED' || t.phase === 'GOAL_SPEC_REJECTED')
    : undefined;
  const commonObservability = {
    ...(outcome.state.lastAction ? { lastTool: outcome.state.lastAction.tool } : {}),
    ...(exitCode !== undefined ? { exitCode } : {}),
    ...(lastOutput !== undefined ? { lastOutput } : {}),
    ...(eventsList?.length ? { events: eventsList } : {}),
    ...(policyTraces?.length ? { policyTraces } : {}),
  };

  if (outcome.status === 'DONE') {
    return {
      executionId,
      status: 'DONE',
      satisfiedGoals: outcome.state.satisfiedGoals,
      ...commonObservability,
    };
  }
  if (outcome.status === 'ESCALATED') {
    return {
      executionId,
      status: 'ESCALATED',
      reason: outcome.intent.purpose,
      intentReason: outcome.intent.reason,
      satisfiedGoals: outcome.state.satisfiedGoals,
      ...commonObservability,
      checkpoint: outcome.checkpoint,
    };
  }
  return {
    executionId,
    status: 'ABORTED',
    reason: outcome.reason,
    satisfiedGoals: outcome.state.satisfiedGoals,
    ...commonObservability,
  };
}
