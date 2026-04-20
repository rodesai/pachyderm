# Log

## 2026-04-20T07:07:03Z

Inspected main @ c47a93c: ingestion-service has /v1/sessions real wiring (M1-3b) + /v1/issues 501 stub (M4-2a). IssueIngestRequest typed + validated; routes::issues_stub returns 501. Baseline workspace tests: 195 pass.

## 2026-04-20T07:07:09Z

Extended RecallIngestor trait with ingest_issue + IssueMetadata struct. Extended MockIngestor to track issue_calls separately from session_calls; added fail_issues_with toggle and issue_calls() accessor. Mock mints a fresh ULID on success to mirror the real impl's contract.

## 2026-04-20T07:07:17Z

Extended OpendataIngestor with a parallel IssueIngestMetadata prost message (tags 1..5 match SessionIngestMetadata). Picked parallel over shared so 'type' is a struct-level discriminant, not a caller-settable string. source_id = format!('{}#{}', repo, issue_number); document_id minted as fresh ULID via recall_schema::new_ulid. Delegates via self.inner.ingest(vec![issue_json], metadata_bytes).

## 2026-04-20T07:07:26Z

New issues::post_issues handler parallels sessions::ingest_session: validates, re-serializes the typed IssueIngestRequest to canonical JSON (drops unknown fields — tested), builds IssueMetadata, awaits ingestor, returns 202 with {status, document_id, repo, issue_number}. 500 on backend error with inner error only via tracing::error! — never leaked. Added Serialize derive to IssueIngestRequest + IssueState to make re-serialization work.

## 2026-04-20T07:07:32Z

Rewired /v1/issues in lib.rs from routes::issues_stub to issues::post_issues. Replaced routes.rs with healthz-only module (removed the M4-2a 501 stub and the Json<IssueIngestRequest> import).

## 2026-04-20T07:07:41Z

Tests: converted should_return_501_on_issues_stub_with_valid_payload -> should_return_202_on_issues_with_valid_payload; updated should_accept_optional_closed_at_as_null and should_accept_empty_labels_and_assignees_via_serde_default to expect 202 instead of 501. Added should_return_500_when_issues_ingestor_fails, should_store_normalized_issue_json_in_ingestor_call (asserts unknown extra fields are dropped), should_include_document_id_in_202_response (asserts 26-char Crockford ULID, no I/L/O/U). Also added 2 unit tests in ingestor.rs for the new MockIngestor::ingest_issue branches.

## 2026-04-20T07:07:47Z

Final green: cargo fmt clean; cargo clippy --workspace --all-targets -- -D warnings clean; cargo test --workspace = 200 passed / 0 failed (up from 195 baseline; delta +5, task expected >=198).
