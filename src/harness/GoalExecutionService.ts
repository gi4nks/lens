import type { AIProvider } from '../ai/Provider.js';
import { createGoalOrchestrator } from './index.js';
import type { BudgetState, ProgressState, ResumeExecution } from './engine/index.js';

export interface GoalExecutionServiceOptions {
  provider: AIProvider;
  /** Working directory shared by command execution and project policy lookup. */
  cwd: string;
  budgets?: Partial<BudgetState>;
  onTurn?: (progress: ProgressState) => void;
  signal?: AbortSignal;
  executionId?: string;
}

/** Shared entry point for interactive goal and repair runs. */
export function createGoalExecutionService(options: GoalExecutionServiceOptions) {
  const run = () => createGoalOrchestrator({
    provider: options.provider,
    cwd: options.cwd,
    budgets: options.budgets,
    onTurn: options.onTurn,
    signal: options.signal,
  });

  return {
    runGoal(query: string, resume?: ResumeExecution) {
      return run().runTurn({ goal: query, cwd: options.cwd }, resume, options.executionId);
    },
    repairCommand(command: string, output: string) {
      return run().runTurn({
        task: 'fix',
        failed_command: command,
        failure_output: output.slice(-2000),
      });
    },
  };
}
