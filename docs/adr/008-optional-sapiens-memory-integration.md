# ADR-008: Optional Sapiens memory integration

## Status
Accepted

## Date
2026-12-23

## Context
Lens should be able to use a user's personal memory store (the external
Sapiens service) without making it a hard dependency. The integration must be
opt-in (disabled unless a URL is configured), must never print or persist the
auth token in plain output, and verified canonical facts should ground the
assistant's answers so the model never invents personal facts. Writes to the
memory store should require explicit human approval rather than happening
implicitly.

## Decision
`src/sapiens.rs` implements a small, opt-in HTTP client over the Sapiens REST
API, using a shared `reqwest::Client` (5s connect / 15s total timeout):

- Configuration is resolved by `resolve_sapiens_url` / `resolve_sapiens_token`
  from `LensConfig` fields `sapiens_url`, `sapiens_scope`, `sapiens_token`
  (`~/.lens/config.json`), falling back to the `SAPIENS_URL` / `SAPIENS_TOKEN`
  environment variables. With no URL configured, every call is a no-op or an
  explicit "not configured" error — the feature is off by default. Scope
  defaults to `personal`.
- All requests go through `send_sapiens_json`, which attaches
  `Bearer` auth only when a token is present; the token is never logged.
- Read paths: `health_check` (`GET /live`), `query_sapiens`
  (`POST /v1/memories/search` or `/v1/documents/search`, limit 5),
  `get_canonical_facts` (`GET /v1/facts/canonical`, with optional key filter
  and `alwaysIncludeOnly=true` via `canonical_facts_path`).
- Proposal/decision flow: `propose_memory` (`POST
  /v1/memories/proposals`) creates a proposal; `list_proposals` lists them;
  `decide_proposal` posts `confirm`/`reject` to
  `/v1/memories/proposals/{id}/{confirm|reject}`. `proposal_decision_path`
  validates the id (no empty, no path separators) and the decision verb.
- Canonical fact management: `set_canonical_fact` (`PUT
  /v1/facts/canonical/{key}`, `alwaysInclude: true`) and
  `delete_canonical_fact` (`DELETE`), with key validation rejecting empty or
  slash-containing keys.
- Prompt grounding: `format_canonical_facts_prompt` fetches always-include
  canonical facts and renders them as a sorted, verbatim block headed
  "[Sapiens Verified Canonical Facts (verbatim; never invent missing personal
  facts)]". `handle_gpt` in `src/repl.rs` injects this block into the system
  prompt alongside cwd/file context; when Sapiens is unconfigured or the
  fetch fails it returns an empty string, so the prompt is unchanged.
- User surface: the `/sapiens` slash command in `src/commands.rs`
  (`url`, `scope`, `test`, `search`, `documents`, `remember`, `proposals`,
  `confirm`, `reject`, `facts`, `fact-set`, `fact-del`), plus a `sapiens`
  section in `lens doctor` (and `doctor --json`).

## Consequences
- Zero footprint when unused: no URL means no requests, empty prompt
  injection, and `doctor` reports `unconfigured`.
- Secrets stay out of output and config dumps; the token comes from config or
  `SAPIENS_TOKEN` and is only used as a Bearer header.
- Grounding the system prompt with verbatim canonical facts reduces
  hallucinated personal facts; failures degrade silently to the ungrounded
  prompt.
- Memory writes are explicit user actions (`remember` + `confirm`/`reject`),
  never automatic; proposal ids are validated to prevent path injection.
- The synchronous prompt injection blocks the tokio runtime briefly
  (`block_on`) per REPL turn, an accepted trade-off for simplicity.

## Scope/Files
- `src/sapiens.rs` (`resolve_sapiens_url`, `resolve_sapiens_token`,
  `health_check`, `query_sapiens`, `propose_memory`, `list_proposals`,
  `decide_proposal`, `proposal_decision_path`, `canonical_facts_path`,
  `get_canonical_facts`, `set_canonical_fact`, `delete_canonical_fact`,
  `format_canonical_facts_prompt`)
- `src/repl.rs` (`handle_gpt` system-prompt injection of canonical facts)
- `src/commands.rs` (`/sapiens` subcommands, `doctor` `sapiens` check)
- `src/config.rs` (`sapiens_url`, `sapiens_scope`, `sapiens_token` fields)