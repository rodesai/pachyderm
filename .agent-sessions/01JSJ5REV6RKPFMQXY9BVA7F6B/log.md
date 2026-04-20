# Reviewer tick 015 log

- Read EXECUTION.md §5 + state files (decisions, blocked, review-queue).
- Three branches awaiting review; inspected diffs via `git log --oneline main..<branch>` + `git show --stat`.

## M3-2 (recall/query-semantic-branch @ 68674f6)
- Inspected `query-service/src/vector_search.rs` — thin reqwest client behind `VectorSearchClient` trait, module docstring cites upstream source files at commit de7dbd9.
- Verified upstream contract at `~/.cargo/git/checkouts/opendata-*/de7dbd9/vector/src/server/`:
  - `vector.rs:53` routes `POST /api/v1/vector/search` → `handle_search`.
  - `request.rs:217` `JsonSearchRequest` is `rename_all = "camelCase"`, fields `{vector, k, filter}` with optional `nprobe`, `includeFields`.
  - `request.rs:235` `JsonFilter { eq, neq, in, and, or }` — worker's wire shape `{and: [{eq: ...}, {in: ...}]}` matches.
  - `response.rs:13` `CONTENT_TYPE_PROTOJSON = "application/protobuf+json"`. Confirmed.
- Over-fetch: `semantic.rs:OVERFETCH_MULTIPLIER = 3`; asserted in both `should_overfetch_k_times_3_from_vector_backend` (integration, k=7 → 21) and `should_request_k_times_3_from_vector_backend` (unit, k=5 → 15).
- `ALLOWED_SOURCE_TYPES = &["session_summary", "session_prompt", "issue"]` — excludes `session_log_chunk`. `should_filter_to_...` and `should_exclude_session_log_chunk_from_semantic_results` both verify.
- `AppState { auth, embedder, vector_client }` — all 10 M3-1 baseline tests migrated to `server_with(...)` / `server()` helpers (lines 16–27 of `tests/api.rs`). Not silently gated off — all 21 integration tests + 3 wiremock tests run.
- Gates in `/tmp/review-m3-2`: fmt clean, clippy -D warnings clean, `cargo test --workspace` → 256 passed (matches claim).

## M2-4 (recall/consumer-commit-gsi @ 3e33ed1)
- `ddb_schema.rs`: `SessionsTableSchema::for_table` specifies PK `session_id` / SK `commit_sha`; GSI `commit_to_sessions` PK `commit_sha` / SK `started_at`, projection `INCLUDE` with `[session_id, repo]`.
- GSI projection is minimal-sufficient for M3-3: commit→sessions lookup returns (commit_sha [key], started_at [sort], session_id, repo). M3-3 will join back to the base table only when it needs `s3_prefix` / `tags`. Confirmed.
- `writer.rs:WriteError::TooManyCommits { session_id, commit_count, max }` with `MAX_FAN_OUT_PER_SESSION = 100`. Test `should_reject_session_with_over_100_commit_shas_cleanly` asserts the specific variant via `match err { WriteError::TooManyCommits { session_id, commit_count, max } => { assert_eq!(commit_count, 101); assert_eq!(max, MAX_FAN_OUT_PER_SESSION); }, other => panic!(...) }`. Correct.
- Sentinel `COMMIT_SHA_NONE = "__NONE__"` — double-underscored, lowercase-hex-disjoint vs `^[0-9a-f]{7,40}$`. Safe.
- `Writer::from_env` calls `ensure_tables` at construction; `ensure_tables` matches `ResourceInUseException` via `is_already_exists` (downcasts `SdkError<CreateTableError>` → `is_resource_in_use_exception()`), then `verify_existing_schema` DescribeTable's existing shape. Idempotent. Schema drift surfaces as `SchemaError::SchemaMismatch` — good.
- No test hits real DDB-Local; `MockWriter` records transact items without SDK I/O. Confirmed.
- Gates in `/tmp/review-m2-4`: fmt/clippy clean, `cargo test --workspace` → 242 passed.

## M4-3 (recall/poller-ingestion-sink @ 3759de9)
- `NormalizedIssue` (issue-poller/src/normalize.rs) fields: issue_number, repo, title, body, state (String), labels, assignees, author, created_at, updated_at, closed_at, html_url, dedupe_key — 13.
- `IssueIngestRequest` (ingestion-service/src/types.rs:39) fields: issue_number, repo, title, body, state (IssueState), labels, assignees, author, created_at, updated_at, closed_at, html_url, dedupe_key — 13. Perfect parallel.
- `state: String("open"/"closed")` on the wire maps into `IssueState` via `#[serde(rename_all = "lowercase")]` — cleanly.
- `IssueSink` trait: `pub trait IssueSink: Send + Sync { async fn write(&self, issue: &NormalizedIssue) -> Result<(), SinkError>; }`. Single method. `Send + Sync` present; `'static` implicit via trait-object default lifetime rules for `Arc<dyn IssueSink>`.
- `HttpSink::Debug` elides `auth_secret` as `<redacted>`. clap attrs `hide = true, hide_env_values = true` on `--ingestion-auth-secret`. Mirrors M1-6 pattern.
- Idempotency: M4-3 scope-correctly leaves dedup to the ingestion service (M4-2b). `ingestion-service/src/types.rs` + tests/api.rs already enforce `dedupe_key` well-formedness; re-sending is a no-op.
- Gates in `/tmp/review-m4-3`: fmt/clippy clean, `cargo test --workspace` → 247 passed.

## Cross-branch
- Cargo.lock diffs: M3-2 adds async-trait/reqwest/wiremock to `query-service` deps; M4-3 adds async-trait to `issue-poller` deps; M2-4 has no Cargo.lock change (inherits aws-sdk-* from workspace). All additive.
- File overlap: only `state/review-queue.md` + `state/roadmap.md` are shared across branches (orchestrator state — trivial 3-way resolve). Production code disjoint.
- All three session artifacts have valid 26-char Crockford ULIDs. Metadata contains schema_version=1, started_at, repo, branch, tags, ingested=false.

## Verdicts
- M3-2 → APPROVE. All gates green, upstream contract confirmed, over-fetch verified both ways, filter excludes log chunks, AppState migration preserved M3-1 coverage.
- M2-4 → APPROVE. Schema + GSI match PLAN §3.5. TooManyCommits test asserts variant. Sentinel is safe. `ensure_tables` is idempotent. No real DDB-Local dependence.
- M4-3 → APPROVE. Field-for-field match. Single-method trait. Auth redaction. Idempotency correctly delegated.

All three within the established thin-HTTP-client / scope-fence / snake_case decisions; nothing novel — no `decisions.md` entry.
