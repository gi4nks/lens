# 👓 Lens Shell

**Lens Shell** is an AI-powered terminal assistant. It acts as an intelligent TUI wrapper that helps you write, explain, and execute commands safely using either local LLMs (via **Ollama**) or cloud models (via **Google Gemini**, **OpenAI**, or **Anthropic**).

Inspired by the speed of modern CLIs and the utility of AI assistants, Lens provides a premium TUI (Terminal User Interface) built with **React and Ink** for your daily tasks.

---

## ✨ Features

- **🚀 Hybrid Workflow**: Type `ls` to run it instantly, or type "find large files" to get an AI suggestion. Lens auto-detects whether your input is a shell command or a natural language request.
- **📺 Real-Time Streaming**: Watch your commands execute line-by-line in a beautiful, scrollable viewport.
- **🎨 Command-Aware Output Rendering**: Output is styled per-command — `ls` listings get file-type colors, `git status` highlights staged/modified/deleted files, `git log` renders commit hashes and metadata in distinct colors, `git diff`/`git show` colorizes added/removed lines and chunk headers.
- **🌈 File Type Colors**: Filenames are colored by type across the entire UI (ls output, tab hints, ghost suggestions): source code in yellow, config files in green, images/audio/video in magenta, archives in red, directories in cyan, and more.
- **👻 Ghost Suggestions**: Predictive text suggests your next likely command in gray (accept with `→`).
- **⚡ Background Tasks**: Run long-lived processes (dev servers, watchers, builds) in the background with `/bg`. A footer badge shows how many tasks are running. Browse, tail output, and kill tasks from a dedicated TUI.
- **🛡️ Safety First**: Destructive commands (like `rm -rf`) are automatically flagged for confirmation.
- **🧠 Smart Context**: Lens automatically detects your project type (Node, Git, etc.) and injects that context into AI queries.
- **🏠 Privacy-First**: Default integration with **Ollama** means your data stays on your machine.
- **🗄️ Persistent History**: Commands, output, exit codes, cwd, and timestamps are stored in a local SQLite database. Session state (including command history) is persisted across restarts — your tabs and their histories are restored automatically.

---

## 🚀 Installation

