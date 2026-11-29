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
- **Sapiens**: `SAPIENS_URL`, `SAPIENS_TOKEN`.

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
