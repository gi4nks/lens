# SPEC-107: Provider Gap — OMLX & OpenCode in the Wise Adapter

- **ID**: SPEC-107
- **Cluster**: AI
- **Status**: Implemented in Lens (2026-11-12); actual oMLX-server certification remains open
- **Date**: 2026-08-08
- **Source**: reverse-engineered gap (SPEC-ISSUE-001) + homo/`@gi4nks/wise` pattern

## 1. Purpose
Lens originally lacked routing for the oMLX and OpenCode providers even though
`@gi4nks/wise` supports both. This spec records the provider routing and
configuration implementation in `createProvider` and `WiseAIProvider`. The
current Parmenide configuration is `http://parmenide:8000/v1`; however, a live
`/api/version` and `/api/tags` check on 2026-11-12 identified the service as
Ollama 0.40.15 with MLX-backed tags. Adapter interoperability there does not
certify an actual oMLX server.

## 2. Scope
- **In scope**: `Provider.ts` factory routing for `omlx`/`opencode`,
  `WiseProvider.ts` `wiseConfig` entries for both, `/provider` + `/model` +
  `/models` support (commands/index.ts, modelsHandler), config keys in the store
  (`omlxUrl`, `opencodeUrl`), env fallbacks.
- **Out of scope**: oMLX/OpenCode-specific UI beyond the existing /provider
  selector, the harness oMLX adapter (separate, zero-dep, harness/src/llm/omlx.ts —
  referenced but not reused by lens, which goes through wise).
- **Entry points**: `/provider omlx`, `/provider opencode`, `/model
  mlx-community/...`, `/models`.

## 3. Data Model
- Wise `ProviderConfig.omlx = {apiKey, baseUrl}` and
  `ProviderConfig.opencode = {apiKey, baseUrl}` (commons/wise core/types).
- Lens default: `omlx.baseUrl = omlxUrl || 'http://parmenide:8000/v1'`;
  model IDs are discovered from the configured endpoint
  (homo/ai-factory.ts:188-192,202).
- OpenCode: `baseUrl` `https://opencode.ai/zen/v1` + `apiKey` (homo/ai-factory.ts:178-187).
- Store/config additions: `omlxUrl`, `opencodeUrl`, `opencodeApiKey` in the
  config slice + `/config` editor.

## 4. Flows

### 4.1 Happy path
1. `/provider omlx` → store provider = 'OMLX' → `createProvider('OMLX', {model,
   apiKey, endpoint})` → routed to `WiseAIProvider` (new case in the factory).
2. `WiseAIProvider` builds `wiseConfig.omlx = {apiKey, baseUrl: endpoint ||
   omlxUrl || default}` (mirroring the ollama handling, WiseProvider.ts:14-21).
3. `streamChat` → `createAIModel('omlx', modelId, wiseConfig)` → streams over the
   oMLX OpenAI-compatible endpoint.
4. `/models` → `wiseListModels('omlx', …)` lists the MLX models from
   `{baseUrl}/models` (spec: data[].id — commons/wise factory.test.ts).
5. `/model mlx-community/Qwen2.5-32B-Instruct-4bit` → active model set; next
   /gpt uses it.

### 4.2 Edge cases & error handling
- Missing apiKey for opencode → provider call fails with a clear error at
  `createAIModel` time; `/config` hint (mirror OpenAIProvider behavior,
  Provider.ts:33).
- oMLX unreachable → stream error surfaces via the existing `[Error]` path
  (gptHandler.ts:94-96); `listModels` returns `[]` (wise catch, WiseProvider.ts:46-49).
- Unknown provider fallback: `createProvider` keeps throwing for truly unknown
  names (Provider.ts:14-15) — the new cases are explicit.
- `endpoint` handling: Lens passes `/api/chat` for Ollama; oMLX/OpenCode use the
  OpenAI-compatible base URL without that suffix. Parmenide legacy oMLX ports are
  normalized to `:8000` by `normalizeOmlxEndpoint`.

## 5. Invariants & Business rules
- All providers flow through `@gi4nks/wise` (the legacy OpenAIProvider stays only
  as reference, SPEC-003 §9).
- The factory is the single routing point: no provider-specific branching in
  handlers.
- Model discovery stays dynamic for OLLAMA/OMLX/OPENCODE; static lists for the
  rest (homo convention).

## 6. UI / UX surface
- `/provider` list gains `oMLX` and `OpenCode` entries.
- `/models` shows discovered `mlx-community/*` ids.
- `/config` gains URL/key fields for oMLX and OpenCode (pattern:
  existing ollamaUrl field).

## 7. Acceptance criteria (Given/When/Then)
- **G1**: Given `createProvider('OMLX', {model:'mlx-community/…', apiKey:'k'})`,
  When called, Then it returns a `WiseAIProvider` configured with
  `wiseConfig.omlx.baseUrl` = the provided endpoint or `http://parmenide:8000/v1`
  (Provider.ts routing + WiseProvider.ts:17-21).
- **G2**: Given provider 'OMLX' and `listModels`, When `/models` runs, Then the
  ids come from `{baseUrl}/models` `data[].id` and are labeled provider 'omlx'
  (wise contract).
- **G3**: Given `createProvider('OPENCODE', {})` without apiKey, When streamChat
  runs, Then it fails with a clear error (no silent fallback).
- **G4**: Given provider 'OMLX' and an unreachable server, When /gpt runs, Then
  the existing `[Error]` surface shows the failure and the app does not crash
  (gptHandler.ts:94-96).
- **G5**: Given `/provider unknown`, When run, Then the factory still throws
  `Unknown provider` (no regression, Provider.ts:14-15).

## 8. Key implementation map
| Concern | File(s) |
|---|---|
| factory routing | `lens/src/ai/Provider.ts` (6-17) |
| wise config | `lens/src/ai/WiseProvider.ts` (17-21) |
| provider/model commands | `lens/src/commands/index.ts`, `src/handlers/modelsHandler.ts` |
| config fields | `lens/src/config/UserConfig.ts`, store config slice |
| reference pattern | `homo/src/lib/ai-factory.ts` (155-209), `commons/wise/src/core/providers/omlx.ts`, `opencode.ts` |

## 9. Open questions / discrepancies
- The oMLX key is supplied through Lens provider configuration and passed by
  Wise. The adapter was live-tested against the current Ollama `/v1` endpoint;
  the actual oMLX service and its authentication behavior still need a separate
  live certification before claiming server compatibility.
- `inferProviderFromModelId` (homo) uses `mlx-community` prefix → OMLX; lens has
  no such inference — `/model` typing is manual unless the same helper is added
  (nice-to-have, out of scope here).
- The harness zero-dep oMLX adapter (harness/src/llm/omlx.ts) could serve lens
  directly, bypassing wise — decided against for consistency (lens uses wise
  everywhere); revisit if wise's oMLX path proves flaky.

## 10. Related
- SPEC-003 (provider layer gap — this closes SPEC-ISSUE-001), SPEC-101 (harness
  adapter can reuse the same config once providers exist),
  SPEC-ISSUES-001/014.
