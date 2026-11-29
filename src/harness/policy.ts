import { evaluateTool, loadRuleConfig, resolveRuleSource } from 'harriet';
import type { ValidationResult } from './engine/index.js';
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
export interface PolicyCheckOptions {
  /** Trusted working directory of the Lens goal/fix run. */
  cwd?: string;
  /** Override the home directory when loading the global policy. */
  homeDir?: string;
  /** Injected policy source for tests and embedding. */
  rulesSource?: string;
}

function loadPolicyRules(options: PolicyCheckOptions) {
  const { rules, errors } = options.rulesSource === undefined
    ? loadRuleConfig({ cwd: options.cwd, homeDir: options.homeDir })
    : resolveRuleSource(options.rulesSource);
  if (errors.length > 0) throw new Error(`Invalid harriet policy: ${errors.join('; ')}`);
  return rules;
}

export function createPolicyCheck(options: PolicyCheckOptions = {}): (args: Record<string, unknown>) => ValidationResult | null {
  const rules = loadPolicyRules(options);
  return (args) => {
    const cmd = typeof args.cmd === 'string' ? args.cmd : '';
    const safety = safetyChecker.check(cmd);
    if (safety.isDangerous) {
      return {
        ok: false,
        violations: [{
          path: 'cmd',
          message: 'disallowed',
          expected: 'a command that does not match Lens safety rules',
          actual: `${cmd} (${safety.reason})`,
        }],
      };
    }

    const action = evaluateTool({ tool: 'Bash', args: { command: cmd } }, rules)
      .find((candidate) => candidate.kind === 'gate_deny' || candidate.kind === 'gate_rewrite');
    if (!action) return null;

    const policyReason = action.reason ?? (action.kind === 'gate_rewrite'
      ? 'The policy requires a rewritten command.'
      : `Blocked by policy rule ${action.ruleId}.`);
    return {
      ok: false,
      violations: [{
        path: 'cmd',
        message: 'disallowed',
        expected: 'a command allowed by Lens policy',
        actual: `${cmd} (${action.ruleId}: ${policyReason})`,
      }],
    };
  };
}
