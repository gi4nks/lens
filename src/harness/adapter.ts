import type { LlmInterface, LlmProposal } from './engine/index.js';
import { parseProposal, PROPOSAL_INSTRUCTIONS } from './engine/index.js';
import type { AIProvider } from '../ai/Provider.js';
import { DEFAULT_SYSTEM_PROMPTS, getSystemPrompt } from '../ai/systemPrompts.js';

/**
 * Lens-specific instructions appended to the harness proposal instructions.
 * Tells the model which tools exist, which fact keys they produce, and to
 * start with a goal_spec (SPEC-101/102).
 */
export const LENS_GOAL_INSTRUCTIONS = DEFAULT_SYSTEM_PROMPTS.goal_executor;

export function getGoalInstructions(): string {
  return getSystemPrompt('goal_executor');
}

export function createLlmAdapter(provider: AIProvider, extraInstructions = '', runSignal?: AbortSignal): LlmInterface {
  const instructions = extraInstructions
    ? `${PROPOSAL_INSTRUCTIONS}\n\n${extraInstructions}`
    : PROPOSAL_INSTRUCTIONS;

  return {
    async plan(context: string, options?: { signal?: AbortSignal }): Promise<LlmProposal> {
      if (runSignal?.aborted) throw new Error('Goal cancelled');
      const signal = runSignal && options?.signal
        ? AbortSignal.any([runSignal, options.signal])
        : runSignal ?? options?.signal;
      // Harness proposals are short JSON — collect the streaming provider
      // response into a single string and parse it (SPEC-101 §4.3).
      const stream = provider.streamChat([
        { role: 'system', content: instructions },
        { role: 'user', content: context },
      ], { signal });
      let full = '';
      for await (const chunk of stream) full += chunk;
      return parseProposal(full);
    },
  };
}
