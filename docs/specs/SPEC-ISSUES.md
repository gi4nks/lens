# SPEC-ISSUES — lens cross-cutting findings

> Discrepancies between documented invariants / AGENTS.md claims and actual code
> behaviour, discovered during spec reverse-engineering (2026-08-08). Each issue
> feeds the spec-driven → test-driven pipeline. Status: Open → Fixing → ✅ Fixed
> (with SPEC-ID or commit reference).

## AI layer

- **SPEC-ISSUE-001 — No OMLX/OPENCODE support** — ~~`createProvider` routes only
  ollama/gemini/anthropic to wise and openai to the legacy client
  (src/ai/Provider.ts:6-17); `wiseConfig` omits `omlx`/`opencode`
  (src/ai/WiseProvider.ts:17-21) even though `@gi4nks/wise` supports both and
  homo uses OMLX on parmenide:8010/v1.~~ ✅ **Fixed 2026-08-08** (SPEC-107:
  routing + `resolveProviderEndpoint` + `/omlx` `/opencode` `/apikey`).
- **SPEC-ISSUE-002 — Regex JSON extraction** — ~~`/\{[\s\S]*"suggestions"[\s\S]*\}/`
  (src/handlers/gptHandler.ts:71) and
  `/\{[\s\S]*"orchestration_plan"[\s\S]*\}/` (src/engine/OrchestrationEngine.ts:17)
  are first-match, unbounded regexes over raw LLM text; nested braces or multiple
  JSON blocks break them.~~ ⚠️ **Partially fixed 2026-08-08** (SPEC-102): plan
  execution now routes through the harness GoalSpec compiler (`/goal`); the
  `suggestions` regex remains for translation mode.
- **SPEC-ISSUE-003 — Frozen plans, no verification** — ~~the TUI plan path writes
  commands with a fixed 1000ms sleep and never checks exit codes between steps
  (src/handlers/commandHandler.ts:49-56); `OrchestrationEngine.executePlan`
  (which stops on error) is dead code in the live flow. No goal verification:
  "done" is asserted by the LLM.~~ ✅ **Fixed 2026-08-08** (SPEC-102: plans
  deprecated, `/goal` verifies via predicates).
- **SPEC-ISSUE-004 — Unbudgeted auto-fix LLM calls** — ~~every failed command
  triggers an LLM call with NO budget/throttle and single-regex
  `FIX_COMMAND:` extraction (src/hooks/useShellEvents.ts:310-338); a retry loop
  burns tokens per failure with no same-failure detection.~~ ✅ **Fixed
  2026-08-08** (SPEC-104: `/fix` runs a budgeted harness loop;
  useShellEvents auto-fix still active for direct-shell failures).
- **SPEC-ISSUE-016 — Local questions returned instructions instead of facts** — ~~a
  question about the largest file received generic command examples, and markdown
  fences were misread as an orchestration plan.~~ ✅ **Fixed 2026-11-11**:
  the largest-file intent runs a fixed read-only command after SafetyChecker and
  Harriet checks, then displays the measured path/size; plan extraction requires
  explicit `orchestration_plan` JSON (SPEC-004/005).

## Safety

- **SPEC-ISSUE-015 — Command detection interpolated input into a shell** — ~~
  `ContextParser.isShellCommand()` built `which ${firstWord}` and passed it to
  `exec`, so shell metacharacters in typed input could execute during command
  classification.~~ ✅ **Fixed 2026-11-09**: use `execFile('which', [firstWord])`;
  a regression test verifies a metacharacter payload cannot create a sentinel.

- **SPEC-ISSUE-007 — AI proposals bypass the safety gate** — ~~suggestions and
  orchestration plans (SPEC-004/005) never pass `SafetyChecker`; the same
  `rm -rf` typed directly is blocked but AI-proposed executes after a plan y/n
  that is not the safety flow.~~ ✅ **Fixed 2026-08-08** (SPEC-103:
  `run_command` carries a `policyCheck` from SafetyChecker; the harness blocks
  dangerous commands before execution with POLICY_VIOLATION).
- **SPEC-ISSUE-012 — OSC 9001 depends on user rc** — ⚠️ **Partially fixed
  2026-11-09**: Lens now chains user startup files, installs hooks with
  `add-zsh-hook` after `.zshrc`, recognizes CR/LF submissions, and parses OSC
  controls across PTY chunk boundaries (`src/pty/zshStartup.ts`,
  `src/pty/oscParser.ts`). Synthetic and actual-user-config PTY probes observed
  cwd, nonzero exit, and Ctrl-C status. Runtime plugins that later replace the
  hook list remain an unverified edge case; keep this finding open until covered.

## Persistence & plumbing

