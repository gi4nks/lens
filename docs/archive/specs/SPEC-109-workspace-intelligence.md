# SPEC-109 — Workspace Intelligence and Bounded History Tools

- **ID**: SPEC-109
- **Cluster**: AI / Safety
- **Status**: Implemented (2026-11-12)
- **Date**: 2026-11-12
- **Source**: Agent Runtime Roadmap Phase 5; extends SPEC-108's built-in typed catalog

## 1. Purpose

Give Lens enough structured, workspace-local evidence to understand a project's
shape, compare a few files, inspect recent Git history, and identify supported
test commands before proposing a workflow.

## 2. Scope

- **In scope**: `project.inspect`, `fs.read_many`, `git.log`, `git.show`, and
  `test.discover` as built-in, read-only, schema-validated tools.
- **Out of scope**: arbitrary script execution, dynamic project/plugin handlers,
  workflow scheduling, and writes beyond existing approval-gated `fs.apply_patch`.
- **Entry point**: the existing natural-language AgentRuntime used by `/gpt`,
  Harriet goal reads, and daemon `lens ask`.

## 3. Data Model

- `project.inspect` returns project name, detected root manifest names, inferred
  project types/package manager, recognized technology names, and safe script
  names. It never returns package script bodies or environment values.
- `fs.read_many` accepts one to four workspace-relative paths with optional line
  ranges and returns per-file success/error, line range, content hash, bounded
  line-numbered content, and truncation flags.
- `git.log` accepts a commit count from 1 to 20 and returns bounded commit hash,
  date, and subject rows.
- `git.show` accepts only a 7–40 character hexadecimal object ID and returns a
  bounded, redacted patch and summary.
- `test.discover` reports only test commands supported by the existing
  approval-gated `test.run`; package script values are never exposed or run.

## 4. Flows

### 4.1 Happy path

1. The runtime binds the current workspace CWD as trusted context.
2. The model may call `project.inspect` to identify the project and safe command
   names; the tool reads only a fixed set of root manifests.
3. It may use `fs.read_many` to compare a bounded set of relevant files, or
   `git.log` / `git.show` to ground a summary in commit history.
4. It may call `test.discover`; if a supported test command exists, execution
   remains a separate `test.run` call with its existing preview and approval.
5. Every result passes the registry's output schema and size budget before it is
   returned to the provider.

### 4.2 Edge cases & error handling

- Missing or malformed manifests produce empty metadata rather than executing
  project configuration.
- Symlinked root manifests are skipped; file reads keep the existing workspace
  confinement, binary/secret exclusions, and size checks.
- `fs.read_many` preserves successful entries when another path fails, replaces
  filesystem error details with safe messages, and truncates its aggregate output
  within its 4 KiB tool limit.
- Git tools use fixed argv, disable external diff/textconv, redact content, and
  enforce the existing timeout/output limits. Invalid commit identifiers fail
  schema validation.
- `test.discover` is informational. It has no process-spawning behavior.

## 5. Invariants & Business Rules

- The registry remains the only model-visible source of tool capabilities.
- All filesystem paths stay relative to the trusted workspace CWD.
- Project manifests are data, never imported, evaluated, or executed.
- Git history commands use no model-provided Git flags, revision expressions,
  shell fragments, external diff programs, or text conversion.
- Discovery cannot authorize execution; `test.run` continues to require a
  separate interactive approval.
- Every tool has versioned namespaced ID, Zod input/output contracts, effect,
  approval class, timeout, and output limit.

## 6. UI / UX surface

No new UI commands. The tools are available through the existing agent runtime;
tool summaries appear in Lens history and existing daemon run records.

## 7. Acceptance criteria (Given/When/Then)

- **G1**: Given a workspace with `package.json`, `tsconfig.json`, and lockfiles,
  When `project.inspect` runs, Then it reports project type, package manager,
  technology hints, and script names without returning script bodies, secrets,
  or unrelated file contents.
- **G2**: Given multiple valid workspace files and line ranges, When
  `fs.read_many` runs, Then it returns line-numbered/hash-backed results while
  keeping aggregate serialized output at or below 4 KiB.
- **G3**: Given one invalid path among valid `fs.read_many` paths, When the tool
  runs, Then it returns the valid file results plus a bounded safe error for the
  invalid entry.
- **G4**: Given a Git repository, When `git.log` and `git.show` run, Then recent
  commit evidence is returned with bounded output and redacted diff values; an
  invalid revision string is rejected before Git starts.
- **G5**: Given package scripts, `Cargo.toml`, or `go.mod`, When `test.discover`
  runs, Then it reports only supported test-runner commands and safe script names,
  never executing a command or revealing its body.
- **G6**: Given a natural-language runtime turn, When the provider requests
  `project.inspect`, `test.discover`, and `fs.read_many`, Then all execute through
  the same registry and trusted workspace CWD.

## 8. Key implementation map

| Concern | File(s) |
|---|---|
| Typed workspace file and Git tools | `src/agent/filesystemTools.ts` |
| Project inspection and test discovery | `src/agent/projectTools.ts` |
| Runtime integration | `src/agent/AgentRuntime.ts` |
| Focused tool tests | `src/agent/__tests__/workspaceIntelligence.test.ts` |
| Runtime integration regression | `src/agent/__tests__/AgentRuntime.test.ts` |

## 9. Open questions / discrepancies

- The built-in catalog is extensible through code registration; the workspace
  manifest remains an allowlist of already registered tools and does not load
  project-defined implementations.
- Long-running named workflow execution and job IDs are deferred to a future
  orchestration spec; discovered script names do not become runnable tools.

## 10. Related

- SPEC-108 (agent runtime), SPEC-106 (daemon lifecycle), and
  [`../agent-runtime-roadmap.md`](../agent-runtime-roadmap.md).
