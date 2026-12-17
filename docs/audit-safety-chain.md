# T3 Audit — Safety/Policy Chain (safety.rs · harriet.rs · tools.rs)

Date: 2026-12-16 · Auditor: senior-architect review pass

## 1. `src/safety.rs` — builtin regex rules + `redact_secrets`

### Design posture
The `SafetyChecker` is a **blocklist UX gate, not a security boundary**. 9 builtin
regexes cover the classic footguns (`rm -rf /`, `mkfs`, `dd of=/dev/`, fork bomb,
`chmod -R 777 /`, curl|sh, force-push, hard reset, SQL DROP).

### Fail-open risks
- **Silent rule drop (medium):** in `load()`, both builtin and custom rules are
  compiled with `if let Ok(regex) = ...`. A malformed regex (builtin typo or bad
  `~/.lens_safety.json` entry) is silently skipped — the chain weakens with **no
  warning and no log**. A fully malformed custom JSON file is also silently ignored.
- **Blocklist bypass by design (expected, documented):** trivially evadable via
  flag reordering (`rm -r -f /` does not match the combined-flag rule),
  `find -delete`, `xargs rm`, base64/`bash -c` indirection, aliases, or `sh -c`
  nesting. The regex only ever sees the top-level string.
- **Redaction coverage gaps (medium):** `redact_secrets` only knows vendor-prefixed
  tokens (sk-, gh[pousr]_, AKIA, AIza, Slack hooks, Bearer, keyword=value). It
  misses: AWS secret access keys (40-char base64 without prefix), bare JWTs,
  `https://user:pass@host` URLs, private-key bodies (unlike the TS edition's
  contextual redactor). Anything not matched is stored verbatim in history.

### Fail-closed (good)
- `confirm_stdin` returns `false` on any stdin read error → declined.
- Default answer is `[y/N]` → EOF/garbage declines.

## 2. `src/harriet.rs` — external policy bridge

### Fail-open risks (this is the weakest link — every failure path passes)
- **Binary missing → `Pass`** (`harriet_binary()` returns `None` ⇒ `eval_tool`/`eval_turn` pass).
- **Spawn failure → `Pass`**.
- **Nonzero exit → `Pass`**: if Harriet itself crashes or fails to load policy,
  the decision is `Pass`. A broken policy install silently disables all gating.
- **Unparseable JSON → `Pass`** in both `parse_tool_eval_json` and `parse_turn_eval_json`.
- **Unknown decision strings pass:** only literal `"block"` blocks; e.g. a future
  `"deny"`/`"error"` decision would be treated as `Pass`. Same for turn eval,
  which blocks only on `gate_deny`/`block` kinds.
- **Trivial-readonly bypass (medium):** `is_trivial_readonly_command` short-circuits
  Harriet entirely for `ls/pwd/echo/cat/head/tail/wc/which/whoami/date` and
  `git status|log|diff|branch|show`. This is safe for `ls`, but `cat`, `head`,
  `tail` can read **any path** (e.g. `cat ~/.ssh/id_rsa`) with zero policy
  evaluation — the "readonly" label only guarantees no mutation, not confidentiality.
