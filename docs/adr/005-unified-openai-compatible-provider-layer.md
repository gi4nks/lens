# ADR-005: Unified OpenAI-compatible provider layer

## Status
Accepted

## Date
2026-12-23

## Context
Lens must talk to multiple LLM providers (local and hosted). Maintaining per-provider
HTTP/SSE clients would duplicate transport, auth, timeout, and parsing logic and make
every new provider a code change. Most modern providers (Ollama, oMLX, OpenCode,
OpenAI, Gemini, OpenRouter) expose an OpenAI-compatible `/chat/completions` API.

## Decision
All model traffic goes through a single OpenAI-compatible client in `src/ai.rs`:

- `stream_chat` POSTs to `{endpoint}/chat/completions` with `stream: true`, buffers raw
  bytes until `\n` via `SseLineDecoder` and decodes each whole line as UTF-8 (so
  multibyte characters split across TCP boundaries are never corrupted), and parses
  SSE `data:` lines via `parse_openai_sse_data`, invoking an `on_chunk` callback per
  non-empty content delta. Newline-free lines longer than `MAX_SSE_LINE_BYTES` (1 MiB)
  and accumulated answers longer than `MAX_ANSWER_BYTES` (16 MiB) fail with explicit errors.
- `list_models` GETs `{endpoint}/models` and extracts `data[].id`.
- Provider presets are resolved in `src/config.rs`: `default_endpoint` maps a provider
  name to its base URL, `resolve_endpoint` lets a configured endpoint override it, and
  `resolve_api_key` supplies the bearer token when present.
- Streaming uses a shared reqwest client with a 120s per-phase idle timeout
  (`STREAM_IDLE_TIMEOUT`) applied to both response headers and each stream chunk, plus a
  600s total wall-clock deadline (`STREAM_TOTAL_TIMEOUT`) enforced by `StreamBudget` on
  headers, response body, and every SSE chunk: a trickling provider that stays inside
  the idle limit still fails fast at the total deadline. Error-body reads are bounded
  by the remaining budget (5s cap), and a `CancellationToken` aborts an in-flight
  stream on caller disconnect, goal deadline, or user cancellation.

## Consequences
- Adding a provider is a config/preset change, not new transport code.
- Providers without OpenAI-compatible APIs are out of scope.
- Idle, total-deadline, and cancellation errors surface as clear messages rather than
  silent hangs.

## Scope/Files
- `src/ai.rs` (`stream_chat`, `list_models`, `parse_openai_sse_data`, `SseLineDecoder`,
  `StreamBudget`, `CancellationToken`, `STREAM_IDLE_TIMEOUT`, `STREAM_TOTAL_TIMEOUT`,
  `MAX_SSE_LINE_BYTES`, `MAX_ANSWER_BYTES`, shared clients)
- `src/config.rs` (`default_endpoint`, `resolve_endpoint`, `resolve_api_key`)