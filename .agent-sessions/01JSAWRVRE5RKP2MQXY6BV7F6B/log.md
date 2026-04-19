# Log

## 2026-04-19T19:00:00Z

Inspected three branches via `git log --oneline main..<branch>` + `git show --stat`:

- `recall/cli-summarize` @ `692b347`: two commits on top of `652392d`.
  Touches `cli/` + new `.agent-sessions/01JSA1W1SMRZ5RKNPMQXY2VF0B/`.
  642-line diff.
- `recall/github-client-debug-redact` @ `4f78d92`: two commits on top of
  `652392d`. Touches `issue-poller/src/client.rs` + new
  `.agent-sessions/01JSA2W2DBGK5RKNPMQRSXY3WG/`. 244-line diff.
- `recall/ingestion-issues-stub` @ `304a268`: two commits on top of
  `652392d`. Touches `ingestion-service/*`, adds `time` dep,
  `Cargo.lock` gets one `+ time` line, + new
  `.agent-sessions/01JSA3W3XQEP5RKN4PMQNZ3XH2/`. 639-line diff.

Cross-wave: three disjoint crates (`cli/`, `issue-poller/src/client.rs`,
`ingestion-service/`). Only shared file `Cargo.lock` (one-line add under
ingestion-service's deps). No collisions.

## 2026-04-19T19:10:00Z

Set up three review worktrees at pinned SHAs. `cargo fmt --all -- --check`
clean on all three. `cargo clippy --workspace --all-targets -- -D warnings`
clean on all three.

## 2026-04-19T19:25:00Z

Test counts (`cargo test --workspace`):
- `recall/cli-summarize`: 100 tests passed, 0 failed
- `recall/github-client-debug-redact`: 92 tests passed, 0 failed
- `recall/ingestion-issues-stub`: 107 tests passed, 0 failed

## 2026-04-19T19:30:00Z

Session-artifact validation: ran `recall-schema` example validator against
all three metadata.json files. All three pass
`validate_session_metadata_bytes`. ULIDs:

- 01JSA1W1SMRZ5RKNPMQXY2VF0B (26 chars, Crockford) — M0-5
- 01JSA2W2DBGK5RKNPMQRSXY3WG (26 chars, Crockford) — M4-1a
- 01JSA3W3XQEP5RKN4PMQNZ3XH2 (26 chars, Crockford) — M4-2a

## 2026-04-19T19:35:00Z

Per-branch findings:

- M0-5: `is_timestamp_heading` uses positional digit/separator checks on
  a `## YYYY-MM-DDTHH:MM:SSZ` shape (length-gated to exactly 20 chars
  after `## `). `## Notes` (suffix length 5) fails the length check
  first, so non-timestamp headings are correctly ignored. Test
  `should_ignore_non_timestamp_markdown_headers_in_log` confirms
  end-to-end. APPROVE.

- M4-1a: `should_redact_token_from_debug_output` constructs a
  `GithubClient` with sentinel `SECRET-TOKEN-THAT-MUST-NOT-APPEAR`,
  formats `{:?}`, asserts `<redacted>` DOES appear AND sentinel does
  NOT appear. Both required checks present. Manual `impl fmt::Debug`
  mirrors `AuthState` pattern. APPROVE.

- M4-2a: `ValidationError` enum has 6 variants (EmptyTitle,
  MalformedRepo, InvalidCreatedAt, InvalidUpdatedAt, InvalidClosedAt,
  DedupeKeyMismatch). Worker's summary.md says 6 explicitly; reviewer
  brief said "7" — brief was counting integration tests, not variants.
  Tests cover all 6 variants except `InvalidUpdatedAt` has no direct
  assertion — same parse path is exercised via `created_at`. Minor
  test-coverage gap but not a bug. `dedupe_key` boundary: issue_number=0
  produces `owner/name#0@<ts>`, exact string match works. URL-unsafe
  chars in updated_at: no URL encoding, string compare — and RFC 3339
  parse bounds `updated_at` shape upstream of the dedupe check.
  No secrets logged; handler logs repo + issue_number only. APPROVE.

## 2026-04-19T19:40:00Z

Verdicts:
- Approve (ready to merge): all three.
- No `decisions.md` entry warranted — all three are routine.

Removed all three review worktrees. Main worktree clean.
