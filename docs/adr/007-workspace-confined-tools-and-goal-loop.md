# ADR-007: Workspace-confined typed tool layer and budgeted goal loop

## Status
Accepted

## Date
2026-12-23

## Context
Lens lets an LLM act on the user's project: read files, inspect git state,
run tests, and (guarded) execute shell commands. Unrestricted file access or
free-form command execution from model output is unsafe, and an open-ended
agent loop can stall or loop forever. The tool layer must be a small, typed
catalog confined to the workspace, and the goal loop must be budgeted,
resumable, and grounded in real repository context.

## Decision
`src/tools.rs` exposes a fixed tool catalog dispatched by `execute_tool`
(tool name, `serde_json::Value` args, cwd, shell, `SafetyChecker`):

- `normalize_tool_name` maps aliases to canonical dotted names (`ls`/
  `list_dir` -> `fs.list_dir`, `cat`/`read_file` -> `fs.read_file`,
  `grep`/`search` -> `fs.grep`, `shell`/`exec` -> `run_command`, etc.) so
  model output variations still resolve.
- Every filesystem tool path goes through `resolve_within_workspace`, which
  canonicalizes root and target and rejects anything not under the workspace
  root ("Path escapes workspace"), blocking traversal and absolute escapes.
  For creation targets that do not yet exist, it canonicalizes the deepest
  existing ancestor and rejects symlinked/dangling components before
  appending the remaining components, then re-checks `starts_with(root_canon)`.
  `fs.write_file` uses this helper (not ad-hoc `contains("..")` /
  `is_absolute()` checks) and displays the resolved destination in its
  confirmation prompt.
- Context/helper reads (`build_cwd_context_with_docs`,
  `extract_mentioned_files_context`, `project.inspect`, `fs.read_file`,
  `fs.list_dir`, `fs.read_many`, `fs.apply_patch`, `fs.write_file`) re-verify
  the canonical path at use time via a shared helper so symlinked target or
  parent components cannot redirect a read or write outside the workspace.
  This mitigates TOCTOU symlink swaps; non-existent paths cannot be pinned
  with `openat`/file descriptors, so a race between verification and open
  remains a documented limitation.
- `fs.grep` inserts `--` before the untrusted `pattern` to block `rg` option
  injection. `fs.grep`, `run_git`, `current_git_branch`, and
  `git_prompt_status` are bounded by `run_with_timeout`; outputs are
  truncated (`MAX_READ_BYTES` 16 KiB, `MAX_DIR_ENTRIES` 100,
  `MAX_CMD_OUTPUT_BYTES` 8 KiB) and commands run via `run_with_timeout`
  (30s for `run_command`, 120s for `test.run`).
- Subprocess execution is async and deadlock-free: `run_with_timeout_split`
  runs `run_command_async` (`tokio::process::Child::from_std`) with
  `tokio::join!` draining stdout and stderr concurrently under a
  `tokio::time::sleep_until(deadline)` wall-clock timer, rather than polling
  `try_wait` + `std::thread::sleep` and reading after exit. Inside a tokio
  multi-thread runtime it uses `block_in_place` + the runtime handle so the
  async goal executor's worker threads are not blocked; on a current-thread
  runtime or outside tokio it uses a dedicated thread / fresh current-thread
  runtime. Children spawn via `process_group(0)` (setsid-equivalent dedicated
  process group); on timeout `kill_process_group` calls
  `libc::kill(-(pid as libc::pid_t), libc::SIGKILL)` before reaping, so
  `run_command` grandchildren cannot survive, and the existing
  `"Command timed out after {}s"` error, redaction, and truncation are kept.
- `run_command` is gated twice: `harriet::eval_tool` may `Block` the command
  outright, then `SafetyChecker::check` (or a plain confirmation prompt)
  requires explicit user approval before execution. `confirm_stdin` is strictly
  `[y/N]` (`parse_confirm_yes_no` rejects `a`/`always`); permanent `Always`
  approval is reserved for `confirm_choice_raw` (`[y/N/a]`) when
  `policy::ApprovalMode` sets `choice_confirm`. Block overrides always use the
  plain `[y/N]` path. `test.run` and `ssh.inspect_host` also require
  confirmation; SSH is restricted to fixed read-only checks
  (`uptime`/`uname`/`df`) with `BatchMode=yes` and
  `StrictHostKeyChecking=yes`.
