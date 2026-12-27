# ADR 009: Structural layering and single source-of-truth registries

## Status
Accepted

## Date
2026-12-27

## Context
The native Rust edition grew by accretion: `handle_slash` carried a 12-argument
state vector, `repl` and `commands` called into each other, a few modules exceeded
800 lines, and tool descriptors, slash commands, help rows, and completion pools
were repeated across consumers. Duplicate catalogs drifted (aliases, help text,
policy flags), and cyclic imports made compilation order and unit testing
fragile. S1–S4 restructured the crate without changing runtime behavior.

## Decision
Enforce one acyclic dependency flow, `main → repl → commands → orchestration →
feature modules`, with `src/orchestration.rs` as the lower-layer AI/action
boundary (no `repl`/`commands` imports) and `src/registry.rs` as a leaf catalog
module (no `commands`/`repl` imports):

- `commands::AppContext<'a>` groups shared resources plus mutable REPL session
  state passed to `handle_slash`, replacing the 12-argument vector without
  changing behavior.
- `src/commands.rs`, `src/repl.rs`, and `src/tools.rs` are thin facades over
  cohesive `src/commands/`, `src/repl/`, and `src/tools/` submodules created by
  pure moves; `pub use` re-exports preserve every existing crate-internal and
  public path.
- `src/registry.rs` is the single source of truth for 14 `ToolDescriptor`s,
  40 `SlashCommand`s, help rows, and completion pools. `tools` re-exports
  `registry::normalize_tool_name` so callers keep a stable path while tool
  metadata (names, aliases, schemas, `harriet_kind`, confirmation flags) is
  defined once.
- Deterministic structural guards prevent regression: `orchestration::tests`
  uses `include_str!` source-graph checks for the layering boundary and DAG,
  and `tests/module_split.rs` pins submodule presence, line bounds,
  compatibility paths, and zero `crate::repl` imports in `src/commands/`.

### Alternatives considered
- **Keep the 12-argument `handle_slash` vector and `repl ↔ commands` cycle**:
  rejected because every state change required threading another parameter
  through callers, and the cycle made modules impossible to compile or test in
  isolation.
- **One monolithic module per layer**: rejected because 800+ line files mixed
  unrelated concerns (dispatch, doctor reports, tool execution, SSH), hurting
  navigation and review; cohesive submodules behind facades give the same API
  with clear ownership.
- **Duplicated per-consumer catalogs**: rejected because tool names, aliases,
  help strings, and policy metadata already drifted between dispatch, goal
  prompts, completion, and help output; a single leaf registry eliminates the
  drift source.
- **Runtime reflection / dynamic registration**: rejected as unnecessary for a
  fixed, typed Rust CLI where static tables are simpler, faster, compile-checked,
  and amenable to `include_str!` structural guards; dynamic plugins were already
  a non-goal.

## Consequences
- Positive: every new consumer reads the same catalogs and the same shared
  context/prompt builders; adding or renaming a tool or slash command no longer
  requires synchronizing multiple files.
- Positive: the acyclic graph and bounded submodules make `cargo test`,
  `cargo clippy --all-targets -- -D warnings`, and targeted unit tests fast and
  deterministic, with compile-time protection against reintroducing cycles or
  god modules.
- Positive: zero behavioral change for users; public/facade paths remain stable.
- Negative: adding a capability now requires updating the central registry and
  its guarded tests, so changes are more explicit than local ad-hoc edits.
- Negative: `include_str!` guards couple source layout and line counts to tests;
  intentional future splits must update the manifests deliberately.

## Scope/Files
- `src/orchestration.rs` (`run_ai_stream`, `handle_gpt`, `<action>` execution,
  layering `tests`)
- `src/registry.rs` (`ToolDescriptor`, `TOOLS`, `find_tool`,
  `normalize_tool_name`, `tool_prompt_listing`, `SlashCommand`,
  `SlashHandler`, `SLASH_COMMANDS`, `SLASH_COMMAND_NAMES`,
  `find_slash_command`, `help_rows`, `subcommand_completion`)
- `src/commands.rs` (`AppContext`, `handle_slash`, facade), `src/commands/{context,config,doctor,dispatch,tests}.rs`
- `src/repl.rs` (facade), `src/repl/{input,session,tests}.rs`
- `src/tools.rs` (facade, `normalize_tool_name` re-export), `src/tools/{context,dispatch,dispatch_inner,git,process,ssh,tests,workspace}.rs`
- `src/main.rs`, `src/helper.rs`, `src/ui.rs`, `src/goal.rs`, `src/daemon.rs`
- `tests/module_split.rs` (structural layout and layering guards)
- `docs/ARCHITECTURE.md`, `CONTEXT.md`, `docs/adr/002-native-rust-inline-terminal.md`
