# Commands Reference

## CLI Subcommands

| Command | Description |
|---|---|
| `lens` | Launch the interactive inline REPL |
| `lens ask <prompt...>` | Stream an AI response inline to stdout |
| `lens ask --daemon <prompt...>` | Send an AI query to the running Unix-socket daemon |
| `lens ask --daemon --goal <obj...>` | Request a budgeted `/goal` through the daemon (rejected: no interactive stdin for policy approval) |
| `lens ask --daemon --goal --non-interactive-policy <obj...>` | Run a budgeted `/goal` through the daemon under the opt-in strict non-interactive policy profile |
| `lens goal <objective...>` | Run a budgeted `/goal` loop in the current working directory |
| `lens goal --resume <id> [note...]` | Resume a saved `/goal` run with its persisted transcript |
| `lens goals [id]` | List recent goal runs (from `~/.lens/goals.json`) or inspect one by ID |
| `lens daemon` | Start the Unix-socket daemon (`~/.lens/lens-rust.sock`) |
| `lens daemon --stop` | Stop the running daemon via `~/.lens/lens-rust.pid` |
| `lens history [query] [-n <limit>]` | Search SQLite FTS5 command history |
| `lens config` | Print resolved configuration as JSON |
| `lens setup` | Run interactive setup wizard to create/update `~/.lens/config.json` |
| `lens version` | Print version and active configuration summary |
| `lens doctor` | Run unified diagnostics (config, DB, LLM, Harriet, Sapiens, daemon) |
| `lens exec -- <cmd...>` | Execute a single shell command and record it |

### Daemon Goal Policy

A daemon has no interactive stdin, so `DaemonRequest::Goal` (plain `lens ask --daemon --goal`) is rejected immediately with a structured error and an `[policy-audit] daemon-goal-rejected` record — it never reaches `confirm_stdin` on EOF. Opt in explicitly with `--non-interactive-policy`, which sends `DaemonRequest::GoalNonInteractive` and runs the goal under `ApprovalMode::NonInteractiveStrict`:

- Harriet (`eval_tool`) and the local `SafetyChecker` are **required**: every gated tool call must pass both; an unavailable Harriet binary or any block/SafetyChecker hit denies the call immediately.
- No stdin prompts are attempted (`y/N/a` confirmation is disabled); a denied tool call is reported to the model as a tool error, and the goal result is saved to `~/.lens/goals.json` as usual.

---

## REPL Slash Commands (`/`)

### AI & Agent
- `? <query>`, `cmd | ? <query>`, or `/gpt <query>`: Stream an AI answer (optionally piping command output directly to AI).
- `/goal <objective>` or `/goal --resume <id> [note]`: Run or resume a budgeted multi-step agent loop (`max 8 steps`).
- `/goals [id]`: List recent goal runs or inspect a specific run.
- `/fix`: Analyze the last failed command from `lens.db` and suggest a fix.
- `/nl [on | off]`: Toggle automatic natural-language routing (uses `$PATH`, shell built-ins, aliases, and operators to distinguish shell commands from natural language).

### Endpoints & Models (OpenAI-Compatible)
- `/use <preset|url> [url|key]` (alias `/provider`): Switch preset (`openrouter`, `omlx`, `ollama`, `opencode`, `openai`, `gemini`) or custom `http(s)://` endpoint.
- `/openrouter [key]`, `/omlx [url] [key]`, `/ollama [url]`, `/opencode [url] [key]`: Single-command endpoint shortcuts.
- `/model [name]`: Show or switch the active model.
- `/models`: List available models from the active provider.
- `/endpoint [url]`: Show or override the provider base URL.
- `/apikey <provider> <key>`: Save a provider API key in `~/.lens/config.json`.

### History & Background Tasks
- `/history [--failed] [--cwd] [--since <Nd|Nh|Nm>] [query]`: Search command history with optional filters; shows `#id`, status, duration (`ms`), command, and `cwd`.
- `/history clear confirm`: Wipe SQLite command history.
- `/last [n] [--failed]`: Show the last `N` commands (defaults to the last failed command).
- `/rerun <id> [--dry-run]`, `!<id>`, or `!!`: Re-run a stored command by ID or repeat the most recent entry (`!!`).
- `/stats`: Show total commands, success rate, top commands, and `/alias` suggestions.
- `/bg <cmd>`: Spawn a background shell task (subject to `SafetyChecker`).
- `/tasks`: List background tasks and exit states.
- `/output <id>`: Print captured stdout/stderr for background task `#id`.
- `/kill <id>`: Terminate a running background task `#id`.

### Policy, Memory & Session
- `/harriet [on | off | doctor]`: Show Harriet status/binary, toggle enforcement, or run `harriet doctor`.
- `/sapiens url <url>` / `scope <scope>` / `test`: Configure and check Sapiens connectivity.
- `/sapiens search <query>` / `documents <query>`: Search Sapiens memories or documents.
- `/sapiens remember <text>` / `proposals` / `confirm <id>` / `reject <id>`: Full Sapiens memory proposal workflow with confirmation.
- `/sapiens facts [keys...]` / `fact-set <key> <value...>` / `fact-del <key>`: Read, set, or delete deterministic canonical facts (`/v1/facts/canonical`). Verified canonical facts are also injected automatically into REPL LLM prompts when Sapiens is configured.
- `/alias [name <cmd> | rm <name>]`: Manage shell aliases.
- `/config` (or `/settings`): Display all configurable options and their commands.
- `/setup`: Run the interactive setup wizard (`~/.lens/config.json`).
- `/config set <shell|editor|history_max|show_cmd_id> <value>`: Update core settings inline.
- `/export [file]` / `/copy [id]` / `/edit`: Export Q&A to Markdown, copy last AI answer or history `#id` to clipboard, or compose in `shell_editor`.
- `/clear`: Clear the terminal screen and reset multi-turn AI session memory.
- `/help`, `/`, `/doctor`, or `/version`: Show help, run diagnostics, or print version summary.
- `/q`, `/quit`, `exit`, `quit`: Exit Lens and save readline history.

---

## `/goal` Built-in Tools

- `fs.list_dir` (`path?`)
- `fs.read_file` (`path`)
- `fs.read_many` (`paths`, up to 4 workspace files)
- `fs.apply_patch` (`path`, `search`, `replace` — exact single match, interactive confirmation + Harriet `Edit` check)
- `fs.write_file` (`path`, `content` — workspace-confined file creation/overwrite with confirmation + Harriet `Write` check)
- `fs.grep` (`pattern`)
- `project.inspect`
- `test.run` (auto-detects `Cargo.toml`, `package.json`, `go.mod` with confirmation)
- `git.status`, `git.diff`, `git.log`
- `ssh.list_hosts`, `ssh.inspect_host` (`uptime` | `uname` | `df`, `BatchMode=yes`, `StrictHostKeyChecking=yes`, `ClearAllForwardings=yes`, interactive confirmation)
- `run_command` (`command` — Harriet `Bash` check + `SafetyChecker` + interactive confirmation)
