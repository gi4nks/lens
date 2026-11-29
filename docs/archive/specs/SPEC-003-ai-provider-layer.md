# SPEC-003: AI Provider Layer — Factory, Streaming & Model Discovery

- **ID**: SPEC-003
- **Cluster**: AI
- **Status**: Draft
- **Date**: 2026-08-08
- **Source**: reverse-engineered from code (files listed in §8)

## 1. Purpose
Lens talks to LLMs through a thin provider abstraction: `createProvider(name, config)`
returns an `AIProvider` with `streamChat` (async generator of text deltas),
`embed(text)` and `listModels()`. The default implementation delegates to
`@gi4nks/wise` (Ollama/Gemini/Anthropic); a legacy `OpenAIProvider` implements raw
SSE streaming directly.

## 2. Scope
- **In scope**: `ai/types.ts` (Message/ProviderConfig/AIProvider), `ai/Provider.ts`
  (factory + legacy OpenAIProvider), `ai/WiseProvider.ts` (wise delegation).
- **Out of scope**: provider credentials UX (`/config`), model switching UX
  (`/model`, `/provider`), embedding storage (SPEC-010), the daemon's own provider
  instantiation (SPEC-012).
- **Entry points**: `createProvider` called from gptHandler.ts:46, fixHandler.ts:23,
  useShellEvents.ts:273/318, daemon/DaemonServer.ts:98.

## 3. Data Model
```ts
interface AIProvider {
  streamChat(messages: Message[]): AsyncGenerator<string, void, unknown>;
  embed(text: string): Promise<number[]>;
  listModels(): Promise<ModelInfo[]>;
}
type Message = { role: 'system'|'user'|'assistant'; content: string };
type ProviderConfig = { model: string; apiKey?: string; endpoint?: string };
```
Provider selection state lives in the config slice: `store.provider`, `store.model`,
`store.ollamaUrl` (useAppStore, configSlice).

## 4. Flows

### 4.1 Happy path
1. Handler builds `Message[]` (system prompt + history + user query), e.g.
   gptHandler.ts:40-44.
2. `createProvider(store.provider, {model, apiKey, endpoint})`:
   - `ollama|gemini|anthropic` → `WiseAIProvider` (Provider.ts:8-11)
   - `openai` → legacy `OpenAIProvider` (Provider.ts:12-13)
   - anything else → throws `Unknown provider` (Provider.ts:14-15).
3. `WiseAIProvider.streamChat` maps messages to AI SDK v6 `CoreMessage`, calls
   `streamText({model, messages})` from `@gi4nks/wise` `createAIModel`, yields
   `result.textStream` deltas (WiseProvider.ts:24-41).
4. Caller accumulates deltas into `full` and streams to the TUI history
   (gptHandler.ts:54-59).

### 4.2 Edge cases & error handling
- `WiseAIProvider` builds `wiseConfig` only for the active provider
  (WiseProvider.ts:17-21) — other providers' apiKey fields are `undefined`.
- Ollama endpoint: `config.endpoint` is `…/api/chat`; WiseProvider strips
  `/api/chat` (WiseProvider.ts:14-16) so wise can append its own path.
- `OpenAIProvider.streamChat` requires an apiKey, throws a `/config` hint
  otherwise (Provider.ts:33); SSE parsing tolerates non-`data:` lines and `[DONE]`
  (Provider.ts:60-67).
- `embed` for Ollama hits `{baseUrl}/api/embeddings` (WiseProvider.ts:54-68);
  OpenAI uses `text-embedding-3-small` (Provider.ts:90-111); failures return `[]`.
- `listModels` failures return `[]` (WiseProvider.ts:46-49, Provider.ts:72-87).

## 5. Invariants & Business rules
- Streaming is the ONLY AI interaction mode in lens (no non-streaming calls).
- The factory throws on unknown providers rather than silently falling back.
- Credentials are never logged; they flow only from store config to wise config.

## 6. UI / UX surface
- `/model <name>` and `/provider <name>` switch the active config; `/models` lists
  discovered models (AGENTS.md route map; commands/index.ts).
- Streaming output renders incrementally in the AI history entry (gptHandler.ts:56-58).

## 7. Acceptance criteria (Given/When/Then)
- **G1**: Given `createProvider('openai', {apiKey:''})`, When `streamChat` is called,
  Then it rejects with the `/config` message (Provider.ts:33).
- **G2**: Given `createProvider('unknown', {})`, When called, Then it throws
  `Unknown provider` (Provider.ts:14-15).
- **G3**: Given an Ollama endpoint `http://host:11434/api/chat`, When a
  `WiseAIProvider` is constructed, Then the wise baseUrl is
  `http://host:11434` (WiseProvider.ts:14-16).
- **G4**: Given a failing `listModels`, When called, Then it resolves to `[]`
  (never throws) (WiseProvider.ts:46-49).
- **G5**: Given `provider='gemini'`, When `WiseAIProvider` is constructed, Then
  `wiseConfig.ollama` is undefined and `wiseConfig.gemini.apiKey` is set
  (WiseProvider.ts:17-21).

## 8. Key implementation map
| Concern | File(s) |
|---|---|
| contracts | `src/ai/types.ts` |
| factory + legacy OpenAI | `src/ai/Provider.ts` |
| wise delegation | `src/ai/WiseProvider.ts` |
| consumers | `src/handlers/gptHandler.ts`, `fixHandler.ts`, `src/hooks/useShellEvents.ts`, `src/daemon/DaemonServer.ts` |

## 9. Open questions / discrepancies
- **OMLX / OPENCODE support** (SPEC-ISSUE-001): resolved by SPEC-107; routing and
  endpoint configuration are implemented in `Provider.ts` and `WiseProvider.ts`.
  Runtime certification against an actual oMLX service remains open: the current
  Parmenide endpoint on port 8000 was identified as Ollama, so its successful
  OpenAI-compatible requests prove adapter interoperability only.
- Command embeddings are generated from redacted command text and consumed by
  `/history <query>` for cosine-similarity retrieval (`historyHandler.ts`,
  `SemanticSearch.ts`). Synthetic tests compare the semantic result with SQLite
  FTS; the old SPEC-ISSUE-008 finding was stale.
- `OpenAIProvider.listModels` derives the base URL by string-replacing
  `/chat/completions` (Provider.ts:74) — breaks for custom endpoints with
  different suffixes.
- `streamText` from AI SDK v6 with default options (no temperature/system
  injection beyond messages) — deterministic output is not configured at provider
  level (callers rely on prompts).

## 10. Related
- SPEC-004 (/gpt streaming consumer), SPEC-008 (embed on command completion),
  SPEC-010 (embedding BLOB storage), SPEC-012 (daemon provider), SPEC-101/SPEC-107
  (harness LLM adapter + OMLX gap). Tests: `src/handlers/__tests__/ollamaHandler.test.ts`.
