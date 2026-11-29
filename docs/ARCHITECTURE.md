# Architecture

Lens is built as a single-binary **native Rust inline terminal wrapper**. It intentionally avoids fullscreen TUIs or alternate-screen buffers so native terminal scrollback, clipboard selection, colors, and interactive tools (`vim`, `ssh`, `htop`) work seamlessly.

## Module Overview (`src/`)

| Module | Responsibility |
|---|---|
| `main.rs` | `clap` CLI entrypoint (`repl`, `ask`, `goal`, `goals`, `daemon`, `history`, `config`, `exec`) |
| `repl.rs` | Inline REPL loop, startup banner, prompt builder, slash command dispatch, `/export`, `/stats`, `/rerun` |
| `helper.rs` | `rustyline` `Completer` (slash commands + filenames), `Hinter` (history autosuggestions), and `Highlighter` (syntax coloring) |
| `ai.rs` | Multi-provider SSE streaming client & `/models` discovery (`ollama`, `omlx`, `opencode`, `openai`, `anthropic`, `gemini`) |
| `goal.rs` | Budgeted `/goal` loop (max 8 steps), JSON action parser, stagnation detection, and `~/.lens/goals.json` persistence |
| `tools.rs` | Workspace-confined tools (`fs.*`, `git.*`, `project.inspect`, `test.run`, `ssh.*`, `run_command`) |
| `harriet.rs` | Deterministic policy bridge invoking `harriet eval --json` & `harriet doctor` (fail-open if binary absent) |
| `safety.rs` | Built-in regex `SafetyChecker`, `~/.lens_safety.json` loader, `confirm_stdin`, and `redact_secrets` |
| `sapiens.rs` | Optional HTTP client for Sapiens personal memory (`health`, `search`, `documents`, `remember`, `proposals`, `confirm`, `reject`) |
| `db.rs` | SQLite + FTS5 command history (`~/.lens/lens.db`), filtered queries, ID lookup, stats/alias suggestions, and `history_max` pruning |
| `tasks.rs` | Background shell `TaskManager` (`/bg`, `/tasks`, `/output`) with bounded stdout/stderr capture |
| `daemon.rs` | Unix socket daemon (`~/.lens/lens-rust.sock`, `~/.lens/lens-rust.pid`) handling `Ping`, `Ask`, and `Goal` RPCs |
| `config.rs` | `~/.lens/config.json` loader/saver (`LensConfig`) |
| `shell.rs` | Subprocess shell execution & `cd` / `cd -` / `cd ~` path resolution |
| `markdown.rs` | Streaming ANSI Markdown formatter for AI responses |

## Policy & Safety Flow

1. **Direct Shell Execution (REPL)**:
   - Alias expansion → **Harriet** (`eval_tool("Bash")`) → built-in **`SafetyChecker`** → `confirm_stdin` if flagged → `execute_shell` → `redact_secrets` → `LensDb::record_command` → `LensDb::prune`.
2. **`/goal` Agent Loop**:
   - **Harriet** `prompt` check injects any policy context into the transcript.
   - Tool calls (`fs.apply_patch`, `run_command`) pass through **Harriet** (`Edit`/`Bash`) and **`SafetyChecker`** + interactive confirmation.
   - Before completing (`done`), **Harriet** `stop` check runs once to surface any verification requirements.
