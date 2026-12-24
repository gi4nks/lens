# Lens — Native Rust Inline Terminal & AI Assistant

**Lens** is a fast, native Rust inline terminal wrapper and AI coding assistant. Unlike full-screen TUI wrappers, Lens preserves your native terminal scrollback, clipboard, colors, tabs, and interactive programs (`vim`, `ssh`, `htop`) while adding:

- **Inline REPL with Syntax Highlighting & Autosuggestions** (`rustyline`): `/` commands in cyan, `?` AI queries in green, `!<id>` history reruns in yellow, and dim-gray ghost hints from history.
- **Unified OpenAI-Compatible AI Client**: Single streaming SSE client supporting **OpenRouter**, **oMLX**, **Ollama**, **OpenCode**, **OpenAI**, **Gemini (OpenAI endpoint)**, or any custom `http(s)://` endpoint via `/use`.
- **Budgeted `/goal` Agent Loop**: Autonomous tool execution (`fs.list_dir`, `fs.read_file`, `fs.read_many`, `fs.apply_patch`, `fs.grep`, `project.inspect`, `test.run`, `git.status`, `git.diff`, `git.log`, `ssh.list_hosts`, `ssh.inspect_host`, `run_command`) with stagnation detection, safety confirmation, and goal run history (`~/.lens/goals.json`).
- **Harriet Deterministic Policy Engine**: Integrates with the `harriet` CLI (`harriet eval --json`, `harriet doctor`) for deterministic safety gating and prompt/stop verification, shared across `lens`, `clive`, `rem`, and `biblio` (with built-in `SafetyChecker` fallback).
- **Smart Command & AI History (SQLite + FTS5)**: Automatic secret redaction (`sk-...`, `ghp_...`, `AKIA...`, `AIza...`, `Bearer ...`, `token=...`), `[#id · ms]` execution badges for both shell commands and `?` / `/gpt` / `/nl` AI queries, filtered `/history` (`--failed`, `--cwd`, `--since`), `/last`, `/rerun <id>` / `!<id>`, `/stats` with alias suggestions, and `history_max` pruning.
- **Background Tasks & Unix Daemon**: `/bg`, `/tasks`, `/output` for background jobs; `lens daemon` / `lens daemon --stop` and `lens ask --daemon [--goal]` over `~/.lens/lens-rust.sock`.
- **Optional Sapiens Personal Memory**: `/sapiens` (`url`, `scope`, `test`, `search`, `documents`, `remember`, `proposals`, `confirm`, `reject`, `facts`, `fact-set`, `fact-del`), plus automatic injection of verified canonical facts into REPL LLM prompts.
- **Optional Natural-Language Auto-Routing**: `/nl on|off` routes non-shell input automatically to AI while keeping shell commands instant.

---

## Installation

### Prerequisites
- Rust toolchain (`cargo` / `rustc`)
- Optional: `harriet` CLI in `$PATH` for shared deterministic policy enforcement
- Optional: local/self-hosted LLM (**oMLX**, **Ollama**, **OpenCode**) or cloud API key (**OpenAI**, **Anthropic**, **Gemini**)

### Build & Install
```bash
make test
make build
make install
```
`make install` compiles the release binary and installs `lens` into `~/.cargo/bin/lens`.

---

## CLI Usage

```bash
lens                              # Start interactive inline REPL
lens setup                        # Run interactive setup wizard (~/.lens/config.json)
lens version                      # Print version and active configuration summary
lens doctor                       # Run diagnostics (config, DB, LLM, Harriet, Sapiens, daemon)
lens ask "explain git rebase"     # Stream AI answer to stdout
lens ask --daemon "..."           # Query running lens daemon
lens ask --daemon --goal "..."    # Run budgeted goal via daemon
lens goal "check repo status"     # Run budgeted goal loop directly
lens goals [id]                   # List or inspect saved goal runs
lens daemon                       # Start Unix socket daemon (~/.lens/lens-rust.sock)
lens daemon --stop                # Stop running daemon
lens history [query]              # Search SQLite FTS5 command history
lens config                       # Print resolved configuration JSON
lens exec -- <command>            # Execute a shell command and record it
```

---

## Interactive REPL Commands

