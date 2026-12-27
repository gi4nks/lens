# Safety & Policy Chain Audit — Execution Path Coverage

Date: 2026-12-26

Scope and method: static source audit of the native Rust crate (`src/`) tracing
every entry point that can spawn a shell command, run a workspace tool, or
persist/print command-derived text. Entry points were located by following
`Command::new`, `execute_shell*`, `capture_shell_with_env`, `TaskManager::spawn`,
`execute_tool`, `run_goal_async`, and `handle_client` through REPL dispatch,
slash-command dispatch, CLI subcommands, the goal loop, and the daemon. Every
row cites exact `path:line`. A "Yes*" under `harriet::eval_tool` means the call
is conditional on `cfg.harriet_enabled` and remains fail-open (see Findings).
"No (caller)" marks a low-level primitive with no gates of its own: its safety
depends entirely on the callers listed above it. Confirmation means an
interactive `confirm_stdin` / `confirm_choice_raw` `[y/N]` gate; `redact_secrets`
is checked specifically at the persistence/output boundary.

### Reconciliation Status (2026-12-27)

The coverage matrix, findings, and `path:line` citations below are preserved as
the **2026-12-26 baseline snapshot**. Subsequent P0/P1/P2 remediation closed the
policy, redaction, confinement, and daemon gaps; the current tree also adds a new
module, **`src/policy.rs`**, which centralizes the mandatory execution gate.
Violation and recommendation IDs (`L2`, `L3`, `L4`, `L7`, `R2`–`R7`) follow
[`docs/ARCHITECTURE-DEPENDENCY-REPORT.md`](ARCHITECTURE-DEPENDENCY-REPORT.md).

| ID | Disposition | Current `path:line` evidence |
|---|---|---|
| L2 / R2 | **Closed** — `policy::enforce_policy` is the single mandatory Harriet → `SafetyChecker` → confirmation gate (`HarrietDecision::Unavailable` fails closed; interactive fallback requires local safety + mandatory confirmation, `ApprovalMode::NonInteractiveStrict` denies). Wired into `lens exec`, REPL/action paths, `/bg`, `/fix`, `/rerun`, `/allow add`, all tool write/exec branches, and goal turns; `is_trivial_readonly_command` removed. Interactive block prompts are redacted and `a`/`always` is honoured only when unflagged. | `src/policy.rs:17-23,48-55,58-133,136-177`; `src/harriet.rs:48-53,79-160,202-264`; `src/main.rs:266-281`; `src/repl.rs:275-313,416,567,807`; `src/commands.rs:51-61,676,793,1025,1131`; `src/tools.rs:436-469,728-738,785-813`; `src/safety.rs:150-215` |
| L3 / R4 | **Closed** — `db::LensDb::record_command` redacts command and cwd at the storage boundary; `redact_tool_output` is the single `ToolOutput` choke point; `sanitize_goal_record` redacts every persisted `GoalRecord` string field (including `objective` and `cwd`); `DaemonResponse::redacted` masks every response field; `/fix` redacts captured stderr and `policy::audit_log` redacts audit lines. `session_log` entries are redacted on insertion (`src/repl.rs:243`) before `/export`; inherited local stdout and in-memory `TaskManager` output remain unfiltered by design. | `src/db.rs:1,74-92`; `src/tools.rs:97-102,1023`; `src/goal.rs:61-68,205-212,333-340`; `src/daemon.rs:70-78,412`; `src/commands.rs:1037`; `src/policy.rs:51-55`; `src/repl.rs:243` |
| L4 / R3 | **Closed (with documented TOCTOU limit)** — canonical `resolve_within_workspace` plus use-time `checked_within_workspace` re-verification now covers `fs.write_file`, `fs.apply_patch`, and context helpers; `run_with_timeout_split` / `kill_process_group` bound and terminate process groups. The broader consolidation of every `Command::new` into `src/shell.rs` belongs to deferred structural R5. | `src/tools.rs:27-35,80-84,162-180,207-236,516-518,613-646,691-742,767-813,267-310` |
| L7 / R7 | **Closed** — shared `Arc<ConfigCache>` and bounded `Semaphore(MAX_CONCURRENT_CONNECTIONS)` replace per-request full config reloads; `resolve_daemon_cwd` confines client cwd; interactive `DaemonRequest::Goal` is rejected with a structured error and opt-in `GoalNonInteractive` enforces `ApprovalMode::NonInteractiveStrict`; `DaemonResponse::redacted` applies to every reply; `GoalsLock` serializes `goals.json`; `goal_grounding`, bounded `bound_transcript`, and fail-closed `eval_turn_with_binary("stop")` on every `done` harden goal execution. | `src/daemon.rs:36-54,98-147,222-275,281-419,539-540`; `src/main.rs:130-136`; `src/goal.rs:37-39,73-119,237-254,327-345,869-873,924-947`; `src/policy.rs:58-133` |
| R1 / R5 / R6 | **Intentionally deferred (structural refactors)** — breaking the `repl.rs <-> commands.rs` cycle and the 12-argument `handle_slash` state vector (R1), splitting `commands.rs`/`tools.rs`/`repl.rs` into cohesive submodules and extracting presentation from execution/domain layers (R5), and introducing one tool descriptor registry, one slash-command table, and one shared grounding prompt builder (R6) were left out of scope; remediation stayed surgical within existing module boundaries. | `src/repl.rs:2,690-741,837`; `src/commands.rs:9,323-336`; `src/goal.rs:835-853`; `src/helper.rs:16-57`; `src/ui.rs:112-277` |

