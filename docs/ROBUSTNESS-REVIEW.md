# Robustness Review — AI Integration, Goal/Fast-Path, and Daemon RPC

Date: 2026-12-26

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
