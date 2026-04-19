# Log — M4-2a worker-3 (2026-04-19)

- 18:12Z  Branched `recall/ingestion-issues-stub` from `652392d` (main tip).
- 18:14Z  Read PLAN.md §3.3/§3.4, `ingestion-service/src/{lib,routes,auth,main}.rs`
  (M1-2 pattern), `query-service/src/{routes,types}.rs` (analogous validate-first
  stub), and `issue-poller/src/normalize.rs` (field shape + dedupe-key contract).
- 18:16Z  Scaffolded `ingestion-service/src/types.rs`: `IssueIngestRequest` with
  all 13 fields from PLAN.md §3.3. `IssueState` is a 2-variant enum with
  `#[serde(rename_all = "lowercase")]`. `ValidationError` has six variants
  (empty title, malformed repo, three timestamp errors, dedupe mismatch).
- 18:18Z  Decision on repo-shape validator: pulled in no `regex` crate (not in
  workspace). Hand-rolled `is_valid_repo` in ~10 lines — equivalent to
  `^[A-Za-z0-9._-]+/[A-Za-z0-9._-]+$`. Kept `REPO_PATTERN` const for error
  messages and doc-string consistency with `schemas/session.v1.json`.
- 18:19Z  `dedupe_key` check compares against `format!("{}#{}@{}", repo, issue_number, updated_at)`.
  Catches the confused-deputy case where a client mis-stamps any of the three
  components while the rest of the payload looks fine.
- 18:21Z  Added `issues_stub` to `routes.rs` — same validate-first pattern as
  `query_service::routes::context_stub`: 400 on validation failure, 501 on
  success.
- 18:22Z  `lib.rs`: `pub mod types;` + `.route("/v1/issues", post(routes::issues_stub))`
  inside the protected router, so the existing `require_bearer` middleware wraps it.
- 18:23Z  `Cargo.toml`: `time = { workspace = true }`. Workspace already promotes
  `formatting`/`parsing`/`macros`, so no feature additions needed per task (a).
- 18:25Z  Wrote 7 unit tests in `types.rs::tests` + 9 new integration tests in
  `tests/api.rs` (including the three 401 / 501 / 400 variants called out by
  the task). `cargo build -p ingestion-service` → clean.
- 18:28Z  `cargo test -p ingestion-service` → 21 passed (7 unit + 14 integration).
- 18:30Z  `cargo clippy --workspace --all-targets -- -D warnings` → clean.
- 18:31Z  `cargo test --workspace` → 107 passed across 12 test binaries / doc-tests.
- 18:32Z  Smoke run: `RECALL_INGESTION_AUTH_SECRET=smoke cargo run -p ingestion-service`
  then curl — valid payload → `501 {"status":"not_implemented","task":"M4-2b"}`,
  broken dedupe_key → `400` with explicit expected/actual in the `reason`, no
  auth → `401 {"error":"unauthorized"}`. All three match expectations.
- 18:33Z  Commit `df9f9fe`: `recall[M4-2a]: POST /v1/issues endpoint skeleton …`.
- 18:34Z  Wrote this session artifact; validated `metadata.json` via
  `recall_schema::validate_session_metadata_bytes` (one-shot driver binary).
  Will append a second stamping commit with the SHA immediately after.
