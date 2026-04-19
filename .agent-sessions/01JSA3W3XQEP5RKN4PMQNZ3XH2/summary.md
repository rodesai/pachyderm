# Summary (session artifact) — M4-2a worker-3

Required session artifact per PLAN.md section 3.1.

## Scope

Worker-3, wave 5 of phase-1 orchestrator loop. Branch
`recall/ingestion-issues-stub` off `652392d`. Task M4-2a: ship the
`POST /v1/issues` stub endpoint parallel to M1-2's `POST /v1/sessions`.

## Changes landed (commit `df9f9fe`)

- `ingestion-service/src/types.rs` (new). `IssueIngestRequest` with the 13
  fields from PLAN.md section 3.3; `IssueState` 2-variant lowercase enum;
  `ValidationError` via `thiserror` with six variants. `validate()` checks
  non-empty title, repo shape against `^[A-Za-z0-9._-]+/[A-Za-z0-9._-]+$`
  (hand-rolled in ~10 lines, no `regex` crate added), RFC 3339 parse of
  `created_at` / `updated_at` / optional `closed_at`, and `dedupe_key`
  consistency with `repo` / `issue_number` / `updated_at`.
- `ingestion-service/src/routes.rs`. `issues_stub` handler, validate-first
  pattern (400 on failure; 501 otherwise).
- `ingestion-service/src/lib.rs`. `pub mod types;` + `/v1/issues` wired into
  the protected sub-router behind the existing `require_bearer` middleware.
- `ingestion-service/Cargo.toml`. `time = { workspace = true }` (workspace
  dep already enables `formatting`/`parsing`/`macros`).
- `ingestion-service/tests/api.rs`. 9 new `should_*` integration tests.
- Cargo.lock got a single `+ time` line under `ingestion-service`.

## Verification

- `cargo fmt` clean.
- `cargo clippy --workspace --all-targets -- -D warnings` clean.
- `cargo test -p ingestion-service` → 21 passed (7 unit + 14 integration).
- `cargo test --workspace` → 107 passed across 12 binaries / doc-tests, 0 failed.
- Smoke run against `RECALL_INGESTION_AUTH_SECRET=smoke cargo run -p
  ingestion-service` returned 501 on valid payload, 400 on broken
  `dedupe_key`, 401 without auth.

## Key reasoning

- Kept the repo regex local (no dep on `recall-schema`) per task spec.
- Verifying `dedupe_key` against its components is a cheap confused-deputy
  guard — catches producer/consumer drift before indexing.
- Avoided pulling in `regex` for one pattern; hand-roll stays within the
  "no speculative abstractions" rule.

## Not done / punted

- M4-2b (`Ingestor::ingest` wiring) remains blocked on M1-3.
- No conflicts anticipated with worker-1 (cli/) or worker-2
  (issue-poller/); wave-5 workers are on disjoint paths.
