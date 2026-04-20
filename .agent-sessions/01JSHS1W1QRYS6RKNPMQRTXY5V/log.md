# Log

## 2026-04-20T08:02:11Z

M3-2 start: inspected upstream opendata-vector search endpoint at commit de7dbd9. Confirmed: POST /api/v1/vector/search with body {vector, k, filter}; filter uses {and: [{eq: {field, value}}, {in: {field, values}}]} per opendata/vector/src/server/request.rs JsonSearchRequest. Content-type application/protobuf+json per response.rs::is_binary_protobuf. Upstream SearchResponse -> {status, results: [{score, vector: {id, attributes}}]} with AttributeValueMessage flattening to scalar JSON values (proto.rs L58-72).

## 2026-04-20T08:02:23Z

Implemented VectorSearchClient trait + HttpVectorSearchClient (reqwest, mirroring Consumer's HttpVectorClient pattern per decisions.md 2026-04-20 thin-client rule) + MockVectorSearchClient (records calls; configurable hits and fail mode) in query-service/src/vector_search.rs. Trait lives locally in query-service per the thin-client decision: pushing search+upsert into recall-common would drag reqwest into every dependent and neither Consumer nor Query consumes the other's verb.

## 2026-04-20T08:02:32Z

Added semantic.rs: run_semantic_branch(embedder, vector_client, request) wraps the prompt as a Chunk tagged SessionPrompt (queries are prompt-shaped; the tag only seeds the mock embedder), embeds it, builds a {repo + source_types: [session_summary, session_prompt, issue]} filter, searches with k=request.k * 3 (PLAN §3.6 over-fetch for M3-4 rerank headroom), and maps each SearchHit to a ContextResult with reason=vector. Missing attributes are logged and skipped (defensive).

## 2026-04-20T08:02:40Z

Extended query-service/src/lib.rs with AppState { auth, embedder, vector_client } as the single Clone state bundle; router_with_state takes AppState now. routes.rs replaces context_stub with post_context(State<AppState>, Json<ContextRequest>) which validates -> semantic branch -> 200 with results, 400 on bad request, 500 with generic {error: internal_error} on embedder or vector-client failure (plus tracing::error! for ops). main.rs constructs AppState from env: MockEmbedder::default_1024() + HttpVectorSearchClient::from_env() reading RECALL_VECTOR_ENDPOINT.

## 2026-04-20T08:02:47Z

Tests: 11 unit tests (5 vector_search + 6 semantic) + 21 integration (10 M3-1 baseline migrated to AppState + 8 new M3-2 handler-level + 3 wiremock HTTP-level). Net: 256 workspace tests pass (baseline 234 + 22 new). cargo fmt / clippy -D warnings / cargo test --workspace all green. No cargo update run.
