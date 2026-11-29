import type { InputEngine } from './InputEngine.js';

/** Import a command selected in another Lens view when returning to the prompt. */
export function syncStagedPromptInput(engine: InputEngine, view: string, stagedInput: string): boolean {
  if (view !== 'shell' || stagedInput === engine.getSnapshot().input) return false;
  engine.setInput(stagedInput);
  return true;
}
