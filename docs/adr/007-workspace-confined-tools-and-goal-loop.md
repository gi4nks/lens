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
- `run_command` is gated twice: `harriet::eval_tool` may `Block` the command
  outright, then `SafetyChecker::check` (or a plain confirmation prompt)
  requires explicit user approval via `confirm_stdin` before execution.
  `test.run` and `ssh.inspect_host` also require confirmation; SSH is
  restricted to fixed read-only checks (`uptime`/`uname`/`df`) with
  `BatchMode=yes` and `StrictHostKeyChecking=yes`.

The goal loop in `src/goal.rs` (`run_goal`/`run_goal_async`/`resume_goal` ->
`execute_goal_loop`) is budgeted at `MAX_GOAL_STEPS = 8`:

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

## Consequences
- The model can only touch files inside the workspace root; escapes fail
  with an explicit error (covered by `blocks_path_traversal_outside_workspace`),
  including symlinked parents/leaves and symlinked context/mentioned files.
- No unattended command execution: every `run_command` needs a human
  confirmation, and Harriet policy can veto before the prompt is even shown.
- The 8-step budget, stagnation detection, and `done` verification bound cost
  and prevent infinite loops; exhausted goals are recorded as
  `budget_exhausted` and remain resumable.
- Persisted transcripts make goals auditable and resumable across sessions,
  at the cost of storing (redacted) command output on disk.

## Scope/Files
- `src/tools.rs` (`normalize_tool_name`, `resolve_within_workspace`,
  use-time canonical re-check helper, `execute_tool`, `run_with_timeout`,
  `run_git`, `current_git_branch`, `git_prompt_status`, `build_cwd_context`,
  `extract_mentioned_files_context`, `parse_ssh_hosts_from`)
- `src/goal.rs` (`run_goal`, `run_goal_async`, `resume_goal`,
  `execute_goal_loop`, `parse_goal_action`, `GoalRecord`, `save_goal_record`,
  `load_goal_records`)
- `src/harriet.rs` (`eval_tool`, `eval_turn` policy gating)
- `src/safety.rs` (`SafetyChecker::check`, `confirm_stdin`, `redact_secrets`)