Invariant 4 of the baseline below now applies specifically to the *transport*
layer: `harriet.rs` returns `HarrietDecision::Unavailable` (fail closed) on
missing binary, spawn failure, nonzero exit, or unparseable JSON, and
`enforce_policy` converts that into mandatory interactive confirmation (or
denial in strict mode) rather than a silent `Pass`.

## Invariant Baseline

Restated from `CONTEXT.md` § Domain Invariants (1–6):

1. Tools and file/git inspection are workspace-confined: paths outside the
   current working directory are never exposed to AI or tools.
2. `run_command` and shell execution are policy-gated: Harriet
   (`eval_tool`) and `SafetyChecker` must both run first, with
   `confirm_stdin` y/n confirmation on any block.
3. Secrets must be redacted (`redact_secrets`) before anything is written to
   the SQLite history store or printed back to the user.
4. The Harriet bridge is fail-open: if the `harriet` CLI is missing or its
   output is unparseable, execution proceeds (local `SafetyChecker` still
   applies).
5. All command history lives in SQLite with FTS5 search; entries are
   recorded post-execution with duration/exit code and pruned by
   `history_max`.
6. AI answers must be grounded: system prompts forbid inventing file or
   personal facts not present in observed context; deeper inspection is
   deferred to the budgeted `/goal` loop.

## Execution Path Coverage Matrix

