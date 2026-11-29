# SPEC-006: Safety Gate — Builtin & Custom Rules, Confirmation Flow

- **ID**: SPEC-006
- **Cluster**: Safety
- **Status**: Draft
- **Date**: 2026-08-08
- **Source**: reverse-engineered from code (files listed in §8)

## 1. Purpose
Lens blocks dangerous shell commands before execution. The `SafetyChecker` applies 9
built-in regex rules plus user rules from `~/.lens_safety.json`; the `safety` plugin
plugs into the command pipeline and, when a command matches, stores a
`pendingSafetyCheck` that is resolved with an explicit y/n in the prompt.

## 2. Scope
- **In scope**: `SafetyChecker` (builtin rules, custom rules loading, `check()`),
  `safety-plugin.ts` (onCommand → pending state), the y/n confirmation in
  `commandHandler.handleSubmit`.
- **Out of scope**: allowlist/context-aware policy, risk scoring, rules for
  AI-proposed commands (suggestions/plans bypass this gate today), per-tool
  policy tags.
- **Entry points**: any shell command typed directly in the prompt.

## 3. Data Model
- `SafetyCheckResult = { isDangerous: boolean; reason: string }` (SafetyChecker.ts:7-10).
- `SafetyRule = { pattern: RegExp; reason: string }` (SafetyChecker.ts:12-15).
- Custom rules file `~/.lens_safety.json`: JSON array of `{pattern: string, reason: string}`
  — patterns compiled case-insensitively, invalid entries silently skipped
  (SafetyChecker.ts:36-49).
- Store: `pendingSafetyCheck: { command, reason } | null` (uiSlice).

## 4. Flows

### 4.1 Happy path
1. Submit a shell command → `pluginRegistry.dispatchCommand(cmd)` (commandHandler.ts:111).
2. `safety-plugin.onCommand` runs `safetyChecker.check(cmd)` (safety-plugin.ts,
   register order: alias → safety, PluginSystem bootstrap useShellEvents.ts:58-64).
3. Dangerous → plugin returns `null` and sets `pendingSafetyCheck` (safety-plugin.ts).
4. `dispatchCommand` returns `null` → `commandHandler` renders
   `⚠️ Dangerous command: <reason>\nExecute anyway? (y/n)` and clears input
   (commandHandler.ts:112-123).
5. User types `y` → command written to PTY, `pendingSafetyCheck` cleared
   (commandHandler.ts:69-77). `n` → cancelled (commandHandler.ts:78-82).
6. Safe → plugin returns `undefined` (passthrough) and execution proceeds.

### 4.2 Edge cases & error handling
- Builtin rules (SafetyChecker.ts:17-27): `rm -rf`, fork bomb, `dd if=…of=…`,
  `chmod -R 777`, `chown -R`, `mkfs`, `> /dev/sdX`, `> /dev/nvme`, `sudo <cmd>`.
- First match wins (SafetyChecker.ts:55-60) — a command matching multiple rules
  reports the first rule's reason.
- Custom rules file missing/unparseable → empty custom set (SafetyChecker.ts:37-48).
- Blocked command with no plugin setting pending state → generic
  `[Plugin] Command blocked` message (commandHandler.ts:120).
- Non-y/n input while a safety check is pending is swallowed (commandHandler.ts:67-84).

## 5. Invariants & Business rules
- Dangerous commands are NEVER executed without explicit user override (y).
- The safety gate applies only to direct shell commands, NOT to AI-suggested
  commands (SPEC-004/005 plans) — documented gap (SPEC-ISSUE-007).
- `sudo <anything>` is blanket-blocked even when harmless (`sudo echo hi`).
- Custom rules extend, never replace, builtins (SafetyChecker.ts:53).

## 6. UI / UX surface
- Warning: `⚠️ Dangerous command: <reason>` + `Execute anyway? (y/n)` system entry
  (commandHandler.ts:115-118).

## 7. Acceptance criteria (Given/When/Then)
- **G1**: Given `rm -rf /tmp/x`, When `safetyChecker.check` runs, Then it returns
  `{isDangerous:true, reason:'Recursive file deletion (rm -rf)'}` (SafetyChecker.ts:18).
- **G2**: Given a custom rule `{"pattern":"danger\\s+--force","reason":"custom"}`
  in `~/.lens_safety.json`, When `check('danger --force')` runs, Then it returns the
  custom reason (SafetyChecker.ts:36-49,53).
- **G3**: Given `git status`, When `check` runs, Then it returns `isDangerous:false`
  (SafetyChecker.ts:51-62).
- **G4**: Given a pending safety check for `rm -rf x` and input `y`, When submitted,
  Then the command is written to the PTY and the pending state clears
  (commandHandler.ts:69-77).
- **G5**: Given a pending safety check and input `n`, When submitted, Then nothing is
  written and the pending state clears (commandHandler.ts:78-82).

## 8. Key implementation map
| Concern | File(s) |
|---|---|
| rules engine | `src/safety/SafetyChecker.ts` |
| plugin hook | `src/plugins/built-in/safety-plugin.ts` |
| confirmation flow | `src/handlers/commandHandler.ts` (66-84, 112-124) |
| registration order | `src/hooks/useShellEvents.ts` (58-64) |

## 9. Open questions / discrepancies
- Safety gate is regex-block-only: no allowlist, no context (e.g. `sudo` in a
  container is fine), no risk tiering (SPEC-ISSUE-007). False positives require
  user override every time.
- `chmod -R 777` and `chown -R` block the exact token sequence; `chmod -R 755` is
  allowed (arguably fine, but the rule is narrower than its reason string).
- AI-proposed commands (suggestions view + orchestration plans) skip this gate
  entirely (SPEC-ISSUE-007) — the same `rm -rf` proposed by /gpt executes after a
  plan-y/n that is NOT the safety flow.
- The safety plugin's `onCommand` returns `null` and sets pending state; if another
  plugin later in the chain also returned null the first block wins — order
  (alias → safety) is fixed at bootstrap.

## 10. Related
- SPEC-002 (y/n in submit chain), SPEC-004/005 (AI proposals bypass), SPEC-011
  (plugin chain), SPEC-103 (target: policyTags + constraint_satisfied via harness).
  Tests: none for SafetyChecker (only alias/ollama/plugin handler tests exist).
