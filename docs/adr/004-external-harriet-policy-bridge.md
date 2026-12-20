# ADR 004: External Harriet Policy Bridge with Fail-Open Behavior

- **Status**: accepted
- **Date**: 2026-12-20

## Context
Lens executes shell commands and AI-proposed tools, so it needs a safety gate. Full policy authorship inside lens would duplicate — and drift from — the Harriet project, a dedicated deterministic policy engine shared across lens, Codex, OpenCode, and Pi. Policy rules evolve independently of lens releases, and lens must stay usable as a daily driver even when the policy tooling is absent or misconfigured.

## Decision
Policy gating is delegated to the **external `harriet` CLI** through a thin bridge in `src/harriet.rs`, with a built-in fallback:

- **Bridge**: `eval_tool` / `eval_turn` locate the `harriet` binary on `PATH` (or `~/.local/bin/harriet`) and invoke `harriet eval --tool/--event ... --json`, parsing structured JSON into a `HarrietDecision` (`Pass`, `Block(reason)`, `Context(text)`).
- **Fail-open**: if the binary is missing, fails to spawn, exits non-zero, or emits unparseable JSON, the decision is `Pass`. Harriet is advisory policy, not a hard availability dependency; the built-in `SafetyChecker` (9 regex rules + user rules from `~/.lens_safety.json`, with `confirm_stdin` y/n confirmation) still runs independently in `src/safety.rs`.
- **Bypass optimization**: trivial read-only commands (`ls`, `pwd`, `cat`, read-only `git` subcommands, … with no shell metacharacters) skip the harriet spawn entirely to keep the REPL fast.
- **Enforcement points**: `src/tools.rs` gates `run_command` (and other tools) through `eval_tool` before execution; `run_doctor` surfaces `harriet doctor` output for diagnostics, and `/config` can disable the bridge (`policy_harriet`).

## Consequences
- Positive: single source of truth for policy rules across the harness ecosystem; lens upgrades do not touch policy semantics.
- Positive: fail-open + built-in SafetyChecker means a missing/broken harriet install degrades, never blocks, the terminal.
- Negative: fail-open trades strictness for availability — a hostile environment without harriet is only protected by the built-in regex rules.
- Trade-off: a subprocess per gated call (mitigated by the trivial-read-only bypass and short-lived `--json` invocations).

## Scope / Files
- `src/harriet.rs` — binary discovery, `eval_tool`, `eval_turn`, `run_doctor`, JSON parsing, `is_trivial_readonly_command`, unit tests.
- `src/safety.rs` — built-in `SafetyChecker` rules, `confirm_stdin` y/n confirmation (independent fallback gate).
- `src/tools.rs` — workspace-confined tools; `run_command` gated by the harriet bridge before execution.