| Entry point (`path:line`) | Execution / primitive | `SafetyChecker::check` | `harriet::eval_tool` | Interactive confirm | `redact_secrets` before persistence/output |
|---|---|---|---|---|---|
| REPL assistant `Cmd` action `src/repl.rs:267-337` (`run_cmd_action`, from `?`, `/gpt`, `/nl`, fast path via `maybe_run_cmd_action` `src/repl.rs:455-487`) | `execute_shell_with_env_and_theme` `src/repl.rs:320` | Yes — `src/repl.rs:290` (sets `flagged`) | Yes* — `eval_tool("Bash", cmd)` `src/repl.rs:280` | Yes — `confirm_stdin` `src/repl.rs:283,293`; `[y/N/a]` `confirm_choice_raw` `src/repl.rs:302` (auto-approved exact match skips prompt when `!flagged`, `src/repl.rs:299-301`) | Yes — `redact_secrets(cmd)` `src/repl.rs:322` before `db.record_command` `src/repl.rs:323`; stdout inherited unredacted |
| REPL AI pipe `cmd \| ?` `src/repl.rs:535-585` | `capture_shell_with_env` `src/repl.rs:559`, then `handle_gpt` `src/repl.rs:561`, `maybe_run_cmd_action` `src/repl.rs:572` | Yes — `src/repl.rs:547` (after `expand_alias` `src/repl.rs:536`) | Yes* — `eval_tool("Bash", expanded)` `src/repl.rs:538` | Yes — `confirm_stdin` `src/repl.rs:540,553`; downstream `Cmd` action re-gated at `src/repl.rs:267-337` | No for captured output passed into AI prompt `src/repl.rs:567,161-166`; `handle_gpt` redacts its own `?` query `src/repl.rs:242-244` |
| REPL direct shell line `src/repl.rs:783-826` | `execute_shell_with_env_and_theme` `src/repl.rs:809` | Yes — `src/repl.rs:794` (after `expand_alias` `src/repl.rs:783`) | Yes* — `eval_tool("Bash", expanded)` `src/repl.rs:785` | Yes — `confirm_stdin` `src/repl.rs:787,800` | Yes — `redact_secrets(expanded)` `src/repl.rs:811` before `db.record_command` `src/repl.rs:812`; stdout inherited unredacted |
| REPL background action `src/repl.rs:379-407` (`spawn_bg_action`, for `Flow`/`FlowAnalyze`/`FlowLoop` via `src/repl.rs:411-449,620-631`) | `TaskManager::spawn` `src/repl.rs:403` | Yes — `src/repl.rs:388` | No | Yes — `confirm_stdin` `src/repl.rs:394` (flagged) and `src/repl.rs:399` (always) | No — raw `command` printed `src/repl.rs:404` and kept in `TaskManager` memory; no history persistence |
| REPL `Goal` action `src/repl.rs:346-358` (`run_goal_action`) | delegates to `goal::run_goal` `src/repl.rs:357` | Delegated to `execute_tool` (`run_command`) | Delegated to `execute_tool` + `eval_turn` | Yes — `confirm_stdin(goal_action_prompt())` `src/repl.rs:353` | Delegated to `save_goal_record` `src/goal.rs:51-52` |
| REPL AI query history `src/repl.rs:201-252` (`handle_gpt`) | no shell exec; `run_ai_stream` `src/repl.rs:225` | N/A | N/A (`eval_turn` not called here) | Only for resulting `Action` (`src/repl.rs:455-487`) | Yes — `redact_secrets("? " + query)` `src/repl.rs:242` before `db.record_command` `src/repl.rs:244` |
| REPL readline history `src/repl.rs:873-883` | no shell exec | N/A | N/A | N/A | Yes — `redact_secrets(line)` `src/repl.rs:879` before `rl.add_history_entry` `src/repl.rs:880` and `h.push_history` `src/repl.rs:882` |
| Slash `/bg` `src/commands.rs:640-661` | `tasks.spawn` `src/commands.rs:657` | Yes — `src/commands.rs:646` | No | Yes — `confirm_stdin` `src/commands.rs:652` on hit | No — raw `cmd` printed `src/commands.rs:658`; task output in memory only (`src/tasks.rs:14,28-45`) |
| Slash `/fix` `src/commands.rs:974-1009` | `capture_shell_with_env(entry.command)` `src/commands.rs:987` | No | No | Yes — `confirm_stdin` `src/commands.rs:982` to re-run | No — captured output embedded into AI prompt `src/commands.rs:995-997` without redaction; `entry.command` came from redacted history |
| Slash `/rerun` `src/commands.rs:1058-1151` | `execute_shell_with_env_and_theme` `src/commands.rs:1123`, or `handle_gpt` `src/commands.rs:1109` for `? `/`/gpt ` entries | Yes — `src/commands.rs:1084` | No | Yes — `confirm_stdin` `src/commands.rs:1090` on hit | Yes — `redact_secrets(entry.command)` `src/commands.rs:1130` before `db.record_command` `src/commands.rs:1131`; stdout inherited unredacted; `handle_gpt` branch redacts query `src/repl.rs:242` |
| Slash `/allow add` `src/commands.rs:762-780` | no exec; mutates `auto_approve_cmds` | Yes — `src/commands.rs:764` (refuses unsafe command) | No | No (direct user command) | No — raw command saved to config `src/commands.rs:769-775` |
| CLI `lens exec` `src/main.rs:242-254` | `execute_shell` `src/main.rs:246` | **No** | **No** | **No** | **No** — `db.record_command(&line, ...)` `src/main.rs:247-252` stores the raw command; `db::record_command` does not redact (`src/db.rs:73-89`) |
| Tool `fs.read_file` `src/tools.rs:301-320` | `fs::read_to_string` `src/tools.rs:309` | No | No | No | No — workspace-confined via `resolve_within_workspace` `src/tools.rs:308`; output truncated 16 KiB `src/tools.rs:313`, not redacted |
| Tool `fs.list_dir` `src/tools.rs:321-347` | `fs::read_dir` `src/tools.rs:324` | No | No | No | No — `resolve_within_workspace` `src/tools.rs:323`; capped at 100 entries `src/tools.rs:326` |
| Tool `git.status` / `git.diff` / `git.log` `src/tools.rs:348-350` → `run_git` `src/tools.rs:267-291` | fixed `git` argv `src/tools.rs:268` | No | No | No | No — fixed read-only argv; output truncated 8 KiB `src/tools.rs:279`, not redacted |
| Tool `fs.grep` `src/tools.rs:351-377` | fixed `rg -n --max-count 40` argv `src/tools.rs:358-361` | No | No | No | No — pattern from model, cwd confined `src/tools.rs:360`; output truncated 8 KiB `src/tools.rs:368`, not redacted |
| Tool `project.inspect` `src/tools.rs:378-410` | fixed root manifest reads `src/tools.rs:379-397` | No | No | No | No — fixed file list, 12-line heads, truncated 16 KiB `src/tools.rs:407` |
| Tool `fs.read_many` `src/tools.rs:411-434` | up to 4 `fs::read_to_string` `src/tools.rs:419-429` | No | No | No | No — `resolve_within_workspace` `src/tools.rs:421`; 4096 B/file, not redacted |
| Tool `fs.apply_patch` `src/tools.rs:435-511` | `fs::write` `src/tools.rs:501` | No | Yes — `eval_tool("Edit", None, path)` `src/tools.rs:463` | Yes — `confirm_stdin` `src/tools.rs:494` | No — workspace confinement `src/tools.rs:454`, exact-1-match check `src/tools.rs:478-487`; outputs unredacted |
| Tool `fs.write_file` `src/tools.rs:512-561` | `fs::write` `src/tools.rs:551` | No | Yes — `eval_tool("Write", None, path)` `src/tools.rs:532` | Yes — `confirm_stdin` `src/tools.rs:538` | No — `..`/absolute path rejection `src/tools.rs:525`; outputs unredacted |
| Tool `test.run` `src/tools.rs:562-598` | fixed `cargo test` / `npm test` / `go test ./...` `src/tools.rs:563-588` via `run_with_timeout(..., 120)` `src/tools.rs:588` | No | No | Yes — `confirm_stdin` `src/tools.rs:580` | No — manifest-selected argv only; output truncated 8 KiB `src/tools.rs:591`, not redacted |
| Tool `ssh.list_hosts` `src/tools.rs:599-627` | reads `~/.ssh/config` `src/tools.rs:606-609`, `parse_ssh_hosts_from` `src/tools.rs:246-265` | No | No | No | No — alias list only, not redacted |
| Tool `ssh.inspect_host` `src/tools.rs:628-687` | fixed `ssh` argv `src/tools.rs:656-669` (`BatchMode=yes`, `StrictHostKeyChecking=yes`, `ClearAllForwardings=yes`, `ConnectTimeout=5`) | No | No | Yes — `confirm_stdin` `src/tools.rs:650` | No — alias validated `src/tools.rs:635`; `eval_tool` not called; output truncated 8 KiB `src/tools.rs:679`, not redacted |
| Tool `run_command` `src/tools.rs:688-734` | `Command::new(shell).arg("-c").arg(cmd)` `src/tools.rs:717-719` via `run_with_timeout(..., 30)` `src/tools.rs:719` | Yes — `src/tools.rs:701` | Yes — `eval_tool("Bash", cmd)` `src/tools.rs:695` (unconditional) | Yes — `confirm_stdin` `src/tools.rs:703` on safety hit, `src/tools.rs:710` for every other command | No — `ToolOutput` returned unredacted `src/tools.rs:725`; caller prints/persists it (`src/goal.rs:333-343`) |
| Shell execution primitives `src/shell.rs:54-154` (`execute_shell` `54-56`, `execute_shell_with_env` `58-65`, `execute_shell_with_env_and_theme` `67-129`, `capture_shell_with_env` `131-154`) | `Command::new(shell).arg("-c")` `src/shell.rs:76-84,105-114,137-142` | No (caller) | No (caller) | No (caller) | No (caller) — `stdout`/`stderr` inherited or captured verbatim |
| `TaskManager::spawn` `src/tasks.rs:55-84` | `Command::new(shell).arg("-c")` `src/tasks.rs:56-63`; `spawn_pipe_reader` `src/tasks.rs:28-45` | No (caller) | No (caller) | No (caller) | No — raw `command` `src/tasks.rs:77` and captured output capped at 128 KiB `src/tasks.rs:6,37` stored unredacted |
| Goal loop `src/goal.rs:190-360` (`execute_goal_loop`) | `execute_tool` dispatch `src/goal.rs:332`; `eval_turn("prompt")` `src/goal.rs:182-185`, `eval_turn("stop")` `src/goal.rs:265-275` | Delegated to `execute_tool` (`src/tools.rs:701`) | Delegated to `execute_tool` (`src/tools.rs:463,532,695`); `eval_turn` for prompt/stop only | Delegated to `execute_tool` `confirm_stdin` branches | Partial — `save_goal_record` redacts `summary` and `transcript` `src/goal.rs:51-52`, but `transcript` (including raw tool output `src/goal.rs:340-343`) and preview `src/goal.rs:339` are unredacted in memory/stdout |
| Daemon `handle_client` `src/daemon.rs:56-90` (`Ask` `56-77`, `Goal` `78-90`) | `stream_chat` `src/daemon.rs:63`; `run_goal_async` `src/daemon.rs:81` → `execute_tool` | Delegated to `run_goal_async` → `execute_tool` (`src/tools.rs:701`); none for `Ask` | Delegated to `run_goal_async` → `execute_tool` + `eval_turn`; none for `Ask` | Delegated to `execute_tool` `confirm_stdin` branches | Partial — `save_goal_record` redacts persisted record `src/daemon.rs:82` (`src/goal.rs:51-52`), but daemon replies with unredacted in-memory `rec.summary` `src/daemon.rs:87-88`; `Ask` answer `src/daemon.rs:67` is unredacted |
| Helper processes `src/tools.rs:49-79` (`current_git_branch` `49-64`, `git_prompt_status` `66-79`) | fixed `git rev-parse --abbrev-ref HEAD` `src/tools.rs:50-53`, `git status --porcelain` `src/tools.rs:68-71` | No | No | No | No — fixed read-only argv; branch string used for prompt/context only |
| Helper process `src/fastpath.rs:152-167` (`git_remote_exists`) | fixed `git remote` `src/fastpath.rs:153-158` | No | No | No | No — read-only argv, `current_dir(cwd)` `src/fastpath.rs:156`; truthy check only |

