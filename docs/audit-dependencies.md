# T8 Audit — Dependency & Toolchain Review

Date: 2026-12-16 · Auditor: senior-architect review pass

Scope: `Cargo.toml`, `Makefile`, `scripts/verify-docs.py`, `.gitea/workflows/release.yml`.

## 1. `Cargo.toml` — feature flags & dependency posture

| Dep | Flags | Assessment |
|-----|-------|------------|
| `reqwest 0.12` | `default-features = false`, `rustls-tls`, `stream`, `json` | ✅ Correct hardening: no OpenSSL linkage (portable static builds), no default features pulling in unneeded backends. `stream` needed for SSE, `json` for providers. No async-trait-based provider deps (no trait objects across providers) — keeps binary lean. |
| `rusqlite 0.32` | `bundled` | ✅ Bundled SQLite: no system lib dependency, FTS5 compiled in, reproducible builds. Cost: longer compile time and no ability to use a system SQLite. Acceptable trade for a distributed CLI. Note: `load_extension` stays off by default with bundled, which matches the security posture. |
| `tokio 1` | `rt-multi-thread`, `macros`, `signal` | ✅ Minimal feature set; no `full`. `signal` supports Ctrl+C/daemon handling. |
| `clap 4` | `derive` | Fine. |
| `rustyline 15`, `owo-colors 4`, `regex`, `serde/serde_json`, `futures-util`, `tempfile` (dev) | — | Standard, no feature bloat. `futures-util` only as stream glue. |

### Missing-crate tradeoffs (deliberate or worth revisiting)

- **`thiserror` / `anyhow` absent:** errors are hand-rolled. Tradeoff: zero deps and full
  control, but error enums are verbose and lack `source()` chains. For a single-crate CLI
  the status quo is tolerable; adopt `thiserror` only if error types proliferate.
- **`tracing` absent:** all diagnostics are ad-hoc `eprintln!`. Tradeoff: no structured
  logs/spans for streaming SSE and goal-loop debugging. A lightweight alternative is a
  minimal internal log macro; full `tracing` is overkill for a single-binary REPL.
- **No secrets-redaction crate:** `safety.rs` redaction is a hand-written regex list
  (see `docs/audit-safety-chain.md` for known gaps: AWS secret keys, bare JWTs,
  `user:pass@host` URLs, private-key bodies). Tradeoff of staying dep-free is exactly
  the coverage gap. A vetted crate would close the gaps but adds a supply-chain surface
  and may not match the "never mangle non-credentials" requirement — current design
  choice is defensible; revisit only if real leak incidents occur.
- **No async-trait deps:** provider abstraction is concrete/generic, not dyn-trait based.
  Good: avoids `async-trait`/`asyncfn` overhead and keeps compile times down.

## 2. `Makefile`

- Targets are complete and conventional: `build dev test lint run install clean` +
  `release-{patch,minor,major,auto}`.
- `lint` = `cargo clippy --all-targets -- -D warnings` — matches CI exactly. ✅
- Release targets run `test` first, bump via `scripts/bump-version.py`, commit and tag.
- **Gaps (minor):** no `fmt` target (`cargo fmt`) and no `verify-docs` target that wires
  `scripts/verify-docs.py`; no `audit`/`tree` target. Low priority.

## 3. `scripts/verify-docs.py`

Present and used by docs-consistency checks. No dependency/toolchain flags to change here.

## 4. `.gitea/workflows/release.yml`

- **check job:** matrix ubuntu+macos, stable toolchain + clippy, `clippy -D warnings`,
  `cargo test`, release build. Mirrors `make lint`/`make test`. ✅
- **release job:** tag-triggered (`v*.*.*`), builds linux-x86_64 + macos-arm64, packages
  binary + README + docs into tar.gz with sha256, uploads artifacts.
- **Notes / gaps:**
  - No `Swatinem/rust-cache` or `actions/cache` — every job rebuilds all deps from
    scratch (bundled SQLite makes this slow). Easy win.
  - `macos-latest` is arm64 today, but the platform label `macos-arm64` is implicit; an
    explicit `rust-target: aarch64-apple-darwin` pin would make it robust.
  - No `x86_64-apple-darwin` (Intel Mac) artifact; acceptable for a personal tool.
  - `GITHUB_REF_NAME` on Gitea depends on Actions-compat layer providing it; works with
    current runner, worth a smoke test on the first tag.

## 5. Dependency footprint baseline

`cargo tree --depth 1` (direct deps) is the T8 verification metric: 10 runtime + 1 dev
dependency, zero feature-bloat outliers.
