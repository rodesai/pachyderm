# Summary

M0-6: landed `recall link-commits`, closing the M0 CLI stable
(`init` / `log` / `summarize` / `link-commits`).

Design: IO-thin subcommand at `commands::link_commits` delegates to a new
`session::stamp_commit_shas` helper that does read → validate → modify →
re-validate → atomic-write. Atomic-write mirrors the issue-poller watermark
(tmp file + fsync + rename). Default derivation uses
`git log --format=%H --since=<cutoff> HEAD`, where cutoff defaults to the
target session's `started_at`; the resulting list is newest-first because
that's git log's default order.

Decisions: hand-rolled `is_valid_commit_sha` (7-40 lowercase hex) rather than
pulling a regex crate for a three-line constraint; used `time::OffsetDateTime`
+ `Rfc3339` already in the workspace; kept `--append` / `--since` narrow — no
speculative flags. Post-stamp re-validation at the
`recall_schema::validate_session_metadata_bytes` layer catches any drift
(Rust struct vs schema JSON) before we persist.

Tests: 6 new unit (`session.rs` + `git.rs`) + 5 new integration, all
given/when/then, all `should_*`. `cargo fmt`, `cargo clippy --workspace
--all-targets -- -D warnings`, `cargo test --workspace` all green. Smoke on
/tmp verified both the explicit-SHA and the default `--since` paths.
