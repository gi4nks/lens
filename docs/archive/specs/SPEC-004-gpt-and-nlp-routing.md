# SPEC-004: /gpt & NL Auto-Translation — AI Query Flow

- **ID**: SPEC-004
- **Cluster**: AI
- **Status**: Implemented in part (2026-11-12)
- **Date**: 2026-11-12
- **Source**: reverse-engineered from code (files listed in §8)

## 1. Purpose
Three paths share one handler: explicit `/gpt <query>`; conversational agent requests
that may use registered read-only workspace tools (plus the existing deterministic
largest-file inspection); and **auto-translation**, where a natural-language command
request becomes selectable terminal suggestions.

## 2. Scope
- **In scope**: `handleGpt(query, cmd)`, auto-translation/agent intent detection,
  local inspection, structured tool loop, suggestions parsing, conversation history
  and HistoryManager persistence.
- **Out of scope**: multi-step goal execution (SPEC-102), provider mechanics
  (SPEC-003), and direct shell command safety behavior (SPEC-006).
- **Entry points**: `/gpt <query>`; bare NL line (e.g. `come comprimo un pdf`).

## 3. Data Model
- Store: `conversationHistory` (last 10 messages used), `suggestions`,
  `view: 'suggestions'` (uiSlice/historySlice).
- `HistoryManager` record: `{userInput, mode:'ai'|'nlp', modelResponse}`
  (HistoryManager.ts:8-15).
- JSON contracts (prompt-enforced, not schema-validated):
  `{"suggestions":[{"cmd","description"}]}` (translation mode). Assistant tool
  calls use provider-native AI SDK tool-call messages; assistant prose is never parsed
  as a shell plan.

## 4. Flows

### 4.1 Happy path
1. Submit → `shouldRouteToAI` true → `handleGpt(cmd, cmd)`.
2. For a recognized local file-size question, create one fixed platform-native
   `find`/`stat` command. Check it with SafetyChecker and Harriet policy using the
   active CWD, then execute it there with a 30-second timeout. Show command, output,
   and measured result; this supported path does not call the model.
3. For a natural-language read/search request, `AgentRuntime` injects the registered
   filesystem tool schemas, fits the tool context within the Ollama input budget, and
   invokes the provider's structured tool loop. Results and errors appear as separate
   Lens history entries; final model text streams to a separate AI entry. Tools are
   serialized, cancelled with the run, and bounded by time/call/output limits.
4. For other queries, build the system prompt via
   `pluginRegistry.dispatchSystemPrompt(base)` — adds
   project context, recent output, TaskTracker context (gptHandler.ts:29-33;
   project-analyzer plugin, TaskTracker.getTaskContextString).
5. Text-only providers/fallback paths use `streamChat`; structured providers use
   `streamWithTools`. Text deltas stream to an `ai` entry without merging across
   intervening tool history.
6. Persist to HistoryManager with mode `nlp` or `ai`.
7. Translation mode: regex-extract `{...suggestions...}` JSON → parse → take first 3 →
   store `{suggestions, view:'suggestions', input:''}` (gptHandler.ts:69-81).
8. Assistant prose is returned as prose; `/goal` remains the Harriet path for executing
   workspace tasks. Markdown examples are never interpreted as tool calls or plans.

### 4.2 Edge cases & error handling
- Suggestions JSON not found / unparseable → `[Error] Unable to parse suggestions`
  system message (gptHandler.ts:79-81).
- Provider failure → `[Error] <message>` (gptHandler.ts:94-96).
- Unsupported local-inspection intents continue through the regular assistant or
  suggestion path; only registered intents may run automatically.
- Auto-translation and explicit /gpt share the same conversation history —
  auto-translation does NOT store `addConversation('user', …)`… it does
  (gptHandler.ts:36) — both modes append to the same conversation.

## 5. Invariants & Business rules
- Translation mode returns up to **3** suggestions (slice(0,3), gptHandler.ts:75).
- The largest-file inspection runs only its fixed command after SafetyChecker and
  Harriet policy approval; the model cannot supply or alter that command.
- Conversational filesystem tools are limited to the request CWD and registered
  `fs.read_file`, `fs.list_files`, `fs.search_text` IDs. Each uses Zod input/output
  schemas. Non-read-only or approval-requiring tools fail closed in this runtime.
- File data is untrusted context. Absolute/traversal paths, escaping symlinks, private
  credential files, generated folders, binary and oversized files are rejected.
- The current inspection covers largest-regular-file questions beneath the active
  CWD, includes hidden descendants, and excludes symlink files.
- Local results display the actual command and output. Markdown examples are never
  interpreted as execution plans.
- Translation output still relies on prompt-directed JSON and regex extraction; this
  does not apply to the structured provider tool-call channel.

## 6. UI / UX surface
- Suggestions view: `view:'suggestions'` renders selectable command cards
  (App/uiSlices); selecting executes the command.
