# Lens (Rust edition) — Architecture Dependency Report

## Scope & Method

Scope: all **23 `src/*.rs` modules** (9,083 LOC, `wc -l src/*.rs`), covering the
single Rust crate declared in `src/lib.rs` (21 feature modules plus `lib.rs`
and `main.rs`).

Method: static inventory of directed inter-module edges from `crate::` imports
and inline-path calls (e.g. `crate::action::parse_action`, `super::...` resolved
to their owning module) across every file in `src/`. Re-exports and `#[cfg(test)]`
imports are excluded from production edge counts; each ordered pair
`A -> B` is counted once. The inventory yields **67 directed inter-module
edges**. Layer names and responsibilities follow [`CONTEXT.md`](../CONTEXT.md)
and [`docs/ARCHITECTURE.md`](ARCHITECTURE.md); the module-level LOC and risk
context follow [`docs/ARCHITECTURE-REVIEW.md`](ARCHITECTURE-REVIEW.md).

### Layer Classification

| Layer | Modules | Role (grounded in `CONTEXT.md` / `docs/ARCHITECTURE.md`) |
|---|---|---|
| Entry / Dispatch | `main.rs`, `lib.rs` | `clap` CLI entrypoint and tokio bootstrap; `lib.rs` declares all 21 feature modules with no logic edges |
| Interactive / Presentation | `repl.rs`, `commands.rs`, `helper.rs`, `ui.rs`, `theme.rs`, `colorize.rs`, `markdown.rs`, `action.rs` | Inline REPL loop, slash-command dispatch, `rustyline` completer/hinter/highlighter, prompt/help/config rendering, themes, ANSI markdown rendering, and `<action>` tag parsing |
| Input Routing | `fastpath.rs` | Deterministic pre-LLM `?` fast-path matcher for imperative shell commands and `flow loop` resumption |
| AI & Memory | `ai.rs`, `sapiens.rs` | Unified OpenAI-compatible SSE streaming client / model discovery; optional Sapiens HTTP memory client and canonical-facts prompt injection |
| Execution & Safety | `safety.rs`, `harriet.rs`, `tools.rs`, `shell.rs`, `tasks.rs` | Regex `SafetyChecker` + secret redaction, external Harriet policy bridge, workspace-confined typed tools, subprocess shell execution, background task manager |
| State & Configuration | `config.rs`, `db.rs`, `goal.rs`, `setup.rs` | `~/.lens/config.json` loader/saver, SQLite + FTS5 history, budgeted goal loop and `goals.json` persistence, interactive setup wizard |
| IPC | `daemon.rs` | Unix-socket daemon (`~/.lens/lens-rust.sock`) handling `Ping`, `Ask`, and `Goal` RPCs |

## Module Dependency Map

### Complete Adjacency List

Each line lists the modules imported or called directly by the source module,
with the out-degree in parentheses. All 67 edges are listed exactly once.

- `main.rs -> commands, config, daemon, db, goal, repl, safety, setup, shell, tools, ui (11)`
- `repl.rs -> action, ai, commands, config, db, fastpath, goal, harriet, helper, markdown, safety, sapiens, shell, tasks, theme, tools, ui (17)`
- `commands.rs -> ai, config, daemon, db, goal, harriet, repl, safety, sapiens, setup, shell, tasks, theme, ui (14)`
- `daemon.rs -> ai, config, goal, safety, tools (5)`
- `goal.rs -> ai, config, harriet, safety, tools (5)`
- `helper.rs -> safety, theme, tools (3)`
- `setup.rs -> ai, config (2)`
- `ui.rs -> config, theme (2)`
- `shell.rs -> colorize, theme (2)`
- `tools.rs -> harriet, safety (2)`
- `ai.rs -> config (1)`
- `sapiens.rs -> config (1)`
- `colorize.rs -> theme (1)`
- `markdown.rs -> theme (1)`
- `action.rs, config.rs, db.rs, fastpath.rs, harriet.rs, safety.rs, tasks.rs, theme.rs -> (none)`
- `lib.rs -> declares all 21 feature modules, no logic edges`

Total: 67 directed inter-module edges across 23 `src/*.rs` modules.

### Dependency Diagram