### Prerequisites
- [Node.js](https://nodejs.org/) 20 or later.
- (Optional) [Ollama](https://ollama.com/) running locally.

### Build from source
```bash
git clone https://github.com/gi4nks/lens.git
cd lens
npm install
npm run build
npm install -g .
```
*(Alternatively, you can just run `make install` which automates the build and install process)*

---

## 📖 Usage

La roadmap per rendere Lens il terminale quotidiano, con fasi, criteri di
completamento e prossimo passo, è in
[`docs/roadmap-personal-terminal.md`](docs/roadmap-personal-terminal.md).

### Interactive Mode (TUI)
Just run `lens` to enter the full-screen interface.
- **Type anything**: Lens decides if it's a command or a natural language request.
- **Tab**: Cycle through autocomplete suggestions (files, directories, command history, or `/` commands); path prefixes and spaces in filenames are preserved.
- **Up/Down**: Navigate command history; move between lines in a multiline command.
- **Left/Right**: Move the input cursor; Right at the end accepts a ghost suggestion.
- **Alt+Left/Right (or Ctrl+Left/Right, Alt+B/F)**: Move the cursor backward/forward by word.
- **Ctrl+A / Ctrl+E**: Move to the start/end of input. **Backspace/Delete** edit before/under the cursor.
- **Ctrl+W / Alt+Backspace**: Delete the word or path segment before the cursor; **Alt+D** deletes the next word.
- **Ctrl+U / Ctrl+K**: Kill text from the cursor to the start/end of the current line.
- **Paste**: Multiline text is inserted into the prompt and can be reviewed before submission.
- **Shift+Up/Down or PageUp/PageDown**: Scroll through output (↑N/↓N indicators show how many items are above/below).
- **Ctrl+R**: Open fuzzy history search.
- **Ctrl+T**: Open a new shell tab in the current directory (**Alt+1..9** or **Alt+[ / ]** switch tabs, **Alt+W** closes the current tab).
- **Ctrl+Shift+C**: Copy recent shell output to the system clipboard.
- **Ctrl+C**: Cancel an active `/goal`; otherwise send SIGINT to the shell process. Foreground `ssh` sessions receive terminal input directly, including Ctrl+C, and return to Lens when SSH exits.
- **[F] key**: Execute the AI-suggested fix when a command fails.

### Slash Commands

| Command | Description |
|---|---|
| `/settings` (or `/config ui`) | Open the interactive 5-tab Settings TUI (`1:AI`, `2:Terminal`, `3:Plugins`, `4:Prompts`, `5:Tools`) |
| `/gpt <prompt>` | Ask the configured model; uses the 14-tool Agent Runtime (`fs.*`, `git.*`, `project.inspect`, `test.*`, `ssh.*`) |
| `/goal <description>` | Run a multi-step Harriet goal (`/goal --resume <id> <response>` to resume an escalated goal) |
| `/goals [executionId]` | Show recent goal runs and their lifecycle status, predicates, and policy traces |
| `/fix` | AI analysis and policy-gated repair of the last failed command |
| `/output [query]` | Browse command history stored in the SQLite DB (↑↓ to navigate, Shift+↑↓ to scroll output, Enter to paste command) |
| `/history [query]` | Search persisted command history semantically (or open the interactive history TUI) |
| `/history clear` | Explain which Lens history will be removed |
| `/history clear confirm` | Clear Lens command/output, AI, error-memory, and session history |
| `/bg <cmd>` | Run a command in the background (supports alias expansion and `--cwd /path` override) |
| `/tasks` | Open the background tasks & recent goals TUI — browse, tail output, kill tasks |
| `lens agent-runs [id]` | Inspect saved conversational agent runs and tool summaries from the CLI |
| `/alias` | Open the alias manager TUI (add, edit, delete aliases interactively) |
| `/alias add\|list\|remove` | Manage aliases from the command line |
| `/model [name]` / `/models` | Switch AI model inline or list available models from the active provider |
| `/provider [name]` | Switch AI provider (`Ollama`, `OMLX`, `OpenCode`, `Gemini`, `Anthropic`, `OpenAI`) or open `/settings` |
| `/ollama <url>` / `/omlx <url>` / `/opencode <url>` | Set the endpoint URL for Ollama, oMLX, or OpenCode |
| `/apikey <provider> <key>` | Save an API key for a provider |
| `/theme [name]` | Switch theme (`dark`, `sunset`, `ocean`, `forest`, `mono`) or open `/settings` |
| `/plugin list\|enable\|disable\|load\|unload` | Manage built-in and custom plugins |
| `/tab new [cwd]`, `/tab switch <n>`, `/tab close` | Manage shell tabs; tab controls remain available while a command is running |
| `/export [filename]` | Export active session history to Markdown |
| `/config [show\|set\|ui]` | View/set configuration or open the interactive `/settings` screen |
| `/clear` | Clear the output history |
| `/quit` or `/q` | Exit Lens (cancels active goals and kills background tasks first) |

### Answers based on local files

Natural-language questions such as “cosa contiene `ROADMAP.md`?” can use a
typed local tool catalog: `fs.read_file`, `fs.read_many`, `fs.list_files`,
`fs.search_text`, and `project.inspect`. Project inspection reads fixed root
manifests and returns safe metadata, technology hints, and script names; it
never exposes script bodies or executes project configuration. Results include
workspace-relative paths and line references.
The model receives only these registered tools; it cannot use a generated shell
command as a substitute for reading. The tools reject paths outside the active
workspace, escaping symlinks, binary/oversized files, credentials and generated
folders. Calls run sequentially with per-tool time/output limits, a shared
output cap, cancellation, and an Ollama prompt reserve for schemas and results.
For authenticated Ollama endpoints, Lens forwards the Ollama key saved in its
configuration to model listing and inference.
Commands typed as shell commands still go directly through Lens's normal shell
path. `/goal`, Harriet policy, and daemon runs now reuse this read-only catalog
where appropriate. Harriet can verify a read result as a goal fact; `lens ask
<question>` uses the same agent loop and the client's current working directory.
Goal-run tool events remain in existing goal records. In the TUI, file edits are
limited to `fs.apply_patch`: Lens displays the exact diff, waits for `y`/`n`, then
rechecks the file hash before writing. Use `/goal` for general shell commands;
the conversational agent does not run arbitrary shell commands.

The catalog contract and implementation progress are tracked in the
[Agent Runtime Roadmap](docs/agent-runtime-roadmap.md) and
[SPEC-108](docs/specs/SPEC-108-agent-runtime-typed-tools.md). Natural-language
chat can propose a unified diff through `fs.apply_patch`; Lens displays the
exact diff and waits for `y` or `n`, then verifies the file hash again before
writing. This approved patch tool is currently available in the interactive TUI
only. `/goal`, Harriet, and daemon requests retain read-only file tools plus
their existing policy-checked command workflow. In the TUI, the agent can also
offer `test.run` for `npm test`, `cargo test`, or `go test ./...` when the
workspace has the corresponding test manifest/script; Lens shows the exact
runner and working directory and requires a separate `y`/`n` approval. Runner
output is bounded and recognized credential values are redacted before it is
returned to the model. Use `/goal` for general shell commands. The conversational
agent cannot choose arbitrary shell commands; it may offer only the listed
`test.run` commands, each behind a separate approval. `test.discover` reports
supported test commands but never executes them. `git.log` and `git.show` add
bounded, read-only history inspection; Git patches are redacted.

Lens can also list explicit SSH aliases from `~/.ssh/config` with
`ssh.list_hosts`. In the interactive TUI, `/gpt` may offer `ssh.inspect_host`
for three fixed checks: connectivity, system information, and disk usage. Lens
shows the resolved target and exact remote command and requires approval each
time. It uses strict known-host checking, batch authentication, and disables
forwarding; it does not read private keys, accept arbitrary remote commands,
transfer files, or expose this remote tool to daemon requests without an
interactive approval path.
If a provider completes tool calls without returning final prose, Lens reports a
concise summary derived from successful tool results and any tool errors.

Workspace tool selection is optional. A project may add
`.lens/agent-tools.json` to allowlist tools already built into Lens:

```json
{
  "manifestVersion": 1,
  "tools": [
    { "id": "fs.read_file", "version": 1, "enabled": true },
    { "id": "fs.read_many", "version": 1, "enabled": true },
    { "id": "fs.list_files", "version": 1, "enabled": true },
    { "id": "fs.search_text", "version": 1, "enabled": true },
    { "id": "project.inspect", "version": 1, "enabled": true },
    { "id": "test.discover", "version": 1, "enabled": true },
    { "id": "git.status", "version": 1, "enabled": true },
    { "id": "git.diff", "version": 1, "enabled": true },
    { "id": "git.log", "version": 1, "enabled": true },
    { "id": "git.show", "version": 1, "enabled": true }
  ]
}
```

The manifest is limited to 16 KiB and is validated against the registered IDs
and versions for each run. It only enables or disables existing tools; it does
not load project or plugin code. Git tools inspect the current workspace using
fixed read-only arguments. Output is limited and credential values are
redacted. Workspace writes and test
execution still need their separate interactive approval.

### 💡 Quick Tips
- **Natural Language**: Type `show me the last 5 git commits` and Lens will translate it into `git log -n 5`.
- **Safety**: Try `rm -rf .` and notice how Lens asks for confirmation before executing dangerous commands.
- **AI Fix**: If a command fails, Lens automatically suggests a corrected command. Press `[F]` to run it.
- **Context**: Lens knows you are in a Node.js project if it sees a `package.json`, tailoring its suggestions accordingly.
- **Output Browser**: Use `/output` to browse commands from this session and past sessions, with recent output (up to 4,000 characters) and exit codes. The interactive session view keeps the latest 500 output lines; longer command output is also written to `~/.lens/spill/` and the file path is shown in the session.
- **Background Tasks**: Run `make dev` or `npm run watch` in the background with `/bg make dev`. Check the footer for the `⚡ N running` badge, then use `/tasks` to tail output or kill a process.
- **Goal Runs**: Use `/goals` or `lens goals [executionId]` to inspect persisted goal status and progress. Resume a paused TUI run with `/goal --resume <id> <response>` or a daemon run with `lens ask --resume <id> <response>`; `--turns 1..20` sets extra model/tool turns (default 5). A daemon restart marks queued/running runs failed and does not rerun their commands.

Goal records live in `~/.lens/goals/` with user-only file permissions. They store
the goal text, working directory, owner/PID, progress, terminal reason, exit
code, last tool, and satisfied predicates. Escalated runs also save a resumable
checkpoint with current facts (including the latest command output), goal
definition, remaining budgets, recovery state, and recent repair context.
Checkpoints use the same user-only files. Lens does not save the complete
event/trace history. When the daemon starts, a new TUI goal begins, or goal
records are listed, Lens marks a queued or running record failed only after its
owning PID has exited; it never reruns an interrupted run.

Daemon `lens ask` runs are also recorded in `~/.lens/agent-runs/`. These private
records contain run status and tool call/result summaries, but omit raw file
contents and streaming answer text. Use `lens agent-runs [id]` to inspect them;
an interrupted run is marked failed after daemon restart and is never replayed.
If a client disconnects while the daemon remains running, resume that ask with
`lens ask --resume-agent <id> 'Continue with the current result.'`. The daemon
holds up to ten bounded checkpoints in memory, reusing completed tool results
without running those tools again. Checkpoints contain model context, including
tool data, only in daemon memory; they are discarded on completion or daemon
shutdown and cannot be resumed after a restart.

For example, inspect an escalation with `lens goals <id>`, then answer it with
`lens ask --resume <id> 'Proceed with the verified change.'`. In the TUI, use
`/goals` to find the run ID and `/goal --resume <id> <response>` to continue it.
- **Alias + Background**: Define an alias with `/alias add dev "make dev --cwd ~/myproject"`, then launch it in background with `/bg dev`.

---

## ⚙️ Configuration

### History and privacy

Lens stores command/AI history in `~/.lens_history.jsonl`, command output and
error memories in `~/.lens/history.db`, and session recovery data in
`~/.lens/session.json`. Newly created `.lens` directories use `0700` permissions;
new history files use `0600`. Lens leaves permissions on existing files and
directories unchanged. New writes redact credential values in recognized
assignments, named options, auth headers, credential URLs, and PEM private keys.
Starting a command with a leading space omits it from Lens history, following
the zsh convention. This does not alter the shell's own history file.

Older records are not rewritten automatically. To remove Lens history, enter
`/history clear`, then confirm with `/history clear confirm`. This deletes
Lens command/output, AI, error-memory, and session history; goal lifecycle
records under `~/.lens/goals/` are separate.

### Interactive Settings (`/settings`)

Run `/settings` (or `/config ui`, or `/provider` / `/theme` with no arguments) to open the full-screen two-column Settings interface:

- **Navigation & Shortcuts**:
  - **`Tab`** or **`1`–`5`**: Switch between the 5 settings tabs (`1:AI`, `2:Terminal`, `3:Plugins`, `4:Prompts`, `5:Tools`).
  - **`↑` / `↓`**: Select a setting within the current tab (scrolling past the end jumps to the next tab).
  - **`←` / `→` or `Space`**: Cycle options or toggle booleans/plugins/tools ON/OFF.
  - **`Enter`**: Edit text/numeric values inline (or toggle options).
  - **`t`**: Test live connection to the selected AI provider, measure latency, and fetch available server models.
  - **`s` (or `Ctrl+S`)**: Save and apply all changes immediately.
  - **`r`**: Revert unsaved changes.
  - **`Esc` or `q`**: Close Settings and return to the shell.

- **The 5 Settings Tabs**:
  1. **`1:AI`**: Configure Provider (`Ollama`, `OMLX`, `OpenCode`, `Gemini`, `Anthropic`, `OpenAI`), Model tag, Endpoint URL presets, and API Key, with a live AI Connection Summary (resolved URL, auth status, token budget, latency, and server model list).
  2. **`2:Terminal`**: Switch UI Theme with live color swatches and terminal preview, toggle secondary Shell Prompt and Multi-line input, and configure default Shell (`zsh`/`bash`/`fish`), external `$EDITOR`, History Max, and Scrollback.
  3. **`3:Plugins`**: Inspect and toggle the 5 built-in shell plugins (`alias`, `safety`, `memory`, `project-analyzer`, `proactive-suggestions`) and view their hook points (`onCommand`, `onOutput`, `onSystemPrompt`, `onSuggest`).
  4. **`4:Prompts`**: Inspect and hot-edit all 5 AI system prompts (`Assistant (/gpt)`, `Translator (NL)`, `Goal & /fix`, `Daemon (ask)`, and `Custom Rules`). Press **`Enter`** for inline editing, **`e`** to edit in `$EDITOR` (`vim`, `nvim`, `code --wait`, etc.), **`[ / ]`** to scroll long prompts, or **`d`** to restore the factory default. Customizations are persisted in `~/.lens/prompts.json` and take effect immediately without recompiling Lens.
  5. **`5:Tools`**: Inspect all **14 Agent Runtime Tools** (`fs.read_file`, `fs.read_many`, `fs.list_files`, `fs.search_text`, `fs.apply_patch`, `git.status`, `git.diff`, `git.log`, `git.show`, `project.inspect`, `test.discover`, `test.run`, `ssh.list_hosts`, `ssh.inspect_host`), including their effect (`read-only`, `workspace-write`, `external`), approval policy (`Automatic` vs `ASK (y/n)`), timeout, and output byte cap. Toggling tools and pressing **`s`** updates `.lens/agent-tools.json` for the current workspace (and removes the file cleanly when all tools are enabled).

### Ollama on the Mac mini

Lens uses `http://127.0.0.1:8000` for Ollama. When Lens runs on another Mac,
forward the Mac mini's Ollama port to local port 8000 over SSH. For example,
with the SSH host alias `parmenide`, keep this tunnel running while using Lens:

```sh
ssh -N -o ExitOnForwardFailure=yes \
  -L 127.0.0.1:8000:127.0.0.1:8000 parmenide
```

If local port 8000 is occupied, forward to 18000 instead:

```sh
ssh -N -o ExitOnForwardFailure=yes \
  -L 127.0.0.1:18000:127.0.0.1:8000 parmenide
```

Then set `/ollama http://127.0.0.1:18000` in Lens. `/ollama <url>` changes the endpoint, `/models`
lists the server's installed tags, `/model <tag>` selects one, and
`/provider Ollama` selects the provider. Lens also supports an oMLX provider
through its OpenAI-compatible API, but the current service observed on Parmenide
port 8000 is Ollama 0.40.15, not oMLX (rechecked via `/api/version` and `/api/tags`
on 2026-11-12; the listed models use the MLX runner). In the live check, the `parmenide`
hostname returned HTTP 403 while the numeric Tailscale address worked, so use a
reachable endpoint or the SSH tunnel above and select Ollama for that service.
Actual oMLX-server compatibility remains to be certified separately. Saved
legacy Parmenide oMLX ports are normalized to port 8000.

For `qwen3.5:9b-mlx`, Lens sets an 8,192-token context, an initial 7,000-token
input budget, and at most 1,064 output tokens. For `gemma4:12b-mlx`, it sets
12,288 context tokens, 10,500 input tokens, and at most 1,660 output tokens.
Input estimates are deliberately conservative and approximate (about one token
per two characters, plus a formatting margin). Lens compacts only the request
copy: it keeps system instructions and the latest request intact, summarizes
older turns extractively (prioritizing decision, constraint, and open-point
sentences), and retains recent turns while space permits. The visible Lens
history remains unchanged. If the instructions and current request alone exceed
the budget, Lens asks for a shorter or split request.

Natural-language command translation and short rewrite/extraction requests set
Ollama `think: false`; complex `/gpt` requests leave reasoning at the model's
default. Lens sets the model's context and output limits, serializes Ollama
requests within the process, and leaves `keep_alive` unset so the server's
configured idle unload applies.

## Harness policy for AI-proposed commands

`/goal` and `/fix` validate each proposed `run_command` with both Lens safety
rules and the Harriet tool-policy DSL before execution. Harriet starts with its
built-in rules, loads global rules from `~/.harriet/rules.yaml`, then overlays
project rules from `<goal cwd>/.harriet.yaml` (preferred) or `rules.yaml`.
Prefix the global file with `# extends: defaults` to add rules to or override
the built-in set. Lens keeps its interactive confirmation flow for commands
entered directly in the shell.

This bridge enforces `gate_deny` and `gate_rewrite` actions. Prompt nudges and
ledger-only actions are not applied to Lens goal commands.

### Themes

| Theme | Description |
|---|---|
| `dark` | Dark Classic (default) |
| `sunset` | Warm gradient tones |
| `ocean` | Deep blue palette |
| `forest` | Green-tinted |
| `mono` | Monochrome |

Switch themes at any time with `/theme <name>`.

---

*Built with ❤️ for the terminal community.*

## Optional Sapiens shared memory

Sapiens is disabled by default. `/settings` → `6:Sapiens` selects `off`, `manual` or `assisted` and controls consent to send retrieved content to the configured AI provider. Save applies the changes. Supply `SAPIENS_TOKEN` through your launch environment; never enter the token as a Lens command.

```text
/sapiens url http://YOUR-SAPIENS-HOST:8787
/sapiens scope personal
/sapiens mode manual
/sapiens test
/sapiens search project decisions
/sapiens documents deployment guide
/sapiens remember Use pnpm for this project
/sapiens proposals
/sapiens confirm <proposal-uuid>
/sapiens reject <proposal-uuid>
/sapiens consent on
/sapiens mode assisted
/sapiens mode off
```

Manual commands display retrieved data locally. Model tools require provider consent and an explicit mention of Sapiens in manual mode; assisted mode retrieves bounded reference context before AI turns. Restrictive `.lens/agent-tools.json` manifests must explicitly enable `sapiens.search` / `sapiens.documents` version 1. Memory creation and confirmation/rejection each require a separate exact TUI approval; the model and daemon have no memory write tools. No shell history is uploaded. Retrieved manual output follows normal Lens session persistence. Start with a dedicated read-only token, adding write/approve grants only for explicit memory operations.

See [SPEC-111](docs/specs/SPEC-111-optional-sapiens.md) for boundaries, verification and rollout limitations.

## 11. Implementation Status (Last Updated: 2026-11-29)

- Added the native Rust inline terminal edition in `lens/rust/` (`cargo test` and `cargo build --release` verified): `rustyline` prompt, inherited-TTY shell execution, `rusqlite` FTS5 history, native SSE multi-provider AI streaming, `SafetyChecker`, workspace tools + budgeted `/goal`, Unix-socket `lens daemon`, and `/sapiens` REST client.
- Baseline stabilized at `v2.0.0`: 57/57 test suites (330/330 tests), `tsc --noEmit`, `eslint` (0 errors, 0 warnings), and `npm run build` (`Runtime startup verified: Lens 2.0.0`).