- Shell metacharacter exclusion (`|`, `&&`, `>`, `` ` ``, `$(` …) before the bypass
  is correct, though it does not exclude newlines (a multi-line command like
  `ls\nrm -rf x` would still be classified trivial if it starts with `ls`).

### Fail-closed (good)
- The bypass check itself is conservative (any pipe/redirect/chaining defeats it).
- `run_doctor` propagates errors as `Result`.

## 3. `src/tools.rs` — tool gating for `run_command` / `fs.apply_patch`

### `run_command` (chain: Harriet → SafetyChecker → confirm → `sh -c`, 30s timeout)
- Order is correct: policy first, then builtin regexes, then an explicit
  confirmation for **every** command (even non-flagged ones, `[goal] Run ...?`).
- Safety hit ⇒ one `y` executes the flagged command; default is decline.
- **Fail-open inherited from Harriet** (see §2): a missing/broken Harriet binary
  means the only remaining gate is the 9-regex blocklist + human confirm.
- **Output not redacted here:** tool output is returned verbatim; `redact_secrets`
  must be applied by the caller/history layer. If a caller persists `ToolOutput`
  without redaction, secrets in command output leak to storage (flag for `repl.rs`
  call sites).
- `run_with_timeout` kills only the direct child, not its process group —
  grandchildren of `sh -c` survive a timeout.
- Empty successful output renders as `"(working tree clean)"` regardless of the
  command — misleading cosmetic, not a safety issue.

### `fs.apply_patch` (chain: workspace resolve → Harriet("Edit") → unique-match → confirm)
- Strongest gate in the file: canonicalized workspace confinement
  (`resolve_within_workspace`: canonicalize both sides + `starts_with`),
  exact-1-match precondition (fail-closed on ambiguity), and default-decline
  confirm. Note `resolve_within_workspace` canonicalizes the target, so
  symlinks inside the workspace resolving outside are correctly rejected.
- Minor TOCTOU: file is read for the match check, then written after the confirm
  without re-verifying the content hash (low practical risk, worth a comment).
- Harriet `eval_tool("Edit", ...)` is fail-open like all Harriet paths (§2), but
  the builtin gates are strong enough that this is the right trade-off.

### Other write paths
- **`fs.write_file` inconsistency (medium):** it does **not** use
  `resolve_within_workspace`; it uses a naive string check
  (`path.contains("..") || is_absolute()`) plus `cwd.join(path)`. An
  intermediate directory that is a symlink pointing outside the workspace
  **escapes confinement**, and `create_dir_all` will happily create outside
  targets. Should be migrated to `resolve_within_workspace` (which requires the
  parent to exist, or canonicalize the parent).
- `test.run`: manifest-pinned fixed commands (`cargo/npm/go test`), confirm,
  120s timeout — good.
- `ssh.inspect_host`: host alias validation, 3 fixed remote commands,
  `BatchMode` + `StrictHostKeyChecking=yes` + forwarding disabled — good;
  no Harriet eval, but fixed-argument design makes injection impossible.

## 4. Summary of flagged risks (priority order)

| # | Risk | Severity | Location |
|---|------|----------|----------|
| 1 | Harriet fail-open on missing binary / crash / bad JSON — all gating silently disabled | High (documented, but worth a startup `doctor` warning) | `harriet.rs` all `→ Pass` paths |
| 2 | `fs.write_file` symlink escape (no canonicalization, unlike all other fs tools) | Medium | `tools.rs` `fs.write_file` |
| 3 | `cat/head/tail` bypass Harriet entirely (confidential reads unpoliced) | Medium | `harriet.rs::is_trivial_readonly_command` |
| 4 | Silent drop of malformed safety regexes / custom rules file | Medium | `safety.rs::load` |
| 5 | `redact_secrets` gaps (AWS secret keys, bare JWTs, URL userinfo) | Medium | `safety.rs::redact_rules` |
| 6 | Unknown Harriet decision strings treated as Pass | Low | `harriet.rs` parsers |
| 7 | Timeout kill doesn't cover process group | Low | `tools.rs::run_with_timeout` |
| 8 | Patch TOCTOU (no hash recheck after confirm) | Low | `tools.rs` `fs.apply_patch` |
| 9 | Tool outputs returned unredacted (redaction is caller's duty) | Low-Medium | `tools.rs` (verify `repl.rs` call sites) |

**Overall verdict:** the chain is *fail-open by policy choice* and defensible for a
single-user local tool **only because** every mutating operation also requires an
interactive default-decline confirmation. The confirmation prompt is the real
security boundary; the regex/bridge layers are defense-in-depth. Items 1–5 above
are the candidates to harden if that assumption ever changes.
