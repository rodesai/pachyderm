# Worker-1 summary — M3-4 (merge / rerank + S3 excerpt decoration)

Branch `recall/query-merge-rerank` from `main` @ `35df343`. Replaces the
M3-3 placeholder concat in `query-service/src/routes.rs` with the real
merge step from PLAN §3.6 and adds S3-backed excerpt decoration.

## What changed

- **`query-service/Cargo.toml`** — added `aws-sdk-s3` + `aws-config`
  workspace deps (already at workspace scope; consumer wired them in
  M1-5) and a workspace-scoped `futures = "0.3"` so the routes handler
  can use `futures::future::join_all` for the parallel excerpt fetch.
- **`query-service/src/s3_client.rs`** (new) — `S3ExcerptClient` trait,
  `HttpS3ExcerptClient` (`aws_sdk_s3::Client` wrapper, `from_env` reads
  `RECALL_S3_ENDPOINT` / `RECALL_S3_BUCKET_RAW`, mirroring
  `consumer/src/writer.rs::Writer::from_env`), and
  `MockS3ExcerptClient` for tests. Key construction duplicates the
  literal `{type}/{repo}/{source_id}/{document_id}.json` format from
  `consumer::Entry::s3_key` rather than depending on the consumer crate
  (the schema is stable per PLAN §3.5; cross-crate dep would be heavier
  than the duplication). `extract_excerpt` parses the body as JSON and
  pulls the `summary` field if present, otherwise returns the raw body
  verbatim; truncates to 300 chars on UTF-8 char boundaries (NOT
  bytes). NoSuchKey degrades to `Ok(None)` so the handler can
  distinguish "doc not yet ingested" from a transient failure without
  inspecting an error string.
- **`query-service/src/merge.rs`** (new) — `merge_branches(semantic,
  commit, k)` performs the PLAN §3.6 union by `source_id`, computes
  `score = max(semantic, commit) + 0.1` bonus iff both branches
  contributed, sorts by score descending, truncates to `k`. `reason`
  becomes `"both"` when both branches contributed, otherwise propagates
  the surviving branch's `"vector"` / `"commit"` reason. Multiple
  semantic hits sharing a `source_id` (e.g. summary + prompt chunks of
  the same session) collapse to the highest-scored entry. Commits are
  unioned across branches when both contributed — the commit-branch
  carries the full `matched_commits` list, the semantic-branch may
  carry one `commit_sha` attribute, and dedupe preserves both.
- **`query-service/src/routes.rs`** — handler now calls
  `merge_branches(...)` then fans out one `s3_client.fetch_excerpt()`
  per surviving result via `futures::future::join_all`. Per-result
  fetch failure logs `warn!` and leaves `summary_excerpt = ""` rather
  than failing the whole request. Trace log updated to record
  `pre_merge_count` + final `hit_count`.
- **`query-service/src/lib.rs`** — `AppState` extended with
  `s3_client: Arc<dyn S3ExcerptClient>`; new `merge` and `s3_client`
  modules registered; new types re-exported.
- **`query-service/src/main.rs`** — production wiring builds
  `HttpS3ExcerptClient::from_env()` alongside the existing DDB +
  vector clients.
- **`query-service/tests/api.rs`** — extended the test-server builder
  with `server_with_all(...)` taking the S3 client; added the four
  M3-4 integration tests required by the task brief.

## Test counts

Workspace baseline: 324 (per task brief). After M3-4: **348 passing,
0 failing** (+24 new tests across `merge.rs` (10), `s3_client.rs` (10
— 8 sync, 2 async), and `routes.rs` (2) + `tests/api.rs` (4)).

`cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`,
`cargo test --workspace`: all clean.

## Merge math sanity check

Reproduced the PLAN §3.6 specification cleanly:
- Semantic 0.5 + commit 0.7 (same source_id) → max=0.7 + 0.1 = **0.8**.
- Semantic 0.5 + commit 1.0 (same source_id) → max=1.0 + 0.1 = **1.1**.
- Semantic 0.6 alone → **0.6**, reason=`vector`, no bonus.
- Commit 0.4 alone → **0.4**, reason=`commit`, no bonus.

## Source_id contract observation

Both branches populate `ContextResult.source_id` with the underlying
document identifier:
- **Semantic branch** (`semantic::hit_to_context_result`) reads
  `attributes.document_id` from the vector hit, which the consumer
  writes as the document ULID. For session_summary / session_prompt
  the `document_id` collapses with the `source_id` segment in the S3
  key (a session has one summary doc, one prompt doc per ingest); for
  issues the `document_id` IS the issue's dedupe-key-derived ULID.
- **Commit branch** (`commit_branch::run_commit_branch`) sets
  `source_id = SessionMatch.session_id`, the session ULID joined
  through the `commit_to_sessions` GSI.

For dedupe-by-source_id between the two branches to work end-to-end
(per PLAN §3.6), the semantic-branch's `document_id` must match the
commit-branch's `session_id` for session entries. In the consumer
(`consumer/src/writer.rs::Entry::s3_key`) the S3 path uses
`session_metadata.session_id` for the `source_id` segment, which is
also written into the DDB row's PK on the commit branch. The vector
attribute `document_id` is set by the consumer to the per-document
ULID assigned at ingest — for a session summary that's currently the
session_id (single summary document per session). This holds for the
prototype but is implicit; flagged for future tightening (the
ingestion service may grow to assign distinct document ULIDs per
file, at which point a separate `session_id` attribute should be
added to the vector schema and the merge dedupe key updated).

For S3 key construction in the handler the same collapse applies: we
pass `source_id` for both `source_id` and `document_id` segments to
`HttpS3ExcerptClient::build_key`. A doc-comment in
`routes::decorate_with_excerpts` flags this as a follow-up once the
SoR exposes "primary document for session".

## Scope fence

No touches to `cli/`, `consumer/`, `ingestion-service/`, `issue-poller/`,
`crates/`, `schemas/`, `compose/`, `.github/`, `state/`. No M3-5 or
M3-6 work. No real S3/MinIO contact in tests (`MockS3ExcerptClient`
covers every test path; one wire-format unit test for `build_key`
locks the consumer-compatible path format). No PR opened, no push.
