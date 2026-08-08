import type { LlmInterface, LlmProposal } from 'harness';
import { parseProposal, PROPOSAL_INSTRUCTIONS } from 'harness';
import type { AIProvider } from '../ai/Provider.js';

/**
 * Lens-specific instructions appended to the harness proposal instructions.
 * Tells the model which tools exist, which fact keys they produce, and to
 * start with a goal_spec (SPEC-101/102).
 */
export const LENS_GOAL_INSTRUCTIONS = `
Available tools:
- run_command: executes a shell command. args: { cmd: string, cwd?: string, timeoutMs?: number }.
  produces facts: run_command.exit_code (integer) and run_command.output (string).

Goal predicates:
- fact_equals on run_command.exit_code (e.g. { "op": "fact_equals", "fact": "run_command.exit_code", "value": 0 })
- fact_verified on run_command.output

Strategy: propose a goal_spec EXACTLY ONCE (first turn) to register the goal as
predicates over run_command.exit_code / run_command.output. After the goal is
registered, ONLY propose tool_call commands until the predicates are satisfied —
never propose goal_spec again. If a command fails, propose a corrected one.

Policy: dangerous commands (rm -rf, mkfs, dd, sudo, chmod -R 777, fork bombs, ...)
are BLOCKED by the safety policy and never execute. Never propose them — propose
safe alternatives.`;

export function createLlmAdapter(provider: AIProvider, extraInstructions = ''): LlmInterface {
  const instructions = extraInstructions
    ? `${PROPOSAL_INSTRUCTIONS}\n\n${extraInstructions}`
    : PROPOSAL_INSTRUCTIONS;

  return {
    async plan(context: string): Promise<LlmProposal> {
      // Harness proposals are short JSON — collect the streaming provider
      // response into a single string and parse it (SPEC-101 §4.3).
      const stream = provider.streamChat([
        { role: 'system', content: instructions },
        { role: 'user', content: context },
      ]);
      let full = '';
      for await (const chunk of stream) full += chunk;
      return parseProposal(full);
    },
  };
}