The layered `flowchart TD` below reproduces all 67 directed edges. Subgraphs follow
the layer classification above; shaded `leaf` nodes have out-degree 0 (they contain
no `crate::` imports or inline-path calls to other modules). Thick arrows (`==>`)
mark the sole bidirectional back-edge between `repl.rs` and `commands.rs`.
`lib.rs` is omitted from the edge set because it only declares the 21 feature modules.

```mermaid
flowchart TD
    subgraph Entry["Entry / Dispatch"]
        main["main.rs"]
        lib["lib.rs (declarations only)"]
    end

    subgraph Interactive["Interactive / Presentation"]
        repl["repl.rs"]
        commands["commands.rs"]
        helper["helper.rs"]
        ui["ui.rs"]
        theme["theme.rs"]
        colorize["colorize.rs"]
        markdown["markdown.rs"]
        action["action.rs"]
    end

    subgraph Routing["Input Routing"]
        fastpath["fastpath.rs"]
    end

    subgraph AIMemory["AI & Memory"]
        ai["ai.rs"]
        sapiens["sapiens.rs"]
    end

    subgraph Execution["Execution & Safety"]
        safety["safety.rs"]
        harriet["harriet.rs"]
        tools["tools.rs"]
        shell["shell.rs"]
        tasks["tasks.rs"]
    end

    subgraph State["State & Configuration"]
        config["config.rs"]
        db["db.rs"]
        goal["goal.rs"]
        setup["setup.rs"]
    end

    subgraph IPC["IPC"]
        daemon["daemon.rs"]
    end

    %% Entry / Dispatch (11)
    main --> commands & config & daemon & db & goal & repl & safety & setup & shell & tools & ui

    %% Interactive / Presentation (36, including the 2 cycle edges)
    repl --> action & ai & config & db & fastpath & goal & harriet & helper
    repl --> markdown & safety & sapiens & shell & tasks & theme & tools & ui
    repl ==>|"handle_slash"| commands
    commands --> ai & config & daemon & db & goal & harriet & safety & sapiens
    commands --> setup & shell & tasks & theme & ui
    commands ==>|"handle_gpt / run_ai_stream"| repl
    helper --> safety & theme & tools
    ui --> config & theme
    shell --> colorize & theme
    colorize --> theme
    markdown --> theme

    %% AI & Memory (2)
    ai --> config
    sapiens --> config

    %% Execution & Safety (2)
    tools --> harriet & safety

    %% IPC (5)
    daemon --> ai & config & goal & safety & tools

    %% State & Configuration (9)
    goal --> ai & config & harriet & safety & tools
    setup --> ai & config

    classDef leaf fill:#eef4fb,stroke:#5b8dc7,stroke-width:1px
    class action,config,db,fastpath,harriet,safety,tasks,theme leaf
```

ASCII layer summary (downward arrows denote allowed cross-layer imports; the
`^` marks the single upward back-edge):

```
[Entry / Dispatch]   main.rs  (lib.rs: declarations only)
        |  v
[Interactive]        repl.rs <======> commands.rs  (sole cycle: ^ back-edge)
                     helper.rs, ui.rs, colorize.rs, markdown.rs, action.rs [leaf]
        |  v
[Input Routing]      fastpath.rs [leaf]
        |  v
[AI & Memory]        ai.rs, sapiens.rs
        |  v
[Execution / Safety] tools.rs, shell.rs, tasks.rs [leaf], safety.rs [leaf], harriet.rs [leaf]
        |  v
[State / Config]     goal.rs, setup.rs, config.rs [leaf], db.rs [leaf]
        |  v
[IPC]                daemon.rs  (serves Ask / Goal via ai.rs, goal.rs, tools.rs)
```

### Circular Dependencies

There is exactly **one cycle** among the 67 edges: `repl.rs <-> commands.rs`.
Removing either direction leaves the remaining **66 edges acyclic (a DAG)**; no
other pair has a reverse edge, and no longer cycle exists across layers.

- `repl.rs -> commands.rs`: declared at `src/repl.rs:2`
  (`use crate::commands::handle_slash;`) and called at:
  - `src/repl.rs:667` — `!!` reruns the most recent history entry via `handle_slash("/rerun <id>", ...)`
  - `src/repl.rs:697` — `!<id>` history rerun via `handle_slash("/rerun <id>", ...)`
  - `src/repl.rs:718` — every `/` slash line dispatched via `handle_slash(line, ...)`
