# Initial prompt

Worker-1, task M0-6 on branch `recall/cli-link-commits`. Implement the
`recall link-commits` subcommand, closing out the M0 CLI stable.

- Default: stamp commits since `metadata.started_at` via
  `git log --format=%H --since=<cutoff> HEAD`.
- Positional SHAs override the default and are format-validated against the
  schema's `commit_sha` pattern (`^[0-9a-f]{7,40}$`).
- `--append` unions the new SHAs into the existing list; default is replace.
- `--since` overrides the cutoff when deriving from git.
- `--session <ULID>` targets a specific session; default picks latest-mtime.
- Atomic write of `metadata.json` via `.tmp` + `rename(2)`, matching the
  issue-poller watermark pattern. Post-stamp re-validation via
  `recall_schema::validate_session_metadata_bytes` catches drift or malformed
  input before any persisted write.
- Unit tests inline in `session.rs` + `git.rs`; integration tests in
  `cli/tests/integration.rs`. Given/when/then, `should_*`.

Do NOT touch schemas/, crates/, ingestion-service/, query-service/,
issue-poller/. Do NOT implement M5-1 (CLAUDE.md dogfooding) — that lands
after this PR merges.
