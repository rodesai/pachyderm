# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Awaiting review

(none)

## Approved (ready to merge)

- **APPROVED** — branch `recall/query-semantic-branch` @ `68674f6` (M3-2 Query Service semantic branch, owner: worker-1). Reviewer tick 015. 256 workspace tests (+22). Upstream HTTP search contract confirmed against `opendata@de7dbd9` (`vector/src/server/{handlers,request,response,vector}.rs`): path `/api/v1/vector/search`, camelCase `{vector, k, filter}`, filter `{and: [{eq}, {in}]}`, `application/protobuf+json` content-type. Over-fetch `k*3` verified twice (integration `should_overfetch_k_times_3_from_vector_backend` + `OVERFETCH_MULTIPLIER=3` in `semantic.rs`). `session_log_chunk` excluded from `ALLOWED_SOURCE_TYPES`. `AppState { auth, embedder, vector_client }` migration preserves all 10 M3-1 integration tests (`tests/api.rs:29` "M3-1 baseline tests (migrated to AppState)"). Thin-HTTP-client decision (2026-04-20) applied. fmt / clippy -D warnings / `cargo test --workspace` green in `/tmp/review-m3-2`.
- **APPROVED** — branch `recall/consumer-commit-gsi` @ `3e33ed1` (M2-4 DDB fan-out + GSI, owner: worker-2). Reviewer tick 015. 242 workspace tests (+8). Single-table DDB PK `session_id` / SK `commit_sha` + GSI `commit_to_sessions` (PK `commit_sha`, SK `started_at`, projection INCLUDE `[session_id, repo]`) matches PLAN §3.5. GSI projection minimal-sufficient for M3-3 commit→sessions fan-back; base-table join only required for `s3_prefix` / `tags`. `TooManyCommits` test asserts the specific error variant + `MAX_FAN_OUT_PER_SESSION=100` constant, not a generic error. Sentinel `COMMIT_SHA_NONE = "__NONE__"` is disjoint from `^[0-9a-f]{7,40}$`. `ensure_tables` handles `ResourceInUseException` via `is_already_exists` downcast + `verify_existing_schema`; drift surfaces as `SchemaError::SchemaMismatch`. No tests hit DDB-Local (all through `MockWriter`). fmt / clippy / test green in `/tmp/review-m2-4`.
- **APPROVED** — branch `recall/poller-ingestion-sink` @ `3759de9` (M4-3 poller→ingestion HTTP sink, owner: worker-3). Reviewer tick 015. 247 workspace tests (+13). `NormalizedIssue` = `IssueIngestRequest` field-for-field (13/13): `issue_number`, `repo`, `title`, `body`, `state`, `labels`, `assignees`, `author`, `created_at`, `updated_at`, `closed_at`, `html_url`, `dedupe_key`. `state: String("open"/"closed")` serializes into `IssueState` (`rename_all = "lowercase"`) without a translation layer. `IssueSink` trait is single-method, `Send + Sync`; `'static` is the implicit trait-object lifetime bound for `Arc<dyn IssueSink>`. `HttpSink::Debug` redacts `auth_secret` as `<redacted>`; clap `--ingestion-auth-secret` uses `hide = true, hide_env_values = true`. Idempotency correctly delegated to the ingestion layer per M4-2b (`dedupe_key` well-formedness validated service-side). fmt / clippy / test green in `/tmp/review-m4-3`.

**Cross-branch merge notes for Orchestrator**: Cargo.lock diffs are additive (M3-2 adds async-trait/reqwest/wiremock into the `query-service` crate; M4-3 adds async-trait into `issue-poller`; M2-4 no Cargo.lock change). Production-code overlap: none. Only shared edits are to `state/review-queue.md` + `state/roadmap.md` (orchestrator-owned). Merge in any order; the state files will need trivial 3-way resolve.

## Needs changes

(none)
