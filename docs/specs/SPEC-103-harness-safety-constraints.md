# SPEC-103: Harness Safety & Constraints — Policy Tags, Escalation UI

- **ID**: SPEC-103
- **Cluster**: Harness-Integration
- **Status**: Implemented (Lens SafetyChecker + Vibe tool-policy bridge) — 2026-09-28
- **Date**: 2026-08-08
- **Source**: design target; extends SPEC-006 (baseline safety) via SPEC-101

## 1. Purpose
Upgrade lens safety from a flat regex block (SPEC-006) to harness policy semantics:
tools carry `policyTags`, dangerous patterns surface as `POLICY_VIOLATION` with
structured `UserRequestIntent`s (CONFIRMATION / REJECT / ASK_USER), and explicit
user constraints become `constraint_satisfied` predicates. The AI-proposed-command
bypass (SPEC-006 §9) is closed: every `run_command` proposal passes the harness
policy gate before execution.

## 2. Scope
- **In scope**: mapping `SafetyChecker` rules → harness `policyTags` +
  `disallowed` validation, `run_command` policyTags (`write`), the escalation UI
  (intent → y/n / form / message), constraint seeding (`OrchestratorDeps.constraints`),
  closing the AI-bypass gap for orchestrated flows.
- **Out of scope**: replacing the direct-shell safety path (SPEC-006 stays for raw
  shell input), sandboxing, privilege dropping.
- **Entry points**: any harness tool_call for `run_command`; `/gpt` goals with
  explicit constraints (e.g. "non usare sudo", "stai sotto 5 step").

## 3. Data Model
- Harness `ToolMetadata.policyTags` on `run_command`: `['write']` (SPEC-101 §4.4).
- Harness `Constraint` (types.ts): `{id, description, satisfied, fact?, value?}`
  — auto-satisfied when `facts[fact]` matches `value`.
- `UserRequestIntent` reasons used here: `ACTION_CONFIRMATION` (confirm a
  dangerous-but-allowed command), `CONSTRAINT_CONFLICT` (goal requires a
  constrained action), `IMPOSSIBLE` (no compliant path).
- `SafetyChecker` rules (SPEC-006 §3) become a lens-side **policy plugin** that
  the validator consults: `disallowed` = rules that must hard-block
  (fork bomb, `mkfs`, `dd`…), `confirmable` = rules that prompt
  (`rm -rf`, `sudo`…).

## 4. Flows

### 4.1 Happy path
1. Harness turn: LLM proposes `tool_call run_command {cmd:'rm -rf tmp'}`.
2. Harness validates inputSchema → OK; policy check runs the lens policy plugin:
   `rm -rf` matches a `confirmable` rule → validation result with
   `message:'disallowed'`-adjacent flag (harness RecoveryController
   handleValidationFailure → `POLICY_VIOLATION` path).
3. Harness decides: `REPAIR` (block + feedback) or `ESCALATE` with
   `fromActionConfirmation` intent → lens renders the intent as the y/n prompt
   (reusing the `pendingSafetyCheck` visual language, SPEC-006 §6).
4. User answers → `USER_RESPONSE` resolves the intent → harness continues with
   the confirmed command (or drops it).
5. Explicit constraints: `OrchestratorDeps.constraints` seeded from the goal
   prompt (e.g. `{id:'no_sudo', fact:'run_command.output', value:…}` or a
   constraint on tool tags); harness auto-satisfies and reports progress
   (constraintProgress feeds `P_t`).

### 4.2 Edge cases & error handling
- `disallowed` rule hit → hard REJECT (no confirmation offered): harness ABORT or
  REPAIR-with-policy-feedback; the command never reaches the PTY.
- `confirmable` rule hit with repair budget → policy feedback in the next prompt;
  with no budget → ESCALATE with CONFIRMATION intent.
- Constraint conflicts: goal requires `sudo` while a constraint forbids it →
  harness ESCALATE `CONSTRAINT_CONFLICT` with `knownValues` showing the conflict.
- User declines a confirmation → command dropped; harness may RECOVER with a
  strategy change (the LLM learns the command is not allowed).

### 4.3 Vibe tool-policy bridge (2026-09-28)

