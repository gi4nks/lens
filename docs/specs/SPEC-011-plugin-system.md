# SPEC-011: Plugin System — Interface, Registry & Built-ins

- **ID**: SPEC-011
- **Cluster**: Plugins
- **Status**: Draft
- **Date**: 2026-08-08
- **Source**: reverse-engineered from code (files listed in §8)

## 1. Purpose
Lens is extensible through plugins: plain objects with lifecycle hooks
(`onActivate/onDeactivate`), command hooks (`onCommand`), post-exec hooks
(`onOutput`, `onSuggest`) and AI context hooks (`onSystemPrompt`). A registry
dispatches hooks in registration order; plugins can be shipped built-in, loaded
from `~/.lens/plugins/*.js`, or managed via `/plugin list|load|unload`.

## 2. Scope
- **In scope**: `LensPlugin` interface, `PluginRegistry` (register/unregister/
  get/list + 4 dispatchers), `loadPluginsFromDisk`, built-in plugins (alias,
  safety, memory, project-analyzer, proactive-suggestions), examples (hello,
  git-status), registration bootstrap order.
- **Out of scope**: plugin packaging/distribution, plugin API versioning,
  sandboxing (disk plugins run in-process), harness policy plugins (SPEC-103).
- **Entry points**: `PluginSystem.ts` (registry), `useShellEvents.ts` bootstrap,
  `/plugin list|load|unload` commands.

## 3. Data Model
- `LensPlugin` (PluginSystem.ts:31-70): `{name, version, description?, _path?,
  onActivate?, onDeactivate?, onCommand?(cmd) → string|null|undefined, onOutput?(ctx),
  onSuggest?(ctx) → CommandSuggestion[]|undefined, onSystemPrompt?(prompt) → string}`.
- `SuggestionContext = {command, exitCode, output, cwd, history}` (PluginSystem.ts:9-15).
- Registry: `Map<string, LensPlugin>` singleton `pluginRegistry` (PluginSystem.ts:75-149).
- Disk dir: `~/.lens/plugins/` (`.js` files, `export default` or named export)
  (PluginSystem.ts:151-183).

## 4. Flows

### 4.1 Happy path
1. Bootstrap registers built-ins in order: hello, git-status, **alias**, **safety**,
   **memory**, project-analyzer, proactive-suggestions, then `loadPluginsFromDisk()`
   (useShellEvents.ts:58-65).
2. `dispatchCommand(cmd)` — fold over `onCommand` hooks; first `null` blocks
   (returns null), first non-undefined rewrites the command
   (PluginSystem.ts:107-121). Order matters: alias expands before safety checks.
3. `dispatchOutput(ctx)` — every `onOutput` hook runs (memory plugin saves failures)
   (PluginSystem.ts:123-127).
4. `dispatchSuggest(ctx)` — collect all suggestions (PluginSystem.ts:129-136);
   TUI shows max 2 (useShellEvents.ts:353-358).
5. `dispatchSystemPrompt(prompt)` — sequential prompt enrichment (project-analyzer
   injects project context) (PluginSystem.ts:138-146).
6. Disk loading: read `.js` files, dynamic-import, validate `name`+`version`,
   set `_path`, register; failures logged, never thrown
   (PluginSystem.ts:158-183).

### 4.2 Edge cases & error handling
- Duplicate registration by name → warning + skip (PluginSystem.ts:79-82).
- Disk plugin with missing name/version → skipped with warning (PluginSystem.ts:173-176).
- Plugin import failure → warning, plugin not registered (PluginSystem.ts:179-181).
- `onCommand` returning `null` → dispatch returns null immediately; subsequent
  plugins are NOT consulted (PluginSystem.ts:112-115).

## 5. Invariants & Business rules
- Registration order IS dispatch order; alias must precede safety (AGENTS.md).
- `onCommand` can block (null), rewrite (string) or passthrough (undefined) — no
  other contract.
- Disk plugins are trusted code running in the lens process (no sandbox).
- Plugins never throw into the main flow: dispatch is not wrapped in try/catch,
  so a throwing plugin propagates (see §9).

## 6. UI / UX surface
- `/plugin list|load|unload` (AGENTS.md route map; commands/index.ts + pluginHandler).
- Plugin messages in history: `[Plugin] Registered: …`, `[Plugin] desc: cmd`.

## 7. Acceptance criteria (Given/When/Then)
- **G1**: Given two plugins A (rewrites) and B (rewrites), When `dispatchCommand(x)`
  runs, Then B receives A's output (fold, PluginSystem.ts:107-121).
- **G2**: Given a plugin whose `onCommand` returns null, When `dispatchCommand` runs,
  Then it returns null immediately and later plugins are skipped
  (PluginSystem.ts:112-115).
- **G3**: Given a disk file with no `version` export, When `loadPluginsFromDisk` runs,
  Then it logs a warning and does not register it (PluginSystem.ts:173-176).
- **G4**: Given two plugins returning suggestions, When `dispatchSuggest` runs, Then
  the result contains suggestions from both in registration order
  (PluginSystem.ts:129-136).
- **G5**: Given `pluginRegistry.register` called twice with the same name, When the
  second call happens, Then it is skipped with a warning (PluginSystem.ts:79-82).

## 8. Key implementation map
| Concern | File(s) |
|---|---|
| interface + registry + disk loader | `src/plugins/PluginSystem.ts` |
| bootstrap order | `src/hooks/useShellEvents.ts` (58-65) |
| alias built-in | `src/plugins/built-in/alias-plugin.ts` |
| safety built-in | `src/plugins/built-in/safety-plugin.ts` (SPEC-006) |
| memory built-in | `src/plugins/built-in/memory-plugin.ts` (SPEC-009) |
| project analyzer | `src/plugins/built-in/project-analyzer-plugin.ts`, `src/analyzer/ProjectAnalyzer.ts` |
| proactive suggestions | `src/plugins/built-in/proactive-suggestions-plugin.ts` |
| plugin commands | `src/handlers/pluginHandler.ts`, `src/commands/index.ts` |

## 9. Open questions / discrepancies
- Dispatchers do NOT catch plugin exceptions: a throwing `onSuggest` or `onOutput`
  propagates into `onExitCode` (useShellEvents) and can break the post-exec chain —
  only `loadPluginsFromDisk` catches per-plugin errors (SPEC-ISSUE-013).
- `onCommand` has no async support: hooks are synchronous, so plugins cannot do
  async I/O in the command path (alias/safety are sync; any future network-backed
  policy plugin must block the loop).
- Built-ins are hard-registered in code; `/plugin unload` can remove them, but the
  next restart re-registers them (no persisted disable list).
- `pluginHandler` tests exist (handlers/__tests__/pluginHandler.test.ts) but the
  built-in plugin logic (alias/safety/memory) has no dedicated unit tests.
- The examples (hello, git-status) are always registered in production
  (useShellEvents.ts:58-59) — examples ship enabled by default.

## 10. Related
- SPEC-006 (safety plugin), SPEC-009 (memory plugin), SPEC-008 (dispatch points),
  SPEC-103 (target: policy plugins integrated with harness policyTags).
  Tests: `src/plugins/__tests__/PluginSystem.test.ts`,
  `src/plugins/__tests__/loadPluginsFromDisk.test.ts`,
  `src/handlers/__tests__/pluginHandler.test.ts`.
