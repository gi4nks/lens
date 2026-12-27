# Architecture

Lens is built as a single-binary **native Rust inline terminal wrapper**. It intentionally avoids fullscreen TUIs or alternate-screen buffers so native terminal scrollback, clipboard selection, colors, and interactive tools (`vim`, `ssh`, `htop`) work seamlessly.

## High-Level Data Flow

```text
User Input (rustyline REPL + Highlighter + Hinter + Completer)
  │
  ├── /slash cmd ──▶ commands/dispatch.rs (via AppContext; catalog in registry.rs)
  ├── !<id>      ──▶ db.get_by_id(id) ──▶ shell OR orchestration::handle_gpt
  ├── ? / /gpt / (/nl on non-shell) ──▶ orchestration.rs → ai.rs (SSE stream) ──▶ markdown.rs ──▶ db.record_command("? ...")
  ├── /goal      ──▶ goal.rs (max 8 steps)
  │                     ├─▶ harriet.rs (prompt / stop eval)
  │                     └─▶ tools.rs (fs.*, git.*, test.run, ssh.*, run_command) + safety.rs
  └── shell cmd  ──▶ alias expand ──▶ harriet.rs (Bash) ──▶ safety.rs ──▶ shell.rs ──▶ redact_secrets ──▶ db.rs (SQLite FTS5)

Background Daemon (lens daemon / --stop)
  └── Unix Socket (~/.lens/lens-rust.sock) ──▶ daemon.rs (Ping | Ask | Goal) ──▶ ai.rs / goal.rs
```

## Module Layering

The module graph is acyclic and layered: `main` → `repl` → `commands` → `orchestration` → feature modules. `src/orchestration.rs` is the lower-layer shared boundary for streaming AI answers and confirmation/policy-gated `<action>` execution; it depends on neither `repl` nor `commands`, so both layers can call it without a cycle. `src/registry.rs` is a leaf catalog module at the feature layer: tools, goal execution, completion, help rendering and dispatch all consume it without depending on `repl` or `commands`. `orchestration::tests` enforces the dependency DAG and the forbidden `commands -> repl` edge with `include_str!` static guards, while `tests/module_split.rs` bounds module sizes and pins the public compatibility paths.

Slash handlers receive one cohesive `AppContext<'a>` handle (`src/commands/context.rs`) instead of a 12-argument state vector, grouping the session `cwd`, `home`, `db`, mutable `cfg`, Tokio `rt`, `safety`, `tasks`, `env_vars`, `session_log`, `ai_turns` and `last_ai_answer`.

`src/commands.rs`, `src/repl.rs`, and `src/tools.rs` are thin facades declaring their cohesive submodules and re-exporting the public surface with `pub use`:

- `src/commands/` — `dispatch.rs` (slash routing), `context.rs` (`AppContext`, `SlashOutcome`, policy request builder), `config.rs`, `doctor.rs`, `tests.rs`.
- `src/repl/` — `session.rs` (inline REPL loop), `input.rs` (alias/env builtins, AI pipe splitting, shell-command detection), `tests.rs`.
- `src/tools/` — `context.rs`, `dispatch.rs`, `dispatch_inner.rs` (policy-gated execution), `workspace.rs`, `git.rs`, `process.rs`, `ssh.rs`, `tests.rs`.

## Module Overview (`src/`)

