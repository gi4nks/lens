# SPEC-108 — Conversational Agent Runtime and Typed Tools

**Status:** Built-in runtime implemented; live certification covers two Ollama models, daemon resume is in-memory only (2026-11-12)  
**Cluster:** AI / Safety  
**Implementation:** `src/agent/ToolRegistry.ts`, `src/agent/AgentRuntime.ts`, `src/agent/filesystemTools.ts`, `src/ai/WiseProvider.ts`, `src/handlers/gptHandler.ts`

## 1. Goal

Natural-language requests may use a versioned, typed tool catalog to obtain local evidence. Tool calls are structured provider events, validated against registered schemas and bounded by workspace scope, execution time, call count, output size, and cancellation. Shell commands typed by the user retain the normal PTY path.

## 2. Current contract

- Tool IDs are namespaced (`fs.read_file`), versioned, and unique per registry.
- The registry supports runtime enable/disable and validates `manifestVersion: 1` allowlists against IDs and versions already registered. A manifest cannot add a tool implementation or expand its declared effect/capabilities.
- Each tool declares description, Zod input/output schemas, effect, approval class, timeout, output limit, and executor.
- Model arguments are parsed before execution; executor output is parsed and byte-limited before it is returned to the provider.
- Registry IDs are translated to provider-safe names (`fs__read_file`); the model only sees registered tools.
- The initial built-ins are read-only file read, bounded recursive list, and literal text search. In the TUI only, `fs.apply_patch` can be registered when an interactive approval callback is available; daemon and Harriet registries remain read-only.
- The catalog also provides `git.status` and `git.diff` as read-only workspace inspections with fixed arguments, subprocess timeout, 3 KiB output cap, disabled external diff/textconv/fsmonitor, and credential redaction on diff lines.
- Filesystem operations resolve from the trusted request CWD, reject absolute/traversal paths and symlinks escaping the workspace, skip generated/private paths, binary content, and oversized files.
- Tool calls are serialized and capped at 8 per run and 5 KiB aggregate output. AI SDK execution stops after 6 steps. Provider cancellation uses the owning `AbortSignal`.
- Ollama prompt fitting runs before the request and before every SDK tool step. It preserves the latest request and complete tool-call/result groups, with a conservative character estimate rather than an exact tokenizer.
- The initial `/gpt` fit reserves 3,200 estimated tokens from the 7,000-token or 10,500-token input budget for bounded tool results and separately sent schemas; each later step refits its complete message history.
- A workspace `.lens/agent-tools.json` may apply a 16 KiB maximum, versioned allowlist against built-in tools. It cannot load or execute project/plugin code. TUI write/test tools remain approval-gated.
- Lens history displays tool invocation/result summaries; raw local content is returned to the model as tool data and is not displayed as user instructions.
- System instructions are selected through `src/ai/systemPrompts.ts` and can be customized in `/settings`; prompt text does not grant capabilities or change registry/policy decisions. Optional global custom instructions are appended only to conversational and daemon ask prompts.

## 3. GWT acceptance criteria

1. **Given** a workspace with `ROADMAP.md`, **when** the user asks what it contains, **then** the conversational runtime exposes `fs.read_file`, the provider invokes it with a relative path, and the result contains actual file lines and references before the final answer.
2. **Given** a tool input with an unknown ID, malformed schema, path traversal, escaping symlink, secret file, binary file, or oversized file, **when** the registry executes it, **then** execution fails before returning file content.
3. **Given** a tool that returns an invalid schema or exceeds its output limit, **when** its execution completes, **then** the provider receives a bounded tool error and no invalid output is accepted.
4. **Given** a cancelled run, **when** a tool call begins, **then** the runtime refuses execution and provider streaming observes the same cancellation signal.
5. **Given** a normal shell command, **when** the user submits it, **then** it continues to route through the existing shell detector and PTY, not the agent registry.
6. **Given** a provider stream containing text, a structured tool call, and its result, **when** Lens consumes it, **then** the AI adapter preserves these as distinct event types and surfaces provider errors with provider identity.

## 4. Explicit gaps

