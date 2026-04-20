# Summary

M3-3: Query Service commit branch via the `commit_to_sessions` DDB GSI.

## What landed

- **`query-service/src/ddb_client.rs`** (new). `DdbSessionsClient` trait
  with one concrete impl (`HttpDdbClient` — thin wrapper over
  `aws_sdk_dynamodb::Client`, same `RECALL_DDB_ENDPOINT` /
  `RECALL_DDB_SESSIONS_TABLE` env vars as the consumer) plus
  `MockDdbSessionsClient` for tests. `query_sessions_by_commits` runs one
  GSI `Query` per requested `commit_sha` against `commit_to_sessions`
  (PK `commit_sha`, SK `started_at`; INCLUDE `session_id, repo`), filters
  by repo in-memory (cheap since projected), dedupes session_ids, then
  issues a single `BatchGetItem` against the base table to enrich
  `s3_prefix / tags / started_at`.
- **`query-service/src/commit_branch.rs`** (new). `run_commit_branch`
  short-circuits on empty `commit_shas`, otherwise calls the trait and
  maps each `SessionMatch` to a `ContextResult` with `reason = "commit"`
  and score = `matched_commits.len() / request.commit_shas.len()`
  (the PLAN §3.6 `normalized_commit_score`). Sorts by score desc.
- **`query-service/src/lib.rs`** — `AppState` extended with
  `ddb_client: Arc<dyn DdbSessionsClient>`. Production `router()` builds
  `HttpDdbClient::from_env()`; tests wire `MockDdbSessionsClient`.
- **`query-service/src/routes.rs`** — `post_context` now runs semantic +
  commit branches in parallel via `tokio::join!`. A new `truncate_to_k`
  helper concatenates (semantic first, commit second) and truncates to
  `k`. `TODO(M3-4)` marks the spot where real merge/rerank replaces
  concatenation.
- **`query-service/Cargo.toml`** — added `aws-sdk-dynamodb` + `aws-config`
  workspace deps (same versions as consumer).

## Test coverage

- 300 workspace tests green (baseline was 277). 55 query-service tests:
  26 lib (new tests in `ddb_client`, `commit_branch`, and `routes`) and
  29 integration (8 new covering the M3-3 surface).
- All eight tests called out in the task brief are present and green.

## Deferred

- M3-4 (real merge/rerank + S3 excerpt decoration) — concat + truncate
  in place with `TODO(M3-4)`.
- M3-5 (secondary endpoints) and M3-6 (`recall query` CLI).
- No real DDB hit; `HttpDdbClient::from_env` path exercised by compose
  smoke suite only once a real compose target is wired (out of scope here).

## Session

ULID `01JSJ7W1TKXS3RKNPMQRTY5VB9` (26 chars verified). Branch
`recall/query-commit-branch` cut from `main` at `17ae922`.
