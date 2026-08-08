import { Orchestrator, EventLog, EMPTY_BUDGET, type BudgetState, type ProgressState } from 'harness';
import { createLlmAdapter, LENS_GOAL_INSTRUCTIONS } from './adapter.js';
import { runCommandExecutor, runCommandMetadata } from './shell-tool.js';
import type { AIProvider } from '../ai/Provider.js';

export interface GoalRunOptions {
  provider: AIProvider;
  budgets?: Partial<BudgetState>;
  /** SPEC-105/106: per-turn progress callback (live progress streaming). */
  onTurn?: (progress: ProgressState) => void;
}

/**
 * Builds a lens-ready harness Orchestrator: run_command tool + LLM adapter
 * with the lens goal instructions (SPEC-101/102).
 */
export function createGoalOrchestrator(opts: GoalRunOptions): Orchestrator {
  return new Orchestrator({
    llm: createLlmAdapter(opts.provider, LENS_GOAL_INSTRUCTIONS),
    log: new EventLog(),
    tools: new Map([['run_command', runCommandExecutor]]),
    toolMetadata: new Map([['run_command', runCommandMetadata()]]),
    budgets: {
      ...EMPTY_BUDGET,
      modelTurnsRemaining: 10,
      toolCallsRemaining: 20,
      repairAttemptsRemaining: 2,
      recoveryAttemptsRemaining: 1,
      // Wall-time must tolerate self-hosted LLM latency (parmenide oMLX: first
      // response can take >100s on 24B models) — turn/cost budgets bound cost.
      maxWallTimeMs: 600_000,
      sameFailureLimit: 3,
      ...opts.budgets,
    },
    onTurn: opts.onTurn ? (progress, state) => opts.onTurn?.(progress) : undefined,
  });
}