- `commands.rs -> repl.rs`: declared at `src/commands.rs:9`
  (`use crate::repl::{handle_gpt, run_ai_stream};`) and called at:
  - `src/commands.rs:584` — `/gpt` invokes `handle_gpt(...)`
  - `src/commands.rs:1003` — `/fix` invokes `run_ai_stream(...)` for AI repair analysis
  - `src/commands.rs:1109` — `/rerun` of a `? ` or `/gpt ` history entry invokes `handle_gpt(...)`

The back-edge is confined to the interactive/presentation layer: `repl.rs` owns
the input loop and delegates slash parsing, while `commands.rs` re-enters `repl.rs`
only for AI streaming helpers. Breaking it would require moving `handle_gpt` and
`run_ai_stream` into `ai.rs` (or a dedicated `chat.rs`) so both modules depend
downward on a shared AI layer.

### Call-Site Evidence

Representative call sites grounding the core, execution, and IPC edges (line numbers
verified against the current `src/` tree):

| Range | Imports / definition | Call sites and role |
|---|---|---|
| `src/daemon.rs:1-5` | `ai::stream_chat`, `config::{lens_home_dir, load_config_from, LensConfig}`, `goal::{run_goal_async, save_goal_record}`, `safety::SafetyChecker`, `tools::build_cwd_context` | `handle_client` reloads config per request with `load_config_from(&home)` (`:45`), builds cwd context (`:61`), streams `Ask` via `stream_chat` (`:63`), and executes `Goal` via `run_goal_async` + `save_goal_record` (`:81-82`); `send_request` (`:161`) is consumed by `commands.rs:5`. IPC is a sink of core/execution modules, never imported by them. |
| `src/goal.rs:1-5` | `ai::stream_chat`, `config::{lens_home_dir, LensConfig}`, `harriet::{eval_turn, HarrietDecision}`, `safety::{redact_secrets, SafetyChecker}`, `tools::execute_tool` | `redact_secrets` on goal records (`:51-52`), `lens_home_dir` persistence (`:120`, `:131`), `eval_turn("prompt", ...)` and `eval_turn("stop", ...)` policy checks (`:182`, `:265`), `stream_chat` model turns (`:232`), `execute_tool` dispatch (`:332`). |
| `src/tools.rs:1-2` | `harriet::{eval_tool, HarrietDecision}`, `safety::{confirm_stdin, SafetyChecker}` | `eval_tool` for `Edit`/`Write`/`Bash` (`:463`, `:532`, `:695`), `confirm_stdin` for patch/test/ssh/safety prompts (`:494`, `:538`, `:580`, `:650`, `:703`, `:710`), `SafetyChecker::check` in the `Bash` branch (`:703`). |
| `src/ai.rs:1` | `config::{resolve_api_key, resolve_endpoint, LensConfig}` | `stream_chat` resolves endpoint/key before posting to `/chat/completions`; `list_models` resolves them before `GET /models`. Pure downward edge onto the config leaf. |
| `src/shell.rs:1-2` | `colorize::{colorize_ls_output_with_theme, is_plain_ls_command}`, `theme::Theme` | `Theme::default()` in `execute_shell_with_env` (`:64`), `is_plain_ls_command` (`:75`) and `colorize_ls_output_with_theme` (`:89`) inside `execute_shell_with_env_and_theme`. |
| `src/config.rs:117-144` | leaf module (no `crate::` imports) | Defines `lens_home_dir`, `load_config_from`, `save_config_to`; adjacent helpers `default_endpoint` (`:146`), `is_known_preset` (`:158`), `apply_endpoint_target` (`:165`), `resolve_endpoint` (`:207`), `resolve_api_key` (`:217`) are consumed by `ai.rs`, `ui.rs`, `daemon.rs`, `goal.rs`, `setup.rs`, `commands.rs`, `repl.rs`, `sapiens.rs`. |
| `src/db.rs:40-71` | leaf module (no `crate::` imports) | `LensDb::open` creates the WAL-mode `history` table, `history_fts` FTS5 virtual table, and insert/delete triggers; consumed by `repl.rs`, `commands.rs`, `main.rs`. |
| `src/safety.rs:67-156` | leaf module (no `crate::` imports) | `SafetyChecker::load_default` / `load` / `check` (`:67-145`) over 9 built-in plus custom regex rules, and `confirm_stdin` (`:147-156`); `redact_secrets` (`:225`) is used by `commands.rs`, `goal.rs`, `repl.rs`. |
| `src/harriet.rs:169-225` | leaf module (no `crate::` imports) | `eval_tool`, `eval_turn`, `run_doctor` shell out to the external `harriet` CLI with cwd passed via `Command::current_dir`; consumed by `tools.rs`, `goal.rs`, `repl.rs`, `commands.rs`. |

