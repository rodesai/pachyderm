# Log

## 2026-04-19T18:40:00Z — started M4-1a

Read EXECUTION.md §§0-5, `issue-poller/src/client.rs`, and
`query-service/src/auth.rs` to pattern-match the redaction approach.

`query-service/src/auth.rs` has `#[derive(Clone)]` (no `Debug`) on
`AuthState` plus a manual `impl fmt::Debug` that uses
`f.debug_struct("AuthState").field("secret", &"<redacted>").finish()`.
The M1-2 reviewer flagged the equivalent class of leak on
`ingestion-service`; M3-1 fixed it proactively. M4-1 did not — reviewer
tick-004 logged it as a post-merge follow-up, which this branch closes.

`issue-poller/src/client.rs:30` currently: `#[derive(Debug, Clone)]`
over a struct with fields `http: reqwest::Client`, `token: String`,
`base: Url`. Nothing Debug-prints the client today (grep found no
`{:?}` of a `GithubClient` anywhere), so no token has leaked; this is
purely hardening.

## 2026-04-19T18:42:00Z — branch + edit

`git checkout -b recall/github-client-debug-redact main`: branched off
`652392d`. Added `use std::fmt;` alongside the existing
`use std::time::Duration;`. Dropped `Debug` from the derive (now just
`#[derive(Clone)]`) and added the manual `impl fmt::Debug` body
verbatim per the task spec. Extended the doc comment on the struct
with a one-paragraph note pointing at the `AuthState` precedent so the
next reader sees why `Debug` is manual here.

## 2026-04-19T18:44:00Z — unit test

Added `should_redact_token_from_debug_output` inside the existing
`#[cfg(test)] mod tests` block (placed immediately before the last
`should_include_bearer_token_in_requests` test, so it lives next to
the other token-facing client tests). Non-async `#[test]` — the
redaction assertion doesn't need tokio. Uses
`GithubClient::with_base(sentinel.to_owned(), base)` with a sentinel
`"SECRET-TOKEN-THAT-MUST-NOT-APPEAR"`, formats with `{c:?}`, asserts
`<redacted>` is present and the sentinel is absent. Panic messages
echo the offending debug string so a future regression diagnoses
itself instantly.

## 2026-04-19T18:45:00Z — fmt / clippy / test

- `cargo fmt --all -- --check`: clean (no stdout).
- `cargo clippy --workspace --all-targets -- -D warnings`: clean. Only
  `issue-poller` recompiled; no warnings.
- `cargo test -p issue-poller`: **17 pass, 0 fail** — 13 unit
  (the existing 12 plus the new `should_redact_token_from_debug_output`)
  and 4 integration (`should_not_advance_watermark_in_dry_run`,
  `should_skip_pull_requests`, `should_advance_watermark_on_success`,
  `should_emit_jsonl_to_output_sink`). The new test is listed among
  the `client::tests` block in the runner output.

Pre-existing 16: 12 unit (5 `client` + 4 `normalize` + 3 `watermark`) +
4 integration. Confirms the note in the task description.

## 2026-04-19T18:47:00Z — commit

`git commit` with message
`recall[M4-1a]: redact token from GithubClient Debug impl` and the
standard `Co-Authored-By: Claude Opus 4.7 (1M context)` trailer.
Commit SHA: `09e0b93`. One file changed, +39 / -1.

## 2026-04-19T18:48:00Z — session artifact

Wrote prompt.md, log.md, summary.md, metadata.json under
`.agent-sessions/01JSA2W2DBGK5RKNPMQRSXY3WG/`. ULID verified: 26 chars,
no I/L/O/U (0-1-J-S-A-2-W-2-D-B-G-K-5-R-K-N-P-M-Q-R-S-X-Y-3-W-G).
Validated metadata.json via `recall_schema::validate_session_metadata_bytes`
using the scratch validator at `/tmp/validate-m4-1a`. All four files
present.

## 2026-04-19T18:50:00Z — SHA-stamp second commit

Updated metadata.json `commit_shas` to `["09e0b93"]` and committed:
`recall[M4-1a]: session artifact + sha-stamp`. That stamp commit is
the session's second SHA; I do not add it to its own commit_shas
(mirrors M4-1 / M3-1 practice).