## Findings (gaps and fail-open paths)

- **Invariant 2 bypass in `lens exec` (`src/main.rs:242-254`):** the CLI shell
  path runs `execute_shell` directly with neither `eval_tool`,
  `SafetyChecker::check`, nor confirmation. It is an explicit user-invoked
  command rather than an AI-proposed one, but it violates the literal invariant
  that all `run_command` and shell execution be policy-gated.
- **Invariant 3 violation in `lens exec` (`src/main.rs:247-252`):** the raw
  command is passed to `db.record_command`; `src/db.rs:73-89` performs no
  redaction, so credentials typed into `lens exec` are stored verbatim.
- **Harriet-only confirmation gap on slash/background paths:** `/bg`
  (`src/commands.rs:640-661`), `spawn_bg_action` (`src/repl.rs:379-407`),
  `/fix` (`src/commands.rs:974-1009`), `/rerun` (`src/commands.rs:1058-1151`),
  and `/allow add` (`src/commands.rs:762-780`) call `SafetyChecker::check`
  without `harriet::eval_tool`. Only the direct REPL lines, `cmd | ?`, and
  `run_cmd_action` invoke both gates in order.
- **Fail-open policy bridge (`src/harriet.rs:169-199`, `src/harriet.rs:52-133`):**
  missing binary, spawn error, nonzero exit, unparseable JSON, unknown decision
  strings, and the `is_trivial_readonly_command` short-circuit all return
  `HarrietDecision::Pass`. Only `eval_tool("Bash")` on `run_command`
  (`src/tools.rs:695`) calls Harriet unconditionally; `Edit`/`Write` branches
  (`src/tools.rs:463,532`) and REPL slash paths (`src/repl.rs:280,538,785`)
  gate Harriet on `cfg.harriet_enabled`.
