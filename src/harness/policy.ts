import type { ValidationResult } from 'harness';
import { safetyChecker } from '../safety/SafetyChecker.js';

/**
 * SPEC-103: lens policy plugin — maps the SafetyChecker rules (builtin + custom,
 * SPEC-006) onto the harness ToolMetadata.policyCheck contract. Any dangerous
 * command is blocked BEFORE execution with a "disallowed" violation, so the
 * harness routes it through the POLICY_VIOLATION path (REPAIR feedback to the
 * LLM, escalation when the repair budget is exhausted).
 *
 * v1: both disallowed and confirmable rules hard-block (no interactive
 * confirmation — the harness loop is synchronous; the daemon-hosted
 * orchestrator SPEC-106 will add the USER_RESPONSE pause).
 */
export function createPolicyCheck(): (args: Record<string, unknown>) => ValidationResult | null {
  return (args) => {
    const cmd = typeof args.cmd === 'string' ? args.cmd : '';
    const result = safetyChecker.check(cmd);
    if (!result.isDangerous) return null;
    return {
      ok: false,
      violations: [
        {
          path: 'cmd',
          message: 'disallowed',
          expected: 'a command that does not match safety rules',
          actual: cmd,
        },
      ],
    };
  };
}