- **SPEC-ISSUE-008 — Embeddings computed, never used** — ~~`/history` did not
  consume stored embeddings.~~ ✅ **Closed 2026-11-11: finding was stale**;
  `handleHistory` embeds the query, reads `withEmbeddings()`, and ranks records
  with cosine similarity. Synthetic retrieval tests compare this with FTS and
  confirm a semantic match where lexical search returns no result.
- **SPEC-ISSUE-010 — Over-broad secret redaction** — ~~`/key|token|password|secret|
  auth|apikey/i` redacted benign commands like `ssh-keygen` / `keyword …`.~~ ✅
  **Fixed 2026-11-11**: context-aware redaction masks values in secret assignments,
  named options, auth/API-key headers, credential URLs and PEM private-key blocks;
  regression tests verify benign commands remain searchable.
- **SPEC-ISSUE-011 — Full session dump per command** — ~~`saveSessionState` was
  called synchronously on every state update.~~ ✅ **Fixed 2026-11-11**:
  rapid snapshots are debounced, atomically renamed from a private temp file,
  and crash-recovery state is verified with fake-timer tests.
- **SPEC-ISSUE-013 — Plugin exceptions propagate** — ~~dispatchers did not catch
  plugin errors.~~ ✅ **Fixed 2026-11-11**: each failing hook is logged and disabled
  independently so later plugins continue; a failing activation is not registered
  and the safety command hook fails closed.
- **SPEC-ISSUE-009 — Daemon ask lifecycle and context remain limited** — ⚠️
  **Partially fixed 2026-11-12 (SPEC-108):** `lens ask` now uses structured
  workspace read tools, persists lifecycle and bounded tool summaries, cancels
  an in-flight provider request on client disconnect, and can resume a completed
  tool checkpoint in memory. It intentionally has no arbitrary shell tool;
  checkpoints do not survive daemon restart, and chat history is not retained.
  Daemon provider configuration (`~/.lens.json`) remains independent of TUI
  `/model` switches.
- ~~**SPEC-ISSUE-014 — oMLX API key not configurable**~~ ✅ **Resolved 2026-08-08**:
  Lens stores provider keys through `/config` and passes the configured oMLX key
  through Wise. This resolves the configuration gap, not live certification of an
  actual oMLX server. The current Parmenide port-8000 endpoint is Ollama; see
  SPEC-107 for that distinction.

## Cosmetic / drift

- CLI `--version` says `1.0.0` while package.json is `2.0.0` (src/cli.ts:17).
- `InputState.pendingPlan` (engine) is dead: `setPendingPlan` exists
  (InputEngine.ts:204-207) but nothing wires it; the store's
  `pendingOrchestrationPlan` is the live source (SPEC-005 §9).
- ~~`delete` action was a no-op without cursor position~~ ✅ **Fixed
  2026-11-09**: InputEngine now tracks a Unicode code-point cursor, implements
  Backspace/Delete and movement, and PromptLine renders that cursor.
- Examples plugins (`hello`, `git-status`) ship registered in production
  (useShellEvents.ts:58-59).

---

## Issue-to-spec map

| Issue | Spec (fix target) | Status |
|---|---|---|
| 001 | SPEC-107 | ✅ Fixed 2026-08-08 |
| 002 | SPEC-102 | ⚠️ Partially fixed 2026-08-08 (plan path; suggestions regex remains) |
| 003 | SPEC-102 | ✅ Fixed 2026-08-08 |
| 004 | SPEC-104 | ✅ Fixed 2026-08-08 |
| 007 | SPEC-103 | ✅ Fixed 2026-08-08 |
| 008 | `src/handlers/historyHandler.ts`, `src/modules/SemanticSearch.ts` | ✅ Closed 2026-11-11 (existing feature; finding was stale) |
| 009 | SPEC-106, SPEC-108 | ⚠️ Partially fixed 2026-11-12 (structured read tools, lifecycle summaries, disconnect cancellation, and in-memory resume; no persisted chat history or post-restart ask resume) |
| 010 | SPEC-010 | ✅ Fixed 2026-11-11 |
| 011 | `src/recovery/SessionRecovery.ts` | ✅ Fixed 2026-11-11 |
| 012 | — (robust exit-code hook) | Open |
| 013 | `src/plugins/PluginSystem.ts` | ✅ Fixed 2026-11-11 |
| 014 | SPEC-107 | ✅ Fixed 2026-08-08 (provider key configuration via `/config`) |
| 015 | — | ✅ Fixed 2026-11-09 (`execFile` argv; ContextParser regression test) |
| 016 | SPEC-004, SPEC-005 | ✅ Fixed 2026-11-11 (local measured answer; markdown examples remain prose) |