- **Tool-level output redaction is absent:** no `execute_tool` branch calls
  `redact_secrets`; `src/goal.rs:332-343` prints a 6-line preview and copies
  `ToolOutput` into the goal transcript unredacted. Invariant 3 is enforced
  only at history/readline/goal-record persistence (`src/repl.rs:242,322,811,879`,
  `src/commands.rs:1130`, `src/goal.rs:51-52`), not on printed output or daemon
  responses (`src/daemon.rs:87-88`).
- **Ungated primitives by design:** `src/shell.rs:54-154`,
  `src/tasks.rs:55-84`, and fixed-argv helpers (`src/tools.rs:49-79`,
  `src/tools.rs:267-291`, `src/tools.rs:351-377`, `src/fastpath.rs:152-167`)
  rely entirely on callers for policy enforcement. Workspace confinement for
  file tools is enforced by `resolve_within_workspace` (`src/tools.rs:20-36`),
  with `fs.write_file` using a separate `..`/absolute check
  (`src/tools.rs:525-531`) rather than canonicalization.
- Related prior analysis: `docs/audit-safety-chain.md` (regex/Harriet
  fail-open details), `docs/ARCHITECTURE-REVIEW.md`.

## Policy Gate Gaps, Fail-Open Paths, and Missing Confirmations

