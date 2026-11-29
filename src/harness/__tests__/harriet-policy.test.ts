import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, expect, it } from 'vitest';
import { DEFAULT_RULES_SOURCE } from 'harriet';
import { createPolicyCheck } from '../policy.js';

const policyResult = (source: string, cmd: string) => createPolicyCheck({ rulesSource: source })({ cmd });

describe('Lens Harriet policy bridge', () => {
  it('keeps Lens safety checks and applies built-in Harriet tool gates', () => {
    const check = createPolicyCheck({ rulesSource: DEFAULT_RULES_SOURCE });
    expect(check({ cmd: 'sudo echo unsafe' })?.violations[0]?.message).toBe('disallowed');
    expect(check({ cmd: 'git push --force' })?.violations[0]?.message).toBe('disallowed');
    expect(check({ cmd: 'git status' })).toBeNull();
  });

  it('extends built-ins with a user rule for proposed shell commands', () => {
    const source = `# extends: defaults
- id: deny-prod-deploy
  when: { tool: Bash, arg_match: "deploy-prod" }
  then: { action: gate_deny, reason: "Production deploy requires an operator" }
`;
    const result = policyResult(source, 'deploy-prod');
    expect(result?.ok).toBe(false);
    expect(result?.violations[0]?.actual).toContain('deny-prod-deploy');
  });

  it('rejects a malformed configured policy instead of silently ignoring it', () => {
    expect(() => createPolicyCheck({ rulesSource: '- id: incomplete\n  when: {' }))
      .toThrow(/Invalid harriet policy/);
  });

  it('layers global rules with the preferred project .harriet.yaml file', () => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-policy-'));
    const homeDir = path.join(root, 'home');
    const cwd = path.join(root, 'repo');
    const globalCommand = 'lens-global-policy-probe';
    const projectCommand = 'lens-project-policy-probe';
    const toRule = (id: string, command: string) => `- id: ${id}
  when: { tool: Bash, arg_match: "${command}" }
  then: { action: gate_deny, reason: "policy probe" }
`;

    try {
      fs.mkdirSync(path.join(homeDir, '.harriet'), { recursive: true });
      fs.mkdirSync(cwd, { recursive: true });
      fs.writeFileSync(path.join(homeDir, '.harriet', 'rules.yaml'), toRule('global-probe', globalCommand));
      fs.writeFileSync(path.join(cwd, '.harriet.yaml'), toRule('project-probe', projectCommand));

      const check = createPolicyCheck({ cwd, homeDir });
      expect(check({ cmd: globalCommand })?.violations[0]?.actual).toContain('global-probe');
      expect(check({ cmd: projectCommand })?.violations[0]?.actual).toContain('project-probe');
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });
});
