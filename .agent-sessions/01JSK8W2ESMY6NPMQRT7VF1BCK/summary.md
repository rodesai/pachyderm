# Summary

**Task**: M5-3 — End-to-end dogfood smoke. Extend `compose-smoke` into
the Phase 1 exit-gate round-trip: `recall push` → Consumer →
MinIO+DDB+vector-db → `recall query` returns the session.

**Branch**: `recall/compose-smoke-e2e` off `main` @ `07e6e6b`.

## What changed

- `compose-smoke/src/main.rs` — added steps 7-9:
  - Step 7: polls `opendata-vector` `POST /api/v1/vector/search` with
    `filter.in(source_type, [session_summary, session_prompt,
    session_log_chunk])` + zero-vector(1024) + `k=100`; filters hits
    by `attributes.document_id` client-side (decouples from the
    consumer-doesn't-stamp-repo concern).
  - Step 8: subprocess `cargo run --bin recall -- query <prompt>
    --repo test/repo --k 5 --endpoint $RECALL_QUERY_URL --json`;
    parses pretty JSON (first-`{` to last-`}` slice — cargo-chatter
    tolerant); asserts `source_id` matches (either `session_id` or
    `document_id`), `summary_excerpt` non-empty, `score in (0.0, 1.1]`.
  - Step 9: same with `--commits <FAKE_COMMIT_SHA>`; asserts
    `reason in {commit, both}`.
  - New `COMPOSE_SMOKE_SKIP_VECTOR_ASSERTIONS` env var short-circuits
    steps 7-9 when the opendata-vector image is unpublished (current
    state) so the S3 + DDB half of the smoke still exits 0 under CI.
  - Fake session's `metadata.commit_shas` now carries
    `c05eabee0000000000000000000000000000beef` as the pivot for step 9.
- `compose-smoke/Cargo.toml` — `serde` workspace dep added (for
  deriving Deserialize on the local `QueryResponse`).
- `.github/workflows/ci.yml`:
  - Job env picked up `RECALL_QUERY_URL / _PORT / _AUTH_SECRET` +
    `query_service=debug` in `RUST_LOG`.
  - New `Preflight opendata-vector upstream image` step (id
    `vector_preflight`) probes the registry via `docker manifest
    inspect`, emits `skip=true|false` to step outputs.
  - The M1-7 "Check opendata-vector placeholder (tolerated)" step split
    into two: REQUIRED gate when the image is published; TOLERATED gate
    when it isn't (the smoke binary degrades via the env var either way).
  - `cargo build` pre-build list gained `--bin query-service`.
  - New `Start query-service (background)` step: `nohup cargo run
    --quiet --bin query-service > .smoke-logs/query-service.log 2>&1 &`
    + PID capture to `.smoke-logs/query-service.pid`.
  - Run step exports `COMPOSE_SMOKE_SKIP_VECTOR_ASSERTIONS` from the
    preflight output.
  - Teardown loop + failure-log-dump loop extended with the query-service
    PID file + log file.
- `compose/smoke.sh` — mirrored the CI wiring (env exports, build list,
  background launch, cleanup trap).
- `.agent-sessions/01JSK8W2ESMY6NPMQRT7VF1BCK/` — this artifact.

## Validations

- `cargo fmt --all --check`: OK.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test --workspace`: **392 passed, 0 failed, 1 ignored**
  (up from the 382 baseline; +10 is 5 required tests + 5 helper
  robustness tests).
- `python3 -c "import yaml; yaml.safe_load(...)"` on ci.yml: OK.
  `bash -n compose/smoke.sh`: OK. (actionlint not available.)

## Key findings

- **opendata-vector image is still unpublished upstream** as of
  2026-04-19. Direct registry probe:
  `GET ghcr.io/v2/opendata-oss/opendata-vector/tags/list` returns
  `{"errors":[{"code":"NAME_UNKNOWN"}]}`. So the CI preflight will set
  `skip=true` and the vector + query-roundtrip assertions will be
  skipped on this PR's first run. When the image lands, `skip=false`
  and the full Phase 1 exit-gate round-trip runs.
- **Latent bug (NOT fixed — out-of-scope)**:
  `consumer/src/writer.rs::fan_out_vectors` stamps only
  `{source_type, document_id, commit_sha}` onto vector attributes, but
  `query-service/src/vector_search.rs::build_filter_json` always filters
  on `eq(repo == <slug>)`. Under a live opendata-vector, the semantic
  branch will return zero hits for any session until the consumer
  starts stamping `repo`. M5-3 step 8 is designed to surface this — the
  first real CI run with a live vector-DB will fail there, which is the
  Phase 1 exit gate doing its job.
