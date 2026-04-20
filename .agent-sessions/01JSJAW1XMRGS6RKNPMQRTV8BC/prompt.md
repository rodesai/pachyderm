# Initial prompt — Worker-1 M3-4

Task **M3-4** on branch **`recall/query-merge-rerank`**. Replaces the
M3-3 concat placeholder in `query-service/src/routes.rs` with the real
merge / rerank / S3 excerpt decoration pipeline from PLAN §3.6.

Per PLAN §3.6 "Merge":

> Score = max(semantic_score, normalized_commit_score) + 0.1 bonus if
> both branches contributed.
> Truncate to k.
> Decorate with excerpts from S3 (pre-fetched summaries are small enough
> to fetch synchronously).

## Deliverables

1. `query-service/Cargo.toml` — add `aws-sdk-s3` + `aws-config`
   workspace deps and `futures` for `join_all`.
2. `query-service/src/s3_client.rs` (new) — `S3ExcerptClient` trait,
   `HttpS3ExcerptClient` (mirrors `consumer/src/writer.rs::Writer` S3
   key format `{type}/{repo}/{source_id}/{document_id}.json`), and
   `MockS3ExcerptClient`. Excerpts: first ~300 chars of the JSON
   `summary` field, or the full body for non-JSON content.
3. `query-service/src/merge.rs` (new) — `merge_branches(semantic,
   commit, k)` performing union-by-`source_id`, score = max(semantic,
   commit) + 0.1 bonus when both branches contributed, sort desc,
   truncate to k.
4. `query-service/src/routes.rs` — replace the concat+truncate
   placeholder with `merge_branches(...)` + parallel S3 excerpt fetch
   via `futures::future::join_all`. S3 fetch failures degrade
   gracefully (warn-log + empty excerpt).
5. `query-service/src/lib.rs` — extend `AppState` with `s3_client:
   Arc<dyn S3ExcerptClient>`. Production `router_with_state` is
   wired by `main.rs` via `HttpS3ExcerptClient::from_env()`.
6. Tests (given/when/then, `should_*`) per the task brief in
   `merge.rs`, `s3_client.rs`, and `tests/api.rs`.
7. This session-artifact dogfood at
   `.agent-sessions/01JSJAW1XMRGS6RKNPMQRTV8BC/`.

## Constraints

- `cargo fmt && cargo clippy --workspace --all-targets -- -D warnings
  && cargo test --workspace` must stay green.
- Do NOT touch M3-5 (secondary endpoints) or M3-6 (recall query CLI).
- Do NOT hit real S3/MinIO from tests; use the mock.
- Do NOT push or open a PR.
