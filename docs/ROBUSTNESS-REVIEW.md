# Robustness Review — AI Integration, Goal/Fast-Path, and Daemon RPC

Date: 2026-12-26

### Remediation Status (2026-12-27)

- **F-07, F-08, F-09 — Closed:** `SseLineDecoder` buffers raw bytes and decodes
  whole UTF-8 lines, caps newline-free line length (`MAX_SSE_LINE_BYTES`) and
  accumulated answer size (`MAX_ANSWER_BYTES`), and skips empty content deltas.
- **F-03–F-06 — Closed:** `SseFrameParser` / `parse_sse_frame` enforce strict
  SSE frame semantics: `[DONE]` is normalized (trimmed, case-folded, stray
  suffix accepted; truncated variants report a non-standard terminator error),
  EOF without `[DONE]` is distinguished from clean termination (explicit error
  on an empty response, stderr diagnostic on a partial response), `event: error`
  and top-level `{"error": ...}` frames return bounded `redact_secrets`-masked
  messages, malformed JSON `data:` frames return explicit errors without
  panicking, and reasoning-only/non-string content streams emit a diagnostic.
  `parse_openai_sse_data` retains its no-panic `Option<String>` contract.

### Complete F-01–F-48 Disposition Register

All 48 findings below are reconciled against shipped code. `Closed` means the
recommended fix (or an equivalent documented control) landed in the P0/P1/P2
remediation passes; line references are to the current tree, not the original
2026-12-26 review snapshot.

| ID | Disposition | Current `path:line` evidence |
|---|---|---|
| F-01 | Closed — bounded error body (`ERROR_BODY_TIMEOUT` = 5s) under `StreamBudget` | `src/ai.rs:14,83-141,427-438` |
| F-02 | Closed — `CancellationToken`, total wall-clock deadline (`STREAM_TOTAL_TIMEOUT` = 600s), propagated from REPL, goal loop, and daemon | `src/ai.rs:13,45-81,83-141,394-405`; `src/repl.rs:108-136`; `src/goal.rs:864-883`; `src/daemon.rs:288-317,333-340` |
| F-03 | Closed — malformed JSON `data:` frames return `Err` via `parse_sse_frame` / `SseFrameParser`; `parse_openai_sse_data` keeps no-panic `Option<String>` | `src/ai.rs:220-276,281-332,440-492` |
| F-04 | Closed — trimmed/case-folded `[DONE]` normalization; truncated variants report a non-standard terminator error | `src/ai.rs:220-239,310-332,493-529` |
| F-05 | Closed — `event: error`, top-level `{"error": ...}` and plain 200 JSON error frames return bounded `redact_secrets`-masked errors | `src/ai.rs:180-218,220-244,287-308` |
| F-06 | Closed (diagnostic) — `NoText` frames set reasoning/non-string flags; `no_text_diagnostic` explains empty output; single-string API unchanged | `src/ai.rs:245-264,335-342,462-469,510-529` |
| F-07 | Closed — `SseLineDecoder` buffers raw bytes and decodes whole UTF-8 lines | `src/ai.rs:344-392,440-491` |
| F-08 | Closed — `MAX_SSE_LINE_BYTES` (1 MiB) and `MAX_ANSWER_BYTES` (16 MiB) caps | `src/ai.rs:16,18,347-391,448-460` |
| F-09 | Closed — empty content pieces skipped before `on_chunk` | `src/ai.rs:448-461` |
| F-10 | Closed — `MODELS_TIMEOUT_DEFAULT` (120s) + `LENS_MODELS_TIMEOUT_SECS` override, `list_models_with_timeout` | `src/ai.rs:21-37,556-631` |
| F-11 | Closed — bounded, redacted error body on non-success `/models` responses | `src/ai.rs:535-554,575-595` |
| F-12 | Closed — missing `data` array or `data[].id` string returns an explicit schema error | `src/ai.rs:606-626` |
| F-13 | Documented operational control — `custom` provider requires `LENS_API_KEY` or `api_keys["custom"]`; no env widening | `src/config.rs:165-170,223-243`; `docs/adr/005-unified-openai-compatible-provider-layer.md:41,61,71` |
| F-14 | Closed (documented) — `MAX_GOAL_STEPS` = 8 explicitly documented as a model-turn cap, not tool-call count | `src/goal.rs:20-26,864-1035` |
| F-15 | Closed — fail-closed `eval_turn_with_binary(..., "stop", ...)` on every `done`, including the final turn | `src/goal.rs:924-947` |
| F-16 | Closed — `redact_goal_line` / `redact_bounded` on parse errors, stderr, and transcript | `src/goal.rs:61-68,397-437,891-920` |
| F-17 | Closed — `bound_transcript` by turns/chars/bytes plus redacted `StreamProgress::on_chunk` | `src/goal.rs:37-39,73-104,122-203,869-884` |
| F-18 | Closed — `sanitize_goal_record` / `save_goal_record` redact every persisted `GoalRecord` string field including `objective` and `cwd` | `src/goal.rs:205-213,327-382`; existing `goals.json` may still hold pre-redaction values |
| F-19 | Closed — `GoalsLock` (flock), `load_goal_records_checked` reports corrupt JSON, unique nonce temp names + atomic rename | `src/goal.rs:237-254,256-305,307-380` |
| F-20 | Closed — `validate_resume_cwd` enforces canonical workspace containment and `resume_goal_with_confirm` requires explicit confirmation | `src/goal.rs:474-525,564-635` |
| F-21 | Closed — `goal_nonce` + monotonic `generate_goal_id` suffix | `src/goal.rs:237-254` |
| F-22 | Closed — `goal_grounding` injects bounded redacted `build_cwd_context` + `extract_mentioned_files_context` every turn; `build_resume_transcript` on resume | `src/goal.rs:106-119,529-563,869-873`; `src/tools.rs:133-240` |
| F-23 | Closed — ASCII case-fold only in `strip_prefix_word`; verbatim command, `?` stripped only from resume keyword | `src/fastpath.rs:78-117`; `src/repl.rs:612-623` |
| F-24 | Closed — `CMD_PREFIXES` ordered longest-first | `src/fastpath.rs:23-34,78-85` |
| F-25 | Closed — preposition stripping limited to `KNOWN_COMMANDS` (unless a real git remote); exact command echoed before gating | `src/fastpath.rs:36-39,119-168,170-195`; `src/repl.rs:616-623` |
| F-26 | Closed — `GIT_REMOTE_TIMEOUT_SECS` (2s) via `run_with_timeout`; `MAX_PLAN_BYTES` (64 KiB) via `file.take` | `src/fastpath.rs:61-68,172-205`; `src/tools.rs:318-357` |
| F-27 | Closed — `FastPath::FlowLoop` uses `spawn_bg_action` → `enforce_policy` (Harriet + `SafetyChecker` + confirmation) | `src/repl.rs:405-437,643-654`; `src/policy.rs:58-133` |
| F-28 | Closed (mitigated) — `checked_within_workspace` re-verifies at use time; TOCTOU/`openat(O_NOFOLLOW)` limitation explicitly documented | `src/tools.rs:27-33,82-84,516-518,700-703,776-813` |
| F-29 | Closed — `fs.write_file` routed through `resolve_within_workspace` + `checked_within_workspace`, resolved destination shown in confirmation | `src/tools.rs:35-80,754-824` |
| F-30 | Closed — `AGENTS.md`/`README.md`, `project.inspect`, and mentioned-file reads canonicalized and re-checked before read | `src/tools.rs:162-180,207-236,613-646` |
| F-31 | Closed — `rg --` + `GREP_TIMEOUT_SECS` (30s) and POSIX `grep -e --` fallback; `GIT_TOOL_TIMEOUT_SECS` (15s); uniform output redaction | `src/tools.rs:15-17,99-102,415-434,562-612,1023` |
| F-32 | Closed — `drain_stream` concurrently drains stdout/stderr under `run_command_async`; `run_with_timeout_split` avoids blocking async workers | `src/tools.rs:244-265,283-316,318-357` |
| F-33 | Closed — `process_group(0)` on spawn and `kill_process_group` (negative-PID `SIGKILL`) on timeout | `src/tools.rs:267-281,289-310` |
| F-34 | Closed — alias check against `list_ssh_hosts_in`, explicit check allowlist, `SSH_TOOL_TIMEOUT_SECS` (15s), `gate_tool`, output redaction | `src/tools.rs:17,387-393,896-979,1023` |
| F-35 | Closed — redacted prompts/audit/tool outputs/transcripts; `choice_confirm` + `confirm_choice_raw` supports `[y/N/a]` at final confirmation only | `src/safety.rs:150-215,253`; `src/policy.rs:51-55,123-177`; `src/tools.rs:99-102,436-469,1023`; `src/goal.rs:61-68` |
| F-36 | **Info baseline (no action)** — fail-open Harriet bridge with local `SafetyChecker` fallback behaves as designed; regression tests retained | `src/harriet.rs:49-53,79-160,197-265`; `src/policy.rs:84-99` |
| F-37 | Closed — `kill_probe` returns raw errno; `pid_alive_from_probe` treats `EPERM` as alive and `ESRCH` as dead | `src/daemon.rs:754-783` |
| F-38 | Closed — exact `LENS_PROCESS_NAMES`, `/proc/<pid>/exe` + comm + UID + start-time identity (`proc_identity_is_lens`, `pid_is_lens`) | `src/daemon.rs:661-664,819-861` |
| F-39 | Closed — `DaemonMeta` binds PID, `/proc` start time, and socket inode; `unlink_owned_daemon_files` refuses mismatched state | `src/daemon.rs:676-752` |
| F-40 | Closed — `detect_live_daemon` aborts startup without touching live state; PID/meta write failures roll back the listener | `src/daemon.rs:451-484,486-537` |
| F-41 | Closed — SIGTERM/SIGINT handlers unlink only owned socket/PID/meta files on shutdown | `src/daemon.rs:503-507,568-575,738-752` |
| F-42 | Closed — `resolve_daemon_cwd` constrains client `cwd` to the canonicalized daemon workspace for `Ask`, `Goal`, and `GoalNonInteractive` | `src/daemon.rs:98-147,325-397` |
| F-43 | Closed — bounded inbound lines/concurrency, per-request deadline, disconnect/deadline cancellation, bounded response line | `src/daemon.rs:17-32,159-210,281-419,620-659` |
| F-44 | Closed — interactive `DaemonRequest::Goal` rejected with structured error; opt-in `GoalNonInteractive` enforces `ApprovalMode::NonInteractiveStrict` (Harriet and `SafetyChecker` must both be present and clean; no stdin prompts) | `src/daemon.rs:36-54,355-397`; `src/policy.rs:58-133` |
| F-45 | Closed — mtime/length-invalidated `ConfigCache` and `DaemonResponse::redacted` applied to every response field | `src/daemon.rs:57-78,222-275,305,412` |
| F-46 | Closed — `wait_for_daemon_exit` polls process and listener until exit before `cleanup_stopped_daemon_files` | `src/daemon.rs:29-32,912-956,1018-1029` |
| F-47 | Closed — `signal_terminate` propagates `errno` as an error, leaving daemon files intact on kill failure | `src/daemon.rs:863-874,1018-1025` |
| F-48 | Closed — connect/write/read timeouts plus `stale_socket_response_error` hint on EOF/reset | `src/daemon.rs:23-26,579-616,620-659` |

Disposition totals: 46 Closed, 1 documented operational control (F-13), and 1
Info baseline (F-36); F-36 requires no action beyond retaining the fail-open
Harriet regression coverage.

**Structural recommendations intentionally not attempted (R1/R5/R6):** R1
(break the `repl.rs <-> commands.rs` cycle and replace the 12-argument state
vector), R5 (split `commands.rs`, `tools.rs`, and `repl.rs` into cohesive
submodules), and R6 (single tool descriptor registry and slash-command table)
from `docs/ARCHITECTURE-DEPENDENCY-REPORT.md:493,577,595` were deliberately left
out of scope; remediation stayed surgical within the existing module boundaries.

## Scope and Method

Static source review of the native Rust crate (`src/`) for robustness: error
handling, timeout behavior, SSE parsing edge cases, workspace confinement
(`resolve_within_workspace` in `src/tools.rs`), and daemon lifecycle
(PID-reuse checks, socket cleanup in `src/daemon.rs`). Review targets are
`src/ai.rs`, `src/goal.rs`, `src/fastpath.rs`, `src/daemon.rs`, and
`src/tools.rs`, cross-checked against `docs/adr/005-unified-openai-compatible-provider-layer.md`,
`docs/adr/006-unix-socket-daemon-rpc.md`,
`docs/adr/007-workspace-confined-tools-and-goal-loop.md`, and Domain
Invariants 1–6 in `CONTEXT.md` (grounding, workspace confinement, policy
gating, fail-open Harriet bridge, secret redaction, SQLite/FTS5 history).

