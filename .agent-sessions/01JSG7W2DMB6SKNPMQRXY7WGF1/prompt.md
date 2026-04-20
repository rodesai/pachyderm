# Initial prompt

Worker-2 assigned task M4-2b on branch `recall/ingestion-issues-real`
(from main @ c47a93c).

Wire the M4-2a `POST /v1/issues` stub through to `Ingestor::ingest` via
the `RecallIngestor` trait + `OpendataIngestor` impl landed in M1-3b.

Concretely:

1. Extend `RecallIngestor` with an `ingest_issue(Bytes, IssueMetadata)`
   method; define `IssueMetadata { repo, issue_number, ingestion_time_ms }`.
2. Extend `MockIngestor` to record issue calls + expose
   `issue_calls()` accessor + separate fail toggle from the sessions path.
3. Extend `OpendataIngestor` to encode a **parallel** prost
   `IssueIngestMetadata` message (tags 1..5 same as `SessionIngestMetadata`)
   and delegate to the upstream `Ingestor::ingest`. Mint a fresh ULID for
   the issue `document_id`; set `source_id = format!("{}#{}", repo,
   issue_number)`.
4. New `issues::post_issues` handler that validates, re-serializes the
   typed struct to canonical JSON, builds `IssueMetadata`, delegates,
   and returns 202 with `{status, document_id, repo, issue_number}` on
   success / 500 with a generic body on backend failure (inner error
   logged via tracing, not leaked).
5. Rewire `/v1/issues` in `lib.rs` to the new handler; remove the
   M4-2a `routes::issues_stub`.
6. Tests: rename `should_return_501_on_issues_stub_with_valid_payload`
   to `should_return_202_on_issues_with_valid_payload`; update the two
   other M4-2a tests that expected 501; add three new tests for
   500-on-failure, stored-JSON-shape, and document_id ULID format.

Constraints: session path (`sessions.rs`, `ingest_session`,
`SessionIngestMetadata`) must not change; do not touch `cli/`,
`consumer/`, `crates/`, `query-service/`, `issue-poller/`, `schemas/`,
`compose/`, `.github/`, `state/`. Do not open a PR.

Baseline: 195 workspace tests pass on main @ c47a93c; target ≥198 after
(195 + 3 new).
