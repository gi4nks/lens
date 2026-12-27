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
  non-empty content delta. Newline-free lines longer than `MAX_SSE_LINE_BYTES` (1 MiB),
  invalid UTF-8, and accumulated answers longer than `MAX_ANSWER_BYTES` (16 MiB) fail
  with explicit errors; empty content pieces are skipped before `on_chunk`.
- Strict SSE framing (`SseFrameParser` / `parse_sse_frame`) turns `event: error`, plain
  JSON error bodies on HTTP 200, top-level `{"error":...}` frames, and malformed or
  truncated JSON frames into `Err` with a bounded (`MAX_PROVIDER_MESSAGE_BYTES`, 1024
  bytes), `redact_secrets`-masked provider message. `[DONE]` is normalized
  (whitespace/case/suffix, or `event: done`/`end`); non-standard terminators and
  streams ending without `[DONE]` are surfaced explicitly rather than treated as clean
  success, and streams yielding only `reasoning_content` or non-string `content` emit a
  diagnostic before returning.
- `list_models` GETs `{endpoint}/models` and extracts `data[].id`; a genuinely empty
  `data: []` succeeds, while malformed JSON/schema or missing `data[].id` returns an
  explicit `Err`. Non-success discovery responses include a bounded, redacted error
  body, and `/models` response bodies are capped at `MAX_MODELS_BODY_BYTES` (1 MiB).
- Provider presets are resolved in `src/config.rs`: `default_endpoint` maps a provider
  name to its base URL, `resolve_endpoint` lets a configured endpoint override it, and
  `resolve_api_key` supplies the bearer token when present. A raw `http(s)://` URL sets
  `provider = "custom"`; custom endpoints do **not** consult provider-specific env vars
  such as `OPENAI_API_KEY` or `GLB_OMLX_API_KEY` — set `LENS_API_KEY` or persist a key
  via `/apikey custom <key>` (`cfg.api_keys["custom"]`).
- Streaming uses a shared reqwest client with a 120s per-phase idle timeout
  (`STREAM_IDLE_TIMEOUT`) applied to both response headers and each stream chunk, plus a
  600s total wall-clock deadline (`STREAM_TOTAL_TIMEOUT`) enforced by `StreamBudget` on
  headers, response body, and every SSE chunk: a trickling provider that stays inside
  the idle limit still fails fast at the total deadline. Error-body reads are bounded
  by the remaining budget (5s cap), and a `CancellationToken` aborts an in-flight
  stream on caller disconnect, goal deadline, or user cancellation.
- Model discovery uses the same `StreamBudget` with `MODELS_TIMEOUT_DEFAULT` (120s,
  aligned with `STREAM_IDLE_TIMEOUT`; replaces the former hard-coded 15s client timeout),
  configurable via `LENS_MODELS_TIMEOUT_SECS` (positive integer seconds) and exposed as
  `list_models_with_timeout`.

## Consequences
- Adding a provider is a config/preset change, not new transport code.
- Providers without OpenAI-compatible APIs are out of scope.
- Idle, total-deadline, cancellation, framing, and size-limit errors surface as clear
  messages rather than silent hangs or empty answers; provider-supplied error text is
  bounded and redacted before display or logging.
- Custom endpoints require `LENS_API_KEY` or a stored `custom` API key; provider-specific
  key environment variables are intentionally ignored.

## Scope/Files
- `src/ai.rs` (`stream_chat`, `list_models`, `list_models_with_timeout`,
  `parse_openai_sse_data`, `parse_sse_frame`, `SseFrameParser`, `SseLineDecoder`,
  `StreamBudget`, `CancellationToken`, `STREAM_IDLE_TIMEOUT`, `STREAM_TOTAL_TIMEOUT`,
  `MODELS_TIMEOUT_DEFAULT`, `MAX_SSE_LINE_BYTES`, `MAX_ANSWER_BYTES`,
  `MAX_PROVIDER_MESSAGE_BYTES`, `MAX_MODELS_BODY_BYTES`, shared clients)
- `src/config.rs` (`default_endpoint`, `resolve_endpoint`, `resolve_api_key`,
  custom-provider `LENS_API_KEY` requirement)