Detailed evidence for each gap, grouped by failure mode. Line references are
to the audited `src/` tree; `SafetyChecker` refers to `SafetyChecker::check`,
and "Harriet" to `harriet::eval_tool` / `harriet::eval_turn`.

### Fail-Open

- **Harriet bridge returns `Pass` on every transport/decoding failure:**
  `eval_tool` (`src/harriet.rs:169-192`) returns `HarrietDecision::Pass` when
  `harriet_binary()` is missing (`177-179`), `Command::output()` fails
  (`184-186`), or the CLI exits nonzero (`187-189`); `eval_turn`
  (`src/harriet.rs:194-210`) has the same three `Pass` fallbacks
  (`195-197`, `198-204`, `205-207`). JSON decoders `parse_tool_eval_json`
  (`src/harriet.rs:56-79`, malformed JSON at `57-59`, any non-`"block"`
  decision at `78`) and `parse_turn_eval_json`
  (`src/harriet.rs:81-103`, malformed JSON at `82-84`, no `gate_deny`/`block`
  actions at `102`) also default to `Pass`. This is invariant 4 by design,
  but means every Harriet-dependent gate degrades to local `SafetyChecker`
  or `confirm_stdin` only.
- **`cfg.harriet_enabled` opt-out:** the REPL and goal loop gate Harriet calls
  behind the config toggle — `src/repl.rs:279` (`run_cmd_action`),
  `src/repl.rs:537` (`cmd | ?`), `src/repl.rs:784` (direct shell line),
  `src/goal.rs:181` (`eval_turn("prompt")`), and `src/goal.rs:263`
  (`eval_turn("stop")`). Turning `policy_harriet` off removes the Harriet gate
  entirely on those paths. By contrast, `tools.rs` calls `eval_tool` at
  `src/tools.rs:463` (`fs.apply_patch`), `src/tools.rs:532`
  (`fs.write_file`), and `src/tools.rs:695` (`run_command`) **independently**
  of `cfg.harriet_enabled`; those calls are unconditional but still inherit
  the `Pass`-on-error fail-open in `src/harriet.rs`.
