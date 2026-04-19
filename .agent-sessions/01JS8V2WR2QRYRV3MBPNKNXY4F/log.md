# Log

## Read context

- CLAUDE.md (agent conventions, build commands, test style).
- PLAN.md section 3.6 (Query Service endpoint contract).
- ingestion-service/src/{main,lib,auth,routes}.rs — the M1-2 skeleton.
- crates/recall-common/src/lib.rs — ChunkSource snake_case variants.
- schemas/session.v1.json — session metadata schema.

## Scaffold

- Created worktree and branch `recall/query-service-skeleton` from `a9cd4bc`.
- Added `"query-service"` to `[workspace.members]` in root Cargo.toml.
- Authored `query-service/Cargo.toml` — binary and lib crate, workspace deps
  plus dev-dep `axum-test = "16"` pinned to axum 0.7 compat.
- Authored `src/main.rs` — reads RUST_LOG, RECALL_QUERY_PORT (default 8081),
  RECALL_QUERY_AUTH_SECRET, binds 0.0.0.0:<port>, serves
  `query_service::router_with_state(AuthState::new(secret))`.
- Authored `src/lib.rs` — exports `AuthState` and `router_with_state`.
- Authored `src/auth.rs` — `AuthState` with manual `Debug` that redacts the
  secret, constant-time bearer comparison via `subtle::ConstantTimeEq`.
  Returns 401 `{"error":"unauthorized"}` on missing, malformed, or wrong
  secret.
- Authored `src/types.rs` — `ContextRequest`, `ContextResponse`,
  `ContextResult`, plus `ValidationError` (thiserror) used by
  `ContextRequest::validate` — enforces non-empty prompt, non-empty repo,
  `k` in 1..=100.
- Authored `src/routes.rs` — `healthz()` returns `ok`, `context_stub()`
  validates and returns empty results with a tracing info line flagging
  "M3-2+ not yet implemented". 400 on validation failure with `error` and
  `reason` keys.

## Tests

- `tests/api.rs` with ten given/when/then `should_*` tests covering healthz
  without auth, 401 on missing and wrong secret, 200 empty results with auth,
  400 on empty prompt, empty repo, k=0, k=101, serde defaults for
  `commit_shas` and `include_issues`, and `source_type` snake_case round-trip.

## Verify

- `cargo fmt` clean.
- `cargo clippy --workspace --all-targets -- -D warnings` clean.
- `cargo test --workspace` green — 10 of 10 query-service tests pass; all
  other crate test suites remain green.

## Smoke

Ran `RECALL_QUERY_AUTH_SECRET=smoke cargo run -p query-service` on port 8081:

- GET /healthz → 200 ok
- POST /v1/context (no auth) → 401 `{"error":"unauthorized"}`
- POST /v1/context `-H 'Authorization: Bearer smoke' -d '{"prompt":"x","repo":"a/b"}'`
  → 200 `{"results":[]}`
- POST /v1/context with empty prompt → 400
  `{"error":"invalid_request","reason":"prompt must not be empty"}`

## Session artifact

`.agent-sessions/01JS8V2WR2QRYRV3MBPNKNXY4F/` — 26-char ULID, four files,
tags `["worker-2", "phase-1", "m3-1"]`. Validated via
`recall_schema::validate_session_metadata_bytes` in the test suite (see
`validates_fixtures.rs` which checks every metadata under `.agent-sessions/`).
