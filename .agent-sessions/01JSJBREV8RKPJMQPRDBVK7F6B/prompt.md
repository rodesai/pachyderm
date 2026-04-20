# Reviewer tick 017 — wave-19 (M3-4 + M3-5)

Two M3 query-service branches in the queue:
1. `recall/query-merge-rerank` @ `74e6984` — M3-4 merge/rerank + S3 excerpt
   decoration (worker-1). Target: 348 tests (+24 over main).
2. `recall/query-secondary-endpoints` @ `ed7b9be` — M3-5 secondary endpoints
   GET /v1/sessions/{id} + GET /v1/issues/{owner}/{name}/{number} (worker-2).
   Target: 341 tests (+17 over main).

Run fmt/clippy/test gates in `/tmp/review-m{3-4,3-5}`, remove worktrees after.
Check task fit, conventions, security, artifacts per EXECUTION.md §5.

Specific asks:
- M3-4 merge math: `max(semantic, commit) + 0.1 bonus when both` — confirm via
  merge.rs unit tests. Reason propagation `vector`/`commit`/`both`.
- M3-4 S3 excerpt decoration: parallel `join_all`, error-tolerant.
- M3-4 `source_id` vs `document_id` collapse note — worker-flagged.
- M3-4 `futures = "0.3"` — could `tokio::try_join_all` work instead?
- M3-5 issues endpoint 404 scaffold — acceptable.
- M3-5 `fetch_raw_by_key` — used or speculative?
- M3-5 `DdbSessionsClient` trait extension — split or keep?
- M3-5 400-on-malformed repo slug — inline or schema-level?

Do NOT merge. Leave main clean.