Method: trace each public entry point and its helper calls, read the exact
control flow for error/timeout/parse branches, then compare observed behavior
with the ADR decision and consequence statements. No live provider or daemon
traffic is used; findings are code-evidenced only.

### Severity Rubric

| Severity | Definition |
|---|---|
| **High** | Can hang the UI/daemon indefinitely, silently return wrong or fabricated model output, or violate a `CONTEXT.md` safety invariant (1–6). |
| **Medium** | Degrades diagnosability, loses data/metadata, or allows unbounded resource growth under adversarial or malformed provider input; no invariant breach. |
| **Low** | Minor deviation from an ADR statement or incomplete edge-case handling with a clear, bounded impact. |
| **Info** | Conforming behavior worth recording as baseline evidence; no action required. |

### Evidence Rule

Every finding cites exact `path:line` (or `path:start-end`) references for both
the observed implementation and the contrasting ADR/invariant statement.
Line numbers refer to the files as of 2026-12-26. Where a finding depends on
multiple sites, all are listed; claims without a `path:line` citation are
explicitly marked as review observations rather than defects.

## AI Integration Layer (src/ai.rs)

This section is the detailed review of `src/ai.rs` and its configuration
contract in `src/config.rs`.

### Timeout Model and Cancellation

- **High — non-success error body is not bounded by `STREAM_IDLE_TIMEOUT`.**
  `STREAM_IDLE_TIMEOUT` (120s, `src/ai.rs:8`) wraps `req.send()`
  (`src/ai.rs:69-78`) and each `stream.next()` (`src/ai.rs:94-101`), but on a
  non-2xx response the error body is read with an unbounded `resp.text().await`
  (`src/ai.rs:80-86`). The shared stream client sets only `connect_timeout(5s)`
  and no overall request timeout (`src/ai.rs:10-18`), so a provider that
  returns headers with an error status and then trickles or stalls the body
  can block the calling REPL/daemon task indefinitely. ADR-005 states the
  120s idle timeout is "applied to both response headers and each stream
  chunk" (`docs/adr/005-unified-openai-compatible-provider-layer.md:24-26`);
  this is literally true, but leaves the error-body read unprotected.

- **High — no total wall-clock timeout and no cancellation token.**
  `stream_chat` takes only `cfg`, `system_prompt`, `user_prompt`, and
  `on_chunk` (`src/ai.rs:44-51`); it accepts no `CancellationToken` or
  `AbortSignal` equivalent, and the 120s bound is strictly *per idle gap*
  (`src/ai.rs:69`, `src/ai.rs:94`). A slow provider that emits one chunk
  every 119s can keep a stream alive forever, and a caller (REPL Ctrl+C,
  daemon client disconnect, or goal budget expiry) cannot interrupt an in-flight
  request. This is a stronger requirement than ADR-005's "idle timeout" claim
  (`docs/adr/005-unified-openai-compatible-provider-layer.md:24-26`) and is
  relevant to `CONTEXT.md` invariant 6 (grounded answers via the budgeted
  `/goal` loop): a budgeted goal loop cannot enforce its budget on a
  non-cancellable `stream_chat` call.

- **Info — connect timeout is set on both shared clients.**
  `shared_stream_client` and `shared_api_client` both set
  `.connect_timeout(Duration::from_secs(5))` (`src/ai.rs:14`,
  `src/ai.rs:24`); `shared_api_client` additionally sets
  `.timeout(Duration::from_secs(15))` (`src/ai.rs:25`).

### SSE Parsing (`parse_openai_sse_data`, src/ai.rs:31-42)

- **Medium — malformed JSON is silently discarded.**
  `serde_json::from_str(data).ok()?` (`src/ai.rs:35`) converts every parse
  failure into `None`, and `stream_chat` simply skips `None` results
  (`src/ai.rs:114-117`). A truncated or non-JSON payload therefore produces
  an incomplete answer with `Ok(full)` (`src/ai.rs:122`), which conflicts
  with ADR-005's "Idle-timeout errors surface as clear messages rather than
  silent hangs" (`docs/adr/005-unified-openai-compatible-provider-layer.md:31`)
  in spirit: transport failures are surfaced, but malformed content frames are
  silent. Existing tests assert only `None` for malformed input
  (`src/ai.rs:168-213`), codifying the no-panic behavior without signaling it
  to the caller.

- **Medium — `[DONE]` uses exact-string matching.**
  `if data == "[DONE]" { return None; }` (`src/ai.rs:32-34`) does not trim
  the payload before comparison; `stream_chat` trims `data.trim()`
  (`src/ai.rs:113`), so a normal `data: [DONE]` line is recognized, but a
  `[DONE]` payload with embedded whitespace or a stray suffix falls through
  to `serde_json::from_str`, fails, and is silently ignored. The stream still
  terminates on EOF, but a non-standard terminator is indistinguishable from
  a dropped connection.

- **Medium — SSE `error` events and non-`data:` lines are ignored.**
  The frame loop only acts on lines with `strip_prefix("data:")`
  (`src/ai.rs:112-118`); `event: error`, `id:`, `retry:`, and comment lines
  are dropped. Furthermore, `parse_openai_sse_data` only reads
  `choices[0].delta.content` (`src/ai.rs:36-41`): an OpenAI-compatible
  `{"error": {...}}` body delivered as a `data:` frame (or a top-level
  `error` object on a 200 stream) parses to `None` and is never converted
  into an `Err`. This can turn an upstream model error into an empty or
  partial successful answer, violating ADR-005's clear-error-surface
  consequence (`docs/adr/005-unified-openai-compatible-provider-layer.md:31`)
  and weakening `CONTEXT.md` invariant 6 (grounding).

- **Medium — `reasoning_content` and non-string `content` are dropped.**
  Only `delta.content` as `&str` is returned (`src/ai.rs:38-41`). Providers
  that emit reasoning in `delta.reasoning_content` (e.g. Qwen-style
  thinking streams) or structured/non-string content blocks yield `None`
  (`src/ai.rs:202-206` tests the numeric `content` case). This is a deliberate
  single-string API, but there is no diagnostic when a stream produces only
  non-string or reasoning frames: the caller receives `Ok("")` instead of an
  error explaining why nothing was rendered.

- **Info — empty `choices` and missing `delta`/`content` return `None`.**
  `v.get("choices")?.get(0)?.get("delta")?.get("content")?.as_str()`
  (`src/ai.rs:36-41`) handles missing/empty arrays, role-only deltas, and
  `finish_reason`-only frames without panicking, as asserted by
  `src/ai.rs:180-212`.

### Byte-Chunk Handling and Buffer Growth (src/ai.rs:106-119)

- **High — `String::from_utf8_lossy` is applied per arbitrary network chunk.**
  `buf.push_str(&String::from_utf8_lossy(&bytes))` (`src/ai.rs:106`) decodes
  each `bytes` chunk independently before appending to the line buffer. A
  multi-byte UTF-8 sequence (or multi-byte JSON escape content) split across
  TCP/SSE chunk boundaries is replaced with U+FFFD in each half, corrupting
  streamed text and potentially breaking `serde_json::from_str` on the
  resulting line (`src/ai.rs:35`). For example, `é` (`C3 A9`) split as
  `C3` | `A9` becomes two replacement characters. Buffering raw `Bytes`
  until a newline and decoding whole lines (or using an incremental UTF-8
  decoder) is required for lossless streaming.

- **Medium — `buf` has no size cap on line accumulation.**
  `buf` grows by every decoded chunk (`src/ai.rs:106`) and is only drained
  when a `\n` is found (`src/ai.rs:108-110`). A provider that emits a very
  long line without a newline (or never emits newlines) can exhaust memory;
  there is no maximum line length and no cap on `full` (`src/ai.rs:89`,
  `src/ai.rs:115`). `stream_chat` also retains the entire accumulated answer
  in `full` while invoking `on_chunk` (`src/ai.rs:115-116`), which is needed
  for its `Result<String, String>` contract but unbounded.

- **Low — `on_chunk` receives `Some("")` for empty content deltas.**
  `parse_openai_sse_data` returns `Some("")` for `"content": ""`
  (`src/ai.rs:196-200`) and `stream_chat` calls `on_chunk(&piece)`
  unconditionally (`src/ai.rs:114-117`), so callers see empty callbacks
  (harmless if the callback ignores empty strings, but relevant to
  streaming Markdown renderers).

### Model Discovery (`list_models`, src/ai.rs:125-154)

- **Medium — 15s timeout is a total client timeout, not the 120s stream idle timeout.**
  `list_models` uses `shared_api_client()` with `.timeout(Duration::from_secs(15))`
  (`src/ai.rs:25`, `src/ai.rs:130`). ADR-005 scopes the 120s idle timeout
  to streaming (`docs/adr/005-unified-openai-compatible-provider-layer.md:24-26`),
  so this is consistent with the ADR, but a slow hosted `/models` endpoint
  will fail after 15s while streaming is allowed 120s.

- **Low — non-success responses discard the error body.**
  `return Err(format!("HTTP {}", resp.status()))` (`src/ai.rs:139-141`)
  reports only the status code, unlike `stream_chat` which includes the body
  (`src/ai.rs:86`). This makes 401/403/404 model-list failures harder to
  diagnose (compare the `parmenide` virtual-host note in `AGENTS.md`).

- **Medium — silent empty-model fallback.**
  `v.get("data").and_then(...).map(...).unwrap_or_default()`
  (`src/ai.rs:146-153`) returns `Ok(vec![])` when `data` is missing, is not
  an array, or has no string `id` fields. A schema-mismatched or empty
  provider response is indistinguishable from a genuinely empty model list,
  again without surfacing a clear error as intended by ADR-005
  (`docs/adr/005-unified-openai-compatible-provider-layer.md:31`).

### Configuration Contract (`src/config.rs:207-238`)

- **Info — endpoint resolution.** `resolve_endpoint`
  (`src/config.rs:207-215`) trims a configured `cfg.endpoint`, falls back to
  `default_endpoint(&cfg.provider)` (`src/config.rs:151-160`), and strips
  trailing slashes. `stream_chat` appends `/chat/completions`
  (`src/ai.rs:55`) and `list_models` appends `/models` (`src/ai.rs:128`),
  matching ADR-005 (`docs/adr/005-unified-openai-compatible-provider-layer.md:18-20`).
  Provider presets are `openrouter`, `ollama`, `omlx`, `opencode`, `openai`,
  and `gemini`, plus an arbitrary `http(s)://` custom endpoint
  (`src/config.rs:151-160`, `src/config.rs:171-205`).

- **Info — API key resolution.** `resolve_api_key`
  (`src/config.rs:217-238`) first uses a non-empty `cfg.api_keys` entry
  keyed by lowercased provider name, then falls back to provider-specific
  environment variables (`OPENROUTER_API_KEY`, `OPENAI_API_KEY`,
  `GEMINI_API_KEY`/`GOOGLE_API_KEY`, `GLB_OMLX_API_KEY`/`OMLX_API_KEY`,
  `OPENCODE_API_KEY`, and `LENS_API_KEY` for other providers). Both
  `stream_chat` (`src/ai.rs:65-67`) and `list_models`
  (`src/ai.rs:131-133`) apply it as `bearer_auth`, matching ADR-005
  (`docs/adr/005-unified-openai-compatible-provider-layer.md:22-23`).

- **Low — custom provider env-key gap.** When `cfg.provider == "custom"`
  (set by `apply_endpoint_target` for an `http(s)://` target,
  `src/config.rs:175-184`), `resolve_api_key` falls into the `_` arm and
  only checks `LENS_API_KEY` (`src/config.rs:228`), not the provider-specific
  variables that may have been configured for the underlying service
  (`src/config.rs:222-229`).

### ADR-005 Conformance

ADR-005 (`docs/adr/005-unified-openai-compatible-provider-layer.md:16-35`)
is substantively conformed to on architecture and transport shape:

| ADR-005 statement | Observed implementation | Verdict |
|---|---|---|
| Single OpenAI-compatible client for all model traffic (`...:16-19`) | `stream_chat` POSTs `{endpoint}/chat/completions` with `stream: true`, parses `data:` SSE via `parse_openai_sse_data`, calls `on_chunk` (`src/ai.rs:44-123`) | Conforms |
| `list_models` GETs `{endpoint}/models`, extracts `data[].id` (`...:20`) | `src/ai.rs:125-154` | Conforms, but silent empty fallback on schema mismatch |
| Provider presets in `src/config.rs`, endpoint override, bearer key (`...:21-23`) | `src/config.rs:151-160,207-238`; `src/ai.rs:65-67,131-133` | Conforms |
| Shared reqwest client with 120s idle timeout on response headers and each stream chunk (`...:24-26`) | `STREAM_IDLE_TIMEOUT` wraps `req.send()` and `stream.next()` (`src/ai.rs:8,69,94`); shared clients have 5s connect timeout (`src/ai.rs:14,24`) | Conforms literally; gaps on `resp.text()` (`src/ai.rs:82-85`), total wall-clock bound, and cancellation |
| Adding a provider is config/preset change, not transport code (`...:29`) | No per-provider HTTP code in `src/ai.rs` | Conforms |
| "Idle-timeout errors surface as clear messages rather than silent hangs" (`...:31`) | Timeout `Err` strings are explicit (`src/ai.rs:71-77,96-101`), but malformed SSE, SSE `error` frames, and missing `data` are silent (`src/ai.rs:35,112-118,146-153`) | Partial — error-body timeout and SSE error propagation remain open |

