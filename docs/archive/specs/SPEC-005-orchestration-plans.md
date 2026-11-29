# SPEC-005: Orchestration Plans — Confirm & Execute

- **ID**: SPEC-005
- **Cluster**: AI
- **Status**: Draft
- **Date**: 2026-08-08
- **Source**: reverse-engineered from code (files listed in §8)

## 1. Purpose
When the assistant answers a multi-step request it may emit an explicit
`orchestration_plan` JSON array of `{cmd, explanation}`. Markdown code blocks are
examples and never count as plans. The legacy y/n plan flow is deprecated in favor
of the policy-gated, verified `/goal` flow in SPEC-102.

## 2. Scope
- **In scope**: `OrchestrationEngine.extractPlan` (explicit JSON only),
  `OrchestrationEngine.executePlan` (async generator, stop-on-first-error),
  pending-plan state machine in `commandHandler.handleSubmit` (y/n/other).
- **Out of scope**: plan adaptation, goal verification, per-step exit-code handling
  in the live path (the `executePlan` generator exists but the TUI path does not use
  it), background execution.
- **Entry points**: `/gpt "setup a project with vite"` producing a plan; answer `y`/`n`.

## 3. Data Model
- `OrchestrationItem` (store/types.ts): `{ cmd: string; explanation: string }`.
- Store: `pendingOrchestrationPlan: OrchestrationItem[] | null` (uiSlice).
- `InputState.pendingPlan` mirrors the same concept for the input engine
  (InputState.ts) — currently always `null` in the live flow (dead field, see §9).

## 4. Flows

### 4.1 Happy path
1. `extractPlan(full)` looks for the explicit `orchestration_plan` JSON field,
   maps string|object items, and filters empty commands. It returns null for
   ordinary markdown code examples.
2. `handleGpt` stores the plan and shows `[Orchestration] Proposed plan: ❯ cmd └─
   explanation … Execute? (y/n)` (gptHandler.ts:83-90).
3. User types `y` → plan is cleared, history note `Starting N commands...`, then for
   each item: history note `❯ cmd`, `lastShellCmdRef.current = item.cmd`,
   `shell.write(item.cmd + '\r')`, `await sleep(1000)` (commandHandler.ts:42-57).
4. User types `n` → `[Orchestration] Plan cancelled`, plan cleared (commandHandler.ts:58-62).
5. Any other input while a plan is pending is swallowed (commandHandler.ts:42-64).

### 4.2 Edge cases & error handling
- Plan with empty/whitespace commands: filtered during extraction
  (OrchestrationEngine.ts:26).
- No plan found: `pendingOrchestrationPlan` stays null; assistant text is shown as a
  normal AI reply (gptHandler.ts:83).
- A step fails (exit != 0): the live TUI path does NOT stop — it keeps writing the
  remaining commands after the 1s pause; `executePlan` (which DOES stop on first
  error, OrchestrationEngine.ts:70-73) is dead code in the TUI flow.
- `shell.write` has no feedback loop: commands are fire-and-forget into the PTY.

## 5. Invariants & Business rules
- A plan executes **only** after explicit user confirmation (y).
- Execution is sequential with a fixed 1000ms inter-step delay (commandHandler.ts:54).
- The plan is immutable after confirmation (snapshot copied at start,
  commandHandler.ts:45).
- No goal verification: "done" is asserted by the LLM plan, never checked.

## 6. UI / UX surface
- Plan preview rendered as system history entries with `❯ cmd └─ explanation`
  (gptHandler.ts:86-89).
- Confirmation is textual (y/n in the prompt), not a dedicated modal.

## 7. Acceptance criteria (Given/When/Then)
- **G1**: Given a response containing `"orchestration_plan":[{"cmd":"npm init -y",...}]`,
  When `extractPlan` runs, Then it returns one item with the correct cmd/explanation
  (OrchestrationEngine.ts:17-27).
- **G2**: Given a response with NO JSON but a ` ```bash\nls\npwd\n``` ` block, When
  `extractPlan` runs, Then it returns null and leaves the code example as prose
  (`OrchestrationEngine.test.ts`).
- **G3**: Given a pending plan and input `n`, When submitted, Then the plan is
  cleared and nothing is written to the PTY (commandHandler.ts:58-62).
- **G4**: Given a pending plan and input `y` with 2 items, When submitted, Then
  exactly 2 commands are written with a 1000ms gap and the plan state is cleared
  (commandHandler.ts:45-57).
- **G5**: Given `executePlan` with a failing second command, When iterated, Then the
  generator yields the failure and stops (OrchestrationEngine.ts:63-74).

## 8. Key implementation map
| Concern | File(s) |
|---|---|
| extraction + generator | `src/engine/OrchestrationEngine.ts` |
| y/n state machine | `src/handlers/commandHandler.ts` (42-64) |
| plan creation | `src/handlers/gptHandler.ts` (82-93) |
| store state | `src/store/uiSlice.ts` |

## 9. Open questions / discrepancies
- `executePlan` (the generator with stop-on-error and exit-code reporting) is never
  called by the live TUI path — commandHandler reimplements the loop with a fixed
  sleep and NO exit-code check (SPEC-ISSUE-003). The generator only exists for tests.
- The fixed 1s sleep is a crude "wait for command to finish" heuristic: a command
  that finishes in 200ms wastes 800ms; one that runs 10s gets interrupted mid-run
  by the next write.
- `InputState.pendingPlan` (engine) is dead: the engine exposes `setPendingPlan`
  (InputEngine.ts:204-207) but nothing wires it; the store's
  `pendingOrchestrationPlan` is the live source.
- Plans are not safety-checked (SPEC-004 §5) and not goal-verified (SPEC-ISSUE-003).
- `orchestration_plan` accepts either `string[]` or `{cmd,explanation}[]`; the
  mixed-shape mapping is documented in code (OrchestrationEngine.ts:20-26) but not
  in any user-facing doc.

## 10. Related
- SPEC-004 (plan creation), SPEC-002 (y/n consumed in submit chain),
  SPEC-102 (target: GoalSpec + harness loop replaces this frozen-plan flow).
  Tests: `src/engine/__tests__/OrchestrationEngine.test.ts`.