- **Syntactic trivial-readonly skip:** `is_trivial_readonly_command`
  (`src/harriet.rs:105-135`, invoked from `eval_tool` `src/harriet.rs:170-176`
  for `Bash`) short-circuits to `Pass` without spawning Harriet when the first
  whitespace token is in `ls|pwd|echo|cat|head|tail|wc|which|whoami|date`
  (`123-128`) or `git status|log|diff|branch|show` (`129-133`). The blacklist
  (`107-118`) covers `|`, `&&`, `||`, `;`, `>`, `<`, backticks, and `$(`, but
  **not newlines (`\n`/`\r`)**, quotes, `${...}`, or brace/glob expansion.
  Because `split_whitespace` (`119`) treats a newline as whitespace and only
  the first one or two tokens are inspected, a string such as
  `ls\nrm -rf <target>` or `git status\n<destructive command>` is classified
  trivial-readonly and bypasses `eval_tool` (local `SafetyChecker` still
  applies on the REPL paths).
- **`/allow add` checks only `SafetyChecker`:**
  `src/commands.rs:762-780` calls `safety.check(&cmd)` at `764` and, on no
  match, persists the raw command via `cfg.add_auto_approved(&cmd)` at `769`
  and `save_config_to` at `772` without calling `eval_tool`. Exact-match
  auto-approval in `run_cmd_action` (`src/repl.rs:299-301`) skips the
  `[y/N/a]` prompt when `!flagged`, so an allow-listed command runs with no
  interactive confirmation unless local `SafetyChecker` flags it at run time.

### Missing Confirmations

- **Unconditional `lens exec` bypass:** `src/main.rs:242-253` joins argv into
  `line` (`243`) and calls `execute_shell(&line, &cwd, &cfg.default_shell)`
  (`246`) with no `SafetyChecker::check`, no `harriet::eval_tool`, and no
  `confirm_stdin` (invariant 2). It also passes the raw, unredacted `line`
  straight to `db.record_command` (`247-252`; `src/db.rs:73-89` does no
  redaction), violating invariant 3, and exits with the child status at `253`.
- **Background paths call only `SafetyChecker` and print unredacted text:**
  `/bg` (`src/commands.rs:640-661`) checks `safety.check(cmd)` at `646`,
  prompts only on a hit at `652`, calls `tasks.spawn` at `657`, and prints
  raw `cmd` at `658`; `spawn_bg_action` (`src/repl.rs:379-407`) checks
  `safety.check(command)` at `388`, prompts on a hit at `394` and always at
  `399`, calls `tasks.spawn` at `403`, and prints raw `command` at `404`.
  Neither invokes `harriet::eval_tool`, neither calls `redact_secrets`, and
  neither writes to history; captured task output stays unredacted in
  `TaskManager` (`src/tasks.rs:6,37,77`).
- **`/rerun` re-executes without Harriet:** `src/commands.rs:1084-1129`
  calls `safety.check(&entry.command)` at `1084` and `confirm_stdin` only on
  a hit at `1090`, then calls `execute_shell_with_env_and_theme`
  (`1123-1129`) or `handle_gpt` (`1109`) without `eval_tool`. It executes in
  the current `cwd` (`1125`, recorded at `1133`) even when the entry's
  original `entry.cwd` is different (displayed at `1080`). History is
  redacted at `1130` before `db.record_command` at `1131`, but stdout is
  inherited unredacted.
- **`/fix` re-run without either gate and with non-default cwd:**
  `src/commands.rs:982-991` confirms via `confirm_stdin` at `982` and then
  calls `capture_shell_with_env(&entry.command, cwd, ...)` at `987` with no
  `SafetyChecker::check` and no `harriet::eval_tool`. It passes the active
  `cwd` rather than the recorded `entry.cwd` used in the AI prompt
  (`src/commands.rs:996,1000`), so the re-run can execute in a different
  directory from the one where the failure occurred. The captured output is
  embedded verbatim into the AI prompt at `994-997` without
  `redact_secrets`.
