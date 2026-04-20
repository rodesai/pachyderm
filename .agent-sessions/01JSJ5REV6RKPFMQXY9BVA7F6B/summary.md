# Reviewer tick 015 summary

Drained wave-17: three branches, three approvals.

- M3-2 `recall/query-semantic-branch` @ `68674f6` (worker-1) — APPROVE. 256 tests. Upstream HTTP search contract confirmed against `opendata@de7dbd9` (`vector/src/server/{handlers,request,response,vector}.rs`): path `/api/v1/vector/search`, camelCase body `{vector, k, filter}`, filter shape `{and: [{eq: ...}, {in: ...}]}`, content-type `application/protobuf+json`. Over-fetch `k*3` verified via `should_overfetch_k_times_3_from_vector_backend` AND by reading `OVERFETCH_MULTIPLIER = 3` in `semantic.rs`. `session_log_chunk` excluded from `ALLOWED_SOURCE_TYPES`. `AppState` migration preserves 10 M3-1 integration tests.
- M2-4 `recall/consumer-commit-gsi` @ `3e33ed1` (worker-2) — APPROVE. 242 tests. PK `session_id` / SK `commit_sha` + GSI `commit_to_sessions` (PK `commit_sha`, SK `started_at`) matches PLAN §3.5. Projection INCLUDE[session_id, repo] is minimal-sufficient for M3-3. `TooManyCommits` test asserts variant. Sentinel `__NONE__` disjoint from lowercase-hex. `ensure_tables` handles `ResourceInUseException` + verify-existing-schema. All mocked; no DDB-Local hits.
- M4-3 `recall/poller-ingestion-sink` @ `3759de9` (worker-3) — APPROVE. 247 tests. `NormalizedIssue` = `IssueIngestRequest` 13-for-13; `state: String` → `IssueState` via `rename_all="lowercase"`. Single-method `IssueSink` trait, `Send + Sync`. `HttpSink::Debug` redacts secret; clap `hide = true, hide_env_values = true`. Idempotency delegated to ingestion layer per M4-2b.

Cross-branch: Cargo.lock diffs additive. Production code disjoint. Merge-order independent.

No `decisions.md` entry — all three follow established priors.

Gates: fmt/clippy/test all green in `/tmp/review-m{3-2,2-4,4-3}` (cleaned up).
