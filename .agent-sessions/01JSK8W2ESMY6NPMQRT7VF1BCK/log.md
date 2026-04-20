# Log

## 2026-04-19T12:30:00Z

M5-3 Worker-2: branched `recall/compose-smoke-e2e` from `main` at
`07e6e6b`. Baseline `cargo test --workspace` = 382 passing. Read
compose-smoke/src/main.rs (M1-7 existing round-trip to DDB + MinIO),
.github/workflows/ci.yml (M1-7 nohup ingestion + consumer), compose/smoke.sh,
cli/src/commands/query.rs, consumer/src/main.rs + writer.rs +
vector_client.rs, query-service/src/vector_search.rs + routes.rs +
semantic.rs + commit_branch.rs + types.rs, PLAN.md §6 exit criteria.

## 2026-04-19T12:45:00Z

Probed upstream opendata-vector image publication state via the ghcr
REST API (no docker CLI available in this sandbox). Token + manifest
lookup: `ghcr.io/v2/opendata-oss/opendata-vector/tags/list` returns
`{"errors":[{"code":"NAME_UNKNOWN"}]}` — the image is STILL unpublished
as of today (2026-04-19). Per task brief's "pragmatic approach", this
means M5-3's vector + query assertions must degrade gracefully under CI
when the image is absent; `cargo check -p opendata-vector` (the library
dep) has been green since M0-8 + M3-2, so the Rust-side compile gate
stays intact.

## 2026-04-19T13:00:00Z

Surfaced a latent contract concern: `consumer/src/vector_client.rs::Vector`
stamps only `{id, source_type, document_id, commit_sha}` onto upserts,
but `query-service/src/vector_search.rs::build_filter_json` always
applies `eq(repo == <slug>)` to searches. Under real CI against a live
opendata-vector, the query-service semantic branch would return zero
hits for any session until the consumer starts stamping `repo` onto the
vector attrs. Step 7 (compose-smoke's direct vector-DB poll) sidesteps
by filtering only on `source_type` + filtering `document_id` client-side;
step 8 (the recall query round-trip) still depends on the query-service's
filter, which means M5-3 will surface this bug as an assertion failure
when the image ships. That is the Phase 1 exit gate's job — it's an
honest failure, not a test fake. Task explicitly forbids touching
consumer/ or query-service/, so leaving the bug visible is the correct
worker behaviour.

## 2026-04-19T13:25:00Z

Wrote compose-smoke/src/main.rs additions:
- `FAKE_COMMIT_SHA = c05eabee0000…beef` (40-char lowercase hex, passes
  the CLI's parse_commit_sha + the schema pattern) baked into the fake
  session's `metadata.commit_shas` so step 9 has a pivot.
- `MOCK_EMBED_DIMS = 1024` matches consumer's `MockEmbedder::default_1024`
  so the zero-vector search request isn't rejected by upstream for a
  dimension mismatch.
- `SmokeConfig` gained `query_url`, `query_auth_secret` (Option),
  `vector_timeout_secs`, `skip_vector_assertions`. `RECALL_QUERY_AUTH_SECRET`
  is required only when assertions are enabled — bad-config errors fire
  at load time rather than 60s into the DDB poll.
- Step 7: `wait_for_vector_upsert` polls `POST /api/v1/vector/search`
  with `filter.in(source_type, [session_summary, session_prompt,
  session_log_chunk])` + `vector=zeros(1024)` + `k=100`, client-side
  filters hits by `attributes.document_id`. Decouples from the repo-
  attribute concern noted above.
- Step 8: `run_recall_query` shells to `cargo run --bin recall -- query
  <prompt> --repo test/repo --k 5 --endpoint $RECALL_QUERY_URL --json`,
  parses the pretty-printed JSON (first-`{` to last-`}` slice — cargo
  chatter tolerant). `find_matching_result` accepts either
  `source_id == session_id` (commit branch) or `source_id == document_id`
  (semantic branch).
- Step 9: same plumbing with `--commits <FAKE_COMMIT_SHA>`. Asserts
  `reason ∈ {commit, both}`.
- `assert_query_result_plausible` enforces score ∈ (0.0, 1.1] and
  non-empty `summary_excerpt`.

## 2026-04-19T13:45:00Z

ci.yml updates:
- Added `RECALL_QUERY_URL / _PORT / _AUTH_SECRET` to job env.
- New preflight step `vector_preflight` (id=vector_preflight) probes the
  upstream image via `docker manifest inspect` and emits
  `skip={true,false}` to step outputs. The existing "opendata-vector
  placeholder (tolerated)" step now splits into two: a REQUIRED gate
  when `skip != true` (M5-3 needs the container) and a TOLERATED gate
  when the image is confirmed missing.
- `cargo build` pre-build list gained `--bin query-service`.
- New "Start query-service (background)" step: `nohup cargo run --quiet
  --bin query-service > .smoke-logs/query-service.log 2>&1 &`, PID
  captured to `.smoke-logs/query-service.pid`.
- `Run compose-smoke harness` step env block exports
  `COMPOSE_SMOKE_SKIP_VECTOR_ASSERTIONS` from the preflight output so
  the binary degrades gracefully.
- Teardown loop extended with `query-service.pid`; failure-log dump
  extended with `query-service.log`.

## 2026-04-19T13:55:00Z

compose/smoke.sh mirrored the CI wiring: new `RECALL_QUERY_*` env
exports; build/run list adds query-service; `QUERY_PID` captured;
cleanup trap kills it alongside the other two.

Added 8 unit tests to compose-smoke's `#[cfg(test)]` block (5 required
by task brief + 3 helper-robustness ones):
- should_wait_for_vector_upsert_within_timeout
- should_return_zero_hits_for_empty_search_response
- should_count_only_hits_matching_document_id
- should_parse_recall_query_json_response
- should_extract_matching_result_by_source_id
- should_reject_response_with_zero_results
- should_accept_score_in_bounded_range
- should_reject_empty_summary_excerpt
- should_build_vector_search_body_with_source_type_filter
- should_parse_env_bool_permissively

Test count moved 382 → 392 (+10). `cargo fmt --all --check`: OK after
one auto-format pass. `cargo clippy --workspace --all-targets -- -D
warnings`: clean after a round of `doc_markdown` + `doc_lazy_continuation`
+ `unreadable_literal` fixes. `cargo test --workspace`: 392 passing, 1
ignored (pre-existing cwd-race test), 0 failed.

## 2026-04-19T14:00:00Z

yaml.safe_load(.github/workflows/ci.yml): OK. bash -n compose/smoke.sh:
OK. No actionlint available in the sandbox.

Did NOT touch cli/, consumer/, ingestion-service/, query-service/,
crates/, issue-poller/, schemas/, state/. All changes confined to
compose-smoke/{Cargo.toml,src/main.rs}, .github/workflows/ci.yml,
compose/smoke.sh, and the session-artifact dir.
