## [10.0.0] - 2026-12-27

- Release v10.0.0

## [9.0.0] - 2026-12-27

- Release v9.0.0

## [8.0.0] - 2026-12-27

- Release v8.0.0

## [7.0.0] - 2026-12-27

- Release v7.0.0

## [6.0.0] - 2026-12-27

- Release v6.0.0

## [5.0.0] - 2026-12-27

- Release v5.0.0

## [4.3.0] - 2026-12-27

- Release v4.3.0

## [4.2.0] - 2026-12-27

- Release v4.2.0

## [4.1.0] - 2026-12-26

- Release v4.1.0

## [4.0.0] - 2026-12-26

- Release v4.0.0

## [3.0.0] - 2026-12-26

- Release v3.0.0

## [2.1.0] - 2026-12-26

- Release v2.1.0

## [2.0.1] - 2026-12-26

- Release v2.0.1

## [2.0.0] - 2026-12-26

- Release v2.0.0

## [1.7.4] (2026-12-24)

* e1a97c9 chore(flow): complete remaining changes
* 8e1079b feat(flow): T1 — Delete the unused `pub fn confirm_raw` (and its doc comment) from `src/safety.rs`, and rewrite the `confirm_choice_raw` doc comment to drop the stale `[`confirm_raw`]` reference (describe it as reading a line from stdin and returning a `ConfirmChoice`, prompt printed verbatim).
* f1b9fdd feat(flow): T4 — Add `/allow [list | add <cmd> | rm <cmd> | clear]` slash command (refusing unsafe commands on `add` via `SafetyChecker`, persisting changes via `save_config_to`), register `"/allow"` in `SLASH_COMMANDS`, document it in `print_help`, and add unit tests covering list/add/rm/clear and safety rejection in `commands::tests`.
* c53d2c6 feat(flow): T3 — wire exact-match auto-approval into run_cmd_action
* 8670356 feat(flow): T2 — Add `ConfirmChoice` (`Yes`, `No`, `Always`), pure `parse_confirm_choice(input: &str) -> ConfirmChoice`, and `confirm_choice_raw(prompt: &str) -> ConfirmChoice` while keeping `confirm_stdin` and `confirm_raw` unchanged; add unit tests covering `y`/`yes`, `a`/`always`, `n`/`no`, empty, whitespace, and unrecognized input (case-insensitive).
* e45dcbe feat(flow): T1 — Add `#[serde(default)] pub auto_approve_cmds: BTreeSet<String>` and exact-match helpers (`is_auto_approved`, `add_auto_approved`, `remove_auto_approved`) to `LensConfig` (rejecting empty/whitespace-only entries); add unit tests for defaults, backward-compatible deserialization, save/reload round-trip, and exact-match-only semantics (no prefix/substring/wildcard matches).
* 2cc629d chore(flow): complete remaining changes
* b570038 feat(flow): T3 — Update `tests/magic_actions.rs` scenario 1: change the `match_fast_path("fai git pull da github")` expectation from `Cmd("git pull da github")` to `Cmd("git pull")`, add a single-prompt-format assertion (e2e `? run echo …` output contains exactly one `[y/N]` occurrence), and keep decline/confirm e2e scenarios green.
* fbcf441 feat(flow): T2 — Fix the duplicate `[y/N]:` prompt: add a raw-prompt confirm helper in `src/safety.rs` (prints the prompt verbatim, no extra `" [y/N]: "` suffix, same y/yes parsing) and use it in `repl::run_cmd_action` for `cmd_action_prompt(cmd)` (leave `confirm_stdin` and other call sites untouched); keep `cmd_action_prompt` text unchanged and add a repl unit test asserting the rendered confirmation contains exactly one `[y/N]` occurrence.
* 5f67f57 feat(flow): T1 — In `src/fastpath.rs`, add known-command extraction (git pull/fetch/status/rebase, cargo check/test, plus generic first-token passthrough) and strip trailing IT/EN prepositional clauses (`da`, `from`, `su`, `on`, …) from the remainder unless the clause token matches a configured git remote (new best-effort `git_remote_exists(name, cwd)` helper running `git remote`); update/add unit tests: `"fai git pull da github"` → `"git pull"`, `"run git status"` → `"git status"`, remote-preservation case with a real temp git repo (`git remote add origin …`), and ensure existing prefix tests (`esegui ls -la`, `check disk usage`, etc.) still pass.
* 04b2c3d chore(flow): complete remaining changes
* 465410a feat(flow): T3 — Add unit tests in `src/harriet.rs` asserting the exact argv produced by the argument helpers (no `--cwd`, correct `--tool/--cmd/--path/ --event/--prompt/--json` ordering) and the graceful fallback: `parse_tool_eval_json`/`parse_turn_eval_json` return `Pass` on unexpected output, and doctor/eval paths remain fail-open; then build and confirm `lens doctor` reports harriet OK.
* 985fd7d feat(flow): T2 — In `src/harriet.rs`, remove the `--cwd` argument from `eval_tool`, `eval_turn`, and `run_doctor`; pass working-directory context via `Command::current_dir(cwd)` instead; extract argument construction into small pure helpers (e.g. `harriet_eval_tool_args`, `harriet_eval_turn_args`) used by the spawn sites so the exact argv is testable without spawning the binary.
* 5a03144 feat(flow): T1 — Determine the installed harriet CLI contract — run `harriet --help`, `harriet eval --help`, and `harriet doctor --help` and note the exact supported flags and JSON output shape (confirm `--cwd` is unsupported and whether `--tool/--cmd/--path/--event/--prompt/--json` are valid); if the binary is absent, note that and rely on removing `--cwd` per the reported error.
* ff1756b chore(flow): complete remaining changes
* 8a7d1fa feat(flow): T5 — Add Scenario 4 tests: in a `tempfile` dir with a `PLAN.md` containing `- [ ]` tasks, resume/continue queries (`riprendi`, `continua`, `resume`, `continue?`) yield `FastPath::FlowLoop`; with only `- [x]` tasks or no `PLAN.md` they yield `None`; plus edge cases (multiline payloads, extra whitespace, negative fast-path queries that must reach the LLM).
* 75c71f0 feat(flow): T4 — Add Scenario 3 tests: `action::parse_action` cleanly parses valid `goal`/`flow`/`flow_analyze` payloads (incl. multiline + extra whitespace), `strip_action` removes raw tags from displayed output, and malformed/unknown tags (`type="delete"`, missing attr, unclosed, empty payload) return `None` with text left unchanged (nothing executes).
* 885af78 feat(flow): T3 — Add Scenario 2 tests: `harriet::parse_tool_eval_json` block JSON → `HarrietDecision::Block(reason)`, malformed JSON → `Pass` (fail-open), `SafetyChecker::load_default().check` hits `rm -rf /` / `git push --force` but not safe commands, and e2e a risky `?run …` query is gated/cancelled before any execution (no side effect, no history entry).
* c11d393 feat(flow): T2 — Create `tests/magic_actions.rs` with shared helpers (temp dir + `LENS_HOME` isolation, binary runner with piped stdin) and Scenario 1 tests: `match_fast_path("fai git pull da github")` / `("run git status")` yield `FastPath::Cmd`, negative queries yield `None`, `cmd_action_prompt` text, and e2e decline (`n` → "Action cancelled.", nothing recorded) vs confirm (`y` → executed and visible via `lens history`).
* e208c9e feat(flow): T1 — Add `src/lib.rs` declaring every existing module as `pub mod` (additive only; `src/main.rs` untouched) so `tests/` can `use lens::…`.
* 494bfa2 chore(flow): complete remaining changes
* ffda2ce feat(flow): T3 — Integrate the FlowLoop fast path in the same `?` branch of `src/repl.rs`: on `FastPath::FlowLoop`, suggest `flow loop` through the existing confirmation prompt (reuse `spawn_bg_action` with `flow_action_prompt()`-style prompt and command `flow loop`), then return without calling the LLM; unmatched queries still fall through to `handle_gpt`. Add/adjust a small REPL-level test if one exists for dispatch, otherwise rely on T1 unit tests.
* a8be99c feat(flow): T2 — Integrate the Cmd fast path into the `?` branch of `dispatch_line` in `src/repl.rs`: before calling `handle_gpt`, call `fastpath::match_fast_path`; on `FastPath::Cmd(cmd)` build a `crate::action::Action { kind: ActionKind::Cmd, payload: cmd }` and route it through the existing `maybe_run_cmd_action` (harriet + safety + confirmation), printing the query echo consistent with `handle_gpt`; on `None` (or non-Cmd) fall through to the current `handle_gpt` path unchanged.
* 912c4dc feat(flow): T1 — Create `src/fastpath.rs` with the pure fast-path matcher and unit tests: `pub enum FastPath { Cmd(String), FlowLoop }` and `pub fn match_fast_path(query: &str, cwd: &Path) -> Option<FastPath>` — (a) Cmd path: lowercase/trim the query, strip a trailing `?`, match an explicit IT/EN imperative prefix list (`fai`, `esegui`, `lancia`, `controlla`, `esegui il comando`, `run`, `execute`, `check`, `start`, …) followed by the remaining shell command, returning `Cmd(payload)`; (b) FlowLoop path: match resume/continue keywords (`riprendi`, `continua`, `resume`, `continue`) and, only when `cwd/PLAN.md` exists and contains a `- [ ]` line, return `FlowLoop`; anything else returns `None`. Register `mod fastpath;` in `src/main.rs`. Tests: positive matches for each prefix/keyword, negative matches (plain questions, unknown verbs, `PLAN.md` absent, `PLAN.md` with only `- [x]`, resume keyword without PLAN.md) all returning `None`.
* af62cb3 chore(flow): complete remaining changes
* e48aefd feat(flow): T5 — Implement `flow` and `flow_analyze` action handling in `src/repl.rs`: prompt `[lens] Start flow in background (/bg)? [y/N]: ` / `[lens] Run flow analyze? [y/N]: `; on confirm launch `tasks.spawn(&format!("flow \"{}\"", payload), cwd, &cfg.default_shell)` (and `flow analyze "<payload>"` for `flow_analyze`) with the same safety-check + cancel pattern as `/bg` in `src/commands.rs`, printing the started task id.
* 92a289d feat(flow): T4 — Implement `goal` action handling in `src/repl.rs`: prompt `[lens] Start /goal? [y/N]: `; on confirm call `goal::run_goal(rt, cfg, payload, cwd, safety)` (mirroring the `/goal` handler in `src/commands.rs`); on decline print a dimmed cancellation note.
* 43a276d feat(flow): T3 — Implement `cmd` action handling in `src/repl.rs`: when `handle_gpt` extracted a `Cmd` action, run `harriet::eval_tool("Bash", ...)` (if `cfg.harriet_enabled`, fail-open) then `SafetyChecker::check` gating with existing confirm-cancel semantics, then prompt `[lens] Run \`<cmd>\`? [y/N]: ` via `confirm_stdin`; on confirm execute with `execute_shell_with_env_and_theme` (or `capture_shell_with_env`), record the redacted command in SQLite via `db.record_command` + `db.prune`, update `last_exit`; add unit tests for any new pure helper (e.g. prompt formatting).
* 8559a42 feat(flow): T2 — Wire the parser into the REPL streaming path in `src/repl.rs`: in `run_ai_stream`, hold back streamed output that could be the start of an `<action` tag (buffer-and-flush heuristic) so the raw tag is never printed, and after streaming completes parse the full response with `action::parse_action`, returning the parsed `Option<Action>` from `handle_gpt` (adjust `handle_gpt`/`dispatch_line` call sites in `src/repl.rs` accordingly; keep `/gpt` slash path in `src/commands.rs` compiling via a thin wrapper if needed).
* c3923da feat(flow): T1 — Add new module `src/action.rs` with `pub enum ActionKind { Cmd, Goal, Flow, FlowAnalyze }` (from `type` attr string), `pub struct Action { kind, payload }`, `pub fn parse_action(text: &str) -> Option<Action>` (finds first well-formed `<action type="...">payload</action>`, trims payload, rejects empty payload and unknown types), and `pub fn strip_action(text: &str) -> String` (removes the raw tag, leaving surrounding text); register `mod action;` in `src/main.rs`; include unit tests: valid tags for all 4 types, missing tag, extra whitespace, multiline payload, invalid/unknown type, unclosed tag, multiple tags (first wins).
* c11b854 chore(flow): complete remaining changes
* 12d82e3 feat(flow): T2 — Add unit tests in the existing `mod tests` of `src/repl.rs` covering prompt generation and tag-format expectations: assert the generated prompt contains each of the four exact tag specifications (`<action type="cmd">`, `<action type="goal">`, `<action type="flow">`, `<action type="flow_analyze">`), the no-defensive-explanations rule, the one-sentence/one-tag rule, and the Italian + English few-shot examples; add a format check that every `<action ...>` example in the prompt uses one of the four allowed `type` values and is properly closed.
* ddcacc4 feat(flow): T1 — Extract the ask-mode system prompt from `handle_gpt` into a new pure `pub fn build_ask_system_prompt(os, cwd_ctx, file_ctx, sapiens_facts) -> String` in `src/repl.rs` and rewrite its content: keep the existing grounding rules, add the strict prohibition on defensive explanations about missing piped output or tool-execution limits, require at most ONE short sentence followed by exactly ONE structured tag (`cmd` / `goal` / `flow` / `flow_analyze` with the exact semantics above), and add few-shot examples for Italian and English imperative queries (e.g. `fai git pull da github` → `<action type="cmd">git pull</action>`, `run the tests` → `<action type="flow">run the test suite and fix failures</action>`). `handle_gpt` must call the new function with identical arguments as before.
* 72720a8 ci: add GitHub CI/release workflows and align Makefile SemVer targets
* bd6f225 chore(flow): complete remaining changes
* a403970 feat(flow): T6 — Rewrite `CONTEXT.md` (replace-don't-append, <100 lines, <2000 tokens): fix CLI subcommand list (`ask --daemon/--goal`, `goal --resume`, `goals`, `daemon --stop`, `history`, `config`, `setup`, `version`, `doctor --json`, `exec`, REPL default); correct `ai.rs` description to unified OpenAI-compatible SSE client with provider presets; add typed tools (`normalize_tool_name`, `resolve_within_workspace`, SSH host tools) and `sapiens` helpers to module map/helpers; keep verified invariants (workspace confinement, dual Harriet+SafetyChecker gating, redaction-before-persist, fail-open bridge, FTS5 history, grounded AI); add "Active ADRs" index listing 002–008 with one-line summaries and noting 001 as superseded; then run `flow context check` and confirm no app code touched
* 120bb1d feat(flow): T5 — Create ADR-008 documenting the optional Sapiens memory integration: opt-in HTTP client (`sapiens_url`/`sapiens_token` config), canonical facts injected into AI system prompts via `format_canonical_facts_prompt`, proposal/decision flow; sections Status, Date, Context, Decision, Consequences, Scope/Files
* a9c0e7a feat(flow): T4 — Create ADR-007 documenting the workspace-confined typed tool layer and budgeted goal loop: `tools::normalize_tool_name` alias mapping, `resolve_within_workspace` path confinement, `execute_tool` dispatch, Harriet/SafetyChecker gating of `run_command`; goal loop `run_goal`/`resume_goal` with `~/.lens/goals.json` persistence and grounded system prompts; sections Status, Date, Context, Decision, Consequences, Scope/Files
* b275beb feat(flow): T3 — Create ADR-006 documenting the Unix-socket daemon: `~/.lens/lens-rust.sock`, line-delimited JSON RPC (`DaemonRequest::Ping/Ask/Goal`), `--stop` with PID-alive + `pid_is_lens` comm checks to guard PID reuse, `cleanup_stale_daemon_files`; sections Status, Date, Context, Decision, Consequences, Scope/Files
* 58b2a21 feat(flow): T2 — Create ADR-005 documenting the unified OpenAI-compatible provider layer: single `stream_chat`/`list_models` SSE client in `src/ai.rs` hitting `{endpoint}/chat/completions`, provider presets resolved via `config::default_endpoint`/`resolve_endpoint`/`resolve_api_key`, 120s idle-timeout streaming, `parse_openai_sse_data`; sections Status, Date, Context, Decision, Consequences, Scope/Files
* 11f7224 feat(flow): T1 — Update ADR-002 (`002-native-rust-inline-terminal.md`) so provider list matches code (OpenAI-compatible presets only: ollama, omlx, opencode, openai, gemini, openrouter — drop native Anthropic claim) and Scope/Files module list includes `colorize.rs`, `theme.rs`, `ui.rs`, `setup.rs`; keep Status/Date sections intact
* 0f42538 chore(flow): add commented guardrails and local picot-upload note

## [1.7.3] (2026-12-24)

* f1b9fdd feat(flow): T4 — Add `/allow [list | add <cmd> | rm <cmd> | clear]` slash command (refusing unsafe commands on `add` via `SafetyChecker`, persisting changes via `save_config_to`), register `"/allow"` in `SLASH_COMMANDS`, document it in `print_help`, and add unit tests covering list/add/rm/clear and safety rejection in `commands::tests`.
* c53d2c6 feat(flow): T3 — wire exact-match auto-approval into run_cmd_action
* 8670356 feat(flow): T2 — Add `ConfirmChoice` (`Yes`, `No`, `Always`), pure `parse_confirm_choice(input: &str) -> ConfirmChoice`, and `confirm_choice_raw(prompt: &str) -> ConfirmChoice` while keeping `confirm_stdin` and `confirm_raw` unchanged; add unit tests covering `y`/`yes`, `a`/`always`, `n`/`no`, empty, whitespace, and unrecognized input (case-insensitive).
* e45dcbe feat(flow): T1 — Add `#[serde(default)] pub auto_approve_cmds: BTreeSet<String>` and exact-match helpers (`is_auto_approved`, `add_auto_approved`, `remove_auto_approved`) to `LensConfig` (rejecting empty/whitespace-only entries); add unit tests for defaults, backward-compatible deserialization, save/reload round-trip, and exact-match-only semantics (no prefix/substring/wildcard matches).
* 2cc629d chore(flow): complete remaining changes
* b570038 feat(flow): T3 — Update `tests/magic_actions.rs` scenario 1: change the `match_fast_path("fai git pull da github")` expectation from `Cmd("git pull da github")` to `Cmd("git pull")`, add a single-prompt-format assertion (e2e `? run echo …` output contains exactly one `[y/N]` occurrence), and keep decline/confirm e2e scenarios green.
* fbcf441 feat(flow): T2 — Fix the duplicate `[y/N]:` prompt: add a raw-prompt confirm helper in `src/safety.rs` (prints the prompt verbatim, no extra `" [y/N]: "` suffix, same y/yes parsing) and use it in `repl::run_cmd_action` for `cmd_action_prompt(cmd)` (leave `confirm_stdin` and other call sites untouched); keep `cmd_action_prompt` text unchanged and add a repl unit test asserting the rendered confirmation contains exactly one `[y/N]` occurrence.
* 5f67f57 feat(flow): T1 — In `src/fastpath.rs`, add known-command extraction (git pull/fetch/status/rebase, cargo check/test, plus generic first-token passthrough) and strip trailing IT/EN prepositional clauses (`da`, `from`, `su`, `on`, …) from the remainder unless the clause token matches a configured git remote (new best-effort `git_remote_exists(name, cwd)` helper running `git remote`); update/add unit tests: `"fai git pull da github"` → `"git pull"`, `"run git status"` → `"git status"`, remote-preservation case with a real temp git repo (`git remote add origin …`), and ensure existing prefix tests (`esegui ls -la`, `check disk usage`, etc.) still pass.
* 04b2c3d chore(flow): complete remaining changes
* 465410a feat(flow): T3 — Add unit tests in `src/harriet.rs` asserting the exact argv produced by the argument helpers (no `--cwd`, correct `--tool/--cmd/--path/ --event/--prompt/--json` ordering) and the graceful fallback: `parse_tool_eval_json`/`parse_turn_eval_json` return `Pass` on unexpected output, and doctor/eval paths remain fail-open; then build and confirm `lens doctor` reports harriet OK.
* 985fd7d feat(flow): T2 — In `src/harriet.rs`, remove the `--cwd` argument from `eval_tool`, `eval_turn`, and `run_doctor`; pass working-directory context via `Command::current_dir(cwd)` instead; extract argument construction into small pure helpers (e.g. `harriet_eval_tool_args`, `harriet_eval_turn_args`) used by the spawn sites so the exact argv is testable without spawning the binary.
* 5a03144 feat(flow): T1 — Determine the installed harriet CLI contract — run `harriet --help`, `harriet eval --help`, and `harriet doctor --help` and note the exact supported flags and JSON output shape (confirm `--cwd` is unsupported and whether `--tool/--cmd/--path/--event/--prompt/--json` are valid); if the binary is absent, note that and rely on removing `--cwd` per the reported error.
* ff1756b chore(flow): complete remaining changes
* 8a7d1fa feat(flow): T5 — Add Scenario 4 tests: in a `tempfile` dir with a `PLAN.md` containing `- [ ]` tasks, resume/continue queries (`riprendi`, `continua`, `resume`, `continue?`) yield `FastPath::FlowLoop`; with only `- [x]` tasks or no `PLAN.md` they yield `None`; plus edge cases (multiline payloads, extra whitespace, negative fast-path queries that must reach the LLM).
* 75c71f0 feat(flow): T4 — Add Scenario 3 tests: `action::parse_action` cleanly parses valid `goal`/`flow`/`flow_analyze` payloads (incl. multiline + extra whitespace), `strip_action` removes raw tags from displayed output, and malformed/unknown tags (`type="delete"`, missing attr, unclosed, empty payload) return `None` with text left unchanged (nothing executes).
* 885af78 feat(flow): T3 — Add Scenario 2 tests: `harriet::parse_tool_eval_json` block JSON → `HarrietDecision::Block(reason)`, malformed JSON → `Pass` (fail-open), `SafetyChecker::load_default().check` hits `rm -rf /` / `git push --force` but not safe commands, and e2e a risky `?run …` query is gated/cancelled before any execution (no side effect, no history entry).
* c11d393 feat(flow): T2 — Create `tests/magic_actions.rs` with shared helpers (temp dir + `LENS_HOME` isolation, binary runner with piped stdin) and Scenario 1 tests: `match_fast_path("fai git pull da github")` / `("run git status")` yield `FastPath::Cmd`, negative queries yield `None`, `cmd_action_prompt` text, and e2e decline (`n` → "Action cancelled.", nothing recorded) vs confirm (`y` → executed and visible via `lens history`).
* e208c9e feat(flow): T1 — Add `src/lib.rs` declaring every existing module as `pub mod` (additive only; `src/main.rs` untouched) so `tests/` can `use lens::…`.
* 494bfa2 chore(flow): complete remaining changes
* ffda2ce feat(flow): T3 — Integrate the FlowLoop fast path in the same `?` branch of `src/repl.rs`: on `FastPath::FlowLoop`, suggest `flow loop` through the existing confirmation prompt (reuse `spawn_bg_action` with `flow_action_prompt()`-style prompt and command `flow loop`), then return without calling the LLM; unmatched queries still fall through to `handle_gpt`. Add/adjust a small REPL-level test if one exists for dispatch, otherwise rely on T1 unit tests.
* a8be99c feat(flow): T2 — Integrate the Cmd fast path into the `?` branch of `dispatch_line` in `src/repl.rs`: before calling `handle_gpt`, call `fastpath::match_fast_path`; on `FastPath::Cmd(cmd)` build a `crate::action::Action { kind: ActionKind::Cmd, payload: cmd }` and route it through the existing `maybe_run_cmd_action` (harriet + safety + confirmation), printing the query echo consistent with `handle_gpt`; on `None` (or non-Cmd) fall through to the current `handle_gpt` path unchanged.
* 912c4dc feat(flow): T1 — Create `src/fastpath.rs` with the pure fast-path matcher and unit tests: `pub enum FastPath { Cmd(String), FlowLoop }` and `pub fn match_fast_path(query: &str, cwd: &Path) -> Option<FastPath>` — (a) Cmd path: lowercase/trim the query, strip a trailing `?`, match an explicit IT/EN imperative prefix list (`fai`, `esegui`, `lancia`, `controlla`, `esegui il comando`, `run`, `execute`, `check`, `start`, …) followed by the remaining shell command, returning `Cmd(payload)`; (b) FlowLoop path: match resume/continue keywords (`riprendi`, `continua`, `resume`, `continue`) and, only when `cwd/PLAN.md` exists and contains a `- [ ]` line, return `FlowLoop`; anything else returns `None`. Register `mod fastpath;` in `src/main.rs`. Tests: positive matches for each prefix/keyword, negative matches (plain questions, unknown verbs, `PLAN.md` absent, `PLAN.md` with only `- [x]`, resume keyword without PLAN.md) all returning `None`.
* af62cb3 chore(flow): complete remaining changes
* e48aefd feat(flow): T5 — Implement `flow` and `flow_analyze` action handling in `src/repl.rs`: prompt `[lens] Start flow in background (/bg)? [y/N]: ` / `[lens] Run flow analyze? [y/N]: `; on confirm launch `tasks.spawn(&format!("flow \"{}\"", payload), cwd, &cfg.default_shell)` (and `flow analyze "<payload>"` for `flow_analyze`) with the same safety-check + cancel pattern as `/bg` in `src/commands.rs`, printing the started task id.
* 92a289d feat(flow): T4 — Implement `goal` action handling in `src/repl.rs`: prompt `[lens] Start /goal? [y/N]: `; on confirm call `goal::run_goal(rt, cfg, payload, cwd, safety)` (mirroring the `/goal` handler in `src/commands.rs`); on decline print a dimmed cancellation note.
* 43a276d feat(flow): T3 — Implement `cmd` action handling in `src/repl.rs`: when `handle_gpt` extracted a `Cmd` action, run `harriet::eval_tool("Bash", ...)` (if `cfg.harriet_enabled`, fail-open) then `SafetyChecker::check` gating with existing confirm-cancel semantics, then prompt `[lens] Run \`<cmd>\`? [y/N]: ` via `confirm_stdin`; on confirm execute with `execute_shell_with_env_and_theme` (or `capture_shell_with_env`), record the redacted command in SQLite via `db.record_command` + `db.prune`, update `last_exit`; add unit tests for any new pure helper (e.g. prompt formatting).
* 8559a42 feat(flow): T2 — Wire the parser into the REPL streaming path in `src/repl.rs`: in `run_ai_stream`, hold back streamed output that could be the start of an `<action` tag (buffer-and-flush heuristic) so the raw tag is never printed, and after streaming completes parse the full response with `action::parse_action`, returning the parsed `Option<Action>` from `handle_gpt` (adjust `handle_gpt`/`dispatch_line` call sites in `src/repl.rs` accordingly; keep `/gpt` slash path in `src/commands.rs` compiling via a thin wrapper if needed).
* c3923da feat(flow): T1 — Add new module `src/action.rs` with `pub enum ActionKind { Cmd, Goal, Flow, FlowAnalyze }` (from `type` attr string), `pub struct Action { kind, payload }`, `pub fn parse_action(text: &str) -> Option<Action>` (finds first well-formed `<action type="...">payload</action>`, trims payload, rejects empty payload and unknown types), and `pub fn strip_action(text: &str) -> String` (removes the raw tag, leaving surrounding text); register `mod action;` in `src/main.rs`; include unit tests: valid tags for all 4 types, missing tag, extra whitespace, multiline payload, invalid/unknown type, unclosed tag, multiple tags (first wins).
* c11b854 chore(flow): complete remaining changes
* 12d82e3 feat(flow): T2 — Add unit tests in the existing `mod tests` of `src/repl.rs` covering prompt generation and tag-format expectations: assert the generated prompt contains each of the four exact tag specifications (`<action type="cmd">`, `<action type="goal">`, `<action type="flow">`, `<action type="flow_analyze">`), the no-defensive-explanations rule, the one-sentence/one-tag rule, and the Italian + English few-shot examples; add a format check that every `<action ...>` example in the prompt uses one of the four allowed `type` values and is properly closed.
* ddcacc4 feat(flow): T1 — Extract the ask-mode system prompt from `handle_gpt` into a new pure `pub fn build_ask_system_prompt(os, cwd_ctx, file_ctx, sapiens_facts) -> String` in `src/repl.rs` and rewrite its content: keep the existing grounding rules, add the strict prohibition on defensive explanations about missing piped output or tool-execution limits, require at most ONE short sentence followed by exactly ONE structured tag (`cmd` / `goal` / `flow` / `flow_analyze` with the exact semantics above), and add few-shot examples for Italian and English imperative queries (e.g. `fai git pull da github` → `<action type="cmd">git pull</action>`, `run the tests` → `<action type="flow">run the test suite and fix failures</action>`). `handle_gpt` must call the new function with identical arguments as before.
* 72720a8 ci: add GitHub CI/release workflows and align Makefile SemVer targets
* bd6f225 chore(flow): complete remaining changes
* a403970 feat(flow): T6 — Rewrite `CONTEXT.md` (replace-don't-append, <100 lines, <2000 tokens): fix CLI subcommand list (`ask --daemon/--goal`, `goal --resume`, `goals`, `daemon --stop`, `history`, `config`, `setup`, `version`, `doctor --json`, `exec`, REPL default); correct `ai.rs` description to unified OpenAI-compatible SSE client with provider presets; add typed tools (`normalize_tool_name`, `resolve_within_workspace`, SSH host tools) and `sapiens` helpers to module map/helpers; keep verified invariants (workspace confinement, dual Harriet+SafetyChecker gating, redaction-before-persist, fail-open bridge, FTS5 history, grounded AI); add "Active ADRs" index listing 002–008 with one-line summaries and noting 001 as superseded; then run `flow context check` and confirm no app code touched
* 120bb1d feat(flow): T5 — Create ADR-008 documenting the optional Sapiens memory integration: opt-in HTTP client (`sapiens_url`/`sapiens_token` config), canonical facts injected into AI system prompts via `format_canonical_facts_prompt`, proposal/decision flow; sections Status, Date, Context, Decision, Consequences, Scope/Files
* a9c0e7a feat(flow): T4 — Create ADR-007 documenting the workspace-confined typed tool layer and budgeted goal loop: `tools::normalize_tool_name` alias mapping, `resolve_within_workspace` path confinement, `execute_tool` dispatch, Harriet/SafetyChecker gating of `run_command`; goal loop `run_goal`/`resume_goal` with `~/.lens/goals.json` persistence and grounded system prompts; sections Status, Date, Context, Decision, Consequences, Scope/Files
* b275beb feat(flow): T3 — Create ADR-006 documenting the Unix-socket daemon: `~/.lens/lens-rust.sock`, line-delimited JSON RPC (`DaemonRequest::Ping/Ask/Goal`), `--stop` with PID-alive + `pid_is_lens` comm checks to guard PID reuse, `cleanup_stale_daemon_files`; sections Status, Date, Context, Decision, Consequences, Scope/Files
* 58b2a21 feat(flow): T2 — Create ADR-005 documenting the unified OpenAI-compatible provider layer: single `stream_chat`/`list_models` SSE client in `src/ai.rs` hitting `{endpoint}/chat/completions`, provider presets resolved via `config::default_endpoint`/`resolve_endpoint`/`resolve_api_key`, 120s idle-timeout streaming, `parse_openai_sse_data`; sections Status, Date, Context, Decision, Consequences, Scope/Files
* 11f7224 feat(flow): T1 — Update ADR-002 (`002-native-rust-inline-terminal.md`) so provider list matches code (OpenAI-compatible presets only: ollama, omlx, opencode, openai, gemini, openrouter — drop native Anthropic claim) and Scope/Files module list includes `colorize.rs`, `theme.rs`, `ui.rs`, `setup.rs`; keep Status/Date sections intact
* 0f42538 chore(flow): add commented guardrails and local picot-upload note

## [1.7.2] (2026-12-24)

* 04b2c3d chore(flow): complete remaining changes
* 465410a feat(flow): T3 — Add unit tests in `src/harriet.rs` asserting the exact argv produced by the argument helpers (no `--cwd`, correct `--tool/--cmd/--path/ --event/--prompt/--json` ordering) and the graceful fallback: `parse_tool_eval_json`/`parse_turn_eval_json` return `Pass` on unexpected output, and doctor/eval paths remain fail-open; then build and confirm `lens doctor` reports harriet OK.
* 985fd7d feat(flow): T2 — In `src/harriet.rs`, remove the `--cwd` argument from `eval_tool`, `eval_turn`, and `run_doctor`; pass working-directory context via `Command::current_dir(cwd)` instead; extract argument construction into small pure helpers (e.g. `harriet_eval_tool_args`, `harriet_eval_turn_args`) used by the spawn sites so the exact argv is testable without spawning the binary.
* 5a03144 feat(flow): T1 — Determine the installed harriet CLI contract — run `harriet --help`, `harriet eval --help`, and `harriet doctor --help` and note the exact supported flags and JSON output shape (confirm `--cwd` is unsupported and whether `--tool/--cmd/--path/--event/--prompt/--json` are valid); if the binary is absent, note that and rely on removing `--cwd` per the reported error.
* ff1756b chore(flow): complete remaining changes
* 8a7d1fa feat(flow): T5 — Add Scenario 4 tests: in a `tempfile` dir with a `PLAN.md` containing `- [ ]` tasks, resume/continue queries (`riprendi`, `continua`, `resume`, `continue?`) yield `FastPath::FlowLoop`; with only `- [x]` tasks or no `PLAN.md` they yield `None`; plus edge cases (multiline payloads, extra whitespace, negative fast-path queries that must reach the LLM).
* 75c71f0 feat(flow): T4 — Add Scenario 3 tests: `action::parse_action` cleanly parses valid `goal`/`flow`/`flow_analyze` payloads (incl. multiline + extra whitespace), `strip_action` removes raw tags from displayed output, and malformed/unknown tags (`type="delete"`, missing attr, unclosed, empty payload) return `None` with text left unchanged (nothing executes).
* 885af78 feat(flow): T3 — Add Scenario 2 tests: `harriet::parse_tool_eval_json` block JSON → `HarrietDecision::Block(reason)`, malformed JSON → `Pass` (fail-open), `SafetyChecker::load_default().check` hits `rm -rf /` / `git push --force` but not safe commands, and e2e a risky `?run …` query is gated/cancelled before any execution (no side effect, no history entry).
* c11d393 feat(flow): T2 — Create `tests/magic_actions.rs` with shared helpers (temp dir + `LENS_HOME` isolation, binary runner with piped stdin) and Scenario 1 tests: `match_fast_path("fai git pull da github")` / `("run git status")` yield `FastPath::Cmd`, negative queries yield `None`, `cmd_action_prompt` text, and e2e decline (`n` → "Action cancelled.", nothing recorded) vs confirm (`y` → executed and visible via `lens history`).
* e208c9e feat(flow): T1 — Add `src/lib.rs` declaring every existing module as `pub mod` (additive only; `src/main.rs` untouched) so `tests/` can `use lens::…`.
* 494bfa2 chore(flow): complete remaining changes
* ffda2ce feat(flow): T3 — Integrate the FlowLoop fast path in the same `?` branch of `src/repl.rs`: on `FastPath::FlowLoop`, suggest `flow loop` through the existing confirmation prompt (reuse `spawn_bg_action` with `flow_action_prompt()`-style prompt and command `flow loop`), then return without calling the LLM; unmatched queries still fall through to `handle_gpt`. Add/adjust a small REPL-level test if one exists for dispatch, otherwise rely on T1 unit tests.
* a8be99c feat(flow): T2 — Integrate the Cmd fast path into the `?` branch of `dispatch_line` in `src/repl.rs`: before calling `handle_gpt`, call `fastpath::match_fast_path`; on `FastPath::Cmd(cmd)` build a `crate::action::Action { kind: ActionKind::Cmd, payload: cmd }` and route it through the existing `maybe_run_cmd_action` (harriet + safety + confirmation), printing the query echo consistent with `handle_gpt`; on `None` (or non-Cmd) fall through to the current `handle_gpt` path unchanged.
* 912c4dc feat(flow): T1 — Create `src/fastpath.rs` with the pure fast-path matcher and unit tests: `pub enum FastPath { Cmd(String), FlowLoop }` and `pub fn match_fast_path(query: &str, cwd: &Path) -> Option<FastPath>` — (a) Cmd path: lowercase/trim the query, strip a trailing `?`, match an explicit IT/EN imperative prefix list (`fai`, `esegui`, `lancia`, `controlla`, `esegui il comando`, `run`, `execute`, `check`, `start`, …) followed by the remaining shell command, returning `Cmd(payload)`; (b) FlowLoop path: match resume/continue keywords (`riprendi`, `continua`, `resume`, `continue`) and, only when `cwd/PLAN.md` exists and contains a `- [ ]` line, return `FlowLoop`; anything else returns `None`. Register `mod fastpath;` in `src/main.rs`. Tests: positive matches for each prefix/keyword, negative matches (plain questions, unknown verbs, `PLAN.md` absent, `PLAN.md` with only `- [x]`, resume keyword without PLAN.md) all returning `None`.
* af62cb3 chore(flow): complete remaining changes
* e48aefd feat(flow): T5 — Implement `flow` and `flow_analyze` action handling in `src/repl.rs`: prompt `[lens] Start flow in background (/bg)? [y/N]: ` / `[lens] Run flow analyze? [y/N]: `; on confirm launch `tasks.spawn(&format!("flow \"{}\"", payload), cwd, &cfg.default_shell)` (and `flow analyze "<payload>"` for `flow_analyze`) with the same safety-check + cancel pattern as `/bg` in `src/commands.rs`, printing the started task id.
* 92a289d feat(flow): T4 — Implement `goal` action handling in `src/repl.rs`: prompt `[lens] Start /goal? [y/N]: `; on confirm call `goal::run_goal(rt, cfg, payload, cwd, safety)` (mirroring the `/goal` handler in `src/commands.rs`); on decline print a dimmed cancellation note.
* 43a276d feat(flow): T3 — Implement `cmd` action handling in `src/repl.rs`: when `handle_gpt` extracted a `Cmd` action, run `harriet::eval_tool("Bash", ...)` (if `cfg.harriet_enabled`, fail-open) then `SafetyChecker::check` gating with existing confirm-cancel semantics, then prompt `[lens] Run \`<cmd>\`? [y/N]: ` via `confirm_stdin`; on confirm execute with `execute_shell_with_env_and_theme` (or `capture_shell_with_env`), record the redacted command in SQLite via `db.record_command` + `db.prune`, update `last_exit`; add unit tests for any new pure helper (e.g. prompt formatting).
* 8559a42 feat(flow): T2 — Wire the parser into the REPL streaming path in `src/repl.rs`: in `run_ai_stream`, hold back streamed output that could be the start of an `<action` tag (buffer-and-flush heuristic) so the raw tag is never printed, and after streaming completes parse the full response with `action::parse_action`, returning the parsed `Option<Action>` from `handle_gpt` (adjust `handle_gpt`/`dispatch_line` call sites in `src/repl.rs` accordingly; keep `/gpt` slash path in `src/commands.rs` compiling via a thin wrapper if needed).
* c3923da feat(flow): T1 — Add new module `src/action.rs` with `pub enum ActionKind { Cmd, Goal, Flow, FlowAnalyze }` (from `type` attr string), `pub struct Action { kind, payload }`, `pub fn parse_action(text: &str) -> Option<Action>` (finds first well-formed `<action type="...">payload</action>`, trims payload, rejects empty payload and unknown types), and `pub fn strip_action(text: &str) -> String` (removes the raw tag, leaving surrounding text); register `mod action;` in `src/main.rs`; include unit tests: valid tags for all 4 types, missing tag, extra whitespace, multiline payload, invalid/unknown type, unclosed tag, multiple tags (first wins).
* c11b854 chore(flow): complete remaining changes
* 12d82e3 feat(flow): T2 — Add unit tests in the existing `mod tests` of `src/repl.rs` covering prompt generation and tag-format expectations: assert the generated prompt contains each of the four exact tag specifications (`<action type="cmd">`, `<action type="goal">`, `<action type="flow">`, `<action type="flow_analyze">`), the no-defensive-explanations rule, the one-sentence/one-tag rule, and the Italian + English few-shot examples; add a format check that every `<action ...>` example in the prompt uses one of the four allowed `type` values and is properly closed.
* ddcacc4 feat(flow): T1 — Extract the ask-mode system prompt from `handle_gpt` into a new pure `pub fn build_ask_system_prompt(os, cwd_ctx, file_ctx, sapiens_facts) -> String` in `src/repl.rs` and rewrite its content: keep the existing grounding rules, add the strict prohibition on defensive explanations about missing piped output or tool-execution limits, require at most ONE short sentence followed by exactly ONE structured tag (`cmd` / `goal` / `flow` / `flow_analyze` with the exact semantics above), and add few-shot examples for Italian and English imperative queries (e.g. `fai git pull da github` → `<action type="cmd">git pull</action>`, `run the tests` → `<action type="flow">run the test suite and fix failures</action>`). `handle_gpt` must call the new function with identical arguments as before.
* 72720a8 ci: add GitHub CI/release workflows and align Makefile SemVer targets
* bd6f225 chore(flow): complete remaining changes
* a403970 feat(flow): T6 — Rewrite `CONTEXT.md` (replace-don't-append, <100 lines, <2000 tokens): fix CLI subcommand list (`ask --daemon/--goal`, `goal --resume`, `goals`, `daemon --stop`, `history`, `config`, `setup`, `version`, `doctor --json`, `exec`, REPL default); correct `ai.rs` description to unified OpenAI-compatible SSE client with provider presets; add typed tools (`normalize_tool_name`, `resolve_within_workspace`, SSH host tools) and `sapiens` helpers to module map/helpers; keep verified invariants (workspace confinement, dual Harriet+SafetyChecker gating, redaction-before-persist, fail-open bridge, FTS5 history, grounded AI); add "Active ADRs" index listing 002–008 with one-line summaries and noting 001 as superseded; then run `flow context check` and confirm no app code touched
* 120bb1d feat(flow): T5 — Create ADR-008 documenting the optional Sapiens memory integration: opt-in HTTP client (`sapiens_url`/`sapiens_token` config), canonical facts injected into AI system prompts via `format_canonical_facts_prompt`, proposal/decision flow; sections Status, Date, Context, Decision, Consequences, Scope/Files
* a9c0e7a feat(flow): T4 — Create ADR-007 documenting the workspace-confined typed tool layer and budgeted goal loop: `tools::normalize_tool_name` alias mapping, `resolve_within_workspace` path confinement, `execute_tool` dispatch, Harriet/SafetyChecker gating of `run_command`; goal loop `run_goal`/`resume_goal` with `~/.lens/goals.json` persistence and grounded system prompts; sections Status, Date, Context, Decision, Consequences, Scope/Files
* b275beb feat(flow): T3 — Create ADR-006 documenting the Unix-socket daemon: `~/.lens/lens-rust.sock`, line-delimited JSON RPC (`DaemonRequest::Ping/Ask/Goal`), `--stop` with PID-alive + `pid_is_lens` comm checks to guard PID reuse, `cleanup_stale_daemon_files`; sections Status, Date, Context, Decision, Consequences, Scope/Files
* 58b2a21 feat(flow): T2 — Create ADR-005 documenting the unified OpenAI-compatible provider layer: single `stream_chat`/`list_models` SSE client in `src/ai.rs` hitting `{endpoint}/chat/completions`, provider presets resolved via `config::default_endpoint`/`resolve_endpoint`/`resolve_api_key`, 120s idle-timeout streaming, `parse_openai_sse_data`; sections Status, Date, Context, Decision, Consequences, Scope/Files
* 11f7224 feat(flow): T1 — Update ADR-002 (`002-native-rust-inline-terminal.md`) so provider list matches code (OpenAI-compatible presets only: ollama, omlx, opencode, openai, gemini, openrouter — drop native Anthropic claim) and Scope/Files module list includes `colorize.rs`, `theme.rs`, `ui.rs`, `setup.rs`; keep Status/Date sections intact
* 0f42538 chore(flow): add commented guardrails and local picot-upload note

## [1.7.1] (2026-12-24)

* ff1756b chore(flow): complete remaining changes
* 8a7d1fa feat(flow): T5 — Add Scenario 4 tests: in a `tempfile` dir with a `PLAN.md` containing `- [ ]` tasks, resume/continue queries (`riprendi`, `continua`, `resume`, `continue?`) yield `FastPath::FlowLoop`; with only `- [x]` tasks or no `PLAN.md` they yield `None`; plus edge cases (multiline payloads, extra whitespace, negative fast-path queries that must reach the LLM).
* 75c71f0 feat(flow): T4 — Add Scenario 3 tests: `action::parse_action` cleanly parses valid `goal`/`flow`/`flow_analyze` payloads (incl. multiline + extra whitespace), `strip_action` removes raw tags from displayed output, and malformed/unknown tags (`type="delete"`, missing attr, unclosed, empty payload) return `None` with text left unchanged (nothing executes).
* 885af78 feat(flow): T3 — Add Scenario 2 tests: `harriet::parse_tool_eval_json` block JSON → `HarrietDecision::Block(reason)`, malformed JSON → `Pass` (fail-open), `SafetyChecker::load_default().check` hits `rm -rf /` / `git push --force` but not safe commands, and e2e a risky `?run …` query is gated/cancelled before any execution (no side effect, no history entry).
* c11d393 feat(flow): T2 — Create `tests/magic_actions.rs` with shared helpers (temp dir + `LENS_HOME` isolation, binary runner with piped stdin) and Scenario 1 tests: `match_fast_path("fai git pull da github")` / `("run git status")` yield `FastPath::Cmd`, negative queries yield `None`, `cmd_action_prompt` text, and e2e decline (`n` → "Action cancelled.", nothing recorded) vs confirm (`y` → executed and visible via `lens history`).
* e208c9e feat(flow): T1 — Add `src/lib.rs` declaring every existing module as `pub mod` (additive only; `src/main.rs` untouched) so `tests/` can `use lens::…`.
* 494bfa2 chore(flow): complete remaining changes
* ffda2ce feat(flow): T3 — Integrate the FlowLoop fast path in the same `?` branch of `src/repl.rs`: on `FastPath::FlowLoop`, suggest `flow loop` through the existing confirmation prompt (reuse `spawn_bg_action` with `flow_action_prompt()`-style prompt and command `flow loop`), then return without calling the LLM; unmatched queries still fall through to `handle_gpt`. Add/adjust a small REPL-level test if one exists for dispatch, otherwise rely on T1 unit tests.
* a8be99c feat(flow): T2 — Integrate the Cmd fast path into the `?` branch of `dispatch_line` in `src/repl.rs`: before calling `handle_gpt`, call `fastpath::match_fast_path`; on `FastPath::Cmd(cmd)` build a `crate::action::Action { kind: ActionKind::Cmd, payload: cmd }` and route it through the existing `maybe_run_cmd_action` (harriet + safety + confirmation), printing the query echo consistent with `handle_gpt`; on `None` (or non-Cmd) fall through to the current `handle_gpt` path unchanged.
* 912c4dc feat(flow): T1 — Create `src/fastpath.rs` with the pure fast-path matcher and unit tests: `pub enum FastPath { Cmd(String), FlowLoop }` and `pub fn match_fast_path(query: &str, cwd: &Path) -> Option<FastPath>` — (a) Cmd path: lowercase/trim the query, strip a trailing `?`, match an explicit IT/EN imperative prefix list (`fai`, `esegui`, `lancia`, `controlla`, `esegui il comando`, `run`, `execute`, `check`, `start`, …) followed by the remaining shell command, returning `Cmd(payload)`; (b) FlowLoop path: match resume/continue keywords (`riprendi`, `continua`, `resume`, `continue`) and, only when `cwd/PLAN.md` exists and contains a `- [ ]` line, return `FlowLoop`; anything else returns `None`. Register `mod fastpath;` in `src/main.rs`. Tests: positive matches for each prefix/keyword, negative matches (plain questions, unknown verbs, `PLAN.md` absent, `PLAN.md` with only `- [x]`, resume keyword without PLAN.md) all returning `None`.
* af62cb3 chore(flow): complete remaining changes
* e48aefd feat(flow): T5 — Implement `flow` and `flow_analyze` action handling in `src/repl.rs`: prompt `[lens] Start flow in background (/bg)? [y/N]: ` / `[lens] Run flow analyze? [y/N]: `; on confirm launch `tasks.spawn(&format!("flow \"{}\"", payload), cwd, &cfg.default_shell)` (and `flow analyze "<payload>"` for `flow_analyze`) with the same safety-check + cancel pattern as `/bg` in `src/commands.rs`, printing the started task id.
* 92a289d feat(flow): T4 — Implement `goal` action handling in `src/repl.rs`: prompt `[lens] Start /goal? [y/N]: `; on confirm call `goal::run_goal(rt, cfg, payload, cwd, safety)` (mirroring the `/goal` handler in `src/commands.rs`); on decline print a dimmed cancellation note.
* 43a276d feat(flow): T3 — Implement `cmd` action handling in `src/repl.rs`: when `handle_gpt` extracted a `Cmd` action, run `harriet::eval_tool("Bash", ...)` (if `cfg.harriet_enabled`, fail-open) then `SafetyChecker::check` gating with existing confirm-cancel semantics, then prompt `[lens] Run \`<cmd>\`? [y/N]: ` via `confirm_stdin`; on confirm execute with `execute_shell_with_env_and_theme` (or `capture_shell_with_env`), record the redacted command in SQLite via `db.record_command` + `db.prune`, update `last_exit`; add unit tests for any new pure helper (e.g. prompt formatting).
* 8559a42 feat(flow): T2 — Wire the parser into the REPL streaming path in `src/repl.rs`: in `run_ai_stream`, hold back streamed output that could be the start of an `<action` tag (buffer-and-flush heuristic) so the raw tag is never printed, and after streaming completes parse the full response with `action::parse_action`, returning the parsed `Option<Action>` from `handle_gpt` (adjust `handle_gpt`/`dispatch_line` call sites in `src/repl.rs` accordingly; keep `/gpt` slash path in `src/commands.rs` compiling via a thin wrapper if needed).
* c3923da feat(flow): T1 — Add new module `src/action.rs` with `pub enum ActionKind { Cmd, Goal, Flow, FlowAnalyze }` (from `type` attr string), `pub struct Action { kind, payload }`, `pub fn parse_action(text: &str) -> Option<Action>` (finds first well-formed `<action type="...">payload</action>`, trims payload, rejects empty payload and unknown types), and `pub fn strip_action(text: &str) -> String` (removes the raw tag, leaving surrounding text); register `mod action;` in `src/main.rs`; include unit tests: valid tags for all 4 types, missing tag, extra whitespace, multiline payload, invalid/unknown type, unclosed tag, multiple tags (first wins).
* c11b854 chore(flow): complete remaining changes
* 12d82e3 feat(flow): T2 — Add unit tests in the existing `mod tests` of `src/repl.rs` covering prompt generation and tag-format expectations: assert the generated prompt contains each of the four exact tag specifications (`<action type="cmd">`, `<action type="goal">`, `<action type="flow">`, `<action type="flow_analyze">`), the no-defensive-explanations rule, the one-sentence/one-tag rule, and the Italian + English few-shot examples; add a format check that every `<action ...>` example in the prompt uses one of the four allowed `type` values and is properly closed.
* ddcacc4 feat(flow): T1 — Extract the ask-mode system prompt from `handle_gpt` into a new pure `pub fn build_ask_system_prompt(os, cwd_ctx, file_ctx, sapiens_facts) -> String` in `src/repl.rs` and rewrite its content: keep the existing grounding rules, add the strict prohibition on defensive explanations about missing piped output or tool-execution limits, require at most ONE short sentence followed by exactly ONE structured tag (`cmd` / `goal` / `flow` / `flow_analyze` with the exact semantics above), and add few-shot examples for Italian and English imperative queries (e.g. `fai git pull da github` → `<action type="cmd">git pull</action>`, `run the tests` → `<action type="flow">run the test suite and fix failures</action>`). `handle_gpt` must call the new function with identical arguments as before.
* 72720a8 ci: add GitHub CI/release workflows and align Makefile SemVer targets
* bd6f225 chore(flow): complete remaining changes
* a403970 feat(flow): T6 — Rewrite `CONTEXT.md` (replace-don't-append, <100 lines, <2000 tokens): fix CLI subcommand list (`ask --daemon/--goal`, `goal --resume`, `goals`, `daemon --stop`, `history`, `config`, `setup`, `version`, `doctor --json`, `exec`, REPL default); correct `ai.rs` description to unified OpenAI-compatible SSE client with provider presets; add typed tools (`normalize_tool_name`, `resolve_within_workspace`, SSH host tools) and `sapiens` helpers to module map/helpers; keep verified invariants (workspace confinement, dual Harriet+SafetyChecker gating, redaction-before-persist, fail-open bridge, FTS5 history, grounded AI); add "Active ADRs" index listing 002–008 with one-line summaries and noting 001 as superseded; then run `flow context check` and confirm no app code touched
* 120bb1d feat(flow): T5 — Create ADR-008 documenting the optional Sapiens memory integration: opt-in HTTP client (`sapiens_url`/`sapiens_token` config), canonical facts injected into AI system prompts via `format_canonical_facts_prompt`, proposal/decision flow; sections Status, Date, Context, Decision, Consequences, Scope/Files
* a9c0e7a feat(flow): T4 — Create ADR-007 documenting the workspace-confined typed tool layer and budgeted goal loop: `tools::normalize_tool_name` alias mapping, `resolve_within_workspace` path confinement, `execute_tool` dispatch, Harriet/SafetyChecker gating of `run_command`; goal loop `run_goal`/`resume_goal` with `~/.lens/goals.json` persistence and grounded system prompts; sections Status, Date, Context, Decision, Consequences, Scope/Files
* b275beb feat(flow): T3 — Create ADR-006 documenting the Unix-socket daemon: `~/.lens/lens-rust.sock`, line-delimited JSON RPC (`DaemonRequest::Ping/Ask/Goal`), `--stop` with PID-alive + `pid_is_lens` comm checks to guard PID reuse, `cleanup_stale_daemon_files`; sections Status, Date, Context, Decision, Consequences, Scope/Files
* 58b2a21 feat(flow): T2 — Create ADR-005 documenting the unified OpenAI-compatible provider layer: single `stream_chat`/`list_models` SSE client in `src/ai.rs` hitting `{endpoint}/chat/completions`, provider presets resolved via `config::default_endpoint`/`resolve_endpoint`/`resolve_api_key`, 120s idle-timeout streaming, `parse_openai_sse_data`; sections Status, Date, Context, Decision, Consequences, Scope/Files
* 11f7224 feat(flow): T1 — Update ADR-002 (`002-native-rust-inline-terminal.md`) so provider list matches code (OpenAI-compatible presets only: ollama, omlx, opencode, openai, gemini, openrouter — drop native Anthropic claim) and Scope/Files module list includes `colorize.rs`, `theme.rs`, `ui.rs`, `setup.rs`; keep Status/Date sections intact
* 0f42538 chore(flow): add commented guardrails and local picot-upload note

## [1.7.0] - 2026-12-20

- Release v1.7.0

## [1.6.0] - 2026-12-17

- Release v1.6.0

## [1.5.0] - 2026-12-17

- Release v1.5.0

## [1.4.2] - 2026-12-17

- Release v1.4.2

## [1.4.1] (2026-12-17)

* 71e14b7 chore(flow): complete remaining changes
* 6968ca4 feat(flow): T5 — Full verification gate: formatting, lint, and complete test suite.
* 06cc5c6 feat(flow): T4 — Update `## 11. Implementation Status` sections in `AGENTS.md` and `README.md` with today's entry describing the daemon hardening and new tests.
* c7cce90 feat(flow): T2 — Harden daemon startup: safely remove stale socket/PID files when the recorded PID is dead or not a lens process (bind-time cleanup), keeping current bind semantics.
* cd23191 feat(flow): T1 — Add PID liveness/identity helpers in `src/daemon.rs` (e.g. `pid_alive(pid)`, `pid_is_lens(pid)` via `kill(pid, 0)` + process-name check) and use them in the stop path before `SIGTERM`; report stale state instead of signaling non-lens PIDs.
* 69303ee fix(hardening): warn on bad safety regex, redact JWT/URL/PEM, atomic goals.json, per-chunk AI timeout
* 8377c72 chore(flow): complete remaining changes
* 484b563 feat(flow): T9 — Write the review — consolidate T1–T8 findings into `docs/ARCHITECTURE-REVIEW.md`: module map, top risks ranked (safety fail-open, god modules, error handling), test-coverage gaps, prioritized recommendations; then run full suite as final gate
* c546d72 feat(flow): T8 — Dependency & toolchain review — `Cargo.toml` feature flags (rustls, bundled sqlite, no async trait deps), `Makefile` targets, `scripts/verify-docs.py`, CI workflow; note missing `thiserror`/`tracing`/secrets-crate tradeoffs
* f89d979 feat(flow): T3 — Audit the safety/policy chain — `safety.rs` regex rules + `redact_secrets`, `harriet.rs` fail-open bridge, and how `tools.rs` gates `run_command`/`fs.apply_patch`; flag fail-open vs fail-closed risks
* b868a15 feat(flow): T1 — Map CLI surface and entry points — analyze `src/main.rs` subcommand dispatch, `Docs` claim vs. code drift (`docs/ARCHITECTURE.md` vs actual modules), and where runtime setup (tokio, config, safety) happens

## [1.4.0] (2026-12-03)

* 4ad0d37 feat: integrate Sapiens deterministic canonical facts in /sapiens and REPL prompts

## [1.3.0] (2026-11-30)

* 258e630 feat: add selectable color themes and /theme command

## [1.2.1] (2026-11-30)

* release v1.2.1

## [1.2.0] (2026-11-30)

* 888455e ci: add multi-platform Linux and macOS build and package workflow for Gitea
* 23766c0 fix: harden multi-terminal concurrency (SQLite busy_timeout, append_history, per-PID /edit and goal IDs)
* b534b76 feat: add export/unset, cmd | ? pipe, /copy, /edit, /doctor, smart Tab completion, fs.write_file, timeouts, and live daemon reload
* b83becb style: redesign prompt with ◈, dirty git indicator, (⚙N) bg badge, and path last

## [1.1.0] (2026-11-30)

* cb0b1a5 chore: sanitize private hostnames and usernames from source and docs
* 8d2450e build: add lint and dev targets, unify release-* rules, and fix clippy warnings
* 79f676e feat: auto-attach mentioned workspace files to ? and lens ask prompts
* 10d6a32 fix: emit DECRST 1007 at REPL startup to prevent scroll-to-arrow translation
* 8f67499 style: group /settings into 4 colored categories with consistent key prefixes
* acc75a0 style: rename api_keys label to llm_api_keys in /settings
* 8ee5dc3 feat: categorize LLM settings with llm_ prefix (llm_provider, llm_model, llm_endpoint)
* da6d455 feat: support all config keys in /config set and Tab completion
* 16c38ba style: improve /help visual hierarchy with colored sections, yellow args, and dimmed descriptions
* de08778 docs: document version, /version, ls colorization, and split architecture

## [1.0.1] (2026-11-30)

* 75606bc fix: keep version and /version output concise without help hints
* efd6914 feat: add lens version CLI subcommand and /version REPL banner command
* 7a0fa09 refactor: unify AI client on single OpenAI-compatible protocol with OpenRouter/oMLX/custom presets
* b049962 feat: add file-type and permission colorization for ls output

## [1.0.0] (2026-11-29)

* 5887df0 refactor: add HTTP timeouts, Ctrl+C AI abort, Harriet fast-path, exit propagation, and split repl.rs
* 560f0b3 build: add Semantic Versioning bump script, Makefile targets, and Rust CI/release workflow
* f2eb748 feat: add /kill <id>, /goal --resume <id>, and git/project context for AI
* 51fe965 feat: add multi-turn AI memory, !! rerun, smart Tab completion, and setup model discovery
* d7c90de feat: add interactive lens setup wizard (CLI and /setup REPL)
* d6e930e docs: translate User Manual and docs index to English
* 7274978 docs: add User Manual and update Architecture and README
* 6cbdda3 feat: record ?, /gpt, and /nl AI queries in lens.db with [#id] and /rerun support
* 53399f3 feat!: replace legacy Node/Ink TUI with native Rust Lens and update docs
* 6bc0ecc feat(rust): polish inline UI (syntax highlight, banner, categorized help, aligned history)
* 1cd1926 feat(rust): print [#id] after shell commands and support !<id> rerun shortcut
* e73f244 chore(rust): hide internal cd builtin from /help output
* 3dc43eb feat(rust): expand /config (/settings), /config set, and / help shortcut
* 5a62c28 feat(rust): integrate Harriet deterministic policy engine via harriet CLI
* fa1d42a feat(rust): port Ambros smart history (redacting, filters, /rerun, /stats, prune)
* e544f78 feat(rust): add daemon --stop, ask --goal, goal history, /bg tasks, and REPL shortcuts
* 7e8d926 feat(rust): add fs/test/ssh tools, sapiens write workflow, and /nl auto-routing
* 0f95645 fix(rust): inject observed CWD entries into /gpt and lens ask context
* b8d1ceb feat(rust): add tab completion, history hints, git branch prompt, /alias, ANSI markdown, and more tools
* 6be5780 fix(rust): clarify empty git.status output and add 1-step repeat repair hint in /goal
* 45cc211 fix(rust): point omlx default endpoint to parmenide:8001/v1
* 1650f0f fix(rust): use parmenide:8000/v1 as default omlx endpoint
* 6bb642f build(rust): add Makefile for build, test, and cargo install
* 4e780c2 feat(rust): add native Rust inline terminal edition (Phases 0-4)
* f0c56af chore: stabilize lens v2.0.0 baseline (agent runtime, harriet engine, sapiens, specs, 330 tests)
* 2a8755b fix: live oMLX validation — AI SDK v7 instructions, wall-time, daemon apiKeys
* 463cbf9 feat: harness integration — goal executor, policy gate, harness-based fix, progress state, daemon orchestrator
* 53bb92f test: handler tests + loadPluginsFromDisk tests
* 4e580c5 refactor: commandHandler extraction, store slicing, tests, fixes
* d2f75d6 fix: dispatchCommand preserves result on undefined return
* 0904486 fix: remove GitHub references, migrate to Gitea on fermat

## [0.1.0] (2026-11-29)

### Features

* Native Rust inline terminal replacement (`Cargo.toml`, `src/*.rs`) with multi-provider SSE streaming, `/goal` + `--resume`, SQLite FTS5 smart history (`[#id · ms]`, redacting, `/rerun`, `!<id>`, `!!`, `/stats`), `/bg` / `/tasks` / `/output` / `/kill`, Harriet CLI policy bridge, Sapiens memory workflow, `/nl` auto-routing, `lens setup`, and Unix-socket daemon.

## [1.2.1](https://github.com/gi4nks/lens/compare/v1.2.0...v1.2.1) (2026-03-23)


### Bug Fixes

* escape quotes in AliasView to satisfy react/no-unescaped-entities ([a7904ec](https://github.com/gi4nks/lens/commit/a7904ec42b570b789b78db88ed691bf84573775c))

# [1.2.0](https://github.com/gi4nks/lens/compare/v1.1.0...v1.2.0) (2026-03-23)


### Features

* add background tasks, alias TUI, and /quit command ([8f6172f](https://github.com/gi4nks/lens/commit/8f6172f93adad7c601ea2e083ee20b1a8e11a193))

# [1.1.0](https://github.com/gi4nks/lens/compare/v1.0.1...v1.1.0) (2026-03-22)


### Features

* add /output command to browse command output from DB ([1ba0260](https://github.com/gi4nks/lens/commit/1ba0260cfd275ee0b3b15fc3695b537b1fb4690e))
* add SQLite persistence layer for command history ([91f088d](https://github.com/gi4nks/lens/commit/91f088d9521761aa39c203a346ac96397d387bf4))
* command-aware output renderer with file type colors ([69474a8](https://github.com/gi4nks/lens/commit/69474a8954c16db0b96eda0d61fb4dd0c24767f1))
* interactive shell improvements and OSC header bug fix ([695e878](https://github.com/gi4nks/lens/commit/695e878612bf9c55a078d4750ee5e8edf9f24313))

## [1.0.1](https://github.com/gi4nks/lens/compare/v1.0.0...v1.0.1) (2026-03-22)


### Bug Fixes

* use --force in Makefile install target to overwrite existing binary ([0e84f85](https://github.com/gi4nks/lens/commit/0e84f85216ede7a95f26a69ac427aab030726c13))

# 1.0.0 (2026-03-22)


### Bug Fixes

* add packages permission and build step to release workflow ([a34e136](https://github.com/gi4nks/lens/commit/a34e136c02a8ae618c3109cd327d3b4659890812))
* repair package.json syntax error ([5ee198b](https://github.com/gi4nks/lens/commit/5ee198b79e6859a4135cf8170fdf3af463ad2420))


### Features

* add quick tips section to README ([6069127](https://github.com/gi4nks/lens/commit/6069127d6a12d513e49232d53eed926851893ca7))
* initial commit with lens shell core, ignore tool-generated files, and remove ConfigMigrator ([61b73e9](https://github.com/gi4nks/lens/commit/61b73e974924b9fe2fd44b64e1d9d81fc7f99d31))

# [1.1.0](https://github.com/gi4nks/lens/compare/v1.0.0...v1.1.0) (2026-03-22)


### Bug Fixes

* add packages permission and build step to release workflow ([a34e136](https://github.com/gi4nks/lens/commit/a34e136c02a8ae618c3109cd327d3b4659890812))
* repair package.json syntax error ([5ee198b](https://github.com/gi4nks/lens/commit/5ee198b79e6859a4135cf8170fdf3af463ad2420))


### Features

* add quick tips section to README ([6069127](https://github.com/gi4nks/lens/commit/6069127d6a12d513e49232d53eed926851893ca7))

## [1.1.1](https://github.com/gi4nks/lens/compare/v1.1.0...v1.1.1) (2026-03-22)


### Bug Fixes

* add packages permission and build step to release workflow ([48123fc](https://github.com/gi4nks/lens/commit/48123fc629736bbfeca1cc2eef9585861d1e7dd3))

# [1.1.0](https://github.com/gi4nks/lens/compare/v1.0.0...v1.1.0) (2026-03-22)


### Bug Fixes

* repair package.json syntax error ([186e6ac](https://github.com/gi4nks/lens/commit/186e6aca7ba3fd2ba2a9c8285cfa9adad6f5c7d9))


### Features

* add quick tips section to README ([b1629f5](https://github.com/gi4nks/lens/commit/b1629f53e3f911500418af0739b7fc89f2a3cd14))

# Changelog

All notable changes to this project will be documented in this file.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.0.0] - 2026-03-21

### Added
- **Multi-Shell Support**: Full support for Bash and Fish (in addition to Zsh) for tracking CWD and exit codes.
- **Seamless Fix**: Automatic correction of failed commands using AI with quick key `F`.
- **New Theme System**: Dynamic themes (`Ocean`, `Forest`, `Sunset`) affecting the entire interface.
- **TUI Configurator**: Unified configuration dashboard on a single page for quick settings.
- **Slash Commands**: Quick commands `/model`, `/theme`, `/provider` for immediate configuration without menus.
- **Semantic Versioning**: Infrastructure for versioning and display in the header.

### Fixed
- **UI Bug (Tab Cycling)**: Fixed the issue that reset the suggestions selection during Tab completion.
- **Orchestration Engine Robustness**: Improved parsing of multi-step AI plans with JSON and Markdown support.

### Security
- **Safety Checker**: Advanced protection against dangerous commands (rm -rf, etc.) with confirmation prompt.
