# Summary — M2-3: Consumer wires embedder + opendata-vector upsert

## What shipped

- New `consumer/src/vector_client.rs` — thin reqwest client against
  `opendata-vector`'s `POST /api/v1/vector/write` endpoint. Upstream
  exposes only an axum HTTP server + a lib-level `VectorDb` that pulls
  SlateDB, so rolling our own was the clean option. Defines
  `VectorClient` trait, `HttpVectorClient` production impl, and
  `MockVectorClient` for tests. Emits the JSON shape upstream's
  `JsonWriteRequest` expects (camelCase top-level `upsertVectors`,
  attributes map with magic `vector` field, snake_case metadata keys).
  Content-Type `application/protobuf+json` chosen because upstream's
  body sniffer treats anything else as binary protobuf.

- New `consumer/src/chunking.rs` — `ChunkerBundle` holds one
  `SingleChunk` and one `TokenWindow(1000, 100)` instance and routes
  per `ChunkSource` at `process_entry` time. Owning both instances
  up-front avoids re-allocating a `CoreBPE` per entry.

- `consumer/src/writer.rs` reshape — `Writer` now holds
  `Arc<dyn Embedder>`, `Arc<dyn VectorClient>`, and
  `Arc<ChunkerBundle>`. The `process_entry` pipeline is now
  S3 → chunk → embed → fan-out → vector-upsert → DDB, with the
  fan-out implemented as one vector per `(chunk, commit_sha)` (PLAN
  §3.8 option b) and a fallback to one per chunk (commit_sha=None)
  when the session has no commit_shas. `Entry` gained a
  `chunk_source: ChunkSource` field; the runner defaults it to
  `SessionLogChunk` (TokenWindow is a safe superset of SingleChunk for
  short bodies). `MockWriter` gained an optional `MockPipeline` so
  tests can assert on produced chunks + vectors.

- `consumer/src/main.rs` — constructs `MockEmbedder::default_1024()`
  (Phase-1 default per M2-1 decision), `HttpVectorClient::from_env()`,
  and `default_bundle()`, threads them into `Writer::from_env`.

## Key decisions

1. No upstream Rust client existed — investigated
   `~/.cargo/git/checkouts/opendata-*/vector/` and confirmed upstream
   publishes `vector::VectorDb` (requires SlateDB) plus an axum HTTP
   server but no dedicated client crate. Rolling a reqwest wrapper
   matched the task's stop-or-roll decision tree without a structural
   surprise.

2. Per PLAN §3.8 option (b) fan-out is chunk-major — vectors for
   chunk 0 across all commits precede chunk 1 across all commits. This
   keeps `MockVectorClient::all_vectors()` deterministic for test
   assertions and aligns with the "every chunk represented at least
   once" invariant when `commit_shas` is empty.

3. Entry gains `chunk_source` but defaults to `SessionLogChunk` —
   the runner doesn't yet have the per-entry IngestMetadata
   discriminator from M1-3b, so defaulting to TokenWindow is a safe
   superset (collapses to a single chunk for short bodies).

4. Error containment + ack withholding — vector failure surfaces
   as `WriteError::Vector` which propagates up through the runner as
   `RunError::Write`, which blocks the ack. Same leaky-orphan tradeoff
   from M1-5; M2-5 will make the slice safely re-playable.

## Tests

- 34 new consumer unit tests (vector_client, chunking, writer) plus
  the inherited 9 integration tests. The 7 task-mandated new tests
  all ship plus additional defensive coverage.
- Workspace total: 195 → 221 tests (+26).

## What is NOT in this change

- `commit_to_sessions` GSI (M2-4).
- `last_ingest_sequence` restart + exactly-once (M2-5).
- Query Service vector search (M3).
- Real Voyage/Claude embedders (Phase 2 / D2).