- Redaction choke points: `safety::redact_secrets` masks API keys, Bearer
  tokens, credential assignments/URL userinfo, and private-key blocks.
  `tools::redact_tool_output` wraps every `ToolOutput` branch (including
  errors, `run_command`, `test.run`, `ssh.inspect_host`, and `fs.grep`) with
  redaction plus a uniform `MAX_READ_BYTES` ceiling, and `tool_policy_request`
  call sites redact their confirmation prompts. `policy.rs` and
  `safety::redact_confirm_prompt` redact every prompt before printing it via
  `confirm_stdin`/`confirm_choice_raw`. `goal.rs::redact_bounded` and
  `redact_goal_line` bound and redact model replies, parse errors, thoughts,
  tool arguments/output previews, Harriet messages, `done` summaries, and AI
  errors before printing or transcript insertion; `save_goal_record` calls
  `sanitize_goal_record` to redact all string fields (`id`, `status`,
  `objective`, `cwd`, `summary`, `transcript`) of the new record and every
  existing record before atomically rewriting `~/.lens/goals.json`.

The goal loop in `src/goal.rs` (`run_goal`/`run_goal_async`/`resume_goal` ->
`execute_goal_loop`) is budgeted at `MAX_GOAL_STEPS = 8` and a
`GOAL_TOTAL_TIMEOUT` wall-clock deadline, with `CancellationToken` propagation
from the daemon connection/disconnect into `stream_chat` and the goal loop:

- The system prompt enumerates the exact tool catalog and demands a single
  JSON action per turn (`{"action":"tool",...}` or `{"action":"done",...}`),
  parsed tolerantly by `parse_goal_action` (fenced or bare JSON).
- Each turn's transcript is grounded with `build_cwd_context` (directory
  listing, git branch, AGENTS.md/README excerpt) and
  `extract_mentioned_files_context` (up to two mentioned workspace files).
- Stagnation guard: repeated identical tool calls warn once, then abort the
  goal as `stagnated`.
- When Harriet is enabled, `eval_turn("stop", ...)` verifies the model's
  `done` summary before accepting completion.
- `GoalRecord`s (id, status, objective, cwd, steps, summary, transcript) are
  persisted to `~/.lens/goals.json` via `save_goal_record` — secret-redacted
  with `redact_secrets`, newest-first, capped at 50 records, written
  atomically via a temp file + rename. `resume_goal` reloads a record,
  rebuilds the transcript (plus optional user guidance), and continues the
  loop in the recorded cwd when it still exists.
- `run_goal_async_with_approval` combines the caller's `CancellationToken`
  with a `GOAL_TOTAL_TIMEOUT` deadline token, cancelling in-flight AI streams
  and subprocesses on either trigger and recording the run as
  `budget_exhausted` when the total wall clock expires.

## Consequences
- The model can only touch files inside the workspace root; escapes fail
  with an explicit error (covered by `blocks_path_traversal_outside_workspace`),
  including symlinked parents/leaves and symlinked context/mentioned files.
- No unattended command execution: every `run_command` needs a human
  confirmation, and Harriet policy can veto before the prompt is even shown.
- The 8-step budget, `GOAL_TOTAL_TIMEOUT` wall-clock deadline, cancellation
  propagation, stagnation detection, and `done` verification bound cost and
  prevent infinite loops; exhausted goals are recorded as `budget_exhausted`
  and remain resumable. Concurrent stdout/stderr draining avoids pipe-fill
  deadlocks, and process-group SIGKILL prevents orphaned grandchildren after
  a command timeout.
- Persisted transcripts make goals auditable and resumable across sessions,
  at the cost of storing (redacted) command output on disk. Redaction is
  pattern-based at output/persistence boundaries and cannot scrub already
  written files: pre-existing `~/.lens/goals.json` files may contain
  unredacted values from before this hardening. They are re-sanitized on the
  next `save_goal_record` write, but reading them earlier can still expose
  legacy secrets.

## Scope/Files
- `src/tools.rs` (`normalize_tool_name`, `resolve_within_workspace`,
  use-time canonical re-check helper, `execute_tool`, `run_with_timeout`,
  `run_with_timeout_split`, `run_command_async`, `drain_stream`,
  `kill_process_group`, `run_git`, `current_git_branch`, `git_prompt_status`,
  `build_cwd_context`, `extract_mentioned_files_context`,
  `parse_ssh_hosts_from`)
- `src/goal.rs` (`run_goal`, `run_goal_async`,
  `run_goal_async_with_approval`, `resume_goal`, `execute_goal_loop`,
  `parse_goal_action`, `GoalRecord`, `save_goal_record`, `load_goal_records`,
  `GOAL_TOTAL_TIMEOUT`)
- `src/harriet.rs` (`eval_tool`, `eval_turn` policy gating)
- `src/safety.rs` (`SafetyChecker::check`, `redact_secrets`,
  `redact_confirm_prompt`, `parse_confirm_yes_no`, `confirm_stdin`,
  `confirm_choice_raw`)
- `src/policy.rs` (`ApprovalMode`, `choice_confirm`, `enforce_policy`,
  `tool_policy_request`)