- Tool schemas are supplied through the AI SDK. Live structured tool calls are confirmed for Ollama `qwen3.5:9b-mlx` and `gemma4:12b-mlx`; support for other configured provider/model pairs is not proven. Lens forwards a configured Ollama key to model listing and inference when one is set; the live endpoint used in this verification accepted requests without an Ollama key in Lens configuration.
- The filesystem registry is shared with Harriet `/goal` and daemon goal/ask runs; Harriet creates verified facts and persists goal tool events. Daemon chat `ask` persists status and redacted tool summaries under `~/.lens/agent-runs/`, inspectable with `lens agent-runs`; raw file content and answer stream are not saved.
- Workspace patch approval is implemented for the TUI: Lens displays the submitted unified diff, requires `y`/`n`, validates the original content hash, rejects symlinks, and checks the hash again after consent. External/destructive tools and arbitrary shell execution remain unavailable in conversational tools.
- The TUI can expose `test.run` after a patch. It accepts only `npm test`, `cargo test`, or `go test ./...` when the corresponding project manifest/script exists; exact invocation and CWD are shown for a separate approval. Runtime is limited to ten minutes and 11 KiB of captured output, with recognized credentials redacted before output is sent to the model.
- A live Qwen context stress check started with 62 synthetic messages; the prepared first-step payload was one message at an estimated ~4,500 input tokens, retained the exact latest request, omitted the old bulk history, and returned the marker read from a synthetic file. This uses Lens's conservative character estimate, not the model tokenizer.
- A live Qwen multi-step check performed five serial `fs.read_file` calls on separate synthetic files and returned all five exact markers. This verifies a bounded multi-step run, not a long-duration soak.
- TUI tool lifecycle display is summary text in history; daemon `ask` persists lifecycle and bounded tool summaries, while raw answer streaming remains transient.
- Tool calling has live evidence for two Ollama tags. The `omlx` provider adapter, using the configured key, also invoked `fs.read_file` against the active Ollama OpenAI-compatible `/v1` endpoint and returned a synthetic marker; this proves adapter interoperability, not an oMLX server. On 2026-11-12, `parmenide:8000/v1/models` returned HTTP 403 while the configured Tailscale IP `100.111.246.99:8000` and `127.0.0.1:8000` over SSH returned 200; with `parmenide` forced to the same IPv4, changing only `Host` from `parmenide:8000` to `100.111.246.99:8000` changed 403 to 200, identifying a virtual-host/proxy rule. `/api/version` identified Ollama 0.40.15. The installed `/Users/gianluca/.local/bin/lens` was live-verified against that IP and read a synthetic fixture through `fs.read_file`. Other providers/models need live verification.
- Daemon `ask` runs are exercised through a real Unix socket; a disconnect aborts the provider signal and persists `cancelled`. `lens ask --resume-agent <id> <response>` resumes from a bounded in-memory provider checkpoint and reuses completed tool results; checkpoints are removed on completion or daemon shutdown and never written to disk. A daemon restart therefore fails closed and never replays the ask.
- The patch and test tools have an integrated synthetic run. A failed test is returned as a nonzero result while the approved atomic patch remains for inspection; automatic rollback remains open. A PTY test drives the actual AgentRuntime and filesystem registry through GhostPrompt and handleSubmit with a deterministic fake provider. On 2026-11-12, a live Qwen request also traversed the complete CLI/TUI: the preview appeared, the synthetic file remained unchanged before consent, and the exact patch was applied only after `y` followed by Enter. The user home and workspace were isolated temporary directories and removed after the run.
- If a provider finishes tool calls without final prose, the runtime summarizes validated tool results and errors instead of presenting a successful side effect as an empty-response failure. Tests cover applied and unchanged patches plus a failed test result. A live Qwen run read and patched a temporary fixture through the real registry after its approval callback checked the exact diff and unchanged pre-approval content.
- A live Qwen run selected `git.status` and `git.diff` on a temporary repository and correctly identified one modified tracked file and one untracked file.
- Third-party executable plugins and arbitrary workspace-provided handlers are intentionally not loaded. Identical calls with the same validated input reuse the completed result within a tool session to prevent repeating effects.

## 5. Verification mapping

| Requirement | Tests |
|---|---|
| Registry identity/schema/output/cancel | `src/agent/__tests__/ToolRegistry.test.ts` |
| Workspace confinement and local evidence | `src/agent/__tests__/filesystemTools.test.ts` |
| Git status/diff fixed invocations, bounded output, and secret redaction | `src/agent/__tests__/filesystemTools.test.ts` |
| ROADMAP end-to-end through registered tool | `src/agent/__tests__/AgentRuntime.test.ts` |
| Workspace allowlist and patch→test sequence | `src/agent/__tests__/filesystemTools.test.ts`, `src/agent/__tests__/ToolRegistry.test.ts` |
| Daemon ask reads and persists safe tool summaries through a Unix socket | `src/daemon/__tests__/DaemonAsk.test.ts`, `src/daemon/__tests__/AgentRunStore.test.ts` |
| Provider stream event mapping and errors | `src/ai/__tests__/agentProvider.test.ts` |
| Approval preview and y/n routing through the real prompt in a PTY | `src/agent/__tests__/approvalPty.test.ts`, `src/agent/__tests__/patchApprovalPtyWorker.tsx`, `src/handlers/__tests__/commandHandlerSafety.test.ts` |
| Tool-only provider completion returns verified outcome summary | `src/agent/__tests__/AgentRuntime.test.ts` |
| Per-step context compaction preserves current request/tool associations | `src/ai/__tests__/contextBudget.test.ts` |
| Existing `/gpt` routing and provider endpoints | `src/handlers/__tests__/gptHandler.test.ts`, `src/ai/__tests__/provider.test.ts` |

## 6. Follow-up

See the remaining limitations in [`../agent-runtime-roadmap.md`](../agent-runtime-roadmap.md): multi-provider live certification (including an actual oMLX server), resume after daemon shutdown, and executable third-party plugin support. A ten-request sequential soak passed on Ollama/Qwen with one verified filesystem tool call per turn; it does not establish longer-term user adoption. The current release deliberately fails closed on restart and does not load arbitrary plugin code.
