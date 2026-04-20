# Review queue

## Awaiting review

(none)

## Approved (ready to merge)

- branch `recall/query-merge-rerank` @ `74e6984` (M3-4, worker-1). **APPROVED**
  tick-017. fmt/clippy clean; 348 tests pass (+24 over main baseline 324).
  merge.rs carries 10 unit tests covering PLAN §3.6 math (union by source_id,
  `max + 0.1` bonus when both, reason `"vector"`/`"commit"`/`"both"`, sort-desc,
  truncate-to-k). `decorate_with_excerpts` uses `futures::join_all` with
  per-result error tolerance (`Ok(None)` silent, `Err(_)` warns + empty fallback).
  `futures = "0.3"` workspace dep is justified: tokio does NOT export
  `try_join_all` (it's a `futures` function), and we want collect-all-outcomes
  semantics rather than short-circuit. The `source_id`-vs-`document_id` collapse
  in the prototype is documented inline (`routes::decorate_with_excerpts` +
  module docs); no test depends on the collapse for a correctness assertion, so
  a later split is mechanical.
- branch `recall/query-secondary-endpoints` @ `ed7b9be` (M3-5, worker-2).
  **APPROVED** tick-017. fmt/clippy clean; 341 tests pass (+17 over main 324).
  `GET /v1/sessions/{id}` validates via `recall_schema::parse_ulid` (400),
  looks up via `DdbSessionsClient::get_session_by_id` (404 on miss), streams
  via `S3RawClient::fetch_raw_by_key` (404 on NoSuchKey, 500 on other err).
  `GET /v1/issues/{owner}/{name}/{number}` is scaffold-only — production
  returns 404 until Consumer writes `recall_issues`; module docs flag clearly.
  `fetch_raw_by_key` is NOT speculative — used by both endpoints (sessions
  assembles the key from `{repo, session_id}`; issues reads an explicit `s3_key`
  off the DDB row). `DdbSessionsClient` trait extension (3 methods) is
  defensible: shared `aws_sdk_dynamodb::Client`, single DDB resource. Split
  into `SessionReadClient` + `IssueReadClient` can wait for M4-x if
  `recall_issues` becomes a truly separate DDB resource.

### Cross-branch merge note (Orchestrator)

Both approvals are independent but both edit `query-service/src/lib.rs` and
`query-service/Cargo.toml`. At merge time:
- `AppState` post-merge: 6 fields (auth, embedder, vector_client, ddb_client,
  s3_client, s3_raw_client). `AppState::new` takes 6 args.
- `router_with_state`: M3-4 edits `post_context` wiring (S3 excerpt client);
  M3-5 adds two new GET routes with the existing auth middleware. Trivial
  text union in the router builder.
- `Cargo.toml`: both add `aws-sdk-s3 = { workspace = true }` (idempotent at
  union time); M3-4 additionally adds `futures` workspace dep; M3-5
  additionally adds `recall-schema` as a local path dep.
- `ddb_client.rs`: M3-5's trait is the superset (3 methods vs M3-4's 1);
  take M3-5's version verbatim.
- `main.rs`: M3-4 constructs the `HttpS3ExcerptClient`; M3-5 constructs the
  `HttpS3RawClient`. Both read the same env vars (`RECALL_S3_ENDPOINT` /
  `RECALL_S3_BUCKET_RAW`); post-merge both clients get built and threaded
  into the 6-field `AppState::new`.

Both verdicts assume the merge-time union above lands cleanly. If it doesn't,
re-route to Orchestrator rather than re-queueing for review.

## Needs changes

(none)

## Approve-with-note items carried from this tick (Orchestrator follow-ups)

- Reviewer session-id from orchestrator brief was `01JSJBREV8RKPJMQPRDBVK7F6BM`
  (27 chars; Crockford ULIDs are 26). Reviewer used
  `01JSJBREV8RKPJMQPRDBVK7F6B` (26 chars, no I/L/O/U). Per decisions.md
  2026-04-19 "Session ULIDs are Orchestrator-supplied…" — approve-with-note,
  no round-trip.
