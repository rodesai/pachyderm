# Log — Worker-3 M4-1

## Setup
- Read `CLAUDE.md`, `PLAN.md` §3.3 / §3.4, `ingestion-service/src/{main,lib}.rs`.
- Branched `recall/issue-poller` from `main` tip `a9cd4bc`.

## Reqwest version — downgraded to 0.11
- Tried `reqwest = "0.12"` first (task's preferred version).
- Build failed: transitive `indexmap@2.14.0` requires the
  `edition2024` Cargo feature, which is NOT stable in cargo 1.82 (see
  `rust-toolchain.toml`). Fell back to `reqwest = "0.11"` per the
  task's explicit fallback clause.
- Even at 0.11 the transitive graph still wanted 2.14; pinned
  `indexmap = 2.7.0` and `async-compression = 0.4.18` in Cargo.lock
  via `cargo update -p X --precise Y`. Both are in-lockfile pins only,
  not in any Cargo.toml — no API impact.
- Left a note in the workspace Cargo.toml's `reqwest` line pointing to
  the 0.12 bump gated on a toolchain bump to >= 1.85.

## Scaffold
- `issue-poller/Cargo.toml` — bin + lib, workspace lints, dev-dep
  `wiremock = "=0.6.2"` (pinned; 0.6.5 requires edition2024) and
  `tempfile = "3"`.
- `src/lib.rs` — `client`, `normalize`, `poll`, `watermark`.
- `src/main.rs` — clap-derive CLI; strict `--repo` parse (rejects
  missing slash, leading or trailing slash). Default watermark path
  URL-encodes the `/` in the slug so two repos don't collide.
- `src/client.rs` — `GithubClient` w/ bearer token + UA + Accept.
  Rate-limit headers parsed and respected when `remaining < 10`.
  404 → NotFound, 401/403 → Unauthorized, other non-2xx → Upstream
  with 2 KiB truncated body.
- `src/normalize.rs` — PR skip (`pull_request` key),
  `body` null-collapse, `dedupe_key = repo#number@updated_at`. Labels
  and assignees handle both string and `{name}` object variants.
- `src/watermark.rs` — atomic write via `.tmp` + rename; missing file
  returns `Ok(None)` (not an error).
- `src/poll.rs` — `Sink` trait; `JsonlSink<W>`, `CaptureSink` (test),
  `sink_from_path("-")` → stdout; paging stops on empty / short page /
  older-than-since / max-pages exceeded (err).

## Tests
- 12 unit tests: 4 normalize, 3 watermark, 5 client (wiremock).
- 4 integration tests in `tests/poll_integration.rs` (wiremock).
- All 16 `issue-poller` tests pass.
- Workspace: 71 tests total pass.

## Clippy iterations
- `module_name_repetitions` on `GithubClient`, `ClientError`,
  `NormalizeError`, `PollConfig`, `PollStats` — mirrored the
  existing `recall-schema::SessionMetadata` approach with a
  targeted `#[allow(clippy::module_name_repetitions)]` per type.
- `single_char_add_str` → `push('…')`.
- `unused_async` on a test helper — dropped the `async` (and the
  `.await` at call sites).
- `if_not_else` on the dry-run branch — flipped to `if cfg.dry_run`.
- `cast_possible_truncation` on `page_len as u32` → `u32::try_from`.

## Final checks
- `cargo fmt` — clean.
- `cargo clippy --workspace --all-targets -- -D warnings` — clean.
- `cargo test --workspace` — 71 pass, 0 fail.
- `cargo run -p issue-poller -- --help` — clap output looks right.
- Repo validation: `--repo foo` and `--repo foo/` both error out
  before any network call.

## Session artifact
- `.agent-sessions/01JS8V3WR3KPN4TKQMPR5BVWXY/` — 26 chars, no
  I/L/O/U per the v1 schema.
- Validated via `recall_schema::validate_session_metadata_bytes` (see
  `summary.md` for the invocation snippet).
