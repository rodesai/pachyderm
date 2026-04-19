# Summary

## Outcome

Shipped M3-1: new `query-service` binary + lib crate, branch
`recall/query-service-skeleton` off `main@a9cd4bc`. Axum scaffolding with
`/healthz` (no auth) and `POST /v1/context` (bearer auth) wired. Handler is a
stub that validates the request shape and returns `{"results":[]}`; real
semantic + commit branches land in M3-2..M3-5.

## What shipped

- `query-service/Cargo.toml` — bin + lib, workspace deps, `axum-test = "16"`.
- `query-service/src/{main,lib,auth,routes,types}.rs`.
- `query-service/tests/api.rs` — 10 given/when/then `should_*` tests.
- Root `Cargo.toml` — `"query-service"` added to `[workspace.members]`.
- Session artifact under `.agent-sessions/01JS8V2WR2QRYRV3MBPNKNXY4F/`.

## Design notes

- Port 8081 by default (ingestion-service owns 8080).
- `AuthState` has a manual `Debug` that redacts the secret — proactively
  addresses the M1-2 reviewer's non-blocking concern.
- `ContextRequest::validate` runs before lookup work so we can short-circuit
  on obvious bad input without paying for an embedding round trip.
- `ContextResult::source_type` is a `String` (not an enum) — the handler just
  passes through whatever the ingestion pipeline wrote. Tests pin the
  `snake_case` convention with a round-trip assertion against
  `session_summary`.

## Checks

- `cargo fmt` clean.
- `cargo clippy --workspace --all-targets -- -D warnings` clean.
- `cargo test --workspace` green; 10 of 10 new tests pass, existing suites
  unchanged.
- Smoke: healthz 200, missing-auth 401, valid-auth 200 empty results,
  empty-prompt 400.

## Follow-ups (explicitly out of scope for M3-1)

- M3-2: semantic branch (embed prompt, vector search with repo filter).
- M3-3: commit branch (commit-to-sessions GSI lookup and scoring).
- M3-4: merge + rerank.
- M3-5: secondary endpoints `GET /v1/sessions/{id}` and
  `GET /v1/issues/{repo}/{number}`.
