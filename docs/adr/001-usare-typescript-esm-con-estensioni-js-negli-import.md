# ADR 001: Use TypeScript ESM with `.js` Import Extensions

- **Status**: superseded (by [ADR 002](./002-native-rust-inline-terminal.md))

## Context
`lens` was a TypeScript CLI bundled with `tsup` and executed in a Node.js ESM runtime. Relative imports without explicit extensions caused mismatches between `tsx`, `tsup`, and standard ESM resolution, so all relative imports inside `.ts` files under `src/**` had to use explicit `.js` extensions.

## Decision
All relative imports inside `.ts` files under `src/**` must use explicit `.js` extensions.

## Consequences
- Consistent ESM resolution across dev, build, and runtime with no workarounds.
- `flow` automatically injected this rule when a step touched `src/**`.

## Supersession
This ADR is obsolete since the 2026-11-29 Rust replacement of the legacy Node.js/TypeScript implementation. The codebase is now native Rust (no `src/**/*.ts`, no `tsup`), so the ESM import-extension rule no longer applies. See [ADR 002](./002-native-rust-inline-terminal.md) for the current architectural decisions.
