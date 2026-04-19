# Worker-3 summary — M1-2 Ingestion Service skeleton

## What shipped

- New `ingestion-service/` crate (binary + lib) wired into the workspace.
  - `src/main.rs` — tracing init from `RUST_LOG`, binds
    `0.0.0.0:${RECALL_INGESTION_PORT:-8080}`, serves via `axum::serve`.
    Fails fast if `RECALL_INGESTION_AUTH_SECRET` is unset. `anyhow::Result`.
  - `src/lib.rs` — `router()` (env-driven) and `router_with_state(AuthState)`
    (test-only). `GET /healthz` is unprotected; `POST /v1/sessions` sits
    behind the auth middleware. `TraceLayer` at the outer layer.
  - `src/auth.rs` — axum middleware `require_bearer`, `AuthState` carrying
    the secret. Constant-time compare via `subtle`. 401 + JSON
    `{"error":"unauthorized"}` on missing / non-UTF-8 / non-`Bearer ` /
    mismatched token.
  - `src/routes.rs` — `healthz` ("ok"), `sessions_stub` (501 +
    `{"status":"not_implemented","task":"M1-3"}`).
- Integration tests `tests/api.rs` with `axum-test`: five `should_*` cases
  covering 200 on `/healthz`, 401 missing/wrong/malformed, 501 with valid
  auth. All green.
- Root `Cargo.toml`: added `ingestion-service` to `[workspace.members]`;
  promoted `axum`, `tower`, `tower-http`, `hyper`, `subtle` to
  `[workspace.dependencies]` so M3-1 / later services can share without
  version drift.

## Key decisions

- **`State` vs `Extension` for auth:** chose `State<AuthState>`. It gives
  compile-time typing at the middleware/handler boundary, pairs cleanly
  with `from_fn_with_state`, and lets the tests inject a fixed secret
  via `router_with_state` without touching process env.
- **Protected sub-router.** Built `/v1/*` as a separate `Router` with
  `route_layer(middleware::from_fn_with_state(...))` and merged it into
  the root router, so `/healthz` is provably outside the auth layer. The
  outer `TraceLayer` still covers everything.
- **Hand-rolled 401 vs `tower-http::auth`.** Per task brief, implemented
  the middleware directly. Under 20 lines. No new speculative dep.
- **axum-test version.** Task called for `axum-test = "17"`, but 17.x
  depends on axum 0.8 while the task pins the service to axum 0.7. Pinned
  dev-dep to `axum-test = "16"` (16.4.1) which is the 0.7-compatible line.
  Left an inline comment. Root `[workspace.dependencies]` axum still 0.7
  as specified; bump both in lockstep later if we move to 0.8.
- **Transitive MSRV pins.** Rustc 1.82 (`rust-toolchain.toml`) cannot parse
  some edition2024 crates (`time-core 0.1.8`, `reserve-port 2.4.0`,
  `icu_*`). Locked `time@0.3.37`, `reserve-port@2.2.0`,
  `idna_adapter@1.2.0` via `Cargo.lock` updates — no manifest pins, so
  the pins vanish when the toolchain bumps.

## Verification

- `cargo fmt --check` clean.
- `cargo clippy --workspace --all-targets -- -D warnings` clean.
- `cargo test -p ingestion-service`: 5 integration tests pass.
- Manual smoke: `RECALL_INGESTION_AUTH_SECRET=smoke-secret
  RECALL_INGESTION_PORT=18080 ./target/release/ingestion-service`;
  `curl /healthz` → 200 "ok"; `curl -X POST /v1/sessions` → 401;
  `curl -X POST -H "Authorization: Bearer smoke-secret" /v1/sessions` →
  501 `{"status":"not_implemented","task":"M1-3"}`.

## Not done (deferred)

- `/v1/sessions` wiring to `opendata-ingest::Ingestor::ingest` — M1-3.
- Session tarball parsing + `document_id` assignment — M1-3.
- `/v1/issues` — M4-2.
- Schema validation against `schemas/session.v1.json` — M1-3 (depends on
  M0-2 shipping the validator crate).