Net assessment: the unified transport/preset design is in place; the
robustness gaps are (1) unbounded error-body read, (2) missing total
deadline and cancellation, (3) per-chunk lossy UTF-8 decoding and unbounded
line buffering, and (4) silent dropping of malformed/`error` SSE frames and
empty model-list schemas. `CONTEXT.md` invariant 6 (grounded answers) is
indirectly affected by (2) and (4) because a stalled or erroring provider can
yield an empty or partial answer presented as success.

## Goal Loop and Fast Path

This section reviews `src/goal.rs` (`run_goal`, `run_goal_async`,
`resume_goal`, `execute_goal_loop`, `parse_goal_action`,
`save_goal_record`), its call sites in `src/daemon.rs` and `src/repl.rs`,
and the deterministic `?` fast path in `src/fastpath.rs` with its gated
handoff in `src/repl.rs`.

### Goal Budget, Persistence, and Local Confinement (`src/goal.rs`)

- **Medium — `MAX_GOAL_STEPS = 8` bounds model turns, not useful actions.**
  `steps_taken = step` is set before the provider call (`src/goal.rs:230-231`),
  but three branches consume a step without performing any tool call:
  `parse_goal_action` errors `continue` after echoing the error into the
  transcript (`src/goal.rs:249-259`), a rejected Harriet `stop` verification
  `continue`s (`src/goal.rs:263-276`), and a repeated tool call emits one
  warning then `continue`s (`src/goal.rs:294-316`). A model that repeatedly
  emits malformed JSON or an already-seen tool call exhausts the budget with
  zero progress and finishes as `budget_exhausted` (`src/goal.rs:348-359`).
  ADR-007 claims the 8-step budget "bound[s] cost and prevent[s] infinite
  loops" (`docs/adr/007-workspace-confined-tools-and-goal-loop.md:58-60`);
  turns are bounded, but because `stream_chat` has no total wall-clock
  deadline or cancellation (`src/ai.rs:44-51`, `src/ai.rs:69`, `src/ai.rs:94`),
  neither total cost nor elapsed time is bounded (see Timeout Model above).

- **Medium — Harriet `stop` verification is one-shot and skipped on the final step.**
  `harriet_stop_checked` is set to `true` on the first `Done`
  (`src/goal.rs:228`, `src/goal.rs:263-276`), so any later `done` summary
  bypasses `eval_turn("stop", ...)` entirely; additionally the condition
  `step < MAX_GOAL_STEPS` (`src/goal.rs:263`) disables verification on step 8.
  Both paths accept `Done` and persist `status: "completed"`
  (`src/goal.rs:277-287`) without a fresh stop check. This deviates from
  ADR-007's "When Harriet is enabled, `eval_turn("stop", ...)` verifies the
  model's `done` summary before accepting completion"
  (`docs/adr/007-workspace-confined-tools-and-goal-loop.md:50-52`) and weakens
  `CONTEXT.md` invariant 6 (grounded answers).

- **Medium — tolerant `parse_goal_action` echoes unbounded unredacted model text.**
  `parse_goal_action` strips fenced blocks and falls back to the first `{` to
  last `}` slice (`src/goal.rs:89-108`), so surrounding prose is tolerated,
  but on failure `Err(format!("Invalid JSON action from model: {}", cleaned))`
  (`src/goal.rs:109`) embeds the entire cleaned reply. `execute_goal_loop`
  prints that error to stderr (`src/goal.rs:252`) and appends it verbatim to
  the transcript (`src/goal.rs:253-256`) without calling `redact_secrets`;
  the transcript is then sent back to the provider (`src/goal.rs:232`).
  `CONTEXT.md` invariant 3 requires secrets to be redacted before printing or
  persistence; here redaction happens only later inside `save_goal_record`
  (`src/goal.rs:50-52`) and never for stderr output.

- **Medium — unbounded transcript accumulation and no streaming progress.**
  Each of the (up to 8) turns passes the entire `transcript` to `stream_chat`
  with an empty callback `|_| {}` (`src/goal.rs:232`), and every tool result
  is appended in full (`src/goal.rs:340-343`). Individual tool outputs are
  truncated (`src/tools.rs:313`, `src/tools.rs:368`, `src/tools.rs:725`), but
  the cumulative transcript has no byte cap or context budget, while the user
  sees no streaming tokens or per-step progress until the whole turn returns.
  This compounds the missing provider cancellation/deadline noted in the AI
  Integration Layer and conflicts with the bounded-cost intent of ADR-007
  (`docs/adr/007-workspace-confined-tools-and-goal-loop.md:20-22`, `...:58-60`).

- **Medium — `save_goal_record` redacts only `summary` and `transcript`.**
  `sanitized.summary` and `sanitized.transcript` pass through `redact_secrets`
  (`src/goal.rs:50-52`), while `objective` and `cwd` are written unchanged
  into `~/.lens/goals.json` (`GoalRecord` at `src/goal.rs:17-28`; constructed
  with `goal_desc.into()` and `cwd.display().to_string()` at
  `src/goal.rs:236-245`, `src/goal.rs:278-287`, `src/goal.rs:300-309`,
  `src/goal.rs:350-359`). Credentials supplied in a goal objective or secret
  path components are persisted unmasked, violating `CONTEXT.md` invariant 3
  ("Secrets must be redacted before anything is written to the SQLite history
  store or printed back to the user", generalized here to goal persistence).

- **Medium — unlocked read-modify-write and PID-named temp file race.**
  `save_goal_record` reads all records (`load_goal_records`,
  `src/goal.rs:37-43`), mutates the vector (`src/goal.rs:53-56`), writes to
  `goals.json.tmp.<pid>` (`src/goal.rs:59-64`), and renames (`src/goal.rs:65-68`)
  without any file lock. The daemon accepts each connection in its own task
  (`src/daemon.rs:146-153`) and every `Goal` RPC calls `save_goal_record`
  (`src/daemon.rs:78-90`), so concurrent goals in one process reuse the same
  temp filename and can clobber each other's writes or lose records; separate
  processes race on the read-modify-write sequence. `load_goal_records` also
  silently returns `Vec::new()` on malformed JSON (`src/goal.rs:42`), so the
  next save replaces a corrupt file with a single record. ADR-007 promises
  "written atomically via a temp file + rename" and "capped at 50 records"
  (`docs/adr/007-workspace-confined-tools-and-goal-loop.md:54-57`): rename is
  atomic, but the load-modify-save cycle is not.

- **Medium — `resume_goal` trusts the persisted `cwd` without workspace validation.**
  `resume_goal` selects `existing.cwd` whenever `Path::new(&existing.cwd).is_dir()`
  (`src/goal.rs:137-141`), with no canonicalization or check that the directory
  is still the user's active workspace; `existing.objective` and `existing.cwd`
  are then reused in `execute_goal_loop` (`src/goal.rs:161-169`), where tools
  run against `cwd` (`src/goal.rs:332`). A moved/deleted workspace silently
  falls back to `fallback_cwd` (`src/goal.rs:140`), while a still-existing
  unrelated directory becomes the new tool root. ADR-007 states `resume_goal`
  continues "in the recorded cwd when it still exists"
  (`docs/adr/007-workspace-confined-tools-and-goal-loop.md:54-57`), and
  `CONTEXT.md` invariant 1 confines tools to the current workspace root.

- **Low — `goal-{secs}-{pid}` IDs collide within the same second and process.**
  `run_goal_async` builds the ID from `now_secs()` and `std::process::id()`
  (`src/goal.rs:178`, `src/goal.rs:30-35`). Two goals started in the same
  second in one process share an ID, and `save_goal_record` removes records
  with the same ID before inserting (`src/goal.rs:54-55`), silently replacing
  the earlier record; `resume_goal` deliberately reuses `existing.id`
  (`src/goal.rs:161-169`), which likewise replaces the prior record instead
  of preserving distinct runs.

- **Info — tool dispatch and `run_command` gating hold at the tool boundary.**
  `execute_tool` routes filesystem paths through `resolve_within_workspace`,
  which canonicalizes root and target and returns "Path escapes workspace"
  for anything outside (`src/tools.rs:20-36`, `src/tools.rs:293-347`), and
  `run_command` applies `eval_tool("Bash", ...)` before `SafetyChecker::check`
  plus `confirm_stdin` (`src/tools.rs:688-719`), with a 30s `run_with_timeout`
  and output truncation (`src/tools.rs:719-725`). This matches ADR-007's
  confinement and double-gating decision
  (`docs/adr/007-workspace-confined-tools-and-goal-loop.md:27-37`, `...:60-62`)
  and `CONTEXT.md` invariants 1 and 2; the goal-loop-level weaknesses above
  are in grounding, persistence, transcript handling, and ID/cwd selection,
  not in `resolve_within_workspace` itself.

### ADR-007 Deviations in Goal Grounding

- **High — `build_cwd_context` and `extract_mentioned_files_context` are never called in `execute_goal_loop`.**
  `src/goal.rs:1-13` imports neither helper, and `execute_goal_loop`
  (`src/goal.rs:190-232`) supplies only `cwd.display()` and the OS plus a
  static tool catalog in `system_prompt` (`src/goal.rs:200-223`), and an
  initial `Goal: ...` line plus optional Harriet prompt context
  (`src/goal.rs:180-186`). `resume_goal` likewise rebuilds only the persisted
  transcript and optional user guidance (`src/goal.rs:142-154`). Meanwhile
  `build_cwd_context` (`src/tools.rs:81`) and
  `extract_mentioned_files_context` (`src/tools.rs:130`) are implemented but
  only used by the daemon `Ask` path for `build_cwd_context`
  (`src/daemon.rs:56-62`), not by any goal loop. ADR-007 explicitly states
  "Each turn's transcript is grounded with `build_cwd_context` (directory
  listing, git branch, AGENTS.md/README excerpt) and
  `extract_mentioned_files_context` (up to two mentioned workspace files)"
  (`docs/adr/007-workspace-confined-tools-and-goal-loop.md:44-46`), and
  `CONTEXT.md` invariant 6 requires grounded answers. Without per-turn CWD
  context, the model must discover everything through extra tool turns,
  accelerating budget exhaustion and increasing the risk of ungrounded `done`
  summaries.

- **Info — catalog, action format, and stagnation guard conform to ADR-007.**
  The system prompt enumerates the canonical tool names and a single JSON
  action (`src/goal.rs:200-223`), `parse_goal_action` accepts fenced or bare
  JSON (`src/goal.rs:89-110`), and repeated identical `tool:args` signatures
  warn once then abort as `stagnated`
  (`src/goal.rs:225-226`, `src/goal.rs:294-316`), matching ADR-007
  (`docs/adr/007-workspace-confined-tools-and-goal-loop.md:39-50`, `...:58-60`).

### Fast Path Robustness

- **Medium — whole-query lowercasing and unconditional `?` stripping corrupt shell payloads.**
  `match_fast_path` lowercases the entire query and strips a trailing `?`
  before any prefix or command extraction (`src/fastpath.rs:61-66`). Both
  transformations apply to the shell command itself, so case-sensitive paths,
  flags, environment values, and literal arguments are altered (e.g.
  `fai make TARGET=Release` becomes `make target=release`), and
  `fai echo hello?` loses its trailing `?`. The resulting `FastPath::Cmd`
  payload is passed directly to `maybe_run_cmd_action` and executed verbatim
  by `run_cmd_action` (`src/repl.rs:597-619`, `src/repl.rs:277`,
  `src/repl.rs:320`) after policy gating. `CONTEXT.md` invariant 2 requires
  policy gating (which is present), but no invariant permits silently
  mutating the user's command; this also diverges from the fast path's stated
  role of extracting an explicit shell command
  (`src/fastpath.rs:1-10`).

