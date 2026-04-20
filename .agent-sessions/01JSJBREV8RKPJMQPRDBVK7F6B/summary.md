# Summary — Reviewer tick 017 (wave-19)

Reviewed two query-service branches in parallel.

**M3-4** `recall/query-merge-rerank` @ `74e6984`: APPROVE. fmt/clippy
clean; 348 tests pass (+24). merge::merge_branches implements PLAN §3.6
math precisely (union by source_id, max + 0.1 bonus, reason propagation
`vector`/`commit`/`both`) with 10 unit tests. decorate_with_excerpts
uses futures::join_all for concurrent fan-out with per-result error
tolerance. source_id-vs-document_id collapse documented inline.
`futures = "0.3"` workspace dep justified (tokio does not export
try_join_all; even if it did, we want collect-all-outcomes semantics
over short-circuit).

**M3-5** `recall/query-secondary-endpoints` @ `ed7b9be`: APPROVE. fmt/
clippy clean; 341 tests pass (+17). GET /v1/sessions/{id} + GET
/v1/issues/{owner}/{name}/{number} behind existing auth. Sessions uses
recall_schema::parse_ulid for 400 validation; issues uses inline slug
validation (empty + '/' + '..' traversal). Issues endpoint is a 404
scaffold until Consumer writes recall_issues (future gap flagged in
module docs). fetch_raw_by_key is NOT speculative — used by both
endpoints (sessions assembles key, issues reads key from DDB). Trait
extension (3 methods on DdbSessionsClient) is defensible — single DDB
connection; split can wait for M4-x if recall_issues becomes a truly
separate table.

Merge preview: AppState 6 fields, router adds 2 GET routes + post_context
wiring edit, Cargo.toml unions (both add aws-sdk-s3). No conflicts
beyond trivial text union.

One decisions.md entry added: "S3 read paths get separate traits when
contracts differ" — codifies keeping S3ExcerptClient and S3RawClient
as distinct traits rather than merging them.

Orchestrator ULID typo flagged: brief proposed
01JSJBREV8RKPJMQPRDBVK7F6BM (27 chars); trimmed final M to
01JSJBREV8RKPJMQPRDBVK7F6B (26 chars). Approve-with-note per
decisions.md 2026-04-19.
