# Summary

## M4-3: wire poller -> Ingestion Service

Added an HTTP sink to the `issue-poller` that POSTs each normalized issue
to the Ingestion Service's `/v1/issues` endpoint with `Authorization:
Bearer <secret>` + `Content-Type: application/json`. 202 -> Ok, non-2xx
-> `SinkError::Upstream { status, body }`. No retry-on-transient (M4-3b).

### Changes

- New `issue-poller/src/sink.rs`:
  - `IssueSink` async trait (`Send + Sync`, `&self` receiver).
  - `SinkError` via `thiserror` with `Io` / `Serialize` / `Transport` /
    `Upstream` variants.
  - `FileSink` (stdout or file, JSONL) replaces the M4-1 `JsonlSink`.
  - `HttpSink { client, endpoint, auth_secret, timeout }`. `Debug` impl
    redacts `auth_secret` (mirrors `GithubClient`).
  - `MockSink` for tests (records calls, optional fail-with).
- `issue-poller/src/poll.rs` refactored to drive `Arc<dyn IssueSink>` and
  call `sink.write(&norm).await`. Poll semantics unchanged.
- `issue-poller/src/main.rs` clap:
  - `--sink FILE|HTTP` (default `FILE`).
  - `--ingestion-endpoint` via `RECALL_INGESTION_URL`, default
    `http://localhost:8080`.
  - `--ingestion-auth-secret` via `RECALL_INGESTION_AUTH_SECRET`
    (`hide = true`, `hide_env_values = true`).
  - `--http-timeout-secs` default 30.
- `issue-poller/Cargo.toml` adds `async-trait`.

### Tests

- New `issue-poller/tests/http_sink.rs` — 7 wiremock integration tests:
  POST + auth happy path, 401, 500, timeout, JSON contract shape,
  bearer header exact-match, unreachable endpoint.
- New in `sink::tests`: `should_write_all_issues_via_mock_sink_in_order`,
  `should_propagate_mock_sink_error_to_poll_loop`, plus four sanity
  tests for URL composition, debug redaction, and `FileSink` JSONL.
- Existing M4-1 tests (`client`, `normalize`, `watermark`,
  `poll_integration`) migrated to the new `IssueSink` / `Arc` shape —
  all still green.

### Contract match

`NormalizedIssue` (serde) -> `IssueIngestRequest` (serde) is a
field-for-field match on the wire: `issue_number`, `repo`, `title`,
`body`, `state` (string "open"/"closed" matches the ingestion-service
`IssueState` enum with `rename_all = "lowercase"`), `labels`,
`assignees`, `author`, `created_at`, `updated_at`, `closed_at`,
`html_url`, `dedupe_key`. No translation layer needed — the poller
serializes the normalized struct directly with `serde_json::to_vec`.

### CI

- `cargo fmt`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings`: green.
- `cargo test --workspace`: 247 passed (baseline 234 + 13 new).