| Module | Responsibility |
|---|---|
| `main.rs` | `clap` CLI entrypoint (`repl`, `ask`, `goal`, `goals`, `daemon`, `history`, `config`, `setup`, `version`, `doctor`, `exec`) |
| `lib.rs` | Library crate root declaring all feature modules, including `pub mod registry;` |
| `repl.rs` | Thin facade over `src/repl/` with `pub use` re-exports; covers inline REPL loop, `Ctrl+C` AI stream cancellation, multi-turn `?`/`/gpt`, `!!`/`!id` dispatch |
| `repl/session.rs` | Inline REPL loop and `dispatch_line` routing into slash commands, AI queries, fast paths, and shell execution |
| `repl/input.rs` | Alias expansion, env builtins, AI pipe splitting, and shell-command detection |
| `commands.rs` | Thin facade over `src/commands/` with `pub use` re-exports and the static layering guard import |
| `commands/dispatch.rs` | Slash command handlers (`/use`, `/config`, `/history`, `/last`, `/rerun`, `/stats`, `/bg`, `/kill`, `/harriet`, `/sapiens`) routed via `AppContext` |
| `commands/context.rs` | `AppContext<'a>` / `SlashOutcome`, duration parsing, clipboard helper, and interactive `PolicyRequest` builder |
| `commands/config.rs`, `commands/doctor.rs` | Config-specific slash handlers and `lens doctor` report construction |
| `orchestration.rs` | Lower-layer shared AI/action boundary: SSE streaming, `<action>` parsing, assistant grounding prompts, and policy-gated action execution; static DAG guard tests |
| `registry.rs` | Leaf single source of truth: 14 `ToolDescriptor`s, 40 `SlashCommand`s, help rows, and static completion pools (`find_tool`, `find_slash_command`, `tool_prompt_listing`, `help_rows`, `subcommand_completion`) |
| `ui.rs` | Startup banner, `/version` summary, prompt formatting, grouped `/help`, `/config` table |
| `helper.rs` | `rustyline` `Completer` (slash commands, subcommands, `ssh` hosts, filenames), `Hinter`, and `Highlighter` |
| `ai.rs` | Unified OpenAI-compatible SSE streaming client & `/models` discovery with shared HTTP timeouts |
| `setup.rs` | Interactive `lens setup` / `/setup` configuration wizard with live `/models` discovery |
| `colorize.rs` | File-type, hidden-file, and permission colorization for plain `ls` output |
| `goal.rs` | Budgeted `/goal` loop (max 8 steps), JSON action parser, stagnation detection, and `~/.lens/goals.json` persistence |
| `tools.rs` | Thin facade over `src/tools/` with `pub use` re-exports and shared limits/`ToolOutput` |
| `tools/dispatch.rs`, `tools/dispatch_inner.rs` | Tool lookup, approval, and policy-gated execution |
| `tools/context.rs`, `tools/workspace.rs` | CWD/file grounding context and workspace path confinement |
| `tools/git.rs`, `tools/process.rs`, `tools/ssh.rs` | Git status helpers, bounded process execution, and SSH host parsing |
| `harriet.rs` | Deterministic policy bridge invoking `harriet eval --json` & `harriet doctor` (fail-open if binary absent) |
| `safety.rs` | Built-in regex `SafetyChecker`, `~/.lens_safety.json` loader, `confirm_stdin`, and `redact_secrets` |
| `sapiens.rs` | Optional HTTP client for Sapiens personal memory (`health`, `search`, `documents`, `remember`, `proposals`, `confirm`, `reject`, `canonical_facts` + prompt injection) |
| `db.rs` | SQLite + FTS5 command & AI query history (`~/.lens/lens.db`), filtered queries, ID lookup, stats/alias suggestions, and `history_max` pruning |
| `tasks.rs` | Background shell `TaskManager` (`/bg`, `/tasks`, `/output`) with bounded stdout/stderr capture |
| `daemon.rs` | Unix socket daemon (`~/.lens/lens-rust.sock`, `~/.lens/lens-rust.pid`) handling `Ping`, `Ask`, and `Goal` RPCs |
| `config.rs` | `~/.lens/config.json` loader/saver (`LensConfig`) |
| `shell.rs` | Subprocess shell execution & `cd` / `cd -` / `cd ~` path resolution |
| `markdown.rs` | Streaming ANSI Markdown formatter for AI responses |

## Policy & Safety Flow

1. **Direct Shell Execution (REPL)**:
   - Alias expansion → **Harriet** (`eval_tool("Bash")`) → built-in **`SafetyChecker`** → `confirm_stdin` if flagged → `execute_shell` → `redact_secrets` → `LensDb::record_command` → `LensDb::prune`.
2. **AI Queries (`?`, `/gpt`, `/nl on`)**:
   - `orchestration::handle_gpt` streams via `ai.rs` + `markdown.rs`, logs Q&A to `session_log` (`/export`), redacts secrets, and records `? <query>` in `LensDb` with duration and `[#id · ms]` badge so it is searchable in `/history` and re-runnable with `!<id>` / `/rerun <id>`.
3. **`/goal` Agent Loop**:
   - **Harriet** `prompt` check injects any policy context into the transcript.
   - Tool calls (`fs.apply_patch`, `run_command`) pass through **Harriet** (`Edit`/`Bash`) and **`SafetyChecker`** + interactive confirmation.
   - Before completing (`done`), **Harriet** `stop` check runs once to surface any verification requirements.
