# SPEC-INDEX — lens specification registry

Single source of truth for feature specifications. Core specs (SPEC-001…012) are
reverse-engineered from code on 2026-08-08 (baseline — they describe lens **as it
is today** and double as regression targets). Integration specs (SPEC-101…110)
describe the **harness integration target** ("The model may propose. The harness
decides.").

- Template: [`_TEMPLATE.md`](_TEMPLATE.md)
- Statuses: **Draft** (being written) → **In Review** → **Accepted** → **Implemented**
- Cross-cutting discrepancies: [`SPEC-ISSUES.md`](SPEC-ISSUES.md)
- Product roadmap and phase tracking: [`../roadmap-personal-terminal.md`](../roadmap-personal-terminal.md)
- Agent runtime and extensible typed-tool roadmap: [`../agent-runtime-roadmap.md`](../agent-runtime-roadmap.md)
- Spec-to-test mapping lives in `## 7. Acceptance criteria` of each spec; wiring
  to vitest suites is tracked in the `Driven by tests` column.

## Cluster map

| Cluster | Specs | Scope |
|---|---|---|
| Core | SPEC-001, 002, 007, 008, 009 | Identity, input pipeline, PTY layer, command lifecycle, memory & tasks |
| AI | SPEC-003, 004, 005, 107, 108, 109, 110 | Provider layer, /gpt & NL routing, orchestration plans, provider gap, conversational tools, workspace intelligence, SSH inspection |
| Safety | SPEC-006, 109, 110 | Safety gate (rules + confirmation), bounded workspace and SSH access |
| Persistence | SPEC-010 | LensDB, history JSONL, session recovery |
| Plugins | SPEC-011 | Plugin interface, registry, built-ins |
| Infrastructure | SPEC-012 | Daemon, IPC, background tasks |
| Harness-Integration | SPEC-101…106 | Architecture, goal executor, safety constraints, REPAIR /fix, task progress, daemon orchestrator |

## Registry

| ID | Spec | Cluster | Status | Driven by tests |
|---|---|---|---|---|
| SPEC-001 | Lens identity & runtime architecture | Core | Draft (§1–§10 complete) | — |
| SPEC-002 | Input pipeline (detection, state machine, keymap) | Core | Draft (§1–§10 complete) | InputEngine/Keymap/ContextParser suites exist |
| SPEC-003 | AI provider layer (wise + legacy OpenAI) | AI | Draft (§1–§10 complete, 4 discrepancies) | ollamaHandler test |
| SPEC-004 | /gpt, NL routing & local inspection | AI | **Implemented in part 2026-11-12** — added structured read-only AgentRuntime; deterministic largest-file inspection retained, suggestions still use JSON parsing | gptHandler, AgentRuntime, filesystemTools, localInspection |
| SPEC-005 | Orchestration plans (structured JSON only) | AI | Draft — **legacy flow deprecated by SPEC-102 (2026-08-08); markdown fallback removed 2026-11-11** | OrchestrationEngine.test |
| SPEC-006 | Safety gate (rules + confirmation) | Safety | Draft (§1–§10 complete) | — |
| SPEC-007 | PTY & shell layer (OSC, scrub, prompts) | Core | Draft (§1–§10 complete) | PromptParser.test |
| SPEC-008 | Command lifecycle (output, errors, hooks) | Core | Draft (§1–§10 complete) | — |
| SPEC-009 | Memory & task context | Core | Draft (§1–§10 complete) | — |
| SPEC-010 | Persistence & recovery | Persistence | Draft (§1–§10 complete) | — |
| SPEC-011 | Plugin system | Plugins | Draft (§1–§10 complete) | PluginSystem + loadPluginsFromDisk tests |
| SPEC-012 | Daemon & background | Infrastructure | Draft (§1–§10 complete) | — |
| SPEC-101 | Harness integration architecture | Harness-Integration | **Implemented (core) 2026-08-08** — dep `file:../harness`, `src/harness/{adapter,shell-tool,outcome-view,index}.ts` | goal-loop.test |
| SPEC-102 | Harness goal executor (replaces SPEC-005 flow) | Harness-Integration | **Implemented 2026-08-08** — `/goal` command + plan routing (open: bundled proposal, PTY executor) | goal-loop.test |
| SPEC-103 | Harness safety & constraints | Harness-Integration | **Implemented (SafetyChecker + Vibe tool policy) 2026-09-28** — `/goal`, `/fix`, and daemon `run_command` use global/project Vibe YAML rules with built-in fallback; Lens direct-shell confirmation remains active | goal-loop.test, vibe-policy.test, harness orchestrator/controller tests |
| SPEC-104 | Harness REPAIR /fix | Harness-Integration | **Implemented 2026-08-08** — `/fix` rewired onto the harness goal loop (budgeted, policy-gated, fix persisted to memory_entries) | goal-loop.test |
| SPEC-105 | Harness task & progress state | Harness-Integration | **Implemented 2026-08-08** — harness store slice, `onTurn` progress streaming, per-turn progress lines in /goal, TaskTracker goal-aware (goal presence wins), `# harness progress` prompt injection | progress-state.test, harness orchestrator onTurn test |
| SPEC-106 | Daemon-hosted orchestrator | Harness-Integration | **Implemented (2026-11-10)** — persisted lifecycle/checkpoints with EventLog & policy trace reconstruction, owner/PID recovery, same-ID daemon/TUI resume, `/tasks` goal view, one active daemon goal, disconnect cancellation | GoalRunStore.test, GoalRunner.test, AskClient.test, goalSocket.test |
| SPEC-107 | Provider gap: OMLX & OpenCode | AI | **Lens routing implemented 2026-08-08; current endpoint/config updated 2026-11-12** — actual oMLX server certification remains open | provider.test |
| SPEC-108 | Conversational agent runtime and typed tools | AI / Safety | **Built-in runtime implemented 2026-11-12** — typed filesystem/Git catalog, structured provider events, per-step Ollama budget fitting, TUI patch/test approval, workspace allowlists, daemon ask lifecycle persistence and in-memory resume; live certification beyond two Ollama tags and real-world adoption remain open | `src/agent/__tests__/*`, `src/ai/__tests__/{agentProvider,contextBudget,systemPrompts}.test.ts`, `src/harness/__tests__/*`, `src/daemon/__tests__/*` |
| SPEC-109 | Workspace intelligence and bounded history tools | AI / Safety | **Implemented 2026-11-12** — `project.inspect`, `fs.read_many`, `git.log`, `git.show`, and non-executing `test.discover` | `src/agent/__tests__/workspaceIntelligence.test.ts`, `src/agent/__tests__/AgentRuntime.test.ts` |
| SPEC-110 | Approval-gated SSH inspection tools | AI / Safety | **Implemented 2026-11-12** — `ssh.list_hosts` plus TUI-only `ssh.inspect_host` with fixed read-only commands and approval receipt validation | `src/agent/__tests__/sshTools.test.ts`, `src/agent/__tests__/ToolRegistry.test.ts` |

| SPEC-111 | Optional Sapiens shared memory | AI / Persistence | **Implemented locally 2026-11-22** — default off, scoped REST reads, consented context, explicit TUI approvals; real-service validation pending | `src/sapiens/__tests__/*` |

## Cross-cutting findings (SPEC-ISSUES.md)

Reverse-engineering uncovered 12+ discrepancies between AGENTS.md claims /
intended invariants and actual code. Highlights:

- **AI orchestration is regex-fragile** (ISSUE-002/003): structured JSON parsing
  still uses regex, but ordinary markdown examples no longer become plans; the
  `/goal` harness verifies completion.
- **AI proposals bypass safety** (ISSUE-007): stale for current Lens paths; TUI
  file changes use `fs.apply_patch` preview/approval/hash checks, while `/goal`
  shell commands remain policy-gated. Re-audit any new write tool.
- **Unbudgeted LLM calls on failure** (ISSUE-004): the auto-fix fires per failure
  with no limit or loop detection.
- **Provider gap** (ISSUE-001/014): Lens routing exists; live certification of
  additional providers and a real oMLX server remains open.
- **Dead/over-broad plumbing** (ISSUE-008/010/011/013): embeddings stored but
  unused, secret redaction too broad, full session dump per command, plugin
  exceptions propagate.

Full list with path:line evidence and issue→spec mapping: `SPEC-ISSUES.md`.
