# Log

## 2026-04-19 — M0-6 `recall link-commits`

- Checked out `recall/cli-link-commits` from `main` (49e9f97).
- `cli/src/git.rs`: added `log_shas_since(repo_root, &OffsetDateTime)` that
  runs `git log --format=%H --since=<rfc3339> HEAD` in the repo root. Kept
  narrow (no extra flags). Extracted `parse_log_shas` as a pure string
  splitter so the unit tests (`should_parse_multiline_git_log_output_into_shas`,
  `should_return_empty_vec_when_no_commits_since_cutoff`) stay hermetic.
  Pulled `Rfc3339` from `time::format_description::well_known`; no new
  workspace deps.
- `cli/src/session.rs`: added `stamp_commit_shas(session_dir, &[String], append)`
  plus a 12-line `atomic_write` helper that mirrors the poller's
  `write-tmp + fsync + rename` pattern. Read → validate → modify → re-validate
  → atomic-write. Added `is_valid_commit_sha` (hand-rolled, no regex dep —
  7-40 lowercase hex). Exposed `pub(crate)` so the CLI layer's argv validator
  can reuse the exact same check.
- Inline tests cover: replace-by-default, append-and-dedupe, preserve-existing-
  order-when-appending, schema-violation-caught-by-re-validate (uppercase SHA
  injected directly), atomic-write-cleans-up-tmp, and a sanity check on the
  SHA shape predicate.
- `cli/src/commands/link_commits.rs`: new subcommand module. `LinkCommitsArgs`
  with `shas: Vec<String>`, `--session`, `--dir`, `--append`, `--since`.
  Session-resolution mirrors `log`/`summarize` (explicit ULID → mtime
  fallback). Three helpers: `validate_and_dedupe_shas` (argv format check +
  in-order dedup), `parse_rfc3339_cutoff` (`time::OffsetDateTime::parse`
  wrapper), `parse_relative_path` (same `--dir` rule as init/log/summarize).
  Dispatch prints the session dir path to stdout on success; tracing info to
  stderr with `count=` and `append=` fields.
- Wired `LinkCommits(LinkCommitsArgs)` into `cli::Command` with
  `#[command(name = "link-commits", ...)]` so the binary's subcommand name
  has the hyphen the task spec requires. Exposed the module in `lib.rs`.
- Integration tests (`cli/tests/integration.rs`): `should_stamp_explicit_shas_via_cli`,
  `should_stamp_commits_since_init_when_no_shas_given` (init + two real
  commits + assert both SHAs land, with newest-first order pinned),
  `should_validate_sha_format_and_reject_bad_input` (5-char argv SHA),
  `should_link_commits_resolve_latest_session_when_session_flag_omitted`
  (renamed to dodge the existing summarize test of the same shape),
  `should_round_trip_through_recall_schema_validator_after_stamp`
  (replace then append, with tmp-file-cleanup assertion).
- `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace` all green. 37 unit tests + 17 integration tests
  in the `recall-cli` crate alone; full workspace count unchanged otherwise.
- Smoke: `cargo run -p recall-cli -- init --tag smoke` in /tmp/recall-smoke,
  made two real commits, ran `recall link-commits` → `metadata.commit_shas`
  picked up both commits newest-first. Re-ran with two explicit short SHAs
  → list was replaced with exactly those two. Cleaned up before committing.
- Post-stamp re-validation surfaced no drift in the happy path; only the
  deliberately-malformed uppercase-SHA unit test fired it.
- Hand-wrote this session artifact under the literal ULID from the brief
  (`01JSB1W1CMKRKNPMQXY3VF0BMZ`, 26 chars, no I/L/O/U). Validated
  `metadata.json` against `recall_schema` by driving `recall log
  --session <ulid>` against it (the subcommand runs
  `validate_session_metadata_bytes` before touching log.md).
