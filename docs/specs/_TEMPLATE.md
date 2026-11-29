# SPEC Template — use for every lens spec

> Copy this file to `docs/specs/SPEC-XXX-<slug>.md` and fill in. Keep it in **English**.
> Reverse-engineering rule: every claim must be traceable to code. When writing specs,
> cite `path:line` evidence. If behavior is ambiguous in code, record it in
> section 9 as an open question — never invent behavior.

```markdown
# SPEC-XXX: <Feature Name>

- **ID**: SPEC-XXX
- **Cluster**: Core | AI | Safety | Persistence | Plugins | Infrastructure | Harness-Integration
- **Status**: Draft | In Review | Accepted | Implemented
- **Date**: 2026-08-08
- **Source**: reverse-engineered from code (files listed in §8)

## 1. Purpose
Why this feature exists, the problem it solves for the user.

## 2. Scope
- **In scope**: …
- **Out of scope**: …
- **Entry points**: (slash commands, key bindings, CLI flags, TUI interactions)

## 3. Data Model
Entities and fields the feature reads/writes (store slices, SQLite tables, JSONL records).

## 4. Flows

### 4.1 Happy path
Numbered, concrete steps (who triggers → what happens → what is persisted).

### 4.2 Edge cases & error handling
Known branches, validation failures, provider errors, concurrency notes.

## 5. Invariants & Business rules
- Rules that MUST never be violated.

## 6. UI / UX surface
Components, shortcuts, states (loading/error/empty), disabled conditions.

## 7. Acceptance criteria (Given/When/Then)
- **G1**: Given … When … Then …
- **G2**: …
- **G3**: …

## 8. Key implementation map
| Concern | File(s) |
|---|---|

## 9. Open questions / discrepancies
- Any spec-vs-code mismatch, dead code, or undocumented behavior discovered.

## 10. Related
- Other SPEC ids, AGENTS.md invariants, tests that exercise this feature.
```

## Rules of the road
1. Each MUST have ≥3 GWT acceptance criteria (they become vitest wiring later).
2. IDs are assigned in SPEC-INDEX.md — do NOT create new IDs.
3. One feature per file; files go to `docs/specs/SPEC-XXX-<slug>.md`.
4. Do not modify code. Read-only probe + `write_file` for the spec only.
5. Core specs (SPEC-001…012) describe lens **as it is today** (baseline, regression
   targets). Integration specs (SPEC-101…) describe the **harness integration target**
   (SPEC-101 architecture, then feature-by-feature).