- **Low — `esegui il` prefix is unreachable, shadowed by `esegui`.**
  `CMD_PREFIXES` lists `"esegui"` before `"esegui il"`
  (`src/fastpath.rs:23-34`), and the loop returns on the first match
  (`src/fastpath.rs:69-75`). For input like `esegui il make build`,
  `strip_prefix_word(..., "esegui")` succeeds with remainder
  `"il make build"`, so `extract_command` returns `"il make build"` and
  `"esegui il"` is never reached. The `"esegui il comando"` prefix earlier in
  the list masks this in the existing test
  (`src/fastpath.rs:181-184`), but the shorter `"esegui il"` variant is dead
  code.

- **Medium — preposition stripping can truncate valid command arguments.**
  `extract_command` matches only six `KNOWN_COMMANDS` prefixes
  (`src/fastpath.rs:43-49`) and otherwise keeps the first token plus tail
  (`src/fastpath.rs:110-130`). If the first tail token is in `PREPOSITIONS`
  (`src/fastpath.rs:36-39`), the entire clause is dropped unless `tail[1]`
  names an actual git remote via `git_remote_exists`
  (`src/fastpath.rs:132-148`). This heuristic silently removes legitimate
  arguments beginning with `da`, `su`, `con`, `per`, `from`, `on`, `with`, or
  `for` (e.g. flags/paths/values), making the deterministic fast path produce
  a different command than requested without any warning before
  `maybe_run_cmd_action` (`src/repl.rs:597-619`).

- **Medium — synchronous `git remote` call has no timeout.**
  `git_remote_exists` runs `std::process::Command::new("git").arg("remote")
  .output()` on the REPL thread with no timeout or cancellation
  (`src/fastpath.rs:152-167`), invoked during `extract_command`
  (`src/fastpath.rs:136-146`). A slow git config, lock, or network-mounted
  repository can stall the `?` fast path before any LLM call or confirmation
  prompt; `plan_has_unchecked_tasks` (`src/fastpath.rs:170-178`) similarly
  reads `PLAN.md` with no size cap. By contrast, goal tool execution uses
  `run_with_timeout` (`src/tools.rs:719`).

- **Info — `Cmd` handoff is policy-gated; `FlowLoop` handoff bypasses Harriet.**
  `FastPath::Cmd` constructs `ActionKind::Cmd` and calls
  `maybe_run_cmd_action` (`src/repl.rs:600-619`, `src/repl.rs:455-487`),
  which delegates to `run_cmd_action`: Harriet `eval_tool` when enabled
  (`src/repl.rs:279-289`), `SafetyChecker::check` (`src/repl.rs:290-298`),
  explicit `confirm_choice_raw`/auto-approval (`src/repl.rs:299-318`), shell
  execution (`src/repl.rs:320`), and secret redaction before SQLite recording
  (`src/repl.rs:322-324`), matching `CONTEXT.md` invariants 2 and 3.
  `FastPath::FlowLoop` instead calls `spawn_bg_action` with the fixed
  `"flow loop"` command and `flow_loop_action_prompt()`
  (`src/repl.rs:620-629`, `src/repl.rs:373-375`, `src/repl.rs:379-407`),
  which checks `SafetyChecker::check` and `confirm_stdin` but never calls
  `harriet::eval_tool` before `tasks.spawn` (`src/repl.rs:388-403`). Because
  `"flow loop"` is unlikely to match a SafetyChecker regex, the background
  fast path can launch without Harriet policy evaluation, unlike
  `run_cmd_action` and unlike the `run_command` tool gate described in
  ADR-007 (`docs/adr/007-workspace-confined-tools-and-goal-loop.md:33-37`,
  `CONTEXT.md` invariant 2).

## Workspace Confinement and Tool Execution

This section reviews the confinement primitive `resolve_within_workspace`
(`src/tools.rs:20-36`), its call sites in `execute_tool`
(`src/tools.rs:293-740`), the context-injection helpers in `src/tools.rs:81-181`,
the subprocess wrapper `run_with_timeout` (`src/tools.rs:183-213`), and the
policy/confirmation chain across `src/tools.rs`, `src/safety.rs`, and
`src/harriet.rs`. Reference contracts are ADR-007
(`docs/adr/007-workspace-confined-tools-and-goal-loop.md:17-37`, `:58-77`) and
`CONTEXT.md` invariants 1–3.

### resolve_within_workspace Analysis

- **Info — canonicalize-and-`starts_with` enforces a component boundary, and accepts in-root absolute paths.**
  `resolve_within_workspace(root, rel)` canonicalizes `root`
  (`src/tools.rs:21-23`), builds `PathBuf::from(rel)` for absolute `rel`
  or `root_canon.join(rel)` otherwise (`src/tools.rs:24-28`), canonicalizes
  the target (`src/tools.rs:29-31`), rejects `!target_canon.starts_with(&root_canon)`
  with `"Path escapes workspace"` (`src/tools.rs:32-34`), and returns the
  canonical path (`src/tools.rs:35`). This matches ADR-007's requirement that
  "Every filesystem tool path goes through `resolve_within_workspace`, which
  canonicalizes root and target and rejects anything not under the workspace
  root" (`docs/adr/007-workspace-confined-tools-and-goal-loop.md:30-31`) and
  `CONTEXT.md` invariant 1. `Path::starts_with` compares whole path
  components, so a sibling directory `/tmp/workspace-evil` does not pass the
  prefix check for root `/tmp/workspace` (unlike a raw string-prefix check);
  absolute paths are allowed only after canonicalization lands inside
  `root_canon` (`src/tools.rs:24-34`).

- **Medium — symlink behavior, dangling targets, and TOCTOU between canonicalization and use.**
  Because `canonicalize` resolves symlinks before checking containment
  (`src/tools.rs:29-34`), an existing symlink inside the workspace that points
  outside is rejected, while a dangling or unreadable target fails with
  `"Path error (...)"` (`src/tools.rs:30-31`); this also means non-existent
  paths can never pass `resolve_within_workspace`, so tools that create files
  cannot use it as-is. The returned canonical path is then used in a separate
  filesystem call — `fs::read_to_string(&p)` (`src/tools.rs:308-309`),
  `fs::read_dir(&dir)` (`src/tools.rs:323-324`), `fs::read_to_string(&p)` in
  `fs.read_many` (`src/tools.rs:421-422`), `fs::read_to_string(&resolved)` and
  `fs::write(&resolved, updated)` in `fs.apply_patch`
  (`src/tools.rs:454`, `src/tools.rs:469`, `src/tools.rs:501`). There is no
  openat/O_NOFOLLOW or re-verification at use time, so a symlink swap in a
  writable workspace between canonicalization and the subsequent open is a
  time-of-check-to-time-of-use escape. ADR-007 describes the check as
  definitively "blocking traversal and absolute escapes"
  (`docs/adr/007-workspace-confined-tools-and-goal-loop.md:30-32`), while
  `CONTEXT.md` invariant 1 requires paths outside the root to "never [be]
  exposed to AI or tools".

- **High — `fs.write_file` bypasses `resolve_within_workspace` with an ad-hoc string check.**
  `fs.write_file` rejects only `path.contains("..") || Path::new(path).is_absolute()`
  (`src/tools.rs:525-530`), then joins `cwd.join(path)` (`src/tools.rs:531`),
  creates parent directories (`src/tools.rs:548-550`), and writes directly
  (`src/tools.rs:551`) without canonicalizing `cwd` or the target and without
  calling `resolve_within_workspace`. A symlinked parent or leaf inside the
  workspace therefore lets the model write outside the workspace root (and
  `create_dir_all` follows symlinked parents), while benign names containing
  `".."` such as `v1..v2.txt` are falsely rejected. `eval_tool("Write", ...)`
  and `confirm_stdin` still run (`src/tools.rs:532-547`), but user consent to
  `"Write N bytes to \`path\`?"` does not disclose the resolved out-of-root
  destination. This is a confirmed invariant-1 breach of `CONTEXT.md` and of
  ADR-007's "Every filesystem tool path goes through
  `resolve_within_workspace`" (`docs/adr/007-workspace-confined-tools-and-goal-loop.md:30-31`),
  and contradicts the earlier review note that tool dispatch holds at the
  boundary (`docs/ROBUSTNESS-REVIEW.md:338-349`).

- **Medium — `project.inspect` and `extract_mentioned_files_context` expose symlinked files outside the workspace.**
  `project.inspect` iterates a fixed root manifest list (`src/tools.rs:379-385`)
  and reads `cwd.join(m)` after `p.exists()` without canonicalization or
  `resolve_within_workspace` (`src/tools.rs:388-390`, bounded to 12 lines and
  `MAX_READ_BYTES` at `src/tools.rs:393`, `src/tools.rs:407`); since `exists()`
  and `read_to_string` follow symlinks, a symlinked `README.md` pointing
  outside the root leaks external content into the transcript. In
  `extract_mentioned_files_context`, the fallback token branch does call
  `resolve_within_workspace` and checks `p.is_file()` (`src/tools.rs:157-159`),
  but the exact-name branch — matched against non-directory entries from
  `fs::read_dir(cwd)` (`src/tools.rs:132-146`) — uses bare `cwd.join(exact_name)`
  and `fs::read_to_string(&path)` (`src/tools.rs:145`, `src/tools.rs:158`),
  truncated to 4096 bytes for up to two files (`src/tools.rs:133`,
  `src/tools.rs:162-166`). This helper is called in the REPL and `lens ask`
  grounding paths (`src/repl.rs:213-214`, `src/main.rs:154-155`), so a symlink
  in the workspace can inject out-of-root file contents into the AI prompt,
  violating `CONTEXT.md` invariant 1. The same unchecked `cwd.join(doc_name)`
  pattern appears in `build_cwd_context_with_docs` for `AGENTS.md`/`README.md`
  (`src/tools.rs:92-102`, bounded to 1024 bytes), called from `src/repl.rs:213`,
  `src/main.rs:154`, and `src/daemon.rs:61`.

### Confinement and Policy Deviations

- **High — `fs.grep` passes an untrusted `pattern` to `rg` without a `--` separator or timeout.**
  `fs.grep` builds `Command::new("rg").args(["-n", "--max-count", "40", pattern])`
  (`src/tools.rs:358-361`). Although argv passing prevents shell metacharacter
  interpretation, a model-supplied `pattern` beginning with `-` is parsed by
  `rg` as an option rather than a pattern: flags can add out-of-workspace
  search roots or `--pre` external commands, escaping both the workspace root
  and the fixed tool catalog. There is also no `run_with_timeout` around
  `Command::output()` (`src/tools.rs:361`), no `eval_tool`/`SafetyChecker`
  gate, no `confirm_stdin`, and no `redact_secrets` on the returned matches
  (`src/tools.rs:363-376`). `run_git` (`src/tools.rs:267-291`) and
  `git.status`/`git.diff`/`git.log` (`src/tools.rs:348-350`) likewise call
  blocking `Command::output()` with no timeout, though their argv is fixed.
  This deviates from ADR-007's bounded-output/timeout tool contract
  (`docs/adr/007-workspace-confined-tools-and-goal-loop.md:25-27`) and
  `CONTEXT.md` invariants 1 and 3.

- **High — `run_with_timeout` can deadlock on full pipes and blocks the caller thread.**
  `run_with_timeout` polls `child.try_wait()` with a 40 ms
  `std::thread::sleep` on the calling thread (`src/tools.rs:183-201`) and only
  reads piped stdout/stderr *after* the child has exited
  (`src/tools.rs:203-210`), while stdout and stderr are both `Stdio::piped()`
  (`src/tools.rs:184`). If a command writes more than the OS pipe buffer
  (typically 64 KiB on Linux) to either pipe, the child blocks on write and
  never exits, so the parent's `try_wait` loop spins until the timeout fires
  (`src/tools.rs:192-196`); `child.kill()` then terminates only the direct
  child, and the subsequent blocking `read_to_string` calls
  (`src/tools.rs:205`, `src/tools.rs:209`) have no timeout and can still hang
  if an inherited pipe writer survives. Because `execute_tool` is synchronous
  and called from the async goal loop (`src/goal.rs:332`), the polling sleep
  also blocks the async executor thread rather than yielding via
  `tokio::time`. This contradicts ADR-007's claim that commands run via
  `run_with_timeout` to bound execution
  (`docs/adr/007-workspace-confined-tools-and-goal-loop.md:25-26`, `:60-62`)
  and the severity rubric's hang criterion (Scope and Method).

- **Medium — `run_with_timeout` kills only the child process, not its process group.**
  On timeout the helper calls `child.kill()` and `child.wait()`
  (`src/tools.rs:193-194`) without `setsid`/process-group termination. A
  `run_command` invocation uses `Command::new(shell).arg("-c").arg(cmd)`
  (`src/tools.rs:717-719`), so pipelines, subshells, or background children
  spawned by the shell can outlive the killed shell and continue executing
  (and keep stdout/stderr pipes open). ADR-007 presents the 30 s
  `run_command` timeout as a bound on execution
  (`docs/adr/007-workspace-confined-tools-and-goal-loop.md:25-26`, `:60-62`);
  only the direct child is bounded.

