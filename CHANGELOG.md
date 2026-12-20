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