## Coupling Analysis

### Fan-In and Fan-Out

Fan-in counts incoming production edges (the `X / Y` form gives total fan-in /
internal fan-in excluding `main.rs`); fan-out counts outgoing production edges.

| Module | Fan-in (total / internal) | Fan-out | Role |
|---|---|---|---|
| `config.rs` | 9 / 8 | 0 (leaf) | Shared configuration loader and endpoint/key resolution |
| `safety.rs` | 7 / 6 | 0 (leaf) | Regex safety rules, stdin confirmation, secret redaction |
| `theme.rs` | 7 / 7 | 0 (leaf) | Palette definitions consumed by all rendering paths |
| `ai.rs` | 6 / 5 | 1 | Unified SSE streaming and model discovery |
| `tools.rs` | 5 / 4 | 2 | Workspace-confined typed tool dispatcher |
| `harriet.rs` | 4 / 4 | 0 (leaf) | External Harriet policy bridge |
| `goal.rs` | 4 / 3 | 5 | Budgeted goal loop and `goals.json` persistence |
| `db.rs` | 3 / 2 | 0 (leaf) | SQLite + FTS5 history store |
| `shell.rs` | 3 / 2 | 2 | Subprocess shell execution and `ls` colorization |
| `ui.rs` | 3 / 2 | 2 | Prompt, banner, help, config, and theme rendering |
| `commands.rs` | 2 / 2 | 14 | Slash-command dispatch and doctor report |
| `repl.rs` | 2 / 1 | 17 | Inline REPL loop and AI streaming helpers |
| `daemon.rs` | 2 / 1 | 5 | Unix-socket IPC (`Ping`, `Ask`, `Goal`) |
| `sapiens.rs` | 2 / 2 | 1 | Optional Sapiens HTTP memory client |
| `tasks.rs` | 2 / 2 | 0 (leaf) | Background shell task manager |
| `setup.rs` | 2 / 1 | 2 | Interactive first-run setup wizard |
| `colorize.rs`, `markdown.rs` | 1 / 1 each | 1 each | Leaf presentation helpers (both depend on `theme`) |
| `action.rs`, `fastpath.rs` | 1 / 1 each | 0 (leaf) | Action tag parsing / deterministic `?` fast-path |
| `main.rs`, `lib.rs` | 0 | 11 / 0 | CLI entrypoint / module declarations |

Exact fan-in totals: `config` 9 (8 internal), `safety` 7 (6), `theme` 7,
`ai` 6 (5), `tools` 5 (4), `harriet` 4, `goal` 4 (3), `db`/`shell`/`ui` 3 (2 each),
`commands`/`repl`/`daemon`/`sapiens`/`tasks`/`setup` 2.
Exact top fan-out totals: `repl` 17, `commands` 14, `main` 11, `daemon` 5, `goal` 5.

`config.rs`, `safety.rs`, and `theme.rs` are the three foundational leaves:
zero outgoing edges with 7–9 incoming edges each. `repl.rs` and `commands.rs`
combine the highest fan-out with mutual fan-in, making the interactive layer
the structural center of gravity.

### Coupling Hotspots

LOC ranking (from `wc -l src/*.rs`, 9,083 LOC across 23 modules):

| Module | LOC | Share | Fan-out |
|---|---|---|---|
| `commands.rs` | 1,455 | 16.0% | 14 |
| `repl.rs` | 1,130 | 12.4% | 17 |
| `tools.rs` | 816 | 9.0% | 2 |
| `ui.rs` | 472 | 5.2% | 2 |
| `daemon.rs` | 415 | 4.6% | 5 |
| `helper.rs` | 404 | 4.4% | 3 |
| `goal.rs` | 400 | 4.4% | 5 |

The top three modules (`commands.rs`, `repl.rs`, `tools.rs`) account for
**3,401 / 9,083 = 37.4%** of all source lines and 33 of the 67 directed edges.
`commands.rs` and `repl.rs` are simultaneously large and mutually coupled, so
changes to slash-command state or AI streaming tend to ripple across both.