- **Medium — `ssh.inspect_host` validates host syntax but not against discovered aliases, and has no whole-command timeout.**
  The host check rejects a leading `-` or whitespace (`src/tools.rs:635-640`),
  and the remote command is chosen from a fixed three-entry map with unknown
  values silently defaulting to `uptime` (`src/tools.rs:641-649`). However,
  the host is never checked against `list_ssh_hosts()`/`parse_ssh_hosts_from`
  (`src/tools.rs:235-265`, `src/tools.rs:599-627`), so arbitrary hosts or
  `user@host` targets pass after confirmation. `-o BatchMode=yes`,
  `-o StrictHostKeyChecking=yes`, `-o ClearAllForwardings=yes`, and
  `-o ConnectTimeout=5` are set (`src/tools.rs:656-668`), matching ADR-007's
  fixed read-only SSH checks
  (`docs/adr/007-workspace-confined-tools-and-goal-loop.md:34-36`), but
  `Command::output()` (`src/tools.rs:669`) has no overall timeout: a slow
  handshake or blocked remote command can hang the tool indefinitely.
  `eval_tool` is not called for SSH, and the combined output is only
  truncated, not passed through `redact_secrets` (`src/tools.rs:672-680`),
  conflicting with `CONTEXT.md` invariant 3 for content echoed to the user
  and persisted in transcripts. `ssh.list_hosts` reads `~/.ssh/config`
  explicitly (`src/tools.rs:606-620`) and does not touch other paths.

- **Info — `run_command`, `fs.apply_patch`, and `test.run` honor the double gate and confirmation requirements.**
  `run_command` calls `eval_tool("Bash", Some(cmd), None, cwd)` before
  `SafetyChecker::check(cmd)` plus `confirm_stdin` on a hit (or a plain
  `confirm_stdin` on a miss), then executes via `run_with_timeout(c, 30)`
  with output truncation (`src/tools.rs:688-734`), matching ADR-007's
  "gated twice" decision (`docs/adr/007-workspace-confined-tools-and-goal-loop.md:33-37`,
  `:60-62`) and `CONTEXT.md` invariant 2, subject to the `run_with_timeout`
  defects above. `fs.apply_patch` resolves the path, calls
  `eval_tool("Edit", ...)`, requires exactly one `search` match and explicit
  `confirm_stdin` before writing (`src/tools.rs:454-510`); `test.run` uses
  fixed manifests from the workspace root, requires `confirm_stdin`, and runs
  with `run_with_timeout(c, 120)` (`src/tools.rs:562-598`), consistent with
  ADR-007's confirmation rules
  (`docs/adr/007-workspace-confined-tools-and-goal-loop.md:33-37`). The
  `HarrietDecision::Context` variant is ignored by `execute_tool` (only
  `Block` is matched at `src/tools.rs:463`, `src/tools.rs:532`,
  `src/tools.rs:695`), so policy nudges never reach the transcript.

