# SPEC-101: Harness Integration — Target Architecture & Boundary

- **ID**: SPEC-101
- **Cluster**: Harness-Integration
- **Status**: Draft
- **Date**: 2026-08-08
- **Source**: design target over reverse-engineered lens (SPEC-001…012) + `harness/` code

## 1. Purpose
Integrate the `harness` execution control plane ("The model may propose. The
harness decides.") into lens so that goal verification, progress measurement,
budgets, recovery and structured escalation become deterministic instead of
heuristic. This spec fixes the architecture and the lens/harness boundary; the
feature specs (SPEC-102…107) build on it.

## 2. Scope
- **In scope**: dependency strategy (harness as a package), the LLM adapter
  (`LlmInterface` over lens providers), the shell tool executor (ShellManager
  wrapped as a harness tool), outcome rendering (DONE/ESCALATED/ABORTED →
  TUI), where the Orchestrator lives (TUI process and daemon), what lens keeps.
- **Out of scope**: specific feature behaviors (SPEC-102…107), changes to harness
  itself beyond what SPEC-102…107 explicitly require.
- **Entry points**: `/gpt`, NL auto-translation, `/fix`, `/bg`, daemon `ask`.

## 3. Data Model
- **lens side** (unchanged): store slices, `ShellSession`, `HistoryEntry`,
  providers, PTY events (SPEC-001…012).
- **harness side** (imported): `Orchestrator`, `OrchestratorDeps`, `LlmInterface`,
  `LlmProposal`, `RunOutcome`, `UserRequestIntent`, `GoalSpec`, `ToolMetadata`,
  `EventLog`, `EMPTY_BUDGET` (harness/src/index.ts).
- **New adapter types in lens**: `ShellToolMetadata` (harness `ToolMetadata` for
  `run_command`), `LlmAdapter` (implements `LlmInterface`).

## 4. Flows

### 4.1 Architecture — who owns what
| Concern | Owner |
|---|---|
| TUI, PTY, providers, config, plugins, SQLite history | **lens** (unchanged) |
| canonical state, goal predicates, progress `P_t`, budgets, recovery, escalation, event log | **harness** |
| NL → GoalSpec compilation (first LLM turn) | **lens adapter** (prompt) + harness compiler |
| shell execution (side effects) | **lens** via `run_command` tool wrapping ShellManager |
| audit trail | harness `EventLog` (mirrored into lens history UI) |

### 4.2 Dependency strategy
1. `harness` is added to lens `package.json` as a `file:` dependency
   (`"harriet": "file:../harness"`, per monorepo commons convention) or published
   to npm when harness reaches a stable API.
2. Harness is built (`npx tsc` → `dist/`) before lens builds/tests — the
   `file:` dep consumes `dist/` (same pitfall as `@gi4nks/wise`).
3. `lens/src/harness/` (new dir) hosts the integration: `adapter.ts`,
   `shell-tool.ts`, `outcome-view.ts`.

### 4.3 LLM adapter
```ts
// lens/src/harness/adapter.ts
import type { LlmInterface, LlmProposal } from 'harriet';
import { parseProposal } from 'harriet'; // harness/src/llm/parse.ts
export function createLlmAdapter(provider: AIProvider): LlmInterface {
  return {
    async plan(context: string): Promise<LlmProposal> {
      // collect the streaming provider into one string (proposals are short JSON)
      const stream = provider.streamChat([
        { role: 'system', content: PROPOSAL_INSTRUCTIONS },
        { role: 'user', content: context },
      ]);
      let full = '';
      for await (const c of stream) full += c;
      return parseProposal(full);
    },
  };
}
```
`parseProposal` tolerates fenced/unparseable output → `{type:'reply'}` (harness
no-op detection handles the rest).

### 4.4 Shell tool executor
`run_command` wraps ShellManager in a fire-and-forget-capable executor:
- `inputSchema`: `{cmd: string, cwd?: string, timeoutMs?: number}`.
- `outputSchema`: `{exitCode: number, output: string}`.
- `produces: ['run_command.output']`; `idempotent: false`; `policyTags: ['write']`.
- Executor resolves on the next OSC 9001 exit-code event (SPEC-007) with captured
  output; times out per `timeoutMs` → throws → harness treats it as TRANSIENT_ERROR
  and may retry per `retryPolicy`.
- `schemaPath` of produced facts is `run_command` so `entity_found`/info-gain work.

### 4.5 Outcome rendering
- `DONE` → green "goal satisfied" banner with `satisfiedGoals` and the final facts.
- `ESCALATED` → render the `UserRequestIntent` (reason chip + purpose + optional
  required fields) with y/n or form input (SPEC-103).
- `ABORTED` → error banner with `reason`.

## 5. Invariants & Business rules
- **The harness never touches the PTY directly** — side effects stay in lens tools.
- **The model never executes** — all commands go through `run_command` validation
  (schema + policy) exactly like today's safety gate, but now policy-aware.
- Lens UI is a **view over harness state** for orchestrated flows; direct shell
  input keeps the current path (SPEC-002/006/008) until a flow opts in.
- Harness `EventLog` becomes the audit source for orchestrated flows; lens history
  remains the UX history.
- Zero new runtime deps in lens beyond harness itself (which is zero-dep).

## 6. UI / UX surface
- New history entry types: `goal-spec`, `progress` (status + score), `recovery`,
  `escalation` — rendered from RunOutcome / EventLog.
- Thinking indicator reuses `setIsThinking`.
- No new keybindings required; `F` (fix-apply) gains harness semantics (SPEC-104).

## 7. Acceptance criteria (Given/When/Then)
- **G1**: Given lens with the `file:../harness` dep, When `npm test` runs in lens,
  Then the harness types resolve from `dist/` and existing lens tests still pass
  (SPEC-101 dep strategy).
- **G2**: Given a provider that streams `{"type":"tool_call","tool":"run_command","args":{...}}`,
  When `createLlmAdapter(...).plan(ctx)` runs, Then it returns the parsed
  `LlmProposal` (adapter flow, §4.3).
- **G3**: Given `run_command` metadata, When the harness validates a proposal
  calling it, Then the args are schema-validated before any shell write and the
  tool is marked non-idempotent (harness tools contract).
- **G4**: Given a harness `RunOutcome`, When the TUI renders it, Then each status
  maps to the defined banner/integration and no raw internal error leaks
  (§4.5).

## 8. Key implementation map
| Concern | File(s) |
|---|---|
| integration dir (new) | `lens/src/harness/adapter.ts`, `shell-tool.ts`, `outcome-view.ts` |
| harness public API | `harness/src/index.ts` (barrel) |
| proposal parser | `harness/src/llm/parse.ts` |
| dep wiring | `lens/package.json`, `lens/tsup.config.ts` (externals) |
| dispatch entry | `lens/src/handlers/gptHandler.ts` (route into harness), `commandHandler.ts` |

## 9. Open questions / discrepancies
- Harness is not yet published; `file:` dep pins lens to a sibling checkout
  (monorepo convention already used for `@gi4nks/*` — acceptable, but the harness
  `dist/` must be rebuilt on changes).
- `LlmInterface` is non-streaming: the TUI cannot stream the model's reasoning for
  orchestrated flows (only tool output streams via PTY). Accepted trade-off;
  SPEC-102 mitigates by keeping the plan step short.
- The direct-shell path (SPEC-002/006/008) and the harness path will coexist:
  users must opt into orchestration (NL input, /gpt, /fix, /bg). Migration story
  for `pendingOrchestrationPlan` is SPEC-102.
- Two LLM calls per flow start (goal_spec turn + first tool_call turn) unless a
  bundled proposal shape is added to harness (see SPEC-102 §9).

## 10. Related
- All SPEC-001…012 (baseline), SPEC-102…107 (feature targets), harness AGENTS.md
  invariants (zero-dep, deterministic, EventLog-authoritative).
