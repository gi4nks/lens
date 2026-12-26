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
