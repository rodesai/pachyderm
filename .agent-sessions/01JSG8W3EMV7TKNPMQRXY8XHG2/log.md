# Log

## Investigation

- Read PLAN.md §3.5 (Consumer loop), §3.8 (commit fan-out option b),
  plus `consumer/src/{runner,writer,collector_source,proto}.rs` and
  the `crates/recall-{embed,chunk,common}/` crates.
- Baseline test count: `cargo test --workspace` → 195 passed.
- Branch cut from `main@c47a93c`.

## Upstream investigation

- Looked at `~/.cargo/git/checkouts/opendata-a7ae71fb78fee435/de7dbd9/vector/`.
- Found `vector/src/server/{handlers,request,vector}.rs` — upstream
  exposes a self-hosted axum server with `POST /api/v1/vector/write`,
  parameterized JSON/protobuf via Content-Type.
- `vector::VectorDb` exists as a lib but pulls SlateDB + the full
  storage engine — too heavy to use directly from the consumer.
- NO dedicated `opendata-vector-client` crate published. Decision:
  roll a thin reqwest-over-JSON wrapper in `consumer/src/vector_client.rs`.
- Pinned wire contract from `JsonWriteRequest` in
  `vector/src/server/request.rs`: top-level key is `upsertVectors`
  (camelCase), vectors carry `id` + `attributes` map, the `vector`
  attribute is mandatory and must be a numeric array. Default server
  port is 8080 (upstream default) / 7700 (compose exposes it on 7700).

## Implementation

1. Created `consumer/src/vector_client.rs`:
   - `Vector` struct (`id`, `source_type`, `document_id`, `commit_sha`,
     `embedding`).
   - `VectorClient` trait, `HttpVectorClient` impl with `from_env`
     reading `RECALL_VECTOR_ENDPOINT`, `MockVectorClient`.
   - Serialization tested for required `vector` attribute,
     `commit_sha` absence when None, camelCase wrapper key.

2. Created `consumer/src/chunking.rs`:
   - `ChunkerBundle` with `strategy_for(ChunkSource)` returning
     `&dyn ChunkStrategy`. Logs → `TokenWindow(1000, 100)`, rest →
     `SingleChunk`.

3. Reshaped `consumer/src/writer.rs`:
   - Added `Arc<dyn Embedder>`, `Arc<dyn VectorClient>`,
     `Arc<ChunkerBundle>` to `Writer`.
   - Added `Chunk`, `Embed`, `Vector` variants to `WriteError`.
   - Added `chunk_source: ChunkSource` to `Entry`.
   - Implemented pipeline: S3 → chunk → embed → fan-out → vector
     upsert → DDB.
   - Added `fan_out_vectors` helper (chunk-major ordering).
   - `MockWriter` gained `with_pipeline` for tests that assert on
     chunks/vectors produced.

4. Updated `consumer/src/runner.rs` — runner now defaults
   `Entry.chunk_source = SessionLogChunk`. Existing 18 M1-5 tests
   pass unchanged.

5. Updated `consumer/src/main.rs` — constructs `MockEmbedder::default_1024()`,
   `HttpVectorClient::from_env()`, `default_bundle()` and threads
   them into `Writer::from_env`.

6. Updated `consumer/Cargo.toml` — added path deps on recall-chunk,
   recall-embed, recall-common, and `reqwest` from workspace.

## Test results

- `cargo test --workspace`: 221 passed (+26 over baseline 195).
- `cargo clippy -p recall-consumer --all-targets -- -D warnings`: green.
- `cargo fmt` run on my scope.
- Workspace clippy shows pre-existing errors in `cli/src/commands/push.rs`
  and `cli/src/push.rs` — untracked files from another in-flight
  worker. Per task fence "Do NOT touch cli/", I did not modify those
  files. The consumer scope is clean.

## New test names (all given/when/then, all `should_*`)

vector_client:
- should_record_upsert_calls_on_mock
- should_return_error_when_mock_configured_to_fail
- should_noop_on_empty_upsert_against_http_client
- should_build_write_url_by_appending_path
- should_trim_trailing_slash_from_endpoint
- should_serialize_vector_to_wire_with_required_attributes
- should_omit_commit_sha_attribute_when_none
- should_wrap_upsert_vectors_under_camel_case_key
- should_surface_http_error_as_upsert_error

chunking:
- should_pick_single_chunk_for_summary_prompt_issue
- should_pick_token_window_for_session_log

writer (new):
- should_chunk_and_embed_log_entries_with_token_window
- should_single_chunk_session_summary_source
- should_fan_out_vectors_per_commit_sha
- should_emit_single_vector_with_none_commit_when_shas_empty
- should_not_ack_when_vector_upsert_fails
- should_write_in_order_s3_embed_vector_ddb
- should_preserve_existing_s3_then_ddb_ordering_without_regression
- should_fan_out_vectors_chunk_major_when_multiple_commits
- should_map_chunk_source_to_vector_source_type
