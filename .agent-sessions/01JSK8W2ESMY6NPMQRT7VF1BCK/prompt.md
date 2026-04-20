# Initial prompt

Worker-2 / task M5-3 — "End-to-end dogfood smoke" — Phase 1 exit gate.

Extend `compose-smoke/src/main.rs` to do the full pipeline round-trip:
`recall init` → `recall log` → `recall push` → Consumer processes the
batch → assert MinIO raw blob + DDB row + vector-db upsert → `recall
query` returns the just-pushed session as a top hit (both semantic and
commit branches).

Deliverables:
1. Three new steps (7/8/9) in compose-smoke: vector-upsert wait, recall
   query --json semantic branch, recall query --commits commit branch.
2. CI workflow: start query-service as a background process; preflight
   opendata-vector image; export skip flag to the smoke when unavailable;
   teardown.
3. compose/smoke.sh: mirror the CI wiring.
4. Unit tests: should_wait_for_vector_upsert_within_timeout,
   should_parse_recall_query_json_response,
   should_extract_matching_result_by_source_id,
   should_reject_response_with_zero_results,
   should_accept_score_in_bounded_range.
5. Promote opendata-vector healthz from tolerated to required when
   image is pullable; keep tolerated otherwise.
6. Session artifact + dogfood commit.

Branch: `recall/compose-smoke-e2e` off `main` @ `07e6e6b`. Do NOT touch
cli/, consumer/, ingestion-service/, query-service/, crates/, etc.