- Thinking indicator: `setIsThinking(true/false)` (gptHandler.ts:16,97).
- Tool history displays the invoked tool and bounded result summary, followed by the
  model answer. This TUI history is not a durable run/event protocol; daemon `ask`
  separately persists lifecycle state and bounded tool summaries (SPEC-108).

## 7. Acceptance criteria (Given/When/Then)
- **G1**: Given the line `list all pdfs`, When `shouldRouteToAI` runs and `list` is
  not a known command, Then it returns true and `handleGpt` runs in translation mode
  (gptHandler.ts:100-104, commandHandler.ts:104-107).
- **G2**: Given an LLM response `{"suggestions":[{cmd,description}×4]}`, When the
  translation parser runs, Then exactly 3 suggestions are stored and the view
  switches to 'suggestions' (gptHandler.ts:71-78).
- **G3**: Given a natural-language local-file request, When `/gpt` runs, Then the
  provider receives only registered structured tool definitions and valid tool results
  are returned to the model before the final response (SPEC-108 tests).
- **G4**: Given an unparseable LLM response in translation mode, When parsing runs,
  Then a `[Error] Unable to parse suggestions` entry is added (gptHandler.ts:79-81).
- **G5**: Given `quale e' il file piu grande nella cartella` and synthetic files,
  When submitted, Then Lens checks and runs one fixed inspection in the active CWD,
  displays its command/output, and answers with the largest path and byte size
  without calling the model (`localInspection.test.ts`, `gptHandler.test.ts`).
- **G6**: Given SafetyChecker or Harriet blocks the inspection, When submitted,
  Then Lens reports the block and executes nothing (`localInspection.test.ts`).
- **G7**: Given an AI answer with a fenced shell example, When `/gpt` completes, Then
  no shell plan is produced; `/goal` remains the explicit goal-execution path.
- **G8**: Given a non-read-only tool registered by an extension, When the chat runtime
  binds its catalog, Then it rejects the tool until an approval/policy capability is
  available (`ToolRegistry.test.ts`).

## 8. Key implementation map
| Concern | File(s) |
|---|---|
| handler + prompts + parsing | `src/handlers/gptHandler.ts` |
| conversational agent runtime + typed registry | `src/agent/{AgentRuntime,ToolRegistry}.ts` |
| built-in local read tools | `src/agent/filesystemTools.ts` |
| local read-only inspection | `src/handlers/localInspection.ts` |
| plan extraction | `src/engine/OrchestrationEngine.ts` (extractPlan) |
| routing gate | `src/handlers/gptHandler.ts` (shouldRouteToAI) |
| context injection | `src/plugins/PluginSystem.ts` (dispatchSystemPrompt), `src/analyzer/ProjectAnalyzer.ts`, `src/modules/TaskTracker.ts` |
| history persistence | `src/history/HistoryManager.ts` |

## 9. Open questions / discrepancies
- JSON extraction is regex-first-match on the WHOLE response
  (`/\{[\s\S]*"suggestions"[\s\S]*\}/`, gptHandler.ts:71) — any prose before/after a
  valid JSON block still parses, but multiple JSON blocks or nested braces break it
  (SPEC-ISSUE-002). Same pattern in `OrchestrationEngine.extractPlan`
  (OrchestrationEngine.ts:17).
- ~~Markdown examples were mistaken for orchestration plans, and local fact
  questions returned instructions without measuring local state.~~ ✅ Fixed
  2026-11-11: largest-file questions use a fixed policy-checked inspection;
  orchestration extraction requires the explicit JSON contract (SPEC-ISSUE-016).
- Auto-translation and `/gpt` share `conversationHistory` — NL queries pollute the
  assistant conversation and vice versa; no per-mode history.
- Typed provider tool calls are structured via AI SDK, but provider/model support is not
  proven live for all configured endpoints. Translation suggestions still depend on a
  prompt plus JSON regex.
- The conversational runtime, Harriet goal facts, and daemon `ask` reuse the
  registered filesystem read tools; daemon goals also use the shared read catalog.
  Durable lifecycle summaries exist for daemon asks, while TUI tool events are not
  persisted as a run protocol. TUI writes are limited to approved `fs.apply_patch`;
  `test.run` requires a separate approval. The conversational runtime still has no
  arbitrary shell tool, and provider compatibility remains model-specific (SPEC-108).
- `historyManager.append` records `mode:'nlp'` for auto-translation but the
  `userInput` stored is the full NL line (gptHandler.ts:61-65) — fine, but there is
  no linkage between the suggestion chosen and the NL intent.

## 10. Related
- SPEC-002 (routing), SPEC-003 (provider), SPEC-005 (structured plans),
  SPEC-102 (multi-step goal execution). Tests: `src/handlers/__tests__/{gptHandler,localInspection}.test.ts` and `src/engine/__tests__/OrchestrationEngine.test.ts`.
