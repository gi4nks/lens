# ADR 001: Use TypeScript ESM with `.js` Import Extensions

- **Status**: accepted

## Context
`lens` is a TypeScript CLI bundled with `tsup` and executed in a Node.js ESM runtime. Relative imports without explicit extensions cause mismatches between `tsx`, `tsup`, and standard ESM resolution.

## Decision
All relative imports inside `.ts` files under `src/**` must use explicit `.js` extensions.

## Consequences
- Consistent ESM resolution across dev, build, and runtime with no workarounds.
- `flow` automatically injects this rule when a step touches `src/**`.