- **Medium — confirmation prompts and tool outputs print/persist unredacted text.**
  `confirm_stdin` prints the prompt verbatim
  (`src/safety.rs:147-156`) and `run_command` interpolates the raw command
  into `"[safety] ... (\`{}\`) — Execute?"` and `"[goal] Run \`{}\`?"`
  (`src/tools.rs:701-715`), so credentials in a proposed command are echoed
  before any approval. Tool results are returned unchanged by `execute_tool`
  (only `truncate_str`, e.g. `src/tools.rs:313`, `src/tools.rs:368`,
  `src/tools.rs:679`, `src/tools.rs:725`) and appended to the goal transcript
  (`src/goal.rs:340-343`) before `redact_secrets` is applied only to
  `summary`/`transcript` at save time (`src/goal.rs:50-52`). This weakens
  `CONTEXT.md` invariant 3 ("Secrets must be redacted ... before anything is
  written to the SQLite history store or printed back to the user") at the
  tool boundary; `confirm_choice_raw`/`parse_confirm_choice`
  (`src/safety.rs:166-190`) support `always`, but tools exclusively use
  `confirm_stdin`, so every gated tool call prompts independently.

- **Info — the Harriet bridge remains fail-open across tool dispatch.**
  `eval_tool` short-circuits `Bash` trivial read-only commands via
  `is_trivial_readonly_command` (`src/harriet.rs:147-156`, `src/harriet.rs:102-131`)
  and returns `HarrietDecision::Pass` when the binary is absent, spawn fails,
  exit status is non-success, or JSON is unparseable
  (`src/harriet.rs:157-178`, `src/harriet.rs:54-73`). This preserves
  `CONTEXT.md` invariant 4 and ADR-007's local `SafetyChecker` fallback
  (`docs/adr/007-workspace-confined-tools-and-goal-loop.md:33-37`), with the
  caveat that `SafetyChecker` applies only to `run_command`, not to
  `fs.write_file`, `fs.apply_patch`, `fs.grep`, or `ssh.inspect_host`.

## Daemon RPC and Lifecycle

This section reviews `src/daemon.rs` (`cleanup_stale_daemon_files`,
`run_daemon`, `handle_client`, `send_request`, `pid_alive`, `proc_comm`,
`pid_is_lens`, `stop_daemon`) and its CLI wiring in `src/main.rs:113-146`,
`src/main.rs:196-213`, and `src/commands.rs:184-186`, `:281-283`. Reference
contracts are ADR-006
(`docs/adr/006-unix-socket-daemon-rpc.md:16-52`) and `CONTEXT.md` invariants
1–3 (workspace confinement, policy gating with confirmation, secret
redaction), plus ADR-007's confinement boundary where daemon `Goal` runs
execute tools (`docs/adr/007-workspace-confined-tools-and-goal-loop.md:17-37`).

### PID Reuse and Socket Cleanup

- **Info — PID liveness and identity checks are implemented and unit-tested.**
  `cleanup_stale_daemon_files` (`src/daemon.rs:112-125`) parses the sibling
  `lens-rust.pid` file and returns `None` when `pid_alive(pid) &&
  pid_is_lens(pid)` holds, otherwise deletes both the PID and socket files and
  returns the stale PID. `pid_alive` uses a signal-0 probe
  (`src/daemon.rs:184-189`), `proc_comm` reads `/proc/<pid>/comm` with a
  `ps -p <pid> -o comm=` fallback (`src/daemon.rs:192-207`), and `pid_is_lens`
  requires the name to be `lens`, `lens-rust`, or `lens-*` and treats
  unverifiable identity as not-lens (`src/daemon.rs:209-221`). This implements
  ADR-006's PID-reuse guard
  (`docs/adr/006-unix-socket-daemon-rpc.md:28-33`); tests cover self/dead PID
  liveness, rejecting a live `sleep` process, stale-file cleanup, and refusal
  to signal a non-lens PID (`src/daemon.rs:266-414`).

- **Medium — `kill(pid, 0)` returns EPERM for live processes owned by another user.**
  `pid_alive` checks only `libc::kill(pid as libc::pid_t, 0) == 0`
  (`src/daemon.rs:188`). For an existing process owned by a different UID,
  `kill(pid, 0)` fails with `EPERM`, so `pid_alive` returns `false` even though
  the process is alive. Both `cleanup_stale_daemon_files` (`src/daemon.rs:119-124`)
  and `stop_daemon` (`src/daemon.rs:238-244`) therefore classify that PID as
  dead and delete the socket/PID files while the other user's daemon may still
  be listening, or leave its listener orphaned when a new daemon binds the
  same path. The signal-0 liveness check is not an ownership-safe existence
  probe; EPERM should be distinguished from ESRCH.

- **Medium — 15-character `/proc/<pid>/comm` truncation and broad `lens-` prefix allow false identity matches.**
  `proc_comm` prefers `/proc/<pid>/comm` (`src/daemon.rs:193-195`), whose
  kernel value is truncated to 15 bytes (`TASK_COMM_LEN`), and `pid_is_lens`
  accepts any name starting with `lens-` (`src/daemon.rs:214-218`). Truncated
  comm names of unrelated executables (e.g. a `lens-scanner-worker` binary)
  and recycled PIDs whose comm happens to start with `lens-` pass the identity
  check; ADR-006's claim that "a recycled PID is never signalled"
  (`docs/adr/006-unix-socket-daemon-rpc.md:36`) is best-effort, not enforced.
  The `ps` fallback (`src/daemon.rs:196-206`) inherits the same name-only
  matching, and neither path checks `/proc/<pid>/exe`, the process command
  line, or the uid.

- **Medium — no binding between the socket inode, PID file, and the running daemon.**
  `cleanup_stale_daemon_files` reasons only from the PID file contents
  (`src/daemon.rs:113-124`); it never compares the socket's inode, creation
  time, or peer credentials with the recorded PID. A stale or overwritten PID
  file can therefore cause deletion of an active daemon's socket, while a
  live `lens-*`-named process with a recycled PID can cause a live daemon's
  state to be treated as valid (or, via `stop_daemon`, signalled). ADR-006
  explicitly scopes trust to `~/.lens` filesystem permissions
  (`docs/adr/006-unix-socket-daemon-rpc.md:34-35`), but the PID/socket link
  is not cryptographically or inode-bound.

- **High — `run_daemon` ignores a live-daemon detection and unconditionally replaces the socket and PID file.**
  `run_daemon` calls `cleanup_stale_daemon_files` only to print a diagnostic
  (`src/daemon.rs:131-136`) and then unconditionally removes `sock_path` if it
  exists (`src/daemon.rs:137-139`), binds a new listener (`src/daemon.rs:140-141`),
  and writes its own PID with `let _ = fs::write(&pid_path, ...)`
  (`src/daemon.rs:142-143`), discarding write errors. When a live lens daemon
  is already running, the second daemon hijacks the socket path and overwrites
  the PID file, orphaning the first daemon's listener and its in-flight work;
  if the PID write fails, subsequent `stop_daemon`/`cleanup_stale_daemon_files`
  see a stale or missing PID and cannot clean up the socket. ADR-006's
  "a live lens daemon is left untouched" cleanup guarantee
  (`src/daemon.rs:110-111`) is thus not honored by `run_daemon`.

- **Medium — no shutdown socket/PID cleanup or signal handling.**
  The `run_daemon` accept loop (`src/daemon.rs:146-159`) installs no SIGTERM
  or SIGINT handler; `stop_daemon` sends SIGTERM (`src/daemon.rs:253`) and
  the process exits by default signal disposition without removing
  `lens-rust.sock` or `lens-rust.pid`. Cleanup depends entirely on the next
  `cleanup_stale_daemon_files` call (`src/daemon.rs:112-125`, invoked only at
  daemon startup) or on `stop_daemon`'s own unlink (`src/daemon.rs:255-256`),
  so an externally killed daemon leaves stale files that can wedge clients
  until restart.

### Request Handling and Client Wiring

- **High — client-supplied `cwd` is unvalidated and exposes arbitrary local files and tool execution paths.**
  `DaemonRequest::Ask`/`Goal` deserialize `cwd: Option<String>` directly from
  the socket line (`src/daemon.rs:15-22`, `:50`, `:72`) and pass
  `Path::new(cwd.as_deref().unwrap_or("."))` into `build_cwd_context`
  (`src/daemon.rs:58-62`) and `run_goal_async` (`src/daemon.rs:74-77`) without
  checking that the path exists, is a directory, belongs to the client, or is
  inside an approved workspace. `build_cwd_context_with_docs` and
  `extract_mentioned_files_context` read unchecked `cwd.join(...)` entries
  (see `docs/ROBUSTNESS-REVIEW.md:516-535`), so any local process able to
  reach `~/.lens/lens-rust.sock` can read out-of-workspace files via `Ask`,
  and `Goal` tools execute with that arbitrary cwd as their workspace root.
  This weakens ADR-007's workspace-confinement primitive
  (`docs/adr/007-workspace-confined-tools-and-goal-loop.md:17-37`,
  `CONTEXT.md` invariant 1); ADR-006 states no client authentication beyond
  `~/.lens` permissions (`docs/adr/006-unix-socket-daemon-rpc.md:34-35`), but
  the CLI itself sends an unvalidated process cwd
  (`src/main.rs:119`, `:126`, `:131`).

- **Medium — no connect/read/request wall-clock timeouts, no concurrency cap, and no disconnect cancellation.**
  `handle_client` uses `BufReader::new(reader).lines()` in an unbounded loop
  (`src/daemon.rs:40-41`) with no maximum line length, and `run_daemon`
  spawns an uncapped `tokio::spawn` task per accepted connection
  (`src/daemon.rs:146-153`). A client can exhaust daemon memory with one
  unterminated line or open unlimited idle connections/tasks. Once a request
  enters `stream_chat` (`src/daemon.rs:64`) or `run_goal_async`
  (`src/daemon.rs:76`), the handler awaits completion with no deadline and
  cannot observe client disconnect until it attempts `writer.write_all`
  (`src/daemon.rs:102`), so short-lived CLI callers (`lens ask --daemon`,
  `src/main.rs:134`) or `doctor`/`status` pings (`src/commands.rs:186`,
  `:283`) can hang indefinitely on a stalled provider or goal loop. This
  extends the missing total timeout/cancellation gap in `src/ai.rs` and
  `src/goal.rs` to the daemon boundary and is inconsistent with ADR-006's
  simple request/response availability assumption
  (`docs/adr/006-unix-socket-daemon-rpc.md:20-22`, `:37-40`).

- **High — daemon `Goal` confirmation uses `confirm_stdin`, which fails closed with no interactive stdin and no RPC approval channel.**
  `run_goal_async` reaches `execute_tool`'s `confirm_stdin` gate for
  `run_command` and other gated tools (`src/tools.rs:688-734`,
  `src/safety.rs:147-156`). In a daemon started without an attached TTY,
  `confirm_stdin` prints `"{} [y/N]: "` to daemon stdout
  (`src/safety.rs:148`) and reads daemon stdin; EOF or a read error returns
  `false` (`src/safety.rs:152-155`), so every gated command in a
  `DaemonRequest::Goal` is denied regardless of user intent, and the prompt
  is printed unredacted to daemon logs (`CONTEXT.md` invariant 3). ADR-006
  declares `Goal` as a working RPC operation
  (`docs/adr/006-unix-socket-daemon-rpc.md:21-22`), while ADR-007 requires
  explicit confirmation on gated commands
  (`docs/adr/007-workspace-confined-tools-and-goal-loop.md:33-37`); the
  daemon protocol has no field or round-trip to satisfy that confirmation.

- **Medium — config is reloaded per request line from the daemon's own home, and responses are unredacted.**
  `handle_client` recomputes `lens_home_dir()` and reloads `config.json` on
  every line, even `Ping` (`src/daemon.rs:43-47`), falling back to
  `fallback_cfg` only when that file is absent. A daemon process whose `HOME`
  differs from the client's therefore uses a different provider/endpoint
  configuration than `lens ask` without `--daemon`
  (`src/main.rs:104`), and a config file write between pipelined requests can
  change behavior mid-connection. `Ask` answers and error strings are sent
  verbatim (`:64-72`) without `redact_secrets`, and `Goal` responses return
  `rec.summary` in both `answer` and `error` when status is not `"completed"`
  (`:78-84`) without redacting the `error` field; `save_goal_record` redacts
  only `summary` and `transcript` (`src/goal.rs:50-52`), leaving `objective`
  and `cwd` unredacted in `goals.json`. This weakens `CONTEXT.md` invariant 3
  on daemon output and persisted goal records.

- **Info — response framing and CLI wiring match the ADR-006 protocol.**
  `DaemonRequest` is a `snake_case`-tagged enum and `DaemonResponse` carries
  `ok`, `version`, `answer`, and `error` defaults (`src/daemon.rs:15-31`);
  `handle_client` emits exactly one JSON line per request, including for
  malformed JSON (`Invalid request: ...`, `src/daemon.rs:86-104`).
  `src/main.rs:113-146` constructs `Ask`/`Goal` with the client cwd and prints
  `answer` (or `error` and exit code 1), `src/main.rs:196-213` wires
  `daemon`/`daemon --stop`, and `doctor`/`status` ping the socket
  (`src/commands.rs:184-186`, `:281-283`). `send_request` connects, writes one
  request line, and parses one response line (`src/daemon.rs:161-181`), and
  `daemon_serves_ping_over_unix_socket` verifies the round-trip
  (`src/daemon.rs:266-285`).

### Stop and Send Semantics

- **Medium — `stop_daemon` unlinks socket/PID files immediately after SIGTERM without waiting for exit.**
  After the `pid_alive`/`pid_is_lens` checks (`src/daemon.rs:238-251`),
  `stop_daemon` calls `libc::kill(pid, SIGTERM)` and immediately removes both
  files (`src/daemon.rs:253-256`) without polling for process termination or
  verifying that the bound socket is gone. Because the daemon has no
  shutdown handler (see above), a SIGTERM that is delayed, ignored, or
  races with the unlink leaves the old listener alive on an unlinked inode
  while the path is free for a new daemon; clients racing the stop may still
  connect to the dying daemon.

- **Medium — `stop_daemon` reports success when `kill` fails.**
  If `libc::kill` returns non-zero after the identity checks (e.g. EPERM from
  a UID change or a race where the PID exited), `stop_daemon` still deletes
  the PID and socket files and returns `Ok("Cleaned up stale daemon state ...")`
  (`src/daemon.rs:253-260`), misleading `lens daemon --stop`
  (`src/main.rs:198-205`) into a success exit when the daemon may still be
  running. Conversely, when `pid_is_lens` is false, it removes the PID file
  but keeps the socket and returns an error telling the user to remove the
  socket manually (`src/daemon.rs:245-251`), matching ADR-006's stated
  consequence (`docs/adr/006-unix-socket-daemon-rpc.md:36`).

- **Medium — `send_request` has no timeouts and no explicit EOF/stale-socket diagnostic.**
  `UnixStream::connect`, `write_all`, and `read_line` in `send_request`
  (`src/daemon.rs:162-176`) carry no timeout, so a stalled daemon or an
  in-flight `Ask`/`Goal` blocks the caller indefinitely (including `lens
  doctor`, whose ping has no deadline at `src/commands.rs:186`, `:283`). If
  the daemon closes the connection without replying, `read_line` returns
  `Ok(0)` with `resp_line` empty and the caller sees only
  `"Invalid daemon response: EOF while parsing a value"`
  (`src/daemon.rs:178-180`); there is no explicit EOF diagnosis, no stale
  socket cleanup attempt, and no hint to start the daemon.

### ADR-006 Conformance

- **Conforming baseline — local Unix socket, line-delimited tagged JSON, PID identity guard.**
  `run_daemon` binds `~/.lens/lens-rust.sock` with a sibling PID file
  (`src/daemon.rs:127-144`, `src/main.rs:197`, `:207-208`), requests are
  snake_case-tagged `Ping`/`Ask`/`Goal` JSON lines answered one-for-one by
  `DaemonResponse` (`src/daemon.rs:15-31`, `:38-106`), and `stop_daemon` plus
  `cleanup_stale_daemon_files` refuse to signal unverified or non-lens PIDs
  (`src/daemon.rs:112-125`, `:223-261`). These are the core decisions and
  consequences of ADR-006 (`docs/adr/006-unix-socket-daemon-rpc.md:16-40`),
  with `daemon_serves_ping_over_unix_socket`, `pid_alive_detects_self_and_missing_process`,
  `pid_is_lens_rejects_non_lens_process`, `stop_daemon_cleans_up_stale_pid_without_signaling`,
  `cleanup_stale_daemon_files_removes_dead_pid_state`, and
  `stop_daemon_refuses_to_signal_alive_non_lens_pid` as regression coverage
  (`src/daemon.rs:266-414`).

- **Deviations — ADR-006 omits and the implementation lacks timeouts, request validation, shutdown cleanup, and an approval channel.**
  ADR-006's statement that "one request per line keeps the protocol trivially
  testable" (`docs/adr/006-unix-socket-daemon-rpc.md:39-40`) holds for framing
  but no line-size, concurrency, or wall-clock limits are enforced
  (`src/daemon.rs:40-41`, `:146-153`, `:161-181`). Its trust statement —
  "filesystem permissions on `~/.lens` are the trust boundary"
  (`docs/adr/006-unix-socket-daemon-rpc.md:34-35`) — is not backed by client
  `cwd` validation (`src/daemon.rs:58-62`, `:74-77`), inode/PID binding
  (`src/daemon.rs:112-125`), or EPERM-aware liveness (`src/daemon.rs:188`).
  Its PID-reuse consequence (`docs/adr/006-unix-socket-daemon-rpc.md:36`)
  is weakened by `/proc/<pid>/comm` truncation and `lens-*` prefix matching
  (`src/daemon.rs:193-195`, `:214-218`) and by `stop_daemon`'s
  signal-then-unlink race (`src/daemon.rs:253-260`). Finally, `Goal` execution
  via `confirm_stdin` (`src/safety.rs:147-156`) has no RPC approval path, so
  ADR-006's `Goal` RPC cannot satisfy `CONTEXT.md` invariants 1–3 in
  non-interactive daemon mode without additional protocol design.

## ADR Conformance Matrix and Findings Register

### Invariant Matrix

Verdicts use the rubric's `Conformant | Partial | Deviates` scale and summarise
the detailed evidence in the four sections above; they introduce no new claims.

| ADR / `CONTEXT.md` invariant | Verdict | Concise justification (`path:line`) |
|---|---|---|
| **ADR-005** — Unified OpenAI-compatible client, presets, endpoint/key, bearer auth (`...:16-23`, `:29`) | Conformant | `stream_chat`/`list_models` hit `{endpoint}/chat/completions` and `/models` with `bearer_auth` (`src/ai.rs:44-154`); presets and key resolution in `src/config.rs:151-160,207-238`; no per-provider HTTP code (`src/ai.rs`). |
| **ADR-005** — 120s idle timeout on headers and stream chunks (`...:24-26`) | Partial | Literally applied to `req.send()` and `stream.next()` (`src/ai.rs:8,69,94`; ADR-005 Conformance `docs/ROBUSTNESS-REVIEW.md:219`), but `resp.text()` on non-2xx is unbounded (`:80-86`) and there is no total deadline or cancellation token (`:44-51`, `src/goal.rs:230-346`). |
| **ADR-005** — Idle-timeout errors surface as clear messages (`...:31`) | Partial | Transport timeout strings are explicit (`src/ai.rs:71-77,96-101`), but malformed/`error` SSE frames and empty `list_models` schemas are silent (`src/ai.rs:35,112-118,146-153`; `docs/ROBUSTNESS-REVIEW.md:221`). |
| **ADR-006** — Local Unix socket, tagged line-delimited JSON, one response per line, client `send_request` (`...:16-22`, `:39-40`) | Conformant | `DaemonRequest`/`DaemonResponse`, `handle_client`, `send_request`, and CLI wiring (`src/daemon.rs:15-31,38-106,161-181`; `src/main.rs:113-146,196-213`; `docs/ROBUSTNESS-REVIEW.md:801-812`). |
| **ADR-006** — PID-reuse guard and stale-file cleanup (`...:28-33`, `:36`) | Partial | Implemented and unit-tested (`src/daemon.rs:112-125,183-221,223-261`), but EPERM liveness (`:188`), 15-byte `/proc/<pid>/comm` truncation and broad `lens-*` prefix (`:193-195,214-218`), missing socket-inode binding (`:112-125`), live-daemon hijack (`:131-143`), and signal-then-unlink/false-success `--stop` (`:253-260`) weaken the guarantee. |
| **ADR-006** — `~/.lens` filesystem permissions as trust boundary (`...:34-35`) + request/approval lifecycle (`...:20-22`) | Deviates | Unvalidated client `cwd` (`src/daemon.rs:50,58-62,74-77`), unbounded lines/tasks/timeouts and no disconnect cancellation (`:40-41,146-153,161-181`), no shutdown cleanup (`:146-159`), and `Goal` confirmation via `confirm_stdin` with no RPC approval channel (`src/safety.rs:147-156`; `docs/ROBUSTNESS-REVIEW.md:736-784,864-879`). |
| **ADR-007** — `resolve_within_workspace` confinement for every filesystem tool (`...:30-32`) | Partial | Canonicalize + component `starts_with` holds for tools routed through it (`src/tools.rs:20-36,293-347,454,501`; `docs/ROBUSTNESS-REVIEW.md:463-477`); contradicted by `fs.write_file`'s ad-hoc `contains("..")`/`is_absolute()` check (`:525-551`), symlink-following bare joins in `project.inspect`, `extract_mentioned_files_context`, `build_cwd_context_with_docs` (`:92-102,132-146,379-390`), and TOCTOU between canonicalization and use (`:29-34,308-309`). |
| **ADR-007** — Bounded outputs, timeouts, single JSON action, stagnation guard (`...:20-22`, `:39-50`, `:58-60`) | Partial | Caps, `run_with_timeout`, action parser, and stagnation guard exist (`src/tools.rs:183-213,313,368,725`; `src/goal.rs:89-110,225-226,294-316`), but `run_with_timeout` pipe deadlock/direct-child-only kill (`src/tools.rs:183-213,717-719`), untrusted `fs.grep` `rg` pattern without `--` or timeout (`:351-377`), untimed git/SSH commands (`:267-291,348-350,669`), wasted goal steps and no provider deadline (`src/goal.rs:230-276`; `src/ai.rs:44-51`) undercut the bounds. |
| **ADR-007** — Double policy gate (`eval_tool` + `SafetyChecker`), confirmation, fail-open bridge (`...:33-37`) | Partial | Holds for `run_command`, `fs.apply_patch`, `test.run` (`src/tools.rs:454-510,562-598,688-734`; `src/harriet.rs:147-178`; `src/repl.rs:279-318`), but `fs.grep`/`ssh.inspect_host` lack `eval_tool`/`SafetyChecker` (`src/tools.rs:351-377,628-687`), `FastPath::FlowLoop` skips Harriet (`src/repl.rs:620-629,388-403`), daemon `Goal` cannot confirm (`src/safety.rs:147-156`), and `HarrietDecision::Context` is ignored (`src/tools.rs:463,532,695`). |
| **ADR-007** — Per-turn transcript grounding with `build_cwd_context` + `extract_mentioned_files_context` (`...:44-46`) | Deviates | Neither helper is imported or called in `execute_goal_loop` (`src/goal.rs:1-13,180-232`) or `resume_goal` (`:142-154`); only daemon `Ask` calls `build_cwd_context` (`src/daemon.rs:56-62`). |
| **ADR-007** — Redacted, 50-record, atomic `GoalRecord` persistence and resume in recorded cwd (`...:54-57`) | Partial | Cap, rename, and summary/transcript redaction exist (`src/goal.rs:37-72`), but `objective`/`cwd` are unredacted (`:17-28,50-52`), load-modify-save is unlocked with PID-named temp files (`:53-68`; `src/daemon.rs:146-153`), IDs collide (`:178`), and `resume_goal` trusts persisted `cwd` (`:137-141`). |
| **Invariant 1** — Tools and file/git inspection workspace-confined; no out-of-root exposure | Deviates | Core primitive conforms (`src/tools.rs:20-36`), but `fs.write_file` (`:525-551`), symlink-following context joins (`:92-102,132-146,379-390`), `fs.grep` option injection (`:351-377`), daemon `cwd` (`src/daemon.rs:58-62,74-77`), and `resume_goal` cwd (`src/goal.rs:137-141`) expose out-of-root paths. |
| **Invariant 2** — `run_command`/shell execution gated by Harriet + `SafetyChecker` + `confirm_stdin` | Partial | enforced in `run_cmd_action`, `run_command`, `fs.apply_patch`, `test.run` (`src/repl.rs:279-318`; `src/tools.rs:454-510,562-598,688-734`); gaps in `FastPath::FlowLoop` (`src/repl.rs:620-629,388-403`), `fs.grep`/`ssh.inspect_host` (`src/tools.rs:351-377,628-687`), and non-interactive daemon `Goal` (`src/daemon.rs:72-90`; `src/safety.rs:147-156`). |
| **Invariant 3** — Redact secrets before SQLite history write or printing to user | Deviates | REPL history redacts (`src/repl.rs:322-324`) and `save_goal_record` redacts `summary`/`transcript` (`src/goal.rs:50-52`), but `objective`/`cwd` (`:17-28,50-52`), model-error stderr and transcript echo (`:109,252-256`), confirmation prompts and tool outputs (`src/safety.rs:147-156`; `src/tools.rs:701-715`, `src/goal.rs:340-343`), and daemon `Ask`/`Goal` responses (`src/daemon.rs:64-84`) remain unredacted. |
| **Invariant 4** — Harriet bridge fail-open, local `SafetyChecker` still applies | Conformant | Missing binary, spawn failure, non-success exit, and unparseable JSON yield `Pass` (`src/harriet.rs:54-73,157-178`), with `SafetyChecker` fallback in `run_cmd_action`/`run_command` (`src/repl.rs:290-298`; `src/tools.rs:695-715`; `docs/ROBUSTNESS-REVIEW.md:638-647`). |
| **Invariant 5** — SQLite + FTS5 history, post-execution recording with duration/exit code, `history_max` pruning | Conformant | Not contradicted by any finding in the reviewed paths; the REPL recording path redacts secrets before storing (`src/repl.rs:322-324`). `src/db.rs` internals were outside this review's defect findings. |
| **Invariant 6** — Grounded AI answers; deeper inspection deferred to budgeted `/goal` | Partial | System prompt/tool catalog and transcript feedback exist (`src/goal.rs:200-223,340-343`), and REPL/`Ask` inject CWD context (`src/repl.rs:213-214`; `src/daemon.rs:56-62`), but `/goal` omits per-turn grounding (`src/goal.rs:180-232`), `stop` verification is one-shot/skipped on step 8 (`:228,263-276`), and SSE errors can yield empty/partial `Ok` answers (`src/ai.rs:35,112-118,146-153`). |

Reconciliation with earlier sections: the Info notes at
`docs/ROBUSTNESS-REVIEW.md:338-349` and `:463-477` describe only tools routed
through `resolve_within_workspace`; the matrix above takes the whole-catalog
view, where `fs.write_file` (`src/tools.rs:525-551`) and the symlink-following
context helpers are explicit deviations (already flagged at
`docs/ROBUSTNESS-REVIEW.md:499-535`). Similarly, the ADR-005 timeout and
clear-error rows retain the earlier "Conforms literally" / "Partial" verdicts
(`docs/ROBUSTNESS-REVIEW.md:219,221`) while citing the gaps that make the
overall ADR-005 timeout posture Partial.

### Findings Register

Single deduplicated register of every finding above. This review makes **no
code changes**: each "Recommended remediation" is a design or operational
action to be applied later (or a documentation/usage control), not a source
edit performed here.

| ID | Severity | Component | Evidence (`path:line`) | Impact | Recommended remediation (non-code in this review) |
|---|---|---|---|---|---|
| F-01 | High | AI transport | `src/ai.rs:8-18,80-86`; ADR-005 `:24-26` | Unbounded `resp.text().await` on non-2xx trickle/stall hangs REPL/daemon indefinitely. | Bound error-body reads with `tokio::time::timeout`; interim: avoid custom endpoints that send slow error bodies. |
| F-02 | High | AI transport / goal | `src/ai.rs:44-51,69,94`; `src/goal.rs:230-346`; ADR-005 `:24-26` | Idle-only timeout permits infinite trickle; no cancellation for Ctrl+C, daemon disconnect, or goal budget. | Add total wall-clock deadline and cancellation token propagated from REPL/daemon/goal; document current budget limit. |
| F-03 | Medium | SSE parser | `src/ai.rs:35,114-117,122`; ADR-005 `:31` | Malformed/truncated JSON frames silently produce incomplete `Ok(full)` answers. | Surface parse failures as `Err` or explicit diagnostics; keep no-panic tests. |
| F-04 | Medium | SSE parser | `src/ai.rs:32-34,113` | `[DONE]` with whitespace/suffix is silently ignored; dropped connection indistinguishable from clean terminator. | Trim and normalize the terminator before comparison; treat non-standard terminators explicitly. |
| F-05 | Medium | SSE parser | `src/ai.rs:36-41,112-118`; ADR-005 `:31`; invariant 6 | `event: error` and `{"error":...}` data frames become `Ok("")` or partial success. | Parse SSE event types and top-level `error` objects into `Err` with provider message. |
| F-06 | Medium | SSE parser | `src/ai.rs:38-41,196-206` | `reasoning_content` and non-string `content` silently dropped; caller sees `Ok("")`. | Emit a diagnostic when a stream yields only reasoning/non-string frames; extend parser contract if reasoning text should render. |
| F-07 | High | AI transport | `src/ai.rs:35,106` | Per-chunk `from_utf8_lossy` replaces UTF-8 sequences split across TCP boundaries with U+FFFD, corrupting output and JSON. | Buffer raw bytes until newline and decode whole lines (or use an incremental UTF-8 decoder). |
| F-08 | Medium | AI transport | `src/ai.rs:89,106-110,115-116` | No cap on a newline-free SSE line or accumulated `full` answer; unbounded memory growth. | Enforce a maximum line length and accumulated-response cap with explicit errors. |
| F-09 | Low | AI transport | `src/ai.rs:114-117,196-200` | `on_chunk` invoked with `Some("")` for empty content deltas. | Skip empty pieces before invoking `on_chunk`. |
| F-10 | Medium | Model discovery | `src/ai.rs:25,130,159-164`; ADR-005 `:24-26` | 15s total `/models` timeout fails slow hosted endpoints while streaming allows 120s idle. | Align discovery timeout with streaming policy or make it configurable; document the 15s cap. |
| F-11 | Low | Model discovery | `src/ai.rs:139-141` | Non-success `list_models` responses discard the error body (status only), hindering 401/403/404 diagnosis. | Include a bounded, redacted error body in the returned `Err`. |
| F-12 | Medium | Model discovery | `src/ai.rs:146-153`; ADR-005 `:31` | Schema mismatch or missing `data[].id` silently returns `Ok(vec![])`. | Distinguish an empty list from a malformed schema with an explicit error. |
| F-13 | Low | Config | `src/config.rs:175-184,222-229` | `custom` provider checks only `LENS_API_KEY`, ignoring provider-specific env keys for the underlying service. | Document the `LENS_API_KEY` requirement for custom endpoints or widen fallback resolution. |
| F-14 | Medium | Goal loop | `src/goal.rs:230-231,249-259,263-276,294-316,348-359`; ADR-007 `:58-60` | Parse errors, rejected `stop` checks, and stagnation warnings consume the 8-step budget without progress. | Separate model-turn budget from progress-bearing actions; document that 8 is a turn cap. |
| F-15 | Medium | Goal grounding | `src/goal.rs:228,263-276,277-287`; ADR-007 `:50-52`; invariant 6 | `harriet_stop_checked` one-shot flag and `step < MAX_GOAL_STEPS` skip Harriet `stop` verification on later/final `done`. | Run `eval_turn("stop", ...)` on every `done` summary; document the current one-shot behavior. |
| F-16 | Medium | Goal transcript | `src/goal.rs:89-109,232,252-256`; invariant 3 | Full unredacted model reply echoed to stderr and appended to transcript on parse error. | Apply `redact_secrets` and a length bound before printing/echoing parse errors. |
| F-17 | Medium | Goal loop | `src/goal.rs:232,340-343`; ADR-007 `:20-22,58-60` | Unbounded cumulative transcript sent each turn, no streaming progress or context budget; compounds F-02. | Budget transcript size and forward `on_chunk` progress to the user. |
| F-18 | Medium | Goal persistence | `src/goal.rs:17-28,50-52,236-245,278-287,300-309,350-359`; invariant 3 | `objective` and `cwd` persisted unredacted in `~/.lens/goals.json`. | Redact all persisted `GoalRecord` string fields, including `objective` and `cwd`; document risk for existing files. |
| F-19 | Medium | Goal persistence | `src/goal.rs:37-43,53-68`; `src/daemon.rs:78-90,146-153`; ADR-007 `:54-57` | Unlocked read-modify-write, PID-named temp file reuse across concurrent goals, and silent `Vec::new()` on corrupt JSON can lose records. | Use a file lock plus unique temp names, and report corrupt `goals.json` instead of overwriting it. |
| F-20 | Medium | Goal resume | `src/goal.rs:137-141,161-169,332`; ADR-007 `:54-57`; invariant 1 | `resume_goal` accepts any existing `cwd` from a record as the new tool root without workspace validation. | Require explicit user confirmation of the resumed cwd and reject unapproved roots. |
| F-21 | Low | Goal IDs | `src/goal.rs:30-35,54-55,161-169,178` | `goal-{secs}-{pid}` collides within one second/process; later save silently replaces the earlier record. | Add a monotonic or random suffix to generated IDs; document resume reuse. |
| F-22 | High | Goal grounding | `src/goal.rs:1-13,142-154,180-232`; `src/tools.rs:81,130`; `src/daemon.rs:56-62`; ADR-007 `:44-46`; invariant 6 | `build_cwd_context` and `extract_mentioned_files_context` are never used in the goal loop, forcing extra discovery turns and risking ungrounded `done` summaries. | Inject both helpers per goal turn (and on resume) with bounded size; document ADR-007 deviation until then. |
| F-23 | Medium | Fast path | `src/fastpath.rs:61-66`; `src/repl.rs:277,320,597-619`; invariant 2 | Whole-query lowercasing and unconditional `?` stripping mutate case-sensitive shell payloads before gated execution. | Case-fold only prefix matching, not the extracted command; strip `?` only from the request suffix. |
| F-24 | Low | Fast path | `src/fastpath.rs:23-34,69-75,181-184` | `"esegui il"` prefix is dead code shadowed by `"esegui"`. | Order longer prefixes first or remove the unreachable variant. |
| F-25 | Medium | Fast path | `src/fastpath.rs:36-39,110-148`; `src/repl.rs:597-619` | Preposition stripping silently drops legitimate command arguments (`da`, `con`, `from`, `with`, …). | Restrict heuristic stripping to explicitly recognized request templates and show the extracted command before execution. |
| F-26 | Medium | Fast path | `src/fastpath.rs:136-146,152-167,170-178`; `src/tools.rs:719` | Synchronous `git remote` has no timeout and `plan_has_unchecked_tasks` reads `PLAN.md` uncapped on the REPL thread. | Add timeout and size cap, or reuse bounded async tooling. |
| F-27 | Medium | Fast-path handoff | `src/repl.rs:373-407,620-629`; ADR-007 `:33-37`; invariant 2 | `FastPath::FlowLoop` → `spawn_bg_action` checks `SafetyChecker` only and bypasses Harriet `eval_tool`. | Add `eval_tool` to the background spawn path; document the current asymmetry. |
| F-28 | Medium | Confinement | `src/tools.rs:20-36,308-309,323-324,421-422,454,469,501`; invariant 1 | TOCTOU symlink swap between canonicalization and open; dangling targets fail closed but cannot be created through this helper. | Re-verify or use `O_NOFOLLOW`/openat-style confinement at use time; note the non-existent-path limitation. |
| F-29 | High | Confinement | `src/tools.rs:525-551`; ADR-007 `:30-31`; invariant 1; `docs/ROBUSTNESS-REVIEW.md:499-514` | `fs.write_file` uses ad-hoc `contains("..")`/`is_absolute()`, so symlinked parents/leaves allow writes outside the workspace while benign `v1..v2.txt` names are rejected; approval prompt hides resolved target. | Route `fs.write_file` through canonicalized workspace confinement and show the resolved destination in the confirmation. |
| F-30 | Medium | Context helpers | `src/tools.rs:92-102,132-146,157-159,379-390`; `src/repl.rs:213-214`; `src/main.rs:154-155`; `src/daemon.rs:61`; invariant 1 | Bare `cwd.join(...)` reads follow symlinked `AGENTS.md`/`README.md`/mentioned files outside the root, injecting external content into prompts. | Canonicalize and re-check each joined file with `resolve_within_workspace` before reading; document symlink risk. |
| F-31 | High | Tool execution | `src/tools.rs:267-291,348-377`; ADR-007 `:25-27`; invariants 1,3 | `fs.grep` passes untrusted `pattern` to `rg` without `--` (option injection can add out-of-root roots or `--pre` commands), without timeout, policy gate, or redaction; git helpers are untimed. | Insert `--` before the pattern, bound execution, apply policy/confirmation/redaction, and time-limit git commands. |
| F-32 | High | Tool execution | `src/tools.rs:183-213,717-719`; `src/goal.rs:332`; ADR-007 `:25-26,60-62` | Piped stdout/stderr read only after exit → pipe-buffer deadlock; blocking `try_wait` sleep stalls the async goal executor; post-exit reads are untimed. | Drain both pipes concurrently with async I/O and timeouts; avoid blocking sleeps inside async tasks. |
| F-33 | Medium | Tool execution | `src/tools.rs:193-194,717-719`; ADR-007 `:25-26,60-62` | `child.kill()` terminates only the shell child; pipelines/subshells/grandchildren can outlive the 30s `run_command` timeout. | Kill the whole process group (`setsid` + negative-PID kill) on timeout. |
| F-34 | Medium | SSH tool | `src/tools.rs:235-265,599-627,635-680`; ADR-007 `:34-36`; invariant 3 | `ssh.inspect_host` checks host syntax but not discovered aliases, has no overall command timeout, skips `eval_tool`, and does not redact output; unknown check names silently default to `uptime`. | Validate against `ssh.list_hosts`, add a whole-command timeout, apply `eval_tool`/redaction, and reject unknown check names. |
| F-35 | Medium | Policy/redaction | `src/safety.rs:147-156,166-190`; `src/tools.rs:313,368,679,701-715,725`; `src/goal.rs:50-52,340-343`; invariant 3 | Confirmation prompts and raw tool results print/persist unredacted credentials; `confirm_stdin` ignores the `always` option supported by `confirm_choice_raw`. | Redact prompts and tool output before display/transcript; decide explicitly on `always` support for gated tools. |
| F-36 | Info | Policy baseline | `src/harriet.rs:54-73,102-131,147-178`; `src/tools.rs:695-715`; ADR-007 `:33-37`; invariant 4 | Fail-open Harriet bridge works as designed with local `SafetyChecker` fallback. | No action; retain regression coverage for missing/unparseable `harriet`. |
| F-37 | Medium | Daemon lifecycle | `src/daemon.rs:119-124,184-189,238-244`; ADR-006 `:28-33` | `kill(pid, 0) == 0` treats EPERM from a foreign-UID live process as dead, allowing stale-state deletion or socket hijack. | Distinguish `EPERM` (alive) from `ESRCH` (dead) in `pid_alive`. |
| F-38 | Medium | Daemon lifecycle | `src/daemon.rs:192-221`; ADR-006 `:36` | 15-byte `/proc/<pid>/comm` truncation and broad `lens-*` prefix permit false identity matches on recycled PIDs. | Verify `/proc/<pid>/exe`, UID, or start time in addition to comm; narrow prefix matching. |
| F-39 | Medium | Daemon lifecycle | `src/daemon.rs:112-125`; ADR-006 `:34-35` | No binding between socket inode, PID file, and running daemon; an overwritten PID file can delete or misclassify an active socket. | Bind PID/start-time metadata to the socket inode or peer credentials, or document the best-effort model. |
| F-40 | High | Daemon lifecycle | `src/daemon.rs:110-111,127-144` | `run_daemon` ignores live-daemon detection, unconditionally replaces `lens-rust.sock`, overwrites the PID file, and discards PID write errors — orphaning the first daemon. | Abort startup when a live daemon is detected and surface PID write failures; interim: never launch two `lens daemon` processes concurrently. |
| F-41 | Medium | Daemon lifecycle | `src/daemon.rs:112-125,146-159,253,255-256` | No SIGTERM/SIGINT handler or shutdown unlink; externally killed daemons leave stale socket/PID files until next startup cleanup. | Install graceful shutdown cleanup for socket and PID files; interim: use `lens daemon --stop` rather than external signals. |
| F-42 | High | Daemon input | `src/daemon.rs:15-22,50,58-62,72,74-77`; `src/tools.rs:92-102,132-146`; `src/main.rs:119,126,131`; ADR-006 `:34-35`; ADR-007 `:17-37`; invariant 1 | Unvalidated client-supplied `cwd` lets any local socket client read arbitrary files via `Ask` and sets an arbitrary tool root for `Goal`. | Validate `cwd` against the daemon's approved workspace and canonicalize before use; restrict socket permissions/directory ownership. |
| F-43 | Medium | Daemon requests | `src/daemon.rs:40-41,64,76,102,146-153,161-181`; `src/commands.rs:186,283`; `src/main.rs:134`; ADR-006 `:20-22,37-40` | No line-size cap, connection/task concurrency cap, request deadline, connect/read timeout, or disconnect cancellation; stalled requests hang callers. | Add line and concurrency limits, request deadlines, and disconnect-aware cancellation; set timeouts on `send_request` and `doctor` pings. |
| F-44 | High | Daemon approval | `src/daemon.rs:72-90`; `src/tools.rs:688-734`; `src/safety.rs:147-156`; ADR-006 `:21-22`; ADR-007 `:33-37`; invariants 2,3 | `Goal` RPC reaches `confirm_stdin`, which fails closed on EOF with no interactive stdin, prints unredacted prompts to daemon logs, and offers no RPC approval channel. | Add an explicit approval round-trip or an opt-in non-interactive policy profile with documented Harriet/SafetyChecker rules; interim: avoid `DaemonRequest::Goal` without a TTY. |
| F-45 | Medium | Daemon config/output | `src/daemon.rs:43-47,64-84`; `src/main.rs:104`; `src/goal.rs:50-52`; invariant 3 | Config reloaded per line from the daemon's `HOME` (can differ from client's); `Ask` answer/error and `Goal` error responses are unredacted. | Load config once or scope it per client, and apply `redact_secrets` to every response field; document single-HOME daemon operation. |
| F-46 | Medium | Daemon stop | `src/daemon.rs:238-256` | `stop_daemon` unlinks socket/PID immediately after SIGTERM without waiting for process exit, racing the dying listener. | Poll for exit (or wait for listener shutdown) before unlinking; interim: wait briefly and verify the socket before restarting. |
| F-47 | Medium | Daemon stop | `src/daemon.rs:253-260`; `src/main.rs:198-205` | Failed `libc::kill` after identity checks still reports `Ok("Cleaned up ...")`, masking a live daemon. | Return an error when `kill` fails; interim: verify daemon liveness with a `Ping` after `--stop`. |
| F-48 | Medium | Daemon client | `src/daemon.rs:162-180`; `src/commands.rs:186,283` | `send_request` has no connect/read timeouts and reports EOF only as `"Invalid daemon response: EOF while parsing a value"`, with no stale-socket hint. | Add timeouts and an explicit EOF/stale-socket diagnostic suggesting `lens daemon` or stale-file cleanup. |

