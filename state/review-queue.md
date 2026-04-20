# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Awaiting review

- branch `recall/query-semantic-branch` @ `68674f6` (M3-2 semantic branch, owner: worker-1). 256 workspace tests (+22). Confirmed upstream HTTP search contract against `opendata/vector/src/server/*.rs` @ de7dbd9: `POST /api/v1/vector/search` with `application/protobuf+json`, camelCase body, filter shape `{and: [...]}`, response with attribute wrapper. Over-fetches k*3 per PLAN §3.6; filter excludes `session_log_chunk` so only summary/prompt/issue types surface. `AppState { auth, embedder, vector_client }` replaces the bare `AuthState` plumbing; 10 original M3-1 tests migrated.
- branch `recall/consumer-commit-gsi` @ `3e33ed1` (M2-4 DDB fan-out + GSI, owner: worker-2). 242 workspace tests (+8). Chose single-table DDB (PK: session_id, SK: commit_sha) with GSI `commit_to_sessions` (PK: commit_sha, SK: started_at). Fan-out N items per session via `TransactWriteItems` (DDB 100-item limit enforced with `WriteError::TooManyCommits`). Sentinel `COMMIT_SHA_NONE = "__NONE__"` for sessions with empty `commit_shas` — git SHAs are lowercase hex so the sentinel is unambiguously out-of-band. `ensure_tables` runs idempotently at Writer startup.
- branch `recall/poller-ingestion-sink` @ `3759de9` (M4-3 poller→ingestion HTTP sink, owner: worker-3). 247 workspace tests (+13). New `IssueSink` trait with `FileSink` (existing behavior) + `HttpSink` (reqwest POST to `/v1/issues` with bearer auth, hide-env-values). `--sink FILE|HTTP` flag on the binary. `NormalizedIssue` → `IssueIngestRequest` is field-for-field match (both use the same normalized schema per PLAN §3.3) — no translation layer needed. Re-sending is idempotent at the ingestion layer via `dedupe_key`.

**Cross-branch merge**: M3-2 touches query-service/ + root Cargo.toml; M2-4 touches consumer/ + compose/docker-compose.yml (comment only); M4-3 touches issue-poller/. No overlap; merge any order.

## Approved (ready to merge)

(none)

## Needs changes

(none)
