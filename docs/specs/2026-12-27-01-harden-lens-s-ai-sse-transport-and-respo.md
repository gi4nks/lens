# Spec: Harden Lens's AI SSE transport and response parsing (closing F-03–F-12, documenting F-13 from `docs/ROBUSTNESS-REVIEW.md`) with lossless UTF-8 framing, bounded buffers, explicit provider/error diagnostics with redaction, and trustworthy `/models` discovery, while preserving ADR-005 conformance and the P0 `StreamBudget`/`CancellationToken` timeout work (v4.1.0).

- **Date**: 2026-12-27 04:05:37 +0000
- **Branch**: flow/p1-1-harden-the-ai-sse-transport-20261227
- **Status**: Completed (5/5 tasks)

## Goal

Harden Lens's AI SSE transport and response parsing (closing F-03–F-12, documenting F-13 from `docs/ROBUSTNESS-REVIEW.md`) with lossless UTF-8 framing, bounded buffers, explicit provider/error diagnostics with redaction, and trustworthy `/models` discovery, while preserving ADR-005 conformance and the P0 `StreamBudget`/`CancellationToken` timeout work (v4.1.0).

## Non-Negotiable Constraints

- Scope: `src/ai.rs`, `src/config.rs`, and focused unit tests only; no `prompts/*`, no schema/config-format break, no new dependencies.
- Preserve existing public signatures (`stream_chat`, `list_models`, `parse_openai_sse_data`, `CancellationToken`, `STREAM_TOTAL_TIMEOUT`) and callers (`src/commands.rs`, `src/setup.rs`); keep `parse_openai_sse_data` as a no-panic compatibility helper and add a strict frame parser for `stream_chat` so existing `ai::tests` assertions remain valid.
- Preserve P0 behavior: `StreamBudget` idle (120s) + total wall-clock (600s) deadlines, `CancellationToken` abort, bounded error-body reads, and `safety::redact_secrets` on every provider-supplied string before returning/persisting errors (CONTEXT.md invariant 3).
- Use surgical `edit` changes; no whole-file rewrites unless creating a new test module. Do not run mutating commands during planning.
- Per-task `Verify:` uses fast targeted `cargo test <mod>`; `make lint && make test` (the `[verify]` gate) and `flow complete` handle global lint/full-suite checks.

## Tasks

- [x] **T1**: Byte-level SSE transport hardening: buffer raw `Bytes` until `\n` and decode whole UTF-8 lines (incremental UTF-8 decoder, no per-chunk `from_utf8_lossy`) so split multi-byte sequences survive TCP boundaries (F-07); enforce explicit max newline-free line length and max accumulated `full` answer errors (F-08); skip empty content pieces before `on_chunk` (F-09). Add mocked split-UTF-8, oversized-line, and oversized-answer tests in `src/ai.rs`. | Files: `src/ai.rs`, `docs/adr/005-unified-openai-compatible-provider-layer.md` | Verify: `cargo test ai::tests`
- [x] **T2**: Strict SSE frame semantics: parse `event:` types and top-level `{"error":...}` frames into `Err` with a bounded, `redact_secrets`-masked provider message (F-05); normalize `[DONE]` (trim whitespace/suffix) and explicitly distinguish clean termination from dropped connections or non-standard terminators (F-04); surface malformed/truncated JSON frames as `Err` or explicit diagnostics without panicking (F-03); emit a diagnostic when a stream yields only `reasoning_content` or non-string `content` frames (F-06). Add mocked `event: error`, truncated JSON, `[DONE] ` with whitespace, only-reasoning, and redaction tests. | Files: `src/ai.rs`, `docs/ROBUSTNESS-REVIEW.md` | Verify: `cargo test ai::tests`
- [x] **T3**: Model-discovery hardening in `list_models`: align `/models` timeout with the streaming policy via a configurable timeout with documented default (F-10); include a bounded redacted error body on non-success responses (F-11); distinguish genuinely empty `data: []` from malformed schema / missing `data[].id` with an explicit `Err` (F-12). Add mocked `/models` tests for empty list, malformed schema, non-success response with secret in body, and timeout configuration. | Files: `src/ai.rs` | Verify: `cargo test ai::tests`
- [x] **T4**: Document the `LENS_API_KEY` requirement (and `cfg.api_keys["custom"]` alternative) for `custom` provider endpoints in `src/config.rs` (F-13), with a focused `resolve_api_key` unit test using an isolated env override and no config-format change. | Files: `src/config.rs` | Verify: `cargo test config::tests`
- [x] **T5**: Context sync: update `docs/adr/005-unified-openai-compatible-provider-layer.md` to record hardened SSE framing/caps, strict error/diagnostic propagation with redaction, configurable `/models` timeout default, and `LENS_API_KEY` for custom endpoints; update `CONTEXT.md` only if the module summary needs the new transport constants/contract. | Files: `docs/adr/005-unified-openai-compatible-provider-layer.md`, `CONTEXT.md` | Verify: `flow context check`