Severity totals: 10 High (F-01, F-02, F-07, F-22, F-29, F-31, F-32, F-40,
F-42, F-44), 32 Medium, 5 Low (F-09, F-11, F-13, F-21, F-24), and 1 Info
baseline (F-36).

### Prioritized Recommendations

1. **P0 — Close invariant breaches and indefinite hangs first.**
   - Workspace confinement (invariant 1, F-29, F-31, F-30, F-42): make
     `fs.write_file` use canonicalized containment, insert `--` and a timeout
     in `fs.grep`, canonicalize context-helper reads, and validate daemon
     `cwd`. Until changed, treat `fs.write_file` and unattended daemon goals
     as unsafe on workspaces containing symlinks and avoid exposing the
     socket to other local users.
   - Policy gating (invariant 2, F-27, F-44): add Harriet `eval_tool` to
     `FastPath::FlowLoop` and design a daemon `Goal` approval channel (or
     document that non-interactive `Goal` cannot satisfy approval and prefer
     the interactive REPL for tool-running goals).
   - Secret redaction (invariant 3, F-16, F-18, F-35, F-45): redact before
     printing prompts/tool/model errors, across all persisted `GoalRecord`
     fields, and in all daemon responses; note existing `goals.json` files may
     already contain unredacted `objective`/`cwd`.
   - Timeouts and cancellation (F-01, F-02, F-32, F-40, F-43): bound error
     bodies, add a total stream deadline plus caller cancellation, drain
     subprocess pipes asynchronously, and refuse to hijack a live daemon.
