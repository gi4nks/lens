# Architecture

Lens is built as a single-binary **native Rust inline terminal wrapper**. It intentionally avoids fullscreen TUIs or alternate-screen buffers so native terminal scrollback, clipboard selection, colors, and interactive tools (`vim`, `ssh`, `htop`) work seamlessly.

## High-Level Data Flow

```text
User Input (rustyline REPL + Highlighter + Hinter + Completer)
  │
  ├── /slash cmd ──▶ repl.rs dispatch (/config, /history, /last, /rerun, /stats, /bg, /harriet, /sapiens, /export)
  ├── !<id>      ──▶ db.get_by_id(id) ──▶ shell OR handle_gpt
  ├── ? / /gpt / (/nl on non-shell) ──▶ ai.rs (SSE stream) ──▶ markdown.rs ──▶ db.record_command("? ...")
  ├── /goal      ──▶ goal.rs (max 8 steps)
  │                     ├─▶ harriet.rs (prompt / stop eval)
  │                     └─▶ tools.rs (fs.*, git.*, test.run, ssh.*, run_command) + safety.rs
  └── shell cmd  ──▶ alias expand ──▶ harriet.rs (Bash) ──▶ safety.rs ──▶ shell.rs ──▶ redact_secrets ──▶ db.rs (SQLite FTS5)

Background Daemon (lens daemon / --stop)
  └── Unix Socket (~/.lens/lens-rust.sock) ──▶ daemon.rs (Ping | Ask | Goal) ──▶ ai.rs / goal.rs
```

## Module Overview (`src/`)

| Module | Responsibility |
|---|---|
| `main.rs` | `clap` CLI entrypoint (`repl`, `ask`, `goal`, `goals`, `daemon`, `history`, `config`, `setup`, `version`, `doctor`, `exec`) |
| `repl.rs` | Inline REPL loop, `Ctrl+C` AI stream cancellation, multi-turn `?`/`/gpt`, `!!`/`!id` dispatch |
| `commands.rs` | Slash command handlers (`/use`, `/config`, `/history`, `/last`, `/rerun`, `/stats`, `/bg`, `/kill`, `/harriet`, `/sapiens`) |
| `ui.rs` | Startup banner, `/version` summary, prompt formatting, grouped `/help`, `/config` table |
| `helper.rs` | `rustyline` `Completer` (slash commands, subcommands, `ssh` hosts, filenames), `Hinter`, and `Highlighter` |
| `ai.rs` | Unified OpenAI-compatible SSE streaming client & `/models` discovery with shared HTTP timeouts |
| `setup.rs` | Interactive `lens setup` / `/setup` configuration wizard with live `/models` discovery |
| `colorize.rs` | File-type, hidden-file, and permission colorization for plain `ls` output |
| `goal.rs` | Budgeted `/goal` loop (max 8 steps), JSON action parser, stagnation detection, and `~/.lens/goals.json` persistence |
| `tools.rs` | Workspace-confined tools (`fs.*`, `git.*`, `project.inspect`, `test.run`, `ssh.*`, `run_command`) |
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
   - `handle_gpt` streams via `ai.rs` + `markdown.rs`, logs Q&A to `session_log` (`/export`), redacts secrets, and records `? <query>` in `LensDb` with duration and `[#id · ms]` badge so it is searchable in `/history` and re-runnable with `!<id>` / `/rerun <id>`.
3. **`/goal` Agent Loop**:
   - **Harriet** `prompt` check injects any policy context into the transcript.
   - Tool calls (`fs.apply_patch`, `run_command`) pass through **Harriet** (`Edit`/`Bash`) and **`SafetyChecker`** + interactive confirmation.
   - Before completing (`done`), **Harriet** `stop` check runs once to surface any verification requirements.
