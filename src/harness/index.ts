import { Orchestrator, EventLog, EMPTY_BUDGET, type BudgetState, type ProgressState } from './engine/index.js';
import { createLlmAdapter, getGoalInstructions } from './adapter.js';
import { runCommandExecutor, runCommandMetadata } from './shell-tool.js';
import type { AIProvider } from '../ai/Provider.js';
import { createWorkspaceToolRegistry } from '../agent/filesystemTools.js';
import { z } from 'zod';

export interface GoalRunOptions {
  provider: AIProvider;
  /** Trusted repo directory used to resolve project-local policy and commands. */
  cwd?: string;
  budgets?: Partial<BudgetState>;
  signal?: AbortSignal;
  /** SPEC-105/106: per-turn progress callback (live progress streaming). */
  onTurn?: (progress: ProgressState) => void;
}

/**
 * Builds a Lens Harriet orchestrator with the policy-checked shell tool and
 * the shared, read-only workspace tool registry (SPEC-101/102/108).
 */
export function createGoalOrchestrator(opts: GoalRunOptions): Orchestrator {
  const filesystemRegistry = createWorkspaceToolRegistry({ cwd: opts.cwd ?? process.cwd() });
  const filesystemSession = filesystemRegistry.createExecutionSession({ cwd: opts.cwd ?? process.cwd(), signal: opts.signal });
  const filesystemDefinitions = filesystemRegistry.listEnabled();
  const toolMap = new Map<string, (args: Record<string, unknown>) => Promise<Record<string, unknown>>>([
    ['run_command', (args) => runCommandExecutor(args, opts.cwd, opts.signal)],
  ]);
  const metadataMap = new Map<string, import('./engine/index.js').ToolMetadata>([
    ['run_command', runCommandMetadata({ cwd: opts.cwd })],
  ]);
  for (const definition of filesystemDefinitions) {
    const inputSchema = z.toJSONSchema(definition.inputSchema) as Record<string, unknown>;
    const outputSchema = z.toJSONSchema(z.object({
      toolId: z.literal(definition.id), version: z.literal(definition.version), data: definition.outputSchema,
    }).strict()) as Record<string, unknown>;
    toolMap.set(definition.id, args => filesystemSession.execute(definition.id, args));
    metadataMap.set(definition.id, {
      name: definition.id,
      inputSchema,
      outputSchema,
      produces: [`${definition.id}.data`],
      enables: [],
      idempotent: true,
      policyTags: ['read-only', 'workspace'],
    });
  }
  return new Orchestrator({
    llm: createLlmAdapter(opts.provider, `${getGoalInstructions()}\n\nWorkspace read tools:\n${filesystemDefinitions.map(definition => `- ${definition.id}: ${definition.description}; verified output fact: ${definition.id}.data`).join('\n')}\nThese are read-only and confined to the trusted request CWD.`, opts.signal),
    log: new EventLog(),
    tools: toolMap,
    toolMetadata: metadataMap,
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
    onTurn: opts.onTurn ? (progress, _state) => opts.onTurn?.(progress) : undefined,
  });
}