| Category | Command | Description |
|---|---|---|
| **AI & Agent** | `? <query>` / `cmd \| ? <q>` / `/gpt` | Ask AI or pipe command output directly to AI |
| | `/goal <objective>` | Run budgeted agent loop with workspace tools & policy gate |
| | `/goals [id]` | List saved goal runs or inspect one by ID |
| | `/fix` | Diagnose and suggest a fix for the last failed command |
| | `/nl [on \| off]` | Toggle smart natural-language routing for non-shell input |
| **Endpoints & Models** | `/use <preset\|url> [url\|key]` | Switch preset (`openrouter`, `omlx`, `ollama`, `opencode`, `openai`) or custom URL |
| | `/openrouter \| /omlx \| /ollama` | Quick switch shortcut with optional `[url] [key]` |
| | `/model [name]` / `/models` | Show, switch, or list models |
| | `/endpoint [url]` / `/apikey <p> <k>` | Set custom endpoint URL or save API key |
| **History & Tasks** | `/history [flags] [query]` | Search (`--failed`, `--cwd`, `--since 24h\|7d`, `clear confirm`) |
| | `/last [n] [--failed]` | Show last N commands (or last failed) |
| | `/rerun <id> [--dry-run]` / `!<id>` | Re-run a command from history by ID |
| | `/stats` | Show command stats, success rate, and alias suggestions |
| | `/bg <cmd>` / `/tasks` / `/output <id>` | Run and inspect background shell tasks |
| **Policy, Memory & Config** | `/harriet [on \| off \| doctor]` | Manage Harriet deterministic policy integration |
| | `/sapiens <subcmd>` | `url \| scope \| test \| search \| documents \| remember \| proposals \| confirm \| reject \| facts \| fact-set \| fact-del` |
| | `/alias [name <cmd> \| rm <name>]` | List, set, or remove shell aliases |
| | `/config` / `/settings` | Show all configurable options and `/config set <k> <v>` |
| | `/setup` | Run interactive setup wizard (`~/.lens/config.json`) |
| | `/export [file]` / `/copy [id]` / `/edit` | Export Q&A, copy to clipboard, or edit in `$EDITOR` |
| | `/help` / `/doctor` / `/version` / `/q` | Show help, diagnostics, version summary, or exit Lens |

---

## Documentation

Detailed documentation lives in [`docs/`](docs/README.md):
- [Documentation Index](docs/README.md)
- [User Manual](docs/USER_MANUAL.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Commands Reference](docs/COMMANDS.md)
- [Configuration & Integrations](docs/CONFIGURATION.md)

---

## 11. Implementation Status (Last Updated: 2026-12-24)

- **2026-12-20:** Populated `CONTEXT.md`, updated `.flow.toml` for Rust (`make lint && make test`, `make install`), and added numbered English ADRs in `docs/adr/` covering lens's core architecture.

- **2026-12-17:** Added SSE parsing unit tests in `src/ai.rs` (gap #5 from `docs/ARCHITECTURE-REVIEW.md`): edge-case coverage for `parse_openai_sse_data` including malformed/truncated JSON, empty/whitespace payloads, empty `choices`, `delta` without `content`, and null/empty/non-string `content` — all assert `None`/expected values with no panic; production logic unchanged.

- **2026-12-17:** Added `lens doctor --json`: structured JSON diagnostics report (keys `config`, `db`, `llm`, `harriet`, `sapiens`, `daemon`) for scripted health checks, keeping the human-readable text output unchanged by default; covered by unit tests for serialization and backward compatibility. Added `scripts/verify-docs.py --staged` doc-consistency hook that checks status sections mention `lens doctor --json`.

- **2026-12-17:** Added dispatch unit tests to `src/commands.rs` (gap #2 from `docs/ARCHITECTURE-REVIEW.md`): temp-home/temp-DB fixtures covering slash dispatch routing (`/help`, `/version`, `/config`, empty `/history`), graceful unknown/empty/whitespace command handling, and argument parsing (multi-space args, `/config set` validation, `/history` flags & `--since` durations).

- **2026-12-17:** Hardened the Unix daemon: `lens daemon --stop` now verifies the recorded PID is alive and belongs to a lens process before sending SIGTERM (PID-reuse safe), stale socket/PID files are cleaned up at startup, and new unit tests cover PID identity/liveness, stale-file cleanup, and Unix-socket RPC round-trips.

- **2026-12-17:** Added architecture review (`docs/ARCHITECTURE-REVIEW.md`), safety-chain audit (`docs/audit-safety-chain.md`), and dependency audit (`docs/audit-dependencies.md`).

- **2026-12-03:** Integrated Sapiens deterministic canonical facts (`/sapiens facts|fact-set|fact-del` + automatic REPL prompt injection; `35/35` unit tests passing).

- **2026-11-29:** Native Rust inline terminal (`v0.1.0`) active at repository root, replacing the legacy Node.js/Ink TUI (`27/27` unit tests passing, end-to-end verified across CLI, REPL, Harriet, Sapiens, and SQLite FTS5 history).