Concrete hotspots:

- **12-mutable-argument state vector:** `handle_slash` at `src/commands.rs:293-306`
  takes 12 parameters (`line`, `cwd`, `db`, `cfg`, `home`, `rt`, `safety`, `tasks`,
  `session_log`, `ai_turns`, `env_vars`, `last_ai_answer`) and returns a
  `SlashOutcome`; its caller constructs the same mutable bundle at
  `src/repl.rs:490-505`. Every new REPL-level capability requires widening both
  signatures and every call site — the practical cost of the
  `repl.rs <-> commands.rs` cycle.
- **Duplicated action holdback, prompt, and tool catalogs:** the action-holdback
  heuristics and prompt prefixes are restated at `src/repl.rs:88-99`, the goal
  executor's tool catalog and JSON action contract live separately at
  `src/goal.rs:200-223`, and the runtime tool dispatch table is owned by
  `src/tools.rs:215-233`. Adding or renaming a tool requires synchronizing
  these copies; drift produces prompts advertising tools the dispatcher cannot
  execute.

### Duplicated Cross-Cutting Paths

Policy and shell-confirmation chains (SafetyChecker → Harriet → stdin
confirmation → captured/executed shell) are repeated across eight call sites
instead of funneling through one gate:

- `src/repl.rs:279-320` — direct shell command path
- `src/repl.rs:388-403` — `/fix` repair path
- `src/repl.rs:537-559` — AI action execution path
- `src/repl.rs:784-809` — fast-path / rerun handling
- `src/commands.rs:646-657` — slash-command shell execution
- `src/commands.rs:1084-1129` — `/rerun` and `/fix` command replay
- `src/tools.rs:695-719` — `run_command` tool branch
- `src/main.rs:242-253` — `lens exec` one-shot path

Three independent `Command::new(shell)` construction paths also bypass the
central `src/shell.rs` execution helper (which owns `Theme` resolution and
`ls` colorization):

- `src/tasks.rs:55-63` — background task spawning
- `src/tools.rs:586-588` — `test.run` tool
- `src/tools.rs:717-719` — `run_command` tool

Each path must independently reproduce cwd pinning, output bounding, secret
redaction, and exit-status handling; divergence between them is the primary
risk for future policy and layering regressions. Consolidating the
confirmation chains behind one policy gate and routing all shell spawns through
`src/shell.rs` would remove the cross-cutting duplication without altering the
module layering.

## Layering Violations

Each entry maps the observed dependency or bypass to the one-way entry → REPL →
commands → feature-module flow and to the six domain invariants in
[`CONTEXT.md`](../CONTEXT.md). Line numbers refer to the current `src/` tree;
all cited symbols and call sites were verified against source.

### L1 — Bidirectional REPL/commands cycle breaks the entry flow

`CONTEXT.md` declares a downward flow `main.rs → repl.rs → commands.rs →
feature modules`, but the sole cycle among the 67 edges is
`repl.rs <-> commands.rs`: `src/repl.rs:2` imports `handle_slash` and calls it at
`src/repl.rs:667`, `:697`, `:718`, while `src/commands.rs:9` imports
`{handle_gpt, run_ai_stream}` and calls them at `src/commands.rs:584`, `:1003`,
`:1109`. The interactive owner delegates slash dispatch downward and then
re-enters itself through the command layer for AI streaming. Its concrete cost is
the 12-mutable-argument `handle_slash` state vector duplicated at
`src/commands.rs:293-306` and `src/repl.rs:490-505`; moving `handle_gpt` /
`run_ai_stream` into `ai.rs` (or a dedicated `chat.rs`) would restore a DAG.

### L2 — Policy-gate bypasses (invariant 2)

Invariant 2 requires Harriet (`eval_tool`) **and** `SafetyChecker` before
`run_command`/shell execution, with `confirm_stdin` on any block. Eight
cross-cutting paths do not assemble both gates:

- `src/main.rs:242-253` — `lens exec` calls `execute_shell` directly with no
  Harriet evaluation, no `SafetyChecker::check`, and no y/n confirmation.
- `src/commands.rs:646-657` (`/bg`) and `src/repl.rs:388-402`
  (`spawn_bg_action`) — `SafetyChecker` + `confirm_stdin` only, no `eval_tool`.
- `src/commands.rs:1084-1095` (`/rerun`) — `SafetyChecker` + `confirm_stdin`
  only, no `eval_tool`.
