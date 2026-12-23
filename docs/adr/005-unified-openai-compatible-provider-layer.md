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

- `stream_chat` POSTs to `{endpoint}/chat/completions` with `stream: true` and parses
  SSE chunks via `parse_openai_sse_data`, invoking an `on_chunk` callback per delta.
- `list_models` GETs `{endpoint}/models` and extracts `data[].id`.
- Provider presets are resolved in `src/config.rs`: `default_endpoint` maps a provider
  name to its base URL, `resolve_endpoint` lets a configured endpoint override it, and
  `resolve_api_key` supplies the bearer token when present.
- Streaming uses a shared reqwest client with a 120s idle timeout
  (`STREAM_IDLE_TIMEOUT`) applied to both response headers and each stream chunk, so a
  stalled provider fails fast instead of hanging the TUI.

## Consequences
- Adding a provider is a config/preset change, not new transport code.
- Providers without OpenAI-compatible APIs are out of scope.
- Idle-timeout errors surface as clear messages rather than silent hangs.

## Scope/Files
- `src/ai.rs` (`stream_chat`, `list_models`, `parse_openai_sse_data`, shared clients)
- `src/config.rs` (`default_endpoint`, `resolve_endpoint`, `resolve_api_key`)