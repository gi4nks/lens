# Configuration & Integrations

Lens stores its configuration and local state under `~/.lens/`:

- `~/.lens/config.json`: Main configuration (`LensConfig`).
- `~/.lens/lens.db`: SQLite + FTS5 command history database.
- `~/.lens/rust_history.txt`: Readline input history (secret-redacted).
- `~/.lens/goals.json`: Last 50 `/goal` run records.
- `~/.lens/lens-rust.sock` & `~/.lens/lens-rust.pid`: Daemon IPC socket and PID file.

## `config.json` Fields

| Field | Default | How to Configure |
|---|---|---|
| `provider` | `"ollama"` | `/provider <name>` or `/omlx`, `/ollama`, `/opencode` |
| `model` | `"llama3.2"` | `/model <name>` |
| `endpoint` | `null` (provider default) | `/endpoint <url>` |
| `defaultShell` | `"/bin/zsh"` | `/config set shell <path>` |
| `editor` | `"vim"` | `/config set editor <cmd>` |
| `historyMax` | `5000` | `/config set history_max <n>` |
| `apiKeys` | `{}` | `/apikey <provider> <key>` |
| `aliases` | `{}` | `/alias <name> <cmd>` |
| `nlAuto` | `false` | `/nl on` / `/nl off` |
| `harrietEnabled` | `true` | `/harriet on` / `/harriet off` |
| `showCmdId` | `true` | `/config set show_cmd_id <on|off>` |
| `sapiensUrl` | `null` | `/sapiens url <url>` |
| `sapiensScope` | `"personal"` | `/sapiens scope <scope>` |
| `sapiensToken` | `null` | `SAPIENS_TOKEN` env var or `sapiensToken` in `config.json` |

## Environment Variables

- **Provider API keys** (checked if not in `config.json`): `OMLX_API_KEY` / `GLB_OMLX_API_KEY`, `OPENCODE_API_KEY`, `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `GEMINI_API_KEY` / `GOOGLE_API_KEY`.
- **Custom endpoints**: `LENS_API_KEY` (or `/apikey custom <key>` stored in `config.json`). Provider-specific key env vars are intentionally ignored for custom endpoints.
- **Sapiens**: `SAPIENS_URL`, `SAPIENS_TOKEN`.

## Operational Guidance

- **One daemon per `HOME`:** `lens daemon` owns `~/.lens/lens-rust.sock`, `lens-rust.pid`, and `lens-rust.meta`, and exits non-zero if another live daemon is already bound. Prefer `lens daemon --stop` over external `SIGTERM`/`SIGKILL`: it verifies PID liveness, `/proc/<pid>/exe` identity, and socket metadata before signalling, then waits for listener shutdown before removing daemon files.
- **Daemon goals and approval:** interactive `DaemonRequest::Goal` is rejected because the daemon has no stdin for `[y/N]` confirmation. Only opt in to `lens ask --daemon --goal --non-interactive-policy` when an approval channel exists outside Lens: `ApprovalMode::NonInteractiveStrict` requires both Harriet (`harriet eval --json`) and `SafetyChecker` to be available and clean, and denies any blocked/unavailable policy check without prompting.
- **Workspace paths:** avoid symlinked workspaces until full TOCTOU/openat mitigation is complete. Canonical path checks and use-time re-verification block symlink escapes, but a symlink swapped between verification and open remains a documented limitation.
- **Custom endpoints:** set `LENS_API_KEY` (or `/apikey custom <key>`) when a raw `http(s)://` endpoint requires authentication; `OPENAI_API_KEY` and other provider-specific env vars are not consulted for `provider = "custom"`.
- **Legacy goal files:** existing `~/.lens/goals.json` files written before secret redaction may still contain unredacted values. New writes are sanitized by `sanitize_goal_record` (including all existing records), but inspecting or sharing an old file before the next write can expose legacy secrets.

## Custom Safety Rules (`~/.lens_safety.json`)

You can add custom regex rules alongside built-in `SafetyChecker` patterns:

```json
[
  {
    "pattern": "kubectl\\s+delete",
    "reason": "Cluster deletion requires confirmation"
  }
]
```

## Harriet Integration

Lens uses the `harriet` CLI (`harriet eval --json` and `harriet doctor`) when `harrietEnabled` is `true` and `harriet` is available in `$PATH` (or `~/.local/bin/harriet`). This lets `lens`, `clive`, `rem`, and `biblio` share one deterministic policy engine and rule set.