- `src/tools.rs:463-468` (`Edit`) and `src/tools.rs:532-537` (`Write`) —
  `eval_tool` + `confirm_stdin` only, no `SafetyChecker::check`.
- `src/tools.rs:580` (`test.run`) and `src/tools.rs:650`
  (`ssh.inspect_host`) — `confirm_stdin` alone, bypassing both the Harriet
  bridge and `SafetyChecker`.
- `src/harriet.rs:105-135` — `is_trivial_readonly_command` substitutes a
  syntactic argv allowlist (`ls`, `cat`, `git status`, `git diff`, …) for the
  external policy bridge. Consistent with invariant 4's fail-open rule, it is
  nonetheless a second policy authority whose allowlist can drift from Harriet.

Only `src/tools.rs:695-715` (`run_command`) and the REPL direct shell path
(`src/repl.rs:279-320`) run the full chain. The policy gate therefore depends on
which entry point a command arrives through rather than being enforced at the
execution boundary.

### L3 — Redaction invariant gaps (invariant 3)

Invariant 3 requires `redact_secrets` before any SQLite history write or print.
Redaction is applied opportunistically by individual producers instead of at the
storage/presentation boundary:

- `src/main.rs:247` — `lens exec` passes the raw `line` to `db.record_command`
  without `redact_secrets`, unlike the REPL (`src/repl.rs:322`, `:811`, `:879`)
  and `/rerun` (`src/commands.rs:1130`).
- `src/commands.rs:741` — `/export` writes `session_log.join(...)` verbatim to
  Markdown with no redaction pass, so values present in the in-memory session
  log are exported unmasked.
- `src/goal.rs:50-52` — `save_goal_record` redacts only `summary` and
  `transcript`; `objective` and other `GoalRecord` fields are serialized as-is
  into `goals.json`.
- `src/tools.rs:340-343` — tool output (`ToolOutput`) is returned raw and
  concatenated into the goal transcript at `src/goal.rs:340-342` without
  redaction; `src/markdown.rs` and `src/ui.rs` render ANSI markdown/help with no
  redaction filter of their own. `src/action.rs` and `src/fastpath.rs` likewise
  emit command strings that rely on downstream callers to redact before
  persistence.

A single redaction gate in `db::LensDb::record_command` and in the output
renderers would make invariant 3 structural rather than a per-call-site rule.

### L4 — Sanctioned execution and confinement boundary bypass (invariant 1)

`CONTEXT.md` names `tools::{normalize_tool_name, resolve_within_workspace,
execute_tool}` as the only sanctioned tool paths and
`shell::{execute_shell, capture_shell_with_env, resolve_cd}` as the only
sanctioned shell paths, with invariant 1 forbidding paths outside the cwd:

- `src/tools.rs:525-531` — the `Write` branch uses an ad-hoc
  `path.contains("..") || Path::new(path).is_absolute()` check plus
  `cwd.join(path)` instead of the shared `resolve_within_workspace` helper at
  `src/tools.rs:20` (used by `fs.list_dir`, `fs.read_file`, `fs.grep`, and
  `fs.apply_patch`), so symlink/canonical-path confinement is not guaranteed to
  match.
- `src/tasks.rs:55-63` — background task spawning builds `Command::new(shell)`
  directly, outside both `src/shell.rs` and `tools::execute_tool`, reproducing
  cwd pinning, output capture, and termination independently.
- `src/tools.rs:586-588` (`test.run`) and `src/tools.rs:717-719`
  (`run_command`) spawn `Command` directly and call `run_with_timeout` instead
  of routing through `src/shell.rs`, duplicating output bounding and
  exit-status handling.
- `src/main.rs:246` calls `execute_shell` directly, bypassing the
  `Theme`/`ls` colorization path in `src/shell.rs:64-89`.

### L5 — Presentation and interaction inside execution and domain layers

The layer classification assigns ANSI rendering, prompts, and banners to the
Interactive/Presentation layer, but execution/domain modules own UI concerns:

- `src/shell.rs:1-2`, `:75-103` — imports `colorize` and `theme` and performs
  `ls` colorization inside `execute_shell_with_env_and_theme`, mixing presentation
  policy into the execution helper.
- `src/tools.rs:488-499` — `fs.apply_patch` prints patch previews and drives
  `confirm_stdin` from inside the tool dispatcher (repeated across six tool
  branches), coupling domain tool execution to stdin interaction.
