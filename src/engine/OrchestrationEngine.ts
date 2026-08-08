import { OrchestrationItem } from '../store/index.js';

/**
 * Orchestration Engine - executes multi-step command plans from AI responses.
 *
 * When an AI response contains JSON with "orchestration_plan": [{"cmd": "cmd1", "explanation": "..."}, ...],
 * this engine executes the commands sequentially with error handling.
 */

export interface OrchestrationPlan {
  orchestration_plan: string[] | OrchestrationItem[];
}

export class OrchestrationEngine {
  /**
   * Try to extract an orchestration plan from AI response text.
   * Looks for JSON block with "orchestration_plan" key.
   */
  static extractPlan(responseText: string): OrchestrationItem[] | null {
    // 1. Try JSON extraction first (most precise)
    try {
      // Find JSON block with orchestration_plan key (look for balanced braces or just the block)
      const jsonRegex = /\{[\s\S]*"orchestration_plan"[\s\S]*\}/;
      const jsonMatch = responseText.match(jsonRegex);
      if (jsonMatch) {
        const obj = JSON.parse(jsonMatch[0]);
        if (Array.isArray(obj.orchestration_plan)) {
          return obj.orchestration_plan.map((item: string | { cmd?: string; explanation?: string }): OrchestrationItem | null => {
            if (typeof item === 'string') {
              return { cmd: item.trim(), explanation: 'Standard step' };
            } else if (item && typeof item === 'object' && item.cmd) {
              return { 
                cmd: String(item.cmd).trim(), 
                explanation: String(item.explanation || 'Step description').trim() 
              };
            }
            return null;
          }).filter((i: OrchestrationItem | null): i is OrchestrationItem => i !== null && i.cmd.length > 0);
        }
      }
    } catch {
      // JSON parsing failed, fallback to code blocks
    }

    // 2. Fallback: extract commands from markdown code blocks (```bash or ```)
    const codeBlockRegex = /```(?:bash|sh|zsh)?\n([\s\S]*?)```/g;
    const items: OrchestrationItem[] = [];
    let match;
    while ((match = codeBlockRegex.exec(responseText)) !== null) {
      const blockContent = match[1].trim();
      // Split by newline and add each non-empty line as a command
      const lines = blockContent.split('\n').map(l => l.trim()).filter(l => l.length > 0 && !l.startsWith('#'));
      lines.forEach(l => items.push({ cmd: l, explanation: 'Manual step' }));
    }

    return items.length > 0 ? items : null;
  }

  /**
   * Execute a plan of commands sequentially.
   * Yields { command, status, message } for each step.
   */
  static async *executePlan(
    plan: OrchestrationItem[],
    executor: (cmd: string) => Promise<{ exitCode: number; output: string }>
  ): AsyncGenerator<{ command: string; exitCode: number; output: string }> {
    for (const item of plan) {
      const result = await executor(item.cmd);
      yield { command: item.cmd, ...result };
      // Stop on first error
      if (result.exitCode !== 0) {
        break;
      }
    }
  }
}