## Execution Log

# Progress Log

## Goal
P1 #1 — Harden the AI SSE transport and response parsing in Lens (/srv/data/Projects/github/gi4nks/lens), closing F-03–F-12 from `docs/ROBUSTNESS-REVIEW.md` while preserving ADR-005 conformance and P0 timeout/cancellation work (v4.1.0). Scope: `src/ai.rs`, `src/config.rs`, and focused unit tests. No `prompts/*`, no schema/config format break. 1. Decode SSE by buffering raw bytes until `\n` and decoding whole UTF-8 lines (incremental decoder) so multi-byte UTF-8 sequences split across TCP boundaries are never corrupted with U+FFFD (F-07). 2. Enforce a maximum newline-free SSE line length and a cap on accumulated `full` answer with explicit errors (F-08). 3. Normalize the `[DONE]` terminator (trim whitespace/suffix) and treat non-standard terminators or dropped connections explicitly (F-04). 4. Parse SSE event types and top-level `{"error":...}` frames into `Err` with a bounded, redacted provider message instead of `Ok("")`/partial success (F-05). Surface malformed/truncated JSON frames as `Err` or explicit diagnostics without panicking (F-03). 5. Emit a diagnostic when a stream yields only `reasoning_content` or non-string `content` frames (F-06); skip empty content pieces before invoking `on_chunk` (F-09). 6. Align model-discovery `/models` timeout with the streaming policy or make it configurable (document the default), include a bounded redacted error body on non-success discovery responses (F-11), and distinguish an empty model list from a malformed schema/missing `data[].id` with an explicit `Err` (F-12). Document the `LENS_API_KEY` requirement for `custom` provider endpoints (F-13). 7. Add deterministic Rust tests with mocked SSE streams (split UTF-8, oversized line, `event: error`, truncated JSON, `[DONE] ` with whitespace, only-reasoning frames, malformed `/models` schema) and redaction assertions. 8. Verify `make lint && make test`. `flow complete` will archive the spec, bump, push and `make install`.

Next task: done

## T1 — Byte-level SSE transport hardening: buffer raw `Bytes` until `\n` and decode whole UTF-8 lines (incremental UTF-8 decoder, no per-chunk `from_utf8_lossy`) so split multi-byte sequences survive TCP boundaries (F-07); enforce explicit max newline-free line length and max accumulated `full` answer errors (F-08); skip empty content pieces before `on_chunk` (F-09). Add mocked split-UTF-8, oversized-line, and oversized-answer tests in `src/ai.rs`. [2026-12-27 03:57:33]
- **Verify**: `cargo test ai::tests` passed (auto-verified by `flow`).

## T2 — Strict SSE frame semantics: parse `event:` types and top-level `{"error":...}` frames into `Err` with a bounded, `redact_secrets`-masked provider message (F-05); normalize `[DONE]` (trim whitespace/suffix) and explicitly distinguish clean termination from dropped connections or non-standard terminators (F-04); surface malformed/truncated JSON frames as `Err` or explicit diagnostics without panicking (F-03); emit a diagnostic when a stream yields only `reasoning_content` or non-string `content` frames (F-06). Add mocked `event: error`, truncated JSON, `[DONE] ` with whitespace, only-reasoning, and redaction tests. [2026-12-27 04:01:15]
- **Verify**: `cargo test ai::tests` passed (auto-verified by `flow`).

## T3 — Model-discovery hardening in `list_models`: align `/models` timeout with the streaming policy via a configurable timeout with documented default (F-10); include a bounded redacted error body on non-success responses (F-11); distinguish genuinely empty `data: []` from malformed schema / missing `data[].id` with an explicit `Err` (F-12). Add mocked `/models` tests for empty list, malformed schema, non-success response with secret in body, and timeout configuration. [2026-12-27 04:03:39]
- **Verify**: `cargo test ai::tests` passed (auto-verified by `flow`).

## T4 — Document the `LENS_API_KEY` requirement (and `cfg.api_keys["custom"]` alternative) for `custom` provider endpoints in `src/config.rs` (F-13), with a focused `resolve_api_key` unit test using an isolated env override and no config-format change. [2026-12-27 04:04:26]
- **Verify**: `cargo test config::tests` passed (auto-verified by `flow`).

## T5 — Context sync: update `docs/adr/005-unified-openai-compatible-provider-layer.md` to record hardened SSE framing/caps, strict error/diagnostic propagation with redaction, configurable `/models` timeout default, and `LENS_API_KEY` for custom endpoints; update `CONTEXT.md` only if the module summary needs the new transport constants/contract. [2026-12-27 04:05:22]
- **Verify**: `flow context check` passed (auto-verified by `flow`).