- `src/goal.rs:155-179`, `:319-339` — despite being classified under State &
  Configuration, the goal loop prints styled `↻ Resuming Goal:` / `🎯 Goal:`
  banners, per-step `thought` lines, and dimmed six-line output previews.
- `src/helper.rs:1-3` — the rustyline Completer/Hinter imports `SafetyChecker`
  from the execution/safety layer to gate completions, while `src/theme.rs`,
  `src/colorize.rs`, and `src/markdown.rs` form a presentation leaf cluster
  consumed by both `ui.rs` and the execution-layer `shell.rs`.

### L6 — Duplicated slash, tool, and prompt catalogs across layers

No single source of truth defines the callable surface, so presentation,
completion, dispatch, and prompts must be synchronized by hand:

- **Tool catalog:** `src/goal.rs:200-223` hard-codes the 15-tool JSON action
  contract in the goal-executor system prompt; `src/tools.rs:215-233`
  (`normalize_tool_name`) and `src/tools.rs:300-740` (`execute_tool`) own the
  runtime aliases and dispatch. `src/action.rs:12-26` defines a separate
  four-variant `<action>` enum and `src/fastpath.rs:61-150` another
  deterministic command-extraction surface.
- **Slash catalog:** `src/helper.rs:16-57` (`SLASH_COMMANDS`) and
  `src/helper.rs:204-313` (subcommand candidates) duplicate the match arms in
  `src/commands.rs:309-1234` and the help rows in `src/ui.rs:112-277`.
- **Prompt catalog:** `src/main.rs:151-156` (`ask`), `src/repl.rs:177-198`
  (`build_ask_system_prompt`), and `src/daemon.rs:58-62` (daemon `Ask`) define
  three separate grounding prompts; only the REPL version injects
  `format_canonical_facts_prompt` (`src/sapiens.rs:219-245`) and the structured
  `<action>` tag contract.

### L7 — Daemon duplication and unbounded goal concurrency

The IPC module bypasses the REPL/commands path and reimplements its setup:

- `src/daemon.rs:38-97` — `handle_client` calls `load_config_from(&home)` for
  **every request line** (`:43-48`) even though `run_daemon` already holds
  `cfg` and clones it per connection (`:149`). Its `Ask` system prompt
  (`:58-62`) omits both Sapiens canonical-facts injection
  (`src/sapiens.rs:219`) and the `<action>` tag contract present in
  `src/repl.rs:177-198`, diverging from invariant 6's grounding expectations.
- `src/daemon.rs:146-153` — every accepted connection gets an unbounded
  `tokio::spawn` with no concurrency limit or serialization of `Goal` RPCs.
  Each `Goal` handler runs `run_goal_async` (`:81`) then `save_goal_record`
  (`:82`), whose read-modify-write of `goals.json` at `src/goal.rs:45-72`
  (load → retain → insert → truncate → temp write → rename) has no lock; the
  atomic rename prevents torn files but not lost updates from concurrent goals.

### L8 — Sync/async and runtime boundary leakage

Async setup is scattered across `main`, `setup`, `goal`, and `sapiens` instead
of being owned by the entry layer, forcing `Runtime` handles into pure helpers:

- `src/main.rs:120` (`ask`), `:163` (`goal`), `:207` (`daemon`), and `:228`
  (`doctor`) each construct a fresh `tokio::runtime::Runtime`; `src/setup.rs:116`
  creates another inside the interactive setup wizard for
  `rt.block_on(list_models(&cfg))` (`:117`).
- `src/sapiens.rs:219-245` — `format_canonical_facts_prompt` is a synchronous
  prompt-formatting API that takes `&tokio::runtime::Runtime` and calls
  `rt.block_on(send_sapiens_json(...))` at `:224`, called from `src/repl.rs:215`.
- `src/goal.rs:112-170` — `run_goal` and `resume_goal` wrap the async goal loop
  in `rt.block_on` and then call synchronous `save_goal_record` (`:120`, `:169`),
  while `src/daemon.rs:81` must call `run_goal_async` directly to avoid
  nested-runtime `block_on` panics.

The runtime boundary is therefore implicit: presentation and domain helpers
carry a `Runtime` parameter, and async entry points cannot reuse the sync
wrappers without duplicating the loop.