2. **P1 — Restore ADR-005/006/007 grounding and reliability contracts.**
   - Call `build_cwd_context` and `extract_mentioned_files_context` in
     `execute_goal_loop`/`resume_goal`, verify Harriet `stop` on every `done`,
     and budget the transcript (F-22, F-15, F-17).
   - Decode SSE lines as complete UTF-8 frames, cap line/answer sizes, and
     surface malformed/`error` frames and `list_models` schema mismatches
     instead of `Ok("")`/`Ok(vec![])` (F-07, F-08, F-03, F-04, F-05, F-06,
     F-12).
   - Harden daemon lifecycle: `EPERM`-aware `pid_alive`, `/proc/<pid>/exe`
     identity, inbound line/concurrency limits, graceful shutdown cleanup,
     and `stop_daemon` exit verification (F-37–F-41, F-46, F-47).
3. **P2 — Tighten tool, fast-path, and client edge cases.**
   - Process-group kill and concurrent pipe draining for `run_with_timeout`
     plus timeouts on git/SSH/PLAN.md reads (F-26, F-33, F-34, F-31).
   - Locked `goals.json` updates with unique temp files, unique goal IDs, and
     explicit resume-cwd confirmation (F-19, F-20, F-21).
   - Preserve command case and punctuation in the `?` fast path and restrict
     preposition stripping (F-23, F-24, F-25).
   - Add client/daemon timeouts, explicit EOF diagnostics, redacted discovery
     errors, and skip empty `on_chunk` callbacks (F-09, F-10, F-11, F-13,
     F-43, F-48).
4. **Documentation-only controls (no code changes).**
   - Record the deviations above in ADR-005 (no total deadline/cancellation),
     ADR-006 (no request limits, cwd validation, shutdown handler, or Goal
     approval RPC), and ADR-007 (`fs.write_file` confinement gap, missing
     per-turn goal grounding, one-shot `stop` check, transcript redaction
     scope).
   - Document operational guidance: run a single daemon per `HOME`, prefer
     `lens daemon --stop`, avoid non-interactive daemon `Goal` and symlinked
     workspaces until P0 fixes land, and set `LENS_API_KEY` for custom
     endpoints.