- **Daemon goal loop has no interactive stdin for `confirm_stdin`:**
  `src/daemon.rs:78-90` calls `run_goal_async` (`81`) with no TTY attached;
  `execute_tool` gates writes, tests, SSH, and `run_command` through
  `confirm_stdin` at `src/tools.rs:494`, `538`, `580`, `650`, and
  `701-715`. `confirm_stdin` (`src/safety.rs:147-156`) returns `false` on EOF
  or non-`y` input, so these branches fail closed under the daemon and
  daemon-driven goals cannot obtain the interactive approvals they require
  (policies are not evaluated for approval, the prompts are simply denied).
  Similarly, `save_goal_record` redacts the persisted record
  (`src/daemon.rs:82`, `src/goal.rs:51-52`), but `DaemonResponse` returns the
  unredacted in-memory `rec.summary` at `src/daemon.rs:87-88`, and `Ask`
  returns the unredacted `stream_chat` answer at `src/daemon.rs:63-70`.

### Confinement and Execution Boundary

- **`tools.rs` write/exec branches without `SafetyChecker::check`:**
  `fs.apply_patch` (`src/tools.rs:435-511`, `eval_tool("Edit", ...)` at `463`,
  `confirm_stdin` at `494`, `fs::write` at `501`), `fs.write_file`
  (`src/tools.rs:512-561`, `eval_tool("Write", ...)` at `532`,
  `confirm_stdin` at `538`, `fs::write` at `551`), `test.run`
  (`src/tools.rs:562-598`, `confirm_stdin` at `580`, fixed manifest argv at
  `563-588`), and `ssh.inspect_host` (`src/tools.rs:628-687`, alias check at
  `635`, `confirm_stdin` at `650`, fixed `ssh` argv at `656-669`) never call
  `SafetyChecker::check`. Only `run_command` (`src/tools.rs:688-734`) runs
  both `eval_tool("Bash", ...)` (`695`, unconditional) and `safety.check`
  (`701`).
- **`fs.write_file` bypasses canonical workspace confinement:**
  `src/tools.rs:525-531` rejects only literal `".."` substrings and absolute
  paths, then joins `cwd.join(path)` directly; it does not call
  `resolve_within_workspace` (`src/tools.rs:20-36`), which canonicalizes the
  root and target and enforces `target_canon.starts_with(&root_canon)`
  (`21-34`) as used by `fs.apply_patch` (`src/tools.rs:454`). A symlink
  inside the workspace or a path normalization edge case can therefore
  escape the workspace root, breaking invariant 1.
- **`test.run`, `ssh.inspect_host`, and `run_command` bypass `src/shell.rs`:**
  they spawn `Command::new` directly at `src/tools.rs:586-588`, `656-669`, and
  `717-719` instead of using `execute_shell` /
  `execute_shell_with_env_and_theme` / `capture_shell_with_env`
  (`src/shell.rs:54-154`). Consequently they do not inherit the REPL's shell
  environment/exit/status handling, and their output is truncated
  (`MAX_CMD_OUTPUT_BYTES`, `src/tools.rs:591,679,725`) but never passed
  through `redact_secrets`; `src/goal.rs:332-343` prints a preview and stores
  the raw `ToolOutput` in the goal transcript in memory.
- **Timeout and kill scope are process-local, not process-group-wide:**
  `run_with_timeout` (`src/tools.rs:183-213`) kills only the direct child
  (`193-194`) on deadline and then reads pipes (`203-210`), so grandchildren
  (e.g. a shell spawning `cargo test` or `ssh` children) may survive or keep
  the pipes open; `run_command` uses a 30 s deadline (`src/tools.rs:719`),
  `test.run` 120 s (`588`), and `ssh.inspect_host` calls `.output()`
  (`669`) with no timeout at all. `TaskManager::kill`
  (`src/tasks.rs:124-141`) likewise signals only `task.child` (`134-137`)
  without group termination and prints raw `task.command` at `138`.
