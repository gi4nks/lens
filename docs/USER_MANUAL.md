# Lens User Manual

**Lens** is a native Rust inline terminal wrapper with an integrated AI assistant. It preserves your native terminal behavior (`scrollback`, colors, `vim`, `ssh`, `htop`, `Ctrl+C`) while adding smart command history, streaming AI, `/goal` automation, deterministic policy enforcement with Harriet, and personal memory with Sapiens.

---

## 1. First Launch & Configuration

For a guided first-time setup (provider, endpoint, API key, model, shell, editor, Harriet, `/nl`, command IDs, and Sapiens), run:
```bash
lens setup
```
(also available inside the REPL as `/setup`). It creates or updates `~/.lens/config.json`, letting you press **Enter** to keep any `[default]` value.

Start Lens by running:
```bash
lens
```

At startup, Lens prints a compact status banner with version, active provider/model, and Harriet state:
```text
lens v1.0.0  omlx/qwen3.5:9b-mlx  harriet:on  | ? ask · /goal · /config · /help
```

To inspect **all** configurable options and the commands to change them:
```text
/config
```
(or `/settings`).

### Configuring AI Endpoint and Model
Lens uses a single unified **OpenAI-compatible** client for all local and cloud backends:
- **OpenRouter**:
  ```text
  /use openrouter sk-or-...
  ```
- **oMLX (self-hosted)**:
  ```text
  /use omlx http://localhost:8001/v1 <api_key>
  ```
- **Ollama (local)**:
  ```text
  /use ollama
  ```
- **Any OpenAI-compatible URL**:
  ```text
  /use https://api.openai.com/v1 sk-...
  ```
- **Selecting a model**:
  ```text
  /models
  /model qwen3.5:9b-mlx
  ```

### Inline Core Settings
```text
/config set shell /bin/zsh
/config set editor nvim
/config set history_max 5000
/config set show_cmd_id on
```

---

## 2. Shell Commands, Aliases & Smart History

Every command typed at the prompt is executed directly in your configured shell (`zsh` by default).

### Quick Aliases
```text
/alias gs git status
/alias
/alias rm gs
```

### Command IDs, Search & Re-run (`!<id>` / `/rerun`)
After every command (including `?` and `/gpt` AI queries), Lens records the execution in `~/.lens/lens.db` (automatically redacting secrets such as tokens, API keys, and passwords) and prints a compact `[#42 · 12ms]` badge.

- **Search history**:
  ```text
  /history                  # last 20 entries
  /history cargo            # FTS5 full-text search
  /history --failed         # failed commands only
  /history --cwd            # current working directory only
  /history --since 24h      # last 24 hours (supports m, h, d)
  ```
- **Recent commands**:
  ```text
  /last                     # last failed command
  /last 10                  # last 10 entries
  /last 5 --failed          # last 5 failed entries
  ```
- **Re-run by ID or last command**:
  ```text
  !!                        # immediately re-run the most recent command
  !42                       # immediately re-run command or AI query #42
  /rerun 42 --dry-run       # preview what would run without executing
  ```
- **Statistics & alias suggestions**:
  ```text
  /stats
  ```
- **Clear history**:
  ```text
  /history clear confirm
  ```

---

## 3. AI Assistant (`?`, `/gpt`, `/fix`, `/nl`)

- **Quick question** (with current-directory context and streaming ANSI Markdown):
  ```text
  ? what is inside this directory?
  /gpt explain the difference between git merge and git rebase
  ```
  `?` and `/gpt` queries keep the last 5 exchanges in session memory for natural follow-up questions (reset with `/clear`), and are recorded both in `lens.db` (re-runnable via `!!` / `!<id>`) and in the session log exportable with `/export [file.md]`.

- **Diagnose last failure**:
  ```text
  /fix
  ```

- **Automatic natural-language routing (`/nl`)**:
  ```text
  /nl on
  ```
  When enabled, the prompt displays `[nl]`: any input that is not a command in `$PATH`, a shell built-in, or an alias (e.g., `find files larger than 10MB`) is automatically routed to AI. Disable with `/nl off`.

---

## 4. Autonomous `/goal` Agent

For multi-step objectives in the current workspace (max 8 steps, stagnation detection, and interactive confirmation before edits or shell commands):
```text
/goal check git status, run tests, and summarize any issues
```

- Runs are persisted in `~/.lens/goals.json`.
- Inspect past runs with `/goals` or `/goals <id>` (or `lens goals [id]` from the CLI).

---

## 5. Background Tasks (`/bg`, `/tasks`, `/output`)

Run long-lived commands without blocking the prompt:
```text
/bg cargo build --release
/tasks
/output 1
```

---

## 6. Safety & Policy (Harriet)

Lens integrates with the deterministic `harriet` CLI (if available in `$PATH`) alongside its built-in `SafetyChecker` (`~/.lens_safety.json`):
```text
/harriet            # show status and binary path
/harriet on         # enable Harriet policy gate
/harriet off        # disable Harriet policy gate
/harriet doctor     # verify Harriet configuration and active rules
```
Destructive commands (such as `rm -rf /` or `git push --force`) are intercepted before execution and require explicit `[y/N]` confirmation.

---

## 7. Personal Memory (Sapiens)

If you run a Sapiens service:
```text
/sapiens url http://localhost:8787
/sapiens scope personal
/sapiens test
/sapiens search lens architecture
/sapiens documents roadmap
/sapiens remember "Prefer fast unit tests in Rust"
/sapiens proposals
/sapiens confirm <id>
/sapiens reject <id>
/sapiens facts
/sapiens fact-set identity.residence_city Zurigo
/sapiens fact-del identity.residence_city
```
*(Set `SAPIENS_TOKEN` in your environment or `sapiensToken` in `~/.lens/config.json` if Bearer authentication is enabled.)*

---

## 8. CLI & Daemon Mode

Lens can also be used outside the interactive REPL:
```bash
lens ask "summarize git log"
lens goal "check repository status"
lens goals
lens history cargo
lens exec -- cargo test

# Daemon mode (Unix socket ~/.lens/lens-rust.sock)
lens daemon &
lens ask --daemon "explain this error"
lens ask --daemon --goal "check git status"
lens daemon --stop
```
