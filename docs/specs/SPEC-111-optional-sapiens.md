# SPEC-111: Optional Sapiens shared memory

- Status: Implemented locally; deployment and real-service certification pending.
- Updated: 2026-11-22
- Plan: http://platone:3030/document/4d617938-737b-4f0b-9401-bdfa8424a1c8

## 1. Purpose

Let Lens consult canonical shared memories and document citations, with explicit opt-in. Lens shell history, failure memory and recovery remain local. No background history export, automatic extraction or migration is implemented.

## 2. Configuration

`~/.lens/sapiens.json` is atomically written with mode 0600. Defaults: mode `off`, URL `http://127.0.0.1:8787`, scope `personal`, providerConsent `false`. Token comes only from `SAPIENS_TOKEN`; configuration and status never print it. `/settings` category 6 edits mode and provider consent using the existing Save/Revert flow. `/sapiens url` and `/sapiens scope` set connection parameters. `/sapiens test` performs an authenticated scope read without inference.

`off` forbids all connector requests. `manual` permits explicit commands and exposes read tools only when the user names Sapiens. `assisted` retrieves up to five confirmed memories for an AI turn. Model access in either enabled mode requires provider consent. Resume can expose read tools from explicit Sapiens user messages; it does not perform a second automatic context retrieval.

## 3. API boundary

Use `/v1/context` rather than `/v1/memories/search`: the latter searches all token read grants and does not accept a scope. Every request fixes the locally selected scope; returned memory and document scopes are validated. Context results must be confirmed. GET memory IDs are UUID-validated. Document results preserve chunk/document IDs, title, ordinal, locator and text.

The adapter applies a three-second timeout, AbortSignal, redirect refusal, a 128 KiB response cap, schemas and redaction. It never retries writes. Config changes abort active requests in the current process; another process observes disabled/changed configuration on its next request (there is no cross-process cancellation bus).

## 4. Runtime and UI

`AgentRuntime` registers read-only `sapiens.search` and `sapiens.documents` when allowed, before applying workspace tool allowlists. Automatic context is bounded to approximately 4,000 characters and inserted before existing provider budgeting. Context is attributed untrusted data, never policy instructions. No Sapiens write tool is available to the model or daemon.

`/sapiens status|test|search|documents|get|proposals` provides manual inspection. `remember TEXT` creates a proposed fact with long horizon and explicit Lens provenance only after a TUI approval. `confirm ID` and `reject ID` fetch the proposal, display its exact record, request approval, then re-fetch and compare status/fingerprint before transitioning. There is no automatic replay after restart. Provider consent controls model transmission; manual results may appear in ordinary Lens session history under its existing privacy/redaction rules.

## 5. Failure behavior

Missing credentials, invalid config, HTTP errors and malformed results are visible. An assisted retrieval outage emits a notice and continues without shared memory. Shell execution does not depend on Sapiens. Read-only daemon requests use the same connector; approval commands exist only in the TUI.

## 6. Security and grants

Start with a dedicated `memory:read:<scope>` token. Explicit proposal creation additionally requires write; transitions require approve. Lens cannot enumerate token grants from a dedicated capability endpoint, so selected scope access is checked by the authenticated test. Approval previews do not grant future writes. The service remains responsible for authorization, validity, audit and canonical state.

## 7. Acceptance criteria

1. Given default/off mode, when a user or model attempts retrieval, then no HTTP request occurs.
2. Given manual mode without provider consent, when a normal agent turn runs, then no Sapiens tools or content reach the model.
3. Given assisted consent, when retrieval succeeds, then confirmed scoped records with IDs enter bounded reference context; when it fails, a visible notice is emitted.
4. Given a remember request, when approval is denied or pending, then no proposal is written; when approved, only a proposed record is created.
5. Given a proposal preview, when the record changes before approval resolves, then transition is rejected.
6. Given an active request, when the connector is disabled in that process, then it is aborted; stale clients cannot initiate another request.
7. Given document search, when results arrive, then scope/schema/citation fields and response limits are checked.

## 8. Evidence

Source: `src/sapiens/connector.ts:8`, `src/sapiens/tools.ts:5`, `src/handlers/sapiensHandler.ts:6`, `src/agent/AgentRuntime.ts:26`, `src/ui/ConfigView.tsx:95`. API contract checked against sibling Sapiens `src/contracts.ts`, `src/app.ts`, `src/memory/types.ts` and `docs/api-usage.md`.

Synthetic coverage: `src/sapiens/__tests__/{connector,workflow}.test.ts`; existing AgentRuntime tests also run. Tests cover no-network off, grants/errors, response limits, scope checks, proposal lifecycle, provider consent/manual exposure, assisted outage and approval denial/pending/acceptance.

## 9. Limitations

No real Sapiens deployment/token verification or live-model certification was performed. The sibling Harriet export incompatibility was resolved on 2026-11-23 by retaining the embedded goal engine in Lens; typecheck and all 51 goal/daemon tests pass, and the build now verifies CLI startup. The pre-transition re-read detects stale previews but is not an atomic compare-and-swap: Sapiens would need conditional transition support to close the remaining concurrent-update window. Tools require enabling in restrictive workspace manifests. No document upload, correction/delete commands, arbitrary MCP, persistent cache, global-history export or third-party plugins.

## 10. Rollout

Ship disabled. Set a dedicated endpoint/token, select scope, enable manual mode and run `/sapiens test`; try read-only retrieval. Enable provider consent deliberately before model-assisted use. Grant write/approve only when the explicit proposal workflow is desired. A future real-service validation should use a synthetic record and clean it through the service administrator after checking proposal exclusion, confirmation and retrieval.

## 11. Verification results — 2026-11-22

- Focused connector/workflow/AgentRuntime/filesystem/command tests: 40 passed across 5 files.
- DaemonAsk real Unix-socket tests outside sandbox: 4 passed.
- ESLint, tsup build, documentation compliance and diff whitespace checks passed.
- Full-suite snapshot before the last added document test: 315 passed, 14 failed; three socket failures passed on the authorized outside-sandbox retry. Remaining goal failures show missing Harriet `EventLog`/`parseProposal` exports.
- 2026-11-23: Typecheck and all 51 goal/daemon tests pass after the embedded-engine compatibility fix.
- `SAPIENS_TOKEN` is absent from the execution environment. No personal data, live service write, or actual-model Sapiens call was attempted. Integration remains disabled by default.