Lens goal and fix runs evaluate Harriet tool rules against each proposed
`run_command` before execution. Lens resolves `~/.harriet/rules.yaml`
first, then `<trusted run cwd>/rules.yaml`, then the built-in Harriet policy. A
leading `# extends: defaults` adds rules or overrides built-ins by ID. The
existing Lens `SafetyChecker` remains active as an independent baseline. For
this bridge, only `gate_deny` and `gate_rewrite` produce a policy violation;
interactive `inject_nudge` and telemetry-only `log_only` actions are outside
this tool gate. The repository-local path is the run's trusted session cwd, not
a `cwd` value proposed in the tool arguments.

- **G6**: Given a `run_command` proposal matching a Vibe `gate_deny` rule,
  When Lens validates the tool metadata, Then the command is not executed and
  the harness receives a `POLICY_VIOLATION` for its existing repair/escalation flow.
- **G7**: Given a Lens goal run and a project-local rules file, When a proposed
  command is evaluated, Then that file is selected only if the global policy
  file is absent and the policy is evaluated against the trusted run directory.
- **G8**: Given malformed Harriet policy YAML, When Lens creates the goal
  orchestrator, Then it reports a configuration error before any command runs.

## 5. Invariants & Business rules
- No `run_command` executes without passing inputSchema + policy validation
  (harness validator is the single gate — the old plugin-block path is not
  involved in harness flows).
- `disallowed` ≠ `confirmable`: only the latter may be user-overridden.
- Constraints are harness state, not prompt decoration: the model cannot waive
  them (one-way authority).
- The direct-shell path keeps SPEC-006 semantics untouched (parity, not merge).

## 6. UI / UX surface
- Intent rendering component `IntentPrompt` (new): renders
  `type: CONFIRMATION` as `⚠️ <purpose> (y/n)`, `QUESTION` with `requiredFields`
  as a form (text/number/select per `Field`), `CONSTRAINT_CONFLICT` as an
  explanatory banner with `knownValues`.
- Reuses the existing input-line confirmation pattern (commandHandler.ts:66-84).

## 7. Acceptance criteria (Given/When/Then)
- **G1**: Given a `run_command` proposal for `rm -rf x` with a `confirmable` rule,
  When the harness validates it, Then the command is NOT written to the PTY and an
  `ACTION_CONFIRMATION` intent is produced (policy gate).
- **G2**: Given a `run_command` proposal matching a `disallowed` rule (fork bomb),
  When the harness validates it, Then it is rejected without a confirmation option
  and the run ABORTs or REPAIRs (hard block).
- **G3**: Given a goal with constraint `no_sudo` and an LLM proposal using `sudo`,
  When the loop runs, Then the harness escalates with `CONSTRAINT_CONFLICT`
  (constraint enforcement, not prompt).
- **G4**: Given a seeded constraint `{id, fact, value}` and a tool result whose
  fact matches, When the loop evaluates, Then the constraint is auto-satisfied and
  `constraint_satisfied` predicates can complete the goal (harness
  satisfyGoals).
- **G5**: Given a declined CONFIRMATION intent, When the loop resumes, Then the
  command is dropped and the next LLM turn is informed the action was rejected
  (strategy change).

## 8. Key implementation map
| Concern | File(s) |
|---|---|
| policy plugin (rules → tags/violations) | `lens/src/harness/policy.ts` (new), `lens/src/safety/SafetyChecker.ts` (rules source) |
| run_command metadata | `lens/src/harness/shell-tool.ts` (SPEC-101) |
| constraint seeding | `lens/src/harness/` → `OrchestratorDeps.constraints` |
| intent rendering | `lens/src/harness/outcome-view.ts` + `IntentPrompt` component |
| harness validation + escalation | `harness/src/tools/validator.ts`, `harness/src/recovery/controller.ts`, `harness/src/escalation/policy.ts` |

## 9. Open questions / discrepancies
- The harness validator currently flags `message === 'disallowed'` as policy
  (recovery/controller.ts:17-19) — lens's policy plugin must emit that exact
  message shape to trigger the POLICY_VIOLATION branch (contract coupling,
  documented here).
- `constraint_satisfied` predicates on command output require the output fact to
  be exact-matchable; substring matching needs a lens-side fact extractor
  (same open question as SPEC-102 §9).
- Direct-shell SafetyChecker rules (`~/.lens_safety.json`) and Vibe YAML rules for
  AI-proposed commands remain separate sources, preserving their different confirmation behavior.
- Whether `sudo` remains blanket-blocked or becomes confirmable is a UX decision
  pending user preference (SPEC-006 §9 flags the false-positive rate).


## 10. Related
- SPEC-006 (baseline gate), SPEC-101 (architecture), SPEC-102 (goal loop),
  SPEC-011 (plugin chain reuse).
